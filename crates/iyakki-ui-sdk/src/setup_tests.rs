//! The in-memory Setup port follows the engine's rules (row F-SDK-1083): a plan before anything starts, administrators only, a licence before a firmware pack, an audit line for every change.

use crate::setup::*;
use crate::store::{MemStore, StorePort};

fn plan_of(s: SetupStep) -> SetupPlan {
    match s {
        SetupStep::Plan(p) => p,
        other => panic!("a plan was expected, got {other:?}"),
    }
}

#[test]
fn a_card_that_needs_another_lists_the_other_first_and_nothing_starts_before_the_yes() {
    let mut p = MemSetup::demo(true);
    let plan = plan_of(p.press("ollama").unwrap());
    assert_eq!(plan.title, "Install Ollama?");
    assert!(plan.lines[0].contains("k3s") && plan.lines[1].contains("Ollama"), "dependencies first: {plan:?}");
    assert!(plan.lines.last().unwrap().starts_with("Total download"));
    assert!(!p.is_installing("k3s") && p.audit().is_empty(), "reading the plan changes nothing");
    p.confirm_plan().unwrap();
    assert!(p.is_installing("k3s") && p.is_installing("ollama"));
    assert_eq!(p.audit(), vec!["quickinstall.start k3s, ollama".to_string()]);
    assert!(p.confirm_plan().unwrap_err().contains("no plan"), "the plan is used once");
}

#[test]
fn cancelling_drops_the_plan_and_a_guest_cannot_change_the_machine() {
    let mut p = MemSetup::demo(true);
    p.press("k3s").unwrap();
    p.cancel_plan();
    assert!(p.confirm_plan().is_err() && !p.is_installing("k3s"));
    let mut g = MemSetup::demo(false);
    assert!(g.press("k3s").unwrap_err().contains("administrator"));
    assert!(g.plan_recommended().is_err() && g.confirm_plan().is_err() && g.k3s(true).is_err() && g.restart().is_err() && g.delete_camera_download().is_err());
    assert!(g.audit().is_empty());
    assert!(!g.page().admin);
}

#[test]
fn an_unknown_item_and_a_section_that_is_not_there_are_refused_in_words() {
    let mut p = MemSetup::demo(true);
    assert!(p.press("nope").unwrap_err().contains("no setup item called"));
    assert!(p.plan_section("nope").unwrap_err().contains("no section"));
    assert!(p.accept_licence("python", "").unwrap_err().contains("not a firmware pack"));
}

#[test]
fn the_page_groups_the_cards_and_says_what_is_recommended_and_what_is_installing() {
    let mut p = MemSetup::demo(true);
    let page = p.page();
    assert_eq!(page.sections.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["runtimes", "cluster", "models", "firmware"]);
    assert_eq!(page.card_count(), 4);
    assert_eq!(page.recommended, 1);
    assert_eq!(page.card("python").unwrap().chip, "Installed");
    assert!(page.card("ollama").unwrap().deps.contains("k3s") && !page.card("ollama").unwrap().recommended.is_empty());
    let plan = p.plan_recommended().unwrap();
    assert!(plan.title.contains("1 recommended item"));
    p.confirm_plan().unwrap();
    let page = p.page();
    assert_eq!(page.working.len(), 2);
    assert_eq!(page.card("ollama").unwrap().tone, SetupTone::Busy);
    assert_eq!(page.recommended, 0);
    p.finish_jobs();
    assert_eq!(p.page().card("ollama").unwrap().button, "Open");
    assert_eq!(p.press("ollama").unwrap(), SetupStep::Open("chat".into(), "ollama".into()));
}

#[test]
fn a_section_plan_lists_only_what_is_missing_and_a_complete_section_says_so() {
    let mut p = MemSetup::demo(true);
    assert!(p.plan_section("runtimes").unwrap_err().contains("missing"));
    let plan = p.plan_section("cluster").unwrap();
    assert!(plan.title.contains("Cluster") && plan.lines[0].contains("k3s"));
    p.cancel_plan();
    // the firmware pack is never part of an install-all plan: its licence comes first
    assert!(p.plan_section("firmware").unwrap_err().contains("missing"));
}

#[test]
fn a_failed_job_is_shown_as_failed_and_retry_asks_for_a_plan_again() {
    let mut p = MemSetup::demo(true);
    p.press("k3s").unwrap();
    p.confirm_plan().unwrap();
    p.fail_jobs();
    let c = p.page().card("k3s").unwrap().clone();
    assert_eq!((c.chip.as_str(), c.tone, c.button.as_str()), ("Failed", SetupTone::Bad, "Retry"));
    assert!(matches!(p.press("k3s").unwrap(), SetupStep::Plan(_)));
}

