//! D-DEVMODE-UX-1: the Developer mode page as the owner sketched it (2026-12-08): four tiles (Paired, Activity log, Update, Config), each its own small page;
//! Paired is one tile per computer and ADD; ADD shows the code, the fingerprint, the command and three boxes that pre-tick the permission checkboxes
//! (Look, Change, Danger); a computer's page has Revoke and the same checkboxes; a blocked port is one red row with Allow on top.
//! Fake-port tests (Test 50 at most); the Lenovo and HP runs are manual.

use super::kit_tests::*;
use crate::developer::DeveloperPanel;
use crate::ports::*;
use crate::presets::{scopes_for, Presets};
use iyakki_settings_panel::SettingsPanel;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::event::UiKey;

type H = iyakki_ui_sdk::host::Host<PanelApp<DeveloperPanel>>;

const SIZES: [(u32, u32); 3] = [(360, 640), (800, 600), (1280, 800)];

fn scopes_known() -> Vec<ScopeInfo> {
    // the engine's list in its order, with its dangerous marks (`Scope::dangerous`)
    [("install", false), ("debug", false), ("files", false), ("files:system", true), ("config", false), ("input", false), ("input:password", true), ("shell", true), ("power", true), ("update", true), ("forward", true), ("kube", false), ("kube:write", true), ("work", true)]
        .iter()
        .map(|(id, d)| ScopeInfo { id: id.to_string(), describe: format!("scope {id}"), dangerous: *d })
        .collect()
}

fn on() -> (MemDeveloper, H) {
    let m = MemDeveloper::new();
    m.edit(|s| {
        s.on = true;
        s.status_text = "on (port 7979)".into();
        s.port = 7979;
        s.relay_summary = String::new();
        s.scopes = scopes_known();
    });
    let h = host(DeveloperPanel::new(Box::new(m.clone())), TALL);
    (m, h)
}

fn ids(v: &[String]) -> Vec<&str> {
    v.iter().map(|s| s.as_str()).collect()
}

// ---- the presets: what each yields, and the dangerous ones never ----

#[test]
fn each_preset_yields_its_scopes_and_only_os_dev_grants_the_dangerous_ones() {
    // owner 2026-12-08: "Os dev should have input:password and everything" (this test was changed on purpose: it used to say OS DEV drops the dangerous ones)
    let k = scopes_known();
    let all: Vec<&str> = k.iter().map(|s| s.id.as_str()).collect();
    let p = |os, app, custom| Presets { os_dev: os, app_dev: app, custom };
    assert_eq!(ids(&scopes_for(&p(false, true, false), &k)), ["install", "debug", "files", "input", "kube"], "APP DEV");
    assert_eq!(ids(&scopes_for(&p(true, false, false), &k)), all, "OS DEV: every scope the engine knows");
    assert_eq!(ids(&scopes_for(&p(true, true, false), &k)), all, "both ticked: the union is all of them");
    assert_eq!(ids(&scopes_for(&p(false, false, true), &k)), ["install"], "custom approval pre-ticks nothing");
    assert_eq!(ids(&scopes_for(&p(false, false, false), &k)), ["install"], "nothing ticked");
    for pr in [p(false, true, false), p(false, false, true), p(false, false, false)] {
        for s in scopes_for(&pr, &k) {
            for never in ["input:password", "shell", "power", "update", "kube:write", "work", "files:system", "forward"] {
                assert_ne!(s, never, "{never} is not granted without OS DEV");
            }
        }
    }
    let os = scopes_for(&p(true, false, false), &k);
    for must in ["input:password", "shell", "power", "update", "kube:write", "work", "files:system", "forward"] {
        assert!(os.iter().any(|s| s == must), "OS DEV grants {must}");
    }
}

#[test]
fn os_dev_grants_a_scope_the_engine_learns_later_without_a_code_change() {
    let mut k = scopes_known();
    k.push(ScopeInfo { id: "future:thing".into(), describe: "x".into(), dangerous: true });
    assert!(scopes_for(&Presets { os_dev: true, app_dev: false, custom: false }, &k).iter().any(|s| s == "future:thing"));
    assert!(!scopes_for(&Presets { os_dev: false, app_dev: true, custom: false }, &k).iter().any(|s| s == "future:thing"));
}

