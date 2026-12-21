//! The `model_host` tests of `settings_b_ports_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use super::super::modelhost_page::MhOut;
use iyakki_shared::modelhost::{Host, Hosts, Preset};

fn host(id: &str, in_cluster: bool) -> Host {
    Host { id: format!("mac-{id}"), nickname: id.into(), preset: Preset::Mac, address: "127.0.0.1".into(), port: 9, in_cluster, public_ok: false }
}

fn opened(tag: &str, admin: bool) -> (FakeB, SettingsApp) {
    let p = FakeB::new(admin, temp_dir(tag));
    Hosts::new(&p.dir).upsert(host("studio", false)).unwrap();
    let mut a = app_on(&format!("{tag}-app"), Tab::Models);
    a.mh_open(&p, true);
    (p, a)
}

#[test]
fn only_administrators_open_the_page_and_it_lists_the_hosts_of_the_data_folder() {
    let (_p, a) = opened("b-mh-user", false);
    assert!(!a.mh_is_open());
    assert!(failed(&a).is_some_and(|m| m.contains("Only an administrator")));
    let (p, mut a) = opened("b-mh-admin", true);
    assert!(a.mh_is_open());
    for (w, h) in SIZES {
        let (mut g, r) = blank(w, h);
        a.mh_render(&mut g, r, 1.0, &p, 0);
        assert!(g.hits.iter().any(|x| x.label == "Close"), "{w}x{h}");
    }
    assert!(a.mh_event(&Event::Key(Key::Esc), &p) && !a.mh_is_open());
}

#[test]
fn a_bad_form_and_an_empty_address_are_told_and_nothing_is_audited_or_started() {
    let (p, mut a) = opened("b-mh-form", true);
    a.mh_event(&Event::Key(Key::Char('t')), &p);
    assert!(failed(&a).is_some(), "no address yet");
    assert!(!a.is_busy() && p.audited().is_empty());
    let mut f = Form::new("h").text("Nickname", "!!!", "").text("Address", "", "").secret("Key", "").text("Outside", "", "");
    assert!(a.mh_submit(&mut f).is_err());
    let mut f = Form::new("h").text("Nickname", "studio", "").text("Address", "127.0.0.1", "").secret("Key", "").text("Outside", "", "");
    assert!(a.mh_submit(&mut f).unwrap().contains("Press Test"));
}

#[test]
fn the_test_and_the_scan_are_audited_by_name_and_run_as_jobs_and_a_user_is_refused() {
    let (p, mut a) = opened("b-mh-scan", true);
    a.mh.scan_override = Some((vec![], Default::default()));
    a.mh_event(&Event::Key(Key::Char('s')), &p);
    assert!(a.is_busy());
    assert_eq!(p.audited(), vec![("settings.modelhost.scan".to_string(), "local /24".to_string())]);
    finish_jobs(&mut a);
    a.mh_job_done(&p, MhOut::Scan(Ok(vec![])));
    assert!(said(&a).is_some_and(|m| m.contains("No model server answered")));
    p.admin.store(false, Ordering::SeqCst);
    a.mh_event(&Event::Key(Key::Char('s')), &p);
    a.mh_event(&Event::Key(Key::Char('t')), &p);
    assert_eq!(p.audited().iter().filter(|(a, _)| a == "settings.modelhost.scan").count(), 1);
    assert!(p.audited().iter().any(|(a, _)| a == "settings.denied"));
}

#[test]
fn publishing_goes_to_the_clusters_kubectl_and_removing_to_the_ops_and_both_are_audited() {
    let (p, mut a) = opened("b-mh-cluster", true);
    a.mh_event(&Event::Tab(7100 + 1), &p); // the first host, publish
    assert!(a.is_busy());
    finish_jobs(&mut a);
    a.mh_job_done(&p, MhOut::Msg(Ok("done".into())));
    assert!(p.mhost.kubectl.lock().unwrap().iter().any(|c| c.iter().any(|w| w == "apply" || w == "create")), "{:?}", p.mhost.kubectl.lock().unwrap());
    a.mh_event(&Event::Tab(7100 + 4), &p); // remove
    finish_jobs(&mut a);
    a.mh_job_done(&p, MhOut::Msg(Ok("done".into())));
    assert_eq!(*p.mhost.removed.lock().unwrap(), vec!["mac-studio".to_string()]);
    let acts: Vec<String> = p.audited().into_iter().map(|(_, s)| s).collect();
    assert_eq!(acts, vec!["mac-studio publish", "mac-studio remove"]);
    a.mh_job_done(&p, MhOut::Msg(Err("The cluster is not there.".into())));
    assert_eq!(failed(&a).as_deref(), Some("The cluster is not there."));
}

#[test]
fn a_test_of_a_saved_host_is_asked_of_the_core_by_id_and_no_key_is_read_here_and_a_refused_remove_is_shown() {
    let (p, mut a) = opened("b-mh-key", true);
    a.mh_event(&Event::Tab(7100), &p); // test
    assert!(a.is_busy());
    finish_jobs(&mut a);
    assert_eq!(*p.mhost.tested.lock().unwrap(), vec!["mac-studio".to_string()], "the core is asked by the host's id: the key is read there, never in this program");
    *p.mhost.remove_refusal.lock().unwrap() = Some("The settings are read only.".into());
    a.mh_job_done(&p, MhOut::Msg(Err("The settings are read only.".into())));
    assert_eq!(failed(&a).as_deref(), Some("The settings are read only."));
}
