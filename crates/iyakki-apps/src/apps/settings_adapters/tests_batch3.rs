//! Tests of the real ports of the `models` and `voice` Settings areas. Most run on an `Env` over the test's real services in a private data folder (offline,
//! the person `root` or a plain user), so the settings, the vault, the knowledge base, the skills and the consent files are the real ones and nothing of the
//! machine is touched; the Lemonade and voice-service parts run on the old page fake (`FakeB`), which answers what a Lemonade server and the speech services
//! would. Jobs on worker threads are waited for with `wait_until`, never slept on. A canary text stands for every key: it must never come back in an audit
//! line, a sentence, the settings file or a `Debug` text.

use std::rc::Rc;
use std::time::Duration;

use iyakki_app_settings_models::ports::{self as mp, LemonadePort, GeminiPort, ModelHostPort, ModelOptsPort, ModelsPort, RagOrderPort, RagPort, RouterPort, Secret, SkillsPort};
use iyakki_app_settings_voice::ports::{self as vp, AlexaPort, GeminiVoicePort, VoicePort, WakePort};
use iyakki_shared::providers::{Kind, ProviderCfg};
use iyakki_testkit::wait_until;

use super::{models, voice, Env};
use crate::apps::settings::b_fakes_tests::FakeB;
use crate::apps::settings::apps_port::VoiceOps;
use crate::apps::tests::cx_with_admin_store;
use mp::JobPort;

const WAIT: Duration = Duration::from_secs(20);
const CANARY: &str = "CANARY-5d1e77-never-shown";

/// An `Env` over the test's real services: `root` (an administrator) or a plain user, with the vault open.
fn world(tag: &str, admin: bool) -> Env {
    let cx = cx_with_admin_store(tag);
    cx.services.on_login("root", "rootpass12", true);
    let mut env = cx.settings_env();
    if !admin {
        env.admin = false;
        env.policy = iyakki_sec::policy::Role::User.template();
    }
    env
}

/// The same with the old Apps and AI page fake for the services a Lemonade server or the speech engines answer, and its own settings file.
fn world_b(tag: &str, admin: bool) -> (Env, Rc<FakeB>) {
    let mut env = world(tag, admin);
    let fake = Rc::new(FakeB::new(admin, env.dir.join("fakeb")));
    std::fs::create_dir_all(&fake.dir).unwrap();
    env.models = fake.clone();
    env.rag = fake.clone();
    env.voice = fake.clone();
    env.settings = crate::apps::settings::apps_port::BasePort::settings_ref(&*fake);
    (env, fake)
}

fn audited(env: &Env, what: &str) -> bool {
    env.audit_log.recent(500).iter().any(|l| l.contains(what))
}

/// Nothing the adapters touched holds the canary: the audit log, the settings file and the texts handed back.
fn clean(env: &Env, texts: &[String]) {
    assert!(!env.audit_log.recent(500).iter().any(|l| l.contains(CANARY)), "the audit log holds a key");
    let settings = std::fs::read_to_string(env.dir.join("settings.json")).unwrap_or_default();
    assert!(!settings.contains(CANARY), "the settings file holds a key");
    for t in texts {
        assert!(!t.contains(CANARY), "a sentence holds a key: {t}");
    }
}

fn draft(editing: Option<&str>, id: &str, kind: usize, url: &str, key: &str) -> mp::ProviderDraft {
    mp::ProviderDraft { editing: editing.map(String::from), id: id.into(), kind, base_url: url.into(), model: String::new(), key: Secret::new(key), plain_http_ack: false }
}

fn add_provider(env: &Env, id: &str, kind: Kind) {
    let mut cfg = ProviderCfg::new(id, kind);
    cfg.enabled = true;
    cfg.models = vec!["alpha".into(), "beta".into()];
    env.settings_update(&mut |s| s.put_provider(cfg.clone())).unwrap();
}

// ---- the registry ------------------------------------------------------------------------------------------------------------------------

#[test]
fn the_real_registry_has_the_panels_of_the_models_and_voice_areas_with_the_right_titles() {
    let env = world("sb3-registry", true);
    let r = super::real_registry(&env);
    let by_area = |a: &str| r.areas().iter().find(|x| x.area == a).map(|x| x.panels);
    assert_eq!(by_area("models"), Some(9));
    assert_eq!(by_area("voice"), Some(4));
    for tab in ["models", "modelhost", "modelopts", "lemonade", "gemini", "rag", "ragorder", "skills", "modelrouter", "router", "voice", "voicewake", "geminivoice", "alexa", "live", "amazon"] {
        assert!(r.find(tab).is_some(), "{tab} opens a panel");
    }
    for (page, title) in iyakki_app_settings_models::TITLES.iter().chain(iyakki_app_settings_voice::TITLES) {
        assert_eq!(r.panels()[r.find(page).unwrap()].title(), *title, "{page}");
    }
    let mut r = r;
    assert!(matches!(r.open(&iyakki_settings_panel::Open::Item("modelhost:mac".into())), iyakki_app_settings::Opened::Panel(_)), "the item of the Store opens the model host");
    // F-SDK-3701: the links of the Store and the AI IDE (`platform:private-store`, `platform:private-store:manage`) open the Platform services page
    for link in ["platform:private-store", "platform:private-store:manage"] {
        match r.open(&iyakki_settings_panel::Open::Item(link.into())) {
            iyakki_app_settings::Opened::Panel(i) => assert_eq!(r.panels()[i].id(), "platform", "{link}"),
            _ => panic!("{link} opens no page"),
        }
    }
}

// ---- Models ------------------------------------------------------------------------------------------------------------------------------

#[test]
fn a_provider_is_saved_with_its_key_in_the_vault_and_never_in_the_settings_or_the_audit() {
    let env = world("sb3-provider", true);
    let m = models::RealModels::new(&env);
    let said = m.save_provider(&draft(None, "work-openai", 1, "https://api.example.com/v1", CANARY)).unwrap();
    assert!(said.contains("work-openai"));
    let row = m.providers().into_iter().find(|p| p.id == "work-openai").unwrap();
    assert_eq!((row.kind.as_str(), row.key), ("OpenAI", mp::KeyState::Stored));
    assert!(env.vault.system_names().unwrap().contains(&"work-openai-key".to_string()));
    clean(&env, &[said, format!("{row:?}")]);
    assert!(m.save_provider(&draft(None, "work-openai", 1, "", "")).unwrap_err().contains("already exists"));
    assert!(m.save_provider(&draft(None, "Bad Name", 1, "", "")).unwrap_err().contains("lowercase"));
    assert_eq!(m.providers().iter().filter(|p| p.id == "work-openai").count(), 1);
}

