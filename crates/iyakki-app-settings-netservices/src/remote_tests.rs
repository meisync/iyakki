//! The Remote access set on the in-memory port: four panels over one port (the web service, Connect a client, Machines for flows and the SFTP server).
//! The web switch refuses to start without an administrator account with a password and is audited; the SFTP server asks before it starts and before
//! account passwords are allowed; keys are public lines only; the one-time link is on the page with its QR code and never in the audit; devices are
//! revoked and their permissions switched; a machine holds the NAME of a vault entry, never a token; everything is for administrators; the four pages
//! draw at five sizes at both text sizes and answer a finger.

use std::rc::Rc;

use super::kit_tests::*;
use crate::ports::*;
use crate::remote::{set, RemotePanel, Section, KEYWORDS, KEYWORDS_CONNECT};
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;

type H = iyakki_ui_sdk::host::Host<PanelApp<RemotePanel>>;

fn panel(m: &MemRemote, id: &'static str, title: &'static str, keywords: &'static str, sections: &'static [Section]) -> RemotePanel {
    RemotePanel::new(Rc::new(m.clone()), id, title, keywords, sections)
}

fn all(m: &MemRemote) -> RemotePanel {
    panel(m, "remote", "Remote access", KEYWORDS, &[Section::Web, Section::Sftp, Section::Machines, Section::Connect, Section::Modes])
}

fn remote() -> (MemRemote, H) {
    let m = MemRemote::new();
    let h = host(all(&m), TALL);
    (m, h)
}

fn status(h: &H) -> String {
    h.app.p.status().map(|s| s.1.clone()).unwrap_or_default()
}

fn phone() -> Device {
    Device { id: "d1".into(), name: "Maria's phone".into(), by: "admin".into(), last_seen: "5 min ago".into(), active: true, online: false }
}

fn audits(m: &MemRemote) -> Vec<String> {
    m.audit_log().into_iter().map(|(a, _)| a).collect()
}

#[test]
fn the_set_is_five_panels_over_one_port_four_for_administrators_and_the_mode_picker_for_everyone() {
    let ps = set(Rc::new(MemRemote::new()));
    assert_eq!(ps.iter().map(|p| p.id()).collect::<Vec<_>>(), ["remote", "connect", "machines", "sftp", "clientmode"]);
    assert_eq!(ps[0].aliases(), ["webaccess"]);
    assert_eq!(ps[4].aliases(), ["remotemode", "clientmodes"]);
    for p in &ps {
        // F-SDK-1750: the mode picker alone is for everyone (a person chooses their own sign-ins' mode); the rest stay administrators'
        assert_eq!(p.gate().admin_only, p.id() != "clientmode", "{}", p.id());
        assert!(!p.gate().hidden_in_cloud, "{}", p.id());
        assert_eq!((p.port(), p.area()), ("RemotePort", "netservices"), "{}", p.id());
        assert!(!p.keywords().is_empty() && !p.title().is_empty(), "{}", p.id());
    }
    assert!(ps[0].keywords().contains("vnc") && ps[1].keywords().contains("revoke"));
    let names = |i: usize| ps[i].tool_specs().into_iter().map(|t| (t.name, t.ask)).collect::<Vec<_>>();
    assert_eq!(names(0), vec![("web_access_status".to_string(), false), ("web_access_stop".to_string(), true), ("remote_mode_status".to_string(), false), ("remote_mode_set".to_string(), true)], "the web page has a status and a stop tool, the mode picker two");
    assert_eq!(names(1).iter().map(|t| t.0.as_str()).collect::<Vec<_>>(), ["client_devices", "client_discovery", "client_discovery_set", "client_device_revoke", "client_device_permission", "client_device_role", "client_keep_days", "client_keep_days_set", "client_device_signout"]);
    assert_eq!(names(2).iter().map(|t| t.0.as_str()).collect::<Vec<_>>(), ["remote_machines", "remote_machine_add", "remote_machine_remove"]);
    assert_eq!(names(3).iter().map(|t| t.0.as_str()).collect::<Vec<_>>(), ["sftp_status", "sftp_set"]);
    assert!(!names(1)[0].1 && names(1)[2].1 && !names(2)[0].1 && names(2)[2].1 && !names(3)[0].1 && names(3)[1].1);
    assert_eq!(ps[0].summary().unwrap(), "Off: nothing listens, no browser can reach this desktop");
    assert_eq!(ps[1].summary().unwrap(), "0 devices enrolled");
    assert_eq!(names(4), names(0)[2..].to_vec(), "the mode page offers the two mode tools");
    assert!(ps[4].keywords().contains("my browser") && ps[4].summary().unwrap().starts_with("Machine default: "), "{}", ps[4].summary().unwrap());
}

