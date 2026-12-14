use crate::{Event, post};
use ksni::{MenuItem, menu::StandardItem};
use plumedrop::{tr, trf};

pub struct Tray {
    pub name: String,
    pub status: String,
    pub busy: bool,
}
fn button(label: &str, action: &'static str, icon: &str, enabled: bool) -> MenuItem<Tray> {
    StandardItem {
        label: label.into(),
        enabled,
        icon_name: icon.into(),
        activate: Box::new(move |_| post(Event::Action(action.into()))),
        ..Default::default()
    }
    .into()
}
fn paper_plane(active: bool) -> Vec<ksni::Icon> {
    use resvg::{tiny_skia, usvg};
    let svg = usvg::Tree::from_data(
        include_bytes!("../assets/tray.svg"),
        &usvg::Options::default(),
    )
    .unwrap();
    [22, 44]
        .into_iter()
        .map(|n| {
            let mut buf = tiny_skia::Pixmap::new(n, n).unwrap();
            let scale = n as f32 / 24.;
            resvg::render(
                &svg,
                tiny_skia::Transform::from_scale(scale, scale),
                &mut buf.as_mut(),
            );
            let mut data = buf.take();
            for p in data.chunks_exact_mut(4) {
                let a = p[3];
                let color = if active {
                    [a, 86, 237, 199]
                } else {
                    [a, 255, 255, 255]
                };
                p.copy_from_slice(&color);
            }
            ksni::Icon {
                width: n as i32,
                height: n as i32,
                data,
            }
        })
        .collect()
}
impl ksni::Tray for Tray {
    const MENU_ON_ACTIVATE: bool = true;
    fn id(&self) -> String {
        "plumedrop".into()
    }
    fn title(&self) -> String {
        tr!("PlumeDrop", "羽传 · PlumeDrop").into()
    }
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        paper_plane(self.busy)
    }
    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: tr!("PlumeDrop", "羽传").into(),
            description: self.status.clone(),
            ..Default::default()
        }
    }
    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut m = vec![
            button(
                &trf!(
                    "PlumeDrop   ·   {}",
                    "羽传   ·   {}",
                    self.name.replace('_', "__")
                ),
                "show",
                "plumedrop",
                true,
            ),
            button(&self.status, "show", "", false),
            MenuItem::Separator,
        ];
        if self.busy {
            m.push(button(
                tr!("Stop Sharing", "停止传输"),
                "stop",
                "media-playback-stop-symbolic",
                true,
            ));
        } else {
            m.push(button(
                tr!("Receive for 10 Minutes", "开启接收 10 分钟"),
                "ten",
                "alarm-symbolic",
                true,
            ));
            m.push(button(
                tr!("Keep Receiving", "持续接收"),
                "continuous",
                "network-wireless-symbolic",
                true,
            ));
            m.push(button(
                tr!("Send File…", "发送文件…"),
                "send",
                "document-send-symbolic",
                true,
            ));
        }
        m.extend([
            MenuItem::Separator,
            button(
                tr!("Open Download Folder", "打开接收文件夹"),
                "folder",
                "folder-download-symbolic",
                true,
            ),
            button(
                tr!("Settings…", "设置…"),
                "settings",
                "preferences-system-symbolic",
                !self.busy,
            ),
            MenuItem::Separator,
            button(
                tr!("Quit PlumeDrop", "退出羽传"),
                "quit",
                "application-exit-symbolic",
                true,
            ),
        ]);
        m
    }
}