#[test]
fn a_rejected_provider_form_stores_nothing_and_a_plain_user_may_not_change_providers() {
    let env = world("sb3-provider-refuse", true);
    let m = models::RealModels::new(&env);
    assert!(m.save_provider(&draft(None, "no-url", 6, "", CANARY)).is_err(), "a compatible server needs an address");
    assert!(!env.vault.system_names().unwrap().contains(&"no-url-key".to_string()), "the key of a rejected form was not stored");
    let plain = world("sb3-provider-plain", false);
    let p = models::RealModels::new(&plain);
    for e in [p.save_provider(&draft(None, "x", 1, "", "")), p.remove_provider("x"), p.toggle_enabled("x"), p.set_key("x", &Secret::new(CANARY)), p.set_price(5), p.toggle_routing_machine()] {
        assert!(e.unwrap_err().contains("Only administrators"));
    }
    assert!(plain.settings_get().providers.is_empty());
    assert!(p.providers().iter().all(|r| r.url.is_empty()), "an address is for administrators");
}

/// F-SDK-8901 (written before the code): the shortening model is the person's OWN setting in the Chat app's data (the key the real chat desk reads), any
/// person may set it, only a model the core lists for them is kept, and automatic removes the key.
#[test]
fn the_shortening_model_is_the_persons_own_setting_in_the_chat_apps_data_and_only_a_listed_model_is_kept() {
    let mut env = world("sb3-shorten", false);
    env.core = std::sync::Arc::new(iyakki_core_fake::FakeCore::new());
    let m = models::RealModels::new(&env);
    let listed: Vec<String> = env.core.assistant().models(&env.user).into_iter().map(|c| c.id).collect();
    assert!(!listed.is_empty(), "the fake core lists a model");
    let c = m.candidates(mp::ModelRole::Shorten, "");
    assert_eq!(c[0].id, mp::AUTO);
    assert_eq!(c.iter().skip(1).map(|c| c.id.clone()).collect::<Vec<_>>(), listed);
    assert_eq!(m.shorten_model(), None);
    m.choose(mp::ModelRole::Shorten, "", &listed[0]).expect("a person who is not an administrator may set their own");
    assert_eq!(env.core.app_data().get(&env.user, crate::apps::sdk_apps::CHAT_APP, "compress_model").as_deref(), Some(listed[0].as_str()));
    assert_eq!(m.shorten_model().as_deref(), Some(listed[0].as_str()));
    assert!(m.choose(mp::ModelRole::Shorten, "", "nobody/none").unwrap_err().contains("not one of"), "a model the core does not list is refused");
    m.choose(mp::ModelRole::Shorten, "", "").unwrap();
    assert_eq!(m.shorten_model(), None);
    assert_eq!(env.core.app_data().get(&env.user, crate::apps::sdk_apps::CHAT_APP, "compress_model"), None);
    // the machine's own choices stay an administrator's
    assert!(m.choose(mp::ModelRole::Tidy, "", "").unwrap_err().contains("administrators"));
}

#[test]
fn the_models_are_chosen_changed_and_removed_through_the_same_settings_the_old_page_used() {
    let env = world("sb3-choices", true);
    add_provider(&env, "local", Kind::Ollama);
    let m = models::RealModels::new(&env);
    let c = m.candidates(mp::ModelRole::Chat, "local");
    assert_eq!(c.iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), ["alpha", "beta"]);
    assert!(m.choose(mp::ModelRole::Chat, "local", "beta").unwrap().contains("local / beta"));
    assert_eq!(env.settings_get().chat.unwrap().model, "beta");
    assert_eq!(m.candidates(mp::ModelRole::Embedding, "local")[0].id, mp::AUTO);
    m.choose(mp::ModelRole::Embedding, "local", "alpha").unwrap();
    assert!(env.settings_get().embedding.is_some());
    m.choose(mp::ModelRole::Embedding, "local", "").unwrap();
    assert!(env.settings_get().embedding.is_none(), "an empty id is the built-in embeddings");
    let tidy = m.candidates(mp::ModelRole::Tidy, "");
    assert_eq!(tidy[0].id, mp::AUTO);
    assert!(tidy.iter().any(|c| c.id == "local/alpha"));
    m.choose(mp::ModelRole::Tidy, "", "local/alpha").unwrap();
    assert_eq!(env.settings_get().tidy.unwrap().model, "alpha");
    assert!(m.set_price(250).unwrap().contains("250 cents"));
    assert_eq!(m.overview().price_cents, 250);
    assert!(m.toggle_enabled("local").unwrap_err().contains("disabled"), "the settings refuse to switch off the provider of the chat model");
    add_provider(&env, "spare", Kind::Ollama);
    assert!(m.toggle_enabled("spare").unwrap().contains("disabled"));
    assert!(m.toggle_enabled("spare").unwrap().contains("enabled"));
    assert!(m.toggle_pdf_output("local").unwrap().contains("marked as writing PDF"));
    assert!(m.toggle_routing_machine().unwrap().contains("off"));
    assert!(env.settings_get().no_tool_routing);
    assert!(m.remove_provider("local").unwrap().contains("Removed provider"));
    assert!(m.providers().iter().all(|p| p.id != "local"));
}

#[test]
fn a_provider_test_is_a_job_whose_answer_is_in_words_and_a_plain_user_may_test_too() {
    let (env, fake) = world_b("sb3-test", false);
    add_provider(&env, "local", Kind::Ollama);
    let m = models::RealModels::new(&env);
    m.start_test("local").unwrap();
    let mut said = None;
    wait_until(WAIT, || {
        said = m.take_done();
        said.is_some()
    });
    assert!(said.unwrap().unwrap_err().contains("local"), "the fake does not talk to a server: the refusal names the provider");
    assert!(m.take_done().is_none(), "a finished job is handed over once");
    *fake.ai.check_refusal.lock().unwrap() = Some("no key".into());
    assert!(m.start_test("local").unwrap_err().contains("no key"));
    assert!(m.start_chat_test().unwrap_err().contains("Choose a chat model"));
    env.settings_update(&mut |s| s.chat = Some(iyakki_shared::settings::ModelChoice { provider: "local".into(), model: "alpha".into() })).unwrap();
    m.start_chat_test().unwrap();
    wait_until(WAIT, || m.busy().is_none());
    assert!(m.take_done().unwrap().unwrap().contains("local / alpha replied: OK"));
}

