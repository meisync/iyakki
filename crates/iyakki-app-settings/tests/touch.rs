//! Touch (F-SDK-446, F-SDK-7486): every control of the first frame of the Settings host answers a finger, at five sizes and text 1x and 3x, over the
//! frozen in-memory panels. Added with the touch helper; delete this file to take the check away (`app-check` then names the crate, rule `touch`).
use iyakki_app_settings::SettingsHostApp;

#[test]
fn every_control_answers_a_finger() {
    assert!(iyakki_ui_sdk::touchcheck::assert_touchable(&|| SettingsHostApp::new()) > 0);
}

/// F-SDK-7486: the same call over every panel page of every area crate (account, data, people, system, models, voice, agents, browser, network,
/// netservices, firewall-shares, screen, look, sound-keys, developer, cluster): the host opens the page through its own `settings_page_open` tool and a
/// finger taps every control of that page at five sizes and text 1x and 3x. The area crates have no `app.toml` (they are panels, not apps), so this is where
/// their `touch` check lives. Added with the touch helper; delete this test to take the check away.
#[test]
fn every_control_of_every_panel_page_answers_a_finger() {
    use iyakki_ui_sdk::app::UiApp;
    let ids: Vec<&'static str> = SettingsHostApp::new().registry().panels().iter().map(|p| p.id()).collect();
    assert!(ids.len() > 20, "the frozen registry lists the panels: {ids:?}");
    let mut failed = Vec::new();
    for id in &ids {
        let make = || {
            let mut app = SettingsHostApp::new();
            app.run_tool("settings_page_open", &format!("{{\"page\":\"{id}\"}}")).expect("the page opens");
            app
        };
        let r = std::panic::catch_unwind(|| iyakki_ui_sdk::touchcheck::assert_touchable(&make));
        match r {
            Ok(n) if n > 0 => {}
            Ok(_) => failed.push(format!("{id}: no control was tapped")),
            Err(e) => failed.push(format!("{id}: {}", e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default().lines().take(6).collect::<Vec<_>>().join(" | "))),
        }
    }
    assert!(failed.is_empty(), "{} of {} panel pages have a control a finger cannot press:\n{}", failed.len(), ids.len(), failed.join("\n"));
}
