//! The tests of the `look` area: the area rules (wave 0), then each panel over its in-memory fake: a change saves and is audited, a refusal is shown and
//! the row goes back, an error or a full dock is said, the dialogs and forms of Home layout and Desktop views work with the keyboard, and every page
//! draws inside the pane at five sizes with every control named.

use std::collections::HashSet;

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{Canvas, Role};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

use super::ports::*;
use super::*;

const SIZES: [(u32, u32); 5] = [(320, 568), (360, 740), (800, 480), (1280, 720), (1920, 1080)];

/// A panel as an app, so the SDK host drives it exactly as the Settings host will.
struct PanelApp(Box<dyn SettingsPanel>);

impl UiApp for PanelApp {
    fn id(&self) -> &'static str {
        "settings"
    }
    fn title(&self) -> String {
        self.0.title()
    }
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.0.event(ev, cx)
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        self.0.view(c, cx)
    }
}

fn host(p: Box<dyn SettingsPanel>, w: u32, h: u32) -> Host<PanelApp> {
    Host::new(PanelApp(p), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&["settings"])), Box::new(MemWallpaper::default()))
}

fn action_of(l: &DisplayList, name: &str) -> u32 {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name).then_some(h.action) } else { None }).unwrap_or_else(|| panic!("no control named {name}"))
}

fn has_control(l: &DisplayList, name: &str) -> bool {
    l.ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == name))
}

fn act(h: &mut Host<PanelApp>, name: &str) {
    let l = h.record();
    let a = action_of(&l, name);
    h.event(&UiEvent::Action(a));
}

fn says(h: &mut Host<PanelApp>, part: &str) -> bool {
    h.record().texts().iter().any(|t| t.contains(part))
}

fn type_text(h: &mut Host<PanelApp>, t: &str) {
    h.event(&UiEvent::Text(t.into()));
}

fn key(h: &mut Host<PanelApp>, k: UiKey) {
    h.event(&UiEvent::Key(k));
}

fn audits(m: &std::rc::Rc<std::cell::RefCell<impl HasBase>>) -> Vec<(String, String)> {
    m.borrow().base().audits.clone()
}

trait HasBase {
    fn base(&self) -> &Base;
}
macro_rules! has_base {
    ($($t:ty),*) => {$(impl HasBase for $t { fn base(&self) -> &Base { &self.base } })*};
}
has_base!(AppearanceState, LayoutState, ViewsState);

// ---- the area rules ----

#[test]
fn the_area_depends_on_the_sdk_and_on_settings_libraries_only() {
    let m = include_str!("../Cargo.toml");
    let mut in_deps = false;
    for l in m.lines() {
        if l.starts_with('[') {
            in_deps = l.trim() == "[dependencies]" || l.trim() == "[dev-dependencies]";
        } else if in_deps && l.starts_with("iyakki-") {
            assert!(l.starts_with("iyakki-ui-sdk") || l.starts_with("iyakki-settings-"), "a dependency besides the SDK and the settings libraries: {l}");
        }
    }
}

#[test]
fn the_area_names_its_pages_once_and_every_keyword_belongs_to_one_of_them() {
    assert!(!PAGES.is_empty() && !GROUP.is_empty() && !AREA.is_empty());
    let mut seen = HashSet::new();
    for p in PAGES {
        assert!(seen.insert(*p), "{p} twice");
        assert!(p.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()), "{p} is a plain deep-link name");
    }
    for (page, _) in KEYWORDS {
        assert!(PAGES.contains(page), "keywords for {page}, which this area does not own");
    }
    assert_eq!(AREA, "look");
}

#[test]
fn the_panels_answer_for_exactly_the_pages_of_the_area_with_their_keywords_aliases_and_gates() {
    let ps = panels();
    assert_eq!(ps.len(), PAGES.len());
    for (p, page) in ps.iter().zip(PAGES) {
        assert_eq!(p.id(), *page);
        assert_eq!(p.area(), AREA);
        assert_eq!(p.group(), GROUP);
        assert!(!p.title().is_empty() && !p.port().is_empty());
        assert_eq!(KEYWORDS.iter().find(|k| k.0 == *page).map(|k| k.1), Some(p.keywords()), "{page}: keywords are the old Tab::keywords");
        assert!(p.summary().is_some(), "{page}: a line for the Overview");
        assert_eq!(p.gate(), Gate::EVERYONE, "{page}: the look pages are everyone's own, in the cloud too");
    }
    assert!(ps[0].aliases().contains(&"wallpaper") && ps[0].aliases().contains(&"dock") && ps[0].aliases().contains(&"icons"));
    assert!(ps[2].aliases().contains(&"desktopviews"));
}

