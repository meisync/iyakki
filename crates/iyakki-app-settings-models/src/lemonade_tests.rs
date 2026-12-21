//! The Lemonade, Model host and Model options panels on the in-memory ports: the model list is a chooser whose rows follow a download's percent on every beat,
//! what a model can be used for follows its type, a download or a load asks first, a server on another machine gets sound only after a yes, a model host is
//! tested and added with a key that never leaves the port, and a request option is a number the port checks.

use super::kit_tests::*;
use crate::lemonade::LemonadePanel;
use crate::modelhost::ModelHostPanel;
use crate::modelopts::ModelOptsPanel;
use crate::page::{Body, Pg};
use crate::ports::*;
use iyakki_settings_panel::{Open, SettingsPanel};
use iyakki_ui_sdk::event::UiKey;

fn lem(admin: bool) -> (MemLemonade, H<LemonadePanel>) {
    let m = MemLemonade::new(admin);
    let h = host(crate::lemonade::panel(Box::new(m.clone())), TALL);
    (m, h)
}

fn mh(admin: bool) -> (MemModelHost, H<ModelHostPanel>) {
    let m = MemModelHost::new(admin);
    let h = host(crate::modelhost::panel(Box::new(m.clone())), TALL);
    (m, h)
}

fn mo(admin: bool) -> (MemModelOpts, H<ModelOptsPanel>) {
    let m = MemModelOpts::new(admin);
    let h = host(crate::modelopts::panel(Box::new(m.clone())), TALL);
    (m, h)
}

/// Choose the row with this id in the open chooser (Down from the top, then Enter).
fn choose_row<B: Body>(h: &mut H<Pg<B>>, id: &str) {
    let rows = h.app.p.modals().pick_rows();
    let at = rows.iter().position(|r| r == id).unwrap_or_else(|| panic!("no row {id:?} in {rows:?}"));
    for _ in 0..at {
        press(h, UiKey::Down);
    }
    press(h, UiKey::Enter);
}

// ---- Lemonade ----

#[test]
fn the_page_says_what_the_server_has_and_where_it_runs() {
    let (_m, mut h) = lem(true);
    let l = h.record();
    assert!(has_text(&l, "lemonade") && has_text(&l, "localhost (this computer)") && has_text(&l, "Runs on") && has_text(&l, "GPU") && has_text(&l, "4 installed"), "{:?}", l.texts());
    assert!(has_text(&l, "No download is going on."));
    let p = crate::lemonade::panel(Box::new(MemLemonade::new(true)));
    assert!(p.summary().unwrap().contains("4 installed"));
}

#[test]
fn the_model_list_is_a_chooser_whose_rows_follow_a_download_on_every_beat() {
    let (m, mut h) = lem(true);
    key(&mut h, 'm');
    assert!(h.app.p.modals().is_pick());
    assert_eq!(h.app.p.modals().pick_rows(), ["Qwen3-8B", "nomic-embed", "whisper-small", "kokoro", "SD-Turbo"]);
    let l = h.record();
    assert!(has_text(&l, "Image") && has_text(&l, "not downloaded"));
    assert!(!has_text(&l, "downloading"));
    m.set_progress("SD-Turbo", Some(40));
    beat(&mut h);
    let l = h.record();
    assert!(has_text(&l, "downloading 40%"), "{:?}", l.texts());
    m.set_progress("SD-Turbo", Some(85));
    beat(&mut h);
    assert!(has_text(&h.record(), "downloading 85%"));
    press(&mut h, UiKey::Esc);
    assert!(has_text(&h.record(), "Downloading SD-Turbo: 85%"), "the page shows the progress too");
}

