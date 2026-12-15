//! Settings, Remote access in the rows style (docs/development/UX-SETTINGS-AUDIT-2026-12-03.md): the web service and the SFTP server are one group each
//! with the switch on the heading and one row per setting, the machines are rows, no paragraph of help and no row of eight buttons; the old keys and the
//! audit lines stay; three sizes and text 1x and 3x.

use super::kit_tests::*;
use crate::ports::*;
use crate::remote::{set, RemotePanel, Section, KEYWORDS};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::list::{DisplayList, Op};
use std::rc::Rc;

type H = iyakki_ui_sdk::host::Host<PanelApp<RemotePanel>>;

fn remote() -> (MemRemote, H) {
    let m = MemRemote::new();
    let p = RemotePanel::new(Rc::new(m.clone()), "remote", "Remote access", KEYWORDS, &[Section::Web, Section::Sftp, Section::Machines, Section::Connect, Section::Modes]);
    let h = host(p, TALL);
    (m, h)
}

fn hit(l: &DisplayList, name: &str) -> Option<(Role, String, u32)> {
    l.ops.iter().find_map(|o| if let Op::Hit(_, x) = o { (x.name == name && x.action != 0).then(|| (x.role, x.value.clone(), x.action)) } else { None })
}

#[test]
fn the_web_service_is_one_switch_on_a_heading_with_a_port_row_and_no_paragraph_of_help() {
    let (m, mut h) = remote();
    let l = h.record();
    let sw = hit(&l, "Use this desktop from a browser").expect("the switch on the heading");
    assert_eq!((sw.0, sw.1.as_str()), (Role::Switch, "off"));
    for gone in ["Serve this desktop to browsers", "Stop serving this desktop", "Change port"] {
        assert!(!names(&l).iter().any(|n| n == gone), "{gone} is not a loose button any more: {:?}", names(&l));
    }
    assert!(names(&l).iter().any(|n| n.starts_with("Port")), "{:?}", names(&l));
    assert!(has_text(&l, "Off: nothing listens"));
    assert!(!has_text(&l, "Switch this on to open this desktop in a browser on another computer or tablet"), "the paragraph is gone");
    assert!(!has_text(&l, "Turn it off when you are done. The firewall port is opened for the local networks only while it is on"), "the second paragraph is gone");
    tap(&mut h, "Use this desktop from a browser");
    assert!(m.web_now().on);
    let l = h.record();
    assert!(has_text(&l, "https://192.168.1.20:8443") && has_text(&l, "AA:BB:CC:DD:EE:FF:00:11"));
}

#[test]
fn the_sftp_server_is_one_switch_on_a_heading_and_every_setting_is_a_row() {
    let (m, mut h) = remote();
    let l = h.record();
    let sw = hit(&l, "SFTP file server").expect("the switch on the heading");
    assert_eq!((sw.0, sw.1.as_str()), (Role::Switch, "off"));
    for gone in ["Start SFTP", "Stop SFTP", "SFTP accounts", "SFTP password login", "Add SFTP key", "Remove SFTP key", "SFTP time limit", "Copy host key fingerprint"] {
        assert!(!names(&l).iter().any(|n| n == gone), "{gone} is not a loose button any more: {:?}", names(&l));
    }
    for row in ["Accounts", "Password login", "Add a key", "Remove a key", "Stops by itself", "Host key fingerprint"] {
        assert!(names(&l).iter().any(|n| n == row || n.starts_with(&format!("{row}:"))), "{row}: {:?}", names(&l));
    }
    m.put_sftp_key("admin", "SHA256:aaaa");
    tap(&mut h, "SFTP file server");
    assert!(h.app.p.asking() && h.app.p.question().unwrap().contains("It opens port 2222 to the local network only."));
}

#[test]
fn the_remote_rows_fit_at_360_wide_and_at_three_times_the_text() {
    for size in [(360, 740), (800, 480), (1280, 720)] {
        for scale in [1.0, 3.0] {
            let m = MemRemote::new();
            let p = RemotePanel::new(Rc::new(m), "remote", "Remote access", KEYWORDS, &[Section::Web, Section::Sftp, Section::Machines]);
            let mut h = scaled(p, size, scale);
            let l = h.record();
            assert!(big_enough(&l), "{size:?} {scale}x");
            for o in &l.ops {
                if let Op::Hit(r, x) = o {
                    if x.action != 0 {
                        assert!(r.x >= -0.5 && r.x + r.w <= size.0 as f32 + 0.5, "{size:?} {scale}x: {} runs off the side", x.name);
                    }
                }
            }
        }
    }
    let _ = set;
}

// ---- Connect a client and Remote client mode (second part), test first 2026-12-06 ----

#[test]
fn connect_a_client_is_one_switch_on_a_heading_and_no_paragraph_and_the_client_mode_is_radio_rows() {
    let (m, mut h) = remote();
    let l = h.record();
    let sw = hit(&l, "Connect a client (EXPERIMENTAL)").expect("the switch on the heading");
    assert_eq!((sw.0, sw.1.as_str()), (Role::Switch, "off"));
    assert!(!has_text(&l, "A browser page, a window program or a phone can show this desktop and send input."), "{:?}", l.texts());
    assert!(!has_text(&l, "How another computer shows this one: Frame (simple pages, little data)"), "the mode paragraph is gone");
    assert!(names(&l).iter().any(|n| n == "My sign-ins: Frame") && names(&l).iter().any(|n| n == "Machine default: Frame"), "{:?}", names(&l));
    tap(&mut h, "Connect a client (EXPERIMENTAL)");
    assert!(m.connect_on());
}