#[test]
fn the_chat_tools_keep_their_names_and_the_ones_that_change_something_ask() {
    let mut names = HashSet::new();
    for p in panels() {
        for t in p.tool_specs() {
            assert!(names.insert(t.name.clone()), "{} listed twice", t.name);
            let reads = t.name.ends_with("_list") || t.name.ends_with("_status") || ["display_look", "display_wallpaper", "display_fonts", "display_type", "display_board", "display_themes", "display_dock", "display_sdk_apps", "display_skin"].contains(&t.name.as_str());
            assert_eq!(t.ask, !reads, "{}: a tool that changes something asks, a read tool does not", t.name);
        }
    }
    for n in ["display_look_set", "display_wallpaper_set", "display_dock_set", "display_font_set", "display_type_set", "display_sdk_apps_set", "display_skin", "display_skin_set", "home_layout_list", "home_layout_group", "views_make", "views_list", "views_lock"] {
        assert!(names.contains(n), "{n}");
    }
}

#[test]
fn the_code_names_no_machine_access_and_no_colour_of_its_own() {
    for (name, code) in [("lib.rs", include_str!("lib.rs")), ("kit.rs", include_str!("kit.rs")), ("ports.rs", include_str!("ports.rs")), ("appearance.rs", include_str!("appearance.rs")), ("homelayout.rs", include_str!("homelayout.rs")), ("views.rs", include_str!("views.rs"))] {
        let code = code.split("#[cfg(test)]").next().unwrap();
        for bad in ["rgb(", "rgba(", "std::fs", "std::net", "std::process", "Command::new", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_apps", "\"/proc", "\"/sys", "\"/dev", ".unwrap()"] {
            assert!(!code.contains(bad), "{name} contains {bad}");
        }
    }
}

#[test]
fn every_page_draws_inside_the_pane_at_five_sizes_with_every_control_named() {
    for (w, h) in SIZES {
        for p in panels() {
            let id = p.id();
            let mut host = host(p, w, h);
            let l = host.record();
            assert!(!l.texts().is_empty(), "{id} at {w}x{h} draws no text");
            for o in &l.ops {
                if let Op::Hit(r, hit) = o {
                    assert!(!hit.name.is_empty(), "{id} at {w}x{h}: a control without a name");
                    if hit.role != Role::Text {
                        assert!(r.x >= -0.5 && r.right() <= w as f32 + 0.5, "{id} at {w}x{h}: {} runs out of the pane ({r:?})", hit.name);
                    }
                }
            }
            assert_eq!(host.event(&UiEvent::Key(UiKey::Esc)), Flow::Back, "{id}: Esc leaves the page");
        }
    }
}

#[test]
fn a_page_taller_than_the_pane_scrolls_with_the_wheel_and_the_dialogs_draw_at_every_size() {
    let mut h = host(Box::new(AppearancePanel::new(Box::new(MemAppearance::new()))), 360, 400);
    let before = h.record();
    h.event(&UiEvent::Wheel(-6));
    assert_ne!(before.to_text(), h.record().to_text(), "the wheel moved nothing");
    for (w, ph) in SIZES {
        let mut h = host(Box::new(HomeLayoutPanel::new(Box::new(MemHomeLayout::new()))), w, ph);
        key(&mut h, UiKey::Char('n'));
        let l = h.record();
        assert!(l.texts().iter().any(|t| t.contains("New group")), "the name form at {w}x{ph}");
        assert_eq!(h.event(&UiEvent::Key(UiKey::Esc)), Flow::Stay, "Esc closes the form, it does not leave the page");
        assert_eq!(h.event(&UiEvent::Key(UiKey::Esc)), Flow::Back);
    }
}

// ---- Appearance ----

const MASTER_LABEL: &str = "Use the new screens everywhere (experimental)";

#[test]
fn appearance_has_a_master_switch_that_turns_every_app_row_on_and_off_and_reads_off_after_one_is_turned_off() {
    let m = MemAppearance::new();
    let rows = m.sdk_apps();
    let mut tall = host(Box::new(AppearancePanel::new(Box::new(m.clone()))), 1280, 6000);
    assert!(has_control(&tall.record(), MASTER_LABEL), "the master switch is drawn in the SDK section");
    assert!(!m.flag("sdk_all"), "nothing chosen, so the master reads off");
    // on: every per-app row is on, one audit line under the old name
    act(&mut tall, MASTER_LABEL);
    assert_eq!(flags_on(&m).len(), rows.len(), "every app row is on");
    assert!(m.flag("sdk_all"), "the master reads on when every app is on");
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.display.sdk_apps".to_string(), "sdk_all on".to_string()));
    // one app off: the master reads off, and that app's own switch still works
    act(&mut tall, &rows[0].1);
    assert!(!m.flag("sdk_all") && flags_on(&m).len() == rows.len() - 1);
    act(&mut tall, &rows[0].1);
    assert!(m.flag("sdk_all"), "the one app back on brings the master back on");
    // off: every row goes off
    act(&mut tall, MASTER_LABEL);
    assert!(flags_on(&m).is_empty() && !m.flag("sdk_all"));
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.display.sdk_apps".to_string(), "sdk_all off".to_string()));
}