/// F-SDK-560: the provider form offers "Auto-detect" last; with it the address is asked what the server is (a job, polled), the answer is a sentence, a
/// failed question saves nothing, and a form without a usable address or with a bad name is refused at once. Run on the old page fake, which has no network.
#[test]
fn the_auto_detect_type_is_the_last_kind_and_asks_the_server_in_a_job_and_saves_nothing_when_it_cannot_answer() {
    let (env, _fake) = world_b("sb3-autodetect", true);
    let m = models::RealModels::new(&env);
    let kinds = m.kinds();
    let auto = kinds.len() - 1;
    assert!(kinds[auto].starts_with("Auto-detect"), "the last kind is Auto-detect: {kinds:?}");
    assert_eq!(m.default_url(auto), "");
    assert!(m.save_provider(&draft(None, "Bad Name", auto, "http://10.0.0.5:13305", "")).unwrap_err().contains("lowercase"));
    assert!(m.save_provider(&draft(None, "box", auto, "not an address", "")).unwrap_err().contains("server's address"));
    assert!(m.busy().is_none(), "a refused form starts no job");
    let said = m.save_provider(&draft(None, "box", auto, "http://10.0.0.5:13305", CANARY)).unwrap();
    assert!(said.contains("detect") || said.contains("what it is"), "{said}");
    let mut done = None;
    wait_until(WAIT, || {
        done = m.take_done();
        done.is_some()
    });
    assert!(done.unwrap().is_err(), "the fake has no network, so the server cannot say what it is");
    assert!(env.settings_get().providers.iter().all(|p| p.id != "box"), "nothing is saved when the type could not be found");
    assert!(!env.vault.system_names().unwrap().contains(&"box-key".to_string()));
    clean(&env, &[said]);
}

// ---- Lemonade ---------------------------------------------------------------------------------------------------------------------------

fn lemonade_model(id: &str, kind: iyakki_shared::lemonade::ModelType, downloaded: bool, loaded: bool) -> iyakki_shared::lemonade::Model {
    iyakki_shared::lemonade::Model { id: id.into(), kind, recipe: String::new(), checkpoint: String::new(), labels: vec![], downloaded, loaded, suggested: false, size_gb: Some(2.6), image_defaults: None }
}

#[test]
fn the_lemonade_models_come_with_what_can_be_done_and_a_pull_and_a_load_are_the_old_calls() {
    use iyakki_shared::lemonade::ModelType as T;
    let (env, fake) = world_b("sb3-lemonade", true);
    add_provider(&env, "lemonade", Kind::Lemonade);
    fake.lem.models.lock().unwrap().insert("lemonade".into(), vec![lemonade_model("Qwen3-8B", T::Chat, true, true), lemonade_model("SD-Turbo", T::Image, false, false), lemonade_model("whisper", T::SpeechToText, true, false)]);
    let l = models::RealLemonade::new(&env);
    assert_eq!(l.servers(), ["lemonade"]);
    let rows = l.models("lemonade");
    assert_eq!(rows[0].actions, [mp::LemAction::UseChat, mp::LemAction::Unload]);
    assert_eq!(rows[1].actions, [mp::LemAction::Pull]);
    assert_eq!(rows[2].actions, [mp::LemAction::UseStt, mp::LemAction::Load]);
    assert!(rows[1].size.contains("2.6") && rows[1].status == "not downloaded");
    assert_eq!(l.compute(), "GPU");
    assert!(l.use_model("lemonade", "Qwen3-8B", mp::LemAction::UseChat, None).unwrap().contains("chat model"));
    assert_eq!(env.settings_get().chat.unwrap().model, "Qwen3-8B");
    assert!(l.use_model("lemonade", "whisper", mp::LemAction::UseStt, None).unwrap().contains("Speech-to-text kept"));
    l.start_pull("lemonade", "SD-Turbo").unwrap();
    assert!(fake.lem.called().contains(&"pull root lemonade/SD-Turbo".to_string()), "{:?}", fake.lem.called());
    l.start_load("lemonade", "Qwen3-8B", false).unwrap();
    wait_until(WAIT, || l.busy().is_none());
    assert!(l.take_done().unwrap().unwrap().contains("unloaded"));
}

/// F-SDK-560: an Omni collection row offers Use all parts (and nothing else while the old review cannot be read), the install is the old call and says what
/// is downloaded, and Use all parts and Undo refuse in words when the story store is not served (the fake serves none), changing nothing. "Check my models"
/// is administrators only and ends in a sentence of the old tester (a provider that does not exist fails in words, with no key in them).
#[test]
fn an_omni_collection_row_offers_use_all_parts_the_install_is_the_old_call_and_check_my_models_is_a_polled_admin_job() {
    use iyakki_shared::lemonade::ModelType as T;
    let (env, fake) = world_b("sb3-omni", true);
    add_provider(&env, "lemonade", Kind::Lemonade);
    let mut coll = lemonade_model("omni-studio", T::Other, false, false);
    coll.recipe = "collection.omni".into();
    fake.lem.models.lock().unwrap().insert("lemonade".into(), vec![coll]);
    let l = models::RealLemonade::new(&env);
    assert_eq!(l.models("lemonade")[0].actions, [mp::LemAction::UseAllParts]);
    assert!(l.install_missing_parts("lemonade", "omni-studio").unwrap().contains("Downloading part-a into lemonade"));
    assert!(fake.lem.called().contains(&"install parts lemonade/omni-studio".to_string()));
    assert!(l.use_all_parts("lemonade", "omni-studio").unwrap_err().contains("no longer listed"), "the review is not scripted");
    assert!(l.undo_all_parts().unwrap_err().contains("story store"));
    let m = models::RealModels::new(&env);
    m.start_check_models("nope").unwrap();
    wait_until(WAIT, || m.busy().is_none());
    assert!(m.take_done().unwrap().is_err(), "a provider that does not exist cannot be checked");
    let plain = world_b("sb3-omni-plain", false).0;
    assert!(models::RealModels::new(&plain).start_check_models("nope").unwrap_err().contains("Only administrators"));
    assert!(models::RealLemonade::new(&plain).install_missing_parts("lemonade", "omni-studio").unwrap_err().contains("Only administrators"));
}