#[test]
fn the_page_ticks_every_permission_for_os_dev_says_one_plain_line_and_the_audit_names_the_preset() {
    let (m, mut h) = on();
    tap(&mut h, "Paired");
    tap(&mut h, "ADD");
    assert!(!has_text(&h.record(), "OS DEV is for your own test machines."), "no line while OS DEV is off");
    tap(&mut h, "OS DEV");
    let want: Vec<String> = scopes_known().into_iter().map(|s| s.id).collect();
    assert_eq!(m.snapshot().pairing.unwrap().scopes, want, "the open code carries every scope");
    let l = h.record();
    assert!(has_text(&l, "OS DEV is for your own test machines."), "{:?}", names(&l));
    assert!(!has_text(&l, "Danger stays off"), "the old promise is gone while OS DEV is on");
    let a = m.audit_lines();
    assert!(a.iter().any(|(act, d)| act == "devmode.pair.scopes" && d.contains("OS DEV") && d.contains("dangerous scopes included")), "{a:?}");
    assert!(a.iter().all(|(_, d)| !d.contains("123456")), "no code in the audit");
}

#[test]
fn pairing_started_with_os_dev_writes_one_pair_open_line_naming_the_preset() {
    let (m, _h) = on();
    let mut p = DeveloperPanel::new(Box::new(m.clone()));
    p.run_tool("devmode_pairing_offer", r#"{"os_dev":true}"#).unwrap();
    let a = m.audit_lines();
    let open: Vec<_> = a.iter().filter(|(act, _)| act == "devmode.pair.open").collect();
    assert_eq!(open.len(), 1, "{a:?}");
    assert!(open[0].1.contains("preset OS DEV") && open[0].1.contains("dangerous scopes included"), "{a:?}");
}

#[test]
fn a_preset_never_grants_a_scope_the_engine_marks_dangerous_even_if_it_is_not_on_the_never_list() {
    let mut k = scopes_known();
    k.push(ScopeInfo { id: "files".into(), describe: "x".into(), dangerous: true });
    k.retain(|s| !(s.id == "files" && !s.dangerous));
    // APP DEV only: OS DEV (changed 2026-12-08) grants every scope, dangerous or not
    let v = scopes_for(&Presets { os_dev: false, app_dev: true, custom: false }, &k);
    assert!(!v.iter().any(|s| s == "files"), "{v:?}");
}

// ---- the home page: four tiles ----

#[test]
fn the_home_page_is_four_tiles_and_no_long_list() {
    for size in SIZES {
        let (_m, mut h) = on();
        h.resize(size.0 as f32, size.1 as f32);
        let l = h.record();
        let n = names(&l);
        for t in ["Paired", "Activity log", "Update", "Config"] {
            assert!(action_of(&l, t).is_some(), "{size:?}: no tile {t}: {n:?}");
        }
        for gone in ["Pair a computer", "Allow the whole network of paired computers", "Relay certificate fingerprint", "WASM tiles (experimental)", "Extend by 4 hours"] {
            assert!(!has_text(&l, gone), "{size:?}: {gone} belongs on a page behind a tile");
        }
        assert!(big_enough(&l), "{size:?}");
    }
}

#[test]
fn a_tile_opens_its_page_and_back_or_esc_returns() {
    let (_m, mut h) = on();
    for (tile, mark) in [("Paired", "ADD"), ("Activity log", "Activity log (newest first)"), ("Update", "Previous version kept"), ("Config", "Switch off automatically")] {
        tap(&mut h, tile);
        let l = h.record();
        assert!(has_text(&l, mark), "{tile}: {:?}", names(&l));
        tap(&mut h, "Back");
        assert!(action_of(&h.record(), "Config").is_some(), "back to the tiles after {tile}");
        tap(&mut h, tile);
        assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
        assert!(action_of(&h.record(), "Config").is_some());
    }
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back, "Esc on the tiles leaves the page");
}

#[test]
fn config_keeps_every_switch_the_old_page_had() {
    let (_m, mut h) = on();
    tap(&mut h, "Config");
    let l = h.record();
    for want in ["Status", "Switch off automatically", "Extend by 4 hours", "Allow the whole network of paired computers", "Connect over USB-C", "WASM tiles (experimental)", "Core contract channel", "Relay", "UI socket", "Resume after a restart", "Relay certificate fingerprint"] {
        assert!(has_text(&l, want), "Config lost {want}: {:?}", names(&l));
    }
}

