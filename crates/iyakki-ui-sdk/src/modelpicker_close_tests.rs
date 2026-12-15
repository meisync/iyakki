//! MP-CLOSE (owner photo 2026-12-11, D-MODEL-PICKER-ONE-SDK-1211): the model chooser closes after a pick and says how to close it, every row's text, band and
//! tag share one row rectangle, long provider ids are shortened, "Not installed" is the agent's state chip and not a row, and each agent's tag is its own.
//! Run at 1920x1080 and 640x480.

use crate::assistant::Choice;
use crate::event::UiKey;
use crate::geom::Rect;
use crate::list::{DisplayList, ListCanvas, Op};
use crate::look::Look;
use crate::modelpicker::*;
use crate::size::Metrics;

const BASE: u32 = 7000;

fn typed(id: &str, provider: &str, name: &str, sign_in: bool) -> Choice {
    Choice { id: id.into(), label: format!("{provider} \u{b7} {name}"), provider: provider.into(), name: name.into(), context: 0, cost: String::new(), sign_in }
}

/// What the Pi 5 photo showed: the free gateway models with long ids, Claude Code's models and a Copilot that is not installed.
fn photo() -> Vec<Choice> {
    let mut v = vec![Choice { id: "default".into(), label: "Settings model".into(), ..Default::default() }];
    for (i, n) in ["Kilo AI Gateway: meta/muse-ember-1.1:free", "Kilo AI Gateway: nvidia/nemotron-3-nano-omni-30b-a3b-reasoning:free"].iter().enumerate() {
        v.push(typed(&format!("kilo/{i}"), "Try without a key", n, false));
    }
    for n in ["Default (let the CLI choose)", "Sonnet", "Opus", "Haiku", "Fable", "Opus plan + Sonnet"] {
        v.push(typed(&format!("cc/{n}"), "Claude Code", n, true));
    }
    v.push(typed("gh/none", "GitHub Copilot", "Not installed", true));
    v
}

fn draw(p: &mut ModelPicker, w: f32, h: f32) -> DisplayList {
    let th = Look::default().theme;
    let m = Metrics::new(w, h, 1.0, 1.0, w < 600.0);
    let mut c = ListCanvas::new(w, h);
    p.draw(&mut c, &th, &m, Rect::new(0.0, 0.0, w, h));
    c.finish()
}

/// The old listing with the models that need a sign-in as groups of their own (`with_ready_only(false)`).
fn open_all(p: &mut ModelPicker) {
    p.configure(crate::modelpickercfg::ModelPickerConfig::default().with_ready_only(false));
    p.open(&photo(), 0);
}

fn texts(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Text { text, .. } = o { Some(text.clone()) } else { None }).collect()
}

fn hit_names(l: &DisplayList) -> Vec<String> {
    l.ops.iter().filter_map(|o| if let Op::Hit(_, h) = o { Some(h.name.clone()) } else { None }).collect()
}

fn action_of(l: &DisplayList, name: &str) -> u32 {
    l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name).then_some(h.action) } else { None }).unwrap_or_else(|| panic!("no control {name}: {:?}", hit_names(l)))
}

fn tap(p: &mut ModelPicker, w: f32, h: f32, name: &str) {
    let l = draw(p, w, h);
    p.action(action_of(&l, name));
}

#[test]
fn every_row_text_band_and_tag_share_one_row_rectangle_at_two_sizes() {
    for (w, h) in [(1920.0, 1080.0), (640.0, 480.0)] {
        let mut p = ModelPicker::new(BASE);
        open_all(&mut p);
        p.key(UiKey::Down);
        let l = draw(&mut p, w, h);
        let rows: Vec<Rect> = l.ops.iter().filter_map(|o| if let Op::Hit(r, hit) = o { (hit.role == crate::canvas::Role::ListItem).then_some(*r) } else { None }).collect();
        assert!(!rows.is_empty());
        for r in &rows {
            // every text that starts inside the row's band lies wholly inside it (no text drifts to the next row) and the tag stays inside its right edge
            for o in &l.ops {
                if let Op::Text { x, y, size, text, .. } = o {
                    if *y >= r.y - 0.5 && *y < r.bottom() - 0.5 && *x >= r.x - 0.5 && *x < r.right() {
                        assert!(*y + *size <= r.bottom() + 0.5 && *x <= r.right() + 0.5, "{text:?} leaves its row {r:?} at {w}x{h}");
                    }
                }
            }
        }
        // no two rows overlap
        for (i, a) in rows.iter().enumerate() {
            for b in rows.iter().skip(i + 1) {
                assert!(a.bottom() <= b.y + 0.5 || b.bottom() <= a.y + 0.5, "rows overlap {a:?} {b:?} at {w}x{h}");
            }
        }
    }
}

