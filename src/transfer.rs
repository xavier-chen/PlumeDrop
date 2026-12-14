use crate::{
    dialog::{self, clean},
    settings::{self, Settings},
    status,
};
use anyhow::{Context, Result, bail, ensure};
use owly_airdrop::{
    driver::{
        mdns::Mdns,
        receiver::{Options, Receiver, ReceiverEvent},
        sender::{Event, Payload, Sender},
        tls::Identity,
    },
    proto::{
        ble::{APPLE_COMPANY_ID, Advert, INTERVAL_MS},
        mdns::{self, BrowseEvent, RECEIVER_FLAGS, SUPPORTS_DVZIP, Service},
        messages::Offer,
        receiver,
        sender::{self, Outcome},
    },
};
use plumedrop::{tr, trf};
use std::{
    collections::{BTreeMap, HashMap},
    net::{Ipv6Addr, SocketAddrV6},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};
use tokio::{
    sync::{mpsc, watch},
    task::JoinSet,
    time::{Instant, interval, timeout},
};

fn id() -> Result<String> {
    let mut v = [0; 6];
    getrandom::fill(&mut v).map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(mdns::service_id(v))
}

pub struct Network {
    pub index: u32,
    pub addr: Ipv6Addr,
    pub burst: Option<mdns::Burst>,
    pub peers: watch::Receiver<Vec<Ipv6Addr>>,
}
const PORT: u16 = 8771;
fn offer_text(o: &Offer) -> String {
    match o {
        Offer::Files(files) => {
            let mut lines = vec![trf!("Files · {}", "共 {} 个文件", files.len())];
            for f in files.iter().take(4) {
                let size = f
                    .size
                    .map(|n| format!("   ({:.1} MB)", n as f64 / 1_000_000.))
                    .unwrap_or_default();
                lines.push(format!("{}{}", clean(&f.name, 60), size));
            }
            if files.len() > 4 {
                lines.push("…".into());
            }
            lines.join("\n")
        }
        Offer::Urls(urls) => trf!(
            "Links · {}\n{}",
            "{} 个链接\n{}",
            urls.len(),
            urls.iter()
                .take(2)
                .map(|s| clean(s, 100))
                .collect::<Vec<_>>()
                .join("\n")
        ),
    }
}
pub async fn receive(s: &Settings, net: Network, timed: bool) -> Result<()> {
    let opts = Options::new(receiver::Config::new(&s.name), s.folder.clone());
    let identity = Identity::load_or_generate(&settings::state())?;
    let addr = SocketAddrV6::new(net.addr, PORT, 0, net.index);
    let (server, mut events) = Receiver::bind(addr, &identity, opts)
        .await
        .context(tr!("Could not start the receiver", "无法启动接收服务"))?;
    let instance = id()?;
    let service = Service {
        host: format!("plume-{instance}"),
        instance,
        port: PORT,
        addr: net.addr,
        flags: RECEIVER_FLAGS,
    };
    let _registration = Mdns::new(net.index)
        .with_burst(net.burst)
        .register(service)
        .await?;
    let awaiting = if timed {
        tr!("Receiving · 10 minutes", "接收中 · 10 分钟")
    } else {
        tr!("Receiving · Until stopped", "接收中 · 持续开启")
    };
    status(awaiting);
    dialog::notify(
        tr!("Ready to receive", "隔空投送已开启"),
        &trf!(
            "Choose “{}” in AirDrop on your iPhone.",
            "在 iPhone 的隔空投送中选择「{}」",
            s.name
        ),
    );
    let serve = server.run();
    tokio::pin!(serve);
    let mut prompts = JoinSet::new();
    let mut pending = None;
    let mut accepting = None;
    loop {
        tokio::select! {
            _=&mut serve=>bail!(tr!("Receiver stopped", "接收服务已停止")),
            Some(answer)=prompts.join_next()=>{
                let (r,ok):(owly_airdrop::driver::receiver::Request,bool)=answer?;
                if pending==Some(r.id){
                    pending=None;
                    if ok{accepting=Some(r.id); r.accept(); status(tr!("Receiving…", "正在接收…"));}
                    else{r.decline(); status(awaiting);}
                }
            }
            event=events.recv()=>match event.context(tr!("Receiving stopped", "接收已停止"))?{
                ReceiverEvent::Discovered{..}=>(),
                ReceiverEvent::Request(r)=>{
                    if pending.is_some()||accepting.is_some(){r.decline();continue}
                    let text=trf!("“{}” wants to send you\n\n{}\n\nOnly accept items from a device you trust.", "「{}」请求发送以下内容\n\n{}\n\n仅接收来自可信设备的内容。",clean(&r.ask.sender_computer_name,42),offer_text(&r.ask.offer));
                    pending=Some(r.id);
                    status(tr!("Waiting for your approval…", "等待你的确认…"));
                    prompts.spawn(async move{
                        let yes=dialog::confirm(tr!("PlumeDrop · Incoming transfer", "羽传 · 收到隔空投送"),&text,tr!("Accept", "接收"),14).await.unwrap_or(false);
                        (r,yes)
                    });
                }
                ReceiverEvent::Withdrawn{id}=>{
                    if pending==Some(id){pending=None;prompts.shutdown().await;status(awaiting)}
                    if accepting==Some(id){accepting=None;status(awaiting)}
                }
                ReceiverEvent::Urls{id,urls}=>{
                    if accepting==Some(id){accepting=None;}
                    status(awaiting);
                    tokio::spawn(async move{let _=dialog::links(urls).await;});
                }
                ReceiverEvent::Received{id,paths}=>{
                    if accepting==Some(id){accepting=None;}
                    status(awaiting);
                    let summary=paths.first().and_then(|p|p.file_name()).map(|f|f.to_string_lossy().into_owned()).unwrap_or_default();
                    dialog::notify(&trf!("Items received · {}", "已接收 {} 项",paths.len()),&summary);
                }
                ReceiverEvent::Failed{id,reason}=>{
                    if accepting==Some(id){accepting=None;status(awaiting);dialog::notify(tr!("Transfer failed", "接收失败"),&reason);}
                }
            }
        }
    }
}

