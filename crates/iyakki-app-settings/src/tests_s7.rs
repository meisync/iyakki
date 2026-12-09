//! Lane S7 in the host: every page of the `system` and `people` areas shows its panel below the pane edge (the first frame has no text flush with the top),
//! and a page that has no panel yet is listed by its old title and not by its raw id (KI-1055).

use super::*;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::Op;
use iyakki_ui_sdk::look::Look;

fn host_of(app: SettingsHostApp, w: u32, h: u32) -> Host<SettingsHostApp> {
    Host::new(app, Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

#[test]
fn every_panel_of_the_system_and_people_areas_starts_below_the_pane_edge_at_four_sizes() {
    use iyakki_app_settings_people as people;
    use iyakki_app_settings_system as system;
    let pages: Vec<&str> = system::PAGES.iter().chain(people::PAGES.iter()).copied().collect();
    let mut shown = 0;
    for page in pages {
        for (w, h) in [(360u32, 740u32), (800, 480), (1280, 720), (1920, 1080)] {
            let reg = Registry::new().keep_panels_of(&["system", "people"]);
            if reg.find(page).is_none() {
                continue; // a page with no panel
            }
            let mut host = host_of(SettingsHostApp::with_registry(reg).for_person(true, false), w, h);
            // what the host itself draws (the list, the search) is not the panel's: take it away
            let base: Vec<String> = host.record().texts().iter().map(|s| s.to_string()).collect();
            host.app.open_item(&format!("tab:{page}"));
            let Shown::Panel(i) = host.app.shown_page().clone() else { panic!("{page} at {w}x{h} shows its panel") };
            let title = host.app.panel_title(i);
            let l = host.record();
            let tops: Vec<f32> = l.ops.iter().filter_map(|o| if let Op::Text { y, text, .. } = o { (!base.iter().any(|b| b == text) && *text != title).then_some(*y) } else { None }).collect();
            assert!(l.texts().iter().any(|t| *t == title), "{page} {w}x{h}: the title {title:?} is drawn");
            assert!(!tops.is_empty() && tops.iter().all(|y| *y >= 8.0), "{page} {w}x{h}: nothing of the first frame starts at the pane edge: {tops:?}");
            shown += 1;
        }
    }
    assert_eq!(shown, (9 + 5 + 3) * 4, "seventeen panels at four sizes, the Overview, the Host name page (F-SDK-9961) and the Security page (F-PQ-03) among them");
}

#[test]
fn a_page_without_a_panel_is_listed_by_its_old_title_and_not_by_its_raw_id() {
    let reg = Registry::new().keep_panels_of(&[]);
    let mut host = host_of(SettingsHostApp::with_registry(reg).for_person(true, false), 1280, 720);
    // the pages behind a group's "More" row are listed once that row is opened (2026-12-03 nine groups)
    for (name, _) in crate::registry::GROUPS {
        host.app.tree.expand(&format!("more:group:{name}"));
    }
    let listed = host.app.listed();
    for title in ["Last session log", "This computer", "Cloud access", "Cloud mode", "Announce this device", "Matrix account", "Overview"] {
        assert!(listed.iter().any(|l| l.trim_start().starts_with(title)), "{title} is in the list: {listed:?}");
    }
    for raw in ["Sessionlog", "Cloudroles", "Computer ", "Announce"] {
        assert!(!listed.iter().any(|l| l.trim_start() == raw), "{raw} is not shown as a raw id");
    }
}