#[test]
fn the_master_switch_is_a_finger_target_at_every_size_and_text_size() {
    use iyakki_ui_sdk::size::MIN_TOUCH;
    for (w, ph) in SIZES {
        for scale in [1.0f32, 3.0] {
            let mut h = host(Box::new(AppearancePanel::new(Box::new(MemAppearance::new()))), w, ph);
            h.touch = true;
            h.text_scale = scale;
            let l = h.record();
            let r = l.ops.iter().find_map(|o| match o {
                Op::Hit(r, hh) if hh.name == MASTER_LABEL => Some(*r),
                _ => None,
            });
            let r = r.unwrap_or_else(|| panic!("the master switch is not drawn at {w}x{ph} text x{scale}"));
            assert!(r.h >= MIN_TOUCH - 0.5 && r.w >= MIN_TOUCH - 0.5, "the master switch is {} by {} on touch at {w}x{ph} text x{scale}", r.w, r.h);
        }
    }
}


#[test]
fn appearance_has_one_switch_per_app_of_the_port_under_one_section() {
    let m = MemAppearance::new();
    let rows = m.sdk_apps();
    assert!(rows.len() >= 7 && rows.iter().all(|r| r.0.starts_with("sdk_") && r.1.ends_with(" version (experimental)") && !r.2.is_empty()));
    // a tall pane shows the section and every switch
    let mut tall = host(Box::new(AppearancePanel::new(Box::new(m.clone()))), 1280, 6000);
    assert!(says(&mut tall, "Experimental versions on the UI SDK"));
    for r in &rows {
        assert!(has_control(&tall.record(), &r.1), "no switch named {}", r.1);
    }
    // a switch works and is audited under the old name
    act(&mut tall, "RUNS full screen version (experimental)");
    assert!(m.0.borrow().flags["sdk_runlog"]);
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.display.sdk_apps".to_string(), "sdk_runlog on".to_string()));
}

#[test]
fn appearance_is_found_by_the_name_of_any_app_with_a_version() {
    for w in ["store", "k8s", "flows", "doctor", "dash", "experimental", "sdk"] {
        assert!(KEYWORDS.iter().find(|k| k.0 == "appearance").unwrap().1.split_whitespace().any(|x| x == w), "{w}");
        assert!(AppearancePanel::new(Box::new(MemAppearance::new())).keywords().split_whitespace().any(|x| x == w), "{w}");
    }
}

#[test]
fn appearance_a_choice_and_a_switch_are_saved_and_audited_under_the_names_the_old_page_used() {
    let m = MemAppearance::new();
    let mut h = host(Box::new(AppearancePanel::new(Box::new(m.clone()))), 1280, 4000);
    act(&mut h, "Icon shape: circle");
    assert_eq!(m.0.borrow().choices["iconshape"].1, 1);
    act(&mut h, "Text font: Liberation Sans (SIL OFL)");
    act(&mut h, "Line height: loose");
    act(&mut h, "Tabular figures");
    act(&mut h, "CALENDAR version (experimental)");
    act(&mut h, "Dock: left");
    let a = audits(&m.0);
    assert_eq!(a[0], ("settings.display.look".to_string(), "iconshape circle".to_string()));
    assert_eq!(a[1].0, "settings.display.font");
    assert_eq!(a[2], ("settings.display.type".to_string(), "line loose".to_string()));
    assert_eq!(a[3], ("settings.display.type".to_string(), "tabular on".to_string()));
    assert_eq!(a[4], ("settings.display.sdk_apps".to_string(), "sdk_calendar on".to_string()));
    assert_eq!(a[5], ("settings.display.look".to_string(), "dock left".to_string()));
    assert!(m.0.borrow().flags["sdk_calendar"] && m.0.borrow().flags["tabular"]);
}

#[test]
fn appearance_a_list_of_fifteen_looks_shows_every_look_and_each_can_be_tapped_or_reached_by_key() {
    let m = MemAppearance::new();
    let names: Vec<String> = (0..15).map(|i| format!("Look number {i}")).collect();
    m.0.borrow_mut().choices.insert("look".into(), (names.clone(), 0));
    let mut h = host(Box::new(AppearancePanel::new(Box::new(m.clone()))), 1280, 4000);
    let l = h.record();
    for n in &names {
        assert!(has_control(&l, &format!("Look: {n}")), "{n} is drawn");
    }
    for (i, n) in names.iter().enumerate() {
        act(&mut h, &format!("Look: {n}"));
        assert_eq!(m.0.borrow().choices["look"].1, i, "{n} taken");
    }
    // by keyboard from the first one to the last
    m.0.borrow_mut().choices.get_mut("look").unwrap().1 = 0;
    let mut h = host(Box::new(AppearancePanel::new(Box::new(m.clone()))), 1280, 4000);
    h.record();
    for _ in 0..20 {
        key(&mut h, UiKey::Right);
    }
    assert_eq!(m.0.borrow().choices["look"].1, 14, "the last look is reached with the keyboard");
}

