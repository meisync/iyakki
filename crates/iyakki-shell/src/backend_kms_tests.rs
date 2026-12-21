use super::*;
use crate::display::kms::FakeDrm;
use iyakki_core_api::screenfacts::ScreenFacts as _;
use crate::display::outputs::Placement;
use crate::memgate::{features_with, DisplayMode, MemFacts, Switch, GIB};

fn card() -> FakeDrm {
    let edp = FakeDrm::conn(10, "eDP-1", true, &[(2560, 1600, 60), (1920, 1200, 60)], 0b0011);
    let hdmi = FakeDrm::conn(11, "HDMI-A-1", true, &[(1920, 1080, 60), (1280, 720, 60), (2560, 1600, 30)], 0b0110);
    FakeDrm::new(3, vec![edp, hdmi])
}

fn solid(w: usize, h: usize, rgba: [u8; 4]) -> Vec<u8> {
    rgba.iter().copied().cycle().take(w * h * 4).collect()
}

#[test]
fn opening_builds_two_buffers_per_output_sets_every_mode_and_tells_the_shell_the_displays() {
    let k = Kms::open(card(), DisplayConfig::default(), 4).unwrap();
    assert_eq!(k.plan().outputs.len(), 2);
    let specs = k.specs();
    assert_eq!((specs[0].name.as_str(), specs[0].w, specs[0].h, specs[0].x), ("eDP-1", 2560, 1600, 0));
    assert_eq!((specs[1].name.as_str(), specs[1].w, specs[1].h, specs[1].x), ("HDMI-A-1", 1920, 1080, 2560));
    let mut k = k;
    let d = k.drm();
    assert_eq!(d.shown.len(), 2, "both CRTCs show something");
    assert_eq!(d.log.iter().filter(|l| l.starts_with("create_buffer")).count(), 4);
    assert!(d.shown.values().any(|s| s.2 == (2560, 1600)) && d.shown.values().any(|s| s.2 == (1920, 1080)));
    assert_eq!(k.generation, 1);
}

#[test]
fn the_rgba_frame_becomes_xrgb_with_the_cards_pitch() {
    let src = [10u8, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 1, 2, 3, 255];
    let mut dst = vec![0xEEu8; 2 * 16];
    rgba_to_xrgb(&src, 2, 2, &mut dst, 16);
    assert_eq!(&dst[0..8], &[30, 20, 10, 255, 60, 50, 40, 255]);
    assert_eq!(&dst[8..16], &[0xEE; 8], "the padding of a row is left alone");
    assert_eq!(&dst[16..24], &[90, 80, 70, 255, 3, 2, 1, 255]);
}

#[test]
fn a_frame_is_drawn_on_the_back_buffer_and_flipped_and_a_card_that_refuses_flips_gets_setcrtc() {
    let mut k = Kms::open(card(), DisplayConfig::default(), 4).unwrap();
    let (w, h) = (1920usize, 1080usize);
    k.present(1, &solid(w, h, [200, 100, 50, 255]), w, h, None).unwrap();
    let flips = k.drm().flips;
    assert_eq!(flips, 1);
    // the pixel is B G R X in the buffer now on show
    let crtc = k.plan().outputs[1].crtc;
    let fb = k.drm().shown[&crtc].0;
    let buf = *k.drm().fb_of.get(&fb).unwrap();
    let px = k.drm().pixels(&buf).unwrap();
    assert_eq!(&px[0..4], &[50, 100, 200, 255]);
    // the next frame uses the other buffer
    k.present(1, &solid(w, h, [1, 2, 3, 255]), w, h, None).unwrap();
    let fb2 = k.drm().shown[&crtc].0;
    assert_ne!(fb, fb2, "two buffers take turns");
    // a card that cannot flip: SETCRTC every time, and the picture still arrives
    k.drm().pageflip_supported = false;
    k.present(1, &solid(w, h, [9, 9, 9, 255]), w, h, None).unwrap();
    let fb3 = k.drm().shown[&crtc].0;
    assert_ne!(fb2, fb3);
    assert!(k.drm().log.iter().filter(|l| l.starts_with("set_crtc")).count() >= 3);
    // a frame of the wrong size is refused, not drawn out of bounds
    assert!(k.present(1, &solid(100, 100, [0; 4]), 100, 100, None).is_err());
    assert!(k.present(5, &[], 0, 0, None).is_err());
}