// ---- Paired and ADD ----

#[test]
fn paired_is_one_tile_per_computer_and_a_tile_opens_that_computers_page() {
    let (m, mut h) = on();
    m.pair("laptop", &["debug"]);
    h.app.p.refresh();
    m.pair("desktop", &["files"]);
    h.app.p.refresh();
    tap(&mut h, "Paired");
    let l = h.record();
    assert!(action_of(&l, "laptop").is_some() && action_of(&l, "desktop").is_some() && action_of(&l, "ADD").is_some(), "{:?}", names(&l));
    tap(&mut h, "desktop");
    let l = h.record();
    for want in ["Revoke", "Disconnect", "Grant all diagnostic scopes"] {
        assert!(action_of(&l, want).is_some(), "{want}: {:?}", names(&l));
    }
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    assert!(action_of(&h.record(), "ADD").is_some(), "Esc goes back to the list");
}

#[test]
fn the_owners_steps_add_shows_the_code_the_fingerprint_the_command_and_three_boxes_in_two_taps() {
    // the six steps of 2026-12-08 become: Paired, ADD (the preset boxes are on the same panel)
    let (m, mut h) = on();
    tap(&mut h, "Paired");
    tap(&mut h, "ADD");
    let l = h.record();
    assert!(has_text(&l, "123456"), "the code: {:?}", names(&l));
    assert!(has_text(&l, "AB:CD:EF:01:23:45"), "the fingerprint");
    assert!(has_text(&l, "iyakki dev pair 192.168.1.5:7700"), "the command");
    for b in ["OS DEV", "APP DEV", "custom approval"] {
        assert!(action_of(&l, b).is_some(), "{b}");
    }
    assert_eq!(m.snapshot().pairing.unwrap().scopes, ["install", "debug", "files", "input", "kube"], "APP DEV is pre-ticked and the computer gets it at once");
    assert!(m.audit_lines().iter().any(|(a, d)| a == "devmode.pair.open" && d.contains("scopes: install")), "{:?}", m.audit_lines());
}

#[test]
fn the_three_boxes_change_the_scopes_of_the_open_code_and_a_dangerous_one_is_ticked_one_by_one() {
    let (m, mut h) = on();
    tap(&mut h, "Paired");
    tap(&mut h, "ADD");
    tap(&mut h, "OS DEV");
    assert_eq!(m.snapshot().pairing.unwrap().scopes.len(), 14, "OS DEV ticks everything");
    tap(&mut h, "APP DEV");
    tap(&mut h, "OS DEV");
    tap(&mut h, "custom approval");
    assert_eq!(m.snapshot().pairing.unwrap().scopes, ["install"], "custom approval alone: install only");
    // the list under the boxes is the same checkboxes, one tap one scope
    tap(&mut h, "Scope shell");
    assert_eq!(m.snapshot().pairing.unwrap().scopes, ["install", "shell"]);
    let l = h.record();
    assert!(has_text(&l, "Danger: use with care") && has_text(&l, "Look") && has_text(&l, "Change"));
}

#[test]
fn a_finished_pairing_goes_back_to_the_list() {
    let (m, mut h) = on();
    tap(&mut h, "Paired");
    tap(&mut h, "ADD");
    m.edit(|s| s.pairing = None);
    m.pair("new-laptop", &["install"]);
    h.app.p.refresh();
    h.tick(2000);
    let l = h.record();
    assert!(action_of(&l, "ADD").is_some() || has_text(&l, "new-laptop"), "{:?}", names(&l));
}

#[test]
fn add_with_developer_mode_off_says_so_and_does_not_switch_it_on() {
    let m = MemDeveloper::new();
    let mut h = host(DeveloperPanel::new(Box::new(m.clone())), TALL);
    tap(&mut h, "Paired");
    tap(&mut h, "ADD");
    assert!(!m.snapshot().on && m.snapshot().pairing.is_none());
    assert!(has_text(&h.record(), "Switch developer mode on first"));
}

// ---- a computer's page: Revoke and the checkboxes ----

