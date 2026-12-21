//! The shell's side of STORE's Setup page on the SDK (row F-SDK-1083): the port over the same Setup engine as the usual screen, on the real services of a test folder
//! (the jobs run `/usr/bin/true`, as the old Setup tests do). The plan comes before any job, a guest changes nothing, a firmware pack asks for its licence, and what the
//! engine cannot do on the SDK page says so in words.

use iyakki_agent::facets_h::RealServices as _;
use iyakki_agent::quickinstall as aqi;
use iyakki_sec::policy::Role;
use iyakki_tile_api::store_qi::{Facts, Item, Launch, Presence};
use iyakki_tile_store::store::setup::Machine;
use iyakki_ui_sdk::setup::{SetupStep, SetupTone};
use iyakki_ui_sdk::store::StorePort as _;

use super::*;
use crate::apps::store_port::install_table;

fn cx(tag: &str, role: Role) -> AppCx {
    let mut cx = crate::apps::tests::cx_with_admin_store(tag);
    cx.session.role = role;
    cx.session.policy = role.template();
    if role != Role::Admin {
        cx.session.user = "alice".into();
    }
    cx
}

fn cx_guest(tag: &str) -> AppCx {
    cx(tag, Role::Guest)
}

fn cx_admin(tag: &str) -> AppCx {
    cx(tag, Role::Admin)
}

fn machine() -> Machine {
    install_table();
    Machine { model: "MacBookPro14,1".into(), gpus: 1, nvidia: true, ram_mb: 16_000, camera: true, fw: Item::ALL.into_iter().filter(|i| i.fw_def().is_some() || *i == Item::FwHardware).collect(), ..Default::default() }
}

fn facts(some: &[(Item, Presence)]) -> Facts {
    install_table();
    let mut f = Facts::default();
    for it in Item::ALL {
        f.presence.push((it, some.iter().find(|(x, _)| *x == it).map(|(_, p)| p.clone()).unwrap_or(Presence::Missing)));
    }
    f
}

fn driver(cx: &AppCx, some: &[(Item, Presence)]) -> SetupDriver {
    let mut d = SetupDriver::new();
    d.setup.set_machine(machine());
    d.setup.set_facts(facts(some));
    d.setup.launch = Some(Launch { exe: "/usr/bin/true".into(), data: cx.data_dir().join("qi") });
    d
}

fn audit_count(cx: &AppCx, word: &str) -> usize {
    cx.audit.recent(500).iter().filter(|l| l.contains(word)).count()
}

fn started(cx: &AppCx) -> Vec<Item> {
    aqi::install_jobs(&cx.services.real().jobs, &cx.session.user).iter().filter_map(aqi::item_of).map(crate::apps::store_port::item_to_mirror).collect()
}

#[test]
fn the_cards_say_what_the_usual_screen_says_by_section_with_one_button_each() {
    let cx = cx("ssdk-page", Role::Admin);
    let mut d = driver(&cx, &[(Item::Node, Presence::Installed("v22".into()))]);
    let page = d.page(&CxPort(&cx));
    assert!(page.admin && !page.checking && page.machine.contains("MacBookPro14,1") && page.machine.contains("16 GB"), "{page:?}");
    let ids: Vec<&str> = page.sections.iter().map(|s| s.id.as_str()).collect();
    assert!(ids.contains(&"get-started") && ids.contains(&"hardware"), "{ids:?}");
    let node = page.card("nodejs").expect("node");
    assert!(node.chip.starts_with("Installed") && node.tone == SetupTone::Good, "{node:?}");
    let k3s = page.card("k3s").expect("k3s");
    assert_eq!((k3s.chip.as_str(), k3s.button.as_str(), k3s.tone), ("Not installed", "Install", SetupTone::Plain));
    assert!(!k3s.about.is_empty() && k3s.size.contains("MB"), "{k3s:?}");
    assert!(page.card_count() > 15, "the machine's cards: {}", page.card_count());
    assert!(page.card("fw-realtek-net").is_some(), "the firmware pack of this machine is a card");
}

#[test]
fn an_install_button_gives_the_plan_first_and_only_the_yes_starts_the_jobs_that_were_shown() {
    let cx = cx("ssdk-plan", Role::Admin);
    let mut d = driver(&cx, &[]);
    let port = CxPort(&cx);
    let SetupStep::Plan(plan) = d.press(&port, "elasticsearch").unwrap() else { panic!("a plan first") };
    assert_eq!(plan.title, "Install Elasticsearch?");
    let all = plan.lines.join("|");
    assert!(all.contains("1. k3s") && all.contains("2. Elasticsearch") && all.contains("Total download"), "{all}");
    assert!(started(&cx).is_empty(), "reading the plan starts nothing");
    let said = d.confirm_plan(&port).unwrap();
    assert!(said.contains("Started 2 install step"), "{said}");
    let items = started(&cx);
    assert!(items.contains(&Item::K3s) && items.contains(&Item::Elasticsearch), "{items:?}");
    assert!(d.confirm_plan(&port).unwrap_err().contains("no plan"), "a plan is used once");
    assert!(audit_count(&cx, "quickinstall.start") >= 1, "the start is audited");
}

#[test]
fn cancelling_leaves_no_job_and_a_late_yes_starts_nothing() {
    let cx = cx("ssdk-cancel", Role::Admin);
    let mut d = driver(&cx, &[]);
    let port = CxPort(&cx);
    d.press(&port, "k3s").unwrap();
    d.cancel_plan();
    assert!(d.confirm_plan(&port).is_err() && started(&cx).is_empty());
}

#[test]
fn a_guest_gets_the_page_and_every_change_is_refused_with_the_role_in_the_sentence() {
    let cx = cx("ssdk-guest", Role::Guest);
    let mut d = driver(&cx, &[]);
    let port = CxPort(&cx);
    assert!(!d.page(&port).admin);
    for r in [d.press(&port, "k3s").map(|_| ()), d.plan_recommended(&port).map(|_| ()), d.plan_section(&port, "get-started").map(|_| ()), d.confirm_plan(&port).map(|_| ()), d.k3s(&port, true).map(|_| ()), d.accept_licence(&port, "fw-realtek-net", "").map(|_| ())] {
        let e = r.unwrap_err();
        assert!(e.contains("Only an administrator") && e.to_lowercase().contains("guest"), "{e}");
    }
    assert!(d.restart(&port).unwrap_err().contains("Only an administrator"));
    assert!(started(&cx).is_empty());
}