#[test]
fn the_pointer_is_drawn_into_the_buffer_of_the_display_it_is_on() {
    let mut k = Kms::open(card(), DisplayConfig::default(), 4).unwrap();
    let (w, h) = (1920usize, 1080usize);
    k.present(1, &solid(w, h, [0, 0, 255, 255]), w, h, Some((100, 100, 1))).unwrap();
    let crtc = k.plan().outputs[1].crtc;
    let fb = k.drm().shown[&crtc].0;
    let buf = *k.drm().fb_of.get(&fb).unwrap();
    let px = k.drm().pixels(&buf).unwrap().to_vec();
    let at = |x: usize, y: usize| -> [u8; 4] { let i = y * buf.pitch as usize + x * 4; [px[i], px[i + 1], px[i + 2], px[i + 3]] };
    assert_eq!(at(100, 100), [0, 0, 0, 255], "the tip of the arrow is its black outline");
    assert_eq!(at(103, 106), [255, 255, 255, 255], "inside the arrow is white");
    assert_eq!(at(400, 400), [255, 0, 0, 255], "the scene (blue in RGBA, so R=0..: B G R order) elsewhere");
}

#[test]
fn mirror_shows_the_first_display_on_every_output() {
    let cfg = DisplayConfig { mirror: true, ..Default::default() };
    let mut k = Kms::open(card(), cfg, 4).unwrap();
    assert_eq!(k.specs().len(), 1, "the shell lays out one display");
    let (w, h) = (k.specs()[0].w as usize, k.specs()[0].h as usize);
    assert_eq!((w, h), (2560, 1600));
    k.present(0, &solid(w, h, [7, 8, 9, 255]), w, h, None).unwrap();
    assert_eq!(k.drm().flips, 2, "both outputs got the frame");
    for o in 0..2 {
        let crtc = k.plan().outputs[o].crtc;
        let fb = k.drm().shown[&crtc].0;
        let buf = *k.drm().fb_of.get(&fb).unwrap();
        assert_eq!(&k.drm().pixels(&buf).unwrap()[0..3], &[9, 8, 7]);
    }
}

#[test]
fn hot_plug_replans_and_keeps_the_old_arrangement_when_the_new_one_cannot_be_shown() {
    let mut k = Kms::open(card(), DisplayConfig::default(), 4).unwrap();
    assert!(k.rescan().unwrap().is_empty());
    let g = k.generation;
    // the monitor is unplugged
    k.drm().connectors[1].connected = false;
    let ch = k.rescan().unwrap();
    assert_eq!(ch, vec![Change::Removed("HDMI-A-1".into())]);
    assert_eq!(k.specs().len(), 1);
    assert!(k.generation > g);
    assert_eq!(k.drm().shown.len(), 1, "its CRTC is off");
    // and plugged in again: it joins on the right
    k.drm().connectors[1].connected = true;
    assert_eq!(k.rescan().unwrap(), vec![Change::Added("HDMI-A-1".into())]);
    assert_eq!(k.specs()[1].x, 2560);
    // a plug-in whose buffers cannot be made: the one display stays
    k.drm().connectors[1].connected = false;
    k.rescan().unwrap();
    k.drm().connectors[1].connected = true;
    k.drm().fail = Some("create_buffer");
    assert!(k.rescan().is_err());
    assert_eq!(k.specs().len(), 1, "the old arrangement is still shown");
    assert_eq!(k.drm().shown.len(), 1);
}

