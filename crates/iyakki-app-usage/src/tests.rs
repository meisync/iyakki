//! The behaviour tests of USAGE as an SDK app. The first three are the three tests of the older tile (`iyakki-tile-usage`), ported one by one onto
//! `Host` and `MemUsage`; the rest are what the SDK adds (the port's refusals, the poll, a tap on a bar, three sizes and the largest text, the
//! source rules, golden frames). The comparison with the older tile is in `tests/parity.rs`.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::usage::{demo_calls, fmt_tokens, nice_max, Call, MemUsage, Range, Scope};
use iyakki_ui_sdk::widgets::series_color;

use super::{UsageApp, A_EVERYONE, HELP, HINT, ID};

const SIZES: [(&str, u32, u32); 3] = [("phone", 360, 740), ("tablet", 800, 480), ("desktop", 1280, 720)];

/// The older tile's own data: (hours ago, user, model, input, output), one call each.
fn calls() -> Vec<Call> {
    vec![
        Call::new(1, "root", "qwen3:8b", 1200, 800),
        Call::new(3, "root", "qwen3:8b", 5000, 2500),
        Call::new(30, "root", "llama3.2", 900, 400),
        Call::new(24 * 5, "root", "big-model", 40_000, 20_000),
        Call::new(24 * 40, "root", "big-model", 90_000, 30_000),
        Call::new(2, "alice", "qwen3:8b", 100_000, 50_000),
    ]
}