#[test]
fn a_section_plan_and_the_recommended_plan_list_what_is_missing_and_say_so_when_nothing_is() {
    let cx = cx("ssdk-section", Role::Admin);
    let mut d = driver(&cx, &[]);
    let port = CxPort(&cx);
    let p = d.plan_section(&port, "get-started").unwrap();
    assert!(p.title.contains("Get started") && p.lines.iter().any(|l| l.contains("k3s")), "{p:?}");
    d.cancel_plan();
    assert!(d.plan_section(&port, "nope").unwrap_err().contains("no section"));
    let done: Vec<(Item, Presence)> = Item::ALL.into_iter().map(|i| (i, Presence::Installed("v1".into()))).collect();
    let mut all_there = driver(&cx, &done);
    assert!(all_there.plan_section(&port, "get-started").unwrap_err().contains("Nothing in Get started"));
    assert!(all_there.plan_recommended(&port).unwrap_err().contains("Nothing is recommended"));
}

#[test]
fn a_firmware_pack_asks_for_the_vendors_licence_and_a_folder_must_be_a_full_path_and_nothing_starts_before() {
    let cx = cx("ssdk-fw", Role::Admin);
    let mut d = driver(&cx, &[]);
    let port = CxPort(&cx);
    let SetupStep::Licence(l) = d.press(&port, "fw-realtek-net").unwrap() else { panic!("the licence first") };
    assert_eq!(l.id, "fw-realtek-net");
    assert!(!l.vendor.is_empty() && !l.licence.is_empty() && !l.without.is_empty() && l.folder_ok, "{l:?}");
    assert!(started(&cx).is_empty(), "asking starts nothing");
    assert!(d.accept_licence(&port, "fw-realtek-net", "usb/firmware").unwrap_err().contains("full path"));
    assert!(d.accept_licence(&port, "nodejs", "").unwrap_err().contains("not a firmware pack"));
    assert!(d.accept_licence(&port, "nope", "").unwrap_err().contains("no setup item"));
    assert!(audit_count(&cx, "firmware.accept") == 0 && started(&cx).is_empty());
}

/// The Raspberry Pi 5 card on the SDK page, which is also what the chat tools `storeapp_setup_press` and `storeapp_setup_licence` drive (F-SDK-7510):
/// pressing shows both licence texts and starts nothing; the person's accept records it in the audit log and starts the job; never before.
#[test]
fn the_raspberry_pi_5_firmware_card_asks_for_both_licence_texts_first_and_starts_only_after_the_accept() {
    let cx = cx("ssdk-fwrpi5", Role::Admin);
    let mut d = driver(&cx, &[]);
    let port = CxPort(&cx);
    assert!(d.page(&port).card("fw-rpi5").is_some(), "the card is on a machine whose hardware facts offer it");
    let SetupStep::Licence(l) = d.press(&port, "fw-rpi5").unwrap() else { panic!("the licence first") };
    assert_eq!(l.id, "fw-rpi5");
    assert!(l.title.contains("Raspberry Pi 5") && l.licence.contains("Cypress") && l.licence.contains("Not yet read by a person") && l.folder_ok, "{l:?}");
    assert!(started(&cx).is_empty() && audit_count(&cx, "firmware.accept") == 0, "asking starts and records nothing");
    d.accept_licence(&port, "fw-rpi5", "").unwrap();
    assert_eq!(started(&cx), vec![Item::FwRpi5], "the accept starts the one job");
    assert_eq!(audit_count(&cx, "firmware.accept"), 1);
}

#[test]
fn the_hardware_firmware_card_asks_for_its_licences_too() {
    let cx = cx("ssdk-fwhw", Role::Admin);
    let mut d = driver(&cx, &[]);
    let SetupStep::Licence(l) = d.press(&CxPort(&cx), "fw-hardware").unwrap() else { panic!("the licence first") };
    assert_eq!(l.id, "fw-hardware");
    assert!(started(&cx).is_empty());
}

#[test]
fn an_unknown_item_is_named_and_the_full_web_engine_shows_its_package_card_that_is_read_on_a_thread() {
    let cx = cx("ssdk-nothere", Role::Admin);
    let mut d = driver(&cx, &[]);
    let port = CxPort(&cx);
    assert!(d.press(&port, "no-such").unwrap_err().contains("no setup item called"));
    let page = d.page(&port);
    assert!(!page.card("browser-package").expect("the card is listed").blocked);
    let SetupStep::Plan(first) = d.press(&port, "browser-package").unwrap() else { panic!("a plan first") };
    assert_eq!(first.review[0], "Reading the version and size from your store...");
    assert!(first.review.iter().any(|l| l.contains("separate program")), "{first:?}");
    assert!(started(&cx).is_empty(), "reading the card starts nothing");
    // the thread answers (the store is not reachable here, and the plan says so and can still be confirmed)
    let mut now = first.clone();
    iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || {
        now = d.plan_now(&port).expect("the plan is still there");
        now.review[0] != first.review[0]
    });
    assert_ne!(now.review[0], first.review[0], "the line was replaced: {now:?}");
    assert!(started(&cx).is_empty());
    d.cancel_plan();
    assert!(d.plan_now(&port).is_none());
}

#[test]
fn hardware_and_services_are_read_from_the_machine_and_the_supervisor() {
    let cx = cx("ssdk-hw", Role::Admin);
    let mut d = driver(&cx, &[]);
    let port = CxPort(&cx);
    let h = d.hardware(&port);
    assert_eq!((h.machine.as_str(), h.ram_mb), ("MacBookPro14,1", 16_000));
    assert!(h.graphics.iter().any(|l| l.contains("1 graphics card")) && h.graphics.iter().any(|l| l.contains("NVIDIA")), "{h:?}");
    assert!(!h.camera.is_empty(), "the MacBook's camera is named: {h:?}");
    assert!(h.firmware.iter().any(|l| l.contains("Not installed") || l.contains("not installed") || l.contains("Read")), "{h:?}");
    let s = d.services(&port);
    assert_eq!((s.k3s.as_str(), s.k3s_installed, s.k3s_running, s.can_change), ("Not installed", false, false, false), "{s:?}");
    assert!(d.k3s(&port, true).unwrap_err().contains("not installed"));
}