/// F-SDK-7498 (red first: the parts of a collection whose review the core did not answer came back as an empty list, the same as a collection with no part):
/// the list says in words that the core did not answer, and carries the core's reason.
#[test]
fn the_parts_of_a_collection_the_core_could_not_review_are_said_and_never_an_empty_list() {
    use iyakki_shared::lemonade::ModelType as T;
    let (env, fake) = world_b("sb3-omni-parts", true);
    add_provider(&env, "lemonade", Kind::Lemonade);
    let mut coll = lemonade_model("omni-studio", T::Other, false, false);
    coll.recipe = "collection.omni".into();
    fake.lem.models.lock().unwrap().insert("lemonade".into(), vec![coll]);
    let l = models::RealLemonade::new(&env);
    let parts = l.parts("lemonade", "omni-studio");
    assert_eq!(parts.len(), 1, "one line, not nothing: {parts:?}");
    assert!(parts[0].contains("did not answer") && parts[0].contains("omni-studio is not scripted"), "{parts:?}");
}

#[test]
fn a_server_on_another_machine_needs_the_yes_once_and_a_plain_user_changes_nothing() {
    let (env, fake) = world_b("sb3-lemonade-remote", true);
    let mut cfg = ProviderCfg::new("far", Kind::Lemonade);
    cfg.base_url = Some("http://lemon-box.local:13305".into());
    env.settings_update(&mut |s| s.put_provider(cfg.clone())).unwrap();
    let l = models::RealLemonade::new(&env);
    assert_eq!(l.needs_remote_yes("far").as_deref(), Some("lemon-box.local"));
    l.allow_remote("far").unwrap();
    assert!(l.needs_remote_yes("far").is_none());
    assert!(fake.lem.called().iter().any(|c| c.starts_with("allow http://lemon-box.local")));
    let (plain, _f) = world_b("sb3-lemonade-plain", false);
    let l = models::RealLemonade::new(&plain);
    for e in [l.use_model("far", "m", mp::LemAction::UseChat, None).map(|_| ()), l.start_pull("far", "m").map(|_| ()), l.start_load("far", "m", true), l.allow_remote("far"), l.start_compute_toggle()] {
        assert!(e.unwrap_err().contains("Only administrators"));
    }
}

// ---- Gemini -----------------------------------------------------------------------------------------------------------------------------

#[test]
fn gemini_is_set_up_with_a_key_in_the_vault_and_the_yes_is_given_and_taken_back_only_by_its_own_calls() {
    let env = world("sb3-gemini", true);
    let g = models::RealGemini::new(&env);
    let s = g.state();
    assert!(!s.key_stored && s.consent == mp::Consent::Missing && !s.use_chat);
    let said = g.save(&mp::GeminiDraft { key: Secret::new(CANARY), paid: false, chat_model: String::new(), stt_model: String::new(), use_chat: true, use_stt: false }).unwrap();
    assert!(env.vault.system_names().unwrap().contains(&iyakki_shared::gemini::KEY_NAME.to_string()));
    let s = g.state();
    assert!(s.key_stored && s.use_chat && !s.paid && !s.chat_model.is_empty());
    assert_eq!(s.consent, mp::Consent::Missing, "setting up is not a yes");
    clean(&env, &[said, format!("{s:?}")]);
    assert!(g.start_test().is_err(), "no test without the yes");
    g.give_consent().unwrap();
    assert!(matches!(g.state().consent, mp::Consent::Given(_)));
    assert!(g.revoke_consent().unwrap().contains("taken back"));
    assert_eq!(g.state().consent, mp::Consent::Missing);
    let plain = world("sb3-gemini-plain", false);
    let p = models::RealGemini::new(&plain);
    assert!(p.save(&mp::GeminiDraft { key: Secret::new(CANARY), paid: false, chat_model: String::new(), stt_model: String::new(), use_chat: false, use_stt: false }).unwrap_err().contains("Only administrators"));
}

// ---- Model host -------------------------------------------------------------------------------------------------------------------------

#[test]
fn a_model_host_form_is_checked_without_the_network_and_a_test_of_an_unreachable_host_ends_in_words() {
    let env = world("sb3-modelhost", true);
    let h = models::RealModelHost::new(&env);
    assert_eq!(h.servers().len(), 4);
    assert_eq!(h.public_word(), "PUBLIC");
    let d = |nick: &str, addr: &str| mp::HostDraft { mac: true, server: 0, nickname: nick.into(), address: addr.into(), key: Secret::new(CANARY), confirm: String::new() };
    assert!(h.check(&d("", "192.168.1.5"), true).is_err(), "a name is needed to add");
    assert!(h.check(&d("studio", ""), false).is_err());
    assert!(h.check(&d("studio", "203.0.113.9"), true).unwrap_err().contains("PUBLIC") || h.check(&d("studio", "203.0.113.9"), true).is_err(), "an address outside the network needs the word");
    assert!(h.check(&d("studio", "192.168.1.5"), true).is_ok());
    h.start_test(&d("studio", "127.0.0.1:1"), false).unwrap();
    wait_until(WAIT, || h.busy().is_none());
    let said = h.take_done().unwrap();
    assert!(said.is_err(), "nothing listens on port 1");
    clean(&env, &[format!("{said:?}"), h.report().unwrap_or_default()]);
    assert!(h.hosts().is_empty());
    let plain = world("sb3-modelhost-plain", false);
    let p = models::RealModelHost::new(&plain);
    assert!(p.start_test(&d("studio", "192.168.1.5"), false).unwrap_err().contains("Only administrators"));
    assert!(p.start_scan().unwrap_err().contains("Only administrators"));
}

// ---- Model options ----------------------------------------------------------------------------------------------------------------------

