//! The AI IDE's tab strip as the REAL port draws it, with the Features tab (F-IDE-90), written first. The apps' own test builds hide the tab
//! (`crate::TESTING`) so the older frames stay what they were; `RealStrip::on()` is the test-only switch that shows it, so the real strip is covered:
//! eight tabs in the strip, the Features one last with its own click id, every tab inside the IDE and clear of the others at the sizes of real
//! devices, and a golden text of the strip (label and rectangle of each tab) at three sizes, in `ide_strip.golden`.
use super::*;
use crate::apps::ide::T_MAIN;
use crate::apps::ide_port_more::RealStrip;

const SIZES: [(u32, u32); 3] = [(1280, 720), (1920, 1080), (800, 480)];

fn strip_of(tag: &str, w: u32, h: u32) -> Vec<(String, usize, R)> {
    let wd = world(tag);
    let mut app = IdeApp::new(&wd.cx);
    let d = project(&wd, "demo", &[]);
    open(&mut app, &wd.cx, "demo", &d);
    let s = crate::ui::scale_for(w, h);
    let mut g = Gfx::new(w, h);
    app.render(&mut g, R::new(0.0, 46.0 * s, w as f32, h as f32 - 46.0 * s), s, &wd.cx, 1);
    g.hits
        .iter()
        .filter_map(|x| match x.ev {
            Event::Tab(n) if (T_MAIN..T_MAIN + 10).contains(&n) => Some((x.label.clone(), n - T_MAIN, x.rect)),
            _ => None,
        })
        .collect()
}

#[test]
fn without_the_switch_the_test_build_still_draws_seven_tabs() {
    let tabs = strip_of("strip-seven", 1280, 720);
    assert!(tabs.len() >= 6 && tabs.len() <= MainTab::ALL.len(), "{tabs:?}");
    assert!(!tabs.iter().any(|t| t.0 == "Features"), "{tabs:?}");
}

#[test]
fn the_real_strip_has_the_features_tab_last_with_its_own_click_id_and_it_is_inside_and_clear_of_the_others() {
    let _on = RealStrip::on();
    for (w, h) in SIZES {
        let tabs = strip_of(&format!("strip-eight-{w}"), w, h);
        let f = tabs.iter().find(|t| t.0 == "Features").unwrap_or_else(|| panic!("{w}x{h}: no Features tab in {tabs:?}"));
        assert_eq!(f.1, MainTab::ALL.len(), "its own click id comes after the seven");
        assert_eq!(tabs.last().map(|t| t.0.as_str()), Some("Features"), "last in the strip");
        for (i, (l, _, r)) in tabs.iter().enumerate() {
            assert!(r.x >= -0.5 && r.x + r.w <= w as f32 + 0.5 && r.w > 4.0 && r.h > 4.0, "{w}x{h}: {l} {r:?} is outside the screen");
            for (l2, _, r2) in tabs.iter().skip(i + 1) {
                assert!(r.x + r.w <= r2.x + 0.5 || r2.x + r2.w <= r.x + 0.5, "{w}x{h}: {l} and {l2} overlap");
            }
        }
    }
}

#[test]
fn a_tap_on_the_features_tab_of_the_real_strip_shows_it() {
    let _on = RealStrip::on();
    let wd = world("strip-tap");
    let mut app = IdeApp::new(&wd.cx);
    let d = project(&wd, "demo", &[]);
    open(&mut app, &wd.cx, "demo", &d);
    app.handle(&Event::Tab(T_MAIN + MainTab::ALL.len()), &wd.cx);
    assert_eq!(app.active_ws().unwrap().main_tab, MainTab::Features);
}

#[test]
fn the_strip_with_the_features_tab_matches_its_golden_at_three_sizes() {
    let _on = RealStrip::on();
    let mut text = String::new();
    for (w, h) in SIZES {
        text.push_str(&format!("# {w}x{h}\n"));
        for (l, id, r) in strip_of(&format!("strip-golden-{w}"), w, h) {
            text.push_str(&format!("{l}\t{id}\t{:.0}\t{:.0}\t{:.0}\t{:.0}\n", r.x, r.y, r.w, r.h));
        }
    }
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/apps/ide_strip.golden");
    let want = std::fs::read_to_string(&path).unwrap_or_default();
    assert_eq!(text, want, "the strip changed (or the golden is not written yet). If the new strip is right, put exactly this text in {}:\n{text}", path.display());
}