#[test]
fn the_restart_is_audited_and_goes_to_the_host_once_and_a_camera_download_that_is_not_there_is_said() {
    let cx = cx("ssdk-restart", Role::Admin);
    let mut d = driver(&cx, &[]);
    let port = CxPort(&cx);
    assert_eq!(d.restart(&port).unwrap(), "Restarting…");
    assert_eq!(audit_count(&cx, "power.reboot"), 1);
    assert!(d.delete_camera_download(&port).unwrap_err().contains("no camera firmware download"));
}

#[test]
fn a_removal_is_reviewed_first_keeps_the_data_waits_for_what_needs_the_item_and_removes_only_what_was_read() {
    let cx = cx("ssdk-remove", Role::Admin);
    let mut d = driver(&cx, &[(Item::Elasticsearch, Presence::Installed(String::new())), (Item::K3s, Presence::Installed(String::new())), (Item::Lemonade, Presence::Installed(String::new()))]);
    let port = CxPort(&cx);
    aqi::mark_done(cx.data_dir(), crate::apps::store_port::item_from_mirror(Item::Elasticsearch), "up").unwrap();
    assert!(d.page(&port).card("elasticsearch").unwrap().can_remove);
    assert!(d.remove(&port, "elasticsearch", false, false).unwrap_err().contains("Read what removing it does first"), "no removal without a review");
    let r = d.plan_remove(&port, "elasticsearch").unwrap();
    assert_eq!(r.title, "Elasticsearch");
    assert!(r.goes.iter().any(|g| g.contains("elasticsearch")) && !r.stays.is_empty() && !r.data.is_empty() && !r.frees.is_empty(), "{r:?}");
    assert!(audit_count(&cx, "quickinstall.uninstall") == 0, "reading the review removes nothing");
    // another item's review is not this one's yes
    assert!(d.remove(&port, "k3s", false, false).is_err());
    let said = d.remove(&port, "elasticsearch", false, false).unwrap();
    assert!(said.contains("Elasticsearch removed") && said.contains("kept"), "{said}");
    assert_eq!(audit_count(&cx, "quickinstall.uninstall"), 1);
    assert!(aqi::marked(cx.data_dir(), crate::apps::store_port::item_from_mirror(Item::Elasticsearch)).is_none());
    // k3s has dependants: the review lists them and the removal waits for the person's word
    // (the removal made the engine read what is installed again: give it the facts of this machine afresh)
    d.setup.set_facts(facts(&[(Item::K3s, Presence::Installed(String::new())), (Item::Lemonade, Presence::Installed(String::new()))]));
    let r = d.plan_remove(&port, "k3s").unwrap();
    assert!(r.needed_by.iter().any(|t| t.contains("Lemonade")), "{r:?}");
    assert!(d.remove(&port, "k3s", false, false).unwrap_err().contains("Lemonade need it"));
    assert_eq!(audit_count(&cx, "quickinstall.uninstall"), 1, "the refused removal changed nothing");
}

#[test]
fn a_guest_and_a_missing_item_get_no_removal_review() {
    let cx = cx("ssdk-remove-guest", Role::Guest);
    let mut d = driver(&cx, &[(Item::Elasticsearch, Presence::Installed(String::new()))]);
    let port = CxPort(&cx);
    assert!(!d.page(&port).card("elasticsearch").unwrap().can_remove);
    assert!(d.plan_remove(&port, "elasticsearch").unwrap_err().contains("Only an administrator"));
    assert!(d.remove(&port, "elasticsearch", false, false).unwrap_err().contains("Only an administrator"));
    let cx = cx_admin("ssdk-remove-none");
    let mut d = driver(&cx, &[]);
    assert!(d.plan_remove(&CxPort(&cx), "elasticsearch").unwrap_err().contains("not something IYAKKI can remove"));
    assert!(d.plan_remove(&CxPort(&cx), "nope").unwrap_err().contains("no setup item"));
}

#[test]
fn show_all_ai_tools_is_an_administrators_audited_switch_and_the_page_says_when_it_is_on() {
    let cx = cx("ssdk-allai", Role::Admin);
    let mut d = driver(&cx, &[]);
    let port = CxPort(&cx);
    assert!(!d.page(&port).show_all_ai);
    assert!(d.set_show_all_ai(&port, false).unwrap_err().contains("Cloud mode"));
    assert_eq!(audit_count(&cx, "settings.show_all_ai"), 0);
    let said = d.set_show_all_ai(&port, true).unwrap();
    assert!(said.contains("Show all AI tools: on"), "{said}");
    assert!(d.page(&port).show_all_ai && audit_count(&cx, "settings.show_all_ai") == 1);
    let g = cx_guest("ssdk-allai-guest");
    let mut gd = driver(&g, &[]);
    assert!(gd.set_show_all_ai(&CxPort(&g), true).unwrap_err().contains("Only an administrator"));
    assert_eq!(audit_count(&g, "settings.show_all_ai"), 0);
}

#[test]
fn a_host_ollama_can_be_moved_into_the_cluster_after_its_review_and_the_choice_is_recorded() {
    let cx = cx("ssdk-ollama", Role::Admin);
    let mut d = driver(&cx, &[(Item::Ollama, Presence::Installed("Ollama runs on this machine's host".into())), (Item::K3s, Presence::Installed(String::new()))]);
    d.setup.ollama_host = Some(iyakki_tile_api::store_qi::ollama_cluster::HostInfo { models_dir: "/data/ollama/models".into(), models_bytes: 2_000_000_000, free_bytes: Some(200_000_000_000) });
    let port = CxPort(&cx);
    let page = d.page(&port);
    let ids: Vec<&str> = page.card("ollama").unwrap().extras.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["ollama-move", "ollama-fresh"], "{page:?}");
    let SetupStep::Plan(p) = d.act(&port, "ollama", "ollama-move").unwrap() else { panic!("a review first") };
    assert!(p.title.contains("Move Ollama into the cluster") && !p.review.is_empty(), "{p:?}");
    assert!(started(&cx).is_empty() && audit_count(&cx, "quickinstall.ollama") == 0, "reading the review changes nothing");
    d.confirm_plan(&port).unwrap();
    assert!(started(&cx).contains(&Item::Ollama));
    assert_eq!(audit_count(&cx, "quickinstall.ollama"), 1);
    assert!(d.act(&port, "ollama", "nope").unwrap_err().contains("has no button"));
}