#[test]
fn a_download_asks_first_naming_the_model_its_size_and_the_place_and_is_audited() {
    let (m, mut h) = lem(true);
    key(&mut h, 'm');
    choose_row(&mut h, "SD-Turbo");
    assert!(has_text(&h.record(), "Download"), "the actions of a model not downloaded");
    press(&mut h, UiKey::Enter);
    let l = h.record();
    assert!(has_text(&l, "Download SD-Turbo (2.6 GB)") && has_text(&l, "localhost (this computer)"), "{:?}", l.texts());
    assert!(m.audited().is_empty(), "nothing before the yes");
    tap(&mut h, "Download");
    assert!(m.audited().contains(&("settings.lemonade.pull".to_string(), "lemonade/SD-Turbo".to_string())));
    assert!(has_text(&h.record(), "Downloading SD-Turbo; the progress shows below."));
    assert!(has_text(&h.record(), "Downloading SD-Turbo: 0%"));
}

/// F-SDK-560: an Omni collection: Use all parts, Install missing parts and Undo, each after a question that names the parts and the place, each audited
/// only after the yes, and the Undo straight away (it only puts the old choices back).
#[test]
fn an_omni_collection_uses_all_parts_installs_the_missing_ones_and_undoes_after_a_question_and_is_audited() {
    let m = MemLemonade::with_collection(true);
    let mut h = host(crate::lemonade::panel(Box::new(m.clone())), TALL);
    key(&mut h, 'm');
    choose_row(&mut h, "omni-studio");
    let l = h.record();
    assert!(has_text(&l, "Use all parts") && has_text(&l, "Install missing parts") && has_text(&l, "Undo the last Use all parts"), "{:?}", l.texts());
    press(&mut h, UiKey::Enter);
    let l = h.record();
    assert!(has_text(&l, "Use all parts of omni-studio") && has_text(&l, "chat Qwen3-VL") && has_text(&l, "localhost (this computer)"), "{:?}", l.texts());
    assert!(m.audited().is_empty() && m.omni_calls().is_empty(), "nothing before the yes");
    tap(&mut h, "Use all parts");
    assert_eq!(m.omni_calls(), vec!["use_all lemonade/omni-studio".to_string()]);
    assert!(m.audited().contains(&("settings.lemonade.use_all_parts".to_string(), "lemonade/omni-studio".to_string())));
    key(&mut h, 'm');
    choose_row(&mut h, "omni-studio");
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    assert!(has_text(&h.record(), "Download the missing parts of omni-studio"), "asks first: it downloads and spends disk");
    tap(&mut h, "Download parts");
    assert_eq!(m.omni_calls()[1], "install lemonade/omni-studio");
    assert!(m.audited().contains(&("settings.lemonade.pull".to_string(), "lemonade/omni-studio".to_string())));
    key(&mut h, 'm');
    choose_row(&mut h, "omni-studio");
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    assert_eq!(m.omni_calls()[2], "undo");
    assert!(m.audited().contains(&("settings.lemonade.use_all_parts_undo".to_string(), "lemonade/omni-studio".to_string())));
    let plain = MemLemonade::with_collection(false);
    let mut h2 = host(crate::lemonade::panel(Box::new(plain.clone())), TALL);
    key(&mut h2, 'm');
    choose_row(&mut h2, "omni-studio");
    assert!(plain.omni_calls().is_empty(), "a plain user chooses nothing here");
}

#[test]
fn what_a_model_can_be_used_for_follows_its_type_and_is_audited() {
    let (m, mut h) = lem(true);
    key(&mut h, 'm');
    choose_row(&mut h, "Qwen3-8B");
    press(&mut h, UiKey::Enter);
    assert_eq!(m.used(), vec![("Qwen3-8B".to_string(), LemAction::UseChat)]);
    assert!(m.audited().contains(&("settings.chat_model".to_string(), "lemonade/Qwen3-8B".to_string())));
    key(&mut h, 'm');
    choose_row(&mut h, "nomic-embed");
    press(&mut h, UiKey::Enter);
    assert!(m.audited().contains(&("settings.embedding_model".to_string(), "lemonade/nomic-embed".to_string())));
}