#[test]
fn appearance_a_refused_change_is_said_the_row_goes_back_and_nothing_is_audited() {
    let m = MemAppearance::new();
    let mut h = host(Box::new(AppearancePanel::new(Box::new(m.clone()))), 1280, 4000);
    m.0.borrow_mut().base.fail = Some("The Look file could not be written: disk full.".into());
    act(&mut h, "Icon style: flat");
    assert!(says(&mut h, "disk full"));
    assert_eq!(m.0.borrow().choices["iconstyle"].1, 0);
    assert!(audits(&m.0).is_empty());
    assert!(h.record().a11y().iter().any(|n| n.name == "Icon style: gradient"));
}

#[test]
fn appearance_the_wallpaper_is_set_on_the_screen_kept_in_the_look_and_audited() {
    let m = MemAppearance::new();
    let mut h = host(Box::new(AppearancePanel::new(Box::new(m.clone()))), 1280, 4000);
    act(&mut h, "Wallpaper Dusk");
    assert_eq!(m.0.borrow().kept_wallpaper.as_deref(), Some("dusk"));
    assert!(says(&mut h, "Background: Dusk."));
    assert_eq!(audits(&m.0).last().unwrap().0, "settings.display.look");
    m.0.borrow_mut().base.fail = Some("not kept".into());
    act(&mut h, "Wallpaper Meadow");
    assert!(says(&mut h, "not kept"));
    assert_eq!(m.0.borrow().kept_wallpaper.as_deref(), Some("dusk"));
}

#[test]
fn appearance_the_live_preview_follows_the_choices() {
    let m = MemAppearance::new();
    let mut h = host(Box::new(AppearancePanel::new(Box::new(m.clone()))), 1280, 4000);
    assert!(has_control(&h.record(), "Preview: squircle icons, gradient style, launcher paged, dock bottom"));
    act(&mut h, "Icon shape: circle");
    act(&mut h, "Dock: off");
    act(&mut h, "Launcher: list");
    assert!(has_control(&h.record(), "Preview: circle icons, gradient style, launcher list, dock off"));
}

#[test]
fn appearance_the_dock_pins_the_next_app_takes_the_last_out_and_says_when_it_is_full() {
    let m = MemAppearance::new();
    let mut h = host(Box::new(AppearancePanel::new(Box::new(m.clone()))), 1280, 4000);
    assert!(says(&mut h, "Pinned apps: 3 in the dock (Chat, Browser, IDE)"));
    act(&mut h, "Pin an app");
    assert_eq!(m.0.borrow().pinned.last().map(String::as_str), Some("Edit"));
    act(&mut h, "Take the last app out");
    assert_eq!(m.0.borrow().pinned.len(), 3);
    m.0.borrow_mut().pinned = (0..10).map(|i| format!("App{i}")).collect();
    act(&mut h, "Pin an app");
    assert!(says(&mut h, "The dock is full (10 apps)"));
    act(&mut h, "Usual dock apps");
    assert_eq!(m.0.borrow().pinned, vec!["Chat", "Browser", "IDE"]);
    assert_eq!(audits(&m.0).iter().filter(|a| a.0 == "settings.display.dock").count(), 3, "pin, unpin and reset are audited; the refusal is not");
}

/// F-SDK-3900: the page says what the skin file is, offers to take it away only when there is one, audits it and says the result.
#[test]
fn appearance_says_the_skin_file_and_takes_it_away_with_an_audit_line() {
    let m = MemAppearance::new();
    let mut h = host(Box::new(AppearancePanel::new(Box::new(m.clone()))), 1280, 4000);
    assert!(says(&mut h, "Skin file: no skin file"), "the line is there even when there is none");
    assert!(!has_control(&h.record(), "Remove the skin file"), "nothing to take away");
    m.0.borrow_mut().skin = Some("the skin file is in use".into());
    act(&mut h, "Icon shape: circle"); // any event makes the page read the port again
    assert!(says(&mut h, "Skin file: the skin file is in use"));
    act(&mut h, "Remove the skin file");
    assert!(m.0.borrow().skin.is_none());
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.display.skin_file".to_string(), "removed".to_string()));
    assert!(says(&mut h, "The skin file is taken away"));
    assert!(!has_control(&h.record(), "Remove the skin file"));
}

// ---- Home layout ----