#[test]
fn the_voice_pack_is_taken_away_only_after_its_question_and_a_guest_gets_no_extra_buttons() {
    let cx = cx("ssdk-voice", Role::Admin);
    let mut d = driver(&cx, &[(Item::VoicePack, Presence::Installed(String::new())), (Item::K3s, Presence::Installed(String::new())), (Item::Lemonade, Presence::Installed(String::new()))]);
    let port = CxPort(&cx);
    assert_eq!(d.page(&port).card("voice-pack").unwrap().extras.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["voicepack-remove"]);
    let SetupStep::Plan(p) = d.act(&port, "voice-pack", "voicepack-remove").unwrap() else { panic!("a question first") };
    assert!(p.title.contains("Remove the voice pack") && p.lines.len() == 2);
    assert_eq!(audit_count(&cx, "quickinstall.voicepack.remove"), 0);
    d.cancel_plan();
    assert!(d.confirm_plan(&port).is_err() && audit_count(&cx, "quickinstall.voicepack.remove") == 0);
    d.act(&port, "voice-pack", "voicepack-remove").unwrap();
    d.setup.lemonade_delete = Some(std::sync::Arc::new(|_| Ok(())));
    let _ = d.confirm_plan(&port);
    assert_eq!(audit_count(&cx, "quickinstall.voicepack.remove"), 1, "the yes reached the engine");
    let g = cx_guest("ssdk-voice-guest");
    let mut gd = driver(&g, &[(Item::VoicePack, Presence::Installed(String::new()))]);
    assert!(gd.page(&CxPort(&g)).card("voice-pack").unwrap().extras.is_empty());
    assert!(gd.act(&CxPort(&g), "voice-pack", "voicepack-remove").unwrap_err().contains("Only an administrator"));
}

#[test]
fn the_toolkit_self_test_and_upgrade_are_refused_in_words_when_the_record_says_nothing_applies() {
    let cx = cx("ssdk-datasci", Role::Admin);
    let mut d = driver(&cx, &[(Item::DataScience, Presence::Installed(String::new()))]);
    let port = CxPort(&cx);
    let page = d.page(&port);
    assert!(page.card("datasci").unwrap().extras.is_empty(), "no record of a toolkit that works: no buttons");
    assert!(d.act(&port, "datasci", "datasci-upgrade").unwrap_err().contains("has no button"));
    assert!(d.act(&port, "datasci", "datasci-verify").unwrap_err().contains("has no button"));
    assert_eq!(audit_count(&cx, "quickinstall.datasci.verify"), 0);
}

#[test]
fn the_details_of_a_card_are_the_usual_popups_facts_and_read_nothing_but_the_machine() {
    let cx = cx("ssdk-details", Role::Admin);
    let mut d = driver(&cx, &[(Item::K3s, Presence::Installed("k3s v1".into()))]);
    let port = CxPort(&cx);
    let k = d.details(&port, "elasticsearch").unwrap();
    assert_eq!(k.title, "Elasticsearch");
    let row = |l: &str| k.rows.iter().find(|r| r.0 == l).map(|r| r.1.clone());
    assert!(row("Size and time").is_some_and(|t| t.contains("MB")) && row("Licence").is_some() && row("Where it goes").is_some(), "{k:?}");
    assert_eq!(row("Same as typing").as_deref(), Some("iyakki quick-install elasticsearch"));
    assert!(row("Needs").is_some_and(|t| t.contains("k3s")), "{k:?}");
    assert!(row("On this machine").is_some_and(|t| t.contains("not installed")));
    let n = d.details(&port, "k3s").unwrap();
    assert!(n.rows.iter().any(|r| r.0 == "Needed by"), "what needs k3s is named: {n:?}");
    assert!(d.details(&port, "nope").unwrap_err().contains("no setup item"));
    assert!(started(&cx).is_empty() && audit_count(&cx, "quickinstall") == 0);
}

#[test]
fn the_hardware_firmware_licence_offers_the_nvidia_option_and_a_route_that_has_no_files_is_refused_in_words() {
    let cx = cx("ssdk-fwroutes", Role::Admin);
    let mut d = driver(&cx, &[]);
    let port = CxPort(&cx);
    let SetupStep::Licence(l) = d.press(&port, "fw-hardware").unwrap() else { panic!("the licence first") };
    assert_eq!(l.option.as_ref().map(|o| o.id.as_str()), Some("nvidia"), "{l:?}");
    assert!(l.routes.is_empty(), "no files were received and no cable is there: {l:?}");
    assert!(d.accept_licence_with(&port, "fw-hardware", "received", "", false).unwrap_err().contains("No files have been received"));
    assert!(d.accept_licence_with(&port, "fw-hardware", "link", "", false).unwrap_err().contains("No cable"));
    assert!(d.accept_licence_with(&port, "fw-hardware", "folder", "", false).unwrap_err().contains("Choose the folder"));
    assert!(d.accept_licence_with(&port, "fw-realtek-net", "received", "", false).unwrap_err().contains("cannot take the files"));
    assert!(started(&cx).is_empty() && audit_count(&cx, "firmware.accept") == 0, "a refused route starts nothing and records no acceptance");
}