fn host(mem: &MemUsage, w: u32, h: u32) -> Host<UsageApp> {
    Host::new(UsageApp::new(Box::new(mem.clone())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}"))
}

fn tap(h: &mut Host<UsageApp>, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn key(h: &mut Host<UsageApp>, c: char) -> Flow {
    h.event(&UiEvent::Key(UiKey::Char(c)))
}

fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

// ---- the three tests of the older tile, ported ----

#[test]
fn numbers_and_axes_are_rounded_for_reading() {
    assert_eq!((fmt_tokens(0), fmt_tokens(950), fmt_tokens(1500), fmt_tokens(12_345), fmt_tokens(4_500_000), fmt_tokens(2_100_000_000)), ("0".into(), "950".into(), "1.5k".into(), "12k".into(), "4.5M".into(), "2.1B".into()));
    assert_eq!((nice_max(0), nice_max(7), nice_max(11), nice_max(130), nice_max(2600), nice_max(5000), nice_max(5001)), (10, 10, 20, 200, 5000, 5000, 10_000));
}

#[test]
fn the_ranges_switch_and_show_my_usage_or_everyones_for_administrators() {
    let mem = MemUsage::new("root", true, calls());
    let mut h = host(&mem, 1280, 720);
    h.record();
    assert_eq!(h.app.range(), Range::Week);
    assert_eq!(h.app.series().calls, 4, "mine in the last 7 days: 4 of root's 5 recent calls are within a week");
    for (k, r) in [('1', Range::Day), ('2', Range::Week), ('3', Range::Month), ('4', Range::Months), ('5', Range::Year)] {
        key(&mut h, k);
        assert_eq!(h.app.range(), r);
        h.record();
    }
    assert_eq!(h.app.series().calls, 5, "a year: all five of mine");
    // clicks on the buttons, arrows
    tap(&mut h, "Day");
    assert_eq!(h.app.range(), Range::Day);
    h.event(&UiEvent::Key(UiKey::Right));
    assert_eq!(h.app.range(), Range::Week);
    h.event(&UiEvent::Key(UiKey::Left));
    h.event(&UiEvent::Key(UiKey::Left));
    assert_eq!(h.app.range(), Range::Day);
    h.record();
    assert_eq!(h.app.series().calls, 2, "a day: mine from 1 and 3 hours ago (not 30)");
    // the administrator sees everyone's
    key(&mut h, 'e');
    h.record();
    assert!(h.app.everyone());
    assert_eq!(h.app.series().calls, 3, "alice's call joins");
    assert!(h.app.series().models.contains(&"qwen3:8b".to_string()));
    assert_eq!(h.event(&UiEvent::Key(UiKey::Esc)), Flow::Back);
    assert!(!h.app.help().is_empty());
}

#[test]
fn a_person_without_the_settings_permission_only_ever_sees_their_own_usage() {
    let mem = MemUsage::new("alice", false, calls());
    let mut h = host(&mem, 900, 600);
    key(&mut h, 'e');
    h.event(&UiEvent::Action(A_EVERYONE));
    let l = h.record();
    assert!(!l.a11y().iter().any(|n| n.name == "Everyone" || n.name == "Only me"), "no everyone button");
    let s = h.app.series();
    assert_eq!(s.calls, 1, "only alice's own call");
    assert_eq!(s.models, vec!["qwen3:8b"]);
    assert!(mem.asked().iter().all(|(_, scope)| *scope == Scope::Mine), "the app never even asked for everyone's: {:?}", mem.asked());
}

// ---- what the SDK adds ----

#[test]
fn the_cards_the_legend_and_the_axis_say_what_the_numbers_are() {
    let mem = MemUsage::new("root", true, calls());
    let mut h = host(&mem, 1280, 720);
    let l = h.record();
    let names: Vec<String> = l.a11y().iter().map(|n| n.name.clone()).collect();
    for want in ["TOKENS: 71k", "SENT: 47k", "RECEIVED: 24k", "CALLS: 4", "TOP MODEL: big-model"] {
        assert!(names.iter().any(|n| n == want), "{want} in {names:?}");
    }
    assert!(has_text(&l, "60k tokens · 85%") && has_text(&l, "9.5k tokens · 13%") && has_text(&l, "1.3k tokens · 2%"), "{:?}", l.texts());
    assert!(has_text(&l, "MODELS"));
    // the biggest bar is 60k: the axis goes to 100k in four steps
    for t in ["0", "25k", "50k", "75k", "100k"] {
        assert!(l.texts().contains(&t), "axis label {t} in {:?}", l.texts());
    }
    assert!(has_text(&l, "Tap a bar for its figures."));
}

#[test]
fn nothing_used_says_so_and_a_card_has_a_dash_for_the_top_model() {
    let mem = MemUsage::new("root", false, Vec::new());
    let mut h = host(&mem, 1280, 720);
    let l = h.record();
    assert!(has_text(&l, "No usage in this range") && has_text(&l, "Ask the assistant something") && has_text(&l, "none yet"), "{:?}", l.texts());
    assert!(l.a11y().iter().any(|n| n.name == "TOP MODEL: –" || n.name == "TOP MODEL: \u{2013}"));
    assert!(l.a11y().iter().any(|n| n.name == "CALLS: 0"));
}

#[test]
fn a_tap_on_a_bar_and_the_pointer_over_it_show_its_figures_and_a_second_tap_clears_them() {
    let mem = MemUsage::new("root", true, calls());
    let mut h = host(&mem, 1280, 720);
    // the last bar is "now": the calls 1 and 3 hours ago, qwen3:8b, 9.5k in all
    tap(&mut h, "now: 9.5k tokens");
    let l = h.record();
    assert!(l.texts().iter().any(|t| t.contains("now   ·   9.5k tokens") && t.contains("qwen3:8b 9.5k")), "{:?}", l.texts());
    assert!(l.a11y().iter().any(|n| n.name == "now: 9.5k tokens" && n.role == iyakki_ui_sdk::canvas::Role::Button));
    tap(&mut h, "now: 9.5k tokens");
    assert!(has_text(&h.record(), "Tap a bar for its figures."), "a second tap clears the figures");
    // a bar with nothing in it
    tap(&mut h, "2 days ago: 0 tokens");
    assert!(has_text(&h.record(), "2 days ago   ·   no usage"));
    // the pointer: where the host sends moves, the bar under it is shown (and nothing once it leaves)
    tap(&mut h, "2 days ago: 0 tokens");
    let l = h.record();
    let (x, y) = center_of(&l, "5 days ago: 60k tokens");
    h.mouse(x, y, Phase::Move, 0);
    assert!(has_text(&h.record(), "5 days ago   ·   60k tokens   ·   big-model 60k"));
    h.mouse(1.0, 1.0, Phase::Move, 10);
    assert!(has_text(&h.record(), "Tap a bar for its figures."));
    // a range change forgets the picked bar
    tap(&mut h, "now: 9.5k tokens");
    key(&mut h, '3');
    assert!(has_text(&h.record(), "Tap a bar for its figures."));
}

#[test]
fn the_numbers_are_asked_again_when_a_minute_has_passed_and_not_before() {
    let mem = MemUsage::new("root", false, calls());
    let mut h = host(&mem, 1280, 720);
    let asked = mem.asked().len();
    assert_eq!(asked, 1, "the week is asked for once, when the app is made");
    mem.add(Call::new(0, "root", "qwen3:8b", 10, 10));
    h.tick(59_000);
    assert_eq!((h.app.series().calls, mem.asked().len()), (4, asked), "not yet");
    h.tick(61_000);
    assert_eq!((h.app.series().calls, mem.asked().len()), (5, asked + 1), "a minute on: the new call is in");
    h.tick(62_000);
    assert_eq!(mem.asked().len(), asked + 1, "and not again at the next beat");
}

#[test]
fn a_deferred_app_asks_at_its_first_heartbeat_and_not_before() {
    let mem = MemUsage::new("root", true, calls());
    let mut h = Host::new(UsageApp::deferred(Box::new(mem.clone())), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    assert!(mem.asked().is_empty());
    let l = h.record();
    assert!(!l.a11y().iter().any(|n| n.name == "Everyone" || n.name == "Only me"), "the switch is drawn once the port said the person may");
    h.tick(100);
    assert_eq!(mem.asked().len(), 1);
    assert!(h.record().a11y().iter().any(|n| n.name == "Only me"), "an administrator's switch");
}

#[test]
fn a_refusal_from_the_port_is_shown_in_words_and_falls_back_to_the_persons_own_usage() {
    let mem = MemUsage::new("root", true, calls());
    let mut h = host(&mem, 1280, 720);
    // the person lost the permission while the screen was open: the next ask is refused
    mem.set_admin(false);
    key(&mut h, 'e');
    let l = h.record();
    assert!(!h.app.everyone());
    assert_eq!(h.app.refusal(), Some("Only your own usage is shown."));
    assert!(has_text(&l, "Only your own usage is shown."));
    assert!(!l.a11y().iter().any(|n| n.name == "Everyone" || n.name == "Only me"), "the switch is gone");
    assert_eq!(h.app.series().calls, 4, "their own week is on the screen");
    // the core does not answer: the screen says so and shows no numbers; when it answers again the next poll recovers
    mem.set_down(true);
    key(&mut h, '3');
    let l = h.record();
    assert_eq!(h.app.refusal(), Some("The usage numbers are not available now."));
    assert!(has_text(&l, "The usage numbers are not available now.") && h.app.series().calls == 0);
    mem.set_down(false);
    h.tick(61_000);
    assert_eq!((h.app.refusal(), h.app.series().calls), (None, 4));
}

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size() {
    for (_, w, h) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                let mem = MemUsage::new("root", true, demo_calls("root"));
                let mut hst = host(&mem, w, h);
                hst.touch = touch;
                hst.text_scale = scale;
                let l = hst.record();
                let nodes = l.a11y();
                assert!(nodes.len() >= 2, "{w}x{h} text x{scale}: the ranges are controls");
                for n in nodes {
                    assert!(!n.name.is_empty(), "a control has no name at {w}x{h}, text x{scale}");
                    assert!(n.rect.x >= 0.0 && n.rect.y >= 0.0 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= h as f32 + 0.5, "`{}` leaves the pane at {w}x{h}, text x{scale}: {:?}", n.name, n.rect);
                    if touch {
                        assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {w}x{h}, text x{scale}", n.name, n.rect.h);
                    }
                }
            }
        }
    }
}

