//! The sweep over EVERY Settings page of the 16 area crates (lane set-c, 2026-12-06; the ratchet the pages of rows and cards answer to): each page is drawn at
//! 1280x720, 800x480 and 360x740 at text 1x and 3x, and at each: no control overlaps another or runs off the side or is smaller than a finger, every control has
//! a name and one name is one control (`UNIQUE_NAME_EXCEPTIONS` lists the pages that still repeat a name: the list may only shrink), the Tab walk reaches every
//! control of the page, and Esc closes an open menu before it leaves the page. The pages are the ones the area crates build over their in-memory fakes (the
//! Browser's come from `preview_panels`: the registry's own list leaves them to the shell).

use super::*;
use iyakki_settings_panel::SettingsPanel;
use iyakki_settings_panel::cardcheck::assert_laid_out;
use iyakki_ui_sdk::app::{Flow as UiFlow, UiApp};
use iyakki_ui_sdk::canvas::{Canvas, Hit, Role};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Mods, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;

/// One page on its own screen, with the keyboard walk on.
pub(super) struct Page(pub(super) Box<dyn SettingsPanel>);

impl UiApp for Page {
    fn id(&self) -> &'static str {
        "settings"
    }
    fn title(&self) -> String {
        self.0.title()
    }
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> UiFlow {
        self.0.event(ev, cx)
    }
    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        self.0.view(canvas, cx)
    }
    fn wants_walk(&self) -> bool {
        true
    }
    fn wants_walk_keys(&self) -> bool {
        true
    }
}

/// Pages that repeat the name of a control (two different controls with one name), by page id: a ratchet, it may only shrink. Filled from the first run.
const UNIQUE_NAME_EXCEPTIONS: &[&str] = &[];

/// Pages that do not close an open menu on Esc before leaving, by page id: a ratchet, it may only shrink. Filled from the first run.
const ESC_LEAVES_MENU_OPEN: &[&str] = &[];

pub(super) fn all_panels() -> Vec<Box<dyn SettingsPanel>> {
    Registry::new().with_panels("browser", iyakki_app_settings_browser::preview_panels()).into_panels()
}

pub(super) fn page(i: usize, size: (u32, u32), scale: f32) -> Host<Page> {
    let p = all_panels().into_iter().nth(i).expect("a page");
    let mut h = Host::new(Page(p), Look::default(), Arrangement::single(size.0, size.1), Box::new(MemDock::knowing(&["settings"])), Box::new(MemWallpaper::default()));
    h.text_scale = scale;
    h.resize(size.0 as f32, size.1 as f32);
    h
}

fn hits(l: &DisplayList) -> Vec<(iyakki_ui_sdk::geom::Rect, Hit)> {
    l.ops.iter().filter_map(|o| if let Op::Hit(r, h) = o { Some((*r, h.clone())) } else { None }).collect()
}

fn walk_roles(r: Role) -> bool {
    matches!(r, Role::Button | Role::Link | Role::Tab | Role::Switch | Role::Slider)
}

#[test]
fn the_sweep_sees_every_page_the_areas_build() {
    let n = all_panels().len();
    assert!(n >= 55, "the pages of the 16 areas: {n}");
}

