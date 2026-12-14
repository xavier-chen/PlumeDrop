use crate::settings::Settings;
use anyhow::{Context, Result, ensure};
use owly_radio::quirks::Mode;
use plumedrop::{tr, trf};
use std::{ffi::OsString, os::unix::ffi::OsStringExt, path::PathBuf, process::Stdio};
use tokio::process::Command;

pub fn clean(s: &str, max: usize) -> String {
    s.chars().filter(|c|!c.is_control()&&!matches!(*c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{200b}'..='\u{200f}')).take(max).collect()
}

fn prompt() -> Command {
    let mut cmd = Command::new("/usr/bin/zenity");
    cmd.env(
        "LANGUAGE",
        if plumedrop::language::chinese() {
            "zh_CN:zh"
        } else {
            "en"
        },
    )
    .kill_on_drop(true)
    .stdin(Stdio::null())
    .stderr(Stdio::null());
    cmd
}
pub async fn confirm(title: &str, body: &str, ok: &str, seconds: u32) -> Result<bool> {
    let status = prompt()
        .args([
            "--question",
            "--no-markup",
            "--default-cancel",
            "--width=390",
            tr!("--cancel-label=Cancel", "--cancel-label=取消"),
        ])
        .arg(format!("--title={title}"))
        .arg(format!("--text={body}"))
        .arg(format!("--ok-label={ok}"))
        .arg(format!("--timeout={seconds}"))
        .status()
        .await
        .context(tr!(
            "Could not open the confirmation window",
            "无法打开确认窗口"
        ))?;
    Ok(status.success())
}

pub async fn authorize(s: &Settings, sending: bool, limited: bool, mode: Mode) -> Result<bool> {
    let action = if sending {
        tr!("Send File", "发送文件")
    } else if limited {
        tr!("Receive for 10 Minutes", "接收 10 分钟")
    } else {
        tr!("Keep Receiving", "持续接收")
    };
    let who = if sending {
        tr!("Unlock your iPhone and set AirDrop to “Everyone for 10 Minutes”. Choose a device and click Send to start the transfer.", "请解锁 iPhone，将隔空投送设为「所有人（10 分钟）」。选择接收设备并点「发送」后才会传输文件。").to_string()
    } else {
        trf!(
            "Nearby devices will see “{}”. You approve each transfer.",
            "附近的人将看到「{}」。每次接收都需确认。",
            s.name
        )
    };
    let warning = match mode {
        Mode::Shared => tr!(
            "Sharing uses your current Wi-Fi channel. The connection may drop briefly.",
            "收发会共用当前 Wi-Fi 信道，连接可能短暂中断。"
        ),
        Mode::Concurrent if !s.concurrent => tr!(
            "Concurrent mode keeps Wi-Fi connected when possible. Wi-Fi may drop briefly.",
            "并发模式会尝试保留 Wi-Fi，连接可能短暂中断。"
        ),
        Mode::Concurrent => {
            tr!(
                "Concurrent mode on the AX201 is experimental. Wi-Fi may drop briefly. PlumeDrop will stop if it cannot keep both connections open.",
                "AX201 并发模式仍在试验中。会尝试保留 Wi-Fi，可能短暂掉线。失败时不会切换到独占模式。"
            )
        }
        Mode::Exclusive | Mode::ActiveMonitor => tr!(
            "Sharing will disconnect Wi-Fi for this session. PlumeDrop will try to reconnect when you stop.",
            "收发期间电脑的 Wi-Fi 将断开，停止传输后会尝试恢复。"
        ),
    };
    confirm(
        tr!("PlumeDrop · Start wireless sharing", "羽传 · 启用无线传输"),
        &format!("{warning}\n\n{who}"),
        action,
        90,
    )
    .await
}

fn picker_args(folder: bool) -> Vec<&'static str> {
    // Zenity 4 uses GTK's native file picker, which rejects --ok-label
    // and --cancel-label before displaying a window.
    if folder {
        vec![
            "--file-selection",
            "--directory",
            tr!("--title=Choose a download folder", "--title=选择接收文件夹"),
        ]
    } else {
        vec![
            "--file-selection",
            tr!(
                "--title=Choose a file to send",
                "--title=选择要隔空投送的文件"
            ),
        ]
    }
}

pub async fn pick(folder: bool) -> Result<Option<PathBuf>> {
    let mut o = prompt()
        .args(picker_args(folder))
        .stderr(Stdio::piped())
        .output()
        .await
        .context(tr!("Could not open the file picker", "无法打开文件选择器"))?;
    if o.status.code() == Some(1) {
        return Ok(None);
    }
    ensure!(
        o.status.success(),
        trf!(
            "File picker failed · {}",
            "文件选择器启动失败 · {}",
            clean(&String::from_utf8_lossy(&o.stderr), 110)
        )
    );
    if o.stdout.last() == Some(&b'\n') {
        o.stdout.pop();
    }
    let p = PathBuf::from(OsString::from_vec(o.stdout));
    ensure!(
        p.is_absolute() && if folder { p.is_dir() } else { p.is_file() },
        tr!("File or folder unavailable", "文件或目录不可用")
    );
    Ok(Some(p))
}

pub async fn recipient(rows: &[(String, String)], file: &str) -> Result<Option<usize>> {
    let mut c = prompt();
    c.args([
        "--list",
        tr!(
            "--title=PlumeDrop · Choose a recipient",
            "--title=羽传 · 选择接收设备"
        ),
        tr!("--column=Index", "--column=序号"),
        tr!("--column=Nearby devices", "--column=附近设备"),
        tr!("--column=Address suffix", "--column=地址尾号"),
        "--hide-column=1",
        "--print-column=1",
        "--width=420",
        "--height=340",
        "--timeout=60",
        tr!("--ok-label=Send", "--ok-label=发送"),
        tr!("--cancel-label=Cancel", "--cancel-label=取消"),
    ])
    .arg(trf!(
        "--text=Which device should receive “{}”?",
        "--text=发送「{}」给哪台设备？",
        clean(file, 48)
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    ))
    .arg("--");
    for (i, (name, id)) in rows.iter().enumerate() {
        c.arg(i.to_string()).arg(clean(name, 48)).arg(id);
    }
    let out = c.output().await?;
    if !out.status.success() {
        return Ok(None);
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<usize>()
        .ok()
        .filter(|i| *i < rows.len()))
}
pub fn notify(title: &str, text: &str) {
    let text = clean(text, 180)
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let title = title.to_owned();
    std::thread::spawn(move || {
        let _ = std::process::Command::new("/usr/bin/notify-send")
            .args([
                "-a",
                tr!("PlumeDrop", "羽传"),
                "-i",
                "plumedrop",
                "--",
                &title,
                &text,
            ])
            .status();
    });
}
pub async fn links(urls: Vec<String>) -> Result<()> {
    let mut c = prompt();
    c.args([
        "--info",
        "--no-markup",
        "--width=430",
        tr!(
            "--title=PlumeDrop · Received links",
            "--title=羽传 · 收到链接"
        ),
        tr!("--ok-label=Close", "--ok-label=关闭"),
    ])
    .arg(format!(
        "--text={}",
        urls.iter()
            .take(8)
            .map(|s| clean(s, 550))
            .collect::<Vec<_>>()
            .join("\n")
    ));
    c.status().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_picker_uses_only_supported_buttons() {
        for folder in [true, false] {
            let args = picker_args(folder);
            assert!(args.contains(&"--file-selection"));
            assert_eq!(args.contains(&"--directory"), folder);
            assert!(!args.iter().any(|a| a.contains("-label")));
        }
    }

    #[tokio::test]
    #[ignore = "requires an isolated virtual desktop with Zenity"]
    async fn both_gtk_pickers_stay_open_until_cancelled() {
        for folder in [true, false] {
            let result =
                tokio::time::timeout(std::time::Duration::from_millis(1400), pick(folder)).await;
            assert!(result.is_err(), "picker exited early: {result:?}");
        }
    }
}