#[test]
fn a_firmware_pack_asks_for_its_licence_and_starts_only_after_it_was_accepted_and_then_wants_a_restart() {
    let mut p = MemSetup::demo(true);
    let SetupStep::Licence(l) = p.press("fw-realtek-net").unwrap() else { panic!("licence first") };
    assert_eq!(l.vendor, "Realtek");
    assert!(!p.is_installing("fw-realtek-net") && p.licences().is_empty(), "asking changes nothing");
    assert!(p.accept_licence("fw-realtek-net", "usb").unwrap_err().contains("full path"));
    assert!(!p.is_installing("fw-realtek-net"));
    p.accept_licence("fw-realtek-net", "/mnt/usb/firmware").unwrap();
    assert_eq!(p.licences(), vec!["fw-realtek-net".to_string()]);
    assert_eq!(p.audit(), vec!["firmware.accept fw-realtek-net".to_string(), "quickinstall.start fw-realtek-net".to_string()]);
    p.finish_jobs();
    assert!(p.page().restart_pending);
    assert_eq!(p.press("fw-realtek-net").unwrap(), SetupStep::RestartAsk);
    assert_eq!(p.restarts(), 0, "asking does not restart");
    p.restart().unwrap();
    assert_eq!((p.restarts(), p.page().restart_pending), (1, false));
}

#[test]
fn k3s_starts_and_stops_only_when_installed_and_the_services_page_says_where_it_stands() {
    let mut p = MemSetup::demo(true);
    assert!(p.k3s(true).unwrap_err().contains("not installed"));
    assert_eq!(p.services().k3s, "Not installed");
    p.press("k3s").unwrap();
    p.confirm_plan().unwrap();
    p.finish_jobs();
    let s = p.services();
    assert_eq!((s.k3s.as_str(), s.can_change), ("Stopped", true));
    p.k3s(true).unwrap();
    assert!(p.services().k3s_running && p.page().card("k3s").unwrap().button == "Stop");
    p.k3s(false).unwrap();
    assert!(p.audit().contains(&"quickinstall.k3s.start".to_string()) && p.audit().contains(&"quickinstall.k3s.stop".to_string()));
}

#[test]
fn the_camera_download_is_deleted_by_an_administrator_and_a_second_delete_says_there_is_none() {
    let mut p = MemSetup::demo(true);
    assert!(p.delete_camera_download().unwrap_err().contains("no camera"));
    p.set_camera_kept(17_600_000);
    assert_eq!(p.hardware().camera_kept, 17_600_000);
    assert!(p.delete_camera_download().unwrap().contains("17.6 MB"));
    assert_eq!(p.hardware().camera_kept, 0);
}

#[test]
fn a_store_has_a_setup_page_only_when_it_was_given_one() {
    let mut plain = MemStore::empty();
    assert!(plain.setup().is_none());
    let mem = MemSetup::demo(true);
    let mut with = MemStore::empty().with_setup(mem.clone());
    let mut port = with.setup().expect("a port");
    port.press("k3s").unwrap();
    port.confirm_plan().unwrap();
    assert!(mem.is_installing("k3s"), "the port the app holds and the handle of the test are one machine");
}

#[test]
fn a_removal_is_read_first_keeps_the_data_unless_told_and_waits_for_what_needs_the_item() {
    let mut p = MemSetup::demo(true);
    // the plan to install both, then the jobs end
    p.press("ollama").unwrap();
    p.confirm_plan().unwrap();
    p.finish_jobs();
    assert!(p.page().card("ollama").unwrap().can_remove && p.page().card("k3s").unwrap().can_remove);
    assert!(p.remove("ollama", false, false).unwrap_err().contains("Read what removing it does first"), "no removal without a review");
    let r = p.plan_remove("k3s").unwrap();
    assert_eq!(r.needed_by, vec!["Ollama".to_string()]);
    assert!(p.remove("k3s", false, false).unwrap_err().contains("Ollama need it"), "what needs it stops the removal");
    assert!(p.removed().is_empty() && p.is_installed("k3s"));
    let said = p.remove("k3s", false, true).unwrap();
    assert!(said.contains("Removed k3s") && said.contains("data was kept"), "{said}");
    assert!(!p.is_installed("k3s") && !p.is_installed("ollama"), "what needed it went first");
    assert_eq!(p.removed(), vec![("ollama".to_string(), false), ("k3s".to_string(), false)]);
    assert_eq!(p.audit().iter().filter(|l| l.starts_with("quickinstall.uninstall")).count(), 2);
}