#[test]
fn long_ids_are_shortened_with_the_full_name_kept_for_the_screen_reader_and_under_the_cursor() {
    let mut p = ModelPicker::new(BASE);
    open_all(&mut p);
    p.open_at_group(&photo(), 0, "Settings model", true, "Try without a key");
    let l = draw(&mut p, 1920.0, 1080.0);
    let shown = texts(&l);
    assert!(!shown.iter().any(|t| t.contains("Kilo AI Gateway: nvidia/")), "no provider id in a row: {shown:?}");
    assert!(shown.iter().any(|t| t == "nemotron-3-nano-omni-30b-a3b-reasoning"), "{shown:?}");
    assert!(hit_names(&l).iter().any(|n| n.contains("Kilo AI Gateway: nvidia/nemotron-3-nano-omni-30b-a3b-reasoning:free")), "full id as the accessible name");
}

#[test]
fn not_installed_is_a_state_chip_on_the_agents_header_and_never_a_row() {
    let mut p = ModelPicker::new(BASE);
    open_all(&mut p);
    let l = draw(&mut p, 1920.0, 1080.0);
    let rows: Vec<String> = l.ops.iter().filter_map(|o| if let Op::Hit(_, h) = o { (h.role == crate::canvas::Role::ListItem).then(|| h.name.clone()) } else { None }).collect();
    assert!(!rows.iter().any(|r| r == "Not installed"), "{rows:?}");
    assert!(rows.iter().any(|r| r.contains("GitHub Copilot") && r.contains("Not installed")), "header chip: {rows:?}");
    assert!(rows.iter().any(|r| r.contains("Claude Code") && r.contains("Not signed in")), "{rows:?}");
}

#[test]
fn each_agents_models_carry_that_agents_tag() {
    let mut p = ModelPicker::new(BASE);
    open_all(&mut p);
    // open Claude Code's group by tapping its header
    let l = draw(&mut p, 1920.0, 1080.0);
    let header = l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { h.name.starts_with("Claude Code").then(|| h.name.clone()) } else { None }).expect("claude code header");
    tap(&mut p, 1920.0, 1080.0, &header);
    let l = draw(&mut p, 1920.0, 1080.0);
    let tags: Vec<String> = l.ops.iter().filter_map(|o| if let Op::Hit(_, h) = o { (h.role == crate::canvas::Role::ListItem && ["Sonnet", "Opus", "Haiku", "Fable"].contains(&h.name.as_str())).then(|| h.value.clone()) } else { None }).collect();
    assert_eq!(tags.len(), 4, "{:?}", hit_names(&l));
    assert!(tags.iter().all(|t| t == "Claude Code"), "{tags:?}");
}

#[test]
fn choosing_a_model_closes_at_once_and_delivers_the_pick_once() {
    let mut p = ModelPicker::new(BASE);
    p.open(&photo(), 0);
    p.open_at_group(&photo(), 0, "Settings model", true, "Try without a key");
    p.key(UiKey::Enter);
    assert!(!p.is_open());
    assert_eq!(p.take_pick(), Some(Pick::Model("kilo/0".into())));
    assert_eq!(p.take_pick(), None);
}

#[test]
fn a_row_that_needs_a_sign_in_closes_and_hands_over_the_sign_in() {
    let mut p = ModelPicker::new(BASE);
    open_all(&mut p);
    p.text("Sonnet");
    p.key(UiKey::Enter);
    assert!(!p.is_open(), "never a silent stay-open");
    assert_eq!(p.take_pick(), Some(Pick::Login("signin:Claude Code".into())));
}

#[test]
fn a_folder_row_only_folds_and_unfolds() {
    let mut p = ModelPicker::new(BASE);
    open_all(&mut p);
    let l = draw(&mut p, 1920.0, 1080.0);
    let header = l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { h.name.starts_with("Claude Code").then(|| h.name.clone()) } else { None }).unwrap();
    tap(&mut p, 1920.0, 1080.0, &header);
    assert!(p.is_open() && p.take_pick().is_none());
}

