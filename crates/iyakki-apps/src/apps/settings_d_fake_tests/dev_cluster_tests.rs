//! The `dev_cluster` tests of `settings_d_fake_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use super::super::devcluster::DcAct;
use iyakki_shared::k3sdev::State;
use std::sync::atomic::Ordering;

fn installed(p: &FakeDevicePort) {
    *p.cluster.installed.lock().unwrap() = Some(State { version: "v1.30".into(), ..State::default() });
}

#[test]
fn a_person_who_is_not_an_administrator_cannot_touch_the_machines_cluster() {
    let p = FakeDevicePort::new(false, "dc-deny");
    installed(&p);
    let mut a = app_on(Tab::DevCluster);
    for c in ['a', 'f', 'n', 'l', 'p'] {
        a.handle_devcluster(&Key::Char(c), &p);
    }
    assert!(p.cluster.called().is_empty());
    assert!(!p.cluster.autostart.load(Ordering::SeqCst) && !p.cluster.fixed_ip.load(Ordering::SeqCst) && !p.cluster.offline.load(Ordering::SeqCst));
    assert!(p.audited().iter().all(|l| l.0 == "settings.denied"), "{:?}", p.audited());
    assert!(a.dc_has_overlay() == false);
}

#[test]
fn without_a_cluster_of_its_own_the_switches_say_so() {
    let p = FakeDevicePort::new(true, "dc-none");
    let mut a = app_on(Tab::DevCluster);
    for c in ['a', 'f', 'n', 'l', 'p'] {
        a.handle_devcluster(&Key::Char(c), &p);
        assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("not installed")), "{c}: {:?}", a.status());
    }
    assert!(p.cluster.called().is_empty());
}

#[test]
fn autostart_the_fixed_address_and_offline_are_asked_of_the_cluster_and_a_refusal_shows() {
    let p = FakeDevicePort::new(true, "dc-switches");
    installed(&p);
    let mut a = app_on(Tab::DevCluster);
    a.handle_devcluster(&Key::Char('a'), &p);
    a.handle_devcluster(&Key::Char('f'), &p);
    a.handle_devcluster(&Key::Char('n'), &p);
    assert!(p.cluster.autostart.load(Ordering::SeqCst) && p.cluster.fixed_ip.load(Ordering::SeqCst) && p.cluster.offline.load(Ordering::SeqCst));
    assert_eq!(p.cluster.called(), ["autostart true", "fixed ip true", "offline true"]);
    a.handle_devcluster(&Key::Char('n'), &p);
    assert!(!p.cluster.offline.load(Ordering::SeqCst));
    *p.cluster.refuse.lock().unwrap() = Some("k3s refused".into());
    a.handle_devcluster(&Key::Char('f'), &p);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("k3s refused")));
}

#[test]
fn the_log_opens_in_an_overlay_and_an_upgrade_needs_a_download_connection() {
    let p = FakeDevicePort::new(true, "dc-log");
    installed(&p);
    *p.cluster.log.lock().unwrap() = "level=info started\nlevel=error something broke\n".into();
    let mut a = app_on(Tab::DevCluster);
    a.handle_devcluster(&Key::Char('l'), &p);
    assert!(a.dc_has_overlay());
    a.handle_devcluster(&Key::Char('p'), &p);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("No network connection")));
    assert!(p.audited().is_empty());
}

#[test]
fn start_stop_and_restart_run_as_jobs_and_name_the_person() {
    let p = FakeDevicePort::new(true, "dc-run");
    installed(&p);
    let mut a = app_on(Tab::DevCluster);
    for act in [DcAct::Start, DcAct::Stop, DcAct::Restart] {
        a.dc_confirm(&p, act);
        let out = a.job.take().expect("a job was started").rx.recv().unwrap();
        assert!(matches!(out, JobOut::Msg(Ok(_))));
    }
    assert_eq!(p.cluster.called(), ["start", "stop", "restart"]);
    // a person who is not an administrator starts nothing
    let q = FakeDevicePort::new(false, "dc-run-deny");
    a.dc_confirm(&q, DcAct::Start);
    assert!(a.job.is_none() && q.cluster.called().is_empty());
}

#[test]
fn setup_needs_a_download_connection_and_the_page_draws_at_several_sizes() {
    let p = FakeDevicePort::new(true, "dc-draw");
    let mut a = app_on(Tab::DevCluster);
    a.handle_devcluster(&Key::Char('P'), &p);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("not available")), "the fake has no platform services");
    a.handle_devcluster(&Key::Char('C'), &p);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("not available")));
    for (w, h) in SIZES {
        let g = draw_at(&mut a, w, h, |a, g, r, s| a.render_devcluster(g, r, s, &p));
        assert!(!g.layout_log.texts.is_empty(), "{w}x{h}");
    }
}