#[test]
fn deleting_the_data_is_a_choice_of_its_own_and_an_item_without_data_says_it_was_kept() {
    let mut p = MemSetup::demo(true);
    p.press("ollama").unwrap();
    p.confirm_plan().unwrap();
    p.finish_jobs();
    let r = p.plan_remove("ollama").unwrap();
    assert!(!r.data.is_empty() && !r.frees.is_empty() && r.blocked(false, false).is_none());
    assert!(p.remove("ollama", true, false).unwrap().contains("data was deleted too"));
    assert_eq!(p.removed(), vec![("ollama".to_string(), true)]);
    assert!(p.audit().contains(&"quickinstall.uninstall ollama data=deleted".to_string()));
    let r = p.plan_remove("k3s").unwrap();
    assert!(r.data.is_empty() && r.frees.is_empty());
}

#[test]
fn a_guest_and_an_item_that_is_not_there_get_no_removal_review() {
    let mut g = MemSetup::demo(false);
    assert!(g.plan_remove("python").unwrap_err().contains("administrator") && g.remove("python", false, false).is_err());
    assert!(!g.page().card("python").unwrap().can_remove);
    let mut p = MemSetup::demo(true);
    assert!(p.plan_remove("k3s").unwrap_err().contains("not something IYAKKI can remove"));
    assert!(p.plan_remove("fw-realtek-net").is_err() && p.plan_remove("nope").is_err());
    assert!(p.page().card("python").unwrap().can_remove);
}

#[test]
fn the_ai_tools_the_hardware_does_not_suit_are_hidden_until_an_administrator_shows_them_all_and_it_is_audited() {
    let mut p = MemSetup::demo(true);
    let page = p.page();
    assert!(!page.show_all_ai && page.hidden_ai.contains("hidden") && page.ai_line.contains("usable for models"));
    assert!(p.set_show_all_ai(false).unwrap_err().contains("Cloud mode"));
    assert!(p.set_show_all_ai(true).unwrap().contains("Show all AI tools: on"));
    let page = p.page();
    assert!(page.show_all_ai && page.hidden_ai.is_empty());
    assert_eq!(p.audit(), vec!["settings.show_all_ai on".to_string()]);
    let mut g = MemSetup::demo(false);
    assert!(g.set_show_all_ai(true).unwrap_err().contains("Only an administrator") && g.audit().is_empty());
}

#[test]
fn a_cards_extra_buttons_run_the_same_rules_as_its_main_one_a_question_first_and_administrators_only() {
    let mut p = MemSetup::demo(true);
    p.press("ollama").unwrap();
    p.confirm_plan().unwrap();
    p.finish_jobs();
    let page = p.page();
    assert_eq!(page.card("python").unwrap().extras.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["verify"]);
    assert_eq!(page.card("ollama").unwrap().extras.iter().map(|e| (e.id.as_str(), e.danger)).collect::<Vec<_>>(), [("move", false), ("undo", true)]);
    assert!(page.card("k3s").unwrap().extras.is_empty());
    assert!(matches!(p.act("python", "verify").unwrap(), SetupStep::Done(m) if m.contains("self-test passed")));
    let SetupStep::Plan(plan) = p.act("ollama", "move").unwrap() else { panic!("a plan first") };
    assert!(plan.title.contains("Move Ollama") && !plan.review.is_empty());
    assert!(p.acted().len() == 1, "reading the plan did nothing more");
    p.cancel_plan();
    assert!(p.confirm_plan().is_err());
    p.act("ollama", "undo").unwrap();
    assert!(p.confirm_plan().unwrap().contains("undo"));
    assert_eq!(p.acted().last(), Some(&("ollama".to_string(), "undo".to_string())));
    assert!(p.act("ollama", "nope").unwrap_err().contains("no such button") && p.act("k3s", "move").is_err() && p.act("nope", "x").is_err());
    let mut g = MemSetup::demo(false);
    assert!(g.act("python", "verify").unwrap_err().contains("administrator"));
}

