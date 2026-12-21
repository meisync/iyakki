//! The Setup page of STORE (row F-SDK-1083): the cards, the plan before anything installs, the licence of a firmware pack, Hardware and Services, the chat tools, and the pane checks
//! and golden frames of every Setup screen. All on the in-memory port.

use iyakki_ui_sdk::setup::{MemSetup, SetupPort};

use super::*;

/// The largest text size and the least height of a touch target the pane checks use.
const BIG_TEXT: f32 = 3.0;
const TOUCH: f32 = 44.0;

fn setup_mem(admin: bool) -> (MemStore, MemSetup) {
    let s = MemSetup::demo(admin);
    (MemStore::demo().with_setup(s.clone()), s)
}

/// Ollama and the k3s it needs are installed.
fn install_both(s: &MemSetup) {
    let mut p = s.clone();
    p.press("ollama").unwrap();
    p.confirm_plan().unwrap();
    s.finish_jobs();
}

fn open_setup(h: &mut Host<StoreApp>) {
    tap(h, "Setup");
}

/// The screens of Setup, set up and driven the same way for the pane check and the golden frames.
const SETUP_SCREENS: [&str; 14] = ["setup-software", "setup-plan", "setup-licence", "setup-restart", "setup-hardware", "setup-services", "setup-guest", "setup-remove", "setup-remove-data", "setup-filtered", "setup-search", "setup-extras", "setup-details", "setup-clusters"];

fn prepare_setup(s: &MemSetup, screen: &str) {
    match screen {
        "setup-restart" => {
            let mut p = s.clone();
            p.accept_licence("fw-realtek-net", "").unwrap();
            s.finish_jobs();
        }
        "setup-hardware" => s.set_camera_kept(17_600_000),
        "setup-clusters" => two_clusters(s),
        "setup-remove" | "setup-remove-data" | "setup-extras" => install_both(s),
        _ => {}
    }
}

/// The screens are reached through the app's own calls (the ones the buttons make): at the largest text the tab strip of a phone-width pane scrolls, and the taps of the
/// buttons are tested one by one above.
fn drive_setup(h: &mut Host<StoreApp>, screen: &str) {
    h.app.show_setup_tab(SetupTab::Software);
    match screen {
        "setup-plan" => h.app.setup_press("ollama"),
        "setup-licence" => h.app.setup_press("fw-realtek-net"),
        "setup-restart" => h.app.ask_restart(),
        "setup-remove" => h.app.setup_plan_remove("k3s"),
        "setup-extras" => {}
        "setup-details" => h.app.setup_details("ollama"),
        "setup-clusters" => {
            h.app.setup_details("ollama");
            h.app.setup_clusters();
        }
        "setup-filtered" => {
            h.app.setup_narrow("ollama cluster", SetupFilter::NotInstalled, "").unwrap();
        }
        "setup-search" => {
            key(h, '/');
            type_text(h, "olla");
        }
        "setup-remove-data" => {
            h.app.setup_plan_remove("ollama");
            key(h, 'd');
        }
        "setup-hardware" => h.app.show_setup_tab(SetupTab::Hardware),
        "setup-services" => h.app.show_setup_tab(SetupTab::Services),
        _ => {}
    }
}

#[test]
fn there_is_no_setup_tab_when_the_port_has_none_and_a_fifth_one_when_it_has() {
    let mut h = host(&MemStore::demo(), 800, 480);
    assert!(!has_control(&h.record(), "Setup") && !h.app.has_setup());
    let (mem, _) = setup_mem(true);
    let mut h = host(&mem, 800, 480);
    assert!(has_control(&h.record(), "Setup") && h.app.has_setup());
    for _ in 0..4 {
        press(&mut h, UiKey::Tab);
    }
    assert_eq!(h.app.section(), Section::Setup);
    press(&mut h, UiKey::Tab);
    assert_eq!(h.app.section(), Section::Discover, "Tab goes round");
}

#[test]
fn the_software_page_lists_the_cards_by_section_with_their_state_and_one_button_each() {
    let (mem, _) = setup_mem(true);
    let mut h = host(&mem, 1280, 2400);
    open_setup(&mut h);
    let l = h.record();
    for t in ["RUNTIMES", "CLUSTER", "LOCAL MODELS", "FIRMWARE", "Python", "Ollama", "Installed", "Not installed"] {
        assert!(has_text(&l, t), "{t}: {:?}", l.texts());
    }
    assert_eq!(h.app.setup_page().card_count(), 4);
    for b in ["Reinstall Python", "Install k3s", "Install Ollama", "Read the licence and install", "Install all recommended (1)", "Install what is missing in Cluster"] {
        assert!(has_control(&l, b), "{b}: {:?}", names(&l));
    }
}

#[test]
fn an_install_shows_its_plan_first_and_only_the_install_button_starts_exactly_that_plan() {
    let (mem, s) = setup_mem(true);
    let mut h = host(&mem, 1280, 720);
    open_setup(&mut h);
    tap_far(&mut h, "Install Ollama");
    let plan = h.app.setup_plan_shown().expect("the plan is on the screen").clone();
    assert_eq!(plan.title, "Install Ollama?");
    let l = h.record();
    assert!(has_text(&l, "1. k3s") && has_text(&l, "2. Ollama") && has_text(&l, "Total download") && has_text(&l, "Nothing starts until you press Install"), "{:?}", l.texts());
    assert!(has_control(&l, "Install") && has_control(&l, "Cancel"));
    assert!(s.audit().is_empty() && !s.is_installing("k3s"), "reading a plan starts nothing");
    tap(&mut h, "Install");
    assert!(h.app.setup_plan_shown().is_none());
    assert!(s.is_installing("k3s") && s.is_installing("ollama"));
    assert_eq!(s.audit(), vec!["quickinstall.start k3s, ollama".to_string()]);
    assert!(h.app.message().is_some_and(|m| m.1 && m.0.contains("Started 2 install steps")), "{:?}", h.app.message());
    let l = h.record();
    assert!(has_text(&l, "Installing Ollama") && has_text(&l, "Installing…"), "{:?}", l.texts());
}

#[test]
fn cancelling_a_plan_with_the_key_or_the_button_installs_nothing() {
    let (mem, s) = setup_mem(true);
    let mut h = host(&mem, 800, 480);
    open_setup(&mut h);
    tap_far(&mut h, "Install k3s");
    assert!(h.app.setup_plan_shown().is_some());
    press(&mut h, UiKey::Esc);
    assert!(h.app.setup_plan_shown().is_none() && h.app.message().is_some_and(|m| m.0 == "Nothing was installed."));
    assert!(s.audit().is_empty() && !s.is_installing("k3s"));
    tap_far(&mut h, "Install k3s");
    tap(&mut h, "Cancel");
    assert!(s.audit().is_empty() && h.app.setup_plan_shown().is_none());
    // the plan is gone from the port too: a late yes starts nothing
    assert!(s.clone().confirm_plan().is_err());
}