#[test]
fn a_loaded_model_is_unloaded_at_once_and_a_load_asks_first() {
    let (m, mut h) = lem(true);
    key(&mut h, 'm');
    choose_row(&mut h, "Qwen3-8B");
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    assert!(m.audited().contains(&("settings.lemonade.unload".to_string(), "lemonade/Qwen3-8B".to_string())));
    assert!(has_text(&h.record(), "Working: unloading Qwen3-8B"));
    m.finish(Ok("unloaded".into()));
    beat(&mut h);
    key(&mut h, 'm');
    choose_row(&mut h, "nomic-embed");
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    assert!(has_text(&h.record(), "Load nomic-embed (2.6 GB) into memory"));
    tap(&mut h, "Load");
    assert!(m.audited().contains(&("settings.lemonade.load".to_string(), "lemonade/nomic-embed".to_string())));
}

#[test]
fn sound_goes_to_a_server_on_another_machine_only_after_a_yes() {
    let (m, mut h) = lem(true);
    m.set_remote(true);
    key(&mut h, 'm');
    choose_row(&mut h, "whisper-small");
    press(&mut h, UiKey::Enter);
    let l = h.record();
    assert!(has_text(&l, "runs on another machine") && has_text(&l, "Send sound to lemon-box from now on?"), "{:?}", l.texts());
    assert!(m.used().is_empty() && !m.remote_allowed());
    tap(&mut h, "Yes, send");
    assert!(m.remote_allowed());
    assert_eq!(m.used(), vec![("whisper-small".to_string(), LemAction::UseStt)]);
    assert!(m.audited().iter().any(|(a, d)| a == "settings.voice.remote_ok" && d == "lemonade"));
    assert!(m.audited().iter().any(|(a, d)| a == "settings.voice" && d == "stt lemonade lemonade/whisper-small"));
}

#[test]
fn a_reading_voice_is_chosen_from_the_models_voices() {
    let (m, mut h) = lem(true);
    key(&mut h, 'm');
    choose_row(&mut h, "kokoro");
    press(&mut h, UiKey::Enter);
    assert_eq!(h.app.p.modals().pick_rows(), ["af_heart", "am_adam"]);
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    assert_eq!(m.used(), vec![("kokoro".to_string(), LemAction::UseVoice)]);
    assert!(m.audited().iter().any(|(a, d)| a == "settings.voice" && d == "tts lemonade lemonade/kokoro am_adam"));
}

#[test]
fn a_person_who_is_not_an_administrator_reads_the_models_and_changes_nothing() {
    let (m, mut h) = lem(false);
    key(&mut h, 'm');
    choose_row(&mut h, "Qwen3-8B");
    assert!(!h.app.p.modal_open());
    assert!(h.app.p.status().unwrap().1.contains("Only an administrator can change what it is used for"));
    assert!(m.used().is_empty());
    assert!(action_of(&h.record(), "Runs on").is_none());
    key(&mut h, 'g');
    assert!(m.audited().contains(&("settings.denied".to_string(), "Lemonade".to_string())));
    assert_eq!(m.compute_for_test(), "GPU");
}

#[test]
fn the_server_moves_to_the_cpu_as_a_job_and_the_refresh_is_a_job_too() {
    let (m, mut h) = lem(true);
    tap(&mut h, "Runs on");
    assert!(m.audited().contains(&("settings.lemonade.compute".to_string(), "cpu".to_string())));
    assert!(has_text(&h.record(), "Working: moving Lemonade to the CPU"));
    tap(&mut h, "Refresh");
    assert!(h.app.p.status().unwrap().1.contains("Wait until"));
    m.finish(Ok("lemonade: 5 models read".into()));
    beat(&mut h);
    assert!(has_text(&h.record(), "CPU") && has_text(&h.record(), "5 models read"));
    tap(&mut h, "Open Models");
    assert_eq!(h.app.p.take_open(), Some(Open::Tab("models".into())));
}

// ---- F-AI-23: where a loaded model lives, Keep the model loaded, Unload now

#[test]
fn the_page_says_where_each_loaded_model_lives_on_the_card_or_in_ram() {
    let (m, mut h) = lem(true);
    let l = h.record();
    assert!(has_text(&l, "In memory") && has_text(&l, "Qwen3-8B (llm) is on GPU: NVIDIA GeForce RTX 4070 Laptop GPU, about 4.9 GB of 8.0 GB."), "{:?}", l.texts());
    m.set_in_memory(&["Qwen3-8B (llm) is in RAM: about 4.9 GB.", "kokoro (tts) is in RAM."]);
    beat(&mut h);
    let l = h.record();
    assert!(has_text(&l, "Qwen3-8B (llm) is in RAM: about 4.9 GB.") && has_text(&l, "kokoro (tts) is in RAM."), "{:?}", l.texts());
    m.set_in_memory(&[]);
    beat(&mut h);
    assert!(has_text(&h.record(), "No model is loaded: Lemonade uses no memory for models now."));
}