#[test]
fn the_screens_of_each_size_class_have_the_cards_and_only_a_wide_pane_has_the_legend() {
    for (name, w, h) in SIZES {
        let mem = MemUsage::new("root", true, demo_calls("root"));
        let mut hst = host(&mem, w, h);
        let l = hst.record();
        for t in ["TOKENS", "SENT", "RECEIVED", "CALLS", "TOP MODEL"] {
            assert!(l.a11y().iter().any(|n| n.name.starts_with(t)), "{name}: card {t}");
        }
        for t in ["Day", "Week", "Month", "3 months", "Year", "Only me"] {
            assert!(l.a11y().iter().any(|n| n.name == t), "{name}: control {t}");
        }
        assert_eq!(has_text(&l, "MODELS"), name != "phone", "{name}: the legend is beside the chart, not on a phone");
        assert!(l.a11y().iter().filter(|n| n.name.contains(" tokens")).count() >= 7, "{name}: the bars are controls");
    }
}

#[test]
fn the_series_colours_are_the_themes_hues_and_do_not_repeat_early() {
    let th = Look::default().theme;
    let c: Vec<_> = (0..12).map(|i| series_color(&th, i)).collect();
    for i in 0..c.len() {
        for j in i + 1..c.len() {
            assert_ne!(c[i], c[j], "colours {i} and {j}");
        }
    }
    assert_eq!(c[0], th.accent);
}

