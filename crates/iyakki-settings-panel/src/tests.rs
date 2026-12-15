//! The panel contract: who sees a page, how a deep link is read, and that a panel with only the required calls is a whole panel.

use super::*;
use iyakki_ui_sdk::canvas::Canvas;

struct Bare;

impl SettingsPanel for Bare {
    fn id(&self) -> &'static str {
        "bare"
    }
    fn title(&self) -> String {
        "Bare".into()
    }
    fn area(&self) -> &'static str {
        "test"
    }
    fn group(&self) -> &'static str {
        "System"
    }
    fn keywords(&self) -> &'static str {
        "empty nothing"
    }
    fn port(&self) -> &'static str {
        "BarePort"
    }
    fn event(&mut self, _ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        Flow::Stay
    }
    fn view(&mut self, _canvas: &mut dyn Canvas, _cx: &UiCx) {}
}

#[test]
fn a_panel_needs_only_its_identity_its_port_and_the_two_ui_calls() {
    let mut p = Bare;
    assert_eq!((p.id(), p.area(), p.group(), p.port()), ("bare", "test", "System", "BarePort"));
    assert_eq!(p.gate(), Gate::EVERYONE);
    assert!(p.aliases().is_empty() && p.deep_links().is_empty() && p.tool_specs().is_empty());
    assert!(p.summary().is_none() && p.take_open().is_none());
    p.open_item("anything");
}

#[test]
fn the_gate_hides_administrator_pages_from_everyone_else_and_hardware_pages_in_the_cloud() {
    assert!(Gate::EVERYONE.allows(false, false) && Gate::EVERYONE.allows(false, true));
    assert!(!Gate::ADMIN.allows(false, false) && Gate::ADMIN.allows(true, false) && Gate::ADMIN.allows(true, true));
    assert!(Gate::HARDWARE.allows(false, false) && !Gate::HARDWARE.allows(true, true));
    let both = Gate { admin_only: true, hidden_in_cloud: true };
    assert!(both.allows(true, false) && !both.allows(false, false) && !both.allows(true, true));
}

#[test]
fn a_deep_link_is_a_page_or_an_item_and_the_request_names_the_settings_app() {
    assert_eq!(Open::parse("tab:firewall"), Some(Open::Tab("firewall".into())));
    assert_eq!(Open::parse(" tab:sound "), Some(Open::Tab("sound".into())));
    assert_eq!(Open::parse("git:add"), Some(Open::Item("git:add".into())));
    assert_eq!(Open::parse("voice"), Some(Open::Item("voice".into())));
    assert_eq!(Open::parse("modelhost:abc"), Some(Open::Item("modelhost:abc".into())));
    assert_eq!(Open::parse(""), None);
    assert_eq!(Open::parse("tab:"), None);
    assert_eq!(Open::Tab("network".into()).request(), ("settings".to_string(), "tab:network".to_string()));
    assert_eq!(Open::Item("share:x".into()).request(), ("settings".to_string(), "share:x".to_string()));
    // what a page sends is what the host reads back
    let o = Open::Tab("devcluster".into());
    assert_eq!(Open::parse(&o.request().1), Some(o));
}

#[test]
fn the_crate_depends_on_the_sdk_only_and_names_no_machine_access() {
    let m = include_str!("../Cargo.toml");
    for l in m.lines().filter(|l| l.starts_with("iyakki-")) {
        assert!(l.starts_with("iyakki-ui-sdk"), "{l}");
    }
    let code = include_str!("lib.rs").split("#[cfg(test)]").next().unwrap();
    for bad in ["std::fs", "std::net", "std::process", "Command::new", "iyakki_uikit", "iyakki_agent", "iyakki_apps", "iyakki_shell"] {
        assert!(!code.contains(bad), "{bad}");
    }
}

#[test]
fn a_field_that_names_a_folder_chooses_a_folder_and_any_other_a_file() {
    use iyakki_ui_sdk::pathfield::PickMode;
    assert_eq!(pick::mode_of("Folder or stick to write to"), PickMode::Folder);
    assert_eq!(pick::mode_of("Working Directory"), PickMode::Folder);
    assert_eq!(pick::mode_of("Backup file"), PickMode::File);
    // a file that does not exist yet is made in a folder that is chosen
    assert_eq!(pick::mode_of("Path for the new key file"), PickMode::Folder);
    assert!(pick::makes_a_new_file("Path for the new key file") && !pick::makes_a_new_file("Backup file"));
}

/// 2026-12-04 (owner photo): a label that names file types ("Profile file (.conf or .ovpn)") makes the chooser's type filter, which is soft
/// (`Show all files`), so the person sees the profile files first and is never stuck with an empty list.
#[test]
fn a_label_that_names_file_types_sets_the_choosers_soft_filter() {
    use iyakki_ui_sdk::files::MemFiles;
    assert_eq!(pick::exts_of("Profile file (.conf or .ovpn)"), ["conf", "ovpn"]);
    assert_eq!(pick::exts_of("Key file (.PEM, .key)"), ["pem", "key"]);
    assert!(pick::exts_of("Backup file").is_empty() && pick::exts_of("Name of file.").is_empty());
    pick::set_files_source(Some(std::rc::Rc::new(|| {
        let mut f = MemFiles::new();
        f.put("a.conf", "c");
        f.put("openvpn", "bin");
        Some(pick::FilesSource { port: Box::new(f), home: "/home/t".into() })
    })));
    let p = pick::Pick::default();
    assert!(p.begin("Profile file (.conf or .ovpn)", "", 0));
    let names = p.shown_names();
    assert_eq!(names, ["a.conf"], "only profiles by default: {names:?}");
    pick::set_files_source(None);
}

