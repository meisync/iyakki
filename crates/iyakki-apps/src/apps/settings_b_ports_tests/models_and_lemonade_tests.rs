//! The `models_and_lemonade` tests of `settings_b_ports_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use super::super::apps_port::{ModelsPort, SecretsPort};
use super::super::lemonade_page::{LemAct, LemPick};
use iyakki_shared::lemonade::{Model, ModelType};
use iyakki_shared::providers::{Kind, ProviderCfg};

fn model(id: &str, kind: ModelType, downloaded: bool) -> Model {
    Model { id: id.into(), kind, recipe: "llamacpp".into(), checkpoint: format!("org/{id}"), labels: vec![], downloaded, loaded: false, suggested: false, size_gb: Some(2.0), image_defaults: None }
}

fn rig(tag: &str, admin: bool) -> (FakeB, SettingsApp) {
    let p = FakeB::new(admin, temp_dir(tag));
    let mut lem = ProviderCfg::new("lemon", Kind::Lemonade);
    lem.base_url = Some("http://192.168.1.20:13305".into());
    let mut local = ProviderCfg::new("local", Kind::Compat);
    local.base_url = Some("http://127.0.0.1:9/v1".into());
    local.models = vec!["small-7b".into()];
    p.settings_update(&mut |s| s.providers = vec![lem.clone(), local.clone()]).unwrap();
    p.lem.models.lock().unwrap().insert("lemon".into(), vec![model("qwen-chat", ModelType::Chat, true), model("e5", ModelType::Embeddings, true), model("whisper", ModelType::SpeechToText, true), model("big", ModelType::Chat, false)]);
    (p, app_on(&format!("{tag}-app"), Tab::Models))
}

fn pick(a: &mut SettingsApp, p: &dyn ModelsPort, action: &str) {
    a.lem_pick(p, LemPick::Action("lemon".into(), "qwen-chat".into()), action);
}

#[test]
fn choosing_a_lemonade_model_for_chat_is_saved_audited_and_a_user_is_told_why_not() {
    let (p, mut a) = rig("b-lm-chat", true);
    pick(&mut a, &p, "Use as chat model");
    let s = p.settings_get();
    assert_eq!(s.chat.as_ref().map(|c| (c.provider.as_str(), c.model.as_str())), Some(("lemon", "qwen-chat")));
    assert_eq!(s.providers[0].default_model.as_deref(), Some("qwen-chat"));
    assert_eq!(p.audited(), vec![("settings.chat_model".to_string(), "lemon/qwen-chat".to_string())]);
    p.admin.store(false, Ordering::SeqCst);
    a.lem_pick(&p, LemPick::Model("lemon".into()), "embeddings · e5");
    assert!(failed(&a).is_some_and(|m| m.contains("Only an administrator")));
}

#[test]
fn the_embedding_choice_starts_the_background_reindex_and_a_busy_settings_file_is_told() {
    let (p, mut a) = rig("b-lm-embed", true);
    a.lem_pick(&p, LemPick::Action("lemon".into(), "e5".into()), "Use for embeddings (RAG)");
    assert_eq!(p.settings_get().embedding.map(|c| c.model), Some("e5".to_string()));
    assert!(p.lem.reindex_started.load(Ordering::SeqCst));
    assert!(said(&a).is_some_and(|m| m.contains("re-embedded in the background")));
    p.busy.store(true, Ordering::SeqCst);
    a.lem_pick(&p, LemPick::Action("lemon".into(), "e5".into()), "Use for embeddings (RAG)");
    assert!(failed(&a).is_some_and(|m| m.contains("busy")));
}

#[test]
fn a_server_on_another_machine_asks_before_any_speech_goes_there_and_the_yes_is_audited() {
    let (p, mut a) = rig("b-lm-stt", true);
    pick_model(&mut a, &p, "whisper", "Use as speech-to-text");
    assert!(matches!(a.modal, Some(Modal::Confirm(ConfirmKind::Lemonade(LemAct::RemoteStt(..)), _))), "a card first");
    assert!(p.lem.called().is_empty(), "nothing is sent before the yes");
    a.modal = None;
    a.lem_confirm(&p, LemAct::RemoteStt("lemon".into(), "whisper".into()));
    assert_eq!(p.lem.called(), vec!["allow http://192.168.1.20:13305", "stt lemon/whisper"]);
    assert!(p.audited().iter().any(|(a, _)| a == "settings.voice.remote_ok"));
    a.modal = None;
    pick_model(&mut a, &p, "whisper", "Use as speech-to-text");
    assert!(a.modal.is_none(), "once allowed, the server needs no second card");
    assert!(p.lem.called().iter().any(|c| c == "stt lemon/whisper"));
}

fn pick_model(a: &mut SettingsApp, p: &dyn ModelsPort, model: &str, action: &str) {
    a.lem_pick(p, LemPick::Action("lemon".into(), model.into()), action);
}