#[test]
fn id_title_hint_and_help_are_the_apps_own_words() {
    let a = UsageApp::empty();
    assert_eq!((a.id(), a.title().as_str(), a.hint().as_str()), ("usage", "USAGE", HINT));
    assert_eq!(a.help().len(), HELP.len());
    assert!(!a.wants_keyboard() && a.dock_status().is_none());
}

// ---- source rules and golden frames ----

#[test]
fn no_styling_numbers_in_the_drawing_code() {
    for file in ["src/lib.rs", "src/guest.rs"] {
        let code = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(file)).unwrap();
        let bad = iyakki_ui_sdk::lint::style_literals(&code);
        assert!(bad.is_empty(), "{file} has styling numbers; use m.size(TypeRole::..), m.gap(Space::..), m.radius(Radius::..), m.line(Line::..):\n{}", bad.join("\n"));
    }
}

#[test]
fn the_source_keeps_the_sdk_rules_and_the_manifest_names_no_other_iyakki_crate() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    for file in ["src/lib.rs", "src/guest.rs"] {
        let code = std::fs::read_to_string(dir.join(file)).unwrap();
        for bad in ["rgb(", "rgba(", "std::fs", "std::net", "std::process", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile_usage", "iyakki_tile_api", "\"/proc", "\"/sys", "\"/dev"] {
            assert!(!code.contains(bad), "{file} contains `{bad}`: colours come from cx.colors(), the machine only through a port");
        }
    }
    let m = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    let mut in_deps = false;
    for l in m.lines() {
        if l.starts_with('[') {
            in_deps = l.trim() == "[dependencies]";
        } else if in_deps && l.starts_with("iyakki-") {
            assert!(l.starts_with("iyakki-ui-sdk") || l.starts_with("iyakki-sdk-tile"), "Cargo.toml [dependencies] has `{l}`");
        }
    }
    let manifest = std::fs::read_to_string(dir.join("app.toml")).unwrap();
    assert!(manifest.contains(&format!("id = \"{ID}\"")));
    assert!(manifest.contains("tile_caps = [\"usage\", \"dock\"]") && super::TILE_CAPS == ["usage", "dock"], "app.toml and TILE_CAPS name the same capabilities");
}

#[test]
fn the_first_frame_matches_its_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, h) in SIZES {
        let mem = MemUsage::new("root", true, demo_calls("root"));
        let got = host(&mem, w, h).record().to_text();
        let file = dir.join(format!("{name}.txt"));
        if std::env::var("IYAKKI_GOLDEN_WRITE").is_ok_and(|v| v == "1") {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(&file, &got).unwrap();
            continue;
        }
        let Ok(want) = std::fs::read_to_string(&file) else {
            // the first run makes the golden file; read it and commit it (a later run compares against it)
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(&file, &got).unwrap();
            eprintln!("wrote {}: read it and commit it", file.display());
            continue;
        };
        assert_eq!(got, want, "the {name} frame changed; if you meant it, delete tests/golden and run the tests once, then read the diff");
    }
}