#[test]
fn a_plan_with_a_line_read_on_a_thread_changes_under_the_reader_and_the_install_waits_for_the_yes_either_way() {
    let mut p = MemSetup::demo(true).with_web();
    let SetupStep::Plan(first) = p.press("webengine").unwrap() else { panic!("a plan first") };
    assert_eq!(first.review, vec![MemSetup::READING.to_string()]);
    assert_eq!(p.plan_now().unwrap().review, vec![MemSetup::READING.to_string()]);
    p.finish_reading();
    let now = p.plan_now().unwrap();
    assert!(now.review[0].contains("1.4") && now.lines[0].contains("Full web engine"), "{now:?}");
    assert!(!p.is_installing("webengine"));
    p.confirm_plan().unwrap();
    assert!(p.is_installing("webengine") && p.plan_now().is_none(), "no plan is left once it started");
    let mut plain = MemSetup::demo(true);
    plain.press("k3s").unwrap();
    assert!(plain.plan_now().is_none(), "a plan without such a line has nothing to refresh");
}

#[test]
fn the_details_of_a_card_list_its_facts_and_name_what_needs_it_and_an_unknown_card_is_named() {
    let mut p = MemSetup::demo(true);
    let d = p.details("k3s").unwrap();
    assert_eq!(d.title, "k3s");
    let row = |l: &str| d.rows.iter().find(|r| r.0 == l).map(|r| r.1.clone());
    assert_eq!(row("Needed by").as_deref(), Some("Ollama"));
    assert_eq!(row("Same as typing").as_deref(), Some("iyakki quick-install k3s"));
    assert_eq!(row("On this machine").as_deref(), Some("not installed"));
    let o = p.details("ollama").unwrap();
    assert!(o.rows.iter().any(|r| r.0 == "Needs" && r.1 == "k3s") && o.recommended.contains("local models"));
    assert!(p.details("nope").unwrap_err().contains("no setup item"));
    assert!(p.audit().is_empty(), "reading the details changes nothing");
}

#[test]
fn the_hardware_firmware_licence_offers_the_other_computers_routes_and_an_option_and_only_the_known_routes_go_through() {
    let mut p = MemSetup::demo(true).with_hardware();
    let SetupStep::Licence(l) = p.press("fw-hardware").unwrap() else { panic!("the licence first") };
    assert_eq!(l.routes.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["received", "link"]);
    assert_eq!(l.option.as_ref().map(|o| o.id.as_str()), Some("nvidia"));
    let plain = match MemSetup::demo(true).press("fw-realtek-net").unwrap() {
        SetupStep::Licence(l) => l,
        other => panic!("{other:?}"),
    };
    assert!(plain.routes.is_empty() && plain.option.is_none());
    assert!(p.accept_licence_with("fw-hardware", "carrier-pigeon", "", false).unwrap_err().contains("cannot take the files"));
    assert!(p.accept_licence_with("fw-hardware", "folder", "", false).unwrap_err().contains("Choose the folder"));
    assert!(p.licences().is_empty() && p.audit().is_empty(), "a refused route starts nothing");
    p.accept_licence_with("fw-hardware", "received", "", true).unwrap();
    assert_eq!(p.accepted_with(), vec![("fw-hardware".to_string(), "received".to_string(), String::new(), true)]);
    assert!(p.is_installing("fw-hardware"));
    // a pack without such routes does not take them
    assert!(MemSetup::demo(true).accept_licence_with("fw-realtek-net", "received", "", false).is_err());
    assert_eq!(p.manage_clusters(), Some(("settings".to_string(), "clusters".to_string())));
}

#[test]
fn the_clusters_are_listed_only_when_there_is_a_choice_and_the_switch_is_an_administrators_and_audited() {
    assert!(MemSetup::demo(true).clusters().is_empty(), "no list without clusters");
    let mut one = MemSetup::demo(true).with_clusters(&[("local", "This machine", "local")]);
    assert!(one.clusters().is_empty(), "one cluster is nothing to choose");
    let mut p = MemSetup::demo(true).with_clusters(&[("local", "This machine", "local"), ("gpu", "gpu-box", "remote")]);
    let l = p.clusters();
    assert_eq!(l.len(), 2);
    assert!(l[0].active && !l[1].active);
    assert!(p.use_cluster("nope").unwrap_err().contains("no such cluster"));
    assert!(p.use_cluster("local").unwrap_err().contains("already go to"));
    assert!(p.audit().is_empty());
    assert!(p.use_cluster("gpu").unwrap().contains("gpu-box"));
    assert_eq!(p.audit(), vec!["cluster.switch cluster \"gpu-box\" (remote)".to_string()]);
    assert!(p.clusters()[1].active && !p.clusters()[0].active);
    let mut guest = MemSetup::demo(false).with_clusters(&[("local", "This machine", "local"), ("gpu", "gpu-box", "remote")]);
    assert!(guest.use_cluster("gpu").unwrap_err().contains("administrator"));
    assert!(guest.audit().is_empty() && guest.clusters()[0].active);
}

