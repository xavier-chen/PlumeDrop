//! Invoked by pkexec for a single session. The parent owns the write end of
//! stdin. Its exit, a stop byte, timeout or link failure all release the radio.
use anyhow::{Result, bail, ensure};
use owly_radio::radio::{Backend, LinkState};
use plumedrop::{Message, check, radio};
use plumedrop::{language::Language, tr, trf};
use std::{
    io::{self, Read, Write},
    time::Duration,
};
use tokio::signal::unix::{SignalKind, signal};
use tokio::sync::mpsc;

fn emit(m: Message) -> Result<()> {
    let mut out = io::stdout().lock();
    writeln!(out, "{}", serde_json::to_string(&m)?)?;
    out.flush()?;
    Ok(())
}

async fn session<B: Backend>(
    b: &mut B,
    mut stop: mpsc::Receiver<()>,
    limit: Option<Duration>,
    report: impl Fn(Message) -> Result<()>,
) -> Result<()> {
    let mut term = signal(SignalKind::terminate())?;
    let mut interrupt = signal(SignalKind::interrupt())?;
    if stop.is_closed() || !stop.is_empty() {
        return Ok(());
    }
    let mut link = b.up().await?;
    let result=async {
        report(Message::Ready{index:link.index,addr:link.addr,
            burst:link.announce.map(|a|(a.count,a.interval,a.pause))})?;
        let end=async {
            match limit {
                Some(duration)=>tokio::time::sleep(duration).await,
                None=>std::future::pending::<()>().await,
            }
        };
        tokio::pin!(end);
        let mut refresh=tokio::time::interval(Duration::from_secs(1));
        let mut last=vec![];
        loop {
            tokio::select!{
                _=term.recv()=>break,
                _=interrupt.recv()=>break,
                _=stop.recv()=>break,
                _=&mut end=>break,
                _=link.state.changed()=>{
                    match link.state.borrow().clone(){
                        LinkState::Lost(reason)=>bail!(trf!("Wireless connection lost · {reason}", "无线连接中断 · {reason}")),
                        LinkState::Up=>bail!(tr!("Wireless service stopped", "无线服务已停止")),
                    }
                }
                _=refresh.tick()=>{
                    let peers=link.peers.borrow().iter().take(32).map(|p|p.mac.link_local()).collect::<Vec<_>>();
                    if peers!=last{ report(Message::Peers(peers.clone()))?;last=peers; }
                }
            }
        }
        Ok(())
    }.await;
    b.down().await?;
    result
}

#[tokio::main(flavor = "current_thread")]
async fn run() -> Result<()> {
    Language::System.apply();
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let via_pkexec = std::env::var_os("PKEXEC_UID").is_some();
    if !via_pkexec && args == ["--probe"] {
        let caps = radio(false)?.probe();
        println!("{}", serde_json::to_string_pretty(&caps)?);
        return Ok(());
    }
    ensure!(
        via_pkexec && args.is_empty(),
        tr!(
            "Start the wireless service through PlumeDrop.",
            "请通过羽传启动无线服务。"
        )
    );
    // No work until a live client confirms *after* authentication. EOF when
    // the authorization dialog outlives the client never starts a session.
    emit(Message::Authorized)?;
    let mut input = [0u8; 2];
    // A caller can close stdin after the handshake to verify access without
    // configuring, recovering or even probing the wireless interface.
    if io::stdin().read(&mut input[..1])? == 0 {
        return Ok(());
    }
    io::stdin().read_exact(&mut input[1..])?;
    // Legacy uppercase commands request Chinese. Lowercase requests English.
    if input[0].is_ascii_lowercase() {
        Language::En.apply()
    } else {
        Language::Zh.apply()
    }
    let concurrent = match input[0].to_ascii_uppercase() {
        b'C' => true,
        b'D' => false,
        _ => bail!(tr!("Unknown radio mode", "无效模式")),
    };
    let limit = match input[1] {
        b'T' => Some(Duration::from_secs(600)),
        b'S' | b'U' => None,
        _ => bail!(tr!("Unknown session type", "无效时长")),
    };
    let (tx, rx) = mpsc::channel(1);
    std::thread::spawn(move || {
        let _ = io::stdin().read(&mut [0u8; 1]);
        let _ = tx.blocking_send(());
    });
    let mut backend = radio(concurrent)?;
    backend.recover().await?;
    let (station, _) = check(&backend, concurrent)?;
    // Keep the selected card fixed even if a USB adapter appears now.
    backend.set_station(station);
    session(&mut backend, rx, limit, emit).await?;
    emit(Message::Closed)
}

fn main() {
    if let Err(e) = run() {
        let _ = emit(Message::Error(format!("{e:#}")));
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use owly_radio::fake::Fake;
    #[tokio::test]
    async fn releases_on_disconnect_timeout_and_broken_output() {
        for case in 0..3 {
            let d = tempfile::tempdir().unwrap();
            let mut b = Fake::new(d.path());
            let (tx, rx) = mpsc::channel(1);
            let result = session(&mut b, rx, Some(Duration::from_millis(75)), |msg| {
                if matches!(msg, Message::Ready { .. }) {
                    if case == 0 {
                        tx.try_send(()).unwrap()
                    }
                    if case == 1 {
                        bail!("tray gone")
                    }
                }
                Ok(())
            })
            .await;
            assert_eq!(result.is_err(), case == 1);
            assert!(!d.path().join("sys/class/net/awdl0").exists());
        }
    }
}