#[test]
fn a_person_who_is_not_an_administrator_sees_the_mode_page_alone_and_changes_only_their_own_choice() {
    let m = MemRemote::new();
    m.set_admin(false);
    let mut h = host(panel(&m, "clientmode", "Remote client mode", crate::remote::KEYWORDS_MODE, &[Section::Modes]), TALL);
    let l = h.record();
    assert!(has_text(&l, "Remote client mode (EXPERIMENTAL)") && has_text(&l, "Your own choice: none"), "the page is there for a person who is not an administrator");
    assert!(!has_text(&l, "What this exposes") && !has_text(&l, "Certificate fingerprint") && !has_text(&l, "SFTP file server") && !has_text(&l, "Add a machine"), "no other section of Remote access");
    assert!(has_text(&l, "Only administrators can change the machine's default; your own choice is yours."));
    assert!(!has_text(&l, "Machine default: Frame"), "no button for the machine's default");
    key(&mut h, 'v');
    assert_eq!(m.modes_now().person.as_deref(), Some("frame"), "{}", status(&h));
    let default_before = m.modes_now().machine_default;
    key(&mut h, 'V');
    assert_eq!(m.modes_now().machine_default, default_before, "the machine's default stays an administrator's");
    assert!(status(&h).contains("Only administrators can change this."), "{}", status(&h));
    key(&mut h, 'e');
    assert!(!m.web_now().on, "no web switch on this page, whoever presses e");
}

#[test]
fn serving_the_desktop_is_off_by_default_audited_and_shows_the_addresses_and_the_fingerprint() {
    let (m, mut h) = remote();
    let l = h.record();
    assert!(has_text(&l, "Off: nothing listens") && !has_text(&l, "Certificate fingerprint"));
    key(&mut h, 'e');
    assert!(m.web_now().on && status(&h).contains("Serving this desktop to browsers: open https://iyakki-30ed15.local:8443.") && status(&h).contains("Press e again to stop."));
    assert_eq!(m.audit_log(), vec![("settings.web_access".to_string(), "on (port 8443, HTTPS)".to_string())]);
    let l = h.record();
    assert!(has_text(&l, "https://192.168.1.20:8443") && has_text(&l, "Your browser warns once because this computer made its own certificate.") && has_text(&l, "AA:BB:CC:DD:EE:FF:00:11"));
    assert!(has_text(&l, "What this exposes"));
    press(&mut h, UiKey::Enter);
    assert!(!m.web_now().on && status(&h).contains("No longer serving this desktop to browsers"));
    assert_eq!(m.audit_log()[1], ("settings.web_access".to_string(), "off (port 8443, HTTPS)".to_string()));
}

#[test]
fn it_refuses_to_start_when_no_administrator_could_sign_in_and_says_why_on_the_page_too() {
    let (m, mut h) = remote();
    m.set_has_admin_password(false);
    assert!(has_text(&h.record(), "There is no administrator account with a password on this machine"));
    key(&mut h, 'e');
    assert!(!m.web_now().on && !h.app.p.status().unwrap().0 && status(&h).contains("Make one in Settings, Account first."));
    assert!(m.audit_log().is_empty(), "nothing was done, so nothing is recorded");
}

#[test]
fn the_port_for_browsers_is_checked_and_audited() {
    let (m, mut h) = remote();
    key(&mut h, 'p');
    assert_eq!(h.app.p.form().unwrap().value(0), "8443");
    fill(&mut h, &[F::T("0")]);
    assert!(h.app.p.form_open() && status(&h).contains("The port is a number from 1024 to 65535"), "{}", status(&h));
    for _ in 0..5 {
        press(&mut h, UiKey::Backspace);
    }
    fill(&mut h, &[F::T("9443")]);
    assert!(!h.app.p.form_open() && m.web_now().port == 9443 && status(&h).contains("The port for browsers is 9443. It is used when you switch the service on."), "{}", status(&h));
    assert_eq!(m.audit_log(), vec![("settings.web_access.port".to_string(), "9443".to_string())]);
}

#[test]
fn the_sftp_server_asks_before_it_starts_and_stops_at_once() {
    let (m, mut h) = remote();
    key(&mut h, 'F');
    assert!(!h.app.p.asking() && status(&h).contains("Not started: nobody could log in"), "{}", status(&h));
    m.put_sftp_key("admin", "SHA256:aaaa");
    key(&mut h, 'F');
    assert!(h.app.p.asking() && h.app.p.question().unwrap().contains("It opens port 2222 to the local network only."));
    press(&mut h, UiKey::Esc);
    assert!(!m.sftp_now().running);
    key(&mut h, 'F');
    press(&mut h, UiKey::Enter);
    assert!(m.sftp_now().running && status(&h).contains("The SFTP server is on at port 2222."), "{}", status(&h));
    let l = h.record();
    assert!(has_text(&l, "sftp -P 2222 NAME@192.168.1.20") && has_text(&l, "SHA256:hostkeyfingerprint (Ed25519)"));
    tap(&mut h, "SFTP file server");
    assert!(!m.sftp_now().running && status(&h).contains("The SFTP server is stopped and its firewall opening is closed."));
}