// Advertising is scoped to this D-Bus connection. Closing it unregisters the
// advertisement. An adapter the user switched off stays off.
struct Beacon(Vec<u8>);
#[zbus::interface(name = "org.bluez.LEAdvertisement1")]
impl Beacon {
    fn release(&self) {}
    #[zbus(property, name = "Type")]
    fn kind(&self) -> &str {
        "peripheral"
    }
    #[zbus(property)]
    fn min_interval(&self) -> u32 {
        INTERVAL_MS
    }
    #[zbus(property)]
    fn max_interval(&self) -> u32 {
        INTERVAL_MS
    }
    #[zbus(property)]
    fn manufacturer_data(&self) -> HashMap<u16, zbus::zvariant::Value<'_>> {
        HashMap::from([(APPLE_COMPANY_ID, self.0.clone().into())])
    }
}
async fn advertise() -> Result<zbus::Connection> {
    use zbus::zvariant::{ObjectPath, Value};
    let conn = zbus::Connection::system().await?;
    let tree = zbus::fdo::ObjectManagerProxy::builder(&conn)
        .destination("org.bluez")?
        .path("/")?
        .build()
        .await?
        .get_managed_objects()
        .await?;
    let iface = "org.bluez.LEAdvertisingManager1";
    let adapter = tree
        .into_iter()
        .find(|(_, map)| map.keys().any(|k| k.as_str() == iface))
        .context(tr!("No Bluetooth adapter found", "未找到蓝牙适配器"))?
        .0;
    let path = ObjectPath::try_from("/org/plumedrop/Beacon")?;
    let mut salt = [0; 3];
    getrandom::fill(&mut salt).map_err(|e| anyhow::anyhow!("{e}"))?;
    conn.object_server()
        .at(&path, Beacon(Advert::anonymous(salt).manufacturer_data()))
        .await?;
    let opts = HashMap::<&str, Value>::new();
    conn.call_method(
        Some("org.bluez"),
        &adapter,
        Some(iface),
        "RegisterAdvertisement",
        &(path, opts),
    )
    .await?;
    Ok(conn)
}

struct Device {
    name: String,
    addr: SocketAddrV6,
    flags: u32,
}
async fn discover(net: Network, sender: Arc<Sender>) -> Result<Vec<Device>> {
    let mut browse = Mdns::new(net.index).browse().await?;
    let mut scan = interval(Duration::from_millis(750));
    let mut candidates = BTreeMap::new();
    let mut found = BTreeMap::new();
    let mut pending = std::collections::BTreeSet::new();
    let mut probes = JoinSet::new();
    let mut end = Instant::now() + Duration::from_secs(22);
    loop {
        tokio::select! {
            _=tokio::time::sleep_until(end)=>break,
            Some(BrowseEvent::Found(rec))=browse.events.recv()=>{
                if rec.addr.is_unicast_link_local() && rec.addr!=net.addr && candidates.len()<40 {
                    candidates.insert(SocketAddrV6::new(rec.addr,rec.port,0,net.index),rec.flags);
                }
            }
            _=scan.tick()=>{
                for ip in net.peers.borrow().iter().filter(|i|i.is_unicast_link_local()&&**i!=net.addr){
                    if candidates.len()<40{candidates.entry(SocketAddrV6::new(*ip,8770,0,net.index)).or_insert(RECEIVER_FLAGS|SUPPORTS_DVZIP);}
                }
                for (&a,&flags) in &candidates{
                    if !found.contains_key(&a)&&pending.insert(a){
                        let client=sender.clone();
                        probes.spawn(async move{(a,flags,timeout(Duration::from_secs(3),client.discover(a)).await)});
                    }
                }
            }
            Some(Ok((addr,flags,outcome)))=probes.join_next()=>{
                pending.remove(&addr);
                if let Ok(Ok(Some(r)))=outcome {
                    if found.is_empty(){end=end.min(Instant::now()+Duration::from_secs(3));}
                    found.insert(addr,Device{name:r.computer_name,addr,flags});
                }
            }
        }
    }
    ensure!(
        !found.is_empty(),
        tr!(
            "No device found. Unlock your iPhone, turn on Bluetooth and Wi-Fi, and set AirDrop to “Everyone for 10 Minutes”.",
            "未找到设备。请解锁 iPhone，打开蓝牙和 Wi-Fi，并将隔空投送设为「所有人（10 分钟）」。"
        )
    );
    Ok(found.into_values().collect())
}