// F-SDK-7443 (test-phase 2026-12-08): the rules of a removal that do not need a cluster.
#[test]
fn the_removal_rules_block_in_the_right_order_and_say_what_to_do() {
    let mut r = SetupRemoval { id: "k3s".into(), title: "k3s".into(), needed_by: vec!["Ollama".into(), "Voice".into()], ..Default::default() };
    assert_eq!(r.blocked(false, false).unwrap(), "Ollama, Voice need it: choose to remove them first, or remove them yourself.");
    assert!(r.blocked(true, false).is_some(), "deleting the data does not lift what needs it");
    assert!(r.blocked(false, true).is_none() && r.blocked(true, true).is_none());
    r.needed_by.clear();
    assert!(r.blocked(false, false).is_none(), "nothing needs it and it is not its own data");
    r.data_required = true;
    assert!(r.blocked(false, false).unwrap().contains("its own data"));
    assert!(r.blocked(false, true).unwrap().contains("its own data"), "removing what needs it does not confirm the data");
    assert!(r.blocked(true, false).is_none());
    r.needed_by = vec!["Ollama".into()];
    assert!(r.blocked(true, false).unwrap().contains("Ollama need it"), "the dependants are said first when both block");
    // KI-10040: a dependant that is only its own data needs the data choice; the page says so instead of refusing after Remove
    r.data_required = false;
    r.data_dependants = vec!["Kokoro".into()];
    r.needed_by = vec!["Kokoro".into()];
    let why = r.blocked(false, true).unwrap();
    assert!(why.contains("Kokoro") && why.contains("Also delete its data") && why.contains("its own card"), "{why}");
    assert!(r.blocked(true, true).is_none(), "with the data chosen it goes first");
}

#[test]
fn a_review_is_for_one_item_and_is_spent_by_its_removal_and_nothing_that_is_not_installed_can_be_reviewed() {
    let mut p = MemSetup::demo(true);
    p.press("ollama").unwrap();
    p.confirm_plan().unwrap();
    // installing now: not removable, no review
    assert!(p.plan_remove("ollama").unwrap_err().contains("not something IYAKKI can remove right now"));
    p.finish_jobs();
    // a review of Python does not allow the removal of Ollama
    p.plan_remove("python").unwrap();
    assert!(p.remove("ollama", false, false).unwrap_err().contains("Read what removing it does first"));
    assert!(p.removed().is_empty() && p.is_installed("ollama"));
    // the last review is the one that counts: Ollama is reviewed, so Python cannot go now
    p.plan_remove("ollama").unwrap();
    assert!(p.remove("python", false, false).is_err() && p.is_installed("python"));
    p.remove("ollama", false, false).unwrap();
    // spent: the same removal again needs a new review (and there is nothing to review any more)
    assert!(p.remove("ollama", false, false).is_err());
    assert!(p.plan_remove("ollama").unwrap_err().contains("not something IYAKKI can remove right now"));
    assert_eq!(p.removed(), vec![("ollama".to_string(), false)]);
    assert_eq!(p.audit().iter().filter(|l| l.starts_with("quickinstall.uninstall")).count(), 1, "one removal, one audit line");
}

#[test]
fn a_failed_install_is_not_removable_and_after_a_removal_the_card_offers_install_again() {
    let mut p = MemSetup::demo(true);
    p.press("k3s").unwrap();
    p.confirm_plan().unwrap();
    p.fail_jobs();
    assert!(!p.page().card("k3s").unwrap().can_remove, "a failed install has nothing to remove");
    assert!(p.plan_remove("k3s").is_err());
    p.press("k3s").unwrap();
    p.confirm_plan().unwrap();
    p.finish_jobs();
    p.plan_remove("k3s").unwrap();
    p.remove("k3s", false, false).unwrap();
    let c = p.page().card("k3s").unwrap().clone();
    assert_eq!((c.button.as_str(), c.chip.as_str(), c.can_remove), ("Install", "Not installed", false));
    assert!(matches!(p.press("k3s").unwrap(), SetupStep::Plan(_)), "it can be installed again");
}