#[test]
fn a_request_option_is_kept_per_provider_and_model_and_a_bad_number_is_refused() {
    let env = world("sb3-modelopts", true);
    add_provider(&env, "local", Kind::Ollama);
    let o = models::RealModelOpts::new(&env);
    assert!(o.targets()[0].model.is_none(), "no chat model yet");
    assert!(o.set_field("local", "temperature", "0.2").unwrap_err().contains("Choose a chat model"));
    env.settings_update(&mut |s| s.chat = Some(iyakki_shared::settings::ModelChoice { provider: "local".into(), model: "alpha".into() })).unwrap();
    assert_eq!(o.targets()[0].model.as_deref(), Some("alpha"));
    assert!(o.set_field("local", "temperature", "0.2").unwrap().contains("temperature"));
    assert!(o.targets()[0].summary.contains("temperature"));
    assert!(o.set_field("local", "temperature", "hot").is_err());
    assert!(o.set_field("local", "top_p", "7").is_err(), "top p is 0 to 1");
    assert!(o.help("local", "temperature").contains("0 to 2"));
    assert!(o.clear("local").unwrap().contains("cleared"));
    assert!(o.targets()[0].summary.contains("default") || !o.targets()[0].summary.contains("temperature 0.2"));
    let plain = world("sb3-modelopts-plain", false);
    assert!(models::RealModelOpts::new(&plain).set_field("local", "temperature", "1").unwrap_err().contains("Only administrators"));
}

// ---- Documents --------------------------------------------------------------------------------------------------------------------------

#[test]
fn the_retrieval_settings_stay_inside_their_limits_and_a_backend_credential_goes_to_the_vault_only() {
    let env = world("sb3-rag", true);
    let r = models::RealRag::new(&env);
    r.set_retrieval(5000, 9000, 99).unwrap();
    let s = r.state();
    assert_eq!((s.chunk, s.top_k), (4000, 50));
    assert!(s.overlap < 2000, "the overlap stays under half the chunk");
    r.set_retrieval(100, 10, 1).unwrap();
    assert_eq!((r.state().chunk, r.state().top_k), (100, 1));
    r.set_use_external(true).unwrap();
    assert!(r.state().use_external);
    let d = mp::BackendDraft { editing: None, kind: 0, id: "team-qdrant".into(), url: "http://q.example:6333".into(), collection: "docs".into(), key: Secret::new(CANARY) };
    let said = r.save_backend(&d).unwrap();
    let b = r.state().backends.into_iter().next().unwrap();
    assert_eq!((b.id.as_str(), b.kind.as_str(), b.enabled, b.has_credential), ("team-qdrant", "Qdrant", true, true));
    assert!(env.vault.system_names().unwrap().contains(&"team-qdrant-key".to_string()));
    clean(&env, &[said, format!("{b:?}")]);
    assert!(r.save_backend(&d).unwrap_err().contains("already exists"));
    assert!(r.toggle_backend("team-qdrant").is_ok() && !r.state().backends[0].enabled);
    assert!(r.remove_backend("team-qdrant").unwrap().contains("Removed"));
    let plain = world("sb3-rag-plain", false);
    assert!(models::RealRag::new(&plain).set_retrieval(500, 50, 5).unwrap_err().contains("Only administrators"));
}

#[test]
fn indexing_and_re_embedding_are_jobs_anyone_may_start_and_they_end_in_words() {
    let env = world("sb3-rag-jobs", false);
    let r = models::RealRag::new(&env);
    r.start_ingest().unwrap();
    wait_until(WAIT, || r.busy().is_none());
    assert!(r.take_done().unwrap().unwrap().contains("new document(s) indexed"));
    r.start_reindex().unwrap();
    wait_until(WAIT, || r.busy().is_none());
    assert!(r.take_done().unwrap().unwrap().contains("Re-embedded"));
}

#[test]
fn the_order_of_found_passages_and_graph_rag_are_kept_in_the_data_folder() {
    let env = world("sb3-order", true);
    let o = models::RealRagOrder::new(&env);
    assert_eq!((o.state().graph, o.state().mode.as_str()), (false, "Off"));
    o.set_graph(true).unwrap();
    o.set_lexical(true).unwrap();
    assert_eq!((o.state().graph, o.state().mode.as_str()), (true, "Lexical"));
    o.set_model("rerank-1").unwrap();
    assert_eq!((o.state().mode.as_str(), o.state().model.as_str()), ("Model", "rerank-1"));
    o.set_model("").unwrap();
    assert_eq!(o.state().mode, "Off");
    let plain = world("sb3-order-plain", false);
    assert!(models::RealRagOrder::new(&plain).set_graph(true).unwrap_err().contains("Only administrators"));
}

// ---- Skills -----------------------------------------------------------------------------------------------------------------------------

const SKILL: &str = "---\nname: tidy-notes\ndescription: Tidy my notes\ntriggers: tidy, notes\n---\nDo it.\n";

#[test]
fn a_skill_is_added_listed_and_removed_with_the_policy_of_the_old_page() {
    let env = world("sb3-skills", true);
    let s = models::RealSkills::new(&env);
    assert!(s.allowed() && s.may_share());
    let sk = s.add(SKILL, false).unwrap();
    assert_eq!((sk.name.as_str(), sk.shared), ("tidy-notes", false));
    s.add(&SKILL.replace("tidy-notes", "shared-one"), true).unwrap();
    let names: Vec<(String, bool)> = s.list().into_iter().map(|r| (r.name, r.shared)).collect();
    assert!(names.contains(&("tidy-notes".to_string(), false)) && names.contains(&("shared-one".to_string(), true)));
    assert!(s.remove("tidy-notes", false).unwrap().contains("Deleted"));
    assert!(s.remove("shared-one", true).is_ok());
    assert!(s.list().is_empty());
    assert!(s.add("no front matter", false).is_err());
    let plain = world("sb3-skills-plain", false);
    let p = models::RealSkills::new(&plain);
    assert!(!p.may_share());
    assert!(p.add(SKILL, true).is_err(), "shared skills are for those who may");
    assert!(p.add(SKILL, false).is_ok());
}

#[test]
fn a_skill_file_is_read_only_from_where_the_person_may_read() {
    let env = world("sb3-skills-file", true);
    let s = models::RealSkills::new(&env);
    assert!(s.read_file("/definitely/not/there.md").is_err());
    assert!(s.read_file("/etc/shadow").is_err(), "a file outside the person's reach is refused");
}

// ---- Model router -----------------------------------------------------------------------------------------------------------------------

