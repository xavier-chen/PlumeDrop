//! Only the radio helper needs elevated privileges. No files or recipient
//! names cross the privilege boundary, only link state and scoped addresses.
pub mod language;
use anyhow::{Result, bail, ensure};
use owly_radio::{
    injection::{Injection, Settings},
    quirks::{Mode, PACKAGED, Quirks},
    rundir::RunDir,
    sys::System,
};
use serde::{Deserialize, Serialize};
use std::{net::Ipv6Addr, path::Path, sync::Arc, time::Duration};

pub const HELPER: &str = "/usr/libexec/plumedrop-radio";
pub const RUN_DIR: &str = "/run/plumedrop";
pub const DEVICE: &str = "8086:a0f0";

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Message {
    Authorized,
    Ready {
        index: u32,
        addr: Ipv6Addr,
        burst: Option<(u32, Duration, Duration)>,
    },
    Peers(Vec<Ipv6Addr>),
    Error(String),
    Closed,
}

pub fn radio(concurrent: bool) -> Result<Injection> {
    let mut table = PACKAGED.to_owned();
    if concurrent {
        table.push_str(
            r#"
[devices."8086:a0f0"]
status = "untested"
mode = "concurrent"
channels = [6]
"#,
        );
    }
    let settings = Settings {
        station: None,
        allow_untested: concurrent,
        reconnect_after: None,
        country: None,
        channels: None,
        aggregation: None,
        tx_rate: None,
        tx_amsdu: false,
        hostapd: "/usr/sbin/hostapd".into(),
        quirks: Quirks::parse(&table).map_err(anyhow::Error::msg)?,
        run_dir: RunDir::new(RUN_DIR),
    };
    Ok(Injection::new(Arc::new(System), settings))
}

pub fn check(r: &Injection, concurrent: bool) -> Result<(String, Mode)> {
    let caps = r.probe();
    if let Some(m) = caps.missing.first() {
        if m.id == "radio" && m.say == owly_radio::probe::NEEDS_WIFI {
            bail!(tr!(
                "Connect to Wi-Fi before using concurrent mode.",
                "请先连接 Wi-Fi，再使用并发模式。"
            ))
        }
        bail!("{}", m.say)
    }
    if concurrent {
        ensure!(
            caps.mode == Some(Mode::Concurrent)
                && caps.device.as_deref() == Some(DEVICE)
                && caps.driver.as_deref() == Some("iwlwifi"),
            tr!(
                "This adapter cannot use AX201 concurrent mode.",
                "此网卡不能使用 AX201 并发模式。"
            )
        );
    }
    for i in ["awdl0", "owlymon0", "owlyibss0", "owlygo0", "owlyap0"] {
        ensure!(
            !Path::new("/sys/class/net").join(i).exists(),
            tr!(
                "Close the other AirDrop session first.",
                "另一程序正在使用隔空投送，请先关闭它。"
            )
        );
    }
    let station = caps
        .station
        .ok_or_else(|| anyhow::anyhow!(tr!("No Wi-Fi adapter found", "找不到无线网卡")))?;
    let mode = caps.mode.ok_or_else(|| {
        anyhow::anyhow!(tr!(
            "No compatible wireless mode.",
            "找不到支持的无线模式。"
        ))
    })?;
    Ok((station, mode))
}