#[test]
fn keep_the_model_loaded_steps_through_its_four_times_is_audited_and_is_an_administrators_change() {
    let (m, mut h) = lem(true);
    assert!(has_text(&h.record(), "Keep the model loaded") && has_text(&h.record(), "5 min"));
    // a job: the press never waits for the core; the page shows the new time on the next beat
    tap(&mut h, "Keep the model loaded");
    assert!(has_text(&h.record(), "Working: changing how long a model stays loaded"));
    m.finish(Ok("Keep the model loaded: 15 min.".into()));
    beat(&mut h);
    assert!(has_text(&h.record(), "15 min") && h.app.p.status().unwrap().1.contains("Keep the model loaded: 15 min."));
    key(&mut h, 'k');
    m.finish(Ok("Keep the model loaded: always.".into()));
    beat(&mut h);
    assert_eq!(m.state().keep, "always");
    key(&mut h, 'k');
    m.finish(Ok("Keep the model loaded: 2 min.".into()));
    beat(&mut h);
    assert_eq!(m.state().keep, "2 min");
    assert!(has_text(&h.record(), "2 min"));
    assert!(m.audited().contains(&("settings.lemonade.keep_loaded".to_string(), "15 min".to_string())) && m.audited().contains(&("settings.lemonade.keep_loaded".to_string(), "2 min".to_string())));
    // not an administrator: the time is shown, the row is no button, the key changes nothing
    let (m, mut h) = lem(false);
    assert!(has_text(&h.record(), "5 min") && action_of(&h.record(), "Keep the model loaded").is_none());
    key(&mut h, 'k');
    assert_eq!(m.state().keep, "5 min");
    assert!(m.audited().contains(&("settings.denied".to_string(), "Lemonade".to_string())));
}

#[test]
fn unload_now_is_a_job_that_empties_the_memory_and_only_an_administrator_starts_it() {
    let (m, mut h) = lem(true);
    tap(&mut h, "Unload now");
    assert!(m.audited().contains(&("settings.lemonade.unload_all".to_string(), "lemonade".to_string())), "{:?}", m.audited());
    assert!(has_text(&h.record(), "Working: unloading every model"));
    m.finish(Ok("Unloaded Qwen3-8B: Lemonade holds no model in memory now.".into()));
    beat(&mut h);
    let l = h.record();
    assert!(has_text(&l, "Lemonade holds no model in memory now.") && has_text(&l, "No model is loaded"), "{:?}", l.texts());
    // nothing loaded: no button to press
    assert!(action_of(&l, "Unload now").is_none());
    let (m, mut h) = lem(false);
    assert!(action_of(&h.record(), "Unload now").is_none());
    key(&mut h, 'u');
    assert_eq!(m.state().in_memory.len(), 1, "nothing was unloaded");
    assert!(m.audited().contains(&("settings.denied".to_string(), "Lemonade".to_string())));
}