// ---- F-SDK-870: the shared scroll harness over the list of models beside the chart

#[test]
fn the_list_of_models_scrolls_by_wheel_trackpad_when_it_does_not_all_fit() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let many: Vec<Call> = (0..30).map(|i| Call::new(1 + i, "root", &format!("model-{i:02}"), 1000 + 10 * i as u64, 500)).collect();
    let mem = MemUsage::new("root", true, many);
    let mut h = host(&mem, 1280, 420);
    let l = h.record();
    assert!(has_text(&l, "more"), "thirty models do not fit beside the chart: {:?}", l.texts());
    let legend = iyakki_ui_sdk::geom::Rect::new(l.width * 0.70, 0.0, l.width * 0.30, l.height);
    let s = check(&mut h, &Probe::new("the models list", legend)).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

// ---- F-SDK-220: the chat tools

fn usage_tool(mem: &MemUsage, name: &str, args: &str) -> Result<String, String> {
    let mut app = UsageApp::new(Box::new(mem.clone()));
    app.run_tool(name, args)
}

#[test]
fn the_assistant_is_offered_the_tools_through_the_app_contract_and_a_tool_call_reaches_the_screens_function() {
    use iyakki_ui_sdk::app::UiApp;
    let mem = MemUsage::new("root", true, calls());
    let mut app = UsageApp::new(Box::new(mem));
    let names: Vec<String> = UiApp::tool_specs(&app).into_iter().map(|t| t.name).collect();
    assert_eq!(names, vec!["usage_report", "usage_view_set"], "the shell asks the app, not this crate's free function");
    let said = UiApp::run_tool(&mut app, "usage_report", "{\"range\":\"week\"}").unwrap();
    assert!(said.starts_with("Week for you: "), "{said}");
}

#[test]
fn the_report_tool_is_free_and_the_view_tool_asks() {
    let specs = super::tool_specs();
    assert_eq!(specs.len(), 2);
    assert!(!specs.iter().find(|t| t.name == "usage_report").unwrap().ask);
    assert!(specs.iter().find(|t| t.name == "usage_view_set").unwrap().ask);
}

#[test]
fn the_report_says_the_figures_of_the_screen_for_a_range_and_a_scope() {
    let mem = MemUsage::new("root", true, calls());
    let mine = usage_tool(&mem, "usage_report", "{\"range\":\"week\"}").unwrap();
    assert!(mine.starts_with("Week for you: ") && mine.contains("qwen3:8b"), "{mine}");
    let all = usage_tool(&mem, "usage_report", "{\"range\":\"3 months\",\"scope\":\"everyone\"}").unwrap();
    assert!(all.starts_with("3 months for everyone: "), "{all}");
    // the same numbers the screen draws
    let app = UsageApp::new(Box::new(mem.clone()));
    assert!(usage_tool(&mem, "usage_report", "{}").unwrap().contains(&format!("{} calls", app.series().calls)));
    assert!(usage_tool(&MemUsage::new("root", true, Vec::new()), "usage_report", "{}").unwrap().starts_with("No model calls"));
}

#[test]
fn a_person_who_may_not_see_everyones_usage_is_told_so_by_both_tools_and_nothing_is_asked() {
    let mem = MemUsage::new("root", false, calls());
    assert_eq!(usage_tool(&mem, "usage_report", "{\"scope\":\"everyone\"}").unwrap_err(), "Only your own usage is shown.");
    assert_eq!(usage_tool(&mem, "usage_view_set", "{\"scope\":\"everyone\"}").unwrap_err(), "Only your own usage is shown.");
    assert!(mem.asked().iter().all(|(_, s)| *s == Scope::Mine));
}