#[test]
fn a_new_setting_is_tried_and_reverts_after_fifteen_seconds_unless_kept() {
    let mut k = Kms::open(card(), DisplayConfig::default(), 4).unwrap();
    let mut cfg = DisplayConfig::default();
    cfg.set_mode("eDP-1", (1920, 1200));
    cfg.set_placement("HDMI-A-1", Placement::Below);
    k.apply(cfg.clone(), 1000).unwrap();
    assert_eq!(k.specs()[0].w, 1920);
    assert_eq!((k.specs()[1].x, k.specs()[1].y), (0, 1200));
    assert_eq!(k.trial_secs(1000), Some(15));
    assert!(!k.tick_trial(10_000).unwrap());
    assert_eq!(k.trial_secs(10_000), Some(6));
    assert!(k.tick_trial(16_000).unwrap(), "time is up: reverted");
    assert_eq!(k.specs()[0].w, 2560);
    assert_eq!(*k.config(), DisplayConfig::default());
    assert!(k.trial_secs(16_000).is_none());
    // kept: stays, and the file gets it once
    k.apply(cfg.clone(), 20_000).unwrap();
    k.keep();
    assert!(!k.tick_trial(99_999).unwrap());
    assert_eq!(k.specs()[0].w, 1920);
    assert_eq!(k.take_kept(), vec![cfg.clone()]);
    assert!(k.take_kept().is_empty());
    // revert by hand
    k.apply(DisplayConfig { mirror: true, ..Default::default() }, 30_000).unwrap();
    assert!(k.specs().len() == 1);
    assert!(k.revert().unwrap());
    assert_eq!(*k.config(), cfg);
    assert!(!k.revert().unwrap(), "nothing to revert");
}

#[test]
fn a_setting_the_card_refuses_is_undone_at_once() {
    let mut k = Kms::open(card(), DisplayConfig::default(), 4).unwrap();
    let mut cfg = DisplayConfig::default();
    cfg.set_mode("eDP-1", (1920, 1200));
    k.drm().fail = Some("set_crtc");
    assert!(k.apply(cfg, 1000).is_err());
    assert_eq!(k.specs()[0].w, 2560, "the old arrangement is back and shown");
    assert_eq!(k.drm().shown.len(), 2);
    assert!(k.trial_secs(1000).is_none());
}

#[test]
fn the_settings_page_requests_are_carried_out_and_the_status_lists_every_output_and_mode() {
    let mut k = Kms::open(card(), DisplayConfig::default(), 4).unwrap();
    let mut cfg = DisplayConfig::default();
    cfg.set_mode("HDMI-A-1", (1280, 720));
    let changed = k.process_requests(vec![Request::Apply(cfg.clone())], 5000);
    assert!(changed);
    let st = k.status(6000);
    assert!(st.kms && st.trial_secs == Some(14));
    let hdmi = st.outputs.iter().find(|o| o.name == "HDMI-A-1").unwrap();
    assert_eq!(hdmi.current, Some((1280, 720)));
    assert!(hdmi.modes.contains(&(1920, 1080, 60)) && hdmi.modes.contains(&(2560, 1600, 30)));
    assert!(st.outputs.iter().find(|o| o.name == "eDP-1").unwrap().primary);
    assert!(!k.process_requests(vec![Request::Keep], 7000));
    assert_eq!(k.take_kept(), vec![cfg]);
    hub().identify(0);
    k.process_requests(vec![Request::Identify], 8000);
    assert!(hub().identifying(9000) && !hub().identifying(11_001));
    // an arrangement that cannot be planned says so and changes nothing
    let mut off = DisplayConfig::default();
    off.primary = Some("nothing".into());
    k.process_requests(vec![Request::Apply(off)], 9000);
    assert_eq!(k.specs().len(), 2);
}

#[test]
fn the_memory_gate_limits_how_many_outputs_are_driven() {
    let mut k = Kms::open(card(), DisplayConfig::default(), 1).unwrap();
    assert_eq!(k.specs().len(), 1);
    assert!(k.status(0).notes.iter().any(|n| n.contains("left off")), "{:?}", k.status(0).notes);
    let _ = k.drm();
}

