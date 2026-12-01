//! The `keyboard` tests of `settings_d_fake_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use std::sync::atomic::Ordering;

fn kb_app(tag: &str) -> SettingsApp {
    let sys = crate::apps::tests::temp_dir(&format!("dfake-kb-{tag}-sys"));
    let w = |rel: &str, c: &str| {
        let f = sys.join(rel);
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, c).unwrap();
    };
    w("module/hid_apple/parameters/fnmode", "3\n");
    w("module/hid_apple/parameters/iso_layout", "N\n");
    w("module/hid_apple/parameters/swap_opt_cmd", "N\n");
    app_on(Tab::Keyboard).with_keyboard_sys(sys)
}

#[test]
fn a_person_who_is_not_an_administrator_changes_nothing_and_it_is_audited() {
    let p = FakeDevicePort::new(false, "kb-deny");
    let mut a = kb_app("deny");
    for c in ['f', 'u', 'l', 'b', 'h', 'z', 't'] {
        a.handle_keyboard(&Key::Char(c), &p);
    }
    assert_eq!(p.settings_get().keyboard, Settings::default().keyboard);
    assert!(p.audited().iter().all(|l| l.0 == "settings.denied"), "{:?}", p.audited());
    assert!(a.job.is_none(), "no job was started");
}

#[test]
fn the_function_key_mode_goes_round_saves_and_is_audited() {
    let p = FakeDevicePort::new(true, "kb-fn");
    let mut a = kb_app("fn");
    let mut seen = Vec::new();
    for _ in 0..4 {
        a.handle_keyboard(&Key::Char('f'), &p);
        seen.push(p.settings_get().keyboard.fn_mode);
    }
    assert_eq!(seen, ["media", "fkeys", "auto", ""]);
    let audit: Vec<String> = p.audited().into_iter().map(|l| l.1).collect();
    assert_eq!(audit, ["fn_mode=media", "fn_mode=fkeys", "fn_mode=auto", "fn_mode="]);
    assert!(p.audited().iter().all(|l| l.0 == "settings.keyboard"));
}

#[test]
fn busy_settings_are_told_and_nothing_is_audited() {
    let p = FakeDevicePort::new(true, "kb-busy");
    p.busy.store(true, Ordering::SeqCst);
    let mut a = kb_app("busy");
    a.handle_keyboard(&Key::Char('u'), &p);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("busy")));
    assert!(p.audited().is_empty());
    assert_eq!(p.settings_get().keyboard.touchbar, "");
}

#[test]
fn the_touch_probe_the_reset_and_the_test_sound_run_as_jobs_and_are_audited() {
    let p = FakeDevicePort::new(true, "kb-jobs");
    p.touch_level.store(2, Ordering::SeqCst);
    let mut a = kb_app("jobs");
    let finish = |a: &mut SettingsApp| a.job.take().expect("a job was started").rx.recv().unwrap();
    a.handle_keyboard(&Key::Char('h'), &p);
    assert!(matches!(finish(&mut a), JobOut::Msg(Ok(m)) if m == "Probed at step 2."));
    a.handle_keyboard(&Key::Char('z'), &p);
    assert!(matches!(finish(&mut a), JobOut::Msg(Ok(m)) if m.contains("Reset")));
    a.handle_keyboard(&Key::Char('t'), &p);
    assert!(matches!(finish(&mut a), JobOut::Msg(Ok(m)) if m.contains("test sound")));
    let audit: Vec<(String, String)> = p.audited();
    assert_eq!(audit[0], ("settings.touch.probe".to_string(), "step 2".to_string()));
    assert_eq!(audit[1].0, "settings.touch.reset");
    assert_eq!(audit[2], ("settings.sound.test".to_string(), "keyboard page".to_string()));
    assert_eq!(p.sound_jobs.lock().unwrap().len(), 3);
}

#[test]
fn the_rows_show_the_fake_machine_the_touch_screens_and_the_sound_output() {
    let p = FakeDevicePort::new(true, "kb-rows");
    *p.panels.lock().unwrap() = vec!["Panel A".into()];
    p.sound.lock().unwrap().volume_pct = 35;
    let a = kb_app("rows");
    let rows = a.kbd_rows(&p);
    let find = |l: &str| rows.iter().find(|r| r.0 == l).map(|r| r.1.clone()).unwrap_or_default();
    assert!(find("Touch screen").contains("Panel A"), "{rows:?}");
    assert!(find("Sound").contains("35%") && !find("Sound").contains("no sound output"));
    p.sound_out.store(false, Ordering::SeqCst);
    assert!(a.kbd_rows(&p).iter().any(|r| r.0 == "Sound" && r.1.contains("no sound output found")));
}

#[test]
fn the_page_draws_at_several_sizes() {
    let p = FakeDevicePort::new(true, "kb-draw");
    let mut a = kb_app("draw");
    for (w, h) in SIZES {
        let g = draw_at(&mut a, w, h, |a, g, r, s| a.render_keyboard(g, r, s, &p));
        assert!(!g.layout_log.texts.is_empty(), "{w}x{h}");
    }
}
