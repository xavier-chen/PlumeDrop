use plumedrop::{
    language::{self, Language},
    tr,
};
mod dialog;
mod settings;
mod transfer;
mod tray;
mod worker;
use anyhow::{Context, Result};
use ksni::blocking::TrayMethods;
use settings::Settings;
use slint::ComponentHandle;
use std::{
    cell::RefCell,
    env, fs,
    io::{Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::PathBuf,
    thread,
    time::Duration,
};
use tokio::sync::oneshot;
use worker::Job;
slint::include_modules!();

enum Event {
    Action(String),
    Status(String),
    Finished(Result<()>),
    Chosen(Result<Option<PathBuf>>),
}
struct App {
    panel: Panel,
    tray: ksni::blocking::Handle<tray::Tray>,
    settings: Settings,
    busy: bool,
    cancel: Option<oneshot::Sender<()>>,
    quitting: bool,
    state: String,
}
fn idle() -> &'static str {
    tr!("Receiving is off", "接收已关闭")
}
thread_local!(static APP:RefCell<Option<App>>=const{RefCell::new(None)});
fn post(e: Event) {
    let _ = slint::invoke_from_event_loop(move || {
        APP.with(|a| {
            if let Some(app) = a.borrow_mut().as_mut() {
                if let Err(e) = app.handle(e) {
                    dialog::notify(tr!("PlumeDrop", "羽传"), &format!("{e:#}"));
                }
            }
        })
    });
}
fn status(s: &str) {
    post(Event::Status(s.into()));
}
fn run_async<T>(f: impl std::future::Future<Output = Result<T>>) -> Result<T> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let result = rt.block_on(f);
    rt.shutdown_timeout(Duration::from_secs(2));
    result
}
impl App {
    fn refresh(&self) {
        let s = &self.settings;
        self.panel.set_device(s.name.as_str().into());
        self.panel
            .set_directory(s.folder.to_string_lossy().as_ref().into());
        self.panel.set_concurrent(s.concurrent);
        self.panel.set_busy(self.busy);
        self.panel.set_chinese(language::chinese());
        self.panel.set_status(self.state.as_str().into());
        self.tray.update(|t| {
            t.name.clone_from(&s.name);
            t.busy = self.busy;
            t.status.clone_from(&self.state);
        });
    }
    fn show(&self, settings: bool) -> Result<()> {
        let w = &self.panel;
        if settings {
            w.set_draft_name(self.settings.name.as_str().into());
            w.set_draft_folder(self.settings.folder.to_string_lossy().as_ref().into());
            w.set_draft_concurrent(self.settings.concurrent);
            w.set_draft_startup(settings::enabled());
            w.set_draft_language(self.settings.language as i32);
        }
        w.set_preferences(settings);
        w.window().set_minimized(false);
        w.show()?;
        Ok(())
    }
    fn stop(&mut self) {
        if let Some(t) = self.cancel.take() {
            let _ = t.send(());
            self.state = tr!("Stopping…", "正在停止…").into();
            self.refresh();
        }
    }
    fn start(&mut self, job: Job) {
        if self.busy {
            return;
        }
        self.panel.set_preferences(false);
        let (t, r) = oneshot::channel();
        self.cancel = Some(t);
        self.busy = true;
        self.state = tr!("Preparing…", "正在准备…").into();
        self.refresh();
        let s = self.settings.clone();
        thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                run_async(worker::run(s, job, r))
            }))
            .unwrap_or_else(|_| {
                Err(anyhow::anyhow!(tr!(
                    "Transfer stopped unexpectedly. Check your wireless connection.",
                    "传输意外终止，请检查无线连接。"
                )))
            });
            post(Event::Finished(result));
        });
    }
    fn handle(&mut self, event: Event) -> Result<()> {
        match event {
            Event::Action(a) => match a.as_str() {
                "ten" => self.start(Job::Ten),
                "continuous" => self.start(Job::Continuous),
                "send" => self.start(Job::Send),
                "stop" => self.stop(),
                "show" => self.show(false)?,
                "settings" if !self.busy => self.show(true)?,
                "save" if !self.busy => {
                    let s = Settings {
                        language: Language::from_index(self.panel.get_draft_language()),
                        name: self.panel.get_draft_name().trim().to_owned(),
                        folder: self.panel.get_draft_folder().as_str().into(),
                        concurrent: self.panel.get_can_test() && self.panel.get_draft_concurrent(),
                    };
                    s.save()?;
                    s.language.apply();
                    self.state = idle().into();
                    self.settings = s;
                    settings::set_enabled(self.panel.get_draft_startup())?;
                    self.panel.set_preferences(false);
                    self.refresh();
                }
                "folder" => {
                    let path = self.settings.folder.clone();
                    thread::spawn(move || {
                        if !std::process::Command::new("/usr/bin/xdg-open")
                            .arg(path)
                            .status()
                            .is_ok_and(|s| s.success())
                        {
                            dialog::notify(
                                tr!("PlumeDrop", "羽传"),
                                tr!(
                                    "Cannot open the download folder. Choose another in Settings.",
                                    "无法打开接收文件夹，请在设置中重新选择。"
                                ),
                            );
                        }
                    });
                }
                "choose" => {
                    thread::spawn(|| post(Event::Chosen(run_async(dialog::pick(true)))));
                }
                "quit" => {
                    if self.busy {
                        self.quitting = true;
                        self.stop();
                    } else {
                        slint::quit_event_loop()?;
                    }
                }
                _ => (),
            },
            Event::Status(s) => {
                if self.busy {
                    self.state = s;
                    self.refresh();
                }
            }
            Event::Finished(r) => {
                self.busy = false;
                self.cancel = None;
                self.state = idle().into();
                self.refresh();
                if self.quitting {
                    slint::quit_event_loop()?;
                }
                r?;
            }
            Event::Chosen(p) => {
                if let Some(dir) = p?
                    && self.panel.get_preferences()
                {
                    self.panel.set_draft_folder(
                        dir.to_str()
                            .context(tr!("Folder name must be UTF-8", "文件夹名称需要为 UTF-8"))?
                            .into(),
                    );
                }
            }
        }
        Ok(())
    }
}