#[test]
fn the_extra_firmware_is_removed_only_after_its_question_and_a_success_is_audited() {
    let cx = cx("ssdk-hwremove", Role::Admin);
    let mut d = driver(&cx, &[(Item::FwHardware, Presence::Installed(String::new()))]);
    let port = CxPort(&cx);
    let page = d.page(&port);
    assert_eq!(page.card("fw-hardware").unwrap().extras.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["hw-remove"]);
    let SetupStep::Plan(p) = d.act(&port, "fw-hardware", "hw-remove").unwrap() else { panic!("a question first") };
    assert!(p.title.contains("Remove the extra firmware") && p.review[0].contains("restart"));
    d.cancel_plan();
    assert!(d.confirm_plan(&port).is_err() && audit_count(&cx, "firmware.remove") == 0);
    d.act(&port, "fw-hardware", "hw-remove").unwrap();
    let r = d.confirm_plan(&port);
    assert_eq!(r.is_ok(), audit_count(&cx, "firmware.remove") == 1, "a removal that went through is audited, one that did not says why: {r:?}");
}

#[test]
fn the_details_of_a_card_that_deploys_to_a_cluster_say_so_and_the_cluster_page_is_the_shells() {
    let cx = cx("ssdk-cluster", Role::Admin);
    let mut d = driver(&cx, &[]);
    let port = CxPort(&cx);
    assert!(d.details(&port, "elasticsearch").unwrap().deploys_to);
    assert!(!d.details(&port, "nodejs").unwrap().deploys_to);
    let mut p = crate::apps::setup_sdk::CoreSetupPort::new(&cx);
    assert_eq!(iyakki_ui_sdk::setup::SetupPort::manage_clusters(&mut p).map(|r| r.0), Some("settings".to_string()));
}

#[test]
fn the_store_port_hands_the_app_a_setup_and_the_app_over_it_has_the_setup_page() {
    let cx = cx("ssdk-app", Role::Admin);
    let mut p = crate::apps::store_sdk::CoreStorePort::new(&cx);
    assert!(p.setup().is_some());
    let app = iyakki_app_store::StoreApp::new(Box::new(crate::apps::store_sdk::CoreStorePort::new(&cx)));
    assert!(app.has_setup());
}

#[test]
fn the_clusters_are_the_usual_switchers_rows_and_a_switch_is_an_administrators_and_audited() {
    let cx = cx_admin("ssdk-switch");
    let mut d = driver(&cx, &[]);
    let port = CxPort(&cx);
    assert!(d.clusters(&port).is_empty(), "one cluster is nothing to choose");
    let dir = cx.data_dir().to_path_buf();
    let user = cx.session.user.clone();
    let mut r = iyakki_agent::clusters::Registry::load(&dir, &user);
    r.add_remote("gpu-box", iyakki_shared::clusters::Kind::Remote, "/fake/gpu.yaml", "gpu", "").unwrap();
    r.save(&dir, &user).unwrap();
    let list = d.clusters(&port);
    assert_eq!(list.len(), 2, "{list:?}");
    assert!(list.iter().any(|c| c.active && c.kind == "local") && list.iter().any(|c| !c.active && c.name == "gpu-box" && c.kind == "remote"));
    let id = list.iter().find(|c| c.name == "gpu-box").unwrap().id.clone();
    assert_eq!(audit_count(&cx, "cluster.switch"), 0);
    let said = d.use_cluster(&port, &id).unwrap();
    assert!(said.contains("gpu-box"), "{said}");
    assert_eq!(audit_count(&cx, "cluster.switch"), 1);
    assert!(d.clusters(&port).iter().any(|c| c.active && c.name == "gpu-box"));
    assert!(d.use_cluster(&port, &id).unwrap_err().contains("already go"));
    assert!(d.use_cluster(&port, "no-such").is_err());
    assert_eq!(audit_count(&cx, "cluster.switch"), 1, "a refused switch leaves no line");
}

/// F-SDK-3405: parity of every card of the SDK page with the usual Setup tab, state by state. Both read one engine, so the words must be the same words: the
/// status line (the usual tile's `status_text`), the one main button (the first of the popup's buttons), and the colour of the state (as the SDK's tone). The usual
/// tab is the reference; a card that differs is a bug of the SDK page. To remove: delete this test (the SDK page stays as it is).
#[test]
fn every_card_of_the_sdk_page_says_what_the_usual_setup_tab_says_in_every_state_of_an_item() {
    use iyakki_tile_store::store::setup::view::status_text;
    use iyakki_tile_store::store::setup::{state_color, CardState};
    let cx = cx_admin("ssdk-parity");
    let everything = |p: fn() -> Presence| -> Vec<(Item, Presence)> {
        install_table();
        Item::ALL.into_iter().map(|i| (i, p())).collect()
    };
    // the states an item can be in: not there, installed (with a version), installed but not answering, found elsewhere, installed and unhealthy, failed
    let cases: Vec<(&str, Facts)> = {
        let mk = |p: fn() -> Presence| facts(&everything(p));
        let mut sick = mk(|| Presence::Installed("v1.2".into()));
        sick.unhealthy = Item::ALL.into_iter().map(|i| (i, "it cannot start here".to_string())).collect();
        let mut failed = mk(|| Presence::Missing);
        failed.failures = Item::ALL.into_iter().map(|i| (i, "the download failed".to_string())).collect();
        vec![
            ("missing", mk(|| Presence::Missing)),
            ("installed", mk(|| Presence::Installed("v1.2".into()))),
            ("earlier", mk(|| Presence::Earlier("e".into()))),
            ("elsewhere", mk(|| Presence::Elsewhere("x".into()))),
            ("unhealthy", sick),
            ("failed", failed),
        ]
    };
    let port = CxPort(&cx);
    let mut seen = std::collections::BTreeSet::new();
    for (name, f) in cases {
        let mut d = driver(&cx, &[]);
        d.setup.set_facts(f);
        let page = d.page(&port);
        assert!(page.card_count() > 15, "{name}: the machine's cards");
        for sec in &page.sections {
            for card in &sec.cards {
                let item = Item::ALL.into_iter().find(|i| i.id() == card.id).expect("a card of an item");
                let old = d.setup.card(item);
                seen.insert(format!("{:?}", std::mem::discriminant(&old.state)));
                // the status line the usual tile shows
                let (usual, _) = status_text(&old);
                let sdk = if !card.update.is_empty() && matches!(old.state, CardState::Installed) {
                    format!("Update to {}", card.update)
                } else if matches!(old.state, CardState::Installed) && !card.version.is_empty() {
                    format!("{} · {}", card.chip, card.version)
                } else {
                    card.chip.clone()
                };
                assert_eq!(sdk, usual, "{name}: the status of {}", card.id);
                // the one main button: the popup's first button, and a card with nothing to press has none here
                let (main, pressable) = d.setup.popup_button_list(item).into_iter().next().expect("a popup has a main button");
                if card.button.is_empty() {
                    assert!(!pressable, "{name}: {} has no button here but the usual popup offers {main}", card.id);
                } else if !pressable {
                    // a disabled one is for a role or a block: the SDK card says it cannot be pressed
                    assert!(card.blocked || main == card.button, "{name}: {}: {main} vs {}", card.id, card.button);
                } else {
                    assert_eq!(card.button, main, "{name}: the button of {}", card.id);
                }
                // the colour of the state
                let want = match card.tone {
                    SetupTone::Good => state_color(&CardState::Installed),
                    SetupTone::Warn => state_color(&CardState::Earlier),
                    SetupTone::Bad => state_color(&CardState::Failed),
                    SetupTone::Busy => state_color(&CardState::Installing(None)),
                    SetupTone::Plain => state_color(&CardState::Missing),
                };
                // KNOWN, deliberate difference: the usual tab paints "installed, cannot run here" red; the SDK page keeps it amber (Warn) because its Show chip
                // counts amber and green cards as "installed" and a red one would drop out of that list. Found by this test, 2026-12-02.
                let known = matches!(old.state, CardState::NotRunnable(_)) && card.tone == SetupTone::Warn;
                if !known {
                    assert_eq!(state_color(&old.state), want, "{name}: the colour of {} ({:?})", card.id, card.tone);
                }
            }
        }
    }
    assert!(seen.len() >= 5, "the cases reached the states: {seen:?}");
}