#[test]
fn account_passwords_for_sftp_need_the_card_and_keys_are_public_lines_only() {
    let (m, mut h) = remote();
    key(&mut h, 'W');
    assert!(h.app.p.asking() && h.app.p.question().unwrap().contains("Anyone on the local network could then try to guess a password"));
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert!(m.sftp_now().password_login);
    key(&mut h, 'W');
    assert!(!m.sftp_now().password_login && !h.app.p.asking(), "switching it off needs no card");
    assert_eq!(m.audit_log(), vec![("sftp.password_login".to_string(), "on".to_string()), ("sftp.password_login".to_string(), "off".to_string())]);
    // keys
    key(&mut h, 'K');
    fill(&mut h, &[F::S, F::T("-----BEGIN OPENSSH PRIVATE KEY-----")]);
    assert!(h.app.p.form_open() && status(&h).contains("That is not a public key line. Never paste a private key."), "{}", status(&h));
    assert!(!m.audit_log().iter().any(|(a, _)| a == "sftp.key_add"));
    press(&mut h, UiKey::Esc);
    key(&mut h, 'K');
    fill(&mut h, &[F::T("Bad Name"), F::T("ssh-ed25519 AAAAC3Nza maria@laptop")]);
    assert!(status(&h).contains("The account must be a name"), "{}", status(&h));
    press(&mut h, UiKey::Esc);
    key(&mut h, 'K');
    fill(&mut h, &[F::S, F::T("ssh-ed25519 AAAAC3Nzabcdefghij maria@laptop")]);
    assert!(!h.app.p.form_open() && status(&h).contains("added for admin"), "{}", status(&h));
    assert!(m.sftp_now().keys[0].1.len() == 1 && m.audit_log().iter().any(|(a, d)| a == "sftp.key_add" && d.starts_with("admin ")));
    let fp = m.sftp_now().keys[0].1[0].clone();
    key(&mut h, 'R');
    fill(&mut h, &[F::S, F::T(Box::leak(fp.into_boxed_str()))]);
    assert!(m.sftp_now().keys[0].1.is_empty() && status(&h).contains("Key removed for admin."));
}

#[test]
fn accounts_the_time_limit_and_the_host_key_copy() {
    let (m, mut h) = remote();
    key(&mut h, 'U');
    assert_eq!(h.app.p.form().unwrap().value(0), "admin");
    fill(&mut h, &[F::T(", maria")]);
    assert_eq!(m.sftp_now().users, vec!["admin".to_string(), "maria".to_string()]);
    assert!(status(&h).contains("SFTP accounts allowed: admin, maria."));
    key(&mut h, 'T');
    assert!(status(&h).contains("for 8 hours") && m.audit_log().iter().any(|(a, d)| a == "sftp.expiry" && d == "for 8 hours"));
    key(&mut h, 'C');
    assert!(status(&h).contains("The host key is made when the server first starts") && m.clipboard().is_empty());
    m.put_sftp_key("admin", "SHA256:aaaa");
    key(&mut h, 'F');
    press(&mut h, UiKey::Enter);
    key(&mut h, 'C');
    assert_eq!(m.clipboard(), vec!["SHA256:hostkeyfingerprint".to_string()]);
}

#[test]
fn machines_for_flows_hold_the_name_of_a_vault_entry_never_a_token() {
    let m = MemRemote::new();
    let mut h = host(panel(&m, "machines", "Machines for flows", crate::remote::KEYWORDS_MACHINES, &[Section::Machines]), TALL);
    assert!(has_text(&h.record(), "No machine is saved."));
    key(&mut h, 'M');
    fill(&mut h, &[F::T("lab"), F::S, F::T("lab token"), F::S]);
    assert!(h.app.p.form_open() && status(&h).contains("give the NAME of the vault entry that holds the token"), "{}", status(&h));
    press(&mut h, UiKey::Up);
    for _ in 0..9 {
        press(&mut h, UiKey::Backspace);
    }
    fill(&mut h, &[F::T("lab-token"), F::S]);
    assert!(!h.app.p.form_open());
    assert_eq!(m.machines(), vec![Machine { name: "lab".into(), url: "https://".into(), token: "lab-token".into(), private_ca: false }]);
    assert!(has_text(&h.record(), "Sign-in key kept in your vault as lab-token"), "the machine row says the new words");
    // the address field was left as "https://": a real address next time
    key(&mut h, 'M');
    fill(&mut h, &[F::T("lab2"), F::T("lab2.local:8443"), F::T("lab-token"), F::T("-----BEGIN PRIVATE KEY-----")]);
    assert!(h.app.p.form_open() && status(&h).contains("That is a private key"), "{}", status(&h));
    press(&mut h, UiKey::Esc);
    key(&mut h, 'X');
    assert_eq!(h.app.p.form().unwrap().value(0), "lab");
    fill(&mut h, &[F::S]);
    assert!(m.machines().is_empty() && status(&h).contains("Forgot the machine lab."));
    assert_eq!(m.audit_log().iter().map(|(a, d)| (a.as_str(), d.as_str())).collect::<Vec<_>>(), [("flow.remote_machine", "saved lab https://"), ("flow.remote_machine", "removed lab")]);
    key(&mut h, 'X');
    fill(&mut h, &[F::T("x")]);
    assert!(h.app.p.form_open() && status(&h).contains("No machine has that name."));
}

