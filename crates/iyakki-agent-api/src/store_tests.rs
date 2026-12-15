use super::*;
use iyakki_sec::policy::Role;
use iyakki_shared::store_compapply::Outcome;
use iyakki_shared::store_updatecheck::Mode;

fn review(digest: &str, parts: usize) -> Review {
    Review { text: "t".into(), digest: digest.into(), restart_machine: false, restart_core: false, parts, download: 0, bound: String::new() }
}

fn component_review(store: &str, digest: &str, parts: usize) -> ComponentReview {
    ComponentReview { store: store.into(), channel: "stable".into(), review: review(digest, parts) }
}

fn wizard(app: &str) -> WizardLine {
    WizardLine {
        pending: Pending { app: app.into(), wizard: "setup".into(), title: "Set up".into(), trigger: "install".into(), from_version: None, queued_at: 7 },
        outline: "asks 1 question".into(),
    }
}

#[test]
fn the_unavailable_answer_has_its_exact_words() {
    assert_eq!(UNAVAILABLE, "unavailable: this core does not serve this call");
}

#[test]
fn the_largest_driver_file_is_sixteen_mebibytes() {
    assert_eq!(MAX_DRIVER_FILE, 16_777_216);
}

#[test]
fn a_core_without_a_store_answers_nothing_and_says_unavailable() {
    let s = NoStoreFacets;
    let p = Role::Admin.template();
    assert!(s.tiles(&p, "amy").is_empty());
    assert!(!s.wasm_tiles_enabled());
    assert_eq!(s.preview_tile("amy", Path::new("/home/pat/app")).unwrap_err(), UNAVAILABLE);
    assert_eq!(s.components_set_channel("beta"), Err(UNAVAILABLE.to_string()));
    assert_eq!(s.components_review("stable"), Err(UNAVAILABLE.to_string()));
    assert_eq!(s.scaffold_project("skill", "demo", Path::new("/home/pat"), "demo"), Err(UNAVAILABLE.to_string()));
    assert_eq!(s.permission_words("tile:storage", "amy"), None);
    assert_eq!(s.project_version(Path::new("/home/pat/app")), "");
}

#[test]
fn a_core_without_a_store_answers_the_stable_channel_and_no_updates() {
    let s = NoStoreFacets;
    assert_eq!(s.components_channel(), "stable");
    assert!(s.update_report().is_none());
    assert!(s.update_announce_stores().is_empty());
    assert!(s.pending_wizards("amy").is_empty());
    assert!(s.components_check_lines().is_empty());
    assert!(s.components_last_result().is_none());
    assert_eq!(s.components_apply(&component_review("s", "d", 1), "amy"), Err(UNAVAILABLE.to_string()));
}

#[test]
fn no_drivers_refuses_a_folder_and_a_facetime_file_alike() {
    let d = NoDrivers;
    assert_eq!(d.folder_package("cam", Path::new("/home/pat/drv"), 0), Err(UNAVAILABLE.to_string()));
    assert_eq!(d.facetime_package(b"x", true, 0), Err(UNAVAILABLE.to_string()));
    let via_source = NoStoreFacets.drivers();
    assert_eq!(via_source.folder_package("cam", Path::new("/home/pat/drv"), 0), Err(UNAVAILABLE.to_string()));
}

#[test]
fn the_fake_channel_defaults_to_stable_and_takes_only_the_three_channels() {
    let f = FakeStoreFacets::default();
    assert_eq!(f.components_channel(), "stable");
    assert_eq!(f.components_set_channel("nightly"), Ok(()));
    assert_eq!(f.components_channel(), "nightly");
    assert_eq!(f.components_set_channel("alpha"), Err("`alpha` is not a channel this computer can follow".to_string()));
    assert_eq!(f.components_channel(), "nightly", "a refused channel changes nothing");
}

#[test]
fn the_fake_refuses_an_install_of_a_review_that_changed_and_records_nothing() {
    let f = FakeStoreFacets::default();
    assert_eq!(f.components_review("stable"), Err("No store with a checked key is added yet.".to_string()));
    f.set_review(Some(component_review("store-a", "d1", 2)));
    assert_eq!(f.components_review("stable").map(|r| r.review.digest), Ok("d1".to_string()));
    assert_eq!(f.components_apply(&component_review("store-a", "d2", 2), "amy"), Err("The plan changed since it was reviewed; nothing was installed.".to_string()));
    assert!(f.applied().is_empty());
}