#[test]
fn a_guest_gets_no_cluster_list_and_cannot_switch() {
    let cx = cx_guest("ssdk-switch-guest");
    let mut d = driver(&cx, &[]);
    let port = CxPort(&cx);
    assert!(d.clusters(&port).is_empty());
    assert!(d.use_cluster(&port, "local").unwrap_err().contains("Only an administrator"));
    assert_eq!(audit_count(&cx, "cluster.switch"), 0);
}

/// KI-9169 on the SDK page: after the yes on "Upgrade X?" the card no longer offers the upgrade (it said "Upgrade to ..." for good on the Pi 5), and a second
/// press starts no second upgrade job.
#[test]
fn a_confirmed_upgrade_is_spent_on_the_card_and_a_second_press_starts_no_second_job() {
    let cx = cx("ssdk-upgrade-once", Role::Admin);
    let mut d = driver(&cx, &[(Item::DuckDb, Presence::Installed("v1.1.0".into()))]);
    let port = CxPort(&cx);
    d.setup.latest = vec![(Item::DuckDb, iyakki_tile_api::store_qi::Latest::Newer("v1.2.0".into()))];
    let page = d.page(&port);
    assert_eq!(page.card("duckdb").map(|c| c.button.clone()).as_deref(), Some("Upgrade to 1.2.0"));
    let SetupStep::Plan(plan) = d.press(&port, "duckdb").unwrap() else { panic!("a plan first") };
    assert_eq!(plan.title, "Upgrade DuckDB?");
    d.confirm_plan(&port).unwrap();
    let upgrades = |cx: &AppCx| aqi::install_jobs(&cx.services.real().jobs, &cx.session.user).iter().filter(|j| j.label.starts_with("Upgrade DuckDB")).count();
    assert_eq!(upgrades(&cx), 1);
    let page = d.page(&port);
    assert_ne!(page.card("duckdb").map(|c| c.button.clone()).as_deref(), Some("Upgrade to 1.2.0"), "the offer is spent");
    let _ = d.press(&port, "duckdb");
    let _ = d.confirm_plan(&port);
    assert_eq!(upgrades(&cx), 1, "no second upgrade job");
}

/// KI-9168 on the SDK page: a parked item (GitHub Copilot on a musl ARM image) says why in its chip and has no Retry button.
#[test]
fn a_parked_item_says_it_cannot_run_on_this_build_and_has_no_retry() {
    let cx = cx("ssdk-parked", Role::Admin);
    let mut d = driver(&cx, &[]);
    d.setup.failed = vec![Item::Copilot];
    let port = CxPort(&cx);
    d.setup.parked = vec![Item::Copilot];
    let page = d.page(&port);
    let c = page.card("github-copilot").expect("copilot");
    assert_eq!(c.chip, "Cannot run on this system build yet", "{c:?}");
    assert!(c.button.is_empty() || c.button != "Retry", "{c:?}");
}

/// A profile of a small machine read from a made-up /proc and /sys (no graphics card: the model servers are hidden, or "not recommended" with Show all AI tools).
fn small_profile(tag: &str) -> iyakki_agent::aiprofile::AiProfile {
    profile_with(tag, None)
}

/// The same with one graphics card on the PCI bus: (vendor, device), a 2 GB NVIDIA card ("0x10de", "0x1c81").
fn profile_with(tag: &str, card: Option<(&str, &str)>) -> iyakki_agent::aiprofile::AiProfile {
    let r = std::env::temp_dir().join(format!("iyakki-ssdk-ai-{}-{:?}-{tag}", std::process::id(), std::thread::current().id()));
    let _ = std::fs::remove_dir_all(&r);
    std::fs::create_dir_all(r.join("proc")).unwrap();
    std::fs::create_dir_all(r.join("sys/class/dmi/id")).unwrap();
    std::fs::write(r.join("proc/meminfo"), format!("MemTotal: {} kB\n", 8u64 * 1024 * 1024)).unwrap();
    std::fs::write(r.join("sys/class/dmi/id/product_name"), "PC").unwrap();
    if let Some((v, d)) = card {
        let c = r.join("sys/bus/pci/devices/0000:01:00.0");
        std::fs::create_dir_all(&c).unwrap();
        for (f, t) in [("class", "0x030000"), ("vendor", v), ("device", d)] {
            std::fs::write(c.join(f), t).unwrap();
        }
    }
    let p = iyakki_agent::aiprofile::detect(&r);
    let _ = std::fs::remove_dir_all(&r);
    p
}