#[test]
fn connect_a_client_is_off_until_switched_on_and_the_one_time_link_is_on_the_page_with_its_qr_code_but_never_in_the_audit() {
    let m = MemRemote::new();
    let mut h = host(panel(&m, "connect", "Connect a client", KEYWORDS_CONNECT, &[Section::Connect]), TALL);
    let l = h.record();
    assert!(has_text(&l, "Client connections: off, the endpoint answers nothing") && has_text(&l, "Connect a client (EXPERIMENTAL)"));
    key(&mut h, 'l');
    assert!(status(&h).contains("Switch client connections on first (k)."));
    key(&mut h, 'k');
    assert!(m.connect_on() && status(&h).contains("Client connections (experimental) are on."));
    key(&mut h, 'l');
    let l = h.record();
    // the link is in a dialog now (F-SET-130): the lines of its address are put together
    assert!(has_text(&l, "One-time link, works once, 10 min left") && l.texts().join("").contains("https://iyakki-30ed15.local:8443/c#one-time-token") && has_text(&l, "QR code of the one-time link"));
    assert!(l.texts().join(" ").contains("Share this link only with the device you want to add.") && has_text(&l, "You add a device once with a one-time link, then it proves itself with a key."));
    assert_eq!(h.app.p.link().map(|l| l.minutes_left), Some(10));
    assert_eq!(m.audit_log(), vec![("settings.client_endpoint".to_string(), "on".to_string()), ("settings.client_link".to_string(), "one-time, 10 min".to_string())]);
    assert!(!m.audit_log().iter().any(|(_, d)| d.contains("one-time-token") || d.contains("https://")), "the link is never in the audit");
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay, "Esc closes the dialog with the code first");
    key(&mut h, 'k');
    assert!(h.app.p.link().is_none() && status(&h).contains("Client connections are off"));
    assert!(!has_text(&h.record(), "one-time-token"));
}

#[test]
fn a_device_is_chosen_by_a_tap_and_revoked_and_its_permissions_and_role_are_switched_and_audited() {
    let m = MemRemote::new();
    m.put_device(phone(), &[("sound", false), ("clipboard", true), ("cameras", false), ("camera", false), ("microphone", false)]);
    m.put_device(Device { id: "d2".into(), name: "Tablet".into(), by: "admin".into(), last_seen: "2 days ago".into(), active: true, online: false }, &[("sound", false)]);
    let mut h = host(panel(&m, "connect", "Connect a client", KEYWORDS_CONNECT, &[Section::Connect]), TALL);
    key(&mut h, 'k');
    let l = h.record();
    assert!(has_text(&l, "Maria's phone") && has_text(&l, "Enrolled by admin, last seen 5 min ago") && has_text(&l, "Tablet"));
    tap(&mut h, "Tablet");
    assert_eq!(h.app.p.permissions_of(), Some("d2"), "touching a tile opens its permissions");
    assert!(has_text(&h.record(), "On lets the device ask for this.") && has_text(&h.record(), "The clipboard, camera and microphone still ask on this computer each time."));
    key(&mut h, 'd');
    assert!(h.app.p.permissions_of().is_none(), "the old key d closes them");
    tap(&mut h, "Maria's phone");
    assert_eq!(h.app.p.permissions_of(), Some("d1"));
    let l = h.record();
    assert!(has_text(&l, "Role of Maria's phone: viewer, it only watches.") && has_text(&l, "2. clipboard: on") && has_text(&l, "1. sound: off"));
    key(&mut h, '1');
    assert!(m.permissions("d1")[0].on && status(&h).contains("Maria's phone may now ask to use sound."), "{}", status(&h));
    key(&mut h, '2');
    assert!(!m.permissions("d1")[1].on && status(&h).contains("may no longer use clipboard."));
    key(&mut h, 'r');
    assert_eq!(m.role("d1").0, "listener");
    tap(&mut h, "Next role");
    assert_eq!(m.role("d1").0, "presenter");
    key(&mut h, 'x');
    assert!(h.app.p.asking() && m.devices()[0].active, "x asks first now (F-SET-132)");
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert!(!m.devices()[0].active && status(&h).contains("Maria's phone is revoked: it cannot connect again"), "{}", status(&h));
    assert!(h.app.p.permissions_of().is_none(), "a revoked device's permissions are taken off the page");
    assert!(has_text(&h.record(), "Maria's phone   revoked"));
    let log = audits(&m);
    assert_eq!(log, ["settings.client_endpoint", "settings.client_permission", "settings.client_permission", "settings.client_role", "settings.client_role", "settings.client_revoke"]);
    assert!(m.audit_log()[1].1.starts_with("sound on Maria's phone d1"), "{:?}", m.audit_log()[1]);
}

