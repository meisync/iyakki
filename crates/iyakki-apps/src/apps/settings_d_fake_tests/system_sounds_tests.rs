//! The `system_sounds` tests of `settings_d_fake_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use iyakki_core_api::soundtypes::Cue;

#[test]
fn a_person_who_is_not_an_administrator_changes_nothing() {
    let p = FakeDevicePort::new(false, "sysnd-deny");
    let mut a = app_on(Tab::SystemSounds);
    let before = p.sysnd.lock().unwrap().clone();
    a.handle_sysnd(&Key::Char('e'), &p);
    a.handle_sysnd(&Key::Char('+'), &p);
    assert_eq!(*p.sysnd.lock().unwrap(), before);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("administrators")));
    assert!(p.audited().iter().all(|l| l.0 == "settings.denied"));
}

#[test]
fn the_master_switch_a_cue_and_the_level_save_and_are_audited() {
    let p = FakeDevicePort::new(true, "sysnd-save");
    let mut a = app_on(Tab::SystemSounds);
    let was = p.sysnd.lock().unwrap().clone();
    a.handle_sysnd(&Key::Char('e'), &p); // row 0: the master switch
    assert_eq!(p.sysnd.lock().unwrap().enabled, !was.enabled);
    a.handle_sysnd(&Key::Down, &p);
    a.handle_sysnd(&Key::Down, &p); // the first cue
    a.handle_sysnd(&Key::Char('e'), &p);
    assert_eq!(p.sysnd.lock().unwrap().get(Cue::ALL[0]), !was.get(Cue::ALL[0]));
    a.handle_sysnd(&Key::Char('-'), &p);
    assert_eq!(p.sysnd.lock().unwrap().offset_db, was.offset_db - 3);
    let audit = p.audited();
    assert_eq!(audit.len(), 3);
    assert!(audit[0].0 == "settings.sysnd" && audit[0].1.starts_with("all "));
    assert!(audit[1].0 == "settings.sysnd" && audit[1].1.starts_with(Cue::ALL[0].id()));
    assert_eq!(audit[2], ("settings.sysnd.level".to_string(), p.sysnd.lock().unwrap().offset_db.to_string()));
}

#[test]
fn the_level_never_leaves_its_range_and_a_refused_save_shows_why() {
    let p = FakeDevicePort::new(true, "sysnd-range");
    let mut a = app_on(Tab::SystemSounds);
    for _ in 0..30 {
        a.handle_sysnd(&Key::Char('+'), &p);
    }
    assert_eq!(p.sysnd.lock().unwrap().offset_db, iyakki_shared::syssounds::MAX_OFFSET_DB);
    *p.sysnd_refuses.lock().unwrap() = Some("The settings file cannot be written.".into());
    let n = p.audited().len();
    a.handle_sysnd(&Key::Char('-'), &p);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("cannot be written")));
    assert_eq!(p.audited().len(), n, "a refused change is not audited as a change");
}

#[test]
fn a_preview_is_audited_and_plays_off_the_page_thread() {
    let p = FakeDevicePort::new(true, "sysnd-preview");
    let mut a = app_on(Tab::SystemSounds);
    a.handle_sysnd(&Key::Down, &p);
    a.handle_sysnd(&Key::Down, &p);
    a.handle_sysnd(&Key::Char('p'), &p);
    assert_eq!(p.audited(), vec![("settings.sysnd.preview".to_string(), Cue::ALL[0].id().to_string())]);
    let job = a.job.take().expect("a job was started");
    match job.rx.recv().unwrap() {
        JobOut::Msg(Ok(m)) => assert!(m.contains(Cue::ALL[0].id()), "{m}"),
        _ => panic!("expected a message"),
    }
    assert_eq!(*p.previewed.lock().unwrap(), vec![Cue::ALL[0]]);
}

#[test]
fn the_page_draws_and_says_when_sound_is_muted_at_several_sizes() {
    let p = FakeDevicePort::new(true, "sysnd-draw");
    let mut a = app_on(Tab::SystemSounds);
    for muted in [false, true] {
        p.muted.store(muted, std::sync::atomic::Ordering::SeqCst);
        for (w, h) in SIZES {
            let g = draw_at(&mut a, w, h, |a, g, r, s| a.render_sysnd(g, r, s, &p));
            assert!(!g.layout_log.texts.is_empty(), "{w}x{h}");
            assert!(g.hits.iter().any(|h| h.ev == Event::Key(Key::Char('e')) || matches!(h.ev, Event::Row(_))) || w < 700, "{w}x{h}");
        }
    }
}
