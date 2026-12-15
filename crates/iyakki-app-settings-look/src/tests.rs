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
use crate::kit::Btn;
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
    // a heading and its row can share a name: the control is the one that does something
    let pick = |want: bool| l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name && (h.action != 0) == want).then_some(h.action) } else { None });
    pick(true).or_else(|| pick(false)).unwrap_or_else(|| panic!("no control named {name}"))
}

/// The "More" button of the chosen card, when the page is a list of cards and the control is not on the page itself.
fn chosen_card_menu(l: &DisplayList, name: &str) -> Option<u32> {
    let chosen = l.ops.iter().find_map(|o| if let Op::Hit(_, x) = o { (x.role == Role::Button && x.state & iyakki_ui_sdk::canvas::Hit::SELECTED != 0 && x.action != 0).then(|| x.name.clone()) } else { None })?;
    let _ = name;
    l.ops.iter().find_map(|o| if let Op::Hit(_, x) = o { (x.name == format!("More ({chosen})") && x.action != 0).then_some(x.action) } else { None })
}

fn has_control(l: &DisplayList, name: &str) -> bool {
    l.ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == name))
}

fn act(h: &mut Host<PanelApp>, name: &str) {
    let l = h.record();
    // a page with many buttons keeps the rest behind "More"; a choice shows its options only while it is open: a person opens it first, as the test does
    let a = if has_control(&l, name) {
        action_of(&l, name)
    } else if let Some((row, _)) = name.rsplit_once(": ").filter(|(row, _)| has_control(&l, row)) {
        let open = action_of(&l, row);
        if open == 0 {
            // a row that cannot be changed opens nothing: nothing to press
            return;
        }
        h.event(&UiEvent::Action(open));
        action_of(&h.record(), name)
    } else if let Some(menu) = chosen_card_menu(&l, name) {
        // an item's button lives in the menu of its card: open the chosen card's menu, as a person would
        h.event(&UiEvent::Action(menu));
        let l = h.record();
        let n = l.ops.iter().find_map(|o| if let Op::Hit(_, x) = o { ((x.name == name || x.name.starts_with(&format!("{name} ("))) && x.action != 0).then(|| x.name.clone()) } else { None }).unwrap_or_else(|| panic!("no control named {name} in the chosen card's menu"));
        action_of(&l, &n)
    } else if name.starts_with("Wallpaper ") && has_control(&l, "Wallpaper") {
        let open = action_of(&l, "Wallpaper");
        h.event(&UiEvent::Action(open));
        action_of(&h.record(), name)
    } else if has_control(&l, "More") {
        let more = action_of(&l, "More");
        h.event(&UiEvent::Action(more));
        action_of(&h.record(), name)
    } else {
        action_of(&l, name)
    };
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
has_base!(AppearanceState, LayoutState, ViewsState, WidgetsMem);

#[path = "widgets_tests.rs"]
mod widgets_tests;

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
            let reads = t.name.ends_with("_list") || t.name.ends_with("_status") || ["display_look", "display_wallpaper", "display_fonts", "display_type", "display_board", "display_themes", "display_dock", "display_sdk_apps", "display_skin", "stock_news", "stock_brief", "quotes_refresh"].contains(&t.name.as_str());
            assert_eq!(t.ask, !reads, "{}: a tool that changes something asks, a read tool does not", t.name);
        }
    }
    for n in ["display_look_set", "display_wallpaper_set", "display_dock_set", "display_font_set", "display_type_set", "display_sdk_apps_set", "display_skin", "display_skin_set", "home_layout_list", "home_layout_group", "views_make", "views_list", "views_lock"] {
        assert!(names.contains(n), "{n}");
    }
}