#[test]
fn everything_here_is_for_administrators_and_nothing_is_changed_for_anyone_else() {
    let (m, mut h) = remote();
    m.put_device(phone(), &[("sound", false)]);
    m.set_admin(false);
    for c in ['e', 'p', 'F', 'U', 'W', 'K', 'R', 'T', 'C', 'M', 'X', 'k', 'l', 'x', 'd'] {
        key(&mut h, c);
        assert!(status(&h).contains("Only administrators can change this."), "{c}: {}", status(&h));
        assert!(!h.app.p.form_open() && !h.app.p.asking(), "{c}");
    }
    assert!(m.audit_log().is_empty() && !m.web_now().on && !m.connect_on() && m.devices()[0].active);
    assert!(has_text(&h.record(), "Only administrators can change this."));
}

#[test]
fn a_busy_service_is_said_in_the_reply_and_on_the_page() {
    let (m, mut h) = remote();
    m.set_busy(Some("The web service is busy: try again in a moment."));
    assert!(has_text(&h.record(), "The web service is busy"));
    key(&mut h, 'e');
    assert!(!h.app.p.status().unwrap().0 && status(&h).contains("The web service is busy") && !m.web_now().on);
    assert!(m.audit_log().is_empty());
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

#[test]
fn the_pages_draw_at_five_sizes_and_both_text_sizes_and_every_control_answers_a_finger() {
    let make = |i: usize| {
        let m = MemRemote::new();
        m.put_device(phone(), &[("sound", false)]);
        m.put_machine(Machine { name: "lab".into(), url: "https://lab.local:8443".into(), token: "lab-token".into(), private_ca: true });
        let m = Rc::new(m);
        // a panel of the set, by position, with the connect part on
        let _ = m.set_connect(true);
        let mut ps = set(m);
        let b: Box<dyn SettingsPanel> = ps.remove(i);
        Wrap(b)
    };
    for (i, word) in [(0, "Use this desktop from a browser"), (1, "Connect a client (EXPERIMENTAL)"), (2, "Add a machine for flows"), (3, "SFTP file server")] {
        at_every_size(&|| make(i), &[word], None);
        touchable(&|| make(i));
    }
    at_every_size(&|| make(0), &["Port"], Some('p'));
    at_every_size(&|| make(2), &["Forget a machine"], Some('M'));
}

/// A panel of the set behind its trait object, so the helpers (which take one panel type) can drive any of the four.
struct Wrap(Box<dyn SettingsPanel>);

impl SettingsPanel for Wrap {
    fn id(&self) -> &'static str {
        self.0.id()
    }
    fn title(&self) -> String {
        self.0.title()
    }
    fn area(&self) -> &'static str {
        self.0.area()
    }
    fn group(&self) -> &'static str {
        self.0.group()
    }
    fn keywords(&self) -> &'static str {
        self.0.keywords()
    }
    fn port(&self) -> &'static str {
        self.0.port()
    }
    fn event(&mut self, ev: &iyakki_ui_sdk::event::UiEvent, cx: &mut iyakki_ui_sdk::cx::UiCx) -> Flow {
        self.0.event(ev, cx)
    }
    fn view(&mut self, canvas: &mut dyn iyakki_ui_sdk::canvas::Canvas, cx: &iyakki_ui_sdk::cx::UiCx) {
        self.0.view(canvas, cx)
    }
}

// ---- the remote client mode picker (F-SDK-1424, experimental)

#[test]
fn the_page_shows_the_modes_labelled_experimental_with_the_reason_a_mode_is_not_ready() {
    let (m, mut h) = remote();
    m.put_mode_ready("frame", false, "mode_not_built", "the frame is not built into this image");
    let l = h.record();
    assert!(has_text(&l, "Remote client mode (EXPERIMENTAL)"), "labelled");
    assert!(has_text(&l, "Machine default: Screen picture") && has_text(&l, "Your own choice: none, you follow the machine default") && has_text(&l, "Served now: Screen picture"));
    assert!(has_text(&l, "Frame: not ready (mode_not_built): the frame is not built into this image"), "a mode that is not ready is shown, not hidden");
    assert!(has_text(&l, "Screen picture: ready.") && has_text(&l, "Experimental, off by default.") && has_text(&l, "How another computer shows this one"));
    assert!(has_text(&l, "Every change is logged with the old and the new setting."));
}

#[test]
fn v_changes_the_persons_own_choice_through_the_core_which_audits_old_and_new_and_a_refusal_changes_nothing() {
    let (m, mut h) = remote();
    key(&mut h, 'v');
    // the person follows the machine default, so the next word is frame
    assert_eq!(m.modes_now().person.as_deref(), Some("frame"), "{}", status(&h));
    assert!(status(&h).contains("your own choice is now frame"), "{}", status(&h));
    for want in [Some("pixel"), Some("browser"), None] {
        key(&mut h, 'v');
        assert_eq!(m.modes_now().person.as_deref(), want);
    }
    assert_eq!(m.audit_log().iter().map(|(a, d)| format!("{a} {d}")).collect::<Vec<_>>(), vec!["remote.mode.set own choice machine default -> frame", "remote.mode.set own choice frame -> pixel", "remote.mode.set own choice pixel -> browser", "remote.mode.set own choice browser -> default"]);
    m.refuse_next("the core says no");
    key(&mut h, 'v');
    assert!(status(&h).contains("the core says no") && !h.app.p.status().unwrap().0, "{}", status(&h));
    assert_eq!(m.modes_now().person, None, "a refused change changes nothing");
    assert_eq!(m.audit_log().len(), 4, "and writes no line");
}