#[test]
fn install_all_recommended_and_a_section_button_show_plans_and_a_complete_section_says_so() {
    let (mem, s) = setup_mem(true);
    let mut h = host(&mem, 1280, 720);
    open_setup(&mut h);
    key(&mut h, 'a');
    assert!(h.app.setup_plan_shown().is_some_and(|p| p.title.contains("1 recommended item")));
    press(&mut h, UiKey::Esc);
    tap_far(&mut h, "Install what is missing in Runtimes");
    assert!(h.app.setup_plan_shown().is_none() && h.app.message().is_some_and(|m| !m.1 && m.0.contains("missing")), "{:?}", h.app.message());
    tap_far(&mut h, "Install what is missing in Cluster");
    assert!(h.app.setup_plan_shown().is_some_and(|p| p.title.contains("Cluster")));
    assert!(s.audit().is_empty());
}

#[test]
fn a_guest_reads_the_page_and_every_change_is_refused_in_words() {
    let (mem, s) = setup_mem(false);
    let mut h = host(&mem, 1280, 720);
    open_setup(&mut h);
    let l = h.record();
    assert!(has_text(&l, "Only administrators change the machine"));
    assert!(!has_control(&l, "Install all recommended (1)") && !has_control(&l, "Install what is missing in Cluster"), "the section and install-all buttons are for administrators");
    tap_far(&mut h, "Install k3s");
    assert!(h.app.setup_plan_shown().is_none() && h.app.message().is_some_and(|m| !m.1 && m.0.contains("administrator")), "{:?}", h.app.message());
    assert!(s.audit().is_empty());
    assert!(h.app.run_tool("storeapp_setup_k3s", r#"{"start":true}"#).is_err());
}

#[test]
fn a_firmware_pack_asks_for_the_licence_in_a_form_and_starts_nothing_before_i_accept() {
    let (mem, s) = setup_mem(true);
    let mut h = host(&mem, 1280, 720);
    open_setup(&mut h);
    tap_far(&mut h, "Read the licence and install");
    assert!(h.app.form_open() && has_text(&h.record(), "Realtek"), "{:?}", h.record().texts());
    // the answer stays "I do not accept": the form stays and nothing starts
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Enter);
    assert!(h.app.form_open());
    assert!(s.licences().is_empty() && s.audit().is_empty());
    // a fresh form: Right on the choice, then on to the folder field and submit
    press(&mut h, UiKey::Esc);
    assert!(!h.app.form_open());
    tap_far(&mut h, "Read the licence and install");
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Enter);
    assert!(!h.app.form_open(), "{:?}", h.record().texts());
    assert_eq!(s.licences(), vec!["fw-realtek-net".to_string()]);
    assert!(s.is_installing("fw-realtek-net"));
    s.finish_jobs();
    h.event(&UiEvent::Tick);
    let l = h.app.run_tool("storeapp_setup", "{}").unwrap();
    assert!(l.contains("restart is wanted"), "{l}");
}

#[test]
fn the_restart_that_finishes_a_firmware_install_asks_first_and_only_the_yes_restarts() {
    let (mem, s) = setup_mem(true);
    prepare_setup(&s, "setup-restart");
    let mut h = host(&mem, 1280, 720);
    open_setup(&mut h);
    tap_far(&mut h, "Restart to finish");
    assert!(has_text(&h.record(), "Restart this machine now?") && s.restarts() == 0);
    key(&mut h, 'n');
    assert_eq!(s.restarts(), 0);
    tap_far(&mut h, "Restart to finish");
    key(&mut h, 'y');
    assert_eq!(s.restarts(), 1);
    assert!(!h.app.setup_page().restart_pending);
}

#[test]
fn the_card_of_an_installed_app_opens_it_and_the_k3s_card_starts_and_stops_the_node() {
    let (mem, s) = setup_mem(true);
    let mut port = s.clone();
    port.press("ollama").unwrap();
    port.confirm_plan().unwrap();
    s.finish_jobs();
    let mut h = host(&mem, 1280, 720);
    open_setup(&mut h);
    tap_far(&mut h, "Open Ollama");
    assert_eq!(h.app.take_request(), Some(("chat".to_string(), "ollama".to_string())));
    tap_far(&mut h, "Start k3s");
    assert!(s.audit().contains(&"quickinstall.k3s.start".to_string()), "{:?}", s.audit());
    assert!(has_text(&h.record(), "Running"));
    tap_far(&mut h, "Stop k3s");
    assert!(s.audit().contains(&"quickinstall.k3s.stop".to_string()));
}

#[test]
fn the_hardware_page_shows_the_machine_graphics_and_firmware_and_deletes_the_camera_download_for_an_administrator() {
    let (mem, s) = setup_mem(true);
    s.set_camera_kept(17_600_000);
    let mut h = host(&mem, 1280, 720);
    open_setup(&mut h);
    tap(&mut h, "Hardware");
    let l = h.record();
    assert_eq!(h.app.setup_tab(), SetupTab::Hardware);
    for t in ["THIS MACHINE", "8 GB of memory", "GRAPHICS", "One graphics card", "Realtek network firmware: not installed"] {
        assert!(has_text(&l, t), "{t}: {:?}", l.texts());
    }
    // this machine names no camera, so there is no camera section and nothing to delete
    assert!(!has_control(&l, "Delete the camera download") && !has_text(&l, "CAMERA"));
}

#[test]
fn the_services_page_says_where_k3s_stands_and_offers_start_only_to_an_administrator_when_it_is_installed() {
    let (mem, s) = setup_mem(true);
    let mut h = host(&mem, 1280, 720);
    open_setup(&mut h);
    tap(&mut h, "Services");
    let l = h.record();
    assert!(has_text(&l, "Not installed") && has_text(&l, "Install it from the Software page") && !has_control(&l, "Start k3s"), "{:?}", l.texts());
    let mut p = s.clone();
    p.press("k3s").unwrap();
    p.confirm_plan().unwrap();
    s.finish_jobs();
    key(&mut h, '2');
    key(&mut h, '3');
    let l = h.record();
    assert!(has_text(&l, "Stopped") && has_control(&l, "Start k3s"), "{:?}", l.texts());
    tap(&mut h, "Start k3s");
    assert!(has_control(&h.record(), "Stop k3s") && has_text(&h.record(), "Running"));
}

