//! Pictures of the Settings, VPN page and the SSH tunnels page as cards (two entries: one connected, one disabled), at the phone, tablet and desktop sizes,
//! for looking at by eye. Nothing is written unless `IYAKKI_SHOTS` names a folder:
//! `IYAKKI_SHOTS=/some/folder cargo test -p iyakki-apps --test vpn_cards_pictures -- --ignored`.

use iyakki_app_settings_netservices::ports::{LinkState, MemTunnels, MemVpn};
use iyakki_app_settings_netservices::sshtunnels::SshTunnelsPanel;
use iyakki_app_settings_netservices::vpn::VpnPanel;
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::raster::RasterCanvas;
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::R;

struct One<P: SettingsPanel>(P);

impl<P: SettingsPanel> UiApp for One<P> {
    fn id(&self) -> &'static str {
        "settings"
    }
    fn title(&self) -> String {
        self.0.title()
    }
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.0.event(ev, cx)
    }
    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        self.0.view(canvas, cx)
    }
}

fn shot<P: SettingsPanel>(p: P, w: u32, h: u32, scale: f32, path: &std::path::Path, open: &str) {
    let mut host = Host::new(One(p), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&["settings"])), Box::new(MemWallpaper::default()));
    host.text_scale = scale;
    host.resize(w as f32, h as f32);
    if !open.is_empty() {
        let l = host.record();
        let a = l.ops.iter().find_map(|o| if let iyakki_ui_sdk::list::Op::Hit(_, x) = o { (x.name == open && x.action != 0).then_some(x.action) } else { None });
        if let Some(a) = a {
            host.event(&UiEvent::Action(a));
        }
    }
    let mut g = Gfx::new(w, h);
    host.draw(&mut RasterCanvas::new(&mut g, R::new(0.0, 0.0, w as f32, h as f32), 1.0));
    g.save_png(path).unwrap();
}

#[test]
#[ignore]
fn write_the_pictures() {
    // the folder named by IYAKKI_SHOTS, else ~/iyakki-work/vpn-cards when it exists (a build host cannot be given the variable)
    let home = std::env::var("HOME").unwrap_or_default(); // home-ok: read only to see whether a pictures folder exists; nothing is written unless the person made that folder or set IYAKKI_SHOTS
    let Some(out) = std::env::var("IYAKKI_SHOTS").ok().or_else(|| std::path::Path::new(&home).join("iyakki-work/vpn-cards").is_dir().then(|| format!("{home}/iyakki-work/vpn-cards"))) else { return };
    let out = std::path::PathBuf::from(out);
    std::fs::create_dir_all(&out).unwrap();
    for (name, w, h) in [("phone-360x740", 360u32, 740u32), ("tablet-800x480", 800, 480), ("desktop-1280x720", 1280, 720)] {
        let v = MemVpn::new();
        let mut a = MemVpn::office();
        a.id = "v1".into();
        a.name = "nord1".into();
        a.enabled = true;
        a.state = LinkState::Connected("46 s".into());
        a.status_line = "connected 46 s".into();
        a.traffic = Some("received 1.2 MB, sent 300 KB".into());
        v.put(a);
        let mut b = MemVpn::office();
        b.id = "v2".into();
        b.name = "nord2".into();
        b.kind = "OpenVPN".into();
        v.put(b);
        shot(VpnPanel::new(Box::new(v.clone())), w, h, 1.0, &out.join(format!("vpn-cards-{name}.png")), "");
        shot(VpnPanel::new(Box::new(v.clone())), w, h, 1.0, &out.join(format!("vpn-cards-{name}-expanded.png")), "nord1");
        shot(VpnPanel::new(Box::new(v)), w, h, 2.0, &out.join(format!("vpn-cards-{name}-text2x.png")), "");
        let t = MemTunnels::new();
        t.put(MemTunnels::wiki());
        let mut s = MemTunnels::wiki();
        s.id = "t2".into();
        s.name = "Docs proxy".into();
        s.socks = true;
        s.enabled = false;
        s.state = LinkState::Disabled;
        s.status_line = "disabled".into();
        s.local_port = 18081;
        t.put(s);
        shot(SshTunnelsPanel::new(Box::new(t)), w, h, 1.0, &out.join(format!("ssh-cards-{name}.png")), "");
    }
}