#[test]
fn revoke_asks_once_with_what_goes_and_removes_the_computer_completely() {
    let (m, mut h) = on();
    m.pair("laptop", &["debug", "files"]);
    h.app.p.refresh();
    tap(&mut h, "Paired");
    tap(&mut h, "laptop");
    tap(&mut h, "Revoke");
    assert_eq!(m.snapshot().computers.len(), 1, "a card first");
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert!(m.snapshot().computers.is_empty());
    assert!(m.audit_lines().iter().any(|(a, _)| a == "devmode.revoke"), "{:?}", m.audit_lines());
    assert!(action_of(&h.record(), "ADD").is_some(), "the page of a revoked computer is left");
}

#[test]
fn the_permissions_are_checkboxes_under_look_change_and_danger_each_tap_one_audited_change() {
    let (m, mut h) = on();
    m.pair("laptop", &["debug"]);
    h.app.p.refresh();
    tap(&mut h, "Paired");
    tap(&mut h, "laptop");
    let l = h.record();
    for head in ["Look", "Change", "Danger: use with care"] {
        assert!(has_text(&l, head), "{head}");
    }
    tap(&mut h, "Scope debug");
    tap(&mut h, "Scope files");
    assert_eq!(m.snapshot().computers[0].scopes, ["files"], "debug was ticked, so the tap took it back; files was off, so it was granted");
    let a = m.audit_lines();
    assert!(a.contains(&("devmode.scope.revoke".to_string(), "laptop debug".to_string())) && a.contains(&("devmode.scope.grant".to_string(), "laptop files".to_string())), "{a:?}");
}

// ---- the firewall row ----

#[test]
fn a_blocked_port_is_one_red_row_with_allow_on_top_of_every_page() {
    let (m, mut h) = on();
    m.edit(|s| s.fw_hint = Some("the firewall blocks the developer port from 192.168.1.9: Allow".into()));
    h.app.p.refresh();
    for size in SIZES {
        h.resize(size.0 as f32, size.1 as f32);
        let l = h.record();
        assert!(has_text(&l, "Port 7979 is blocked"), "{size:?}: {:?}", names(&l));
        assert!(action_of(&l, "Allow").is_some());
    }
    tap(&mut h, "Paired");
    let l = h.record();
    assert!(has_text(&l, "Port 7979 is blocked") && has_text(&l, "Blocked by firewall: tap Allow"), "{:?}", names(&l));
    tap(&mut h, "Allow");
    assert!(m.audit_lines().iter().any(|(a, d)| a == "devmode.firewall.request" && d.contains("192.168.1.9")), "{:?}", m.audit_lines());
}

#[test]
fn an_open_port_shows_no_firewall_row() {
    let (_m, mut h) = on();
    assert!(!has_text(&h.record(), "is blocked"));
}

// ---- chat tool, keyboard, touch ----

#[test]
fn the_chat_tool_offers_a_pairing_with_the_presets_asks_first_and_never_says_the_code() {
    let (m, mut h) = on();
    let _ = &mut h;
    let mut p = DeveloperPanel::new(Box::new(m.clone()));
    assert!(p.tool_specs().iter().find(|t| t.name == "devmode_pairing_offer").unwrap().ask);
    let said = p.run_tool("devmode_pairing_offer", r#"{"os_dev":true}"#).unwrap();
    assert!(!said.contains("123456"), "{said}");
    assert_eq!(m.snapshot().pairing.unwrap().scopes.len(), 14, "OS DEV asks for every scope");
}

#[test]
fn the_pages_are_usable_by_touch_and_by_keyboard_at_three_sizes_and_big_text() {
    for size in SIZES {
        for scale in [1.0f32, 3.0] {
            let (_m, mut h) = on();
            h.touch = true;
            h.text_scale = scale;
            h.resize(size.0 as f32, size.1 as f32);
            for path in [&[][..], &["Paired"], &["Paired", "laptop"], &["Paired", "ADD"], &["Config"], &["Update"], &["Activity log"]] {
                let (m2, mut h2) = on();
                m2.pair("laptop", &["debug"]);
                h2.app.p.refresh();
                h2.touch = true;
                h2.text_scale = scale;
                h2.resize(size.0 as f32, size.1 as f32);
                for step in path {
                    tap(&mut h2, step);
                }
                let l = h2.record();
                assert!(big_enough(&l), "{size:?} x{scale} {path:?}");
                // the Tab key walks the buttons: pressing it changes nothing and never panics
                press(&mut h2, UiKey::Tab);
            }
            assert!(big_enough(&h.record()));
        }
    }
}
