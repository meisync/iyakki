//! The Settings host in wave 0: the frozen registry of sixteen areas, the `open` request, the gate and the search on a fake panel, and that the
//! placeholder cannot take the old screen's place.

use super::*;
use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::app::Flow as UiFlow;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Mods, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;

/// The areas of plan section 2.4, in order.
const AREAS: [&str; 16] = ["account", "data", "people", "system", "models", "voice", "agents", "browser", "network", "netservices", "firewall-shares", "screen", "look", "sound-keys", "developer", "cluster"];

struct Fake {
    id: &'static str,
    gate: Gate,
    links: &'static [&'static str],
    got: Option<String>,
}

impl Fake {
    fn new(id: &'static str) -> Fake {
        Fake { id, gate: Gate::EVERYONE, links: &[], got: None }
    }
}

impl SettingsPanel for Fake {
    fn id(&self) -> &'static str {
        self.id
    }
    fn aliases(&self) -> &'static [&'static str] {
        if self.id == "appevents" {
            &["events"]
        } else {
            &[]
        }
    }
    fn title(&self) -> String {
        format!("Page {}", self.id)
    }
    fn area(&self) -> &'static str {
        "agents"
    }
    fn group(&self) -> &'static str {
        "Apps & AI"
    }
    fn keywords(&self) -> &'static str {
        "tunnel secret"
    }
    fn gate(&self) -> Gate {
        self.gate
    }
    fn port(&self) -> &'static str {
        "FakePort"
    }
    fn deep_links(&self) -> &'static [&'static str] {
        self.links
    }
    fn open_item(&mut self, item: &str) {
        self.got = Some(item.to_string());
    }
    /// F-SDK-2900: the fake `git` page offers one tool so the tests can see the host collect and forward a panel's tools.
    fn tool_specs(&self) -> Vec<ToolSpec> {
        match self.id {
            "git" => vec![ToolSpec::new("probe_tool", "A probe.", r#"{"type":"object","properties":{}}"#, false)],
            // declares a tool but does not run it (`runs_tools` stays false): the host must not offer it
            "appevents" => vec![ToolSpec::new("dead_tool", "Declared, not run.", r#"{"type":"object","properties":{}}"#, false)],
            _ => Vec::new(),
        }
    }
    fn runs_tools(&self) -> bool {
        self.id == "git"
    }
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        if self.id == "git" && tool == "probe_tool" {
            Ok("probe answer".into())
        } else {
            Err(format!("this page has no tool {tool}"))
        }
    }
    fn event(&mut self, _ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        UiFlow::Stay
    }
    fn view(&mut self, _canvas: &mut dyn Canvas, _cx: &UiCx) {}
}

fn with_fakes() -> Registry {
    let mut r = Registry::default();
    let mut git = Fake::new("git");
    git.links = &["git:add"];
    let mut hostaccess = Fake::new("hostaccess");
    hostaccess.gate = Gate::ADMIN;
    let mut hw = Fake::new("hw");
    hw.gate = Gate::HARDWARE;
    r.extend("agents", "Apps & AI", &["appevents", "git", "hostaccess", "hw"], vec![Box::new(Fake::new("appevents")), Box::new(git), Box::new(hostaccess), Box::new(hw)]);
    r
}

#[test]
fn the_registry_has_one_frozen_extend_line_per_area_in_the_order_of_the_plan() {
    let src = include_str!("registry.rs");
    let body = src.split("pub fn new() -> Registry").nth(1).unwrap().split("pub fn areas").next().unwrap();
    assert_eq!(body.matches("r.extend(").count(), 16, "sixteen extend lines");
    let r = Registry::new();
    let names: Vec<&str> = r.areas().iter().map(|a| a.area).collect();
    assert_eq!(names, AREAS);
    for a in r.areas() {
        assert!(!a.pages.is_empty() && !a.group.is_empty(), "{}", a.area);
        assert!(["Overview", "Account & people", "Apps & AI", "Network & sharing", "Display & sound", "Devices", "System", "Developer"].contains(&a.group), "{}: {}", a.area, a.group);
    }
}

#[test]
fn no_page_is_declared_by_two_areas_and_every_page_name_is_a_plain_deep_link_name() {
    let r = Registry::new();
    let all = r.declared_pages();
    let mut seen = std::collections::HashSet::new();
    for p in &all {
        assert!(seen.insert(*p), "{p} is declared by two areas");
    }
    // the names the other apps send today (plan 2.1) that name a page of a panel, by their canonical page name
    for name in ["firewall", "developer", "time", "network", "shares", "browser", "vault", "updates", "models", "battery", "bluetooth", "vpn", "devcluster", "sound", "display"] {
        assert!(all.contains(&name), "{name}: no area declares this deep-link name");
    }
}

#[test]
fn a_tab_request_opens_a_panel_where_an_area_has_one_and_lands_on_the_declaring_area_where_it_has_none() {
    let mut r = Registry::new();
    assert!(!r.panels().is_empty(), "the areas that are done return panels");
    assert_eq!(r.open(&Open::Tab("firewall".into())), Opened::Declared("firewall-shares"), "firewall-shares gives its panels only through panels_with(real ports)");
    assert!(matches!(r.open(&Open::Tab("sound".into())), Opened::Panel(_)), "sound has its panel");
    assert_eq!(r.open(&Open::Tab("devcluster".into())), Opened::Declared("cluster"));
    assert_eq!(r.open(&Open::Tab("nonsense".into())), Opened::Unknown);
    assert!(matches!(r.open(&Open::Item("git:add".into())), Opened::Panel(_)), "the git panel lists git:add");
}

#[test]
fn a_tab_request_finds_a_panel_by_id_or_alias_and_an_item_goes_to_the_panel_that_lists_it() {
    let mut r = with_fakes();
    assert_eq!(r.open(&Open::parse("tab:appevents").unwrap()), Opened::Panel(0));
    assert_eq!(r.open(&Open::parse("tab:events").unwrap()), Opened::Panel(0), "an alias opens the same page");
    assert_eq!(r.open(&Open::parse("tab:git").unwrap()), Opened::Panel(1));
    assert_eq!(r.open(&Open::parse("git:add").unwrap()), Opened::Panel(1));
    assert_eq!(r.open(&Open::parse("matrix:add").unwrap()), Opened::Unknown);
}

#[test]
fn the_gate_decides_what_each_person_sees_and_the_search_reads_title_area_and_keywords() {
    let r = with_fakes();
    assert_eq!(r.visible(true, false), vec![0, 1, 2, 3]);
    assert_eq!(r.visible(false, false), vec![0, 1, 3], "an administrator-only page is hidden from others");
    assert_eq!(r.visible(true, true), vec![0, 1, 2], "a hardware page is hidden in the cloud");
    assert_eq!(r.search("").len(), 4);
    assert_eq!(r.search("GIT"), vec![1]);
    assert_eq!(r.search("secret tunnel").len(), 4, "every word must match, in any order");
    assert_eq!(r.search("agents page hostaccess"), vec![2]);
    assert!(r.search("zebra").is_empty());
}

/// The registry as the shell gives it: panels (here over the in-memory fakes) for the areas that have real ports, none for the others.
fn shell_shaped() -> Registry {
    Registry::new().keep_panels_of(&["screen", "look", "sound-keys", "developer", "firewall-shares", "data", "account", "netservices", "cluster"])
}

fn host_of(app: SettingsHostApp, w: u32, h: u32) -> Host<SettingsHostApp> {
    Host::new(app, Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

/// Every name another app or the old screen sends as `tab:<name>`: the plan's list (2.1) and every spelling the old `tab_for_name` knows.
const TAB_NAMES: [&str; 93] = [
    "firewall", "devcluster", "sound", "developer", "time", "network", "shares", "display", "browser", "vault", "updates", "models", "battery", "wifi", "bluetooth", "clusters", "git", "vpn", "overview", "keyboard",
    "systemsounds", "storage", "assistant", "history", "forget", "stall", "router", "modelrouter", "models-router", "fleet", "pair", "pairgroup", "geminivoice", "gemini-voice", "live", "alexa", "amazon", "power",
    "radio", "accessibility", "screenreader", "access", "appearance", "look", "looks", "wallpaper", "dock", "icons", "encryptedhome", "encrypted", "encryption", "enchome", "computer", "thiscomputer", "computers",
    "hostname", "crashlog", "sessionlog", "startup", "update", "homelayout", "views", "desktopviews", "cloud", "cloudaccess", "roles", "gitkeys", "backup", "restore", "remote", "webaccess", "notifications",
    "appaccess", "permissions", "appevents", "events", "usbc", "displays", "screensaver", "nonsense-page", "voice", "agents", "memory", "hotspot", "link", "sftp", "domains", "connect", "machines", "sshtunnels", "matrix",
    "announce", "install",
];

#[test]
fn every_tab_name_the_apps_send_opens_a_panel_or_the_classic_page_and_never_nothing() {
    let mut app = SettingsHostApp::with_registry(shell_shaped());
    for name in TAB_NAMES {
        app.open_item(&format!("tab:{name}"));
        match app.shown_page() {
            Shown::Panel(_) => {}
            Shown::Classic(item) => assert_eq!(item, &format!("tab:{name}"), "the classic screen is asked for the very page"),
            other => panic!("{name}: {other:?}"),
        }
    }
    // the areas with panels open them, the others go to the classic screen
    for name in ["sound", "display", "developer", "keyboard", "systemsounds", "accessibility", "appearance", "homelayout", "views", "usbc", "gitkeys", "git", "displays", "screensaver"] {
        app.open_item(&format!("tab:{name}"));
        assert!(matches!(app.shown_page(), Shown::Panel(_)), "{name} has its panel");
    }
    // data and account return their panels over fakes here; firewall-shares, netservices and cluster give panels only through `panels_with`
    // (real ports, covered by the shell adapter tests in iyakki-apps), so in this crate their pages show the classic line
    for name in ["backup", "restore", "storage", "install", "updates", "update", "wizard", "account", "vault", "vaultstate", "secretproviders", "enchome", "encryptedhome", "encrypted"] {
        app.open_item(&format!("tab:{name}"));
        assert!(matches!(app.shown_page(), Shown::Panel(_)), "{name} has its panel");
    }
    for name in ["firewall", "shares", "sshtunnels", "vpn", "domains", "remote", "webaccess", "connect", "machines", "sftp", "devcluster", "clusters", "fleet", "pair", "pairgroup"] {
        app.open_item(&format!("tab:{name}"));
        assert!(matches!(app.shown_page(), Shown::Classic(_)), "{name} has no panel without real ports");
    }
    for name in ["wifi", "models", "nonsense-page"] {
        app.open_item(&format!("tab:{name}"));
        assert!(matches!(app.shown_page(), Shown::Classic(_)), "{name} is a classic page here");
    }
    // an item no panel lists goes to the classic screen as it is
    app.open_item("matrix:add");
    assert_eq!(app.shown_page(), &Shown::Classic("matrix:add".into()));
    app.open_item("git:add");
    assert!(matches!(app.shown_page(), Shown::Panel(_)), "the panel that lists git:add answers it");
}

#[test]
fn a_classic_page_shows_one_line_and_a_button_that_asks_for_the_classic_screen_on_that_page() {
    for (w, h) in [(360u32, 740u32), (800, 480), (1280, 720)] {
        let mut host = host_of(SettingsHostApp::with_registry(shell_shaped()), w, h);
        host.app.open_item("tab:wifi");
        let l = host.record();
        let text = l.to_text().replace("%20", " ");
        assert!(text.contains("is not in this version yet"), "{w}x{h}: the line");
        assert!(!text.to_lowercase().contains("classic"), "{w}x{h}: no classic wording on the page");
        let button = l.ops.iter().find_map(|o| if let iyakki_ui_sdk::list::Op::Hit(_, hit) = o { (hit.name == "Open this page").then_some(hit.action) } else { None }).expect("the button");
        assert_eq!(host.app.take_request(), None, "nothing is asked before the person taps");
        host.event(&UiEvent::Action(button));
        assert_eq!(host.app.take_request(), Some((CLASSIC_APP.to_string(), "tab:wifi".to_string())));
        assert_eq!(host.app.take_request(), None, "asked once");
    }
}

#[test]
fn the_host_lists_areas_as_branches_and_searches_titles_areas_and_keywords() {
    let mut host = host_of(SettingsHostApp::with_registry(shell_shaped()), 1280, 720);
    host.record();
    let all = host.app.listed();
    assert!(all.iter().any(|l| l == "Sound and devices") && all.iter().any(|l| l == "Look and screen") && all.iter().any(|l| l == "Network and sharing"), "groups are branches: {all:?}");
    assert!(all.iter().any(|l| l.trim() == "Bluetooth"), "pages are listed under their group: {all:?}");
    // typing goes to the search; a keyword that is in no title finds the page that has it
    host.event(&UiEvent::Text("backlight".into()));
    assert_eq!(host.app.query(), "backlight");
    let found = host.app.listed();
    assert!(found.iter().any(|l| l.trim() == "Keyboard"), "the Keyboard page is found by its keyword: {found:?}");
    assert!(found.iter().any(|l| l.trim() == "Sound and devices"), "and the group it sits under is shown: {found:?}");
    assert!(host.record().to_text().contains("backlight"), "the search box shows what was typed");
    // Esc clears the search first, a second Esc leaves
    assert_eq!(host.event(&UiEvent::Key(UiKey::Esc)), UiFlow::Stay);
    assert_eq!(host.app.query(), "");
    assert_eq!(host.event(&UiEvent::Key(UiKey::Esc)), UiFlow::Back);
}

#[test]
fn choosing_a_result_opens_the_page_and_a_panel_draws_inside_every_size() {
    for (w, h) in [(360u32, 740u32), (800, 480), (1280, 720)] {
        let mut host = host_of(SettingsHostApp::with_registry(shell_shaped()), w, h);
        host.event(&UiEvent::Text("chime".into()));
        host.event(&UiEvent::Key(UiKey::Enter));
        assert!(matches!(host.app.shown_page(), Shown::Panel(_)), "{w}x{h}: Enter on the first result opens the page");
        assert!(!host.record().ops.is_empty());
        // the page has the keys now: its own Esc gives the list back, then the search clears, then the host leaves
        assert_eq!(host.event(&UiEvent::Key(UiKey::Esc)), UiFlow::Stay);
        host.record();
        assert_eq!(host.event(&UiEvent::Key(UiKey::Esc)), UiFlow::Stay, "the search is cleared first");
        assert_eq!(host.event(&UiEvent::Key(UiKey::Esc)), UiFlow::Back);
    }
}

#[test]
fn a_page_the_account_may_not_use_says_so_and_the_cloud_hides_the_hardware_pages() {
    let mut plain = SettingsHostApp::with_registry(shell_shaped()).for_person(false, false);
    plain.open_item("tab:developer");
    assert!(matches!(plain.shown_page(), Shown::Hidden(_)), "an administrator-only page");
    assert!(!plain.listed().iter().any(|l| l == "Developer mode"), "and it is not listed for this person");
    let mut cloud = SettingsHostApp::with_registry(shell_shaped()).for_person(true, true);
    cloud.open_item("tab:sound");
    assert!(matches!(cloud.shown_page(), Shown::Hidden(_)), "a hardware page on a machine in cloud mode");
    let mut admin = SettingsHostApp::with_registry(shell_shaped()).for_person(true, false);
    admin.open_item("tab:developer");
    assert!(matches!(admin.shown_page(), Shown::Panel(_)));
}

#[test]
fn the_registry_can_swap_the_panels_of_one_area_and_drop_the_panels_of_the_others() {
    let r = Registry::new();
    let before = r.panels().len();
    let sound_before = r.areas().iter().find(|a| a.area == "sound-keys").unwrap().panels;
    assert!(sound_before > 0);
    let swapped = r.with_panels("sound-keys", Vec::new());
    assert_eq!(swapped.panels().len(), before - sound_before);
    assert_eq!(swapped.areas().iter().find(|a| a.area == "sound-keys").unwrap().panels, 0);
    assert!(swapped.areas().iter().find(|a| a.area == "sound-keys").unwrap().pages.contains(&"sound"), "the declaration stays");
    let unknown = Registry::new().with_panels("nonsense", Vec::new());
    assert_eq!(unknown.panels().len(), before, "an unknown area changes nothing");
    let only = Registry::new().keep_panels_of(&["look"]);
    assert!(only.areas().iter().all(|a| (a.area == "look") == (a.panels > 0)));
    assert!(only.find("appearance").is_some() && only.find("sound").is_none());
    let total: usize = only.areas().iter().map(|a| a.panels).sum();
    assert_eq!(total, only.panels().len());
    let mut again = Registry::new().with_panels("look", Vec::new()).with_panels("screen", Vec::new());
    assert_eq!(again.open(&Open::Tab("appearance".into())), Opened::Declared("look"));
    assert!(matches!(again.open(&Open::Tab("sound".into())), Opened::Panel(_)));
}

#[test]
fn the_host_says_it_is_ready_has_an_id_and_the_classic_request_name() {
    assert!(READY);
    assert_eq!(CLASSIC_APP, "settings-classic");
    let app = SettingsHostApp::new();
    assert_eq!(app.id(), "settings");
    assert_eq!(app.shown(), None);
    assert!(app.hint().contains("Esc"));
}

#[test]
fn the_host_depends_on_the_sdk_the_panel_contract_and_the_area_crates_only() {
    let m = include_str!("../Cargo.toml");
    let mut in_deps = false;
    let mut areas = 0;
    for l in m.lines() {
        if l.starts_with('[') {
            in_deps = l.trim() == "[dependencies]";
        } else if in_deps && l.starts_with("iyakki-") {
            assert!(l.starts_with("iyakki-ui-sdk") || l.starts_with("iyakki-settings-") || l.starts_with("iyakki-app-settings-"), "{l}");
            areas += l.starts_with("iyakki-app-settings-") as usize;
        }
    }
    assert_eq!(areas, 16);
    let manifest = include_str!("../app.toml");
    assert!(manifest.contains("id = \"settings\"") && manifest.contains("ui_sdk = 1"));
    let code = include_str!("lib.rs").split("#[cfg(test)]").next().unwrap();
    for bad in ["rgb(", "rgba(", "std::fs", "std::net", "std::process", "iyakki_uikit", "iyakki_agent", "iyakki_apps", "iyakki_shell"] {
        assert!(!code.contains(bad), "lib.rs contains {bad}");
    }
}

#[test]
fn a_panel_page_has_its_title_and_room_above_the_panel_at_every_size() {
    for (w, h) in [(360u32, 740u32), (800, 480), (1280, 720), (1920, 1080)] {
        let mut host = host_of(SettingsHostApp::with_registry(shell_shaped()), w, h);
        host.app.open_item("tab:vault");
        let l = host.record();
        let title = {
            let Shown::Panel(i) = host.app.shown_page().clone() else { panic!("{w}x{h}: the vault shows its panel") };
            host.app.panel_title(i)
        };
        // a title line is drawn in the right-hand pane and no line of the pane starts flush with the top edge
        let tops: Vec<f32> = l.ops.iter().filter_map(|o| if let iyakki_ui_sdk::list::Op::Text { x, y, .. } = o { (*x > w as f32 * 0.25 || w < 500).then_some(*y) } else { None }).collect();
        assert!(l.texts().iter().any(|t| *t == title), "{w}x{h}: the title {title:?} is drawn");
        assert!(tops.iter().all(|y| *y >= 8.0), "{w}x{h}: nothing of the page starts at the pane edge: {tops:?}");
    }
}

/// The text the screen shows (what is drawn, not what the tree holds).
fn drawn(host: &mut Host<SettingsHostApp>) -> String {
    host.record().texts().join("\n")
}

#[test]
fn the_areas_tree_scrolls_to_its_last_row_with_the_wheel() {
    for (w, h) in [(1280u32, 800u32), (1920, 1080), (800, 480)] {
        let mut host = host_of(SettingsHostApp::with_registry(shell_shaped()), w, h);
        assert!(drawn(&mut host).contains("Vault state"), "{w}x{h}: the top rows are drawn first");
        for _ in 0..200 {
            host.event(&UiEvent::Wheel(-3));
            host.record();
        }
        let shown = drawn(&mut host);
        assert!(shown.contains("Fleet"), "{w}x{h}: after 200 wheel steps the last row is drawn");
        assert!(!shown.contains("Vault state"), "{w}x{h}: and the top rows are scrolled away");
    }
}

#[test]
fn the_wheel_scrolls_the_list_under_the_pointer_even_while_a_page_has_the_keys() {
    use iyakki_ui_sdk::event::{Phase, Pointer};
    let at = |x: f32| UiEvent::Pointer(Pointer { id: 0, x, y: 300.0, phase: Phase::Move, t_ms: 0 });
    let mut host = host_of(SettingsHostApp::with_registry(shell_shaped()), 1280, 800);
    assert!(host.wants_hover(), "the shell sends the pointer to this app");
    host.record();
    host.app.open_item("tab:vault"); // a page is open and has the keys (as after a tap on a row)
    host.record();
    assert!(matches!(host.app.shown_page(), Shown::Panel(_)));
    host.event(&at(100.0));
    for _ in 0..200 {
        host.event(&UiEvent::Wheel(-3));
        host.record();
    }
    assert!(!drawn(&mut host).contains("Vault state"), "over the list the wheel scrolls it while a page is open");
    // over the page the wheel is the page's: the list stays where it is
    host.event(&at(900.0));
    for _ in 0..50 {
        host.event(&UiEvent::Wheel(3));
        host.record();
    }
    assert!(!drawn(&mut host).contains("Vault state"), "over the page the list does not scroll back to its top");
}

#[test]
fn search_finds_a_page_with_no_panel_by_its_area_words_wifi_finds_network_with_proper_titles() {
    let mut host = host_of(SettingsHostApp::with_registry(shell_shaped()), 1280, 800);
    host.record();
    host.event(&UiEvent::Text("wifi".into()));
    host.record();
    let found = host.app.listed();
    assert!(found.iter().any(|l| l.contains("Network")), "wifi finds the Network page: {found:?} (query {:?})", host.app.query());
    let mut host = host_of(SettingsHostApp::with_registry(shell_shaped()), 1280, 800);
    host.record();
    host.event(&UiEvent::Text("bluetooth".into()));
    host.record();
    assert!(host.app.listed().iter().any(|l| l.contains("Bluetooth")), "a title, not the raw id");
}

#[test]
fn end_and_page_down_walk_the_areas_tree_to_its_last_row_and_home_comes_back() {
    for (w, h) in [(1280u32, 800u32), (1920, 1080)] {
        let mut host = host_of(SettingsHostApp::with_registry(shell_shaped()), w, h);
        assert!(drawn(&mut host).contains("Vault state"));
        assert!(host.wants_all_keys(), "the host asks for Home, End and the page keys");
        host.key(UiKey::End, Mods::default());
        let shown = drawn(&mut host);
        assert!(shown.contains("Fleet") && !shown.contains("Vault state"), "{w}x{h}: End draws the last page");
        host.key(UiKey::Home, Mods::default());
        assert!(drawn(&mut host).contains("Vault state"), "{w}x{h}: Home is back at the top");
        for _ in 0..8 {
            host.key(UiKey::PageDown, Mods::default());
            host.record();
        }
        assert!(!drawn(&mut host).contains("Vault state"), "{w}x{h}: Page Down moved the window");
        host.key(UiKey::PageUp, Mods::default());
        host.record();
    }
}

#[test]
fn a_finger_drag_that_begins_over_the_list_scrolls_the_list_even_while_a_page_is_open_and_asks_for_fingers() {
    use iyakki_ui_sdk::event::Phase;
    let mut host = host_of(SettingsHostApp::with_registry(shell_shaped()), 1280, 800);
    assert!(host.wants_touch());
    host.record();
    host.app.open_item("tab:vault");
    host.record();
    assert!(matches!(host.app.shown_page(), Shown::Panel(_)));
    let first = drawn(&mut host);
    // the finger lands over the list, moves up (over the page too) and lifts
    let mut t = 1000u64;
    host.finger(100.0, 600.0, Phase::Down, t);
    for i in 1..=20 {
        t += 20;
        host.finger(100.0 + i as f32 * 40.0, 600.0 - i as f32 * 20.0, Phase::Move, t);
        host.record();
    }
    host.finger(900.0, 200.0, Phase::Up, t + 20);
    assert_ne!(drawn(&mut host), first, "the list followed the finger that began over it");
    assert!(matches!(host.app.shown_page(), Shown::Panel(_)), "the page stayed open");
}

#[test]
fn while_filtering_a_matching_page_keeps_its_area_above_it_and_hides_the_rest() {
    let mut host = host_of(SettingsHostApp::with_registry(shell_shaped()), 1280, 800);
    host.record();
    host.event(&UiEvent::Text("firewall".into()));
    let shown = host.app.listed();
    let at = |name: &str| shown.iter().position(|l| l.trim() == name);
    let area = at("Network and sharing").unwrap_or_else(|| panic!("the group of the matching pages is shown: {shown:?}"));
    let page = at("Firewall").unwrap_or_else(|| panic!("the matching page is shown: {shown:?}"));
    assert!(area < page, "the area is above its page: {shown:?}");
    assert!(shown[area].starts_with(char::is_alphabetic) && shown[page].starts_with("  "), "the page is indented under the area: {shown:?}");
    assert!(at("Vault").is_none() && at("Account").is_none(), "areas with no match are gone: {shown:?}");
    // a word that is only a keyword of a page (not in its name) shows that page and its area too
    let mut host = host_of(SettingsHostApp::with_registry(shell_shaped()), 1280, 800);
    host.record();
    host.event(&UiEvent::Text("wifi".into()));
    let shown = host.app.listed();
    assert!(shown.iter().any(|l| l.trim() == "Network and sharing") && shown.iter().any(|l| l.starts_with("  ") && l.contains("Network")), "{shown:?}");
}

// ---- F-SDK-870: the shared scroll harness over the list of areas and the page beside it

#[test]
fn the_list_of_areas_and_the_page_beside_it_scroll_each_under_the_pointer() {
    use iyakki_ui_sdk::scrolltest::{check, check_isolated, Probe, Touch};
    let mut app = SettingsHostApp::with_registry(shell_shaped());
    // a page that really is longer than a pane of 300 (the Developer mode page is four short tiles now): the keyboard page, with its many switches
    app.open_item("tab:keyboard");
    let mut h = host_of(app, 1280, 300);
    h.record();
    let l = h.record();
    let left = h.app.left_width(l.width, 14.0);
    let tree = Probe::new("the areas", iyakki_ui_sdk::geom::Rect::new(0.0, 60.0, left, l.height - 80.0)).at(left / 2.0, l.height / 2.0);
    let page = Probe::new("the page", iyakki_ui_sdk::geom::Rect::new(left, 0.0, l.width - left, l.height)).at(left + (l.width - left) / 2.0, l.height / 2.0);
    assert!(l.a11y().iter().any(|n| n.name == "Scroll bar"), "the page is longer than a pane of 300: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>());
    for p in [&tree, &page] {
        let s = check(&mut h, p).unwrap_or_else(|e| panic!("{e}"));
        assert!(s.steps_to_end >= 1 && s.touch == Touch::Dragged, "{s:?}");
    }
    check_isolated(&mut h, &tree, &page).unwrap_or_else(|e| panic!("{e}"));
    check_isolated(&mut h, &page, &tree).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn a_page_with_no_panel_is_listed_by_the_title_its_area_declares_and_not_by_its_id() {
    let r = Registry::new().keep_panels_of(&[]);
    assert_eq!(r.page_title("hostaccess"), "Host access");
    assert_eq!(r.page_title("appevents"), "App events");
    assert_eq!(r.page_title("appaccess"), "Apps access");
    assert_eq!(r.page_title("unknownpage"), "Unknownpage", "an unknown page keeps the capitalised id");
}

// ---- the Overview, the tools of the host and a request for another app ----

/// The control named `name` on the frame of this host: its action number.
fn control(host: &mut Host<SettingsHostApp>, name: &str) -> u32 {
    host.record().ops.iter().find_map(|o| if let iyakki_ui_sdk::list::Op::Hit(_, hit) = o { (hit.name == name).then_some(hit.action) } else { None }).unwrap_or_else(|| panic!("no control named {name}"))
}

#[test]
fn the_overview_is_a_panel_of_the_system_area_and_the_first_page_of_it() {
    let r = Registry::new().keep_panels_of(&["system"]);
    let i = r.find("overview").expect("the Overview has its panel");
    let system_start: usize = r.areas().iter().take_while(|a| a.area != "system").map(|a| a.panels).sum();
    assert_eq!(i, system_start, "first in its area");
    let mut host = host_of(SettingsHostApp::with_registry(r).for_person(false, false), 1280, 720);
    host.app.open_item("tab:overview");
    assert!(matches!(host.app.shown_page(), Shown::Panel(_)), "an ordinary person sees it too");
    assert!(host.record().texts().iter().any(|t| t.contains("Everything looks fine.")), "the page says so");
}

#[test]
fn a_button_that_names_another_app_is_handed_to_the_shell_and_the_page_stays() {
    let mut host = host_of(SettingsHostApp::with_registry(Registry::new().keep_panels_of(&["system"])), 1280, 720);
    host.app.open_item("tab:overview");
    let share = control(&mut host, "Share diagnostics");
    assert_eq!(host.app.take_request(), None, "nothing is asked before the tap");
    host.event(&UiEvent::Action(share));
    assert_eq!(host.app.take_request(), Some(("doctor".to_string(), "share".to_string())), "the shell is asked for the DOCTOR app with its item");
    assert!(matches!(host.app.shown_page(), Shown::Panel(_)), "the Overview stays on show");
    assert_eq!(host.app.take_request(), None, "asked once");
    assert_eq!(Open::App("disks".into(), String::new()).request(), ("disks".to_string(), String::new()));
}

#[test]
fn the_host_offers_a_search_tool_a_page_tool_and_the_attention_tool_and_none_of_them_asks() {
    let host = SettingsHostApp::new();
    let names: Vec<(String, bool)> = host.tool_specs().into_iter().map(|t| (t.name, t.ask)).collect();
    assert_eq!(names, vec![("settings_search".to_string(), false), ("settings_page_open".to_string(), false), ("settings_attention_status".to_string(), false)]);
    for t in host.tool_specs() {
        assert!(t.schema.starts_with('{') && !t.description.is_empty(), "{}", t.name);
    }
}

#[test]
fn the_search_tool_finds_pages_with_a_panel_and_classic_pages_and_hides_what_the_person_may_not_use() {
    let mut app = SettingsHostApp::with_registry(shell_shaped());
    let said = app.run_tool("settings_search", r#"{"query":"chime"}"#).unwrap();
    assert!(said.contains("systemsounds") && said.contains("System sounds"), "{said}");
    let classic = app.run_tool("settings_search", r#"{"query":"wifi"}"#).unwrap();
    assert!(classic.contains("Network and sharing"), "a page is found with its group's name: {classic}");
    assert!(!classic.to_lowercase().contains("classic"), "no classic wording in the answer: {classic}");
    assert_eq!(app.run_tool("settings_search", r#"{"query":"zebra"}"#).unwrap(), "No Settings page matches \u{201C}zebra\u{201D}.");
    assert!(app.run_tool("settings_search", r#"{"query":"  "}"#).is_err());
    let mut plain = SettingsHostApp::with_registry(shell_shaped()).for_person(false, false);
    let said = plain.run_tool("settings_search", r#"{"query":"developer"}"#).unwrap();
    assert!(!said.contains("usbc") && !said.contains("(Developer mode"), "an administrator's page is not offered to this person: {said}");
}

#[test]
fn the_page_tool_opens_a_panel_says_when_a_page_is_classic_or_hidden_and_refuses_a_name_that_is_not_a_page() {
    let mut app = SettingsHostApp::with_registry(shell_shaped());
    assert_eq!(app.run_tool("settings_page_open", r#"{"page":"sound"}"#).unwrap(), "Opened Sound.");
    assert!(matches!(app.shown_page(), Shown::Panel(_)));
    assert!(app.run_tool("settings_page_open", r#"{"page":"tab:link"}"#).unwrap().contains("is not in this version yet"));
    assert_eq!(app.shown_page(), &Shown::Classic("tab:link".into()));
    assert!(app.run_tool("settings_page_open", r#"{"page":"nonsense-page"}"#).unwrap_err().contains("settings_search finds ids"));
    assert!(app.run_tool("settings_page_open", "{}").is_err());
    let mut plain = SettingsHostApp::with_registry(shell_shaped()).for_person(false, false);
    assert!(plain.run_tool("settings_page_open", r#"{"page":"developer"}"#).unwrap().contains("not offered to this account"));
    assert!(matches!(plain.shown_page(), Shown::Hidden(_)));
    assert!(app.run_tool("settings_nonsense", "{}").is_err());
}

#[test]
fn the_attention_tool_reads_the_overview_panel_and_says_so_when_there_is_none() {
    let mut app = SettingsHostApp::with_registry(Registry::new().keep_panels_of(&["system"]));
    assert_eq!(app.run_tool("settings_attention_status", "{}").unwrap(), "Everything looks fine.");
    let mut none = SettingsHostApp::with_registry(Registry::new().keep_panels_of(&[]));
    assert!(none.run_tool("settings_attention_status", "{}").is_err());
}

#[test]
fn every_title_an_area_declares_is_the_one_the_host_list_shows_for_its_page() {
    // F-SDK-584: each of the eight areas that declare TITLES (Lane K3 added account); the registry gives every declared page its own title, never its id
    let decls: [(&str, &[(&str, &str)]); 8] = [
        ("account", iyakki_app_settings_account::TITLES),
        ("system", iyakki_app_settings_system::TITLES),
        ("people", iyakki_app_settings_people::TITLES),
        ("agents", iyakki_app_settings_agents::TITLES),
        ("browser", iyakki_app_settings_browser::TITLES),
        ("network", iyakki_app_settings_network::TITLES),
        ("models", iyakki_app_settings_models::TITLES),
        ("voice", iyakki_app_settings_voice::TITLES),
    ];
    let r = Registry::new().keep_panels_of(&[]);
    for (area, titles) in decls {
        assert!(!titles.is_empty(), "the {area} area declares no titles");
        for (page, title) in titles {
            assert!(!title.trim().is_empty(), "{area}/{page} has an empty title");
            assert_eq!(r.page_title(page), *title, "{area}/{page} is listed by its declared title");
        }
    }
}

/// F-SDK-2900: the tools of the panel on show join the host's own, and a call of one of them goes to that panel (and only while it is shown).
#[test]
fn the_tools_of_the_page_on_show_join_the_hosts_and_a_call_goes_to_that_page() {
    let mut app = SettingsHostApp::with_registry(with_fakes());
    let base: Vec<String> = app.tool_specs().into_iter().map(|t| t.name).collect();
    assert_eq!(base, vec!["settings_search", "settings_page_open", "settings_attention_status"], "nothing shown: only the host's");
    app.open_item("tab:git");
    let names: Vec<String> = app.tool_specs().into_iter().map(|t| t.name).collect();
    assert_eq!(&names[..3], &base[..], "the host's tools stay first");
    assert!(names.iter().any(|n| n == "probe_tool"), "the shown page's tool is offered: {names:?}");
    assert_eq!(app.run_tool("probe_tool", "{}").unwrap(), "probe answer");
    app.open_item("tab:appevents");
    assert!(!app.tool_specs().iter().any(|t| t.name == "probe_tool"), "another page: the tool is gone");
    assert!(!app.tool_specs().iter().any(|t| t.name == "dead_tool"), "a page that declares a tool but does not run it offers nothing");
    assert!(app.run_tool("dead_tool", "{}").is_err());
    let unknown = app.run_tool("probe_tool", "{}").unwrap_err();
    assert!(unknown.contains("probe_tool"), "{unknown}");
}

// ---- 2026-12-03 SDK Settings UX pass: the nine groups, the More row, the footer count, the wording

/// The nine groups of the left list, in order (the decisions of 2026-12-03).
const NINE: [&str; 9] = ["Start", "Account and people", "This computer and storage", "Look and screen", "Sound and devices", "Network and sharing", "Models and agents", "Apps and voice", "Developer"];

/// The groups as the list shows them now: (group, pages shown, the More row's label when there is one).
fn groups_shown(host: &Host<SettingsHostApp>) -> Vec<(String, usize, Option<String>)> {
    let mut out: Vec<(String, usize, Option<String>)> = Vec::new();
    for l in host.app.listed() {
        if !l.starts_with(' ') {
            out.push((l.clone(), 0, None));
        } else if let Some(last) = out.last_mut() {
            if l.trim().starts_with("More (") {
                last.2 = Some(l.trim().to_string());
            } else {
                last.1 += 1;
            }
        }
    }
    out
}

#[test]
fn the_left_list_has_the_nine_groups_in_order_and_no_area_headings() {
    let mut host = host_of(SettingsHostApp::new(), 1280, 720);
    host.record();
    let top: Vec<String> = host.app.listed().into_iter().filter(|l| !l.starts_with(' ')).collect();
    assert_eq!(top, NINE, "the headings are the nine plain groups, not the area ids");
}

#[test]
fn every_group_shows_at_most_seven_pages_and_the_rest_sit_behind_one_more_row_with_its_count() {
    let mut host = host_of(SettingsHostApp::new(), 1280, 720);
    host.record();
    let got = groups_shown(&host);
    let want: [(&str, usize, Option<&str>); 9] = [
        ("Start", 4, None),
        ("Account and people", 7, Some("More (5)")),
        ("This computer and storage", 7, Some("More (7)")),
        ("Look and screen", 7, Some("More (1)")),
        ("Sound and devices", 4, None),
        ("Network and sharing", 7, Some("More (6)")),
        ("Models and agents", 7, Some("More (3)")),
        ("Apps and voice", 7, Some("More (3)")),
        ("Developer", 7, Some("More (1)")),
    ];
    assert_eq!(got.len(), 9, "{got:?}");
    for (g, (name, shown, more)) in got.iter().zip(want) {
        assert_eq!(g.0, name);
        assert_eq!(g.1, shown, "{name}: pages shown");
        assert_eq!(g.2.as_deref(), more, "{name}: the More row");
        assert!(g.1 <= 7, "{name}: at most seven pages before More");
    }
}

#[test]
fn a_page_behind_more_is_found_by_its_group_name_and_the_page_in_use_is_shown_even_there() {
    let mut host = host_of(SettingsHostApp::new(), 1280, 720);
    host.record();
    host.event(&UiEvent::Text("look and screen".into()));
    let found = host.app.listed();
    assert!(found.iter().any(|l| l.trim() == "Accessibility"), "the group's page behind More is found by the group's name: {found:?}");
    assert!(found.iter().all(|l| !l.trim().starts_with("More (")), "a search shows matches, not More: {found:?}");
    host.event(&UiEvent::Key(UiKey::Esc));
    host.app.open_item("tab:accessibility");
    let shown = host.app.listed();
    assert!(shown.iter().any(|l| l.trim() == "Accessibility"), "the page in use is shown: {shown:?}");
}

#[test]
fn the_footer_counts_the_real_number_of_pages() {
    let mut host = host_of(SettingsHostApp::new(), 1280, 720);
    let text = host.record().to_text().replace("%20", " ");
    assert!(text.contains("83 pages"), "the footer says the real count: {text}");
    assert!(!text.contains("92 of 92"), "not the classic list's count");
}

#[test]
fn the_hint_line_says_what_to_do_in_plain_words() {
    assert_eq!(HINT, "Type to search. Enter opens a page. Esc goes back.");
    assert_eq!(SettingsHostApp::new().hint(), "Type to search. Enter opens a page. Esc goes back.");
}

#[test]
fn no_string_the_person_sees_says_classic() {
    let mut host = host_of(SettingsHostApp::with_registry(shell_shaped()), 1280, 720);
    host.record();
    assert!(!host.app.listed().iter().any(|l| l.to_lowercase().contains("classic")), "the list");
    host.app.open_item("tab:firewall");
    let text = host.record().to_text().to_lowercase();
    assert!(!text.contains("classic"), "a page with no panel: {text}");
    let answer = host.app.run_tool("settings_search", r#"{"query":"firewall"}"#).unwrap().to_lowercase();
    assert!(!answer.contains("classic"), "the search tool: {answer}");
}

#[test]
fn the_group_names_are_fixed_text_and_every_declared_page_is_in_exactly_one_group() {
    let r = Registry::new();
    let groups = crate::registry::GROUPS;
    assert_eq!(groups.iter().map(|(g, _)| *g).collect::<Vec<_>>(), NINE);
    let placed: Vec<&str> = groups.iter().flat_map(|(_, pages)| pages.iter().copied()).collect();
    let declared = r.declared_pages();
    assert_eq!(declared.len(), 83);
    assert_eq!(placed.len(), 83, "all 83 declared pages are placed");
    for p in &declared {
        assert_eq!(placed.iter().filter(|x| *x == p).count(), 1, "{p} is in exactly one group");
    }
    for p in &placed {
        assert!(declared.contains(p), "{p} is a declared page");
    }
}

/// Lane K3 (Q-UX2-FOLLOW 2): the Account area's three pages named by their real titles, not by their ids (the area declared no TITLES).
#[test]
fn k3_the_account_area_pages_have_their_real_titles() {
    let r = Registry::new().keep_panels_of(&[]);
    assert_eq!(r.page_title("vaultstate"), "Vault state");
    assert_eq!(r.page_title("enchome"), "Encrypted home");
    assert_eq!(r.page_title("secretproviders"), "Secret providers");
}

/// A page with a dialog: a tap in the page opens it, Esc closes it (and says Stay); with none open Esc is the page's Back.
struct Modal {
    open: std::rc::Rc<std::cell::Cell<bool>>,
}

impl SettingsPanel for Modal {
    fn id(&self) -> &'static str {
        "modalpage"
    }
    fn title(&self) -> String {
        "Modal page".into()
    }
    fn area(&self) -> &'static str {
        "agents"
    }
    fn group(&self) -> &'static str {
        "Apps & AI"
    }
    fn keywords(&self) -> &'static str {
        ""
    }
    fn port(&self) -> &'static str {
        "FakePort"
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        match ev {
            UiEvent::Gesture(iyakki_ui_sdk::event::Gesture::Tap { .. }) | UiEvent::Action(7777) => {
                self.open.set(true);
                UiFlow::Stay
            }
            UiEvent::Key(UiKey::Esc) if self.open.get() => {
                self.open.set(false);
                UiFlow::Stay
            }
            UiEvent::Key(UiKey::Esc) => UiFlow::Back,
            _ => UiFlow::Stay,
        }
    }
    fn view(&mut self, _canvas: &mut dyn Canvas, _cx: &UiCx) {}
}

// KI-13403 (seen on the HP Pavilion 16: Settings, Fleet, Create fleet, Esc closed the whole of Settings): a page chosen from the list by a tap and then tapped in
// has a dialog open; Esc belongs to the dialog, not to the list.
#[test]
fn esc_closes_the_dialog_of_a_page_the_person_tapped_in_and_does_not_leave_settings() {
    let open = std::rc::Rc::new(std::cell::Cell::new(false));
    let mut r = Registry::default();
    r.extend("agents", "Apps & AI", &["modalpage"], vec![Box::new(Modal { open: open.clone() })]);
    let mut host = host_of(SettingsHostApp::with_registry(r), 1280, 720);
    let l = host.record();
    let a = l.ops.iter().find_map(|o| if let iyakki_ui_sdk::list::Op::Hit(_, h) = o { (h.name == "Modal page" && h.action != 0).then_some(h.action) } else { None }).expect("the page is in the list");
    host.event(&UiEvent::Action(a));
    assert!(matches!(host.app.shown_page(), Shown::Panel(_)));
    // the keys went back to the list (an Esc the page answered with Back, or a tap on the list's Clear button), the person then taps in the page
    assert_eq!(host.event(&UiEvent::Key(UiKey::Esc)), UiFlow::Stay, "the page's own Esc gives the list back");
    // a tap in the page (right of the list) opens its dialog
    host.event(&UiEvent::Gesture(iyakki_ui_sdk::event::Gesture::Tap { x: 900.0, y: 300.0 }));
    assert!(open.get(), "the tap reached the page");
    assert_eq!(host.event(&UiEvent::Key(UiKey::Esc)), UiFlow::Stay, "Esc closes the dialog, Settings stays");
    assert!(!open.get(), "the dialog is closed");
}

// KI-15201 (seen on the HP Pavilion 16 with the new UI patch, `dev input click "Create fleet"` while the search box had the keys): a button of the page reaches
// the host as an action, not as a tap; the page must get the keys then too, so Esc closes its dialog and does not leave Settings.
#[test]
fn esc_closes_the_dialog_a_page_button_opened_by_an_action_while_the_search_box_had_the_keys() {
    let open = std::rc::Rc::new(std::cell::Cell::new(false));
    let mut r = Registry::default();
    r.extend("agents", "Apps & AI", &["modalpage"], vec![Box::new(Modal { open: open.clone() })]);
    let mut host = host_of(SettingsHostApp::with_registry(r), 1280, 720);
    let l = host.record();
    let a = l.ops.iter().find_map(|o| if let iyakki_ui_sdk::list::Op::Hit(_, h) = o { (h.name == "Modal page" && h.action != 0).then_some(h.action) } else { None }).expect("the page is in the list");
    host.event(&UiEvent::Action(a));
    assert_eq!(host.event(&UiEvent::Key(UiKey::Esc)), UiFlow::Stay, "the page's own Esc gives the list back: the search box has the keys");
    host.event(&UiEvent::Action(7777)); // a button of the page
    assert!(open.get(), "the action reached the page");
    assert_eq!(host.event(&UiEvent::Key(UiKey::Esc)), UiFlow::Stay, "Esc closes the dialog, Settings stays");
    assert!(!open.get(), "the dialog is closed");
}