/// 2026-12-04 (owner): a page can limit its chooser to a root folder; the chosen path is still the whole path from the home.
#[test]
fn a_page_can_limit_its_chooser_to_a_root_folder() {
    use iyakki_ui_sdk::files::MemFiles;
    pick::set_files_source(Some(std::rc::Rc::new(|| {
        let mut f = MemFiles::new();
        f.put("Documents/a.txt", "a");
        f.put("Pictures/p.png", "p");
        Some(pick::FilesSource { port: Box::new(f), home: "/home/t".into() })
    })));
    let p = pick::Pick::default();
    assert!(p.begin_in("Document", "/home/t/Pictures/p.png", 0, "Documents"));
    assert_eq!(p.shown_names(), ["a.txt"], "it starts in the root, a value outside it is ignored");
    p.close();
    assert!(p.begin("Document", "", 0));
    assert_eq!(p.shown_names(), ["Documents/", "Pictures/"], "no root: the whole home, as the VPN import has it");
    pick::set_files_source(None);
}

#[test]
fn a_chooser_opens_only_when_the_host_gave_the_persons_files() {
    use iyakki_ui_sdk::files::MemFiles;
    pick::set_files_source(None);
    let p = pick::Pick::default();
    assert!(!p.begin("Key file", "", 0) && !p.active());
    assert_eq!(p.feed(&UiEvent::Tick), pick::PickOut::Idle);
    pick::set_files_source(Some(std::rc::Rc::new(|| {
        let mut f = MemFiles::new();
        f.put("keys/id.pub", "k");
        Some(pick::FilesSource { port: Box::new(f), home: "/home/t".into() })
    })));
    assert!(p.begin("Key file", "/home/t/keys/id.pub", 2) && p.active());
    // Esc closes it without a choice
    assert_eq!(p.feed(&UiEvent::Key(iyakki_ui_sdk::event::UiKey::Esc)), pick::PickOut::Closed);
    assert!(!p.active());
    pick::set_files_source(None);
}

/// F-SDK-2900: a panel that declares no tools is a whole panel, and a call of a tool it does not have is refused in words (the default of `run_tool`).
#[test]
fn a_panel_without_tools_refuses_a_tool_call_in_words() {
    let mut p = Bare;
    assert!(p.tool_specs().is_empty() && !p.runs_tools(), "a panel runs no tools until it says so");
    let e = p.run_tool("anything", "{}").unwrap_err();
    assert!(e.contains("anything"), "the refusal names the tool: {e}");
}

/// KI-4025 (real Mac mini, 2026-12-05): a form dialog is drawn on the whole surface at the END of the frame (`Canvas::defer`), so the chooser its Browse
/// button opens, drawn at once, ended up UNDER the form with only its right edge showing. The chooser must be drawn after the form on the same
/// layer: its controls come later in the frame (later wins a tap and is painted over) and its backdrop covers the form.
#[test]
fn the_chooser_is_painted_over_the_form_that_opened_it_when_the_pane_is_clipped() {
    use iyakki_ui_sdk::canvas::Canvas as _;
    use iyakki_ui_sdk::files::MemFiles;
    use iyakki_ui_sdk::geom::Rect;
    use iyakki_ui_sdk::list::{ListCanvas, Op};
    use iyakki_ui_sdk::look::Look;
    use iyakki_ui_sdk::modalform::ModalForm;
    use iyakki_ui_sdk::size::Metrics;
    pick::set_files_source(Some(std::rc::Rc::new(|| {
        let mut f = MemFiles::new();
        f.put("docs/a.txt", "a");
        Some(pick::FilesSource { port: Box::new(f), home: "/home/t".into() })
    })));
    let p = pick::Pick::default();
    assert!(p.begin("Folder to write to", "", 0));
    let form = ModalForm::new(100, "Back up your data").path("Folder to write to", "", "a folder");
    let (th, m) = (Look::default().theme, Metrics::new(1920.0, 1080.0, 1.0, 1.0, false));
    // a page is drawn inside a clipped pane of the app: the dialog waits for the end of the frame
    let mut c = ListCanvas::new(1920.0, 1080.0);
    c.clipped(Rect::new(300.0, 40.0, 1600.0, 1000.0), &mut |c| {
        form.draw(c, &th, &m, Rect::new(0.0, 0.0, 1920.0, 1080.0));
        p.draw(c, &th, &m);
    });
    let l = c.finish();
    let pos = |name: &str| l.ops.iter().rposition(|o| matches!(o, Op::Hit(_, h) if h.name == name)).unwrap_or_else(|| panic!("no {name:?} in the frame"));
    let form_at = pos("Browse for Folder to write to");
    for part in ["Choose", "New folder", "Up", "Cancel"] {
        assert!(pos(part) > form_at, "{part} of the chooser must come after the form (it was drawn under it): form at {form_at}, {part} at {}", pos(part));
    }
    // the chooser's backdrop is the LAST one: it swallows taps over the form too
    let scrims: Vec<usize> = l.ops.iter().enumerate().filter_map(|(i, o)| matches!(o, Op::Hit(_, h) if h.name == "Behind the dialog").then_some(i)).collect();
    assert!(scrims.len() >= 2 && *scrims.last().unwrap() > form_at, "two backdrops, the chooser's last: {scrims:?}");
    pick::set_files_source(None);
}
