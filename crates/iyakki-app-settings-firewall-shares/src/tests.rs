//! The area rules (the crate depends on the SDK, the settings libraries and the app it embeds; its code names no machine access; it declares its
//! two pages) and the helpers the two panels' tests share: a host that drives a panel like an app, the five sizes, and the checks every drawing keeps.

use super::*;
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Hit;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::size::Metrics;

/// A panel driven like an app (the host the settings app will give it: events in, one frame out).
pub(crate) struct Wrap<P: SettingsPanel>(pub P);

impl<P: SettingsPanel> UiApp for Wrap<P> {
    fn id(&self) -> &'static str {
        "settings"
    }
    fn title(&self) -> String {
        self.0.title()
    }
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.0.event(ev, cx)
    }
    fn view(&mut self, c: &mut dyn iyakki_ui_sdk::canvas::Canvas, cx: &UiCx) {
        self.0.view(c, cx)
    }
}

/// Width, height, touch: a phone, a tall phone, a small window, a desktop pane, a large screen.
pub(crate) const SIZES: [(f32, f32, bool); 5] = [(320.0, 480.0, true), (360.0, 740.0, true), (800.0, 480.0, false), (1280.0, 720.0, false), (1600.0, 900.0, false)];
pub(crate) const SCALES: [f32; 2] = [1.0, 3.0];

pub(crate) fn host<P: SettingsPanel>(p: P, w: u32, h: u32) -> Host<Wrap<P>> {
    Host::new(Wrap(p), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&["settings"])), Box::new(MemWallpaper::default()))
}

pub(crate) fn key<P: SettingsPanel>(h: &mut Host<Wrap<P>>, c: char) -> Flow {
    h.event(&UiEvent::Key(UiKey::Char(c)))
}

pub(crate) fn press<P: SettingsPanel>(h: &mut Host<Wrap<P>>, k: UiKey) -> Flow {
    h.event(&UiEvent::Key(k))
}

pub(crate) fn typ<P: SettingsPanel>(h: &mut Host<Wrap<P>>, s: &str) {
    h.event(&UiEvent::Text(s.into()));
}

pub(crate) fn hits(d: &DisplayList) -> Vec<(Rect, Hit)> {
    d.ops.iter().filter_map(|o| if let Op::Hit(r, h) = o { Some((*r, h.clone())) } else { None }).collect()
}

pub(crate) fn has_hit(d: &DisplayList, name: &str) -> bool {
    hits(d).iter().any(|(_, h)| h.name == name)
}

pub(crate) fn has_text(d: &DisplayList, part: &str) -> bool {
    d.texts().iter().any(|t| t.contains(part))
}