pub async fn send(s: &Settings, net: Network, path: PathBuf) -> Result<()> {
    let sender = Arc::new(Sender::new(sender::Config::new(&s.name, id()?))?);
    status(tr!("Looking for nearby devices…", "正在查找附近设备…"));
    let _beacon = timeout(Duration::from_secs(3), advertise())
        .await
        .ok()
        .and_then(Result::ok);
    let devices = discover(net, sender.clone()).await?;
    let rows = devices
        .iter()
        .map(|d| (d.name.clone(), format!("{:04X}", d.addr.ip().segments()[7])))
        .collect::<Vec<_>>();
    status(tr!("Choose a recipient", "请选择接收设备"));
    let label = path
        .file_name()
        .context(tr!("Invalid file name", "文件名无效"))?
        .to_string_lossy();
    let Some(i) = dialog::recipient(&rows, &label).await? else {
        return Ok(());
    };
    let d = &devices[i];
    status(tr!("Waiting for the recipient…", "等待对方接收…"));
    let (tx, mut rx) = mpsc::unbounded_channel();
    let payload = Payload::Files(vec![path.clone()]);
    let task = sender.send(d.addr, &payload, d.flags, Some(tx));
    tokio::pin!(task);
    let mut prev = 0;
    loop {
        tokio::select! {
            value=&mut task=>match value? {
                Outcome::Delivered=>{dialog::notify(tr!("File sent", "文件已发送"),&format!("{} → {}",label,d.name));return Ok(())}
                Outcome::Declined=>bail!(tr!("The recipient declined or did not respond in time.", "对方已拒绝或未及时确认。")),
                Outcome::Failed(reason)=>bail!(trf!("Could not send · {reason}", "发送失败 · {reason}")),
            },
            Some(e)=rx.recv()=>match e{
                Event::Accepted=>status(tr!("Sending…", "正在发送…")),
                Event::Progress(p)=>{
                    let percent=p.sent.saturating_mul(100)/p.total.max(1);
                    if percent>prev{status(&trf!("Sending · {percent}%", "正在发送 · {percent}%"));prev=percent;}
                }
            }
        }
    }
}

// Use the same explicit TLS provider as the protocol library's integration
// tests. A compatible TLS 1.2/1.3 provider must be installed before binding.
#[allow(deprecated)]
pub fn init_tls() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[tokio::test]
    async fn loopback_transfer_asks_and_preserves_bytes() {
        init_tls();
        let src = tempfile::tempdir().unwrap();
        let dst = tempfile::tempdir().unwrap();
        let name = "测试 文件.txt";
        let file = src.path().join(name);
        let data = b"binary\0\x01\x02\x03\n".repeat(4096);
        fs::write(&file, &data).unwrap();
        let opts = Options::new(receiver::Config::new("PlumeDrop"), dst.path().into());
        let (server, mut events) = Receiver::bind(
            "[::1]:0".parse().unwrap(),
            &Identity::generate().unwrap(),
            opts,
        )
        .await
        .unwrap();
        let target = server.local_addr().unwrap();
        let handle = tokio::spawn(server.run());
        let tx = Sender::new(sender::Config::new("Test phone", id().unwrap())).unwrap();
        let peer = tx.discover(target).await.unwrap().unwrap();
        assert_eq!(peer.computer_name, "PlumeDrop");
        let payload = Payload::Files(vec![file]);
        for yes in [false, true] {
            let phase = async {
                while let Some(e) = events.recv().await {
                    match e {
                        ReceiverEvent::Request(req) => {
                            assert_eq!(req.ask.sender_computer_name, "Test phone");
                            assert!(offer_text(&req.ask.offer).contains(name));
                            assert!(fs::read_dir(dst.path()).unwrap().next().is_none());
                            if yes {
                                req.accept();
                            } else {
                                req.decline();
                                return;
                            }
                        }
                        ReceiverEvent::Received { paths, .. } => {
                            assert!(yes);
                            assert_eq!(paths.len(), 1);
                            return;
                        }
                        ReceiverEvent::Failed { reason, .. } => panic!("{reason}"),
                        _ => {}
                    }
                }
                panic!("no request");
            };
            let (r, _) = timeout(Duration::from_secs(6), async {
                tokio::join!(
                    tx.send(target, &payload, RECEIVER_FLAGS | SUPPORTS_DVZIP, None),
                    phase
                )
            })
            .await
            .unwrap();
            if yes {
                assert_eq!(r.unwrap(), Outcome::Delivered);
                assert_eq!(fs::read(dst.path().join(name)).unwrap(), data);
            } else {
                assert_eq!(r.unwrap(), Outcome::Declined);
                assert_eq!(fs::read_dir(dst.path()).unwrap().count(), 0);
            }
        }
        handle.abort();
    }
}