#[test]
fn the_shell_drives_displays_only_when_two_are_connected_the_memory_allows_it_and_nothing_is_in_the_way() {
    let modes = [DisplayMode { w: 2560, h: 1600 }, DisplayMode { w: 1920, h: 1080 }];
    let big = features_with(Switch::Auto, MemFacts { total: 8 * GIB, available: 6 * GIB }, &modes, &[]);
    let small = features_with(Switch::Auto, MemFacts { total: GIB, available: GIB / 2 }, &modes, &[]);
    let off = features_with(Switch::Off, MemFacts { total: 8 * GIB, available: 6 * GIB }, &modes, &[]);
    assert!(decide(2, false, &big).is_ok());
    assert!(decide(1, false, &big).unwrap_err().contains("one display"));
    assert!(decide(1, false, &big).unwrap_err().contains("Always on"), "the reason says what to change");
    assert!(decide(0, false, &big).unwrap_err().contains("no display"));
    assert!(decide(2, true, &big).unwrap_err().contains("window"));
    assert!(decide(2, false, &small).unwrap_err().contains("memory"), "{:?}", decide(2, false, &small));
    assert!(decide(2, false, &off).unwrap_err().contains("switched off"));
    // always on forces it
    let on = features_with(Switch::On, MemFacts { total: GIB, available: GIB / 2 }, &modes, &[]);
    assert!(decide(2, false, &on).is_ok());
    // one screen: driven by the shell only when the person chose Always on (F-DISP-14), never in a window, never when switched off
    assert!(decide(1, false, &on).is_ok());
    assert!(decide(1, true, &on).unwrap_err().contains("window"));
    assert!(decide(1, false, &off).unwrap_err().contains("switched off"));
}