#[test]
fn the_fake_installs_exactly_the_reviewed_digest_and_records_it() {
    let f = FakeStoreFacets::default();
    f.set_review(Some(component_review("store-a", "d1", 2)));
    assert_eq!(f.components_apply(&component_review("store-a", "d1", 2), "amy"), Ok("Installed 2 part(s) from store-a.".to_string()));
    assert_eq!(f.applied(), vec!["d1".to_string()]);
}

#[test]
fn the_fake_records_every_call_by_name_with_its_arguments() {
    let f = FakeStoreFacets::default();
    let p = Role::User.template();
    let _ = f.tiles(&p, "amy");
    let _ = f.wasm_tiles_enabled();
    let _ = f.update_check_due(&CheckSettings::default());
    let _ = f.components_channel();
    assert_eq!(f.calls(), vec!["tiles(amy)", "wasm_tiles_enabled", "update_check_due", "components_channel"]);
}

#[test]
fn the_fake_wasm_switch_is_off_until_set() {
    let f = FakeStoreFacets::default();
    assert!(!f.wasm_tiles_enabled());
    f.set_wasm(true);
    assert!(f.wasm_tiles_enabled());
}

#[test]
fn the_fake_add_dev_tile_is_refused_for_a_user_without_settings_rights() {
    let f = FakeStoreFacets::default();
    let user = Role::User.template();
    assert_eq!(f.add_dev_tile(&user, "amy", Path::new("/home/pat/app")).unwrap_err(), "Only an administrator can add an unsigned dev app.");
    let admin = Role::Admin.template();
    assert_eq!(f.add_dev_tile(&admin, "amy", Path::new("/home/pat/app")).unwrap_err(), "no such app");
}

#[test]
fn the_fake_removes_no_dev_app_that_is_not_there() {
    let f = FakeStoreFacets::default();
    assert_eq!(f.remove_dev_tile("amy", "notes"), Err("notes is not one of your dev apps".to_string()));
}

#[test]
fn the_fake_preview_of_an_empty_launcher_has_no_app() {
    let f = FakeStoreFacets::default();
    assert_eq!(f.preview_tile("amy", Path::new("/home/pat/app")).unwrap_err(), "no such app");
}

#[test]
fn the_fake_update_check_clears_the_due_mark_and_returns_the_set_report() {
    let f = FakeStoreFacets::default();
    f.set_due(true);
    f.set_report(Some(Report { checked_at: 5, ..Default::default() }));
    let settings = CheckSettings::default();
    assert!(f.update_check_due(&settings));
    let got = f.update_check_run(&Role::Admin.template(), "amy", &settings, "1.0", "x86_64");
    assert_eq!(got.checked_at, 5);
    assert!(!f.update_check_due(&settings), "the check that ran clears the due mark");
}

#[test]
fn the_fake_update_check_without_a_report_answers_the_empty_report() {
    let f = FakeStoreFacets::default();
    let got = f.update_check_run(&Role::Admin.template(), "amy", &CheckSettings::default(), "1.0", "x86_64");
    assert_eq!(got, Report::default());
    assert_eq!(f.update_report(), None);
}

#[test]
fn the_fake_update_check_default_settings_are_the_daily_mode() {
    assert_eq!(CheckSettings::default().mode, Mode::Daily);
}

#[test]
fn the_fake_hands_back_the_stores_and_the_wizards_it_was_given() {
    let f = FakeStoreFacets::default();
    f.set_stores(vec![("store-a".into(), "192.0.2.1".into())]);
    f.set_wizards(vec![wizard("notes")]);
    assert_eq!(f.update_announce_stores(), vec![("store-a".to_string(), "192.0.2.1".to_string())]);
    assert_eq!(f.pending_wizards("amy"), vec![wizard("notes")]);
}

#[test]
fn a_wizard_line_compares_by_its_pending_entry_and_its_outline() {
    assert_eq!(wizard("notes"), wizard("notes"));
    assert_ne!(wizard("notes"), wizard("mail"));
}