#[test]
fn every_page_is_laid_out_at_three_sizes_and_text_1x_and_3x_with_named_controls() {
    let n = all_panels().len();
    let mut failures: Vec<String> = Vec::new();
    for i in 0..n {
        for size in [(1280u32, 720u32), (800, 480), (360, 740)] {
            for scale in [1.0f32, 3.0] {
                let mut h = page(i, size, scale);
                let id = h.app.0.id();
                let l = h.record();
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| assert_laid_out(&l, size, id, 100)));
                if let Err(e) = r {
                    let msg = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
                    failures.push(format!("{id} {size:?} text {scale}: {msg}"));
                }
                for (_, x) in hits(&l) {
                    if x.action != 0 && x.name.trim().is_empty() {
                        failures.push(format!("{id} {size:?} text {scale}: a control (action {}) has no name", x.action));
                    }
                }
            }
        }
    }
    failures.sort();
    failures.dedup();
    assert!(failures.is_empty(), "{} problems:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn one_name_is_one_control_on_every_page() {
    let n = all_panels().len();
    let mut bad: Vec<String> = Vec::new();
    for i in 0..n {
        let mut h = page(i, (1280, 3000), 1.0);
        let id = h.app.0.id();
        let l = h.record();
        let mut seen: Vec<(String, u32)> = Vec::new();
        let all = hits(&l);
        // a card's state line is a second hit region of the card's own control (same action, other words): it is not a second control
        let alias = |a: u32, name: &str| all.iter().any(|(_, y)| y.action == a && y.name != name && y.role != Role::Text);
        for (_, x) in all.iter().map(|(r, x)| (*r, x.clone())) {
            if x.action == 0 || x.action == 100 || x.role == Role::Text || alias(x.action, &x.name) {
                continue;
            }
            match seen.iter().find(|(n, _)| *n == x.name) {
                Some((_, a)) if *a != x.action => {
                    if !UNIQUE_NAME_EXCEPTIONS.contains(&id) {
                        bad.push(format!("{id}: `{}` is two controls ({} and {})", x.name, a, x.action));
                    }
                }
                Some(_) => {}
                None => seen.push((x.name.clone(), x.action)),
            }
        }
    }
    bad.sort();
    bad.dedup();
    assert!(bad.is_empty(), "{} repeated names:\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn the_tab_walk_reaches_every_control_of_every_page() {
    let n = all_panels().len();
    let mut bad: Vec<String> = Vec::new();
    for i in 0..n {
        let mut h = page(i, (1280, 3000), 1.0);
        let id = h.app.0.id();
        let l = h.record();
        // one control = one action (the host walk also takes one stop per action); its names are every hit region with that action
        let mut want: Vec<(u32, Vec<String>)> = Vec::new();
        let all = hits(&l);
        for (r, x) in &all {
            let backdrop = r.w >= l.width * 0.9 && r.h >= l.height * 0.9;
            if walk_roles(x.role) && x.action != 0 && x.action != 100 && x.state & Hit::DISABLED == 0 && !backdrop && !want.iter().any(|(a, _)| *a == x.action) {
                want.push((x.action, all.iter().filter(|(_, y)| y.action == x.action).map(|(_, y)| y.name.clone()).collect()));
            }
        }
        let mut seen: Vec<String> = Vec::new();
        for _ in 0..want.len() + 3 {
            h.key(UiKey::Tab, Mods::NONE);
            h.record();
            if let Some(nm) = h.walk_name() {
                if !seen.contains(&nm) {
                    seen.push(nm);
                }
            }
        }
        for (_, names) in &want {
            if !names.iter().any(|n| seen.contains(n)) {
                bad.push(format!("{id}: the walk never reached `{}`", names[0]));
            }
        }
    }
    bad.sort();
    bad.dedup();
    assert!(bad.is_empty(), "{} controls the Tab walk missed:\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn esc_closes_an_open_menu_before_it_leaves_the_page() {
    let n = all_panels().len();
    let mut bad: Vec<String> = Vec::new();
    for i in 0..n {
        let mut h = page(i, (1280, 3000), 1.0);
        let id = h.app.0.id();
        let l = h.record();
        let more = hits(&l).into_iter().find(|(_, x)| x.action != 0 && x.name.starts_with("More (") && x.name.ends_with(')')).map(|(_, x)| x);
        let Some(more) = more else { continue };
        let before = hits(&l).len();
        h.event(&UiEvent::Action(more.action));
        let open = h.record();
        if hits(&open).len() <= before {
            bad.push(format!("{id}: `{}` opened nothing", more.name));
            continue;
        }
        let flow = h.event(&UiEvent::Key(UiKey::Esc));
        let after = h.record();
        let closed = hits(&after).len() <= before;
        if flow == UiFlow::Back || !closed {
            if !ESC_LEAVES_MENU_OPEN.contains(&id) {
                bad.push(format!("{id}: Esc with `{}` open {} (closed: {closed})", more.name, if flow == UiFlow::Back { "left the page" } else { "stayed" }));
            }
        } else if h.event(&UiEvent::Key(UiKey::Esc)) != UiFlow::Back {
            bad.push(format!("{id}: the second Esc did not leave the page"));
        }
    }
    bad.sort();
    assert!(bad.is_empty(), "{} pages:\n{}", bad.len(), bad.join("\n"));
}

/// Pages that still draw a row of more than `MAX_LOOSE_IN_A_ROW` loose buttons (the old wall of buttons), by page id: a ratchet, it may only shrink.
const WALL_OF_BUTTONS_EXCEPTIONS: &[&str] = &[];
/// The most loose buttons a page may put side by side. More is a wall: make them rows of a group (one control each) or the main button and the menu of a card.
const MAX_LOOSE_IN_A_ROW: usize = 4;

#[test]
fn no_page_draws_a_wall_of_loose_buttons() {
    let n = all_panels().len();
    let mut bad: Vec<String> = Vec::new();
    for i in 0..n {
        for size in [(1280u32, 720u32), (360, 740)] {
            let mut h = page(i, (size.0, 4000), 1.0);
            let id = h.app.0.id();
            let l = h.record();
            // a loose button: a Button that is not a whole row (rows are as wide as the group) and is not a card's own control (those are named `Label (Card)`)
            let mut loose: Vec<(f32, f32)> = hits(&l)
                .into_iter()
                .filter(|(r, x)| x.action != 0 && x.role == Role::Button && !x.name.ends_with(')') && r.w < l.width * 0.6 && r.h < 90.0 && x.name != "\u{22ee}" && !x.name.starts_with("Decrease ") && !x.name.starts_with("Increase "))
                .map(|(r, _)| (r.y, r.h))
                .collect();
            loose.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
            let mut at = 0;
            while at < loose.len() {
                let (y0, h0) = loose[at];
                let row: usize = loose.iter().filter(|(y, _)| (*y - y0).abs() < h0 * 0.5).count();
                if row > MAX_LOOSE_IN_A_ROW && !WALL_OF_BUTTONS_EXCEPTIONS.contains(&id) {
                    bad.push(format!("{id}: {row} loose buttons in one row at {}px wide", size.0));
                }
                at += row.max(1);
            }
        }
    }
    bad.sort();
    bad.dedup();
    assert!(bad.is_empty(), "{} walls of buttons:\n{}", bad.len(), bad.join("\n"));
}

/// The sentences of the pages never tell the person to press a key letter or to use Up/Down: the control is on the screen (the audit's principle 4).
#[test]
fn no_sentence_of_a_page_tells_the_person_to_press_a_key_letter() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut bad: Vec<String> = Vec::new();
    for dir in std::fs::read_dir(&root).expect("crates") {
        let dir = dir.expect("entry").path();
        let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        if !name.starts_with("iyakki-app-settings-") {
            continue;
        }
        for f in std::fs::read_dir(dir.join("src")).expect("src") {
            let f = f.expect("file").path();
            let fname = f.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
            if !fname.ends_with(".rs") || fname.contains("test") {
                continue;
            }
            let text = std::fs::read_to_string(&f).unwrap_or_default();
            for (n, line) in text.lines().enumerate() {
                let t = line.trim_start();
                if t.starts_with("//") {
                    continue;
                }
                // inside a string: "(Up/Down)", or "press x" with ONE letter (a button's own name, like "press Look again", is a sentence that names the screen)
                let mut said = line.contains("(Up/Down)") || line.contains("(Up and Down)");
                if line.contains('"') {
                    let mut rest = line;
                    while let Some(at) = rest.find("press ") {
                        let after: Vec<char> = rest[at + 6..].chars().take(2).collect();
                        if after.first().is_some_and(|c| c.is_ascii_alphabetic()) && after.get(1).is_none_or(|c| !c.is_ascii_alphanumeric()) && !rest[at + 6..].starts_with("a button") && !rest[at + 6..].starts_with("a key") {
                            said = true;
                        }
                        rest = &rest[at + 6..];
                    }
                }
                if said {
                    bad.push(format!("{name}/{fname}:{}: {}", n + 1, t.chars().take(110).collect::<String>()));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} sentences tell the person to press a key:\n{}", bad.len(), bad.join("\n"));
}