#[test]
fn home_layout_a_new_group_is_typed_into_a_form_made_audited_and_listed() {
    let m = MemHomeLayout::new();
    let mut h = host(Box::new(HomeLayoutPanel::new(Box::new(m.clone()))), 1280, 1400);
    act(&mut h, "New group");
    type_text(&mut h, "Games");
    key(&mut h, UiKey::Enter);
    assert_eq!(m.0.borrow().groups.last().unwrap().name, "Games");
    assert_eq!(audits(&m.0).last().unwrap(), &("layout.group".to_string(), "Games".to_string()));
    assert!(says(&mut h, "Made the group Games."));
    assert!(says(&mut h, "Group: Games"));
}

#[test]
fn home_layout_a_name_that_is_refused_stays_in_the_form_with_the_reason() {
    let m = MemHomeLayout::new();
    let mut h = host(Box::new(HomeLayoutPanel::new(Box::new(m.clone()))), 1280, 1400);
    act(&mut h, "New group");
    type_text(&mut h, "Web");
    key(&mut h, UiKey::Enter);
    assert!(says(&mut h, "A group with that name exists."), "the form stays open and says why");
    assert_eq!(m.0.borrow().groups.len(), 4);
    assert!(audits(&m.0).is_empty());
    key(&mut h, UiKey::Esc);
    assert!(!says(&mut h, "A group with that name exists."));
}

#[test]
fn home_layout_only_your_own_groups_are_renamed_deleted_and_put_in_order() {
    let m = MemHomeLayout::new();
    let mut h = host(Box::new(HomeLayoutPanel::new(Box::new(m.clone()))), 1280, 1400);
    // a built-in group is selected first: Rename is not available, the key says why
    key(&mut h, UiKey::Char('r'));
    assert!(says(&mut h, "The built-in groups keep their names."));
    key(&mut h, UiKey::Char('x'));
    assert!(says(&mut h, "The built-in groups cannot be deleted."));
    for n in ["Games", "Music"] {
        act(&mut h, "New group");
        type_text(&mut h, n);
        key(&mut h, UiKey::Enter);
    }
    for _ in 0..4 {
        key(&mut h, UiKey::Down);
    }
    key(&mut h, UiKey::Char(']'));
    assert_eq!(m.0.borrow().groups[4].name, "Music", "the group moved later");
    // the cursor followed Games: delete asks first, then deletes the group the cursor is on
    act(&mut h, "Delete group");
    assert!(says(&mut h, "Delete the group \u{201c}Games\u{201d}?"));
    key(&mut h, UiKey::Esc);
    assert_eq!(m.0.borrow().groups.len(), 6, "Esc turned the question down");
    act(&mut h, "Delete group");
    act(&mut h, "Delete");
    assert_eq!(m.0.borrow().groups.len(), 5);
    assert!(audits(&m.0).iter().any(|a| a.0 == "layout.group.delete"));
    assert!(says(&mut h, "Group deleted."));
}

#[test]
fn home_layout_a_tile_is_moved_to_a_group_and_put_back() {
    let m = MemHomeLayout::new();
    let mut h = host(Box::new(HomeLayoutPanel::new(Box::new(m.clone()))), 1280, 1400);
    for _ in 0..4 {
        key(&mut h, UiKey::Down);
    }
    key(&mut h, UiKey::Enter);
    assert!(says(&mut h, "Move Chat to"), "Enter on a tile asks where to");
    key(&mut h, UiKey::Enter);
    assert!(m.0.borrow().tiles[0].moved, "the first other group is the default choice");
    assert!(says(&mut h, "Moved to Web."));
    act(&mut h, "Put tile back");
    assert!(!m.0.borrow().tiles[0].moved);
    assert!(says(&mut h, "Chat is back in its own group."));
}

#[test]
fn home_layout_the_default_for_new_accounts_is_for_administrators_and_asks_first() {
    let m = MemHomeLayout::new();
    m.0.borrow_mut().base.admin = false;
    let mut h = host(Box::new(HomeLayoutPanel::new(Box::new(m.clone()))), 1280, 1400);
    key(&mut h, UiKey::Char('d'));
    assert!(says(&mut h, "Only an administrator sets the default layout for new accounts."));
    key(&mut h, UiKey::Char('c'));
    assert!(says(&mut h, "Only an administrator clears the default layout for new accounts."));
    assert!(!m.0.borrow().default_set);
    m.0.borrow_mut().base.admin = true;
    h.event(&UiEvent::Resized);
    act(&mut h, "Default for new accounts");
    assert!(says(&mut h, "Use this layout as the default"));
    assert!(!m.0.borrow().default_set, "nothing before the yes");
    act(&mut h, "Use");
    assert!(m.0.borrow().default_set);
    assert_eq!(audits(&m.0).last().unwrap().0, "layout.default.set");
    act(&mut h, "Clear default");
    act(&mut h, "Clear");
    assert!(!m.0.borrow().default_set);
    assert_eq!(audits(&m.0).last().unwrap().0, "layout.default.clear");
    // the dialog was meant for an administrator: one who lost the role between the question and the yes is turned away
    m.0.borrow_mut().default_set = true;
    h.event(&UiEvent::Resized);
    act(&mut h, "Clear default");
    m.0.borrow_mut().base.admin = false;
    act(&mut h, "Clear");
    assert!(m.0.borrow().default_set);
}