#[test]
fn cancel_a_tap_outside_and_esc_close_without_a_pick() {
    for how in 0..3 {
        let mut p = ModelPicker::new(BASE);
        open_all(&mut p);
        match how {
            0 => tap(&mut p, 1920.0, 1080.0, "Cancel"),
            1 => tap(&mut p, 1920.0, 1080.0, "Close the model chooser"),
            _ => {
                p.key(UiKey::Esc);
            }
        }
        assert!(!p.is_open() && p.take_pick().is_none(), "way {how}");
    }
}

#[test]
fn a_close_button_and_one_line_about_closing_stay_on_screen_at_every_size() {
    for (w, h) in [(1920.0, 1080.0), (640.0, 480.0), (360.0, 740.0)] {
        let mut p = ModelPicker::new(BASE);
        open_all(&mut p);
        let l = draw(&mut p, w, h);
        let r = l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == "Close").then_some(*r) } else { None }).unwrap_or_else(|| panic!("no Close at {w}x{h}"));
        assert!(r.x >= 0.0 && r.y >= 0.0 && r.right() <= w + 0.5 && r.bottom() <= h + 0.5);
        assert!(texts(&l).iter().any(|t| t.contains("Close") && t.contains("Esc")), "{:?}", texts(&l));
    }
}

// ---- MP-READY (owner 2026-12-11): only ready models are rows; Manage models opens a dialog with the tabs Agents and Models and returns ----

fn ready_picker() -> ModelPicker {
    let mut p = ModelPicker::new(BASE);
    p.open(&photo(), 0);
    p
}

#[test]
fn only_ready_models_are_rows_and_nothing_that_needs_setup_is() {
    let mut p = ready_picker();
    let l = draw(&mut p, 1920.0, 1080.0);
    let t = texts(&l).join(" | ");
    assert!(t.contains("Try without a key"), "the keyless group stays: {t}");
    for gone in ["Sign in first", "Claude Code", "Sonnet", "Not installed", "GitHub Copilot"] {
        assert!(!t.contains(gone), "{gone} is not a row: {t}");
    }
    assert!(hit_names(&l).iter().any(|n| n == "Manage models"));
}

#[test]
fn manage_models_opens_a_dialog_with_the_tabs_agents_and_models_and_back_returns() {
    let mut p = ready_picker();
    tap(&mut p, 1920.0, 1080.0, "Manage models");
    assert!(p.is_open() && p.manage_tab() == Some(ManageTab::Agents));
    let l = draw(&mut p, 1920.0, 1080.0);
    let n = hit_names(&l);
    for want in ["Agents", "Models", "Back to the models", "Open Settings, Agents"] {
        assert!(n.iter().any(|x| x == want), "{want}: {n:?}");
    }
    let t = texts(&l).join(" | ");
    assert!(t.contains("Claude Code \u{b7} Not signed in") && t.contains("GitHub Copilot \u{b7} Not installed"), "{t}");
    tap(&mut p, 1920.0, 1080.0, "Models");
    assert_eq!(p.manage_tab(), Some(ManageTab::Models));
    tap(&mut p, 1920.0, 1080.0, "Back to the models");
    assert!(p.manage_tab().is_none() && p.is_open());
    assert!(hit_names(&draw(&mut p, 1920.0, 1080.0)).iter().any(|n| n == "Manage models"));
}

#[test]
fn the_dialog_walks_by_keyboard_and_its_link_asks_for_settings() {
    let mut p = ready_picker();
    p.open_manage();
    p.key(UiKey::Right);
    assert_eq!(p.manage_tab(), Some(ManageTab::Models));
    p.key(UiKey::Left);
    assert_eq!(p.manage_tab(), Some(ManageTab::Agents));
    p.key(UiKey::Esc);
    assert!(p.manage_tab().is_none() && p.is_open(), "Esc goes back to the list");
    p.open_manage();
    p.key(UiKey::Enter);
    assert_eq!(p.take_pick(), Some(Pick::Login("manage:agents".into())));
    assert!(!p.is_open());
}

#[test]
fn with_nothing_ready_one_empty_state_and_the_manage_button_show() {
    let mut p = ModelPicker::new(BASE);
    let only_setup = vec![Choice { id: "default".into(), label: "Settings model".into(), ..Default::default() }, typed("cc/a", "Claude Code", "Sonnet", true)];
    p.open(&only_setup, 0);
    let l = draw(&mut p, 640.0, 480.0);
    assert!(texts(&l).iter().any(|t| t.contains("No model is ready yet")), "{:?}", texts(&l));
    assert!(hit_names(&l).iter().any(|n| n == "Manage models"));
}