// KI-12508 (seen on the HP Pavilion: Show all AI tools on, the cards listed but none said "Not recommended"): on the SDK page the driver's own cards carry the mark and the reason.
#[test]
fn with_show_all_ai_tools_on_the_cards_the_hardware_does_not_suit_carry_the_not_recommended_mark() {
    let cx = cx("ssdk-notrec", Role::Admin);
    let mut d = driver(&cx, &[]);
    let mut m = machine();
    m.ai = Some(std::sync::Arc::new(crate::apps::store_port::AgentAi(std::sync::Arc::new(small_profile("a")))) as std::sync::Arc<dyn iyakki_tile_store::ai::AiProfilePort>);
    m.show_all_ai = true;
    d.setup.set_machine(m);
    let page = d.page(&CxPort(&cx));
    let ollama = page.sections.iter().flat_map(|s| s.cards.iter()).find(|c| c.id == "ollama").expect("Show all AI tools lists Ollama");
    assert!(ollama.not_recommended.contains("GPU"), "the card says why: {ollama:?}");
    // with the switch off the card is not listed at all
    let mut off = driver(&cx, &[]);
    let mut m2 = machine();
    m2.ai = Some(std::sync::Arc::new(crate::apps::store_port::AgentAi(std::sync::Arc::new(small_profile("b")))) as std::sync::Arc<dyn iyakki_tile_store::ai::AiProfilePort>);
    off.setup.set_machine(m2);
    let page = off.page(&CxPort(&cx));
    assert!(page.sections.iter().flat_map(|s| s.cards.iter()).all(|c| c.id != "ollama"), "hidden when the switch is off");
}

// KI-12508: the same with a small card (2 GB; the HP Pavilion 16 has a 4 GB one) there but too small: every hidden tool is listed with the mark and the name of the card in the reason.
#[test]
fn a_small_graphics_card_marks_the_model_servers_and_the_gpu_runtimes_not_recommended_with_the_card_named() {
    let cx = cx("ssdk-notrec-gpu", Role::Admin);
    let mut d = driver(&cx, &[]);
    let mut m = machine();
    m.ai = Some(std::sync::Arc::new(crate::apps::store_port::AgentAi(std::sync::Arc::new(profile_with("c", Some(("0x10de", "0x1c81")))))) as std::sync::Arc<dyn iyakki_tile_store::ai::AiProfilePort>);
    m.show_all_ai = true;
    d.setup.set_machine(m);
    eprintln!("DEBUG vis={:?} hidden={:?} line={:?}", d.setup.machine.ai_vis(Item::Ollama), d.setup.machine.ai.as_ref().map(|a| a.hidden_items()), d.setup.machine.ai_line());
    let page = d.page(&CxPort(&cx));
    eprintln!("DEBUG after page vis={:?} show_all={}", d.setup.machine.ai_vis(Item::Ollama), d.setup.machine.show_all_ai);
    for id in ["ollama", "gpu-vulkan", "gpu-nvidia"] {
        let c = page.sections.iter().flat_map(|s| s.cards.iter()).find(|c| c.id == id).unwrap_or_else(|| panic!("Show all AI tools lists {id}"));
        assert!(c.not_recommended.contains("under 6 GB"), "{id} says why: {c:?}");
    }
}

// KI-47007: two items, two jobs. A finished job of item A must make A read from its own record even while the job of item B still runs.
#[cfg(unix)]
/// The long add-on build of the stub installer: it stays while its own script exists (the test's folder) and the test process lives, so no
/// fixed time can run out on a slow machine and nothing is left behind.
#[cfg(unix)]
const STAY: &str = "until [ ! -e \"$0\" ] || ! kill -0 $PPID 2>/dev/null; do sleep 0.05; done";

#[cfg(unix)]
fn two_jobs_rig(tag: &str) -> (AppCx, SetupDriver, std::path::PathBuf) {
    use std::os::unix::fs::PermissionsExt;
    let cx = cx(tag, Role::Admin);
    let script = cx.data_dir().join("fake-installer.sh");
    std::fs::create_dir_all(cx.data_dir()).unwrap();
    // `exe quick-install ITEM --data D`: Elasticsearch finishes at once, ClickHouse keeps running (the long add-on build of the report)
    std::fs::write(&script, format!("#!/bin/sh\ncase \"$2\" in clickhouse) {STAY};; *) exit 0;; esac\n")).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut d = driver(&cx, &[]);
    d.setup.launch = Some(Launch { exe: script.clone(), data: cx.data_dir().join("qi") });
    (cx, d, script)
}

#[cfg(unix)]
fn start_and_wait_for_a(cx: &AppCx, script: &std::path::Path) {
    let jobs = &cx.services.real().jobs;
    let l = iyakki_shared::quickinstall::Launch { exe: script.to_path_buf(), data: cx.data_dir().join("qi") };
    let (a, b) = (crate::apps::store_port::item_from_mirror(Item::Elasticsearch), crate::apps::store_port::item_from_mirror(Item::ClickHouse));
    aqi::start(jobs, &cx.session.user, b, &|_| true, &l).unwrap();
    aqi::start(jobs, &cx.session.user, a, &|_| true, &l).unwrap();
    iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || {
        let js = aqi::install_jobs(jobs, &cx.session.user);
        if js.iter().any(|j| aqi::item_of(j) == Some(a) && !j.running()) {
            assert!(js.iter().any(|j| aqi::item_of(j) == Some(b) && j.running()), "the other job still runs");
            return Ok(());
        }
        Err("the quick job did not end".to_string())
    });
}