/// Tap the control with this name as the person would (a pointer down and up on it).
pub(crate) fn tap<P: SettingsPanel>(h: &mut Host<Wrap<P>>, name: &str) {
    let l = h.record();
    let (r, _) = hits(&l).into_iter().find(|(_, x)| x.name == name).unwrap_or_else(|| panic!("no control named {name:?} in {:?}", hits(&l).iter().map(|x| x.1.name.clone()).collect::<Vec<_>>()));
    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

/// What every drawing keeps: each control has a name and lies inside the pane; each one a person presses is big enough.
pub(crate) fn check_frame(d: &DisplayList, w: f32, h: f32, touch: bool, scale: f32, who: &str) -> usize {
    let m = Metrics::new(w, h, 1.0, scale, touch);
    let mut n = 0;
    // a field of a long form that is scrolled out of the window of its dialog is not in view; the ones in view are checked
    for (r, hit) in d.unclipped_hits() {
        n += 1;
        assert!(!hit.name.trim().is_empty(), "{who}: a control has no name at {w}x{h}");
        assert!(r.x >= -0.5 && r.y >= -0.5 && r.right() <= w + 0.5 && r.bottom() <= h + 0.5, "{who}: {:?} outside at {w}x{h} text {scale}: {r:?}", hit.name);
        if matches!(hit.role, iyakki_ui_sdk::canvas::Role::Button | iyakki_ui_sdk::canvas::Role::Tab) {
            assert!(r.h >= m.min_target() - 0.5, "{who}: {:?} only {} high at {w}x{h} text {scale}", hit.name, r.h);
        }
    }
    n
}

#[test]
fn the_area_depends_on_the_sdk_the_settings_libraries_and_the_app_it_embeds_only() {
    let m = include_str!("../Cargo.toml");
    let mut in_deps = false;
    for l in m.lines() {
        if l.starts_with('[') {
            in_deps = l.trim() == "[dependencies]" || l.trim() == "[dev-dependencies]";
        } else if in_deps && l.starts_with("iyakki-") {
            assert!(l.starts_with("iyakki-ui-sdk") || l.starts_with("iyakki-settings-") || l.starts_with("iyakki-app-firewall"), "a dependency besides the SDK, the settings libraries and the FIREWALL app: {l}");
        }
    }
}

#[test]
fn the_area_names_its_pages_once_and_every_keyword_belongs_to_one_of_them() {
    assert_eq!(PAGES, &["firewall", "shares"]);
    assert_eq!(AREA, "firewall-shares");
    assert!(!GROUP.is_empty());
    let mut seen = std::collections::HashSet::new();
    for p in PAGES {
        assert!(seen.insert(*p), "{p} twice");
        assert!(!keywords_of(p).is_empty(), "{p} has no search words");
    }
    for (page, _) in KEYWORDS {
        assert!(PAGES.contains(page), "keywords for {page}, which this area does not own");
    }
    assert_eq!(keywords_of("network"), "");
}

#[test]
fn the_registry_call_still_returns_no_panel_and_panels_with_returns_both_in_page_order() {
    assert!(panels().is_empty(), "the frozen registry line gets no ports, so it lists nothing");
    let ps = panels_with(Box::new(ports::MemFirewallSettings::default()), Box::new(ports::MemShares::default()));
    let ids: Vec<&str> = ps.iter().map(|p| p.id()).collect();
    assert_eq!(ids, PAGES);
    for p in &ps {
        assert_eq!(p.area(), AREA);
        assert_eq!(p.group(), GROUP);
        assert_eq!(p.keywords(), keywords_of(p.id()));
        assert!(!p.title().is_empty() && !p.port().is_empty());
    }
}

#[test]
fn the_code_names_no_machine_access_and_no_colour_of_its_own() {
    for (name, code) in [("lib.rs", include_str!("lib.rs")), ("ports.rs", include_str!("ports.rs")), ("ui.rs", include_str!("ui.rs")), ("firewall.rs", include_str!("firewall.rs")), ("firewall_view.rs", include_str!("firewall_view.rs")), ("shares.rs", include_str!("shares.rs"))] {
        let code = code.split("#[cfg(test)]").next().unwrap();
        for bad in ["rgb(", "rgba(", "std::fs", "std::net", "std::process", "Command::new", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_apps", "iyakki_fw", "iyakki_core", "\"/proc", "\"/sys", "\"/dev", "std::thread", "unsafe"] {
            assert!(!code.contains(bad), "{name} contains {bad}");
        }
    }
}

// ---- F-SDK-870: the shared scroll harness over the pages of the area

#[test]
fn the_allowed_list_scrolls_by_wheel_trackpad_finger_and_keys_and_the_pages_that_fit_have_nothing_to_scroll() {
    use iyakki_settings_panel::scrollcheck::{audit, host_of, problems};
    use iyakki_ui_sdk::scrolltest::{check, Touch};
    // the two pages as they are: a page that fits a pane of 360 by 200 or scrolls as a whole is checked, the lists are checked below
    let reports = audit(panels_with(Box::new(ports::MemFirewallSettings::default()), Box::new(ports::MemShares::default())), 360, 200);
    assert!(problems(&reports).is_empty(), "{}", problems(&reports));
    // forty networks that may connect in, in the list of the Allowed tab
    let port = ports::MemFirewallSettings::default();
    let mut cfg = ports::FwConfig::default();
    for i in 0..40 {
        cfg.add(ports::FwRule::new(ports::RuleKind::Cidr, &format!("10.0.{i}.0/24")));
    }
    port.set_config(cfg);
    let mut panel = panels_with(Box::new(port), Box::new(ports::MemShares::default()));
    let mut h = host_of(panel.remove(0), 800, 300);
    h.record();
    let l = h.record();
    assert!(l.a11y().iter().any(|n| n.name.starts_with("Network:")), "the Allowed tab lists the rules as cards: {:?}", l.a11y().iter().map(|n| n.name.clone()).take(12).collect::<Vec<_>>());
    let probe = iyakki_ui_sdk::scrolltest::page_probe(&l, "the allowed list").expect("the page is longer than the pane and has a scroll bar");
    let s = check(&mut h, &probe).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1 && s.touch == Touch::Dragged, "{s:?}");
}