#[test]
fn the_view_tool_sets_the_range_and_the_scope_the_screen_shows_and_bad_words_are_refused() {
    let mem = MemUsage::new("root", true, calls());
    let mut app = UsageApp::new(Box::new(mem.clone()));
    assert_eq!(app.run_tool("usage_view_set", "{\"range\":\"Year\",\"scope\":\"everyone\"}").unwrap(), "The screen shows year for everyone.");
    assert_eq!(app.range(), Range::Year);
    assert!(app.everyone());
    assert_eq!(app.run_tool("usage_view_set", "{\"scope\":\"mine\"}").unwrap(), "The screen shows year for you.");
    assert!(!app.everyone());
    assert!(app.run_tool("usage_view_set", "{\"range\":\"decade\"}").is_err());
    assert!(app.run_tool("usage_report", "{\"scope\":\"them\"}").is_err());
    assert!(app.run_tool("usage_report", "nonsense").is_err());
    assert!(app.run_tool("nothing", "{}").is_err());
    mem.set_down(true);
    assert_eq!(app.run_tool("usage_report", "{}").unwrap_err(), "The usage numbers are not available now.");
}

/// F-SDK-3803 (F-SDK-284): the keyboard walk reaches every button and tab of the screen, and Enter presses the one the ring is on. USAGE has no
/// key of its own for Tab, Enter or Space, so the walk takes none of its keys.
#[test]
fn the_keyboard_walk_reaches_every_button_and_tab_and_enter_presses_it() {
    let mem = MemUsage::new("root", true, calls());
    let mut h = host(&mem, 800, 480);
    let names: Vec<String> = h.record().a11y().into_iter().filter(|n| matches!(n.role, Role::Button | Role::Tab)).map(|n| n.name).collect();
    assert!(names.len() >= 6, "the five ranges, Everyone and the bars: {names:?}");
    let mut seen: Vec<String> = Vec::new();
    for _ in 0..names.len() * 2 {
        h.event(&UiEvent::Key(UiKey::Tab));
        if let Some(n) = h.walk_name() {
            seen.push(n);
        }
    }
    for n in &names {
        assert!(seen.contains(n), "the walk never reached `{n}`; it visited {seen:?}");
    }
    // Enter presses the focused control, as a tap does
    let mut h = host(&mem, 800, 480);
    h.record();
    for _ in 0..names.len() * 2 {
        if h.walk_name().as_deref() == Some("Day") {
            break;
        }
        h.event(&UiEvent::Key(UiKey::Tab));
    }
    assert_eq!(h.walk_name().as_deref(), Some("Day"));
    assert_eq!(h.app.range(), Range::Week);
    h.event(&UiEvent::Key(UiKey::Enter));
    assert_eq!(h.app.range(), Range::Day, "Enter presses the focused range");
}

// F-SDK-3803: more of the walk, test-phase 2026-12-04 (lane test-sdk3). Why: the first test only walked forward and pressed with Enter. To
// remove: delete these tests together with `wants_walk`.
use iyakki_ui_sdk::event::Mods;

fn shift_tab(h: &mut Host<UsageApp>) {
    h.event(&UiEvent::KeyMod(UiKey::Tab, Mods::SHIFT));
}

fn walk_to(h: &mut Host<UsageApp>, name: &str) {
    h.record();
    let mut seen = Vec::new();
    for _ in 0..40 {
        if h.walk_name().as_deref() == Some(name) {
            return;
        }
        seen.push(h.walk_name());
        h.event(&UiEvent::Key(UiKey::Tab));
    }
    panic!("the walk never reached `{name}`, it visited {seen:?}");
}