#[test]
fn the_router_state_is_read_from_the_router_panel_and_a_change_is_for_administrators() {
    let env = world("sb3-router", true);
    add_provider(&env, "local", Kind::Ollama);
    let r = models::RealRouter::new(&env);
    let st = r.state();
    assert_eq!(st.strategy, "default");
    assert!(st.budget[0] > 0 && st.budget[1] > 0);
    assert!(!st.last_run.is_empty());
    let plain = world("sb3-router-plain", false);
    let p = models::RealRouter::new(&plain);
    assert!(p.apply(&mp::RouterChange::Enabled(true)).unwrap_err().contains("Only administrators"));
    assert!(r.read_script("default", "x.js").unwrap_err().contains("A name is"));
    assert!(r.read_script("mine", "../../etc/passwd").unwrap_err().contains("inside your own folder"));
}

// ---- Voice ------------------------------------------------------------------------------------------------------------------------------

#[test]
fn the_voice_switches_and_steps_go_through_the_old_settings_and_return_the_new_value() {
    let (env, fake) = world_b("sb3-voice", true);
    let v = voice::RealVoice::new(&env);
    let s = v.state();
    assert!(!s.auto_send && s.auto_stop && s.may_use);
    assert!(v.toggle(vp::VoiceSwitch::AutoSend).unwrap());
    assert!(!v.toggle(vp::VoiceSwitch::AutoStop).unwrap());
    assert!(v.toggle(vp::VoiceSwitch::FixWording).unwrap(), "the dictation fixer goes through the agent's own switch");
    assert!(fake.voice.voice_settings().fix_wording);
    assert_eq!(v.step(vp::VoiceStep::Speed).unwrap(), "125");
    assert_eq!(v.step(vp::VoiceStep::Pause).unwrap(), "2000");
    assert_eq!(v.step(vp::VoiceStep::Highlight).unwrap(), "Sentence only");
    let s = v.state();
    assert_eq!((s.speed_pct, s.pause_ms, s.highlight.as_str()), (125, 2000, "Sentence only"));
    assert!(v.save_commands("arecord -q -D hw:1", "aplay -q").unwrap().contains("Saved"));
    assert_eq!(v.state().record_cmd, "arecord -q -D hw:1");
    let (plain, _f) = world_b("sb3-voice-plain", false);
    let p = voice::RealVoice::new(&plain);
    assert!(p.toggle(vp::VoiceSwitch::AutoSend).unwrap_err().contains("Only administrators"));
    assert!(p.step(vp::VoiceStep::Speed).unwrap_err().contains("Only administrators"));
    assert!(p.clear_engine(true).unwrap_err().contains("Only administrators"));
}

#[test]
fn a_speech_engine_is_saved_with_a_key_in_the_vault_and_the_form_remembers_it_without_the_key() {
    let (env, _fake) = world_b("sb3-voice-engine", true);
    let v = voice::RealVoice::new(&env);
    let d = |url: &str, key: &str| vp::EngineDraft { stt: true, kind: 0, target: url.into(), model: "whisper-1".into(), extra: "en".into(), key: vp::Secret::new(key) };
    assert!(v.save_engine(&d("ftp://nope", CANARY)).is_err());
    assert!(!env.vault.system_names().unwrap().contains(&"stt-key".to_string()), "a rejected engine stores no key");
    let said = v.save_engine(&d("http://127.0.0.1:9000/v1/audio/transcriptions", CANARY)).unwrap();
    assert!(env.vault.system_names().unwrap().contains(&"stt-key".to_string()));
    let f = v.engine_form(true);
    assert_eq!((f.kind, f.target.as_str(), f.model.as_str(), f.extra.as_str(), f.has_key), (0, "http://127.0.0.1:9000/v1/audio/transcriptions", "whisper-1", "en", true));
    clean(&env, &[said, format!("{f:?}"), format!("{:?}", v.state())]);
    assert!(v.state().stt.contains("http") || !v.state().stt.is_empty());
    assert!(v.clear_engine(true).unwrap().contains("cleared"));
    assert_eq!(v.state().stt, "none");
    v.save_engine(&vp::EngineDraft { stt: false, kind: 2, target: String::new(), model: String::new(), extra: String::new(), key: vp::Secret::default() }).unwrap();
    assert_eq!(v.engine_form(false).kind, 2, "the browser's voice");
}

#[test]
fn an_account_without_voice_is_told_so_by_the_state() {
    let (env, fake) = world_b("sb3-voice-denied", false);
    fake.voice_allowed.store(false, std::sync::atomic::Ordering::SeqCst);
    let v = voice::RealVoice::new(&env);
    let s = v.state();
    assert!(!s.may_use && s.status.contains("not enabled"));
}

#[test]
fn the_wake_phrase_goes_through_the_voice_services_and_never_changes_the_other_choices() {
    let (env, fake) = world_b("sb3-wake", true);
    let w = voice::RealWake::new(&env);
    assert!(!w.state().wake_on);
    w.set(vp::WakeSwitch::Wake, true).unwrap();
    assert!(w.state().wake_on && fake.voice.calls.lock().unwrap().contains(&"opt-in true".to_string()));
    assert_eq!(w.next_sensitivity().unwrap(), 2);
    assert_eq!(w.state().sensitivity, 2);
    w.set(vp::WakeSwitch::Confirm, true).unwrap();
    w.set(vp::WakeSwitch::CloudStream, true).unwrap();
    w.set(vp::WakeSwitch::SpokenApprovals, true).unwrap();
    w.set(vp::WakeSwitch::EchoCancel, true).unwrap();
    let s = w.state();
    assert!(s.confirm_on && s.cloud_stream && s.spoken_approvals && s.echo_cancel);
    *fake.voice.refusal.lock().unwrap() = Some("no wake model is installed".into());
    assert!(w.set(vp::WakeSwitch::Wake, false).unwrap_err().contains("no wake model"));
    let (plain, _f) = world_b("sb3-wake-plain", false);
    let p = voice::RealWake::new(&plain);
    assert!(p.set(vp::WakeSwitch::Wake, true).unwrap_err().contains("Only administrators"));
    assert!(p.next_sensitivity().unwrap_err().contains("Only administrators"));
}