#[test]
fn the_machine_default_is_for_administrators_and_a_person_who_is_not_one_cannot_change_it() {
    let (m, mut h) = remote();
    key(&mut h, 'V');
    assert_eq!(m.modes_now().machine_default, "browser", "the next word after pixel is browser");
    assert_eq!(m.audit_log().last().unwrap().1, "machine default pixel -> browser");
    m.set_admin(false);
    key(&mut h, 'V');
    assert_eq!(m.modes_now().machine_default, "browser");
    assert!(status(&h).contains("Only administrators can change this."), "{}", status(&h));
    let n = m.audit_log().len();
    key(&mut h, 'v');
    assert_eq!(m.audit_log().len(), n + 1, "a person's own choice is still theirs to make");
}

#[test]
fn a_core_that_serves_no_picker_says_so_on_the_page_instead_of_a_made_up_state() {
    let (m, mut h) = remote();
    m.set_modes_unavailable(Some("this core serves no picker"));
    let l = h.record();
    assert!(has_text(&l, "The remote client modes are not available: this core serves no picker") && !has_text(&l, "Machine default:"));
    key(&mut h, 'v');
    assert_eq!(m.modes_now().person, None, "nothing was guessed");
}

#[test]
fn a_device_with_more_permissions_than_the_page_draws_says_how_many_are_not_shown() {
    let m = MemRemote::new();
    let perms: Vec<(String, bool)> = (1..=15).map(|i| (format!("p{i}"), false)).collect();
    let refs: Vec<(&str, bool)> = perms.iter().map(|(n, on)| (n.as_str(), *on)).collect();
    m.put_device(phone(), &refs);
    let mut h = host(panel(&m, "connect", "Connect a client", KEYWORDS_CONNECT, &[Section::Connect]), TALL);
    key(&mut h, 'k');
    tap(&mut h, "Maria's phone");
    let l = h.record();
    assert!(has_text(&l, "12. p12: off"), "the twelfth permission is drawn");
    assert!(!has_text(&l, "13. p13: off"), "the thirteenth is not drawn on this page");
    assert!(has_text(&l, "3 permissions not shown"), "the cut-off is said, not silent");
    key(&mut h, '1');
    assert!(m.permissions("d1")[0].on, "the keys still switch the first five");
}

#[test]
fn a_device_whose_permissions_all_fit_says_nothing_is_not_shown() {
    let m = MemRemote::new();
    m.put_device(phone(), &[("sound", false), ("clipboard", true)]);
    let mut h = host(panel(&m, "connect", "Connect a client", KEYWORDS_CONNECT, &[Section::Connect]), TALL);
    key(&mut h, 'k');
    tap(&mut h, "Maria's phone");
    let l = h.record();
    assert!(has_text(&l, "2. clipboard: on"));
    assert!(!has_text(&l, "not shown"), "no cut-off line when nothing is cut off");
}

// ---- F-SDK-2900 (lane W4-W2, 2026-12-02, test first): each page of the set runs its own tools ----