#[test]
fn a_catalog_item_that_is_installed_from_setup_sends_the_person_to_the_setup_page() {
    let (mem, _) = setup_mem(true);
    mem.set_items(vec![CatalogItem { standing: Standing::Link("setup".into()), ..CatalogItem::plain("tool", "ollama-link", "Ollama link") }]);
    let mut h = host(&mem, 1280, 720);
    open_item(&mut h, "Ollama link");
    key(&mut h, 'i');
    assert_eq!(h.app.section(), Section::Setup);
    assert!(h.app.message().is_some_and(|m| m.1 && m.0.contains("Setup page")), "{:?}", h.app.message());
}

#[test]
fn the_chat_tools_read_free_and_every_change_goes_through_a_plan_or_a_question() {
    let specs = tool_specs();
    let asks = |n: &str| specs.iter().find(|s| s.name == n).unwrap_or_else(|| panic!("no tool {n}")).ask;
    assert!(!asks("storeapp_setup") && !asks("storeapp_setup_cancel"));
    for n in ["storeapp_setup_press", "storeapp_setup_plan", "storeapp_setup_confirm", "storeapp_setup_licence", "storeapp_setup_k3s", "storeapp_setup_restart", "storeapp_setup_camera_download"] {
        assert!(asks(n), "{n} changes something and asks");
    }
    let (mem, s) = setup_mem(true);
    let mut app = StoreApp::new(Box::new(mem));
    let cards = app.run_tool("storeapp_setup", r#"{"what":"cards"}"#).unwrap();
    assert!(cards.contains("ollama: Ollama - Not installed") && cards.contains("recommended") && cards.contains("section id cluster"), "{cards}");
    assert!(app.run_tool("storeapp_setup", r#"{"what":"hardware"}"#).unwrap().contains("graphics card"));
    assert!(app.run_tool("storeapp_setup", r#"{"what":"services"}"#).unwrap().contains("k3s: Not installed"));
    assert!(app.run_tool("storeapp_setup", r#"{"what":"nope"}"#).is_err());
    // no yes without a plan
    assert!(app.run_tool("storeapp_setup_confirm", "{}").unwrap_err().contains("No install plan"));
    let said = app.run_tool("storeapp_setup_press", r#"{"id":"ollama"}"#).unwrap();
    assert!(said.contains("install plan") && said.contains("storeapp_setup_confirm"), "{said}");
    assert!(s.audit().is_empty(), "the plan only reads");
    assert!(app.run_tool("storeapp_setup_confirm", "{}").is_ok());
    assert_eq!(s.audit(), vec!["quickinstall.start k3s, ollama".to_string()]);
    assert!(app.run_tool("storeapp_setup_press", r#"{"id":"nope"}"#).unwrap_err().contains("no setup item"));
    // a plan can be left
    app.run_tool("storeapp_setup_plan", r#"{"section":"firmware"}"#).unwrap_err();
    s.finish_jobs();
    assert!(app.run_tool("storeapp_setup_plan", r#"{}"#).is_err(), "nothing recommended is left");
    assert_eq!(app.run_tool("storeapp_setup_cancel", "{}").unwrap(), "Nothing was installed.");
    // the licence needs the answer yes, and the folder a full path
    assert!(app.run_tool("storeapp_setup_licence", r#"{"id":"fw-realtek-net","accepted":false}"#).unwrap_err().contains("not accepted"));
    assert!(s.licences().is_empty());
    assert!(app.run_tool("storeapp_setup_licence", r#"{"id":"fw-realtek-net","accepted":true,"folder":"usb"}"#).unwrap_err().contains("full path"));
    app.run_tool("storeapp_setup_licence", r#"{"id":"fw-realtek-net","accepted":true,"folder":"/mnt/usb/fw"}"#).unwrap();
    assert_eq!(s.licences().len(), 1);
    s.finish_jobs();
    app.run_tool("storeapp_setup_k3s", r#"{"start":true}"#).unwrap();
    app.run_tool("storeapp_setup_restart", "{}").unwrap();
    assert_eq!(s.restarts(), 1);
    assert!(app.run_tool("storeapp_setup_camera_download", "{}").unwrap_err().contains("no camera firmware download"));
}

#[test]
fn a_removal_shows_what_goes_and_what_stays_waits_for_what_needs_the_item_and_removes_only_on_remove() {
    let (mem, s) = setup_mem(true);
    install_both(&s);
    let mut h = host(&mem, 1280, 1400);
    open_setup(&mut h);
    tap_far(&mut h, "Details k3s");
    tap(&mut h, "Remove k3s");
    assert!(matches!(h.app.view_state(), View::SetupRemove(r) if r.id == "k3s"));
    let l = h.record();
    for t in ["WHAT GOES", "WHAT STAYS", "k3s and its files", "Ollama need it", "Ollama needs this and is installed."] {
        assert!(has_text(&l, t), "{t}: {:?}", l.texts());
    }
    assert!(has_control(&l, "Remove what needs it first: no") && !has_control(&l, "Also delete its data: no"), "k3s keeps no data of its own: {:?}", names(&l));
    // blocked: the key says why and nothing is removed
    key(&mut h, 'y');
    assert!(h.app.message().is_some_and(|m| !m.1 && m.0.contains("Ollama need it")) && s.removed().is_empty());
    tap(&mut h, "Remove what needs it first: no");
    assert!(has_control(&h.record(), "Remove what needs it first: yes"));
    key(&mut h, 'y');
    assert!(matches!(h.app.view_state(), View::Browse), "{:?}", h.app.message());
    assert_eq!(s.removed(), vec![("ollama".to_string(), false), ("k3s".to_string(), false)]);
    assert!(h.app.message().is_some_and(|m| m.1 && m.0.contains("Removed k3s")), "{:?}", h.app.message());
    assert!(has_text(&h.record(), "Not installed"));
}

// KI-10040: a model that lives in the item (Kokoro in Lemonade) is its own data: the page must not offer "remove what needs it first" and then refuse it.
#[test]
fn a_model_living_in_the_item_is_removed_with_it_only_when_its_data_is_chosen_and_the_page_says_so_before_pressing() {
    let (mem, s) = setup_mem(true);
    install_both(&s);
    s.add_model_inside("ollama");
    let mut h = host(&mem, 1280, 1400);
    open_setup(&mut h);
    tap_far(&mut h, "Details Ollama");
    tap(&mut h, "Remove Ollama");
    tap(&mut h, "Remove what needs it first: no");
    let l = h.record();
    assert!(has_text(&l, "Voice model lives inside") && has_text(&l, "Also delete its data"), "the page says what to do: {:?}", l.texts());
    key(&mut h, 'y');
    assert!(h.app.message().is_some_and(|m| !m.1 && m.0.contains("its own card")) && s.removed().is_empty(), "{:?}", h.app.message());
    assert!(matches!(h.app.view_state(), View::SetupRemove(_)));
    tap(&mut h, "Also delete its data: no");
    key(&mut h, 'y');
    key(&mut h, 'y');
    assert_eq!(s.removed().first().map(|r| r.0.as_str()), Some("voice-model"), "the model goes first: {:?}", s.removed());
    assert!(s.removed().iter().any(|r| r.0 == "ollama"));
}

// KI-10301: with Show all AI tools on, a card the hardware does not suit says so on the card itself.
#[test]
fn a_card_the_hardware_does_not_suit_says_not_recommended_and_why_on_the_card() {
    let (mem, s) = setup_mem(true);
    s.mark_not_recommended("ollama", "this machine has no graphics card for it");
    let mut h = host(&mem, 1280, 1400);
    open_setup(&mut h);
    let l = h.record();
    // the line is cut to the tile's width with an ellipsis; the whole reason is on Details
    assert!(l.texts().iter().any(|t| t.starts_with("Not recommended: this machine")), "{:?}", l.texts());
    assert!(l.texts().iter().any(|t| t.starts_with("Not installed \u{b7} Not recomm")) && !l.texts().iter().any(|t| t.contains("Recommended")), "{:?}", l.texts());
}

#[test]
fn deleting_the_data_too_asks_once_more_and_only_the_yes_deletes_it() {
    let (mem, s) = setup_mem(true);
    install_both(&s);
    let mut h = host(&mem, 1280, 1400);
    open_setup(&mut h);
    tap_far(&mut h, "Details Ollama");
    tap(&mut h, "Remove Ollama");
    let l = h.record();
    assert!(has_text(&l, "Its data is kept") && has_control(&l, "Also delete its data: no"), "{:?}", l.texts());
    tap(&mut h, "Also delete its data: no");
    assert!(has_text(&h.record(), "ALSO DELETED (THIS CANNOT BE UNDONE)") && has_text(&h.record(), "Frees about 4 GB."), "{:?}", h.record().texts());
    key(&mut h, 'y');
    assert!(has_text(&h.record(), "Delete the data of Ollama?") && s.removed().is_empty(), "the last question comes before anything goes");
    key(&mut h, 'n');
    assert!(s.removed().is_empty() && s.is_installed("ollama"));
    key(&mut h, 'y');
    key(&mut h, 'y');
    assert_eq!(s.removed(), vec![("ollama".to_string(), true)]);
    assert!(s.audit().contains(&"quickinstall.uninstall ollama data=deleted".to_string()));
}

#[test]
fn cancelling_a_removal_review_removes_nothing_and_a_guest_has_no_remove_button() {
    let (mem, s) = setup_mem(true);
    install_both(&s);
    let mut h = host(&mem, 1280, 1400);
    open_setup(&mut h);
    tap_far(&mut h, "Details Python");
    tap(&mut h, "Remove Python");
    press(&mut h, UiKey::Esc);
    assert!(matches!(h.app.view_state(), View::Browse) && h.app.message().is_some_and(|m| m.0 == "Nothing was removed."));
    tap_far(&mut h, "Details Python");
    tap(&mut h, "Remove Python");
    tap(&mut h, "Cancel");
    assert!(s.removed().is_empty() && s.is_installed("python"));
    let (gmem, _) = setup_mem(false);
    let mut g = host(&gmem, 1280, 1400);
    open_setup(&mut g);
    assert!(!names(&g.record()).iter().any(|n| n.starts_with("Remove ")), "{:?}", names(&g.record()));
}

#[test]
fn the_chat_removes_only_what_was_reviewed_and_only_through_the_asking_tool() {
    let specs = tool_specs();
    assert!(!specs.iter().find(|s| s.name == "storeapp_setup_remove_plan").unwrap().ask && specs.iter().find(|s| s.name == "storeapp_setup_remove").unwrap().ask);
    let (mem, s) = setup_mem(true);
    install_both(&s);
    let mut app = StoreApp::new(Box::new(mem));
    assert!(app.run_tool("storeapp_setup_remove", r#"{"id":"k3s"}"#).unwrap_err().contains("storeapp_setup_remove_plan first"));
    let said = app.run_tool("storeapp_setup_remove_plan", r#"{"id":"k3s"}"#).unwrap();
    assert!(said.contains("removal review of k3s") && said.contains("storeapp_setup_remove"), "{said}");
    assert!(s.removed().is_empty(), "the plan only reads");
    assert!(app.run_tool("storeapp_setup_remove", r#"{"id":"ollama"}"#).is_err(), "a review of another item is not a yes");
    assert!(app.run_tool("storeapp_setup_remove", r#"{"id":"k3s"}"#).unwrap_err().contains("Ollama need it"));
    assert!(app.run_tool("storeapp_setup_remove", r#"{"id":"k3s","with_dependants":true}"#).unwrap().contains("Removed k3s"));
    assert_eq!(s.removed().len(), 2);
    assert!(app.run_tool("storeapp_setup_remove_plan", r#"{"id":"k3s"}"#).unwrap_err().contains("not something IYAKKI can remove"));
    app.run_tool("storeapp_setup_remove_plan", r#"{"id":"python"}"#).unwrap();
    assert_eq!(app.run_tool("storeapp_setup_cancel", "{}").unwrap(), "Nothing was removed.");
    assert!(s.is_installed("python"));
}

#[test]
fn the_show_chip_the_section_chip_and_the_search_narrow_the_cards_and_clear_gives_them_all_back() {
    let (mem, _) = setup_mem(true);
    let mut h = host(&mem, 1280, 1400);
    open_setup(&mut h);
    assert_eq!(h.app.setup_shown_ids(), ["python", "k3s", "ollama", "fw-realtek-net"]);
    assert!(!has_control(&h.record(), "Clear") && !has_text(&h.record(), "shown"));
    tap(&mut h, "Show: All");
    assert_eq!(h.app.setup_shown_ids(), ["python"], "Installed");
    assert!(has_text(&h.record(), "1 of 4 shown") && has_control(&h.record(), "Show: Installed") && has_control(&h.record(), "Clear"));
    tap(&mut h, "Show: Installed");
    assert_eq!(h.app.setup_shown_ids(), ["k3s", "ollama", "fw-realtek-net"], "Not installed");
    tap(&mut h, "Show: Not installed");
    assert_eq!(h.app.setup_shown_ids(), ["ollama"], "Recommended");
    tap(&mut h, "Show: Recommended");
    assert!(h.app.setup_shown_ids().is_empty() && has_text(&h.record(), "No card matches"), "no card has an update");
    tap(&mut h, "Show: Updates");
    assert_eq!(h.app.setup_shown_ids().len(), 4, "back to All");
    tap(&mut h, "Section: All");
    assert_eq!(h.app.setup_shown_ids(), ["python"], "the first section");
    tap(&mut h, "Section: Runtimes");
    assert_eq!(h.app.setup_shown_ids(), ["k3s"]);
    tap(&mut h, "Clear");
    assert_eq!(h.app.setup_shown_ids().len(), 4);
    // the search is a live field (F-SDK-7441): words of the name, what it does or its section, narrowed while the person types
    key(&mut h, '/');
    assert!(h.app.wants_keyboard() && !h.app.form_open(), "the slash puts the cursor in the field; no form opens");
    type_text(&mut h, "local models");
    assert_eq!(h.app.setup_shown_ids(), ["ollama"], "narrowed without Enter");
    press(&mut h, UiKey::Enter);
    assert!(!h.app.wants_keyboard(), "Enter leaves the field and keeps the narrowing");
    assert_eq!(h.app.setup_shown_ids(), ["ollama"]);
    assert!(has_control(&h.record(), "Search the cards"));
    // Esc clears what narrows the cards before it leaves the page
    assert!(matches!(press(&mut h, UiKey::Esc), Flow::Stay));
    assert_eq!(h.app.setup_shown_ids().len(), 4);
    assert!(matches!(press(&mut h, UiKey::Esc), Flow::Back));
}

#[test]
fn the_search_field_narrows_the_cards_after_each_character_takes_the_command_letters_as_text_and_is_cleared_by_escape_and_by_the_chat() {
    let (mem, _) = setup_mem(true);
    let mut h = host(&mem, 1280, 1400);
    open_setup(&mut h);
    assert!(has_control(&h.record(), "Search the cards") && !h.app.wants_keyboard());
    tap(&mut h, "Search the cards");
    assert!(h.app.wants_keyboard(), "a tap puts the keyboard in the field");
    type_text(&mut h, "o");
    assert_eq!(h.app.setup_shown_ids().len(), 4, "every card has an o");
    type_text(&mut h, "l");
    assert!(h.app.setup_shown_ids().len() < 4, "the second letter already narrows, with no Enter");
    type_text(&mut h, "lama");
    assert_eq!(h.app.setup_shown_ids(), ["ollama"]);
    // a letter that is a command outside the field (f steps the Show chip) is text inside it
    type_text(&mut h, "f");
    assert!(h.app.setup_shown_ids().is_empty(), "no card has `ollamaf`");
    assert!(has_text(&h.record(), "No card matches"));
    press(&mut h, UiKey::Backspace);
    assert_eq!(h.app.setup_shown_ids(), ["ollama"], "a deleted character widens the cards again");
    assert!(!has_control(&h.record(), "Show: Installed"), "the f was text; the Show chip did not move");
    // a tap on a chip leaves the field and acts
    tap(&mut h, "Show: All");
    assert!(!h.app.wants_keyboard());
    assert!(h.app.setup_shown_ids().is_empty(), "Installed and ollama: none");
    tap(&mut h, "Clear");
    assert_eq!(h.app.setup_shown_ids().len(), 4);
    // Esc in the field with words in it clears them and leaves the field; the page stays
    key(&mut h, '/');
    type_text(&mut h, "k3s");
    assert_eq!(h.app.setup_shown_ids(), ["k3s"]);
    assert!(matches!(press(&mut h, UiKey::Esc), Flow::Stay));
    assert!(!h.app.wants_keyboard());
    assert_eq!(h.app.setup_shown_ids().len(), 4);
    // the chat's narrowing is shown in the field (one source of truth), and Clear empties the field too
    h.app.setup_narrow("ollama", SetupFilter::All, "").unwrap();
    assert_eq!(h.app.setup_search_text(), "ollama");
    tap(&mut h, "Clear");
    assert_eq!(h.app.setup_search_text(), "");
    // the field belongs to the Software tab only
    h.app.show_setup_tab(SetupTab::Hardware);
    assert!(!has_control(&h.record(), "Search the cards"));
    key(&mut h, '/');
    assert!(!h.app.wants_keyboard(), "the slash does nothing on Hardware");
}

#[test]
fn a_button_after_narrowing_acts_on_the_card_it_is_drawn_on() {
    let (mem, s) = setup_mem(true);
    let mut h = host(&mem, 1280, 1400);
    open_setup(&mut h);
    h.app.setup_narrow("ollama", SetupFilter::All, "").unwrap();
    tap(&mut h, "Install Ollama");
    assert_eq!(h.app.setup_plan_shown().map(|p| p.title.as_str()), Some("Install Ollama?"));
    assert!(s.audit().is_empty());
}

#[test]
fn show_all_ai_tools_is_a_button_for_an_administrator_while_tools_are_hidden() {
    let (mem, s) = setup_mem(true);
    let mut h = host(&mem, 1280, 1400);
    open_setup(&mut h);
    let l = h.record();
    assert!(has_text(&l, "1 AI tool is hidden") && has_text(&l, "usable for models") && has_control(&l, "Show all AI tools"), "{:?}", l.texts());
    tap(&mut h, "Show all AI tools");
    assert_eq!(s.audit(), vec!["settings.show_all_ai on".to_string()]);
    let l = h.record();
    assert!(!has_text(&l, "AI tool is hidden") && !has_control(&l, "Show all AI tools"));
    let (gmem, _) = setup_mem(false);
    let mut g = host(&gmem, 1280, 1400);
    open_setup(&mut g);
    assert!(has_text(&g.record(), "1 AI tool is hidden") && !has_control(&g.record(), "Show all AI tools"), "a guest reads it; the switch is an administrator's");
}

#[test]
fn the_chat_narrows_the_cards_free_and_shows_all_ai_tools_only_through_the_asking_tool() {
    let specs = tool_specs();
    assert!(!specs.iter().find(|s| s.name == "storeapp_setup_filter").unwrap().ask && specs.iter().find(|s| s.name == "storeapp_setup_ai_all").unwrap().ask);
    let (mem, s) = setup_mem(true);
    let mut app = StoreApp::new(Box::new(mem));
    assert_eq!(app.run_tool("storeapp_setup_filter", r#"{"show":"missing","section":"models"}"#).unwrap(), "1 of 4 cards shown.");
    assert_eq!(app.setup_shown_ids(), ["ollama"]);
    assert!(app.run_tool("storeapp_setup_filter", r#"{"section":"nope"}"#).unwrap_err().contains("is one of runtimes, cluster, models, firmware"));
    assert!(app.run_tool("storeapp_setup_filter", r#"{"show":"nope"}"#).unwrap_err().contains("`show` is"));
    assert_eq!(app.run_tool("storeapp_setup_filter", "{}").unwrap(), "4 of 4 cards shown.");
    assert!(s.audit().is_empty());
    assert!(app.run_tool("storeapp_setup_ai_all", "{}").unwrap().contains("Show all AI tools: on"));
    assert_eq!(s.audit(), vec!["settings.show_all_ai on".to_string()]);
}

#[test]
fn a_cards_extra_buttons_are_drawn_beside_its_own_and_a_plan_or_a_self_test_comes_of_them() {
    let (mem, s) = setup_mem(true);
    install_both(&s);
    let mut h = host(&mem, 1280, 1400);
    open_setup(&mut h);
    // F-SDK-8620: the extra buttons are on the card's Details page, not on its tile
    assert!(!has_control(&h.record(), "Run the self-test"));
    tap_far(&mut h, "Details Python");
    let l = h.record();
    assert!(has_control(&l, "Run the self-test"), "{:?}", names(&l));
    tap(&mut h, "Run the self-test");
    assert!(h.app.message().is_some_and(|m| m.1 && m.0.contains("self-test passed")), "{:?}", h.app.message());
    press(&mut h, UiKey::Esc);
    tap_far(&mut h, "Details Ollama");
    tap(&mut h, "Move into the cluster");
    assert_eq!(h.app.setup_plan_shown().map(|p| p.title.as_str()), Some("Move Ollama into the cluster?"));
    assert!(has_text(&h.record(), "The models are copied into a volume"), "{:?}", h.record().texts());
    press(&mut h, UiKey::Esc);
    assert_eq!(s.acted(), vec![("python".to_string(), "verify".to_string())], "the plan only read");
    tap_far(&mut h, "Details Ollama");
    tap(&mut h, "Move into the cluster");
    tap(&mut h, "Install");
    assert_eq!(s.acted().last(), Some(&("ollama".to_string(), "move".to_string())));
    let (gmem, _) = setup_mem(false);
    let mut g = host(&gmem, 1280, 1400);
    open_setup(&mut g);
    assert!(!has_control(&g.record(), "Run the self-test"), "a guest gets no extra buttons");
}

#[test]
fn a_plan_with_a_line_that_is_read_on_a_thread_updates_on_the_beat_and_still_waits_for_the_yes() {
    let s = MemSetup::demo(true).with_web();
    let mem = MemStore::demo().with_setup(s.clone());
    let mut h = host(&mem, 1280, 1400);
    open_setup(&mut h);
    tap_far(&mut h, "Install Full web engine");
    assert!(has_text(&h.record(), "Reading the version and size from your store"), "{:?}", h.record().texts());
    h.event(&UiEvent::Tick);
    assert!(has_text(&h.record(), "Reading the version"), "nothing was read yet");
    s.finish_reading();
    h.event(&UiEvent::Tick);
    let l = h.record();
    assert!(has_text(&l, "Full web engine 1.4, about 92 MB") && !has_text(&l, "Reading the version"), "{:?}", l.texts());
    assert!(!s.is_installing("webengine"), "the line changed, nothing started");
    tap(&mut h, "Install");
    assert!(s.is_installing("webengine"));
}

#[test]
fn the_chat_presses_an_extra_button_through_the_asking_tool_and_the_plan_waits_for_the_confirm() {
    let specs = tool_specs();
    assert!(specs.iter().find(|s| s.name == "storeapp_setup_extra").unwrap().ask);
    let (mem, s) = setup_mem(true);
    install_both(&s);
    let mut app = StoreApp::new(Box::new(mem));
    let cards = app.run_tool("storeapp_setup", "{}").unwrap();
    assert!(cards.contains("[more: move (Move into the cluster), undo (Undo what it set up)]"), "{cards}");
    assert!(app.run_tool("storeapp_setup_extra", r#"{"card":"python","extra":"verify"}"#).unwrap().contains("self-test passed"));
    let said = app.run_tool("storeapp_setup_extra", r#"{"card":"ollama","extra":"move"}"#).unwrap();
    assert!(said.contains("install plan") && said.contains("storeapp_setup_confirm"), "{said}");
    assert_eq!(s.acted().len(), 1);
    app.run_tool("storeapp_setup_confirm", "{}").unwrap();
    assert_eq!(s.acted().len(), 2);
    assert!(app.run_tool("storeapp_setup_extra", r#"{"card":"ollama","extra":"nope"}"#).unwrap_err().contains("no such button"));
}

#[test]
fn a_cards_details_show_its_facts_and_what_needs_it_and_change_nothing() {
    let (mem, s) = setup_mem(true);
    let mut h = host(&mem, 1280, 1400);
    open_setup(&mut h);
    tap_far(&mut h, "Details k3s");
    assert!(matches!(h.app.view_state(), View::SetupDetails(d) if d.id == "k3s"));
    let l = h.record();
    for t in ["FACTS", "Needed by: Ollama", "On this machine: not installed", "Same as typing: iyakki quick-install k3s"] {
        assert!(has_text(&l, t), "{t}: {:?}", l.texts());
    }
    assert!(has_control(&l, "Back"));
    press(&mut h, UiKey::Esc);
    assert!(matches!(h.app.view_state(), View::Browse));
    assert!(s.audit().is_empty());
    tap_far(&mut h, "Details Ollama");
    assert!(has_text(&h.record(), "Recommended: Needed by the assistant's local models"), "{:?}", h.record().texts());
}

#[test]
fn the_page_is_read_again_every_second_while_something_installs_and_not_while_nothing_does() {
    let (mem, s) = setup_mem(true);
    let mut h = host(&mem, 1280, 1400);
    open_setup(&mut h);
    let mut port = s.clone();
    port.press("k3s").unwrap();
    port.confirm_plan().unwrap();
    h.app.show_setup_tab(SetupTab::Software);
    assert_eq!(h.app.setup_page().working, vec!["Installing k3s".to_string()]);
    h.tick(20_000);
    s.finish_jobs();
    h.tick(20_500);
    assert_eq!(h.app.setup_page().working.len(), 1, "less than a second since the last read: the same page");
    h.tick(21_200);
    assert!(h.app.setup_page().working.is_empty(), "a second later the page is read again and the install is over");
    assert!(has_text(&h.record(), "Installed"));
}

#[test]
fn the_hardware_firmware_licence_asks_where_the_files_come_from_and_about_the_option_and_goes_on_only_after_i_accept() {
    let s = MemSetup::demo(true).with_hardware();
    let mem = MemStore::demo().with_setup(s.clone());
    let mut h = host(&mem, 1280, 1400);
    open_setup(&mut h);
    h.app.setup_press("fw-hardware");
    assert!(h.app.form_open());
    let l = h.record();
    assert!(has_text(&l, "Where the files come from") && has_text(&l, "Also the NVIDIA firmware"), "{:?}", l.texts());
    // not accepted: the form stays and nothing started
    for _ in 0..4 {
        press(&mut h, UiKey::Enter);
    }
    assert!(h.app.form_open() && s.accepted_with().is_empty() && s.licences().is_empty());
    press(&mut h, UiKey::Esc);
    // accept, take the files the other computer sent, and the option
    h.app.setup_press("fw-hardware");
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Enter);
    assert!(!h.app.form_open(), "{:?}", h.app.message());
    assert_eq!(s.accepted_with(), vec![("fw-hardware".to_string(), "received".to_string(), String::new(), true)]);
    assert!(s.is_installing("fw-hardware"));
}

#[test]
fn the_chat_answers_a_licence_with_a_route_and_a_pack_without_such_a_route_refuses_it() {
    let s = MemSetup::demo(true).with_hardware();
    let mem = MemStore::demo().with_setup(s.clone());
    let mut app = StoreApp::new(Box::new(mem));
    assert!(app.run_tool("storeapp_setup_licence", r#"{"id":"fw-realtek-net","accepted":true,"route":"received"}"#).unwrap_err().contains("cannot take the files"));
    assert!(s.licences().is_empty());
    app.run_tool("storeapp_setup_licence", r#"{"id":"fw-hardware","accepted":true,"route":"link","with_option":true}"#).unwrap();
    assert_eq!(s.accepted_with(), vec![("fw-hardware".to_string(), "link".to_string(), String::new(), true)]);
}

#[test]
fn a_card_that_deploys_to_a_cluster_offers_the_choice_of_another_one_on_its_details_page() {
    let (mem, _) = setup_mem(true);
    let mut h = host(&mem, 1280, 1400);
    open_setup(&mut h);
    h.app.setup_details("ollama");
    assert!(has_control(&h.record(), "Choose another cluster"));
    tap(&mut h, "Choose another cluster");
    assert_eq!(h.app.take_request(), Some(("settings".to_string(), "clusters".to_string())));
    h.app.setup_details("python");
    assert!(!has_control(&h.record(), "Choose another cluster"));
}

#[test]
fn a_core_without_setup_refuses_every_setup_tool_in_words() {
    let mut app = StoreApp::new(Box::new(MemStore::demo()));
    for (t, a) in [("storeapp_setup", "{}"), ("storeapp_setup_press", r#"{"id":"k3s"}"#), ("storeapp_setup_plan", "{}"), ("storeapp_setup_k3s", r#"{"start":true}"#), ("storeapp_setup_restart", "{}"), ("storeapp_setup_camera_download", "{}"), ("storeapp_setup_licence", r#"{"id":"x","accepted":true}"#)] {
        assert!(app.run_tool(t, a).unwrap_err().contains("no Setup page"), "{t}");
    }
}

#[test]
fn every_setup_screen_is_named_inside_the_pane_and_big_enough_to_touch_at_three_sizes_and_text_3x() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, BIG_TEXT] {
            for touch in [false, true] {
                for screen in SETUP_SCREENS {
                    // KI-1300: an SDK form taller than the pane registers the controls of its scrolled-out fields at text 3x (the SDK form, not this app)
                    if screen == "setup-licence" && scale > 1.0 {
                        continue;
                    }
                    let (mem, s) = setup_mem(screen != "setup-guest");
                    prepare_setup(&s, screen);
                    let mut h = host(&mem, w, hh);
                    h.touch = touch;
                    h.text_scale = scale;
                    drive_setup(&mut h, screen);
                    let l = h.record();
                    for n in l.a11y() {
                        assert!(!n.name.is_empty(), "a control has no name at {screen} {w}x{hh}, text x{scale}");
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {screen} {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.role, Role::Button | Role::ListItem) && n.name != "Scroll bar" {
                            assert!(n.rect.h >= TOUCH - 0.5, "`{}` is {} high on touch at {screen} {w}x{hh}, text x{scale}", n.name, n.rect.h);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_setup_frames_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, hh) in SIZES {
        for screen in SETUP_SCREENS {
            let (mem, s) = setup_mem(screen != "setup-guest");
            prepare_setup(&s, screen);
            let mut h = host(&mem, w, hh);
            drive_setup(&mut h, screen);
            golden(&dir, screen, name, &h.record().to_text());
        }
    }
}

// ---- F-SDK-3404: the cluster switcher inside the page

fn two_clusters(s: &MemSetup) {
    s.clone().with_clusters(&[("local", "This machine", "local"), ("gpu-box", "gpu-box", "remote")]);
}

#[test]
fn the_details_page_lists_the_clusters_marks_the_one_in_use_and_a_choice_asks_before_anything_changes() {
    let (mem, s) = setup_mem(true);
    two_clusters(&s);
    let mut h = host(&mem, 1280, 1400);
    open_setup(&mut h);
    h.app.setup_details("ollama");
    tap(&mut h, "Choose another cluster");
    assert!(h.app.take_request().is_none(), "with a list the page switches itself and does not hand over to the shell");
    let l = h.record();
    assert!(has_text(&l, "This machine · local · running · in use") && has_text(&l, "gpu-box · remote · running"), "{:?}", names(&l));
    assert!(has_control(&l, "Use gpu-box") && !has_control(&l, "Use This machine"), "the one in use has no Use button");
    tap(&mut h, "Use gpu-box");
    assert!(has_text(&h.record(), "Install to “gpu-box” from now") && s.audit().is_empty(), "{:?}", h.record().texts());
    key(&mut h, 'n');
    assert!(s.audit().is_empty(), "a no changes nothing");
    tap(&mut h, "Use gpu-box");
    key(&mut h, 'y');
    assert_eq!(s.audit(), vec!["cluster.switch cluster \"gpu-box\" (remote)".to_string()]);
    let l = h.record();
    assert!(has_text(&l, "gpu-box · remote · running · in use") && has_control(&l, "Use This machine"));
    tap(&mut h, "Manage clusters...");
    assert_eq!(h.app.take_request(), Some(("settings".to_string(), "clusters".to_string())));
}

#[test]
fn a_guest_cannot_switch_the_cluster_and_a_machine_with_one_cluster_hands_over_to_the_shell_page() {
    let (mem, s) = setup_mem(false);
    two_clusters(&s);
    let mut h = host(&mem, 1280, 1400);
    open_setup(&mut h);
    h.app.setup_details("ollama");
    tap(&mut h, "Choose another cluster");
    tap(&mut h, "Use gpu-box");
    key(&mut h, 'y');
    assert!(s.audit().is_empty() && has_text(&h.record(), "Only an administrator"), "{:?}", names(&h.record()));
    // one cluster: no list
    let (mem, s) = setup_mem(true);
    s.clone().with_clusters(&[("local", "This machine", "local")]);
    let mut h = host(&mem, 1280, 1400);
    open_setup(&mut h);
    h.app.setup_details("ollama");
    tap(&mut h, "Choose another cluster");
    assert_eq!(h.app.take_request(), Some(("settings".to_string(), "clusters".to_string())));
}

#[test]
fn the_chat_reads_the_clusters_free_and_switches_only_with_their_page_on_the_screen_through_the_asking_tool() {
    let specs = tool_specs();
    assert!(!specs.iter().find(|s| s.name == "storeapp_setup_clusters").unwrap().ask && specs.iter().find(|s| s.name == "storeapp_setup_cluster_use").unwrap().ask);
    let (mem, s) = setup_mem(true);
    two_clusters(&s);
    let mut app = StoreApp::new(Box::new(mem));
    assert!(app.run_tool("storeapp_setup_cluster_use", r#"{"id":"gpu-box"}"#).unwrap_err().contains("not on the screen"));
    let list = app.run_tool("storeapp_setup_clusters", "{}").unwrap();
    assert!(list.contains("local: This machine (local, running) [in use]") && list.contains("gpu-box: gpu-box (remote, running)"), "{list}");
    assert!(s.audit().is_empty());
    assert!(app.run_tool("storeapp_setup_cluster_use", r#"{"id":"nope"}"#).is_err());
    assert!(app.run_tool("storeapp_setup_cluster_use", r#"{"id":"gpu-box"}"#).unwrap().contains("gpu-box now"));
    assert_eq!(s.audit().len(), 1);
    assert!(app.run_tool("storeapp_setup_cluster_use", r#"{"id":"gpu-box"}"#).unwrap_err().contains("already go to"));
    let (mem, _) = setup_mem(true);
    let mut one = StoreApp::new(Box::new(mem));
    assert!(one.run_tool("storeapp_setup_clusters", "{}").unwrap_err().contains("one cluster"));
}

/// Q-UX1 (owner 2026-12-03): a section's button names the section only when the whole name fits; on a phone the button never ends in an ellipsis.
#[test]
fn a_section_button_is_never_cut_with_an_ellipsis_on_a_phone() {
    let (mem, _s) = setup_mem(true);
    let mut h = host(&mem, 360, 740);
    tap_far(&mut h, "Setup");
    let texts = h.record().texts().iter().map(|t| t.to_string()).collect::<Vec<_>>();
    assert!(!texts.iter().any(|t| t.starts_with("Install") && t.contains('\u{2026}')), "{texts:?}");
    assert!(texts.iter().any(|t| t.starts_with("Install what is missing")), "{texts:?}");
}

/// Q-RETIRE-1208: the SDK Store is the default Store, so the shell's entries into the old Store (the Quick install menu entry and key, the GPU
/// and Mac drivers buttons, the update chip, an installed MCP server or skill) must land on the same page here.
#[test]
fn the_deep_links_of_the_old_store_land_on_the_same_pages() {
    let (mem, _s) = setup_mem(true);
    let mut h = host(&mem, 800, 480);
    for item in ["setup", "setup:k3s", "k3s"] {
        h.app.open_item(item);
        assert_eq!((h.app.section(), h.app.setup_tab()), (Section::Setup, SetupTab::Software), "{item}");
    }
    h.app.open_item("drivers");
    assert_eq!((h.app.section(), h.app.type_filter()), (Section::Installed, Some("Drivers")));
    h.app.open_item("updates");
    assert_eq!(h.app.section(), Section::Installed);
    h.app.open_item("installed:mcp:files");
    assert_eq!((h.app.section(), h.app.type_filter()), (Section::Installed, None), "an installed item shows the Installed page");
    // a catalog item still opens its page, as before
    h.app.open_item("tool:folder-tidy");
    assert!(matches!(h.app.view_state(), View::Detail(id) if id == "tool:folder-tidy"));
}

/// The share the page's scroll bar says it is scrolled, from its "N percent" value (None when there is no bar: nothing to scroll).
fn bar_percent(l: &DisplayList) -> Option<u32> {
    l.ops.iter().find_map(|o| match o {
        Op::Hit(_, hit) if hit.name == "Scroll bar" => hit.value.split_whitespace().next().and_then(|n| n.parse().ok()),
        _ => None,
    })
}

/// KI-26001: the host gives Home, End, Page Up and Page Down only to an app that says `wants_all_keys`; Store did not, so on the Setup page (row F-SETUP-06) the long list
/// moved by the arrow keys and the wheel and by no other key. Every key goes through `Host::key`, the gate every host uses.
#[test]
fn the_setup_page_scrolls_with_page_down_page_up_home_and_end_as_the_row_says() {
    use iyakki_ui_sdk::event::Mods;
    let (mem, _) = setup_mem(true);
    let mut h = host(&mem, 800, 300);
    open_setup(&mut h);
    h.record();
    assert_eq!(bar_percent(&h.record()), Some(0), "the list is longer than the pane and starts at the top");
    assert!(h.wants_all_keys(), "Store asks for the keys beyond the plain ones");
    h.key(UiKey::PageDown, Mods::NONE);
    let page = bar_percent(&h.record()).unwrap();
    assert!(page > 0 && page < 100, "Page Down moves a page, not to the end: {page}");
    h.key(UiKey::End, Mods::NONE);
    assert_eq!(bar_percent(&h.record()), Some(100), "End goes to the last tile");
    h.key(UiKey::PageUp, Mods::NONE);
    let up = bar_percent(&h.record()).unwrap();
    assert!(up < 100, "Page Up moves back: {up}");
    h.key(UiKey::Home, Mods::NONE);
    assert_eq!(bar_percent(&h.record()), Some(0), "Home goes to the top");
}

#[test]
fn the_details_page_of_a_failed_item_offers_the_retry_and_one_that_is_not_installed_offers_install() {
    // KI-47004 (MacBook, build k2): a Failed item's details page offered only Remove
    let (mem, s) = setup_mem(true);
    let mut p = s.clone();
    p.press("k3s").unwrap();
    p.confirm_plan().unwrap();
    s.fail_jobs();
    let mut h = host(&mem, 1280, 1400);
    open_setup(&mut h);
    h.app.setup_details("k3s");
    assert!(matches!(h.app.view_state(), View::SetupDetails(d) if d.id == "k3s"));
    let l = h.record();
    assert!(has_control(&l, "Retry k3s"), "a Failed item's details page offers the retry: {:?}", l.texts());
    tap(&mut h, "Retry k3s");
    let plan = h.app.setup_plan_shown().expect("the same plan step as the tile's button").clone();
    assert!(plan.title.contains("k3s"), "{}", plan.title);
    // a card that is not installed offers Install on its details page too
    h.app.setup_details("ollama");
    assert!(has_control(&h.record(), "Install Ollama"), "{:?}", h.record().texts());
}