#[test]
fn gemini_voice_changes_never_carry_the_yes_and_the_yes_is_its_own_call() {
    let env = world("sb3-gv", true);
    let g = voice::RealGeminiVoice::new(&env);
    assert!(!g.state().enabled && g.state().consent == vp::LiveConsent::Missing);
    g.apply(&vp::GvChange::Enabled(true)).unwrap();
    g.apply(&vp::GvChange::SessionSecs(600)).unwrap();
    g.apply(&vp::GvChange::Language("hi-IN".into())).unwrap();
    g.apply(&vp::GvChange::Shortcut("Super+G".into())).unwrap();
    g.apply(&vp::GvChange::GeminiSpeaks(true)).unwrap();
    let s = g.state();
    assert!(s.enabled && s.session_secs == 600 && s.language == "hi-IN" && s.shortcut == "Super+G" && s.gemini_speaks);
    assert_eq!(s.consent, vp::LiveConsent::Missing, "no change of the settings is a yes");
    assert!(g.apply(&vp::GvChange::SessionSecs(5)).is_err(), "the limits of the old page");
    g.apply(&vp::GvChange::Language(String::new())).unwrap();
    assert_eq!(g.state().language, "");
    g.give_consent().unwrap();
    assert!(matches!(g.state().consent, vp::LiveConsent::Given(_)));
    assert!(g.revoke_consent().is_ok());
    assert_eq!(g.state().consent, vp::LiveConsent::Missing);
    assert!(g.languages().iter().any(|(c, _)| c == "ta-IN") && g.shortcuts().contains(&"Super+V".to_string()));
    let plain = world("sb3-gv-plain", false);
    assert!(voice::RealGeminiVoice::new(&plain).apply(&vp::GvChange::Enabled(true)).unwrap_err().contains("Only administrators"));
}

#[test]
fn alexa_is_switched_by_an_administrator_and_the_yes_is_refused_when_nothing_is_set_up() {
    let env = world("sb3-alexa", true);
    let a = voice::RealAlexa::new(&env);
    let s = a.state();
    assert!(!s.configured && !s.enabled && s.consent.is_none());
    assert!(a.give_consent().is_err(), "no yes without the owner's Alexa product");
    assert!(a.set_enabled(true).unwrap_err().contains("not set up"), "the engine refuses to switch on what the owner has not set up");
    a.set_enabled(false).unwrap();
    let plain = world("sb3-alexa-plain", false);
    assert!(voice::RealAlexa::new(&plain).set_enabled(true).unwrap_err().contains("Only administrators"));
}

#[test]
fn the_adapters_write_no_audit_line_of_their_own() {
    let env = world("sb3-no-audit", true);
    let m = models::RealModels::new(&env);
    m.save_provider(&draft(None, "quiet", 1, "https://api.example.com/v1", "k-12345678901234567890")).unwrap();
    m.set_price(7).unwrap();
    let r = models::RealRag::new(&env);
    r.set_use_external(true).unwrap();
    assert!(!audited(&env, "settings.provider") && !audited(&env, "settings.token_price") && !audited(&env, "settings.rag"), "the panel writes the audit line");
    mp::AreaPort::audit(&m, "settings.test", "x");
    assert!(audited(&env, "settings.test"), "the port's audit goes to the shell's audit log");
    let _ = (vp::AreaPort::is_admin(&voice::RealWake::new(&env)), mp::AreaPort::is_admin(&m));
}

// ---- Lane K2: the keyless group of Settings > Models is read from the assistant's model list, and the words the screens and the core share are the same ----

#[test]
fn the_keyless_words_of_the_screens_are_the_words_the_core_pins() {
    // The screens' words are pinned to literals; the core pins the same literals in `keylesschat_tests` (the UI must not name the agent crate).
    use iyakki_ui_sdk::assistant as sdk;
    assert_eq!((sdk::KEYLESS_PREFIX, sdk::KEYLESS_GROUP, sdk::COST_NO_MODEL, sdk::KEYLESS_ENABLE_TOOL, sdk::COST_ON), ("keyless/", "Try without a key", "no model set up", "keyless_enable", "free, limited"));
}

#[test]
fn the_models_page_lists_the_services_with_their_state_and_not_single_models_or_other_groups() {
    use iyakki_core_api::assistant::Choice;
    let rows = models::keyless_rows(vec![
        Choice::model("default", "Settings", "model", 0, "", false),
        Choice::model("keyless/kilo", "Try without a key", "Kilo AI Gateway", 0, "free, limited, 150 of 200 requests left this hour", false),
        Choice::model("keyless/kilo/x:free", "Try without a key", "Kilo AI Gateway: x:free", 0, "free, limited", false),
        Choice::model("keyless/ovh", "Try without a key", "OVHcloud AI Endpoints", 0, "needs your yes first", false),
        Choice::model("keyless/other", "Other group", "Not ours", 0, "", false),
    ]);
    let got: Vec<(String, String)> = rows.into_iter().map(|r| (r.name, r.state)).collect();
    assert_eq!(got, vec![("Kilo AI Gateway".to_string(), "on, 150 of 200 requests left this hour".to_string()), ("OVHcloud AI Endpoints".to_string(), "off".to_string())]);
}

// ---- D-SECR-6 addendum (2026-12-12): a key over plain http on the home network, only after the person's Allow ------------------------------------------