#[test]
fn home_layout_reset_asks_first_and_an_error_of_the_port_is_said() {
    let m = MemHomeLayout::new();
    m.0.borrow_mut().tiles[1].moved = true;
    let mut h = host(Box::new(HomeLayoutPanel::new(Box::new(m.clone()))), 1280, 1400);
    act(&mut h, "Reset to default");
    key(&mut h, UiKey::Esc);
    assert!(m.0.borrow().tiles[1].moved);
    act(&mut h, "Reset to default");
    act(&mut h, "Reset");
    assert!(!m.0.borrow().tiles[1].moved);
    m.0.borrow_mut().base.fail = Some("The layout file is busy.".into());
    act(&mut h, "Default for new accounts");
    act(&mut h, "Use");
    assert!(says(&mut h, "The default layout could not be saved."));
}

// ---- Desktop views ----

#[test]
fn views_a_view_is_made_from_a_name_or_a_template_renamed_and_deleted_after_a_question() {
    let m = MemViews::new();
    let mut h = host(Box::new(ViewsPanel::new(Box::new(m.clone()))), 1280, 1600);
    act(&mut h, "New view");
    type_text(&mut h, "Docs");
    key(&mut h, UiKey::Enter);
    assert_eq!(m.0.borrow().views.last().unwrap().name, "Docs");
    assert_eq!(audits(&m.0).last().unwrap(), &("view.edit".to_string(), "Docs".to_string()));
    act(&mut h, "From a template");
    key(&mut h, UiKey::Enter);
    assert_eq!(m.0.borrow().views.last().unwrap().name, "Work");
    assert!(says(&mut h, "Its apps open the first time you switch to it."));
    // rename the one under the cursor (the first)
    act(&mut h, "Rename");
    for _ in 0..4 {
        key(&mut h, UiKey::Backspace);
    }
    type_text(&mut h, "Home");
    key(&mut h, UiKey::Enter);
    assert_eq!(m.0.borrow().views[0].name, "Home");
    act(&mut h, "Delete view");
    assert!(says(&mut h, "Delete the view"));
    act(&mut h, "Delete");
    assert_eq!(m.0.borrow().views.len(), 2);
    assert_eq!(audits(&m.0).last().unwrap().0, "view.delete");
}

#[test]
fn views_the_last_view_cannot_be_deleted_and_the_ninth_is_the_most() {
    let m = MemViews::new();
    let mut h = host(Box::new(ViewsPanel::new(Box::new(m.clone()))), 1280, 1600);
    let l = h.record();
    assert!(l.a11y().iter().any(|n| n.name == "Delete view"), "drawn, not available");
    act(&mut h, "Delete view");
    assert!(!says(&mut h, "Delete the view"), "one view only: no question is asked");
    assert_eq!(m.0.borrow().views.len(), 1);
    for i in 0..8 {
        act(&mut h, "New view");
        type_text(&mut h, &format!("V{i}"));
        key(&mut h, UiKey::Enter);
    }
    assert_eq!(m.0.borrow().views.len(), MAX_VIEWS);
    act(&mut h, "New view");
    assert_eq!(m.0.borrow().views.len(), MAX_VIEWS, "no tenth view: the button is drawn but does nothing");
}

#[test]
fn views_a_name_the_port_refuses_stays_in_the_form_with_the_reason() {
    let m = MemViews::new();
    let mut h = host(Box::new(ViewsPanel::new(Box::new(m.clone()))), 1280, 1600);
    act(&mut h, "New view");
    type_text(&mut h, "AVeryLongNameOfAViewIndeed");
    key(&mut h, UiKey::Enter);
    assert!(says(&mut h, "A view name is 1 to 16 characters."));
    assert_eq!(m.0.borrow().views.len(), 1);
}