#[test]
fn the_code_names_no_machine_access_and_no_colour_of_its_own() {
    for (name, code) in [("lib.rs", include_str!("lib.rs")), ("kit.rs", include_str!("kit.rs")), ("ports.rs", include_str!("ports.rs")), ("appearance.rs", include_str!("appearance.rs")), ("homelayout.rs", include_str!("homelayout.rs")), ("views.rs", include_str!("views.rs")), ("widgets.rs", include_str!("widgets.rs"))] {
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
    assert!(rows.len() >= 7 && rows.iter().all(|r| r.0.starts_with("sdk_") && r.1.ends_with("(new screens, experimental)") && !r.2.is_empty()));
    // a tall pane shows the section and every switch
    let mut tall = host(Box::new(AppearancePanel::new(Box::new(m.clone()))), 1280, 6000);
    assert!(says(&mut tall, "New screens (experimental)"));
    for r in &rows {
        assert!(has_control(&tall.record(), &r.1), "no switch named {}", r.1);
    }
    // a switch works and is audited under the old name
    act(&mut tall, "Runs full timeline (new screens, experimental)");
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
    act(&mut h, "Icon shape: Circle");
    assert_eq!(m.0.borrow().choices["iconshape"].1, 1);
    act(&mut h, "Text font: Liberation Sans (SIL OFL)");
    act(&mut h, "Line height: Loose");
    act(&mut h, "Tabular figures");
    act(&mut h, "Calendar (new screens, experimental)");
    act(&mut h, "Dock: Left");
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
    act(&mut h, "Look");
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
    act(&mut h, "Icon style: Flat");
    assert!(says(&mut h, "disk full"));
    assert_eq!(m.0.borrow().choices["iconstyle"].1, 0);
    assert!(audits(&m.0).is_empty());
    assert!(h.record().ops.iter().any(|o| matches!(o, Op::Hit(_, x) if x.name == "Icon style" && x.value.eq_ignore_ascii_case(&m.0.borrow().choices["iconstyle"].0[0]))), "the row shows what the port holds");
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
    act(&mut h, "Icon shape: Circle");
    act(&mut h, "Dock: Off");
    act(&mut h, "Launcher: List");
    assert!(has_control(&h.record(), "Preview: circle icons, gradient style, launcher list, dock off"));
}

#[test]
fn appearance_the_dock_pins_the_next_app_takes_the_last_out_and_says_when_it_is_full() {
    let m = MemAppearance::new();
    let mut h = host(Box::new(AppearancePanel::new(Box::new(m.clone()))), 1280, 4000);
    assert!(says(&mut h, "Pinned: 3 in the dock (Chat, Browser, IDE)."));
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
    assert!(says(&mut h, "no skin file"), "the line is there even when there is none");
    assert!(!has_control(&h.record(), "Remove the skin file"), "nothing to take away");
    m.0.borrow_mut().skin = Some("the skin file is in use".into());
    act(&mut h, "Icon shape: Circle"); // any event makes the page read the port again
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
    let more = action_of(&l, "More (1  Main)");
    h.event(&UiEvent::Action(more));
    let l = h.record();
    assert!(!l.a11y().iter().any(|n| n.name.starts_with("Delete view")), "the last view has no Delete in its menu");
    key(&mut h, UiKey::Char('x'));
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
fn a_page_with_four_hundred_rows_numbers_every_one_as_it_is_drawn_and_drops_none() {
    let mut kit = crate::kit::Kit::new();
    kit.set(vec![many("z", 400)]);
    assert_eq!((kit.dropped(), kit.sections()[0].specs.len()), (0, 400));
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

// ---- F-SDK-2900 (lane LA, 2026-12-03, test first): the Appearance page runs its tools ----

#[test]
fn appearance_reads_answer_at_once_and_change_nothing() {
    let m = MemAppearance::new();
    let mut p = AppearancePanel::new(Box::new(m.clone()));
    assert!(p.runs_tools());
    let n = audits(&m.0).len();
    let look = p.run_tool("display_look", "{}").unwrap();
    assert!(look.contains("Look: Default") && look.contains("Icon style: gradient") && look.contains("Dock: bottom"), "{look}");
    assert!(p.run_tool("display_fonts", "{}").unwrap().contains("Text font: DejaVu Sans (Bitstream Vera)"));
    let typ = p.run_tool("display_type", "{}").unwrap();
    assert!(typ.contains("Line height: normal") && typ.contains("Tabular figures: off"), "{typ}");
    assert!(p.run_tool("display_dock", "{}").unwrap().contains("Chat, Browser, IDE"));
    let sdk = p.run_tool("display_sdk_apps", "{}").unwrap();
    assert!(sdk.contains("radio: off") && sdk.contains("Use the new screens everywhere (experimental): off"), "{sdk}");
    assert!(p.run_tool("display_wallpaper", "{}").unwrap().contains("no background"));
    assert!(p.run_tool("display_skin", "{}").unwrap().contains("no skin file"));
    assert_eq!(audits(&m.0).len(), n, "a read audits nothing");
}

#[test]
fn appearance_look_set_takes_a_choice_or_a_switch_by_word_and_refuses_the_rest_in_words() {
    let m = MemAppearance::new();
    let mut p = AppearancePanel::new(Box::new(m.clone()));
    p.run_tool("display_look_set", r#"{"choice":"iconstyle","value":"glass"}"#).unwrap();
    assert_eq!(m.0.borrow().choices["iconstyle"].1, 3);
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.display.look".to_string(), "iconstyle glass".to_string()), "the same audit line as the row");
    p.run_tool("display_look_set", r#"{"choice":"bar_clock","value":"off"}"#).unwrap();
    assert!(!m.0.borrow().flags["bar_clock"]);
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.display.look".to_string(), "bar_clock off".to_string()));
    let n = audits(&m.0).len();
    let before = m.0.borrow().choices["iconstyle"].1;
    let e = p.run_tool("display_look_set", r#"{"choice":"iconstyle","value":"neon"}"#).unwrap_err();
    assert!(e.contains("gradient") && e.contains("3d"), "the refusal names the words there are: {e}");
    assert_eq!(m.0.borrow().choices["iconstyle"].1, before, "a refused word changes nothing");
    assert_eq!(audits(&m.0).len(), n);
    assert!(p.run_tool("display_look_set", r#"{"choice":"bar_clock","value":"maybe"}"#).unwrap_err().contains("on or off"));
    assert!(p.run_tool("display_look_set", r#"{"choice":"look","value":"Compact"}"#).unwrap_err().contains("Appearance page"), "the Look sets the background too: the page does it");
    assert!(p.run_tool("display_look_set", r#"{"choice":"nope","value":"x"}"#).is_err());
    assert_eq!(audits(&m.0).len(), n);
}

#[test]
fn appearance_font_type_and_wallpaper_sets_validate_against_the_lists() {
    let m = MemAppearance::new();
    let mut p = AppearancePanel::new(Box::new(m.clone()));
    p.run_tool("display_font_set", r#"{"font":"Liberation Mono"}"#).unwrap();
    assert_eq!(m.0.borrow().choices["codefont"].1, 1, "a code font word goes to the code font row");
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.display.font".to_string(), "codefont Liberation Mono (SIL OFL)".to_string()));
    let n = audits(&m.0).len();
    assert!(p.run_tool("display_font_set", r#"{"font":"Comic Sans"}"#).unwrap_err().contains("DejaVu Sans"));
    assert_eq!(audits(&m.0).len(), n);
    p.run_tool("display_type_set", r#"{"setting":"line=tight"}"#).unwrap();
    assert_eq!(m.0.borrow().choices["line"].1, 0);
    p.run_tool("display_type_set", r#"{"setting":"tabular=on"}"#).unwrap();
    assert!(m.0.borrow().flags["tabular"]);
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.display.type".to_string(), "tabular on".to_string()));
    assert!(p.run_tool("display_type_set", r#"{"setting":"line=huge"}"#).is_err());
    assert!(p.run_tool("display_type_set", r#"{"setting":"nothing"}"#).is_err());
    let key = iyakki_ui_sdk::wallpaper::ALL[0].key();
    p.run_tool("display_wallpaper_set", &format!(r#"{{"wallpaper":"{key}"}}"#)).unwrap();
    assert_eq!(m.0.borrow().kept_wallpaper.as_deref(), Some(key));
    let n = audits(&m.0).len();
    assert!(p.run_tool("display_wallpaper_set", r#"{"wallpaper":"not-a-wallpaper"}"#).unwrap_err().contains("wallpaper"));
    assert_eq!(m.0.borrow().kept_wallpaper.as_deref(), Some(key));
    assert_eq!(audits(&m.0).len(), n);
}

#[test]
fn appearance_dock_sdk_and_skin_changes_go_through_the_page_or_are_refused_in_words() {
    let m = MemAppearance::new();
    let mut p = AppearancePanel::new(Box::new(m.clone()));
    p.run_tool("display_dock_set", r#"{"app":"pin"}"#).unwrap();
    assert_eq!(m.0.borrow().pinned.len(), 4);
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.display.dock".to_string(), "pin".to_string()));
    p.run_tool("display_dock_set", r#"{"app":"usual"}"#).unwrap();
    assert_eq!(m.0.borrow().pinned, vec!["Chat", "Browser", "IDE"]);
    assert!(p.run_tool("display_dock_set", r#"{"app":"Radio"}"#).unwrap_err().contains("pin"));
    p.run_tool("display_sdk_apps_set", r#"{"app":"radio","on":true}"#).unwrap();
    assert!(m.0.borrow().flags["sdk_radio"]);
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.display.sdk_apps".to_string(), "sdk_radio on".to_string()));
    p.run_tool("display_sdk_apps_set", r#"{"app":"all","on":false}"#).unwrap();
    assert!(!m.0.borrow().flags["sdk_radio"]);
    assert!(p.run_tool("display_sdk_apps_set", r#"{"app":"radio"}"#).is_err(), "a switch needs on: true or false");
    assert!(p.run_tool("display_sdk_apps_set", r#"{"app":"nope","on":true}"#).unwrap_err().contains("radio"));
    let n = audits(&m.0).len();
    assert!(p.run_tool("display_skin_set", r#"{"text":"button { color: red }"}"#).unwrap_err().contains("chat"), "a skin text is kept in chat, checked first");
    assert_eq!(audits(&m.0).len(), n);
    assert!(p.run_tool("display_skin_set", r#"{"text":""}"#).unwrap_err().contains("no skin file"));
    m.0.borrow_mut().skin = Some("skin in use".into());
    p.run_tool("display_skin_set", r#"{"text":""}"#).unwrap();
    assert!(m.0.borrow().skin.is_none());
    assert_eq!(audits(&m.0).last().unwrap(), &("settings.display.skin_file".to_string(), "removed".to_string()));
    for t in ["display_board", "display_board_set", "display_themes", "display_theme_set"] {
        assert!(p.run_tool(t, "{}").unwrap_err().contains("chat"), "{t} is not on this page");
    }
    assert!(p.run_tool("display_nope", "{}").unwrap_err().contains("no tool"));
}

// ---- F-SDK-2900 (lane LA, 2026-12-03, test first): the home layout page runs its tools ----

#[test]
fn home_layout_tools_list_and_change_groups_by_name_and_the_page_audits_them() {
    let m = MemHomeLayout::new();
    let mut p = HomeLayoutPanel::new(Box::new(m.clone()));
    assert!(p.runs_tools());
    let n0 = audits(&m.0).len();
    let listed = p.run_tool("home_layout_list", "{}").unwrap();
    assert!(listed.contains("Work: Chat") && listed.contains("System: Settings"), "{listed}");
    assert_eq!(audits(&m.0).len(), n0, "a list audits nothing");
    p.run_tool("home_layout_group", r#"{"action":"make","name":"Games"}"#).unwrap();
    assert!(m.0.borrow().groups.iter().any(|g| g.name == "Games" && !g.builtin));
    assert_eq!(audits(&m.0).last().unwrap(), &("layout.group".to_string(), "Games".to_string()), "the same audit line as the form");
    assert!(p.run_tool("home_layout_group", r#"{"action":"make","name":"games"}"#).is_err(), "a name that exists is refused in words");
    p.run_tool("home_layout_group", r#"{"action":"move","tile":"Radio","name":"Games"}"#).unwrap();
    assert_eq!(m.0.borrow().tiles.iter().find(|t| t.key == "radio").unwrap().group, "Games");
    p.run_tool("home_layout_group", r#"{"action":"rename","name":"Games","to":"Play"}"#).unwrap();
    assert!(m.0.borrow().groups.iter().any(|g| g.name == "Play"));
    assert_eq!(audits(&m.0).last().unwrap(), &("layout.group".to_string(), "Play".to_string()));
    p.run_tool("home_layout_group", r#"{"action":"delete","name":"Play"}"#).unwrap();
    assert!(!m.0.borrow().groups.iter().any(|g| g.name == "Play"));
    assert_eq!(audits(&m.0).last().unwrap(), &("layout.group.delete".to_string(), "own-games".to_string()));
    p.run_tool("home_layout_group", r#"{"action":"make","name":"Zed"}"#).unwrap();
    assert!(p.run_tool("home_layout_group", r#"{"action":"earlier","name":"Zed"}"#).is_err(), "a group does not move past a built-in one");
    let n = audits(&m.0).len();
    assert!(p.run_tool("home_layout_group", r#"{"action":"delete","name":"Work"}"#).unwrap_err().contains("built-in"));
    assert!(p.run_tool("home_layout_group", r#"{"action":"rename","name":"Work","to":"Office"}"#).unwrap_err().contains("built-in"));
    assert!(p.run_tool("home_layout_group", r#"{"action":"earlier","name":"Web"}"#).unwrap_err().contains("built-in"));
    assert!(p.run_tool("home_layout_group", r#"{"action":"move","tile":"Chat","name":"Nope"}"#).unwrap_err().contains("There is no group"));
    assert!(p.run_tool("home_layout_group", r#"{"action":"move","tile":"Nope","name":"Work"}"#).is_err());
    assert!(p.run_tool("home_layout_group", r#"{"action":"explode"}"#).unwrap_err().contains("make, rename, delete"));
    assert!(p.run_tool("home_layout_group", r#"{"name":"Work"}"#).is_err(), "an action is needed");
    assert_eq!(audits(&m.0).len(), n, "a refused change audits nothing");
    assert!(p.run_tool("home_layout_nope", "{}").unwrap_err().contains("no tool"));
}

// ---- a page with many buttons: the main ones and "More" (owner 2026-12-06) ----

#[test]
fn a_page_with_many_buttons_shows_its_main_ones_and_a_more_button_that_opens_the_rest_without_overlap() {
    for (w, hgt, scale) in [(1280u32, 1800u32, 1.0f32), (360, 2400, 1.0), (360, 3000, 3.0)] {
        let mut kit = crate::kit::Kit::new();
        kit.set_buttons(vec![Btn::new("a", "Alpha", true), Btn::new("b", "Rename", false), Btn::new("c", "Gamma", false), Btn::new("d", "Delta", false), Btn::new("e", "Epsilon", false)]);
        let mut h = host(Box::new(Pages(kit)), w, hgt);
        h.text_scale = scale;
        h.resize(w as f32, hgt as f32);
        let l = h.record();
        assert!(has_control(&l, "More"), "{w}x{hgt} x{scale}: {:?}", l.texts());
        assert!(!has_control(&l, "Rename"), "{w}: the rest is behind More");
        let more = action_of(&l, "More");
        h.event(&UiEvent::Action(more));
        let l = h.record();
        assert!(has_control(&l, "Rename"), "{w}: More opens the rest");
        let hits: Vec<(iyakki_ui_sdk::geom::Rect, u32, String)> = l.ops.iter().filter_map(|o| if let Op::Hit(r, x) = o { (x.action != 0 && x.action != 100).then(|| (*r, x.action, x.name.clone())) } else { None }).collect();
        for (r, _, n) in &hits {
            assert!(r.x >= -0.5 && r.x + r.w <= w as f32 + 0.5, "{w} x{scale}: {n} runs off the side {r:?}");
        }
        for (i, a) in hits.iter().enumerate() {
            for b in hits.iter().skip(i + 1) {
                if a.1 == b.1 { continue; }
                let ox = (a.0.right().min(b.0.right()) - a.0.x.max(b.0.x)).max(0.0);
                let oy = (a.0.bottom().min(b.0.bottom()) - a.0.y.max(b.0.y)).max(0.0);
                assert!(ox * oy < 4.0, "{w} x{scale}: `{}` and `{}` overlap", a.2, b.2);
            }
        }
    }
}

// ---- the Settings look: rows in one rounded group under a bold heading (owner 2026-12-06) ----

fn laid_out(h: &mut Host<PanelApp>, w: u32, what: &str) {
    let l = h.record();
    let hits: Vec<(iyakki_ui_sdk::geom::Rect, u32, String)> = l.ops.iter().filter_map(|o| if let Op::Hit(r, x) = o { (x.action != 0 && x.action != 100).then(|| (*r, x.action, x.name.clone())) } else { None }).collect();
    for (r, _, n) in &hits {
        assert!(r.x >= -0.5 && r.x + r.w <= w as f32 + 0.5, "{what} {w}: {n} runs off the side {r:?}");
        assert!(r.w >= 20.0 && r.h >= 20.0, "{what} {w}: {n} is too small");
    }
    for (i, a) in hits.iter().enumerate() {
        for b in hits.iter().skip(i + 1) {
            if a.1 == b.1 {
                continue;
            }
            let ox = (a.0.right().min(b.0.right()) - a.0.x.max(b.0.x)).max(0.0);
            let oy = (a.0.bottom().min(b.0.bottom()) - a.0.y.max(b.0.y)).max(0.0);
            assert!(ox * oy < 4.0, "{what} {w}: `{}` and `{}` overlap", a.2, b.2);
        }
    }
}

#[test]
fn a_choice_is_a_row_with_its_value_and_a_chevron_its_options_open_under_it_one_is_picked_and_it_closes() {
    let mut h = host(Box::new(AppearancePanel::new(Box::new(MemAppearance::new()))), 1280, 3000);
    let l = h.record();
    let row = l.ops.iter().find_map(|o| if let Op::Hit(_, x) = o { (x.name == "Icon style" && x.action != 0).then(|| x.value.clone()) } else { None }).expect("the choice is a row");
    assert!(!row.is_empty(), "the value now chosen is shown");
    assert!(!has_control(&l, "Icon style: Gradient"), "the options are closed");
    act(&mut h, "Icon style");
    assert!(has_control(&h.record(), "Icon style: Gradient"), "the options are open under the row");
    act(&mut h, "Icon style: Gradient");
    assert!(!has_control(&h.record(), "Icon style: Gradient"), "the choice closed after the pick");
}

#[test]
fn escape_closes_an_open_choice_first_and_then_leaves() {
    let mut h = host(Box::new(AppearancePanel::new(Box::new(MemAppearance::new()))), 1280, 3000);
    act(&mut h, "Icon style");
    assert!(has_control(&h.record(), "Icon style: Gradient"));
    assert_eq!(h.event(&UiEvent::Key(UiKey::Esc)), Flow::Stay);
    assert!(!has_control(&h.record(), "Icon style: Gradient"));
    assert_eq!(h.event(&UiEvent::Key(UiKey::Esc)), Flow::Back);
}

#[test]
fn the_settings_rows_fit_at_three_sizes_and_text_3x_also_with_a_choice_open() {
    for (w, hgt) in [(1280u32, 3000u32), (800, 3000), (360, 4000)] {
        for scale in [1.0f32, 3.0] {
            let mut h = host(Box::new(AppearancePanel::new(Box::new(MemAppearance::new()))), w, hgt);
            h.text_scale = scale;
            h.resize(w as f32, hgt as f32);
            laid_out(&mut h, w, "rows");
            act(&mut h, "Icon style");
            laid_out(&mut h, w, "open choice");
        }
    }
}

// ---- lists as cards (F-SET-42, owner 2026-12-06) ----

#[test]
fn views_each_view_is_a_card_with_its_state_in_words_and_the_item_buttons_are_in_its_menu() {
    let m = MemViews::new();
    let mut h = host(Box::new(ViewsPanel::new(Box::new(m.clone()))), 1280, 1800);
    act(&mut h, "New view");
    type_text(&mut h, "Docs");
    key(&mut h, UiKey::Enter);
    let l = h.record();
    assert!(has_control(&l, "More (1  Main)") && has_control(&l, "More (2  Docs)"), "{:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>());
    assert!(says(&mut h, "open"), "the state is in words");
    for n in ["Rename", "Delete view", "Earlier", "Later", "Lock"] {
        assert!(!has_control(&l, n), "{n} is in the menu of a card, not a button of the page");
    }
    // the menu of the SECOND card renames THAT view
    let l = h.record();
    let more = action_of(&l, "More (2  Docs)");
    h.event(&UiEvent::Action(more));
    assert!(has_control(&h.record(), "Rename (2  Docs)"));
    act(&mut h, "Rename (2  Docs)");
    assert!(says(&mut h, "Rename view"));
    assert_eq!(h.record().a11y().iter().filter(|n| n.name.starts_with("Rename (")).count(), 0, "the menu closes after an item");
}

#[test]
fn home_layout_a_group_and_a_tile_are_cards_and_a_tile_is_moved_from_its_own_menu() {
    let m = MemHomeLayout::new();
    let mut h = host(Box::new(HomeLayoutPanel::new(Box::new(m.clone()))), 1280, 2400);
    let l = h.record();
    assert!(!has_control(&l, "More (Group: Web)") && has_control(&l, "More (Chat)"), "a built-in group has no menu (it cannot be renamed); a tile has one: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>());
    assert!(!has_control(&l, "Move tile") && !has_control(&l, "Put tile back"), "the tile buttons are in the tile's menu");
    assert!(has_control(&l, "New group") && has_control(&l, "More"), "the page keeps what is not about one item (the rest behind More): {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>());
    let more = action_of(&l, "More (Chat)");
    h.event(&UiEvent::Action(more));
    act(&mut h, "Move tile (Chat)");
    assert!(says(&mut h, "Move Chat to"));
}

#[test]
fn widgets_the_stock_bar_is_a_card_with_a_switch_a_main_button_by_state_and_a_menu() {
    let m = MemWidgets::new();
    let mut h = host(Box::new(WidgetsPanel::new(Box::new(m.clone()))), 1280, 1800);
    let l = h.record();
    assert!(has_control(&l, "Stock bar on/off") && has_control(&l, "Consent card (Stock bar)") && has_control(&l, "More (Stock bar)"), "{:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>());
    assert!(says(&mut h, "Needs your yes"), "the state is in words");
    act(&mut h, "Consent card (Stock bar)");
    assert!(says(&mut h, "Send my watch list to Finnhub?"));
}

#[test]
fn the_list_cards_fit_at_three_sizes_and_text_3x_also_with_a_menu_open() {
    for (w, hgt) in [(1280u32, 3000u32), (800, 3000), (360, 4000)] {
        for scale in [1.0f32, 3.0] {
            for (what, mut h) in [
                ("views", host(Box::new(ViewsPanel::new(Box::new(MemViews::new()))), w, hgt)),
                ("home layout", host(Box::new(HomeLayoutPanel::new(Box::new(MemHomeLayout::new()))), w, hgt)),
                ("widgets", host(Box::new(WidgetsPanel::new(Box::new(MemWidgets::new()))), w, hgt)),
            ] {
                h.text_scale = scale;
                h.resize(w as f32, hgt as f32);
                laid_out(&mut h, w, what);
                let l = h.record();
                if let Some(a) = l.ops.iter().find_map(|o| if let Op::Hit(_, x) = o { (x.name.starts_with("More (") && x.action != 0).then_some(x.action) } else { None }) {
                    h.event(&UiEvent::Action(a));
                    laid_out(&mut h, w, what);
                }
            }
        }
    }
}

#[test]
fn appearance_the_dock_buttons_and_the_skin_file_are_rows_of_their_groups_and_no_button_stands_loose() {
    let m = MemAppearance::new();
    let mut h = host(Box::new(AppearancePanel::new(Box::new(m.clone()))), 1280, 4000);
    let l = h.record();
    for n in ["Pin an app", "Take the last app out", "Usual dock apps"] {
        assert!(has_control(&l, n), "{n} is a row of the Dock group");
    }
    assert!(has_control(&l, "Wallpaper"), "the wallpaper is one row");
    assert!(!has_control(&l, "Wallpaper Dusk"), "its options are closed");
    act(&mut h, "Wallpaper");
    assert!(has_control(&h.record(), "Wallpaper Dusk"), "they open under the row");
    act(&mut h, "Take the last app out");
    assert!(audits(&m.0).iter().any(|a| a.1 == "unpin"));
}

/// F-SET-91: audit fix 12, the sentence about what always stays in the top bar is said once, not under five rows.
#[test]
fn appearance_the_top_bar_sentence_is_said_once_not_under_five_rows() {
    let p = AppearancePanel::new(Box::new(MemAppearance::new()));
    let said = p.kit().sections().iter().flat_map(|s| s.specs.iter()).filter(|s| s.help.contains("always stay")).count();
    assert_eq!(said, 1, "the sentence is under one row only");
    let bar = p.kit().sections().iter().find(|s| s.title == "Top bar").expect("the Top bar group");
    assert!(bar.specs.iter().all(|s| !s.help.is_empty()), "every row still has its one quiet line");
}

/// F-SET-91: the card copy of the Look area is one control height high (it grows with the text), as the shared rows are (F-SET-110).
#[test]
fn the_card_buttons_of_the_look_area_grow_with_the_text_like_the_control_height() {
    let more_h = |scale: f32| {
        let mut h = host(Box::new(ViewsPanel::new(Box::new(MemViews::new()))), 1280, 3000);
        h.text_scale = scale;
        h.resize(1280.0, 3000.0);
        let l = h.record();
        l.ops.iter().find_map(|o| if let Op::Hit(r, x) = o { x.name.starts_with("More (").then_some(r.h) } else { None }).expect("a card menu button")
    };
    let (one, three) = (more_h(1.0), more_h(3.0));
    assert!(three > one + 1.0, "at text 3x the menu button is taller ({three}) than at 1x ({one})");
}

/// F-SET-91: audit fix 13, the new screens are named in words: no "UI SDK", no "version", the group is "New screens (experimental)".
#[test]
fn appearance_names_the_new_screens_in_words_without_ui_sdk_or_version() {
    let m = MemAppearance::new();
    let rows = m.sdk_apps();
    assert!(rows.iter().any(|r| r.1 == "Editor (new screens, experimental)"), "{rows:?}");
    for w in ["Terminal", "Calendar", "Radio", "Runs", "Chat", "Runs full timeline"] {
        assert!(rows.iter().any(|r| r.1.starts_with(&format!("{w} (new screens"))), "no row named {w}: {rows:?}");
    }
    let master = m.sdk_master();
    let p = AppearancePanel::new(Box::new(m.clone()));
    let mut said: Vec<String> = rows.iter().chain(std::iter::once(&master)).map(|r| format!("{} {}", r.1, r.2)).collect();
    said.extend(p.kit().sections().iter().map(|s| s.title.clone()));
    said.extend(p.kit().sections().iter().flat_map(|s| s.specs.iter()).map(|s| format!("{} {}", s.label, s.help)));
    for s in &said {
        assert!(!s.contains("UI SDK") && !s.contains(" version"), "still says UI SDK or version: {s}");
    }
    assert!(p.kit().sections().iter().any(|s| s.title == "New screens (experimental)"));
}

/// F-SET-91: audit fix 14, one case for the option values of every choice row (each starts with a capital letter, like Default, Compact, Classic).
#[test]
fn appearance_option_values_are_in_one_case() {
    let p = AppearancePanel::new(Box::new(MemAppearance::new()));
    let mut n = 0;
    for s in p.kit().sections().iter().flat_map(|s| s.specs.iter()) {
        if let crate::kit::Kind::Choice(opts) = &s.kind {
            for o in opts {
                n += 1;
                let c = o.chars().next().unwrap();
                assert!(!c.is_lowercase(), "{}: option `{o}` starts in lower case", s.label);
            }
        }
    }
    assert!(n > 10, "the choice rows were not found ({n})");
}