#[test]
fn the_page_offers_the_memory_tools_reads_the_status_itself_and_leaves_the_changes_to_the_core() {
    let (_m, mut h) = lem(true);
    let names: Vec<String> = h.app.p.tool_specs().into_iter().map(|t| t.name).collect();
    for n in ["lemonade_memory_status", "lemonade_keep_loaded_set", "lemonade_unload_now"] {
        assert!(names.iter().any(|x| x == n), "{n} is not offered: {names:?}");
    }
    let s = h.app.p.run_tool("lemonade_memory_status", "{}").unwrap();
    assert!(s.contains("on GPU: NVIDIA GeForce RTX 4070 Laptop GPU") && s.contains("Keep the model loaded: 5 min"), "{s}");
    assert!(h.app.p.run_tool("lemonade_keep_loaded_set", r#"{"keep":"2"}"#).unwrap_err().contains("core"));
    assert!(h.app.p.run_tool("lemonade_unload_now", "{}").unwrap_err().contains("core"));
}

impl MemLemonade {
    fn compute_for_test(&self) -> String {
        LemonadePort::compute(self)
    }
}

// ---- Model host ----

#[test]
fn the_model_host_is_for_administrators_and_lists_the_kept_hosts() {
    let p = crate::modelhost::panel(Box::new(MemModelHost::new(true)));
    assert!(p.gate().admin_only && p.deep_links() == ["modelhost:"]);
    let (_m, mut h) = mh(true);
    let l = h.record();
    assert!(has_text(&l, "mac-studio") && has_text(&l, "Mac at 192.168.1.20") && has_text(&l, "Kept hosts"));
}

#[test]
fn a_host_is_tested_then_added_with_a_key_that_is_never_shown_or_audited() {
    let (m, mut h) = mh(true);
    key(&mut h, 'e');
    fill(&mut h, &[Some("garage"), Some("192.168.1.44"), Some("sk-CANARY-host-key-9"), Some("")]);
    assert!(!h.app.p.modal_open());
    assert!(has_text(&h.record(), "typed (not shown)"));
    key(&mut h, 'a');
    assert!(has_text(&h.record(), "Working: testing, then adding the host to Models"));
    assert_eq!(m.tested(), vec![("192.168.1.44".to_string(), true)]);
    assert_eq!(m.keys(), vec!["sk-CANARY-host-key-9".to_string()]);
    m.finish(Ok("Added to Models as mac-garage.".into()));
    beat(&mut h);
    let l = h.record();
    assert!(has_text(&l, "mac-garage"));
    for (a, d) in m.audited() {
        assert!(!a.contains("CANARY") && !d.contains("CANARY"), "{a} {d}");
    }
    assert!(!everything(&l).contains("CANARY"));
    assert!(m.audited().iter().any(|(a, d)| a == "settings.modelhost.add" && d.contains("192.168.1.44")));
}

#[test]
fn an_address_outside_the_local_network_needs_the_word_typed_on_purpose() {
    let (m, mut h) = mh(true);
    key(&mut h, 'e');
    fill(&mut h, &[Some("far"), Some("203.0.113.9"), Some(""), Some("")]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "type PUBLIC"));
    fill_again(&mut h, &[Some("far"), Some("203.0.113.9"), Some(""), Some("PUBLIC")]);
    assert!(!h.app.p.modal_open());
    key(&mut h, 't');
    assert_eq!(m.tested(), vec![("203.0.113.9".to_string(), false)]);
}

#[test]
fn a_test_without_an_address_says_so_and_starts_nothing() {
    let (m, mut h) = mh(true);
    key(&mut h, 't');
    assert!(h.app.p.status().unwrap().1.contains("address"));
    assert!(m.tested().is_empty() && m.audited().is_empty());
}

#[test]
fn a_scan_fills_the_address_of_a_found_server() {
    let (m, mut h) = mh(true);
    key(&mut h, 's');
    assert!(has_text(&h.record(), "Working: scanning your local network"));
    m.set_found(vec![FoundRow { address: "192.168.1.77:11434".into(), app: "Ollama".into() }]);
    m.finish(Ok("1 found".into()));
    beat(&mut h);
    tap(&mut h, "192.168.1.77:11434  (Ollama)");
    assert!(has_text(&h.record(), "192.168.1.77:11434"));
    assert!(m.audited().contains(&("settings.modelhost.scan".to_string(), "local /24".to_string())));
}

#[test]
fn a_kept_host_is_published_and_removing_it_asks_first() {
    let (m, mut h) = mh(true);
    tap(&mut h, "More (mac-studio)");
    tap(&mut h, "Publish to the cluster (mac-studio)");
    assert!(m.audited().contains(&("settings.modelhost.action".to_string(), "mac-studio publish".to_string())));
    m.finish(Ok("Published".into()));
    beat(&mut h);
    assert!(has_text(&h.record(), "published to the cluster") && { tap(&mut h, "More (mac-studio)"); action_of(&h.record(), "Take out of the cluster (mac-studio)").is_some() });
    tap(&mut h, "Remove (mac-studio)");
    assert!(has_text(&h.record(), "Remove the model host"));
    assert_eq!(m.host_ids().len(), 1);
    tap_last(&mut h, "Remove");
    assert!(m.host_ids().is_empty());
}

#[test]
fn the_item_modelhost_pc_picks_the_pc() {
    let (_m, mut h) = mh(true);
    h.app.p.open_item("modelhost:pc");
    assert!(has_text(&h.record(), "PC"));
}

// ---- Model options ----

#[test]
fn an_option_is_a_number_the_port_checks_and_the_change_is_audited() {
    let (m, mut h) = mo(true);
    let l = h.record();
    assert!(has_text(&l, "local-ollama") && has_text(&l, "llama3") && has_text(&l, "Options of local-ollama") && has_text(&l, "temperature"));
    tap_part(&mut h, "temperature");
    assert!(has_text(&h.record(), "0 to 2. Lower is steadier"));
    fill(&mut h, &[Some("warm")]);
    assert!(h.app.p.modal_open() && has_text(&h.record(), "temperature: a number"));
    fill_again(&mut h, &[Some("0.2")]);
    assert_eq!(m.value("local-ollama", "temperature").as_deref(), Some("0.2"));
    assert!(m.audited().contains(&("settings.model_options".to_string(), "local-ollama/llama3 temperature".to_string())));
    assert!(has_text(&h.record(), "0.2"));
}

#[test]
fn a_provider_without_a_chat_model_says_to_choose_one_first_and_a_note_names_a_field_it_ignores() {
    let (m, mut h) = mo(true);
    tap_part(&mut h, "openai");
    let l = h.record();
    assert!(has_text(&l, "not used by OpenAI") && has_text(&l, "Choose a chat model for this provider first"));
    assert!(action_part(&l, "thinking_budget").is_none() && action_part(&l, "max_tokens").is_none(), "no field can be changed before a chat model is chosen");
    assert!(m.audited().is_empty());
}

#[test]
fn clearing_all_options_asks_and_a_listed_model_is_chosen_from_the_list() {
    let (m, mut h) = mo(true);
    m.set_field_for_test("local-ollama", "top_p", "0.9");
    key(&mut h, 'c');
    assert!(has_text(&h.record(), "Clear all request options of local-ollama"));
    tap(&mut h, "Clear");
    assert_eq!(m.value("local-ollama", "top_p"), None);
    assert!(m.audited().contains(&("settings.model_options".to_string(), "local-ollama/llama3 cleared".to_string())));
    key(&mut h, 'l');
    assert!(has_text(&h.record(), "Working: asking local-ollama for its models"));
    m.set_list(Ok(vec!["alpha-1".into(), "beta-2".into()]));
    m.finish(Ok(String::new()));
    beat(&mut h);
    assert!(h.app.p.modal_open() && h.app.p.modals().is_pick());
    press(&mut h, UiKey::Down);
    press(&mut h, UiKey::Enter);
    assert!(m.audited().contains(&("settings.chat_model".to_string(), "local-ollama/beta-2".to_string())));
}

#[test]
fn a_list_that_failed_is_said_and_a_user_changes_no_option() {
    let (m, mut h) = mo(true);
    key(&mut h, 'l');
    m.set_list(Err("401 unauthorised".into()));
    m.finish(Ok(String::new()));
    beat(&mut h);
    assert!(h.app.p.status().unwrap().1.contains("401 unauthorised"));
    let (m, mut h) = mo(false);
    assert!(action_of(&h.record(), "List chat models").is_none() && action_of(&h.record(), "Clear all options").is_none());
    key(&mut h, 'c');
    key(&mut h, 'l');
    assert!(m.audited().iter().all(|(a, _)| a == "settings.denied"));
}

impl MemModelOpts {
    fn set_field_for_test(&self, p: &str, f: &str, v: &str) {
        ModelOptsPort::set_field(self, p, f, v).unwrap();
    }
}