#[test]
fn views_lock_the_rows_below_and_the_own_step_keys_are_saved_and_audited() {
    let m = MemViews::new();
    let mut h = host(Box::new(ViewsPanel::new(Box::new(m.clone()))), 1280, 1600);
    act(&mut h, "Lock");
    assert!(m.0.borrow().views[0].locked);
    assert_eq!(audits(&m.0).last().unwrap(), &("view.lock".to_string(), "Main:true".to_string()));
    assert!(says(&mut h, "asks for your password each time you switch to it."));
    act(&mut h, "Unlock");
    assert!(!m.0.borrow().views[0].locked);
    act(&mut h, "Step keys: Both");
    assert_eq!(m.0.borrow().settings.key_set, 2);
    act(&mut h, "Keep each view's window arrangement");
    assert!(m.0.borrow().settings.remember_layout);
    act(&mut h, "One window per app");
    assert!(m.0.borrow().settings.one_window);
    act(&mut h, "After the lock or the screen saver, return to the first view");
    assert!(!m.0.borrow().settings.reset_on_lock);
    let a: Vec<String> = audits(&m.0).into_iter().map(|x| x.0).collect();
    assert!(a.contains(&"view.layout".to_string()) && a.contains(&"view.single".to_string()));
    act(&mut h, "Your own step keys (off)");
    type_text(&mut h, "J");
    key(&mut h, UiKey::Enter);
    type_text(&mut h, "M");
    key(&mut h, UiKey::Enter);
    assert!(says(&mut h, "Use two different letters"), "M is taken by the shell");
    assert_eq!(m.0.borrow().settings.own_keys, None);
    key(&mut h, UiKey::Backspace);
    type_text(&mut h, "K");
    key(&mut h, UiKey::Enter);
    assert_eq!(m.0.borrow().settings.own_keys, Some(("J".to_string(), "K".to_string())));
    assert_eq!(audits(&m.0).last().unwrap(), &("view.keys".to_string(), "own keys on".to_string()));
}

#[test]
fn views_the_keyboard_walks_the_list_and_tab_goes_to_the_rows_below() {
    let m = MemViews::new();
    {
        let mut s = m.0.borrow_mut();
        s.views.push(ViewRow { id: 7, name: "Media".into(), locked: false, tiles: 1 });
    }
    let mut h = host(Box::new(ViewsPanel::new(Box::new(m.clone()))), 1280, 1600);
    key(&mut h, UiKey::Down);
    key(&mut h, UiKey::Char('l'));
    assert!(m.0.borrow().views[1].locked, "the shortcut acts on the view under the cursor");
    key(&mut h, UiKey::Char('['));
    assert_eq!(m.0.borrow().views[0].name, "Media");
    key(&mut h, UiKey::Tab);
    key(&mut h, UiKey::Enter);
    assert_eq!(m.0.borrow().settings.key_set, 0, "Enter on a choice row changes nothing");
    // the rows below: Down walks to the second row (the first switch), Space flips it
    key(&mut h, UiKey::Down);
    key(&mut h, UiKey::Char(' '));
    assert!(!m.0.borrow().settings.reset_on_lock, "the first switch (return to the first view) was flipped off");
}

// ---- F-SDK-870: the shared scroll harness over every page of the area

#[test]
fn every_page_that_does_not_fit_scrolls_by_wheel_trackpad_finger_and_keys() {
    use iyakki_settings_panel::scrollcheck::{audit, problems, scrolled};
    let reports = audit(panels(), 360, 200);
    assert!(problems(&reports).is_empty(), "{}", problems(&reports));
    assert!(scrolled(&reports) >= 1, "a pane of 360 by 200 overflows at least one page of the area: {reports:?}");
}

// ---- a page is never cut short (KI-1510) ----

fn flags_on(m: &MemAppearance) -> Vec<String> {
    m.0.borrow().flags.iter().filter(|(k, on)| k.starts_with("sdk_") && **on).map(|(k, _)| k.clone()).collect()
}

#[test]
fn appearance_with_31_switches_shows_all_of_them_and_each_one_toggles_only_itself() {
    let m = MemAppearance::new();
    m.0.borrow_mut().more_sdk = 24;
    let rows = m.sdk_apps();
    assert_eq!(rows.len(), 31);
    let mut tall = host(Box::new(AppearancePanel::new(Box::new(m.clone()))), 1280, 9000);
    for r in &rows {
        assert!(has_control(&tall.record(), &r.1), "no switch named {}", r.1);
    }
    for (i, r) in rows.iter().enumerate() {
        act(&mut tall, &r.1);
        assert_eq!(flags_on(&m), vec![r.0.clone()], "row {i}: only its own switch turns on");
        act(&mut tall, &r.1);
        assert!(flags_on(&m).is_empty(), "row {i}: and off again");
    }
}

#[test]
fn a_page_of_a_hundred_switches_shows_every_one() {
    let m = MemAppearance::new();
    m.0.borrow_mut().more_sdk = 93;
    let rows = m.sdk_apps();
    assert_eq!(rows.len(), 100);
    let mut tall = host(Box::new(AppearancePanel::new(Box::new(m.clone()))), 1280, 30000);
    for r in rows.iter() {
        assert!(has_control(&tall.record(), &r.1), "no switch named {}", r.1);
    }
    let last = &rows.last().unwrap().1;
    act(&mut tall, last);
    assert_eq!(flags_on(&m), vec![rows.last().unwrap().0.clone()]);
}

/// A panel of plain sections, to put a big section before a small one.
struct Pages(crate::kit::Kit);

