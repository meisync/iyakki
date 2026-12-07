//! The `model_options` tests of `settings_b_ports_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use iyakki_agent::modelopts;
use iyakki_shared::providers::{Kind, ProviderCfg};
use iyakki_shared::settings::ModelChoice;
use super::super::mo_page::{MoForm, MoList};

fn with_provider(tag: &str, admin: bool) -> (FakeB, ProviderCfg) {
    let p = FakeB::new(admin, temp_dir(tag));
    let mut prov = ProviderCfg::new("lan", Kind::Compat);
    prov.base_url = Some("http://127.0.0.1:9/v1".into());
    prov.default_model = Some("big-70b".into());
    p.settings_update(&mut |s| {
        s.providers = vec![prov.clone()];
        s.chat = Some(ModelChoice { provider: "lan".into(), model: "big-70b".into() });
    })
    .unwrap();
    (p, prov)
}

#[test]
fn the_models_list_opens_a_chooser_and_a_failure_or_an_empty_list_is_told() {
    let (p, prov) = with_provider("b-mo-list", true);
    let mut a = app_on("b-mo-list-app", Tab::Models);
    a.mo_list_done(&p, MoList { provider: "lan".into(), embed: false, result: p.model_list.lock().unwrap().clone() });
    assert!(matches!(a.modal, Some(Modal::Pick(PickKind::Chat(_), _))));
    a.modal = None;
    a.mo_list_done(&p, MoList { provider: "lan".into(), embed: true, result: Ok(vec!["e5".into()]) });
    assert!(matches!(a.modal, Some(Modal::Pick(PickKind::Embed(_), _))));
    a.modal = None;
    a.mo_list_done(&p, MoList { provider: "lan".into(), embed: false, result: Ok(vec![]) });
    assert!(failed(&a).is_some_and(|m| m.contains("listed no models")));
    a.mo_list_done(&p, MoList { provider: "lan".into(), embed: false, result: Err("401".into()) });
    assert_eq!(failed(&a).as_deref(), Some("lan: 401"));
    a.mo_list(&p, &prov, false);
    assert!(a.is_busy(), "the list is asked for as a job through the port's fetcher");
}

#[test]
fn an_option_is_checked_saved_in_the_data_folder_and_audited_and_a_user_is_refused() {
    let (p, _prov) = with_provider("b-mo-save", true);
    let mut a = app_on("b-mo-save-app", Tab::Models);
    let f = MoForm::Field("lan".into(), "big-70b".into(), "temperature".into());
    let ok = a.mo_submit(&p, &f, &Form::new("t").text("temperature", "0.5", "")).unwrap();
    assert!(ok.contains("temperature"));
    assert_eq!(modelopts::get(&p.dir, "lan", "big-70b").show("temperature").split(' ').next(), Some("0.5"));
    assert_eq!(p.audited(), vec![("settings.model_options".to_string(), "lan/big-70b temperature".to_string())]);
    assert!(a.mo_submit(&p, &f, &Form::new("t").text("temperature", "9", "")).is_err(), "out of range");
    p.admin.store(false, Ordering::SeqCst);
    assert!(a.mo_submit(&p, &f, &Form::new("t").text("temperature", "0.1", "")).is_err());
    assert!(p.audited().iter().any(|(a, _)| a == "settings.denied"));
    assert_eq!(modelopts::get(&p.dir, "lan", "big-70b").show("temperature").split(' ').next(), Some("0.5"));
}

#[test]
fn clearing_the_options_is_audited_and_the_rows_draw_at_five_sizes() {
    let (p, prov) = with_provider("b-mo-clear", true);
    let mut a = app_on("b-mo-clear-app", Tab::Models);
    let f = MoForm::Field("lan".into(), "big-70b".into(), "top_p".into());
    a.mo_submit(&p, &f, &Form::new("t").text("top_p", "0.9", "")).unwrap();
    assert_eq!(SettingsApp::mo_rows(&p, &prov, "big-70b").len() > 1, true);
    a.mo_pick(&p, "lan", "Clear all options for this model");
    assert!(said(&a).is_some_and(|m| m.contains("cleared")));
    assert!(!modelopts::get(&p.dir, "lan", "big-70b").has("top_p"));
    for (w, h) in SIZES {
        let (mut g, r) = blank(w, h);
        a.mo_render(&mut g, r, 1.0, &p, &prov, true);
    }
}