#[test]
fn the_fake_keeps_the_check_lines_and_the_last_install_as_set() {
    let f = FakeStoreFacets::default();
    f.set_check_lines(vec!["Components from store-a: up to date.".into()]);
    assert_eq!(f.components_check_lines(), vec!["Components from store-a: up to date.".to_string()]);
    let last = ApplyResult { at: 9, outcome: Outcome::Refused, store: "store-a".into(), channel: "beta".into(), text: "t".into() };
    f.set_last_result(Some(last.clone()));
    assert_eq!(f.components_last_result(), Some(last));
}

#[test]
fn the_fake_private_store_status_is_the_one_set() {
    let f = FakeStoreFacets::default();
    assert_eq!(f.private_store_status("amy"), StatusInfo::default());
    let s = StatusInfo { instance: Some(("i1".into(), "192.0.2.1".into())), added: None, default_target: Some("mine".into()) };
    f.set_private_status(s.clone());
    assert_eq!(f.private_store_status("amy"), s);
}

#[test]
fn the_fake_permission_words_cover_only_tile_permissions() {
    let f = FakeStoreFacets::default();
    assert_eq!(f.permission_words("tile:storage", "amy"), Some("tile permission storage".to_string()));
    assert_eq!(f.permission_words("net:host", "amy"), None);
}

#[test]
fn the_fake_stick_stores_are_the_ones_set() {
    let f = FakeStoreFacets::default();
    assert!(f.stick_stores().is_empty());
    f.set_sticks(vec![PathBuf::from("/home/pat/stick/store")]);
    assert_eq!(f.stick_stores(), vec![PathBuf::from("/home/pat/stick/store")]);
}

#[test]
fn the_fake_writes_a_project_of_a_known_kind_and_refuses_any_other() {
    let f = FakeStoreFacets::default();
    assert_eq!(f.scaffold_project("skill", "demo", Path::new("/home/pat"), "demo"), Ok("wrote demo".to_string()));
    assert_eq!(f.scaffolded(), vec!["skill demo".to_string()]);
    assert_eq!(f.scaffold_project("app", "demo", Path::new("/home/pat"), "demo"), Err("unknown kind \"app\": skill, mcp, tile".to_string()));
    assert_eq!(f.scaffolded(), vec!["skill demo".to_string()], "a refused kind writes nothing");
}

#[test]
fn a_component_review_serialises_to_its_exact_json() {
    let r = ComponentReview { store: "store-a".into(), channel: "stable".into(), review: Review { text: "t".into(), digest: "d1".into(), restart_machine: false, restart_core: true, parts: 2, download: 10, bound: String::new() } };
    assert_eq!(
        serde_json::to_string(&r).unwrap(),
        r#"{"store":"store-a","channel":"stable","review":{"text":"t","digest":"d1","restart_machine":false,"restart_core":true,"parts":2,"download":10,"bound":""}}"#
    );
}

#[test]
fn a_component_review_reads_back_equal_to_what_was_written() {
    let r = component_review("store-a", "d1", 3);
    let back: ComponentReview = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
    assert_eq!(back, r);
}

#[test]
fn a_wizard_line_serialises_to_its_exact_json() {
    assert_eq!(
        serde_json::to_string(&wizard("notes")).unwrap(),
        r#"{"pending":{"app":"notes","wizard":"setup","title":"Set up","trigger":"install","from_version":null,"queued_at":7},"outline":"asks 1 question"}"#
    );
}

#[test]
fn a_wizard_line_without_a_from_version_reads_it_as_none() {
    let text = r#"{"pending":{"app":"notes","wizard":"setup","title":"Set up","trigger":"install","queued_at":7},"outline":""}"#;
    let w: WizardLine = serde_json::from_str(text).unwrap();
    assert_eq!(w.pending.from_version, None);
    assert_eq!(w.pending.queued_at, 7);
    assert_eq!(w.outline, "");
}

#[test]
fn a_store_line_serialises_to_its_exact_json() {
    let line = StoreLine { store: "store-a".into(), newer: 0, checked_at: 3, error: String::new() };
    assert_eq!(serde_json::to_string(&line).unwrap(), r#"{"store":"store-a","newer":0,"checked_at":3,"error":""}"#);
}