impl SettingsPanel for Pages {
    fn id(&self) -> &'static str {
        "pages"
    }
    fn title(&self) -> String {
        "Pages".into()
    }
    fn area(&self) -> &'static str {
        AREA
    }
    fn group(&self) -> &'static str {
        GROUP
    }
    fn keywords(&self) -> &'static str {
        ""
    }
    fn port(&self) -> &'static str {
        "none"
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if let crate::kit::Ev::Change(k, v) = self.0.event(ev) {
            self.0.say(format!("{k}={v}"), true);
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        self.0.draw(c, cx, iyakki_ui_sdk::geom::Rect::new(0.0, 0.0, w, h), &mut |_, _, _| 0.0);
    }
}

fn many(prefix: &str, n: usize) -> crate::kit::Section {
    crate::kit::Section::new(prefix, (0..n).map(|i| crate::kit::Spec::switch(&format!("{prefix}{i}"), &format!("{prefix} {i}"), "", false)).collect())
}

#[test]
fn a_big_section_does_not_take_the_numbers_of_the_next_one_and_the_last_row_of_one_and_the_first_of_the_next_toggle_their_own() {
    let mut kit = crate::kit::Kit::new();
    kit.set(vec![many("a", 31), many("b", 3), many("c", 40), many("d", 2)]);
    assert_eq!(kit.dropped(), 0);
    let mut h = host(Box::new(Pages(kit)), 1280, 20000);
    for (name, key) in [("a 30", "a30"), ("b 0", "b0"), ("b 2", "b2"), ("c 0", "c0"), ("c 39", "c39"), ("d 0", "d0")] {
        act(&mut h, name);
        assert!(says(&mut h, &format!("{key}=1")), "{name} did not toggle {key}");
    }
}

#[test]
fn more_sections_than_eight_are_all_shown() {
    let mut kit = crate::kit::Kit::new();
    kit.set((0..12).map(|i| many(&format!("s{i}x"), 2)).collect());
    let mut h = host(Box::new(Pages(kit)), 1280, 20000);
    for i in 0..12 {
        assert!(has_control(&h.record(), &format!("s{i}x 1")), "section {i} is missing");
    }
    act(&mut h, "s11x 1");
    assert!(says(&mut h, "s11x1=1"));
}

#[test]
fn a_page_with_more_rows_than_there_are_action_numbers_says_so_in_red_and_counts_them() {
    let mut kit = crate::kit::Kit::new();
    kit.set(vec![many("z", 400)]);
    assert!(kit.dropped() > 0 && kit.sections()[0].specs.len() + kit.dropped() == 400);
    let n = kit.dropped();
    let mut h = host(Box::new(Pages(kit)), 1280, 40000);
    assert!(says(&mut h, &format!("{n} rows not shown")));
}

// ---- F-SDK-2900 (lane W4-W2, 2026-12-02, test first): the desktop views page runs its own tools ----

#[test]
fn views_tools_list_the_views_and_the_templates_and_lock_a_view_by_name_with_the_pages_audit_line() {
    let m = MemViews::new();
    m.0.borrow_mut().views.push(ViewRow { id: 2, name: "Work".into(), locked: false, tiles: 3 });
    let mut p = ViewsPanel::new(Box::new(m.clone()));
    assert!(p.runs_tools());
    let said = p.run_tool("views_list", "{}").unwrap();
    assert!(said.contains("Main") && said.contains("Work") && said.contains("3 apps"), "{said}");
    let said = p.run_tool("views_templates_list", "{}").unwrap();
    assert!(said.contains("Work (CHAT, EDIT, CLI)") && said.contains("Media (RADIO)"), "{said}");
    p.run_tool("views_lock", r#"{"name":"work","locked":true}"#).unwrap();
    assert!(m.0.borrow().views[1].locked);
    assert_eq!(audits(&m.0).last().unwrap(), &("view.lock".to_string(), "Work:true".to_string()), "the same audit line as the Lock button");
    let n = audits(&m.0).len();
    assert!(p.run_tool("views_lock", r#"{"name":"Work","locked":true}"#).unwrap().contains("already"), "the state it already has changes nothing");
    assert_eq!(audits(&m.0).len(), n);
    p.run_tool("views_lock", r#"{"name":"Work","locked":false}"#).unwrap();
    assert!(!m.0.borrow().views[1].locked);
    assert!(p.run_tool("views_lock", r#"{"name":"Nope","locked":true}"#).unwrap_err().contains("Main"), "the refusal names the views there are");
    assert!(p.run_tool("views_lock", r#"{"name":"Work"}"#).is_err(), "a lock needs locked: true or false");
    // making, renaming and deleting a view, and the step keys, ask or take a typed name on the page: the core's own tools do those
    for t in ["views_make", "views_rename", "views_delete", "views_keys"] {
        assert!(p.run_tool(t, r#"{"name":"x"}"#).unwrap_err().contains("core"), "{t}");
    }
}