#[test]
fn one_screen_is_enough_for_the_card_when_the_shell_was_asked_to_drive_it() {
    let d = std::env::temp_dir().join(format!("iyakki-kms-sys1-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let p = d.join("card0-eDP-1");
    std::fs::create_dir_all(&p).unwrap();
    std::fs::write(p.join("status"), "connected\n").unwrap();
    std::fs::write(p.join("modes"), "1920x1080\n1280x720\n").unwrap();
    let facts = iyakki_core_local::LocalScreenFacts::at(&d, &d);
    assert_eq!(facts.card_with(2), None, "two are needed for several displays");
    assert_eq!(facts.card_with(1), Some("/dev/dri/card0".into()), "one is enough for one screen");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_single_screen_driven_by_the_shell_gets_the_resolution_the_person_chose_through_the_fake_card() {
    let one = || FakeDrm::new(3, vec![FakeDrm::conn(11, "HDMI-A-1", true, &[(1920, 1080, 60), (1280, 720, 60), (2560, 1600, 30)], 0b0011)]);
    // the person has chosen nothing: the card's preferred size
    let mut k = Kms::open(one(), DisplayConfig::default(), 4).unwrap();
    assert_eq!(k.plan().outputs.len(), 1);
    assert_eq!((k.plan().outputs[0].w(), k.plan().outputs[0].h()), (1920, 1080));
    assert!(k.drm().shown.values().any(|s| s.2 == (1920, 1080)));
    // the person's file asks for 1280x720: that is the size set on the card
    let mut cfg = DisplayConfig::default();
    cfg.set_mode("HDMI-A-1", (1280, 720));
    let mut k = Kms::open(one(), cfg, 4).unwrap();
    assert_eq!((k.plan().outputs[0].w(), k.plan().outputs[0].h()), (1280, 720));
    assert!(k.drm().shown.values().any(|s| s.2 == (1280, 720)), "the card shows the chosen size");
}

#[test]
fn the_card_is_the_one_whose_sysfs_has_two_connected_connectors() {
    let d = std::env::temp_dir().join(format!("iyakki-kms-sys-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let mk = |name: &str, status: &str| {
        let p = d.join(name);
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(p.join("status"), format!("{status}\n")).unwrap();
        std::fs::write(p.join("modes"), "1920x1080\n").unwrap();
    };
    mk("card0-eDP-1", "connected");
    mk("card0-HDMI-A-1", "disconnected");
    mk("card1-DP-1", "connected");
    let card = |n: usize| iyakki_core_local::LocalScreenFacts::at(&d, &d).card_with(n);
    assert_eq!(card(2), None, "one connected per card");
    mk("card1-DP-2", "connected");
    assert_eq!(card(2), Some("/dev/dri/card1".into()));
    mk("card0-HDMI-A-1", "connected");
    assert_eq!(card(2), Some("/dev/dri/card0".into()), "the first card");
    // the fallback status lists the connected outputs and why
    publish_fallback(&iyakki_core_local::LocalScreenFacts::at(&d, &d), "tests");
    let st = hub().status();
    assert!(!st.kms && st.why_not == "tests" && st.outputs.len() == 4, "{st:?}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_shell_takes_the_real_loop_only_where_the_real_card_exists() {
    // in tests nothing opens /dev/dri: the loop is not entered and the framebuffer path would go on
    let (mut sh, _) = crate::shell::tests::shell_with_users("kms-no");
    let stop = AtomicBool::new(true);
    assert!(matches!(maybe_run(&mut sh, &stop), Outcome::NotUsed));
}

#[test]
fn the_fallback_status_and_the_card_come_from_the_facts_the_shell_was_given_and_not_from_sysfs() {
    let facts = iyakki_core_fake::FakeScreenFacts::default();
    facts.connector("/dev/dri/card0", "eDP-1", true, &[(2560, 1600), (1280, 800)]);
    facts.connector("/dev/dri/card0", "HDMI-A-1", false, &[(1920, 1080)]);
    facts.connector("/dev/dri/card1", "DP-1", true, &[(1920, 1080)]);
    publish_fallback(&facts, "made up");
    let st = hub().status();
    assert!(!st.kms && st.why_not == "made up" && st.outputs.len() == 2, "{st:?}");
    assert_eq!(st.outputs[0].name, "eDP-1");
    assert_eq!(st.outputs[0].current, Some((2560, 1600)));
    assert_eq!(facts.card_with(1), Some("/dev/dri/card0".into()));
    assert_eq!(facts.card_with(2), None);
    // the shell asks its own core: a shell on a made-up machine sees no screens through it
    let (sh, _) = crate::shell::tests::shell_with_users("kms-facts");
    let _ = sh.screen_facts().connectors();
}

// KI-32201: the 200 ms housekeeping pass used to mark the screen dirty every time, so a quiet screen was drawn and flipped five times a second at 4K.
#[test]
fn the_housekeeping_pass_asks_for_a_frame_only_when_something_it_looks_after_changed() {
    let mut st = Status { kms: true, ..Default::default() };
    let mut seen = HousekeepingSeen::default();
    assert!(housekeeping_wants_frame(&mut seen, &st, false, false), "the first look is a change");
    for pass in 0..50 {
        assert!(!housekeeping_wants_frame(&mut seen, &st, false, false), "pass {pass}: nothing changed, nothing is drawn");
    }
    st.trial_secs = Some(9);
    assert!(housekeeping_wants_frame(&mut seen, &st, false, false), "the trial countdown moved");
    assert!(!housekeeping_wants_frame(&mut seen, &st, false, false));
    assert!(housekeeping_wants_frame(&mut seen, &st, true, false), "a request was carried out");
    assert!(housekeeping_wants_frame(&mut seen, &st, false, true), "the identify card is up");
    assert!(housekeeping_wants_frame(&mut seen, &st, false, false), "one more frame takes the identify card away");
    assert!(!housekeeping_wants_frame(&mut seen, &st, false, false));
}

// ------------------------------------------------------------------------------------------------ a restart of the UI program (F-SPLIT-60, KI-50700)

use crate::display::kms::ModeInfo;

/// The card as a UI program that ended left it: both displays on, each showing a framebuffer of that program in the planned mode.
fn card_left_running() -> (FakeDrm, [u32; 2]) {
    // the plan of a fresh card tells which CRTC each display is on and in which mode
    let probe = Kms::open(card(), DisplayConfig::default(), 4).unwrap();
    let outs: Vec<(u32, u32, ModeInfo)> = probe.plan().outputs.iter().map(|o| (o.crtc, o.connector, o.mode)).collect();
    drop(probe);
    let mut d = card();
    let a = d.left_by_another_program(outs[0].0, outs[0].1, outs[0].2);
    let b = d.left_by_another_program(outs[1].0, outs[1].1, outs[1].2);
    (d, [a, b])
}

fn mode_sets(d: &FakeDrm) -> usize {
    d.log.iter().filter(|l| l.starts_with("set_crtc")).count()
}

#[test]
fn at_boot_every_output_gets_its_mode_set_as_before() {
    // the boot path is unchanged: a card that already shows something is still set up from nothing when the program does not take over
    let (d, _) = card_left_running();
    let mut k = Kms::open(d, DisplayConfig::default(), 4).unwrap();
    assert_eq!(k.taken_over, 0);
    assert_eq!(mode_sets(k.drm()), 2, "one mode set per output at boot");
}

#[test]
fn a_restart_takes_the_running_outputs_over_with_no_mode_set_and_the_old_picture_stays_until_the_first_frame() {
    let (d, old) = card_left_running();
    let mut k = Kms::open_with(d, DisplayConfig::default(), 4, true).unwrap();
    assert_eq!(k.taken_over, 2, "both outputs run the planned mode already");
    assert_eq!(mode_sets(k.drm()), 0, "no mode set, no CRTC switched off");
    let on_screen: Vec<u32> = k.drm().shown.values().map(|s| s.0).collect();
    assert!(old.iter().all(|f| on_screen.contains(f)), "the last picture of the program before is still what the monitors show: {on_screen:?}");
    // the first frame arrives by a page flip
    k.present(0, &solid(2560, 1600, [9, 9, 9, 255]), 2560, 1600, None).unwrap();
    k.present(1, &solid(1920, 1080, [9, 9, 9, 255]), 1920, 1080, None).unwrap();
    assert_eq!(k.drm().flips, 2);
    assert_eq!(mode_sets(k.drm()), 0, "still no mode set after the first frames");
    assert!(k.drm().shown.values().all(|s| !old.contains(&s.0)), "our own frames are on the screen now");
}

#[test]
fn the_buffers_of_the_program_before_are_removed_only_after_our_own_frames_and_never_while_shown() {
    let (d, _) = card_left_running();
    let mut k = Kms::open_with(d, DisplayConfig::default(), 4, true).unwrap();
    assert_eq!(k.drm().foreign.len(), 4);
    for round in 1..=SWEEP_AFTER {
        assert_eq!(k.drm().foreign.len(), 4, "nothing is removed before every output showed {SWEEP_AFTER} of our frames (round {round})");
        k.present(0, &solid(2560, 1600, [1, 2, 3, 255]), 2560, 1600, None).unwrap();
        if round < SWEEP_AFTER {
            k.present(1, &solid(1920, 1080, [1, 2, 3, 255]), 1920, 1080, None).unwrap();
        }
    }
    assert_eq!(k.drm().foreign.len(), 4, "one output is still a frame short");
    k.present(1, &solid(1920, 1080, [1, 2, 3, 255]), 1920, 1080, None).unwrap();
    assert!(k.drm().foreign.is_empty(), "now they are gone");
    assert_eq!(k.drm().blanked, 0, "no framebuffer was removed while a monitor showed it");
    assert_eq!(k.drm().log.iter().filter(|l| l.starts_with("sweep_foreign")).count(), 1, "swept once");
    k.present(0, &solid(2560, 1600, [1, 2, 3, 255]), 2560, 1600, None).unwrap();
    assert_eq!(k.drm().log.iter().filter(|l| l.starts_with("sweep_foreign")).count(), 1, "and not again");
}

#[test]
fn a_restart_on_a_card_that_runs_another_mode_or_is_off_sets_the_mode_only_there() {
    let probe = Kms::open(card(), DisplayConfig::default(), 4).unwrap();
    let outs: Vec<(u32, u32, ModeInfo)> = probe.plan().outputs.iter().map(|o| (o.crtc, o.connector, o.mode)).collect();
    drop(probe);
    let mut d = card();
    d.left_by_another_program(outs[0].0, outs[0].1, outs[0].2);
    // the second display runs another mode than the planned one
    d.left_by_another_program(outs[1].0, outs[1].1, ModeInfo::make(1280, 720, 60, false));
    let mut k = Kms::open_with(d, DisplayConfig::default(), 4, true).unwrap();
    assert_eq!(k.taken_over, 1);
    assert_eq!(mode_sets(k.drm()), 1, "only the output whose mode differs is set");
    // and a card with nothing on it (the handle was lost, the kernel switched it off): as at boot
    let mut k = Kms::open_with(card(), DisplayConfig::default(), 4, true).unwrap();
    assert_eq!((k.taken_over, mode_sets(k.drm())), (0, 2));
}

/// A fake card behind a shared record, so that what happens when the `Kms` is dropped or left can be read afterwards.
struct Recorded(FakeDrm, std::sync::Arc<std::sync::Mutex<Vec<String>>>);

impl crate::display::kms::DrmBackend for Recorded {
    fn name(&self) -> String {
        self.0.name()
    }
    fn resources(&mut self) -> Result<Resources, String> {
        self.0.resources()
    }
    fn connector(&mut self, id: u32) -> Result<Connector, String> {
        self.0.connector(id)
    }
    fn create_buffer(&mut self, w: u32, h: u32) -> Result<Buffer, String> {
        self.0.create_buffer(w, h)
    }
    fn pixels(&mut self, b: &Buffer) -> Result<&mut [u8], String> {
        self.0.pixels(b)
    }
    fn destroy_buffer(&mut self, b: Buffer) {
        self.1.lock().unwrap().push("destroy_buffer".into());
        self.0.destroy_buffer(b)
    }
    fn set_crtc(&mut self, crtc: u32, fb: u32, connectors: &[u32], mode: Option<&ModeInfo>) -> Result<(), String> {
        self.1.lock().unwrap().push(if mode.is_some() { "set_crtc on".into() } else { "set_crtc off".into() });
        self.0.set_crtc(crtc, fb, connectors, mode)
    }
    fn page_flip(&mut self, crtc: u32, fb: u32) -> Result<(), String> {
        self.0.page_flip(crtc, fb)
    }
    fn leave(&mut self) {
        self.1.lock().unwrap().push("leave".into());
    }
}

#[test]
fn stopping_for_a_restart_switches_no_crtc_off_removes_no_buffer_and_keeps_the_mastership() {
    let rec = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let k = Kms::open(Recorded(card(), rec.clone()), DisplayConfig::default(), 4).unwrap();
    rec.lock().unwrap().clear();
    k.leave_picture();
    assert_eq!(*rec.lock().unwrap(), vec!["leave".to_string()], "the only thing told to the card: keep the mastership and the picture");
    // the old way (a display loop that ends for another reason) still switches off and removes, as before
    let k = Kms::open(Recorded(card(), rec.clone()), DisplayConfig::default(), 4).unwrap();
    rec.lock().unwrap().clear();
    drop(k);
    let l = rec.lock().unwrap().clone();
    assert_eq!(l.iter().filter(|x| *x == "set_crtc off").count(), 2);
    assert_eq!(l.iter().filter(|x| *x == "destroy_buffer").count(), 4);
    assert!(!l.contains(&"leave".to_string()));
}

#[test]
fn a_crash_of_the_program_leaves_the_picture_too() {
    let rec = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let r2 = rec.clone();
    let crashed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
        let _k = Kms::open(Recorded(card(), r2.clone()), DisplayConfig::default(), 4).unwrap();
        r2.lock().unwrap().clear();
        panic!("the shell crashed (made up)");
    }));
    assert!(crashed.is_err());
    assert_eq!(*rec.lock().unwrap(), vec!["leave".to_string()], "no CRTC is switched off on the way down: the next program takes the picture over");
}