#[cfg(unix)]
#[test]
fn twojobs_an_item_that_finished_reads_installed_while_another_items_job_still_runs() {
    let (cx, mut d, script) = two_jobs_rig("tj-one");
    let port = CxPort(&cx);
    d.page(&port);
    start_and_wait_for_a(&cx, &script);
    // the first look sees the job of A running or just ended; the record of A is written by the installer before its job ends
    aqi::mark_done(cx.services.real().dir(), crate::apps::store_port::item_from_mirror(Item::Elasticsearch), "up").unwrap();
    let page = d.page(&port);
    let a = page.card("elasticsearch").expect("A");
    assert!(a.tone == SetupTone::Good && a.button != "Install", "A reads from its own record: {a:?}");
    let b = page.card("clickhouse").expect("B");
    assert!(b.chip.starts_with("Installing"), "B reads its own running job: {b:?}");
    // and a later look, with B still running, keeps both
    let page = d.page(&port);
    assert!(page.card("elasticsearch").unwrap().tone == SetupTone::Good);
    assert!(page.card("clickhouse").unwrap().chip.starts_with("Installing"));
}

#[cfg(unix)]
#[test]
fn twojobs_after_remove_and_install_again_the_card_reads_installed_with_another_job_running() {
    let (cx, mut d, script) = two_jobs_rig("tj-rm");
    let port = CxPort(&cx);
    let a = crate::apps::store_port::item_from_mirror(Item::Elasticsearch);
    aqi::mark_done(cx.services.real().dir(), a, "up").unwrap();
    d.setup.fixed = false;
    d.setup.refresh_facts(&port);
    let pg = d.page(&port);
    assert!(pg.card("elasticsearch").unwrap().tone == SetupTone::Good);
    // Remove: the record goes, the card reads Not installed
    let done = cx.services.real().dir().join("quick-install").join("elasticsearch.done");
    std::fs::remove_file(&done).unwrap_or_else(|e| panic!("{}: {e}", done.display()));
    d.setup.forget_slow_facts();
    d.setup.fixed = false;
    d.setup.refresh_facts(&port);
    assert_eq!(d.page(&port).card("elasticsearch").unwrap().chip, "Not installed");
    // Install again while B runs, the installer writes the record, A ends
    start_and_wait_for_a(&cx, &script);
    aqi::mark_done(cx.services.real().dir(), a, "up").unwrap();
    let page = d.page(&port);
    assert!(page.card("elasticsearch").unwrap().tone == SetupTone::Good, "{:?}", page.card("elasticsearch"));
    assert!(page.card("clickhouse").unwrap().chip.starts_with("Installing"));
}

#[cfg(unix)]
#[test]
fn twojobs_a_failed_item_after_remove_reads_not_installed_while_another_items_job_runs() {
    let (cx, mut d, script) = two_jobs_rig("tj-fail");
    let port = CxPort(&cx);
    // a failing installer for A (exit 1), B still sleeping
    std::fs::write(&script, format!("#!/bin/sh\ncase \"$2\" in clickhouse) {STAY};; *) exit 1;; esac\n")).unwrap();
    d.page(&port);
    start_and_wait_for_a(&cx, &script);
    let page = d.page(&port);
    assert_eq!(page.card("elasticsearch").unwrap().chip, "Failed", "{:?}", page.card("elasticsearch"));
    assert!(page.card("clickhouse").unwrap().chip.starts_with("Installing"));
    // Remove of the failed item forgets its failed job; B's job is left alone
    let a = crate::apps::store_port::item_from_mirror(Item::Elasticsearch);
    assert_eq!(aqi::forget_failed_installs(&cx.services.real().jobs, &cx.session.user, a), 1);
    assert_eq!(aqi::forget_failed_installs(&cx.services.real().jobs, &cx.session.user, crate::apps::store_port::item_from_mirror(Item::ClickHouse)), 0, "a running job is never hidden");
    let page = d.page(&port);
    assert_eq!(page.card("elasticsearch").unwrap().chip, "Not installed");
    assert!(page.card("elasticsearch").unwrap().button.starts_with("Install"));
    assert!(page.card("clickhouse").unwrap().chip.starts_with("Installing"));
}

#[cfg(unix)]
#[test]
fn a_failed_item_that_was_never_installed_is_cleared_by_remove_and_reads_not_installed_with_install_and_no_error() {
    // KI-47004 (MacBook, build p): Remove of a Failed add-on build said `is not installed, so there is nothing to remove` and the card still read Failed / Retry
    use std::os::unix::fs::PermissionsExt;
    let (cx, mut d, script) = two_jobs_rig("rm-notinst");
    std::fs::write(&script, "#!/bin/sh\nexit 1\n").unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let port = CxPort(&cx);
    d.page(&port);
    let a = crate::apps::store_port::item_from_mirror(Item::Elasticsearch);
    let l = iyakki_shared::quickinstall::Launch { exe: script.clone(), data: cx.data_dir().join("qi") };
    aqi::start(&cx.services.real().jobs, &cx.session.user, a, &|_| true, &l).unwrap();
    iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || aqi::install_jobs(&cx.services.real().jobs, &cx.session.user).iter().all(|j| !j.running()));
    let page = d.page(&port);
    assert_eq!(page.card("elasticsearch").unwrap().chip, "Failed", "{:?}", page.card("elasticsearch"));
    assert!(page.card("elasticsearch").unwrap().button.starts_with("Retry"));
    // nothing was ever installed: no `.done` record
    assert!(!cx.services.real().dir().join("quick-install").join("elasticsearch.done").exists());
    d.plan_remove(&port, "elasticsearch").expect("a Failed item offers Remove");
    let said = d.remove(&port, "elasticsearch", false, false).expect("Remove clears the failed attempt, no 'nothing to remove' error");
    assert!(!said.contains("nothing to remove"), "{said}");
    let page = d.page(&port);
    let c = page.card("elasticsearch").unwrap();
    assert_eq!(c.chip, "Not installed", "{c:?}");
    assert!(c.button.starts_with("Install"), "{c:?}");
    assert!(page.notice.as_ref().map(|n| n.1).unwrap_or(true), "no error banner: {:?}", page.notice);
    // a Retry (install again) of an item that failed keeps working: the failed record is gone, a new job starts
    aqi::start(&cx.services.real().jobs, &cx.session.user, a, &|_| true, &l).expect("install again");
}