fn main() -> Result<()> {
    Language::System.apply();
    let action = match env::args().nth(1).as_deref() {
        Some("--quit") => "quit",
        Some("--settings") => "settings",
        Some("--background") => "background",
        Some("--version") => {
            println!("PlumeDrop {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--probe") => {
            println!(
                "{}",
                serde_json::to_string_pretty(&plumedrop::radio(false)?.probe())?
            );
            return Ok(());
        }
        Some("--probe-concurrent") => {
            println!(
                "{}",
                serde_json::to_string_pretty(&plumedrop::radio(true)?.probe())?
            );
            return Ok(());
        }
        _ => "show",
    };
    let dir = PathBuf::from(env::var_os("XDG_RUNTIME_DIR").context(tr!(
        "Start PlumeDrop in a desktop session",
        "请在桌面会话中启动羽传"
    ))?);
    let socket = dir.join("plumedrop.sock");
    let lock = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("plumedrop.lock"))?;
    if lock.try_lock().is_err() {
        for _ in 0..10 {
            if let Ok(mut stream) = UnixStream::connect(&socket) {
                stream.write_all(action.as_bytes())?;
                return Ok(());
            }
            thread::sleep(Duration::from_millis(70));
        }
        anyhow::bail!(tr!(
            "The running instance did not respond",
            "已有实例未响应"
        ));
    }
    if action == "quit" {
        return Ok(());
    }
    if socket.exists() {
        fs::remove_file(&socket)?;
    }
    let listener = UnixListener::bind(&socket)?;
    transfer::init_tls();
    let s = Settings::load().unwrap_or_else(|_| {
        dialog::notify(
            tr!("PlumeDrop", "羽传"),
            tr!(
                "Could not load settings. Using defaults for this session.",
                "设置读取失败，本次使用默认值。"
            ),
        );
        Settings::default()
    });
    s.language.apply();
    let w = Panel::new()?;
    w.set_system_chinese(language::system_chinese());
    let caps = plumedrop::radio(false)?.probe();
    let ax = caps.device.as_deref() == Some(plumedrop::DEVICE);
    let can = ax && caps.card.as_ref().is_some_and(|c| c.go_beside_station);
    w.set_can_test(can);
    use owly_radio::quirks::Mode;
    w.set_exclusive(matches!(
        caps.mode,
        Some(Mode::ActiveMonitor | Mode::Exclusive)
    ));
    let model = if ax {
        "Intel AX201"
    } else {
        caps.driver
            .as_deref()
            .unwrap_or(tr!("No Wi-Fi adapter", "未发现无线网卡"))
    };
    w.set_detail(
        format!(
            "{model}   ·   {}   ·   {}",
            caps.station.as_deref().unwrap_or("—"),
            caps.device.as_deref().unwrap_or("—")
        )
        .into(),
    );
    w.on_act(|s| post(Event::Action(s.to_string())));
    w.window()
        .on_close_requested(|| slint::CloseRequestResponse::HideWindow);
    let tray = tray::Tray {
        name: s.name.clone(),
        status: idle().into(),
        busy: false,
    }
    .assume_sni_available(true)
    .spawn()?;
    let app = App {
        panel: w,
        tray,
        settings: s,
        busy: false,
        cancel: None,
        quitting: false,
        state: idle().into(),
    };
    app.refresh();
    if action != "background" {
        app.show(action == "settings")?;
    }
    APP.with(|a| a.replace(Some(app)));
    thread::spawn(move || {
        for s in listener.incoming().flatten() {
            let _ = s.set_read_timeout(Some(Duration::from_millis(500)));
            let mut a = String::new();
            if s.take(24).read_to_string(&mut a).is_ok()
                && matches!(a.as_str(), "show" | "settings" | "quit")
            {
                post(Event::Action(a));
            }
        }
    });
    slint::run_event_loop_until_quit()?;
    APP.with(|a| {
        if let Some(app) = a.take() {
            app.tray.shutdown().wait();
        }
    });
    let _ = fs::remove_file(socket);
    Ok(())
}