#[test]
fn shift_tab_walks_backwards_and_wraps_to_the_last_control_and_tab_undoes_it() {
    let mem = MemUsage::new("root", true, calls());
    let mut h = host(&mem, 800, 480);
    h.record();
    let forward: Vec<String> = {
        let mut v = Vec::new();
        for _ in 0..3 {
            h.event(&UiEvent::Key(UiKey::Tab));
            v.push(h.walk_name().expect("the ring is on a control"));
        }
        v
    };
    assert!(forward[0] != forward[1] && forward[1] != forward[2], "each Tab moves to another control: {forward:?}");
    // a second host: Shift+Tab from no ring lands on the LAST control, which is not the first one Tab reaches
    let mut b = host(&mem, 800, 480);
    b.record();
    shift_tab(&mut b);
    let last = b.walk_name().expect("Shift+Tab with no ring starts at the end");
    assert_ne!(last, forward[0], "the end of the walk is not its start");
    // Tab from the last control wraps to the first
    b.event(&UiEvent::Key(UiKey::Tab));
    assert_eq!(b.walk_name().as_deref(), Some(forward[0].as_str()), "Tab after the last control wraps to the first");
    // Shift+Tab undoes a Tab
    h.event(&UiEvent::Key(UiKey::Tab));
    shift_tab(&mut h);
    assert_eq!(h.walk_name().as_deref(), Some(forward[2].as_str()), "Shift+Tab goes back one control");
}

#[test]
fn space_presses_the_control_the_ring_is_on_and_enter_on_everyone_switches_the_scope_and_back() {
    let mem = MemUsage::new("root", true, calls());
    let mut h = host(&mem, 800, 480);
    walk_to(&mut h, "Day");
    h.event(&UiEvent::Key(UiKey::Char(' ')));
    assert_eq!(h.app.range(), Range::Day, "Space presses the focused range");
    // the switch is named for the scope it SHOWS (F-SDK-284: "Only me" first, "Everyone" once switched), not for the one it goes to
    walk_to(&mut h, "Only me");
    assert!(!h.app.everyone());
    h.event(&UiEvent::Key(UiKey::Enter));
    assert!(h.app.everyone(), "Enter on the switch changes to everyone's usage");
    h.record();
    walk_to(&mut h, "Everyone");
    h.event(&UiEvent::Key(UiKey::Enter));
    assert!(!h.app.everyone(), "and the same button switches back");
}

#[test]
fn escape_takes_the_ring_away_a_tap_takes_it_away_and_enter_with_no_ring_does_nothing() {
    let mem = MemUsage::new("root", true, calls());
    let mut h = host(&mem, 800, 480);
    h.record();
    h.event(&UiEvent::Key(UiKey::Enter));
    assert_eq!(h.app.range(), Range::Week, "Enter with no ring on a control presses nothing");
    h.event(&UiEvent::Key(UiKey::Tab));
    assert!(h.walk_name().is_some());
    h.event(&UiEvent::Key(UiKey::Esc));
    assert_eq!(h.walk_name(), None, "Esc takes the ring away");
    h.event(&UiEvent::Key(UiKey::Tab));
    assert!(h.walk_name().is_some());
    tap(&mut h, "Day");
    assert_eq!(h.walk_name(), None, "a press with the pointer ends the keyboard walk");
    assert_eq!(h.app.range(), Range::Day);
}

#[test]
fn the_apps_own_keys_still_work_while_the_ring_is_on_and_the_walk_visits_every_button_at_three_sizes() {
    let mem = MemUsage::new("root", true, calls());
    for (label, w, hh) in SIZES {
        let mut h = host(&mem, w, hh);
        let names: Vec<String> = h.record().a11y().into_iter().filter(|n| matches!(n.role, Role::Button | Role::Tab)).map(|n| n.name).collect();
        assert!(names.len() >= 6, "{label}: {names:?}");
        let mut seen = Vec::new();
        for _ in 0..names.len() + 1 {
            h.event(&UiEvent::Key(UiKey::Tab));
            seen.extend(h.walk_name());
        }
        for n in &names {
            assert!(seen.contains(n), "{label}: the walk never reached `{n}`: {seen:?}");
        }
        // '3' is the app's own key: it still picks the third range with the ring on, and the ring stays
        assert_eq!(key(&mut h, '3'), Flow::Stay);
        assert_eq!(h.app.range(), Range::ALL[2], "{label}: the app's key is not taken by the walk");
        assert!(h.walk_name().is_some(), "{label}: the ring stays");
    }
}