#[test]
fn plain_http_with_a_key_on_the_home_network_is_refused_until_the_person_allows_and_the_flag_is_stored_and_listed() {
    let env = world("sb3-plainhttp", true);
    let m = models::RealModels::new(&env);
    let url = "http://192.168.1.20:8000/v1";
    // refused as before, and the port says a card is due (only for this reason)
    let e = m.save_provider(&draft(None, "homebox", 6, url, CANARY)).unwrap_err();
    assert!(e.contains("https"), "{e}");
    assert!(m.providers().iter().all(|p| p.id != "homebox") && env.vault.system_names().unwrap().iter().all(|n| n != "homebox-key"), "nothing stored by the refusal");
    let card = m.plain_http_card(&draft(None, "homebox", 6, url, CANARY)).expect("the card is due");
    assert!(card.body.contains("unencrypted") && card.body.contains("192.168.1.20") && !card.body.contains(CANARY) && !card.audit_detail.contains(CANARY));
    // a public host and a keyless provider never get a card
    assert!(m.plain_http_card(&draft(None, "pub", 6, "http://example.org/v1", CANARY)).is_none());
    assert!(m.plain_http_card(&draft(None, "nokey", 6, url, "")).is_none());
    // Allow: saved with the flag, the key in the vault, the flag listed
    let mut d = draft(None, "homebox", 6, url, CANARY);
    d.plain_http_ack = true;
    let said = m.save_provider(&d).unwrap();
    assert!(env.settings_get().providers.iter().any(|p| p.id == "homebox" && p.plain_http_ack));
    let row = m.providers().into_iter().find(|p| p.id == "homebox").unwrap();
    assert!(row.plain_http, "the list says plain http on the home network");
    assert!(env.vault.system_names().unwrap().contains(&"homebox-key".to_string()));
    clean(&env, &[said, format!("{row:?}")]);
    // a public host is refused even with Allow
    let mut p = draft(None, "pub", 6, "http://example.org/v1", CANARY);
    p.plain_http_ack = true;
    assert!(m.save_provider(&p).is_err() && m.providers().iter().all(|r| r.id != "pub"));
    // editing the address afterwards clears the acknowledgement, and the person is asked again
    let moved = draft(Some("homebox"), "homebox", 6, "http://192.168.1.99:8000/v1", "");
    assert!(m.plain_http_card(&moved).is_some());
    assert!(m.save_provider(&moved).is_err());
    assert!(env.settings_get().providers.iter().find(|p| p.id == "homebox").unwrap().plain_http_ack, "the refused edit changed nothing");
    let mut ok = moved.clone();
    ok.plain_http_ack = true;
    m.save_provider(&ok).unwrap();
    // editing something else keeps it and shows no card
    let mut other = draft(Some("homebox"), "homebox", 6, "http://192.168.1.99:8000/v1", "");
    other.model = "m1".into();
    assert!(m.plain_http_card(&other).is_none());
    m.save_provider(&other).unwrap();
    assert!(env.settings_get().providers.iter().find(|p| p.id == "homebox").unwrap().plain_http_ack);
    let toggled_url = draft(Some("homebox"), "homebox", 6, "https://192.168.1.99/v1", "");
    m.save_provider(&toggled_url).unwrap();
    assert!(!env.settings_get().providers.iter().find(|p| p.id == "homebox").unwrap().plain_http_ack, "https needs no acknowledgement");
}

#[test]
fn the_audit_words_of_the_panel_and_the_core_are_the_same() {
    assert_eq!(mp::PLAIN_HTTP_AUDIT_ACTION, iyakki_shared::providers::PLAIN_HTTP_AUDIT_ACTION);
}

/// 2026-12-16 (owner, Lenovo; written before the code): the agents the chat chip lists (`ext/<agent>/<model>`) are offered by the Chat model chooser of Settings,
/// Models, and picking one keeps it as the person's chat model in the same place the chip keeps its pick (the Chat app's data), so the Chat opens on it. Only a
/// row the core lists is kept; a provider model chosen afterwards takes the agent's place; the page names the agent the way the chip does.
#[test]
fn the_chat_model_chooser_offers_the_agents_of_the_chat_chip_and_picking_one_is_the_persons_chat_model() {
    let mut env = world("sb3-agentpick", true);
    let core = std::sync::Arc::new(iyakki_core_fake::FakeCore::new());
    core.assistant_fake().add_model(iyakki_core_api::assistant::Choice::model("ext/claude-code/sonnet", "Claude Code", "Sonnet", 0, "documented list", false));
    core.assistant_fake().add_model(iyakki_core_api::assistant::Choice::model("ext/copilot/default", "GitHub Copilot", "Default model", 0, "", true));
    env.core = core;
    let m = models::RealModels::new(&env);
    let a = m.agent_candidates(mp::ModelRole::Chat);
    assert_eq!(a.iter().map(|c| (c.id.as_str(), c.label.as_str())).collect::<Vec<_>>(), [("ext/claude-code/sonnet", "Claude Code \u{b7} Sonnet"), ("ext/copilot/default", "GitHub Copilot \u{b7} Default model (sign in first)")]);
    assert!(m.agent_candidates(mp::ModelRole::Embedding).is_empty(), "an agent does not embed");
    assert!(m.choose(mp::ModelRole::Chat, "", "ext/nobody/none").unwrap_err().contains("not one of"), "a row the core does not list is refused");
    m.choose(mp::ModelRole::Chat, "", "ext/claude-code/sonnet").unwrap();
    let kept = env.core.app_data().get(&env.user, crate::apps::sdk_apps::CHAT_APP, "model");
    assert_eq!(kept.as_deref(), Some("ext/claude-code/sonnet"), "the chip's own key: the Chat opens on it");
    assert_eq!(m.overview().chat.as_deref(), Some("Claude Code \u{b7} Sonnet"));
    // a provider's model chosen afterwards is the chat model again
    add_provider(&env, "p1", Kind::Ollama);
    m.choose(mp::ModelRole::Chat, "p1", "alpha").unwrap();
    assert_eq!(env.core.app_data().get(&env.user, crate::apps::sdk_apps::CHAT_APP, "model"), None);
    assert_eq!(m.overview().chat.as_deref(), Some("p1/alpha"));
}

// KI-32200: the page of the UI program reads the start-key words from the same source as the old page (key_row_text), so an Apple keyboard reads the Mac key.
#[test]
fn the_real_gemini_voice_port_names_the_mac_key_and_why_on_an_apple_keyboard_and_super_v_on_a_pc() {
    let env = world("ki32200", true);
    let g = voice::RealGeminiVoice::new(&env);
    crate::inputprofile::refresh_from(&iyakki_shared::keyboard::KeyboardSettings { profile: "pc".into(), ..Default::default() }, "");
    assert_eq!(g.key_in_force(), "Super+V");
    assert!(g.key_help().starts_with("Super+V starts a session") && !g.key_help().contains("Command"), "{}", g.key_help());
    crate::inputprofile::refresh_from(&iyakki_shared::keyboard::KeyboardSettings { profile: "mac".into(), ..Default::default() }, "");
    assert_eq!(g.key_in_force(), "Ctrl+Alt+V");
    assert!(g.key_help().contains("Command is Super") && g.key_help().contains("paste"), "{}", g.key_help());
    crate::inputprofile::refresh_from(&iyakki_shared::keyboard::KeyboardSettings { profile: "pc".into(), ..Default::default() }, "");
}