#[test]
fn the_connect_tools_list_the_clients_switch_a_permission_or_revoke_one_with_the_pages_audit_lines_and_leave_the_role_that_only_goes_round() {
    let m = MemRemote::new();
    m.put_device(phone(), &[("sound", false), ("clipboard", true)]);
    let mut p = panel(&m, "connect", "Connect a client", KEYWORDS_CONNECT, &[Section::Connect]);
    assert!(p.runs_tools());
    let said = p.run_tool("client_devices", "{}").unwrap();
    assert!(said.contains("Maria's phone") && said.contains("d1") && said.contains("5 min ago"), "{said}");
    p.run_tool("client_device_permission", r#"{"id":"d1","permission":"sound","on":true}"#).unwrap();
    assert!(m.permissions("d1")[0].on);
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.client_permission" && d.contains("sound on") && d.contains("d1")), "{:?}", m.audit_log());
    let n = m.audit_log().len();
    assert!(p.run_tool("client_device_permission", r#"{"id":"d1","permission":"sound","on":true}"#).unwrap().contains("already"), "the state it already has changes and audits nothing");
    assert_eq!(m.audit_log().len(), n);
    assert!(p.run_tool("client_device_permission", r#"{"id":"d1","permission":"nope","on":true}"#).unwrap_err().contains("clipboard"), "the refusal names the permissions there are");
    assert!(p.run_tool("client_device_role", r#"{"id":"d1","role":"full"}"#).unwrap_err().contains("core"), "the role only goes round on the page, one audited step a press");
    assert_eq!(m.role("d1").0, "viewer");
    p.run_tool("client_device_revoke", r#"{"id":"d1"}"#).unwrap();
    assert!(!m.devices()[0].active);
    assert!(m.audit_log().iter().any(|(a, d)| a == "settings.client_revoke" && d.contains("d1")));
    assert!(p.run_tool("client_device_revoke", r#"{"id":"d1"}"#).is_err(), "revoked already");
    m.set_admin(false);
    assert!(p.run_tool("client_device_permission", r#"{"id":"d1","permission":"sound","on":false}"#).is_err());
}

#[test]
fn the_machines_the_sftp_and_the_mode_tools_say_their_state_and_the_machines_and_mode_ones_change_it_through_the_pages_audit_lines() {
    let m = MemRemote::new();
    m.put_machine(Machine { name: "build".into(), url: "https://build.example.org".into(), token: "build-token".into(), private_ca: false });
    let mut machines = panel(&m, "machines", "Machines for flows", KEYWORDS, &[Section::Machines]);
    assert!(machines.runs_tools());
    let said = machines.run_tool("remote_machines", "{}").unwrap();
    assert!(said.contains("build") && said.contains("https://build.example.org") && said.contains("build-token"), "the name of the vault entry is shown: {said}");
    machines.run_tool("remote_machine_remove", r#"{"name":"build"}"#).unwrap();
    assert!(m.machines().is_empty());
    assert!(m.audit_log().contains(&("flow.remote_machine".to_string(), "removed build".to_string())));
    assert!(machines.run_tool("remote_machine_remove", r#"{"name":"build"}"#).is_err());
    assert!(machines.run_tool("remote_machine_add", "{}").unwrap_err().contains("core"), "a machine takes a form with a certificate on the page");
    let mut sftp = panel(&m, "sftp", "SFTP", KEYWORDS, &[Section::Sftp]);
    assert!(sftp.runs_tools());
    let said = sftp.run_tool("sftp_status", "{}").unwrap();
    assert!(said.contains("SFTP file server: off") && said.contains("admin") && said.contains("nobody could log in"), "{said}");
    assert!(sftp.run_tool("sftp_set", r#"{"enabled":true}"#).unwrap_err().contains("core"), "starting it asks a question on the page");
    let mut modes = all(&m);
    assert!(modes.runs_tools());
    let said = modes.run_tool("remote_mode_status", "{}").unwrap();
    assert!(said.contains("pixel") && said.contains("Frame") && said.contains("ready"), "{said}");
    modes.run_tool("remote_mode_set", r#"{"mode":"frame"}"#).unwrap();
    assert_eq!(m.modes().unwrap().person.as_deref(), Some("frame"));
    modes.run_tool("remote_mode_set", r#"{"mode":"default"}"#).unwrap();
    assert_eq!(m.modes().unwrap().person, None);
    assert!(modes.run_tool("remote_mode_set", r#"{"mode":"hologram"}"#).is_err());
    m.set_admin(false);
    assert!(modes.run_tool("remote_mode_set", r#"{"mode":"frame","scope":"machine"}"#).unwrap_err().contains("administrators"));
}

/// F-SDK-1848 (2026-12-03): the chat tool of the mode picker takes only the two scopes it names. A word it does not know (`everyone`, `all`) used to
/// fall through to the person's own choice; it is refused now and changes nothing (the stricter choice: a typo never changes a setting).
/// The machine's default has no `default` word, and a non-administrator never reaches it whatever the scope is spelled like.
#[test]
fn the_mode_tool_refuses_a_scope_it_does_not_know_and_the_machine_default_word() {
    let m = MemRemote::new();
    let mut modes = all(&m);
    let before = m.audit_log().len();
    for scope in ["everyone", "all", "machines"] {
        let e = modes.run_tool("remote_mode_set", &format!(r#"{{"mode":"frame","scope":"{scope}"}}"#)).unwrap_err();
        assert!(e.contains("scope") && e.contains("me") && e.contains("machine"), "{scope}: {e}");
    }
    assert_eq!((m.modes_now().person, m.audit_log().len()), (None, before), "a refused scope changes nothing and writes no line");
    assert!(modes.run_tool("remote_mode_set", r#"{"mode":"frame","scope":"ME"}"#).is_ok(), "the two words are not case sensitive");
    assert!(modes.run_tool("remote_mode_set", r#"{"mode":"pixel"}"#).is_ok(), "no scope means me");
    assert_eq!(m.modes_now().person.as_deref(), Some("pixel"));
    let e = modes.run_tool("remote_mode_set", r#"{"mode":"default","scope":"machine"}"#).unwrap_err();
    assert!(e.contains("one of the three modes"), "{e}");
    assert_eq!(m.modes_now().machine_default, "pixel");
    m.set_admin(false);
    assert!(modes.run_tool("remote_mode_set", r#"{"mode":"browser","scope":" Machine "}"#).unwrap_err().contains("administrators"), "spelling does not get a person past the gate");
    assert_eq!(m.modes_now().machine_default, "pixel");
}

// F-SDK-1282, test-phase 2026-12-04 (lane test-sdk3): the cut-off line of the permissions is drawn in the error colour, the one thing no test looked at.
#[test]
fn the_cut_off_line_of_the_permissions_is_in_the_error_colour() {
    let m = MemRemote::new();
    let perms: Vec<(String, bool)> = (1..=15).map(|i| (format!("p{i}"), false)).collect();
    let refs: Vec<(&str, bool)> = perms.iter().map(|(n, on)| (n.as_str(), *on)).collect();
    m.put_device(phone(), &refs);
    let mut h = host(panel(&m, "connect", "Connect a client", KEYWORDS_CONNECT, &[Section::Connect]), TALL);
    key(&mut h, 'k');
    tap(&mut h, "Maria's phone");
    let l = h.record();
    assert!(has_text(&l, "3 permissions not shown"), "15 permissions, 12 drawn: {:?}", l.texts());
    let colour = l.ops.iter().find_map(|o| match o {
        iyakki_ui_sdk::list::Op::Text { color, text, .. } | iyakki_ui_sdk::list::Op::TextEx { color, text, .. } if text.contains("permissions not shown") => Some(*color),
        _ => None,
    });
    assert_eq!(colour, Some(iyakki_ui_sdk::look::Look::default().theme.err), "the cut-off is said in the error colour");
}

// ---- Stop closes the front end of the boot (KI-3964, D-RA-STOP) ------------------------------------------------------------------------------

const LOCKOUT_CARD: &str = "This is the only way to reach this computer. Closing it locks you out unless you have another way in (a screen, SSH or the dev client). Close it?";

#[test]
fn stop_on_a_computer_with_a_screen_closes_the_boot_front_end_at_once_and_audits_it() {
    let (m, mut h) = remote();
    m.open_boot_door(8443, true);
    let l = h.record();
    assert!(has_text(&l, "on (set at boot), port 8443"), "a listener of the boot is stoppable although the switch is off");
    tap(&mut h, "Use this desktop from a browser");
    assert!(!h.app.p.asking(), "a screen: no card");
    let w = m.web_now();
    assert!(!w.listening && !w.boot && !w.on, "{w:?}");
    assert_eq!(w.line, "off: nothing listens (the boot front end stays closed until the next start)");
    assert!(has_text(&h.record(), "off: nothing listens"), "the page says so truthfully");
    let a = m.audit_log();
    assert!(a.iter().any(|(k, d)| k == "webaccess.stopped" && d == "the switch is off; closed 1 boot listener: port 8443"), "{a:?}");
    // a Start afterwards opens the switch's own listener; the boot door stays closed
    tap(&mut h, "Use this desktop from a browser");
    let w = m.web_now();
    assert!(w.on && w.listening && !w.boot && w.line.starts_with("On"), "{w:?}");
}

#[test]
fn stop_on_a_computer_without_a_screen_asks_first_no_changes_nothing_yes_closes() {
    let (m, mut h) = remote();
    m.open_boot_door(8443, false);
    tap(&mut h, "Use this desktop from a browser");
    assert!(h.app.p.asking(), "the card");
    assert!(h.app.p.question().unwrap().contains(LOCKOUT_CARD), "{}", h.app.p.question().unwrap());
    assert!(m.web_now().boot && m.web_now().listening, "nothing is closed while the question is open");
    // No
    press(&mut h, UiKey::Esc);
    assert!(!h.app.p.asking() && m.web_now().boot && m.web_now().line == "on (set at boot), port 8443", "No changes nothing: the page keeps saying what listens");
    assert!(!m.audit_log().iter().any(|(k, _)| k == "webaccess.stopped"));
    // Yes
    tap(&mut h, "Use this desktop from a browser");
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert!(!h.app.p.asking() && !m.web_now().listening && !m.web_now().boot);
    assert!(m.audit_log().iter().any(|(k, d)| k == "webaccess.stopped" && d.contains("port 8443")), "{:?}", m.audit_log());
}

#[test]
fn the_chat_tool_for_stop_asks_the_same_question_and_never_closes_silently() {
    let m = MemRemote::new();
    let mut p = all(&m);
    let specs: Vec<(String, bool)> = p.tool_specs().into_iter().map(|t| (t.name, t.ask)).collect();
    assert!(specs.contains(&("web_access_status".to_string(), false)) && specs.contains(&("web_access_stop".to_string(), true)), "{specs:?}");
    m.open_boot_door(8443, false);
    assert!(p.run_tool("web_access_status", "{}").unwrap().contains("on (set at boot), port 8443"));
    // no screen: the tool opens the card on the page and closes nothing
    let said = p.run_tool("web_access_stop", "{}").unwrap();
    assert!(said.contains("question") && p.asking(), "{said}");
    assert!(m.web_now().boot, "still open until the person says yes");
    // with a screen it closes and audits, and says what it closed
    let m2 = MemRemote::new();
    let mut p2 = all(&m2);
    m2.open_boot_door(8443, true);
    let said = p2.run_tool("web_access_stop", "{}").unwrap();
    assert!(said.contains("8443") && !m2.web_now().listening, "{said}");
    assert!(m2.audit_log().iter().any(|(k, _)| k == "webaccess.stopped"));
    let m3 = MemRemote::new();
    m3.set_admin(false);
    assert!(all(&m3).run_tool("web_access_stop", "{}").unwrap_err().contains("administrators"));
}
