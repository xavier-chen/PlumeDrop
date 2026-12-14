use crate::{
    dialog,
    settings::Settings,
    status,
    transfer::{self, Network},
};
use anyhow::{Context, Result, bail, ensure};
use owly_airdrop::proto::mdns::Burst;
use plumedrop::{HELPER, Message, check, radio};
use plumedrop::{language, tr};
use std::{path::PathBuf, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, Lines},
    process::{ChildStdout, Command},
    sync::{oneshot, watch},
    time::timeout,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Job {
    Ten,
    Continuous,
    Send,
}
impl Job {
    fn control(self, concurrent: bool) -> [u8; 2] {
        [
            if concurrent { b'C' } else { b'D' },
            match self {
                Job::Ten => b'T',
                Job::Continuous => b'U',
                Job::Send => b'S',
            },
        ]
    }
}

async fn read(input: &mut Lines<BufReader<ChildStdout>>) -> Result<Message> {
    let raw = input.next_line().await?.context(tr!(
        "Wireless service did not start. Authorization may have been canceled.",
        "无线服务未启动，认证可能已取消。"
    ))?;
    match serde_json::from_str(&raw)? {
        Message::Error(reason) => bail!("{reason}"),
        m => Ok(m),
    }
}

async fn link(
    mut lines: Lines<BufReader<ChildStdout>>,
    mut ctl: tokio::process::ChildStdin,
    s: &Settings,
    job: Job,
    file: Option<PathBuf>,
) -> Result<()> {
    ensure!(
        read(&mut lines).await? == Message::Authorized,
        tr!("Wireless service version mismatch", "无线服务版本不匹配")
    );
    status(tr!("Starting wireless sharing…", "正在开启无线连接…"));
    let mut request = job.control(s.concurrent);
    if !language::chinese() {
        request[0].make_ascii_lowercase();
    }
    ctl.write_all(&request).await?;
    let Message::Ready { index, addr, burst } = read(&mut lines).await? else {
        bail!(tr!("Wireless connection is not ready", "无线连接未就绪"))
    };
    let (tx, peers) = watch::channel(vec![]);
    let net = Network {
        index,
        addr,
        burst: burst.map(|(count, interval, pause)| Burst {
            count,
            interval,
            pause,
        }),
        peers,
    };
    let task = async {
        if let Some(p) = file {
            transfer::send(s, net, p).await
        } else {
            transfer::receive(s, net, job == Job::Ten).await
        }
    };
    tokio::pin!(task);
    loop {
        tokio::select! {
            r=&mut task=>return r,
            m=read(&mut lines)=>match m?{
                Message::Peers(p)=>{let _=tx.send(p);}
                Message::Closed=>{dialog::notify(tr!("PlumeDrop", "羽传"),tr!("Sharing session ended", "本次无线传输时段已结束"));return Ok(())}
                _=>bail!(tr!("Unexpected wireless service state", "无线服务状态异常")),
            }
        }
    }
}
async fn connection(station: &str) -> Option<String> {
    let data = Command::new("/usr/bin/nmcli")
        .args([
            "-t",
            "-f",
            "UUID,TYPE,DEVICE",
            "connection",
            "show",
            "--active",
        ])
        .output()
        .await
        .ok()?;
    if !data.status.success() {
        return None;
    }
    String::from_utf8_lossy(&data.stdout)
        .lines()
        .find_map(|row| {
            let mut f = row.split(':');
            let id = f.next()?;
            (f.next()? == "802-11-wireless" && f.next()? == station).then(|| id.to_owned())
        })
}
async fn prepare(s: &Settings, job: Job) -> Result<Option<(String, Option<PathBuf>)>> {
    s.validate()?;
    let (station, mode) = check(&radio(s.concurrent)?, s.concurrent)?;
    let mut file = None;
    if job == Job::Send {
        status(tr!("Choose a file", "请选择文件"));
        file = dialog::pick(false).await?;
        if file.is_none() {
            return Ok(None);
        }
    }
    status(tr!("Confirm wireless sharing", "请确认无线连接"));
    if !dialog::authorize(s, job == Job::Send, job == Job::Ten, mode).await? {
        return Ok(None);
    }
    Ok(Some((station, file)))
}
pub async fn run(s: Settings, job: Job, mut cancel: oneshot::Receiver<()>) -> Result<()> {
    let (station, file) = tokio::select! {
        biased;
        _=&mut cancel=>return Ok(()),
        p=prepare(&s,job)=>match p?{Some(v)=>v,None=>return Ok(())},
    };
    let previous = if s.concurrent {
        None
    } else {
        connection(&station).await
    };
    status(tr!("Starting wireless service…", "正在启动无线服务…"));
    let mut helper = Command::new("/usr/bin/pkexec")
        .args(["--disable-internal-agent", HELPER])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .context(tr!(
            "Could not start the wireless helper",
            "无法启动无线助手"
        ))?;
    let output = BufReader::new(helper.stdout.take().unwrap()).lines();
    let input = helper.stdin.take().unwrap();
    let result = tokio::select! {
        biased;
        _=&mut cancel=>Ok(()),
        r=link(output,input,&s,job,file)=>r
    };
    // No SIGKILL. Closing our pipe lets the helper restore the adapter, even
    // if the window vanishes while pkexec is still asking for a password.
    status(tr!("Stopping wireless sharing…", "正在关闭无线传输…"));
    match timeout(Duration::from_secs(50), helper.wait()).await {
        Ok(Ok(code)) if !code.success() && result.is_ok() => {
            bail!(tr!(
                "Wireless service stopped unexpectedly. Check Wi-Fi.",
                "无线服务退出异常，请检查 Wi-Fi 连接。"
            ))
        }
        Ok(Ok(_)) => (),
        Ok(Err(e)) => return Err(e.into()),
        Err(_) => bail!(tr!(
            "Wireless service is still running. Close the authorization dialog or check Wi-Fi.",
            "无线服务尚未退出，请关闭认证窗口或检查 Wi-Fi。"
        )),
    }
    if let Some(id) = previous
        && connection(&station).await.is_none()
    {
        let ok = Command::new("/usr/bin/nmcli")
            .args([
                "-w",
                "12",
                "connection",
                "up",
                "uuid",
                &id,
                "ifname",
                &station,
            ])
            .stdout(Stdio::null())
            .status()
            .await
            .is_ok_and(|s| s.success());
        if !ok {
            dialog::notify(
                tr!("Check Wi-Fi", "请检查 Wi-Fi"),
                tr!(
                    "Could not restore your previous Wi-Fi connection.",
                    "未能自动恢复原来的 Wi-Fi 连接。"
                ),
            );
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modes_are_explicit() {
        assert_eq!(&Job::Ten.control(true), b"CT");
        assert_eq!(&Job::Send.control(false), b"DS");
        assert_eq!(&Job::Continuous.control(true), b"CU");
    }
    #[tokio::test]
    async fn cancelled_start_skips_auth_and_network() {
        let (t, r) = oneshot::channel();
        t.send(()).unwrap();
        run(Settings::default(), Job::Ten, r).await.unwrap();
    }
}
