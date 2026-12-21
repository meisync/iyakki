//! Alpha.14 lane set-nav (tests first): the left list of SETTINGS looks like the Ubuntu Settings list: an icon before every page, the groups divided by a
//! thin line, the chosen page on a rounded highlight, nothing overlapping at 1280x720 and 360x740 at text 1x and 3x, and Up, Down and Enter walk it.

use super::*;
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::Op;
use iyakki_ui_sdk::look::Look;

fn host_at(w: u32, h: u32, scale: f32) -> Host<SettingsHostApp> {
    let app = SettingsHostApp::with_registry(Registry::new().keep_panels_of(&[])).for_person(true, false);
    let mut host = Host::new(app, Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    host.text_scale = scale;
    host
}

#[test]
fn every_declared_page_has_a_group_and_an_icon_that_exists() {
    let reg = Registry::new();
    let mut pages: Vec<&str> = reg.declared_pages();
    pages.extend(registry::GROUPS.iter().flat_map(|(_, p)| p.iter().copied()));
    pages.sort_unstable();
    pages.dedup();
    assert!(pages.len() > 70, "the pages: {}", pages.len());
    for p in pages {
        assert!(registry::group_of(p).is_some(), "{p} is in a group");
        let icon = registry::icon_of(p).unwrap_or_else(|| panic!("{p} has an icon"));
        assert!(iyakki_ui_sdk::icons::shapes(icon).is_some(), "{p}: the icon {icon:?} is a drawn icon");
    }
}

#[test]
fn each_group_has_its_own_set_of_icons_so_the_list_reads_at_a_glance() {
    // the pages of one group do not all share one icon
    for (g, pages) in registry::GROUPS {
        let mut icons: Vec<&str> = pages.iter().filter_map(|p| registry::icon_of(p)).collect();
        icons.sort_unstable();
        icons.dedup();
        assert!(icons.len() >= (pages.len() / 2).min(3), "{g}: {} icons for {} pages", icons.len(), pages.len());
    }
}

#[test]
fn the_list_draws_an_icon_for_every_row_and_a_line_between_the_groups() {
    let mut host = host_at(1280, 3200, 1.0);
    let l = host.record();
    let rows: Vec<_> = l.ops.iter().filter_map(|o| if let Op::Hit(r, h) = o { (h.role == Role::ListItem && r.x < 380.0).then(|| (*r, h.name.clone())) } else { None }).collect();
    assert!(rows.len() > 40, "the rows: {}", rows.len());
    let no_icon: Vec<&String> = rows.iter().filter(|(r, n)| !n.starts_with("More") && !l.ops.iter().any(|o| matches!(o, Op::Path { segs, .. } if segs.iter().any(|s| matches!(s, iyakki_ui_sdk::path::Seg::Move(x, y) if *x >= r.x && *x <= r.x + r.h * 1.6 && *y >= r.y && *y <= r.bottom())))))
        .map(|(_, n)| n)
        .collect();
    assert!(no_icon.is_empty(), "rows without an icon: {no_icon:?}");
    let lines = l.ops.iter().filter(|o| matches!(o, Op::Rect(r, _) if r.h <= 3.0 && r.w > 100.0 && r.x < 380.0)).count();
    assert!(lines >= 5, "a thin line between the groups: {lines}");
    assert!(!rows.iter().any(|(_, n)| registry::GROUPS.iter().any(|(g, _)| g == n && *g != "Developer")), "no group row is listed (a page may share a group's name: Developer)");
}

#[test]
fn the_page_on_show_sits_on_a_rounded_highlight() {
    let mut host = host_at(1280, 720, 1.0);
    host.app.open_item("tab:overview");
    let l = host.record();
    let th = Look::default().theme;
    let row = l.ops.iter().find_map(|o| if let Op::Hit(r, h) = o { (h.role == Role::ListItem && h.name == "Overview").then_some(*r) } else { None }).expect("the Overview row");
    assert!(l.ops.iter().any(|o| matches!(o, Op::RoundRect(r, rad, c) if *rad >= 4.0 && *c == th.card_sel && r.x >= row.x - 0.5 && r.right() <= row.right() + 0.5 && (r.y - row.y).abs() < 2.0)), "a rounded highlight on the page in use");
}

#[test]
fn no_row_overlaps_another_at_four_sizes_and_two_text_scales() {
    for (w, h) in [(1280u32, 720u32), (360, 740)] {
        for scale in [1.0f32, 3.0] {
            let mut host = host_at(w, h, scale);
            let l = host.record();
            let rows: Vec<_> = l.ops.iter().filter_map(|o| if let Op::Hit(r, hit) = o { (hit.role == Role::ListItem).then(|| (*r, hit.name.clone())) } else { None }).collect();
            assert!(rows.len() >= 3, "{w}x{h} text {scale}: rows {}", rows.len());
            for (i, (a, an)) in rows.iter().enumerate() {
                assert!(a.right() <= w as f32 + 0.5 && a.bottom() <= h as f32 + 0.5, "{an:?} inside the pane at {w}x{h} text {scale}");
                for (b, bn) in rows.iter().skip(i + 1) {
                    let (ox, oy) = (a.right().min(b.right()) - a.x.max(b.x), a.bottom().min(b.bottom()) - a.y.max(b.y));
                    assert!(!(ox > 1.0 && oy > 1.0), "{an:?} covers {bn:?} at {w}x{h} text {scale}");
                }
            }
            // every word drawn in the list starts after the icon of its row and stays inside it
            for (r, name) in &rows {
                for o in &l.ops {
                    if let Op::Text { x, y, size, text, .. } = o {
                        if r.contains(*x + 0.5, *y + *size / 2.0) && name.starts_with(text.trim_end_matches('\u{2026}')) {
                            assert!(*x >= r.x + r.h * 0.6, "{name:?}: the words start after the icon at {w}x{h} text {scale} (x {x}, row {r:?})");
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn up_and_down_walk_the_pages_across_the_groups_and_enter_opens_one() {
    let mut host = host_at(1280, 720, 1.0);
    host.record();
    host.event(&UiEvent::Key(UiKey::Down));
    host.event(&UiEvent::Key(UiKey::Down));
    let mut seen = Vec::new();
    for _ in 0..12 {
        host.event(&UiEvent::Key(UiKey::Down));
        seen.push(host.app.tree.cursor_id().unwrap_or_default());
    }
    assert!(seen.iter().all(|id| !id.starts_with("group:")), "the cursor never rests on a group row: {seen:?}");
    assert!(seen.windows(2).all(|w| w[0] != w[1]), "each Down moves to another page: {seen:?}");
    let id = host.app.tree.cursor_id().unwrap();
    host.event(&UiEvent::Key(UiKey::Enter));
    host.record();
    let shown_id = match host.app.shown_page() {
        Shown::Panel(i) => host.app.registry().panels()[*i].id().to_string(),
        Shown::Classic(item) => item.trim_start_matches("tab:").to_string(),
        other => panic!("a page is on show: {other:?}"),
    };
    assert_eq!(shown_id, id, "Enter opens the page the cursor is on");
}

// ---- a collapsible icon rail for a wide-but-small pane (F-SET-60, owner 2026-12-06) ----

fn row_width(l: &iyakki_ui_sdk::list::DisplayList) -> f32 {
    l.ops.iter().filter_map(|o| if let Op::Hit(r, h) = o { (h.role == Role::ListItem && !h.name.starts_with("More")).then_some(r.w) } else { None }).fold(0.0, f32::max)
}

fn tap_named(host: &mut Host<SettingsHostApp>, name: &str) {
    let l = host.record();
    let a = l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name && h.action != 0).then_some(h.action) } else { None }).unwrap_or_else(|| panic!("no control named {name:?}"));
    host.event(&UiEvent::Action(a));
}

fn has_named(host: &mut Host<SettingsHostApp>, name: &str) -> bool {
    host.record().ops.iter().any(|o| matches!(o, Op::Hit(_, h) if h.name == name))
}

#[test]
fn a_wide_but_small_pane_starts_with_the_icon_rail_and_one_button_shows_the_names() {
    let mut host = host_at(680, 480, 1.0);
    let l = host.record();
    assert!(row_width(&l) < 120.0, "the rail is only icons: {}", row_width(&l));
    assert!(has_named(&mut host, "Show page names"));
    tap_named(&mut host, "Show page names");
    assert!(row_width(&host.record()) > 150.0, "the names are back");
    assert!(has_named(&mut host, "Collapse the list"));
}

#[test]
fn a_big_pane_starts_with_the_names_and_one_button_collapses_the_list_to_the_rail() {
    let mut host = host_at(1280, 720, 1.0);
    assert!(row_width(&host.record()) > 200.0);
    tap_named(&mut host, "Collapse the list");
    let l = host.record();
    assert!(row_width(&l) < 120.0, "{}", row_width(&l));
    assert!(has_named(&mut host, "Show page names"));
}

#[test]
fn the_rail_stays_a_narrow_strip_at_text_3x_and_the_names_of_the_pages_stay_for_a_screen_reader() {
    let mut host = host_at(1280, 720, 3.0);
    tap_named(&mut host, "Collapse the list");
    let l = host.record();
    assert!(row_width(&l) < 1280.0 * 0.4, "{}", row_width(&l));
    assert!(l.ops.iter().filter(|o| matches!(o, Op::Hit(_, h) if h.role == Role::ListItem)).all(|o| matches!(o, Op::Hit(_, h) if !h.name.is_empty())), "every rail row keeps its page's name");
}

// ---- the rail choice is kept between sessions (F-SET-60, D-OWN-20: a small per-person preference port, no new core call) ----

fn host_with_pref(w: u32, h: u32, pref: &MemRailPref) -> Host<SettingsHostApp> {
    let app = SettingsHostApp::with_registry(Registry::new().keep_panels_of(&[])).for_person(true, false).with_rail_pref(Box::new(pref.clone()));
    Host::new(app, Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

#[test]
fn the_choice_of_the_rail_is_saved_and_a_new_session_starts_with_it() {
    let pref = MemRailPref::default();
    let mut host = host_with_pref(1280, 720, &pref);
    assert!(row_width(&host.record()) > 200.0, "a big pane starts with the names");
    tap_named(&mut host, "Collapse the list");
    assert_eq!(pref.get(), Some(true), "the choice is written the moment it is made");
    let mut again = host_with_pref(1280, 720, &pref);
    assert!(row_width(&again.record()) < 120.0, "the next session starts as the rail");
    tap_named(&mut again, "Show page names");
    assert_eq!(pref.get(), Some(false));
    let mut third = host_with_pref(1280, 720, &pref);
    assert!(row_width(&third.record()) > 200.0);
}

#[test]
fn a_saved_choice_beats_the_width_rule_and_no_saved_choice_leaves_the_rule() {
    let pref = MemRailPref::default();
    pref.put(Some(false));
    let mut small = host_with_pref(700, 720, &pref);
    let names = row_width(&small.record());
    let none = MemRailPref::default();
    let mut rule = host_with_pref(700, 720, &none);
    let rail = row_width(&rule.record());
    assert!(rail < 120.0, "no choice: a wide but small pane starts as the rail ({rail})");
    assert!(names > rail + 80.0, "the person chose the names: a small pane keeps them ({names} against {rail})");
}

// ---- a filtered list names the group of every result (F-SET-142, owner 2026-12-06: "misses parent category label on filter") ----

fn typed(w: u32, h: u32, scale: f32, q: &str) -> (Host<SettingsHostApp>, iyakki_ui_sdk::list::DisplayList) {
    let mut host = host_at(w, h, scale);
    host.record();
    host.event(&UiEvent::Text(q.into()));
    let l = host.record();
    (host, l)
}

/// The group names the list holds now (the top lines of `listed()`), in order.
fn groups_listed(host: &Host<SettingsHostApp>) -> Vec<String> {
    host.app.listed().into_iter().filter(|s| !s.starts_with(' ')).collect()
}

fn headings(l: &iyakki_ui_sdk::list::DisplayList) -> Vec<(iyakki_ui_sdk::geom::Rect, String)> {
    l.ops.iter().filter_map(|o| if let Op::Hit(r, h) = o { (h.role == Role::Text && h.action == 0 && registry::GROUPS.iter().any(|(g, _)| *g == h.name)).then(|| (*r, h.name.clone())) } else { None }).collect()
}

#[test]
fn a_filter_puts_the_name_of_each_matching_group_above_its_pages_and_drops_empty_groups() {
    for (w, h, scale) in [(1280u32, 720u32, 1.0f32), (1280, 720, 3.0), (800, 480, 1.0), (360, 740, 1.0), (360, 740, 3.0)] {
        let (host, l) = typed(w, h, scale, "ac");
        let want = groups_listed(&host);
        assert!(want.len() >= 2, "{w}x{h}: several groups match ac: {want:?}");
        let got: Vec<String> = headings(&l).into_iter().map(|(_, n)| n).collect();
        // a group scrolled out of a short pane may be missing at the end; the ones drawn are the first ones, in order
        assert!(!got.is_empty() && want.starts_with(&got) || got == want, "{w}x{h} text {scale}: headings {got:?} for groups {want:?}");
        assert!(want.len() < registry::GROUPS.len(), "{w}x{h}: groups without a match are gone: {want:?}");
        let all: Vec<&str> = registry::GROUPS.iter().map(|(g, _)| *g).collect();
        assert!(got.iter().all(|g| all.contains(&g.as_str())));
        assert!(!got.iter().any(|g| g == "Start") || want.iter().any(|g| g == "Start"), "no heading for an empty group");
    }
}

#[test]
fn a_heading_never_overlaps_a_page_row_and_sits_above_its_first_page() {
    for (w, h, scale) in [(1280u32, 720u32, 1.0f32), (360, 740, 3.0)] {
        let (_host, l) = typed(w, h, scale, "ac");
        let rows: Vec<_> = l.ops.iter().filter_map(|o| if let Op::Hit(r, hit) = o { (hit.role == Role::ListItem).then_some(*r) } else { None }).collect();
        let heads = headings(&l);
        assert!(!heads.is_empty());
        for (hr, name) in &heads {
            for r in &rows {
                let (ox, oy) = (hr.right().min(r.right()) - hr.x.max(r.x), hr.bottom().min(r.bottom()) - hr.y.max(r.y));
                assert!(!(ox > 1.0 && oy > 1.0), "heading {name:?} covers a row at {w}x{h} text {scale}");
            }
            assert!(rows.iter().any(|r| r.y >= hr.bottom() - 0.5), "a page follows the heading {name:?}");
        }
    }
}

#[test]
fn the_heading_words_are_drawn_dimmed_and_small_beside_the_wide_list() {
    let (_host, l) = typed(1280, 720, 1.0, "ac");
    let th = Look::default().theme;
    let name = headings(&l).first().map(|(_, n)| n.clone()).expect("a heading");
    assert!(l.ops.iter().any(|o| matches!(o, Op::Text { text, color, .. } if text.starts_with(name.as_str()) && *color == th.dim)), "the group name {name:?} is drawn in the dim colour");
}

#[test]
fn no_heading_is_drawn_without_a_filter_the_compact_look_stays() {
    let mut host = host_at(1280, 3200, 1.0);
    let l = host.record();
    assert!(headings(&l).is_empty());
}

#[test]
fn up_and_down_skip_the_headings_and_enter_opens_the_page_under_the_cursor() {
    let (mut host, _l) = typed(1280, 720, 1.0, "ac");
    let mut seen = Vec::new();
    for _ in 0..8 {
        host.event(&UiEvent::Key(UiKey::Down));
        seen.push(host.app.tree.cursor_id().unwrap_or_default());
    }
    assert!(seen.iter().all(|id| !id.starts_with("group:")), "{seen:?}");
    host.event(&UiEvent::Key(UiKey::Enter));
    host.record();
    assert!(!matches!(host.app.shown_page(), Shown::Nothing), "Enter opened a page");
}

#[test]
fn the_group_name_finds_the_whole_group_and_the_more_row_does_not_hide_matches() {
    let (host, l) = typed(1280, 3200, 1.0, "network and sharing");
    let listed = host.app.listed();
    assert!(listed.iter().any(|s| s == "Network and sharing"));
    let pages = registry::GROUPS.iter().find(|(g, _)| *g == "Network and sharing").unwrap().1.len();
    let rows = listed.iter().filter(|s| s.starts_with(' ') && !s.trim().starts_with("More")).count();
    assert!(rows >= pages.min(host.app.registry().declared_pages().len()) / 2 + 1, "the group's pages are listed: {rows}");
    assert!(!listed.iter().any(|s| s.trim().starts_with("More")), "no More row in a filter: {listed:?}");
    assert_eq!(headings(&l).len(), 1.max(groups_listed(&host).len().min(headings(&l).len())));
    assert!(headings(&l).iter().any(|(_, n)| n == "Network and sharing"));
}

#[test]
fn the_rail_keeps_the_group_name_for_a_screen_reader_and_draws_its_initial_in_a_filter() {
    let (mut host, _) = typed(1280, 720, 1.0, "ac");
    tap_named(&mut host, "Collapse the list");
    let l = host.record();
    assert!(row_width(&l) < 120.0);
    let heads = headings(&l);
    assert!(!heads.is_empty(), "the rail keeps the group names for a screen reader");
    let (r, name) = &heads[0];
    let initial = name.chars().next().unwrap().to_string();
    assert!(l.ops.iter().any(|o| matches!(o, Op::Text { x, y, text, .. } if *text == initial && r.contains(*x + 0.5, *y + 1.0))), "the initial {initial:?} sits in the heading's place");
}

/// KI-26600: `iyakki dev state` reads the page of an SDK app from `UiApp::page`; SETTINGS names the page on show (empty before one is opened).
#[test]
fn settings_says_which_page_is_on_show() {
    let mut app = SettingsHostApp::with_registry(Registry::new().keep_panels_of(&[])).for_person(true, false);
    assert_eq!(app.page(), "", "no page is open yet");
    app.open_page("hostaccess");
    assert_eq!(app.page(), "Host access", "a page the classic screen shows is named by its title");
    app.open_page("appevents");
    assert_eq!(app.page(), "App events", "the next page replaces it");
}

/// KI-26600: a page that is a panel of the registry is named by the panel's own title; a page the account may not use says nothing it must not.
#[test]
fn settings_names_a_panel_page_by_its_title() {
    let mut app = SettingsHostApp::with_registry(Registry::new()).for_person(true, false);
    let (id, title) = {
        let reg = Registry::new();
        let i = *reg.visible(true, false).first().expect("a panel is offered to an administrator");
        (reg.panels()[i].id().to_string(), reg.panels()[i].title())
    };
    app.open_page(&id);
    assert_eq!(app.page(), title);
}