#[test]
fn pull_load_and_unload_ask_first_audit_and_show_a_refusal() {
    let (p, mut a) = rig("b-lm-pull", true);
    pick_model(&mut a, &p, "big", "Pull (download 2.0 GB)…");
    assert!(matches!(a.modal.take(), Some(Modal::Confirm(ConfirmKind::Lemonade(LemAct::Pull(..)), _))));
    a.lem_confirm(&p, LemAct::Pull("lemon".into(), "big".into()));
    assert_eq!(p.lem.called(), vec!["pull amy lemon/big"]);
    *p.lem.refusal.lock().unwrap() = Some("The server is not reachable.".into());
    a.lem_confirm(&p, LemAct::Pull("lemon".into(), "big".into()));
    assert_eq!(failed(&a).as_deref(), Some("The server is not reachable."));
    a.lem_confirm(&p, LemAct::Load("lemon".into(), "qwen-chat".into()));
    assert!(a.is_busy());
    super::finish_jobs(&mut a);
    assert!(p.lem.called().iter().any(|c| c == "load lemon/qwen-chat"));
    let acts: Vec<String> = p.audited().into_iter().map(|(a, _)| a).collect();
    assert_eq!(acts, vec!["settings.lemonade.pull", "settings.lemonade.pull", "settings.lemonade.load"]);
    p.admin.store(false, Ordering::SeqCst);
    a.lem_confirm(&p, LemAct::Pull("lemon".into(), "big".into()));
    assert_eq!(p.lem.called().iter().filter(|c| c.starts_with("pull")).count(), 1);
}

#[test]
fn a_provider_is_switched_off_audited_and_only_by_an_administrator_and_the_tool_routing_switch_is_the_machines() {
    let (p, mut a) = rig("b-md-switch", true);
    a.sel[a.tab] = 1;
    a.handle_models(&Key::Char('x'), &p);
    assert!(!p.settings_get().providers[1].enabled);
    assert!(said(&a).is_some_and(|m| m.contains("local disabled")));
    a.handle_models(&Key::Char('T'), &p);
    assert!(p.settings_get().no_tool_routing);
    assert!(p.audited().iter().any(|(a, s)| a == "settings.tool_routing" && s == "off"));
    a.handle_models(&Key::Char('P'), &p);
    assert!(p.settings_get().providers[1].native_pdf_output);
    p.admin.store(false, Ordering::SeqCst);
    a.handle_models(&Key::Char('x'), &p);
    a.handle_models(&Key::Char('T'), &p);
    assert!(p.settings_get().no_tool_routing, "a person's key does not change the machine's switch");
    assert!(!p.settings_get().providers[1].enabled);
}

#[test]
fn a_nvidia_key_is_checked_stored_by_name_and_the_provider_saved_before_the_test_starts() {
    let (p, mut a) = rig("b-md-nvidia", true);
    assert!(a.save_nvidia(&p, "").is_err());
    assert!(a.save_nvidia(&p, "nvapi short").is_err());
    assert!(p.secrets.lock().unwrap().is_empty() && p.audited().is_empty());
    let key = "nvapi-0123456789abcdef0123456789abcdef";
    assert!(a.save_nvidia(&p, key).unwrap().contains("NVIDIA NIM added"));
    assert!(p.secret_has_ref("vault:nvidia-key"));
    assert!(p.settings_get().providers.iter().any(|x| x.id == "nvidia"));
    assert!(!p.audited().iter().any(|(_, s)| s.contains(key)));
    p.vault_locked.store(true, Ordering::SeqCst);
    assert!(a.save_nvidia(&p, key).unwrap_err().contains("vault is locked"));
}

#[test]
fn the_provider_form_saves_a_new_provider_and_refuses_a_second_with_the_same_name() {
    let (p, mut a) = rig("b-md-form", true);
    let mut f = SettingsApp::provider_form(&p, None);
    f.set_value(0, "cloud");
    f.set_choice(1, Kind::ALL.iter().position(|k| *k == Kind::Compat).unwrap());
    f.set_value(2, "http://10.0.0.5:8000/v1");
    a.save_provider(&p, &f, None).unwrap();
    assert!(p.settings_get().providers.iter().any(|x| x.id == "cloud"));
    assert!(p.audited().iter().any(|(a, s)| a == "settings.provider.save" && s.starts_with("cloud")));
    assert!(a.save_provider(&p, &f, None).unwrap_err().contains("already exists"));
}

#[test]
fn the_test_buttons_say_why_nothing_can_be_tested_and_run_the_chat_on_a_worker() {
    let (p, mut a) = rig("b-md-test", true);
    *p.ai.check_refusal.lock().unwrap() = Some("no key".into());
    a.test_provider(&p, "lemon");
    assert_eq!(failed(&a).as_deref(), Some("lemon: no key"));
    a.test_chat(&p);
    assert!(failed(&a).is_some_and(|m| m.contains("Choose a chat model first")));
    p.settings_update(&mut |s| s.chat = Some(iyakki_shared::settings::ModelChoice { provider: "local".into(), model: "small-7b".into() })).unwrap();
    a.test_chat(&p);
    assert!(a.is_busy());
    super::finish_jobs(&mut a);
    assert_eq!(*p.ai.chats.lock().unwrap(), vec![("local".to_string(), "small-7b".to_string())]);
}

#[test]
fn the_page_draws_with_and_without_providers_for_both_kinds_of_person_at_five_sizes() {
    let (p, mut a) = rig("b-md-draw", true);
    for admin in [true, false] {
        p.admin.store(admin, Ordering::SeqCst);
        for sel in [0usize, 1] {
            a.sel[a.tab] = sel;
            for (w, h) in SIZES {
                let (mut g, r) = blank(w, h);
                a.render_models(&mut g, r, 1.0, &p, &[]);
            }
        }
    }
    p.settings_update(&mut |s| s.providers.clear()).unwrap();
    let (mut g, r) = blank(800, 480);
    a.render_models(&mut g, r, 1.0, &p, &[]);
}
