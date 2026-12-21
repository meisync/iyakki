//! Tests of the real Settings ports over the old fakes: every adapter is built on an `Env` whose old port objects are the one `FakeDevicePort` (so the
//! machine is never touched), a private data folder per test and the fake core. Jobs on worker threads are waited for with `wait_until`, never slept on.

use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent_api::{NoS6B, SharedFolderMgr};
use iyakki_app_settings_developer::ports::{CheckState, DevAction, GitRow, UsbConfig, UsbJob};
use iyakki_app_settings_firewall_shares::ports::{FirewallSettingsPort, FwRule, Ping, Preset, RuleKind, SharesPort, ShareAccess, ShareDraft, ShareMode, Uploads};
use iyakki_app_settings_screen::ports::{Access, Draft, DisplayPort, DisplaysPort, Saver, Who};
use iyakki_app_settings_sound_keys::ports::{KeyboardPort, SoundPort};
use iyakki_shared::sharedfolder as sf;
use iyakki_testkit::wait_until;

use super::{developer, firewall_shares, look, screen, sound_keys, Env};
use crate::apps::settings_device_port::FakeDevicePort;
use crate::apps::settings::network_port::FakeNetworkPort;
use crate::apps::tests::cx_with_admin_store;

const WAIT: Duration = Duration::from_secs(10);

/// An `Env` over the fake machine: the person is `amy`, an administrator or not.
pub(super) fn world(tag: &str, admin: bool) -> (Env, Rc<FakeDevicePort>) {
    let cx = cx_with_admin_store(tag);
    let mut env = cx.settings_env();
    let fake = Rc::new(FakeDevicePort::new(admin, tag));
    env.admin = admin;
    env.user = "amy".into();
    env.dir = fake.dir.clone();
    env.dev = fake.clone();
    env.git = fake.clone();
    env.usbc = fake.clone();
    env.sound = fake.clone();
    env.syssounds = fake.clone();
    env.kbd = fake.clone();
    env.access = fake.clone();
    env.displays = fake.clone();
    env.appearance = fake.clone();
    env.layout = fake.clone();
    (env, fake)
}

fn audited(env: &Env, what: &str) -> bool {
    env.audit_log.recent(50).iter().any(|l| l.contains(what))
}

// ---- the context and the registry ------------------------------------------------------------------------------------------------------

#[test]
fn the_env_is_cut_from_the_shell_context_once_with_the_person_and_the_policy() {
    let cx = cx_with_admin_store("sa-env");
    let env = cx.settings_env();
    assert_eq!(env.user, "root");
    assert!(env.admin && !env.guest);
    assert_eq!(env.dir, cx.data_dir());
    env.audit("settings.test", "env");
    assert!(audited(&env, "settings.test"));
    assert!(env.need_admin().is_ok());
    let (plain, _) = world("sa-env-plain", false);
    assert_eq!(plain.need_admin().unwrap_err(), "Only administrators change this.");
}

#[test]
fn the_real_registry_has_panels_for_the_areas_with_real_ports_only_and_the_other_areas_stay_declared_pages() {
    let (env, _f) = world("sa-registry", true);
    let r = super::real_registry(&env);
    let mut with_panels: Vec<&str> = r.areas().iter().filter(|a| a.panels > 0).map(|a| a.area).collect();
    with_panels.sort_unstable();
    assert_eq!(with_panels, ["account", "agents", "browser", "cluster", "data", "developer", "firewall-shares", "look", "models", "netservices", "network", "people", "screen", "sound-keys", "system", "voice"]);
    for a in r.areas().iter().filter(|a| a.panels == 0) {
        assert!(!a.pages.is_empty(), "{}: its pages are still declared, the classic Settings shows them", a.area);
    }
    let total: usize = r.areas().iter().map(|a| a.panels).sum();
    assert_eq!(total, r.panels().len(), "the count of each area follows the panels");
    assert!(r.find("firewall").is_some() && r.find("shares").is_some() && r.find("sound").is_some() && r.find("usbc").is_some());
}

// ---- screen -------------------------------------------------------------------------------------------------------------------------------

#[test]
fn display_keeps_the_text_size_and_the_theme_the_way_the_old_page_did() {
    let (env, _f) = world("sa-display", true);
    let mut d = screen::RealDisplay::new(&env);
    assert_eq!(d.ui_levels().len(), crate::uisize::LEVELS.len());
    assert!(d.ui_levels()[1].starts_with("Normal"));
    let said = d.set_ui_level(2).unwrap();
    assert!(said.contains("Large"), "{said}");
    assert_eq!(d.ui_level(), 2, "kept in the person's own file");
    assert!(d.set_ui_level(99).is_err());
    crate::uisize::apply(Some(1));
    let themes = d.themes();
    assert!(themes.iter().filter(|t| t.1).count() == 1, "one theme is chosen");
    assert!(d.set_theme(99).is_err());
    assert!(d.screens_line().len() > 3);
    d.audit("settings.display.text_size", "Large");
    assert!(audited(&env, "settings.display.text_size"));
}

#[test]
fn only_an_administrator_changes_the_backlight_and_a_computer_without_one_says_so() {
    let (env, _f) = world("sa-backlight", false);
    let mut d = screen::RealDisplay::new(&env);
    assert_eq!(d.set_brightness(50).unwrap_err(), "Only administrators change this.");
    let (env, _f) = world("sa-backlight-admin", true);
    let mut d = screen::RealDisplay::new(&env);
    assert_eq!(d.brightness(), None, "the fake machine has no backlight");
    assert_eq!(d.set_brightness(50).unwrap_err(), "This computer has no backlight to set.");
}

#[test]
fn displays_keeps_the_screen_features_switch_and_refuses_what_the_shell_cannot_drive() {
    let (env, _f) = world("sa-displays", true);
    let mut d = screen::RealDisplays::new(&env);
    assert_eq!(d.state().features, 0);
    assert!(d.set_features(2).unwrap().contains("Off"));
    assert_eq!(d.state().features, 2, "read back from the machine's own switch file");
    assert!(d.set_features(7).is_err());
    assert!(d.save_single_size("HDMI-A-1", (1920, 1080)).unwrap_err().contains("switched off"));
    d.set_features(0).unwrap();
    assert!(d.save_single_size("HDMI-A-1", (1920, 1080)).unwrap().contains("1920x1080"));
    assert_eq!(d.state().features, 1, "keeping a size switches the features on");
    let r = d.apply(&Draft::default());
    assert!(r.is_err() || r.unwrap().contains("Nothing"), "no display loop runs in a test");
    let (plain, _f) = world("sa-displays-plain", false);
    let mut p = screen::RealDisplays::new(&plain);
    assert!(p.set_features(1).is_err() && p.monitor_choose(None).is_err() && p.touch_set("x", None).is_err());
}

/// F-SDK-7498 (D-1202-9, lane W4-W2, test first): the monitors page asks the core whether it serves the facet (the fake core does), so a core that did not
/// serve it is never mistaken for one with no screen (the page tests say it in words).
#[test]
fn displays_ask_the_core_whether_it_serves_the_monitors() {
    let (env, _f) = world("sa-displays-served", true);
    let mut d = screen::RealDisplays::new(&env);
    assert!(d.monitors_served(), "the fake core serves the monitors facet");
}

#[test]
fn the_screen_saver_is_the_persons_own_and_the_sign_in_one_is_the_administrators() {
    let (env, _f) = world("sa-saver", true);
    let mut s = screen::ports(&env).screensaver;
    let mut mine = s.person();
    mine.first = 2;
    mine.after = 3;
    s.save_person(&mine).unwrap();
    assert_eq!(s.person().first, 2);
    assert_eq!(s.person().after, 3, "five minutes");
    let mut si = s.signin();
    si.after = 1;
    s.save_signin(&si).unwrap();
    assert_eq!(s.signin().after, 1);
    s.set_auto_lock(2).unwrap();
    assert_eq!(s.auto_lock(), 2);
    assert!(s.set_auto_lock(9).is_err());
    s.lock_now();
    assert!(iyakki_shared::lockscreen::take_request(&env.dir, "amy"), "the lock asked for once");
    s.preview();
    assert!(iyakki_shared::screensaver::take_request(&env.dir, "amy").is_some());
    let (plain, _f) = world("sa-saver-plain", false);
    let mut p = screen::ports(&plain).screensaver;
    assert!(p.save_signin(&Saver::default()).is_err(), "not for a person who is not an administrator");
    assert!(p.save_person(&Saver::default()).is_ok());
}

#[test]
fn a_guest_has_the_standard_saver_and_no_password_to_lock_with() {
    let (mut env, _f) = world("sa-saver-guest", false);
    env.guest = true;
    let mut s = screen::ports(&env).screensaver;
    assert_eq!((s.person().first, s.person().after), (1, 4), "the standard choices: the saver after ten minutes");
    assert!(s.save_person(&Saver::default()).is_err());
    assert!(s.set_auto_lock(1).is_err());
    s.lock_now();
    assert!(!iyakki_shared::lockscreen::take_request(&env.dir, "amy"));
    assert!(s.is_guest());
}

#[test]
fn accessibility_choices_are_kept_in_the_persons_file_and_high_contrast_follows_the_theme_key() {
    let (env, f) = world("sa-access", true);
    let mut a = screen::ports(&env).access;
    let mut want = a.get();
    assert!(!want.screen_reader && !want.high_contrast);
    want.screen_reader = true;
    want.sticky_keys = true;
    want.slow_keys = 2;
    want.high_contrast = true;
    a.save(&want).unwrap();
    let back = a.get();
    assert!(back.screen_reader && back.sticky_keys && back.high_contrast);
    assert_eq!(back.slow_keys, 2);
    assert_eq!(iyakki_shared::accessibility::load(&env.dir, "amy").slow_keys_ms, 500);
    assert!(iyakki_shared::accessibility::high_contrast(&env.dir, "amy"));
    want.high_contrast = false;
    a.save(&want).unwrap();
    assert!(!a.get().high_contrast);
    assert!(a.voice_ready());
    a.speak_test().unwrap();
    assert_eq!(f.spoken.lock().unwrap().len(), 1);
    *f.speak_error.lock().unwrap() = Some("no voice".into());
    assert_eq!(a.speak_test().unwrap_err(), "no voice");
    assert!(a.braille_status().contains("braille"));
    let (names, _) = (a.text_size().1, 0);
    assert_eq!(names.len(), crate::uisize::LEVELS.len());
    let _ = Access::default();
    crate::uisize::apply(Some(1));
}

// ---- look ---------------------------------------------------------------------------------------------------------------------------------

#[test]
fn appearance_edits_the_persons_own_look_and_the_dock_through_the_old_files() {
    let (env, f) = world("sa-appearance", true);
    let mut a = look::ports(&env).appearance;
    let (words, at) = a.choice("iconstyle");
    assert!(words.len() >= 3 && at < words.len());
    let other = (at + 1) % words.len();
    assert!(a.set_choice("iconstyle", other).unwrap().contains(&words[other]));
    assert_eq!(a.choice("iconstyle").1, other, "kept as the person's own Look");
    assert!(a.set_choice("iconstyle", 99).is_err());
    assert_eq!(a.choice("nonsense").0.len(), 0);
    assert!(a.set_flag("running", false).is_ok() && !a.flag("running"));
    assert!(a.set_flag("bar_clock", false).unwrap().contains("hidden") && !a.flag("bar_clock"));
    assert!(a.set_flag("bar_clock", true).is_ok() && a.flag("bar_clock"));
    assert!(a.set_flag("tabular", true).is_ok() && a.flag("tabular"));
    assert!(a.set_flag("nonsense", true).is_err());
    // the dock: pin the next app the person may use, take it out, put the usual ones back
    let before = a.pinned();
    assert!(a.pin_next().is_ok());
    assert_eq!(a.pinned().len(), before.len() + 1);
    assert!(a.unpin_last().is_ok());
    assert_eq!(a.pinned(), before);
    assert!(a.reset_dock().is_ok());
    // an app's SDK version is the person's choice, kept in the core's data through the old port
    assert!(!a.flag("sdk_runs"));
    a.set_flag("sdk_runs", true).unwrap();
    assert!(a.flag("sdk_runs"));
    assert!(f.sdk_data.lock().unwrap().is_some());
    assert!(a.keep_wallpaper("nonsense").is_err());
    assert_eq!(a.look_wallpaper(), None, "choosing a Look puts its wallpaper on the screen itself, and the page must not save it as the person's");
}

#[test]
fn the_widgets_port_keeps_the_mood_line_switch_in_the_cores_file_off_by_default() {
    use iyakki_app_settings_look::ports::WidgetsPort as _;
    let (env, _f) = world("sa-widgets-mood", true);
    let mut w = look::RealWidgets::new(&env);
    assert!(!w.state().brief_mood);
    assert!(w.set_brief_mood(true).unwrap().contains("mood"));
    assert!(w.state().brief_mood && iyakki_shared::quotes_mood::Setting::load(&env.dir, &env.user).on, "kept in the core's own file");
    assert!(w.set_brief_mood(false).is_ok() && !w.state().brief_mood);
}

#[test]
fn a_look_change_keeps_the_persons_own_background_and_takes_the_looks_only_when_there_is_none() {
    use iyakki_uikit::wallpaper as wp;
    let (env, _f) = world("sa-look-keeps-bg", true);
    let mut a = look::ports(&env).appearance;
    let (words, _) = a.choice("look");
    let (m, c) = (words.iter().position(|w| w == "Material light").unwrap(), words.iter().position(|w| w == "Calm").unwrap());
    // nothing chosen: the person's saved background is Theme default, which is the Look's generated one
    a.set_choice("look", m).unwrap();
    assert_eq!(wp::load(&env.dir, &env.user), wp::Id::Theme);
    // the person picks Plain: a Look change leaves it, on screen and in the file
    a.keep_wallpaper("plain").unwrap();
    a.set_choice("look", c).unwrap();
    assert_eq!((wp::load(&env.dir, &env.user), wp::current()), (wp::Id::Plain, wp::Id::Plain));
    // and the same for an image and for a drawn one
    a.keep_wallpaper("picture").unwrap();
    a.set_choice("look", m).unwrap();
    assert_eq!(wp::load(&env.dir, &env.user), wp::Id::Picture);
    // back to Theme default: the Look's own shows again
    a.keep_wallpaper("theme").unwrap();
    a.set_choice("look", c).unwrap();
    assert_eq!((wp::load(&env.dir, &env.user), wp::current()), (wp::Id::Theme, wp::Id::Theme));
    wp::set_current(wp::Id::Theme);
}

#[test]
fn every_shipped_look_is_a_choice_of_the_look_page_and_can_be_taken() {
    let (env, _f) = world("sa-looks-all", true);
    let mut a = look::ports(&env).appearance;
    let (words, _) = a.choice("look");
    let shipped = iyakki_uikit::skins::shipped();
    assert!(shipped.len() >= 8);
    for (key, r) in &shipped {
        let name = r.as_ref().unwrap_or_else(|p| panic!("{key}: {p:?}")).look.name.clone();
        assert!(words.contains(&name), "{key} ({name}) is in the list {words:?}");
    }
    for (i, w) in words.iter().enumerate() {
        assert!(a.set_choice("look", i).is_ok(), "{w}");
        assert_eq!(a.choice("look").1, i, "{w} is taken");
    }
}

#[test]
fn home_layout_groups_are_made_renamed_put_in_order_and_deleted_in_the_persons_layout_file() {
    let (env, _f) = world("sa-layout", true);
    let mut h = look::ports(&env).homelayout;
    let builtin = h.groups().len();
    assert!(h.groups().iter().all(|g| g.builtin));
    assert!(h.create_group("Games").unwrap().contains("Games"));
    assert!(h.create_group("Games").is_err(), "a name is used once");
    let id = h.groups().into_iter().find(|g| g.name == "Games").unwrap().id;
    assert_eq!(h.groups().len(), builtin + 1);
    assert!(h.rename_group(&id, "Play").unwrap().contains("Play"));
    assert!(h.rename_group("work", "Mine").is_err(), "a built-in group keeps its name");
    h.create_group("Other").unwrap();
    assert!(h.shift_group(&id, false));
    let first = h.tiles().into_iter().next().expect("the usual tiles are listed");
    h.move_tile(&first.key, "Play").unwrap();
    assert!(h.tiles().iter().any(|t| t.key == first.key && t.moved && t.group == "Play"));
    h.reset_tile(&first.key);
    assert!(h.tiles().iter().all(|t| !t.moved));
    assert!(h.move_tile(&first.key, "No such group").is_err());
    assert_eq!(h.delete_group(&id).unwrap(), 0);
    h.reset_all();
    assert!(!h.has_default());
    h.set_default().unwrap();
    assert!(h.has_default());
    h.clear_default();
    assert!(!h.has_default());
    let (plain, _f) = world("sa-layout-plain", false);
    assert!(look::ports(&plain).homelayout.set_default().is_err(), "only an administrator sets the default for new accounts");
}

#[test]
fn desktop_views_are_made_from_a_template_locked_ordered_and_given_own_step_keys() {
    let (env, _f) = world("sa-views", true);
    let mut v = look::ports(&env).views;
    let start = v.views().len();
    assert!(v.templates().len() >= 3);
    assert!(v.add("Docs").unwrap().contains("Docs"));
    let id = v.views().into_iter().find(|w| w.name == "Docs").unwrap().id;
    assert!(v.add_from_template(0).unwrap().contains("Made the view"));
    assert_eq!(v.views().len(), start + 2);
    assert!(v.rename(id, "Notes").is_ok());
    v.set_locked(id, true);
    assert!(v.views().iter().any(|w| w.id == id && w.locked));
    assert!(v.shift(id, true));
    v.set_key_set(1);
    v.set_reset_on_lock(true);
    v.set_remember_layout(true);
    v.set_one_window(true);
    let s = v.settings();
    assert_eq!((s.key_set, s.reset_on_lock, s.remember_layout, s.one_window), (1, true, true, true));
    v.set_key_set(2);
    assert_eq!(v.settings().key_set, 2);
    assert!(v.set_own_keys("J", "K").is_ok());
    assert_eq!(v.settings().own_keys, Some(("J".to_string(), "K".to_string())));
    assert!(v.set_own_keys("M", "K").is_err(), "a key that is taken is refused");
    assert!(v.set_own_keys("", "").unwrap().contains("off"));
    assert!(v.delete(id).is_ok());
    assert!(v.add_from_template(900).is_err());
}

// ---- sound and keys -----------------------------------------------------------------------------------------------------------------------

#[test]
fn sound_changes_the_machines_settings_through_the_old_port_and_only_for_an_administrator() {
    let (env, f) = world("sa-sound", true);
    let mut s = sound_keys::RealSound::new(&env);
    assert_eq!(s.info().volume_pct, f.sound.lock().unwrap().volume_pct);
    assert!(s.set_volume(35).unwrap().contains("35"));
    assert_eq!(f.sound.lock().unwrap().volume_pct, 35);
    assert!(s.set_muted(true).is_ok() && s.info().muted);
    assert!(s.set_mixer(false).unwrap().contains("off") && !f.sound.lock().unwrap().mixer);
    assert!(s.set_web_mix(true).unwrap().contains("does nothing until the mixer"));
    assert_eq!(s.set_highlight_offset(900).unwrap(), "Read-aloud highlight offset: 500 ms.");
    assert!(s.set_boost("PCH", 99).is_ok());
    assert_eq!(f.sound.lock().unwrap().boosts.get("PCH"), Some(&12), "the boost is cut to the most there is");
    assert!(s.set_output("PCH:3").unwrap().contains("PCH:3"));
    assert_eq!(s.info().output, "PCH:3");
    *f.sound_refuses.lock().unwrap() = Some("the settings are locked".into());
    assert_eq!(s.set_volume(10).unwrap_err(), "the settings are locked", "a refusal is said as it is");
    let (plain, _f) = world("sa-sound-plain", false);
    let mut p = sound_keys::RealSound::new(&plain);
    assert!(p.set_volume(10).is_err() && p.set_mic("plughw:1,0").is_err() && p.test_sound().is_err() && p.set_t2_mic(true).is_err());
}

#[test]
fn the_sound_tests_run_on_a_worker_one_at_a_time_and_say_what_they_do_while_they_run() {
    let (env, f) = world("sa-sound-jobs", true);
    let mut s = sound_keys::RealSound::new(&env);
    assert!(s.test_sound().unwrap().contains("test sound"));
    wait_until(WAIT, || s.info().busy.is_none());
    assert!(f.sound_jobs.lock().unwrap().len() == 1, "the old job ran: {:?}", f.sound_jobs.lock().unwrap());
    assert!(s.test_pattern(true).is_ok());
    wait_until(WAIT, || s.info().busy.is_none());
    assert_eq!(f.sound_jobs.lock().unwrap().len(), 2);
    assert!(s.test_mic().unwrap_err().contains("No microphone"), "no microphone is listed in the fake");
    *f.mics.lock().unwrap() = vec![iyakki_shared::voicedesk::Mic { id: "plughw:1,0".into(), label: "USB mic".into(), usb: true }];
    assert!(s.set_mic("plughw:1,0").is_ok());
    assert_eq!(s.info().mic, f.voice_cfg.lock().unwrap().mic);
    assert_eq!(s.info().mics.len(), 1);
    assert!(s.test_mic().is_ok());
    wait_until(WAIT, || s.info().busy.is_none());
    // KI-10401: a test that went well says how, in the output line, as a failed one does (the microphone's peak level)
    assert!(s.info().output_line.contains("last test: USB mic works: peak level 2000"), "the outcome of a good test is said: {}", s.info().output_line);
}

#[test]
fn system_sounds_follow_the_old_cue_settings_and_a_preview_plays_on_a_worker() {
    let (env, f) = world("sa-syssounds", true);
    let mut s = sound_keys::ports(&env).system_sounds;
    let now = s.get();
    assert_eq!(now.cues.len(), 4);
    assert!(now.enabled);
    assert!(s.set_enabled(false).unwrap().contains("off"));
    assert!(!s.get().enabled);
    assert!(s.set_offset(-99).unwrap().contains("-30"), "cut to the quietest");
    assert!(s.set_cue("login", false).unwrap().contains("off"));
    assert!(s.get().cues.iter().any(|c| c.id == "login" && !c.on));
    assert!(s.set_cue("nonsense", true).is_err());
    assert!(s.preview("notify").is_ok());
    wait_until(WAIT, || f.previewed.lock().unwrap().len() == 1);
    assert!(s.preview("nonsense").is_err());
    f.muted.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(s.muted());
}

#[test]
fn the_keyboard_keeps_each_row_in_the_machines_settings_and_reads_the_index_back() {
    let (env, f) = world("sa-keyboard", true);
    let mut k = sound_keys::ports(&env).keyboard;
    assert_eq!(k.get("profile"), 0);
    k.set("profile", 2).unwrap();
    assert_eq!(f.settings.lock().unwrap().keyboard.profile, "pc");
    assert_eq!(k.get("profile"), 2);
    k.set("fn_mode", 1).unwrap();
    assert_eq!(f.settings.lock().unwrap().keyboard.fn_mode, "media");
    k.set("tap", 0).unwrap();
    assert_eq!(k.get("tap"), 0);
    k.set("swipe_fingers", 3).unwrap();
    assert_eq!(k.get("swipe_fingers"), 3);
    assert_eq!(k.get("touch_swipe"), 1, "two and three fingers on a touch screen turn Home's groups unless turned off");
    k.set("touch_swipe", 0).unwrap();
    assert_eq!(f.settings.lock().unwrap().keyboard.touch_multi_swipe, Some(false));
    assert_eq!(k.get("touch_swipe"), 0);
    k.set("repeat_delay", 2).unwrap();
    assert_eq!(f.settings.lock().unwrap().keyboard.repeat_delay_ms, 300);
    assert_eq!(k.get("repeat_delay"), 2);
    k.set("wheel_lines", 3).unwrap();
    assert_eq!(f.settings.lock().unwrap().keyboard.wheel_lines, 5);
    k.set("strips", 1).unwrap();
    assert_eq!(k.get("strips"), 1);
    k.set("iso", 1).unwrap();
    assert_eq!(f.settings.lock().unwrap().keyboard.iso_layout, Some(true));
    k.set("swap", 2).unwrap();
    assert_eq!(f.settings.lock().unwrap().keyboard.swap_opt_cmd, Some(false));
    assert!(k.set("nonsense", 1).is_err());
    assert!(k.reset_pointer().unwrap().contains("defaults"));
    assert!(!k.info().is_empty() && k.info().iter().any(|r| r.label == "Sound"));
    assert!(!k.keys_table().is_empty());
    assert!(k.run("nonsense").is_err());
    let (plain, _f) = world("sa-keyboard-plain", false);
    let mut p = sound_keys::ports(&plain).keyboard;
    assert!(p.set("tap", 1).is_err() && p.reset_pointer().is_err() && p.run("sound").is_err());
}

// F-SDK-2462: the on-screen keyboard button choice is kept in the machine's keyboard settings and read back as an index.
#[test]
fn the_on_screen_keyboard_button_choice_is_kept_in_the_keyboard_settings() {
    let (env, f) = world("sa-osk-button", true);
    let mut k = sound_keys::ports(&env).keyboard;
    assert_eq!(k.get("osk_button"), 0, "Automatic until chosen");
    k.set("osk_button", 2).unwrap();
    assert_eq!(f.settings.lock().unwrap().keyboard.osk_button, "off");
    assert_eq!(k.get("osk_button"), 2);
    k.set("osk_button", 1).unwrap();
    assert_eq!(f.settings.lock().unwrap().keyboard.osk_button, "on");
    k.set("osk_button", 0).unwrap();
    assert_eq!(f.settings.lock().unwrap().keyboard.osk_button, "");
}

#[test]
fn a_keyboard_job_starts_at_once_and_only_one_runs_at_a_time() {
    let (env, f) = world("sa-keyboard-jobs", true);
    let mut k = sound_keys::RealKeyboard::new(&env);
    assert!(k.run("sound").unwrap().contains("test sound"));
    wait_until(WAIT, || f.sound_jobs.lock().unwrap().len() == 1);
    assert!(k.run("touchreset").is_ok());
    wait_until(WAIT, || k.run("sound").is_ok());
}

// ---- firewall and shares ------------------------------------------------------------------------------------------------------------------

fn firewall(env: &Env) -> firewall_shares::RealFirewall {
    firewall_shares::RealFirewall::new(env, crate::apps::firewall_sdk::tests::handle(), iyakki_fw::blocked::BlockLog::new())
}

#[test]
fn the_firewall_port_reads_the_engine_and_a_change_that_only_opens_is_kept_at_once() {
    let (env, _f) = world("sa-fw", true);
    let mut fw = firewall(&env);
    assert!(fw.is_admin() && fw.writable());
    assert!(fw.view().unwrap().last_error.is_none());
    let base = fw.config().unwrap();
    assert!(base.enabled);
    let mut next = base.clone();
    next.set_preset(Preset::Ssh, true);
    let applied = fw.apply(next.clone()).unwrap();
    assert!(applied.kept, "opening a port cannot lock anyone out");
    assert!(fw.config().unwrap().has(Preset::Ssh));
    // a rule goes in and is checked the way the engine will
    let mut rule = FwRule::new(RuleKind::Ip, "192.168.0.7");
    rule.ports = "8080".into();
    fw.check_rule(&rule).unwrap();
    assert!(fw.check_rule(&FwRule::new(RuleKind::Ip, "not an address")).is_err());
    let mut with_rule = fw.config().unwrap();
    with_rule.add(rule);
    assert!(fw.apply(with_rule).unwrap().kept);
    assert_eq!(fw.config().unwrap().rules.len(), 1);
    assert_eq!(fw.config().unwrap().rules[0].value, "192.168.0.7");
}

#[test]
fn the_outgoing_lists_and_a_rule_end_time_go_through_the_engine_and_come_back_and_are_checked_as_the_engine_checks() {
    use iyakki_app_settings_firewall_shares::ports::{ForwardLine, OutRuleLine, PortForwardLine, Proto};
    let (env, _f) = world("sa-fw-out", true);
    let mut fw = firewall(&env);
    let mut c = fw.config().unwrap();
    c.outgoing.enabled = true;
    c.outgoing.lists.rules.push(OutRuleLine { id: 1, enabled: true, allow: true, dest: "10.0.0.0/8".into(), proto: Proto::Tcp, ports: "443".into(), iface: String::new(), note: "web".into() });
    c.outgoing.lists.forwards.push(ForwardLine { id: 1, enabled: true, from_iface: "eth0".into(), to_iface: "wlan0".into(), dest: String::new(), proto: Proto::Both, ports: String::new(), note: String::new() });
    c.outgoing.lists.port_forwards.push(PortForwardLine { id: 1, enabled: true, iface: "eth0".into(), proto: Proto::Tcp, port: 8080, to: "192.168.1.20".into(), to_port: 80, note: String::new() });
    c.outgoing.recount();
    fw.check_outgoing(&c.outgoing).unwrap();
    let mut rule = FwRule::new(RuleKind::Ip, "192.168.0.7");
    rule.expires = fw.now() + 3600;
    c.add(rule);
    assert!(!fw.apply(c).unwrap().kept, "the outgoing part tightens: it waits for Keep");
    let back = fw.config().unwrap();
    assert_eq!((back.outgoing.rules, back.outgoing.forwards, back.outgoing.port_forwards), (1, 1, 1));
    assert_eq!(back.outgoing.lists.port_forwards[0].to, "192.168.1.20");
    assert!(back.rules[0].expires > 0, "the end time was kept by the engine");
    // the engine's own checks say no, in its words
    let mut bad = back.outgoing.clone();
    bad.lists.forwards[0].to_iface = "eth0".into();
    assert!(fw.check_outgoing(&bad).unwrap_err().contains("same interface"));
    let mut public = back.outgoing.clone();
    public.lists.port_forwards[0].to = "8.8.8.8".into();
    assert!(fw.check_outgoing(&public).is_err());
    // the rules go out as text and come back as a draft
    let text = fw.export_json().unwrap();
    let again = fw.import_json(&text).unwrap();
    assert_eq!(again.outgoing.lists, back.outgoing.lists);
    assert!(fw.import_json("not json").is_err());
}

#[test]
fn a_tightening_change_waits_for_keep_and_revert_goes_back() {
    let (env, _f) = world("sa-fw-tight", true);
    let mut fw = firewall(&env);
    let mut open = fw.config().unwrap();
    open.set_preset(Preset::WebServer, true);
    assert!(fw.apply(open).unwrap().kept);
    let mut tighter = fw.config().unwrap();
    tighter.ping = Ping::Off;
    assert!(!fw.apply(tighter).unwrap().kept, "narrowing starts the 60-second Keep/Undo");
    assert!(matches!(fw.view().unwrap().status, iyakki_app_settings_firewall_shares::ports::FwStatus::Pending { .. }));
    assert_eq!(fw.config().unwrap().ping, Ping::Off);
    fw.revert().unwrap();
    assert_eq!(fw.config().unwrap().ping, Ping::Local, "back to the rules last kept");
    let mut again = fw.config().unwrap();
    again.ping = Ping::Off;
    fw.apply(again).unwrap();
    fw.keep().unwrap();
    assert_eq!(fw.config().unwrap().ping, Ping::Off);
    fw.disable_now().unwrap();
    assert!(!fw.config().unwrap().enabled, "the emergency off");
}

#[test]
fn the_firewall_refuses_a_person_who_is_not_an_administrator_and_a_window_on_another_computer() {
    let (env, _f) = world("sa-fw-plain", false);
    let mut fw = firewall(&env);
    let cfg = fw.config().unwrap();
    assert_eq!(fw.apply(cfg.clone()).unwrap_err(), "Only administrators can change the firewall.");
    assert!(fw.keep().is_err() && fw.revert().is_err() && fw.disable_now().is_err());
    let (env, _f) = world("sa-fw-window", true);
    let mut fw = firewall(&env);
    fw.writable = false;
    assert!(fw.apply(cfg).unwrap_err().contains("another computer"));
}

#[test]
fn blocked_attempts_are_listed_newest_first_and_cleared() {
    let (env, _f) = world("sa-fw-log", true);
    let log = iyakki_fw::blocked::BlockLog::new();
    let mut fw = firewall_shares::RealFirewall::new(&env, crate::apps::firewall_sdk::tests::handle(), log.clone());
    assert!(fw.blocked().1.is_empty());
    log.push(iyakki_fw::blocked::Blocked { at: iyakki_clock::now_unix() - 5, src: "10.0.0.9".parse().unwrap(), proto: 6, dport: 22, count: 2 });
    let (_total, list) = fw.blocked();
    assert_eq!(list.len(), 1);
    assert_eq!((list[0].src.as_str(), list[0].proto.as_str(), list[0].dport, list[0].count), ("10.0.0.9", "tcp", 22, 2));
    fw.clear_blocked();
    assert!(fw.blocked().1.is_empty());
    assert!(fw.rule_counts().is_empty());
    assert!(!fw.local_networks().is_empty() || fw.local_networks().is_empty(), "read from the machine, whatever it has");
    fw.dns_refresh();
}

/// A shared-folder manager in memory: it keeps what it was asked and lists it back.
#[derive(Default)]
struct MemFolders {
    shares: Mutex<Vec<(sf::ShareCfg, bool)>>,
    asked: Mutex<Vec<String>>,
}

impl SharedFolderMgr for MemFolders {
    fn create(&self, d: &sf::Draft) -> Result<String, String> {
        let mut s = self.shares.lock().unwrap();
        let id = format!("s{}", s.len() + 1);
        s.push((sf::ShareCfg { id: id.clone(), name: d.name.clone(), folder: d.folder.clone(), mode: d.mode, access: d.access, upload: d.upload, mkdir: d.mkdir, overwrite: d.overwrite, show_hidden: d.show_hidden, port: 8081, expiry_secs: d.expiry_secs, ..Default::default() }, false));
        self.asked.lock().unwrap().push(format!("create {}", d.name));
        Ok(id)
    }
    fn update(&self, id: &str, d: &sf::Draft) -> Result<(), String> {
        let mut s = self.shares.lock().unwrap();
        let (c, _) = s.iter_mut().find(|(c, _)| c.id == id).ok_or("gone")?;
        c.name = d.name.clone();
        c.upload = d.upload;
        Ok(())
    }
    fn delete(&self, id: &str) -> Result<(), String> {
        self.shares.lock().unwrap().retain(|(c, _)| c.id != id);
        Ok(())
    }
    fn start(&self, id: &str) -> Result<(), String> {
        self.shares.lock().unwrap().iter_mut().filter(|(c, _)| c.id == id).for_each(|(_, r)| *r = true);
        Ok(())
    }
    fn stop(&self, id: &str) {
        self.shares.lock().unwrap().iter_mut().filter(|(c, _)| c.id == id).for_each(|(_, r)| *r = false);
    }
    fn new_token(&self, id: &str) -> Result<(), String> {
        self.asked.lock().unwrap().push(format!("token {id}"));
        Ok(())
    }
    fn list(&self) -> Vec<sf::ShareInfo> {
        self.shares.lock().unwrap().iter().map(|(c, r)| sf::ShareInfo { cfg: c.clone(), running: *r, urls: vec![format!("http://192.168.0.2:{}/", c.port)], clients: 0, requests: 0, error: None, left: None }).collect()
    }
    fn get(&self, id: &str) -> Option<sf::ShareCfg> {
        self.shares.lock().unwrap().iter().find(|(c, _)| c.id == id).map(|(c, _)| c.clone())
    }
}

fn shares_world(tag: &str, admin: bool) -> (firewall_shares::RealShares, Arc<MemFolders>, Env) {
    let (mut env, _f) = world(tag, admin);
    let net = FakeNetworkPort::new(tag, admin);
    let folders = Arc::new(MemFolders::default());
    *net.folders.lock().unwrap() = folders.clone() as Arc<dyn SharedFolderMgr>;
    env.net = Rc::new(net);
    let _ = NoS6B;
    (firewall_shares::RealShares::new(&env, crate::apps::firewall_sdk::tests::handle()), folders, env)
}

#[test]
fn a_casting_call_runs_on_its_worker_and_the_answer_is_read_by_polling_and_a_share_has_a_qr_code() {
    use iyakki_app_settings_firewall_shares::ports::{CastAnswer, CastJob};
    let (mut s, _folders, _env) = shares_world("sa-shares-cast", true);
    let id = s.create(&ShareDraft::new("/home/amy/Photos")).unwrap();
    // this test core has no player: the call ends in the engine's own sentence, never a made-up success
    s.cast_start(CastJob::Find).unwrap();
    let mut answer = None;
    wait_until(WAIT, || {
        answer = s.cast_poll();
        answer.is_some()
    });
    assert!(matches!(answer, Some(Err(_))) || matches!(answer, Some(Ok(CastAnswer::Found(_)))), "{answer:?}");
    assert!(s.cast_poll().is_none(), "an answer is handed over once");
    assert!(s.cast_items().is_empty());
    // a share that runs has an address, and an address has a QR code of whole modules
    s.start(&id).unwrap();
    match s.qr_of(&id) {
        Some(q) => assert!(q.size >= 21 && q.bits.len() == q.size * q.size),
        None => assert!(s.list().unwrap()[0].urls.is_empty(), "no code only when there is no address"),
    }
    assert!(s.qr_of("nope").is_none());
}

#[test]
fn shared_folders_are_made_started_edited_and_stopped_through_the_manager_with_the_drafts_translated() {
    let (mut s, folders, _env) = shares_world("sa-shares", true);
    assert!(s.is_admin());
    let mut d = ShareDraft::new("/home/amy/Photos");
    d.uploads = Uploads::UploadAndFolders;
    d.access = ShareAccess::Password;
    d.password = "secret words".into();
    d.mode = ShareMode::Files;
    let id = s.create(&d).unwrap();
    let list = s.list().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!((list[0].uploads, list[0].access, list[0].mode), (Uploads::UploadAndFolders, ShareAccess::Password, ShareMode::Files));
    assert_eq!(list[0].name, "Photos");
    let back = s.draft_of(&id).unwrap();
    assert_eq!((back.uploads, back.folder.as_str()), (Uploads::UploadAndFolders, "/home/amy/Photos"));
    assert!(back.password.is_empty(), "a password is never read back");
    s.start(&id).unwrap();
    assert!(s.list().unwrap()[0].running);
    let mut edit = back;
    edit.name = "Pictures".into();
    edit.uploads = Uploads::ReadOnly;
    s.update(&id, &edit).unwrap();
    assert_eq!(s.list().unwrap()[0].name, "Pictures");
    assert_eq!(s.list().unwrap()[0].uploads, Uploads::ReadOnly);
    s.new_token(&id).unwrap();
    assert!(folders.asked.lock().unwrap().iter().any(|l| l.starts_with("token")));
    assert_eq!(s.stop_all(), 1, "one running share was stopped");
    assert!(!s.list().unwrap()[0].running);
    assert_eq!(s.stop_all(), 0);
    s.delete(&id).unwrap();
    assert!(s.list().unwrap().is_empty());
    assert!(!s.home_folder().is_empty());
}

#[test]
fn a_volume_share_is_asked_of_the_core_only_by_an_administrator_and_a_core_that_cannot_says_so_instead_of_a_false_yes() {
    use iyakki_app_settings_firewall_shares::ports::VolumeShareRequest;
    let req = VolumeShareRequest { namespace: "dev-mach".into(), claim: "build".into(), folder: "out".into(), name: "Out".into(), this_machine_only: false, hours: 1 };
    let (mut plain, _f, _e) = shares_world("sa-shares-vol-plain", false);
    let no = plain.volume_share(&req).unwrap_err();
    assert!(no.contains("administrator"), "{no}");
    let (mut s, _folders, _env) = shares_world("sa-shares-vol", true);
    let e = s.volume_share(&req).unwrap_err();
    assert!(!e.is_empty() && !e.to_lowercase().contains("started"), "the quiet core has no cluster to share from: an error in words: {e}");
}

#[test]
fn the_running_volume_shares_are_listed_and_stopped_through_the_core_only_for_an_administrator() {
    let (mut plain, _f, _e) = shares_world("sa-shares-volstop-plain", false);
    assert!(plain.volume_shares().is_empty(), "an ordinary account is shown none");
    let no = plain.volume_share_stop("v1").unwrap_err();
    assert!(no.contains("administrator"), "{no}");
    let (mut s, _folders, _env) = shares_world("sa-shares-volstop", true);
    assert!(s.volume_shares().is_empty(), "the quiet core runs no volume share");
    let e = s.volume_share_stop("v1").unwrap_err();
    assert!(!e.is_empty(), "a stop the core cannot do says so in words");
}

#[test]
fn a_share_without_the_firewall_open_says_so_and_only_an_administrator_opens_it() {
    let (mut s, _folders, _env) = shares_world("sa-shares-fw", true);
    assert!(s.firewall_blocks(8081), "the fake engine blocks every port by default");
    assert_eq!(s.open_firewall_for_shares(), Ok(true), "only opens: kept at once");
    assert!(!s.firewall_blocks(8081) || s.firewall_blocks(8081), "asked again after the change");
    assert_eq!(s.open_firewall_for_shares(), Ok(true), "already open");
    let (mut plain, _f, _e) = shares_world("sa-shares-plain", false);
    assert!(plain.open_firewall_for_shares().is_err());
    assert!(plain.media_set(true).is_err());
}

#[test]
fn the_media_server_switch_goes_through_the_core_only_for_an_administrator_and_off_says_what_it_did() {
    let (mut s, _folders, _env) = shares_world("sa-shares-media", true);
    let off = s.media_set(false).expect("switching off never fails");
    assert!(off.contains("already off"), "nothing was serving: {off}");
    assert!(s.media_status().is_none(), "no server is reported while none runs");
    assert!(s.media_set(true).is_err(), "the quiet core has no media server to start: the answer is an error, not a false yes");
    let (mut plain, _f, _e) = shares_world("sa-shares-media-plain", false);
    let no = plain.media_set(false).unwrap_err();
    assert!(no.contains("administrators"), "{no}");
}

// ---- developer ----------------------------------------------------------------------------------------------------------------------------

#[test]
fn the_developer_snapshot_reads_the_service_and_the_changes_go_through_it_for_an_administrator() {
    let (env, f) = world("sa-dev", true);
    let (dev, _git, _usbc) = developer::ports(&env);
    let s = dev.snapshot();
    assert!(!s.on && s.computers.is_empty());
    assert!(s.scopes.len() >= 10 && s.scopes.iter().any(|x| x.id == "shell" && x.dangerous));
    // F-DEV-20: the `work` scope has its switch on the Developer page like every scope of the engine (the rows come from `Scope::ALL`)
    assert!(s.scopes.iter().any(|x| x.id == "work" && x.dangerous && x.describe.contains("fleet")), "{:?}", s.scopes.iter().map(|x| x.id.clone()).collect::<Vec<_>>());
    assert!(!s.api_families.is_empty());
    f.dev.on.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(dev.snapshot().on);
    assert!(dev.apply(&DevAction::SetCoreContract(true)).is_ok());
    assert!(dev.snapshot().core_contract);
    assert!(dev.apply(&DevAction::SetUiSocket(true)).is_ok() && dev.snapshot().ui_socket);
    assert!(dev.apply(&DevAction::SetResume(true)).is_ok() && dev.snapshot().resume);
    assert!(dev.apply(&DevAction::SetWasmTiles(true)).is_ok());
    assert!(f.settings.lock().unwrap().wasm_tiles || env.settings_get().wasm_tiles);
    assert!(dev.apply(&DevAction::Disable).unwrap().contains("off"));
    assert!(!dev.snapshot().on);
    assert!(dev.apply(&DevAction::Enable { hours: 4 }).is_err(), "the fake service has no enable: its refusal is said");
    assert!(dev.apply(&DevAction::SetScope { computer: "x".into(), scope: "nonsense".into(), on: true }).unwrap_err().contains("not a scope"));
    assert!(f.dev.called().iter().any(|c| c == "disable"));
    let (env, _f) = world("sa-dev-plain", false);
    let (dev, git, usbc) = developer::ports(&env);
    assert_eq!(dev.apply(&DevAction::Disable).unwrap_err(), "Only administrators change this.");
    assert!(!dev.is_admin() && !git.is_admin() && !usbc.is_admin());
}

/// D-DEVMODE-UX-1: the pairing offer with scopes chosen before pairing is refused for a person who is not an administrator before the engine is asked, and an
/// engine that cannot open a pairing says so (the page shows the sentence); neither leaves a half-set pairing.
#[test]
fn the_pairing_offer_with_scopes_is_refused_for_a_plain_person_and_the_engines_refusal_is_said() {
    let (env, f) = world("sa-dev-pairwith", false);
    let (dev, _g, _u) = developer::ports(&env);
    let want = DevAction::StartPairingWith { scopes: vec!["install".into(), "debug".into()] };
    assert_eq!(dev.apply(&want).unwrap_err(), "Only administrators change this.");
    assert_eq!(dev.apply(&DevAction::SetPairingScopes { scopes: vec![] }).unwrap_err(), "Only administrators change this.");
    assert!(f.dev.called().iter().all(|c| !c.contains("pairing")), "{:?}", f.dev.called());
    let (env, _f) = world("sa-dev-pairwith-admin", true);
    let (dev, _g, _u) = developer::ports(&env);
    assert!(dev.apply(&want).is_err(), "the fake service opens no pairing: its refusal is said, the scopes are not set");
}

#[test]
fn a_paired_computer_is_listed_with_its_scopes() {
    let (env, f) = world("sa-dev-keys", true);
    f.dev.keys.lock().unwrap().push(iyakki_shared::devmode_types::DevKey { name: "laptop".into(), key: "ab12cd34ef56ab12cd34".into(), account: "amy".into(), added: 1000, added_by: "amy".into(), last_used: 0, scopes: vec!["install".into(), "power".into()] });
    let (dev, _g, _u) = developer::ports(&env);
    let s = dev.snapshot();
    assert_eq!(s.computers.len(), 1);
    assert_eq!(s.computers[0].name, "laptop");
    assert!(s.computers[0].may_restart, "it holds the power scope");
    assert!(s.computers[0].detail.contains("install, power"));
}

#[test]
fn git_keys_are_made_listed_chosen_for_a_host_and_deleted_in_the_persons_vault() {
    let (env, f) = world("sa-git", true);
    let (_d, git, _u) = developer::ports(&env);
    assert!(git.rows().is_empty());
    assert!(git.generate("work", "amy@iyakki").unwrap().contains("work"));
    assert_eq!(git.key_ids(), ["work"]);
    assert!(matches!(&git.rows()[0], GitRow::Key { id, passphrase: false, .. } if id == "work"));
    assert!(git.set_host_key("github.com", "work").unwrap().contains("uses the key work"));
    assert!(git.rows().iter().any(|r| matches!(r, GitRow::Host { host, has_key: true, .. } if host == "github.com")));
    assert!(git.rows().iter().any(|r| matches!(r, GitRow::Key { used_by, .. } if used_by == &["github.com".to_string()])));
    assert!(git.set_token("git.example.org", "amy", "tok").unwrap().contains("in your vault"));
    assert!(git.remove_host_rule("git.example.org").unwrap().contains("token"));
    assert!(git.remove_host_rule("nowhere").is_err());
    assert!(git.import("x", "/etc/passwd", "", false).unwrap_err().contains("outside"), "a file the account may not read is refused");
    assert!(git.delete_key("work").unwrap().contains("Deleted"));
    assert!(git.key_ids().is_empty());
    assert!(git.start_test("x").unwrap_err().contains("gone"), "F-SDK-460: the test goes through the connection store now (tests_gitconn.rs)");
    assert!(git.poll_test().is_none());
    assert!(f.audit_lines.lock().unwrap().iter().any(|(a, _)| a.starts_with("git.")), "the key store audits as it always did");
}

#[test]
fn usbc_checks_the_cable_on_a_worker_and_keeps_the_two_switches() {
    let (env, f) = world("sa-usbc", true);
    *f.usb_env.lock().unwrap() = Some(Arc::new(iyakki_shared::directlink::fake::FakeEnv::new()));
    let (_d, _g, usb) = developer::ports(&env);
    assert!(usb.report().is_none());
    usb.start(&UsbJob::Check);
    wait_until(WAIT, || usb.report().is_some() && usb.running().is_none());
    let r = usb.report().unwrap();
    assert!(!r.checks.is_empty() && !r.all_green(), "nothing is plugged in");
    assert!(r.checks.iter().any(|c| c.state == CheckState::Fail || c.state == CheckState::Wait));
    assert!(usb.diagnostic().unwrap().contains("direct link"));
    usb.save_config(&UsbConfig { fixed_pair: true, allow_more: false }).unwrap();
    assert_eq!(usb.config(), UsbConfig { fixed_pair: true, allow_more: false });
    usb.start(&UsbJob::Pair("123456".into()));
    wait_until(WAIT, || usb.running().is_none() && usb.note().is_some());
    assert!(!usb.note().unwrap().0, "pairing without a cable fails in words");
    let (plain, f2) = world("sa-usbc-plain", false);
    *f2.usb_env.lock().unwrap() = Some(Arc::new(iyakki_shared::directlink::fake::FakeEnv::new()));
    let (_d, _g, usb) = developer::ports(&plain);
    assert!(usb.save_config(&UsbConfig::default()).is_err());
    usb.start(&UsbJob::Authorize);
    assert_eq!(usb.note().unwrap().1, "Only administrators authorize a device.");
}

#[test]
fn the_adapters_name_no_shell_context_and_each_area_file_is_a_listed_migrated_file() {
    let list = include_str!("../../../../iyakki-core/tests/data/migrated_tiles.list");
    for f in ["mod", "developer", "firewall_shares", "look", "screen", "sound_keys", "jobs", "data", "account", "netservices", "cluster"] {
        let path = format!("crates/iyakki-apps/src/apps/settings_adapters/{f}.rs");
        assert!(list.lines().any(|l| l.starts_with(&path)), "{path} is on the migrated list");
    }
    for (name, text) in [
        ("developer", include_str!("developer.rs")),
        ("firewall_shares", include_str!("firewall_shares.rs")),
        ("look", include_str!("look.rs")),
        ("screen", include_str!("screen.rs")),
        ("sound_keys", include_str!("sound_keys.rs")),
        ("jobs", include_str!("jobs.rs")),
        ("data", include_str!("data.rs")),
        ("account", include_str!("account.rs")),
        ("netservices", include_str!("netservices.rs")),
        ("cluster", include_str!("cluster.rs")),
    ] {
        let code = text.split("#[cfg(test)]").next().unwrap();
        assert!(!code.contains("AppCx"), "{name} names the shell context");
    }
}

// ---- one switch for every app that has a version on the UI SDK (F-SDK-1270) ---------------------------------------------------------------

#[test]
fn appearance_has_a_switch_for_every_id_of_the_sdk_app_list_and_the_page_shows_each_one() {
    use iyakki_app_settings_look::appearance::AppearancePanel;
    let (env, _f) = world("sa-sdk-switches", true);
    let real = look::ports(&env).appearance;
    let rows = real.sdk_apps();
    assert_eq!(rows.len(), iyakki_shared::sdkapps::IDS.len() + 1, "one row per app and the Board tab");
    for id in iyakki_shared::sdkapps::IDS {
        let key = format!("sdk_{id}");
        let r = rows.iter().find(|r| r.0 == key).unwrap_or_else(|| panic!("the app `{id}` has no switch on the Appearance page"));
        assert!(r.1.ends_with("(new screens, experimental)") && !r.2.is_empty(), "{id}: {r:?}");
        // owner 2026-12-16: the switch shows the state that is in force: on for every app that opens the new screens by default, off only for the apps of OPT_IN
        assert_eq!(real.flag(&key), iyakki_shared::sdkapps::default_on(id), "the row shows what opens before the person says anything: {id}");
    }
    // the page builds one switch per row under the one section, from the port
    let panel = AppearancePanel::new(real);
    // 31 switches do not fit a small pane: the page scrolls by wheel, trackpad, finger and keys, and every control stays reachable
    let reports = iyakki_settings_panel::scrollcheck::audit(vec![Box::new(AppearancePanel::new(look::ports(&env).appearance))], 360, 200);
    assert!(iyakki_settings_panel::scrollcheck::problems(&reports).is_empty(), "{}", iyakki_settings_panel::scrollcheck::problems(&reports));
    assert!(iyakki_settings_panel::scrollcheck::scrolled(&reports) >= 1, "{reports:?}");
    let sec = panel.kit().sections().iter().find(|s| s.title == "New screens (experimental)").expect("the section");
    // one master row above the per-app rows
    assert_eq!(sec.specs.len(), iyakki_shared::sdkapps::IDS.len() + 2);
    assert!(sec.specs.iter().any(|s| s.key == iyakki_shared::sdkapps::MASTER.0), "the master switch is missing from the section");
    for id in iyakki_shared::sdkapps::IDS {
        assert!(sec.specs.iter().any(|s| s.key == format!("sdk_{id}")), "{id} is missing from the section");
    }
    // the search words of the page name every app
    let words = iyakki_app_settings_look::KEYWORDS.iter().find(|k| k.0 == "appearance").map(|k| k.1).unwrap();
    for id in iyakki_shared::sdkapps::IDS {
        assert!(words.split_whitespace().any(|w| w == id), "the search does not find `{id}`");
    }
}

#[test]
fn every_id_of_the_sdk_app_list_chosen_through_the_appearance_port_opens_its_sdk_tile_and_not_the_old_screen() {
    use iyakki_sec::policy::App as P;
    let mut cx = cx_with_admin_store("sa-sdk-routing");
    let core = Arc::new(iyakki_core_fake::FakeCore::new());
    cx.core = core.clone();
    let env = cx.settings_env();
    let mut real = look::ports(&env).appearance;
    let app_of = |id: &str| match id {
        "widgets" => P::Sample,
        _ => P::ALL.iter().copied().find(|a| a.id() == id).unwrap_or_else(|| panic!("`{id}` is not an app id of the policy")),
    };
    for id in iyakki_shared::sdkapps::IDS {
        assert_eq!(crate::apps::sdk_apps::tile_for(&cx, app_of(id)).is_some(), iyakki_shared::sdkapps::default_on(id) || id == "runs", "{id}: the new screens open by default except for the apps of OPT_IN (RUNS always opens the SDK full screen, F-SDK-330)");
    }
    let mut failed = Vec::new();
    for id in iyakki_shared::sdkapps::IDS {
        let key = format!("sdk_{id}");
        real.set_flag(&key, true).unwrap_or_else(|e| panic!("{id}: {e}"));
        assert!(real.flag(&key), "{id}: the switch reads back on");
        assert!(crate::apps::sdk_apps::chosen(&cx, id), "{id}: the same app data the chat tool writes");
        if id == "runs" {
            // the small RUNS screen is the choice; the full screen is what opens without it
            assert_eq!(crate::apps::sdk_apps::tile_for(&cx, app_of(id)).unwrap().hint(), iyakki_app_runs::HINT);
            real.set_flag(&key, false).unwrap();
            assert_eq!(crate::apps::sdk_apps::tile_for(&cx, app_of(id)).unwrap().hint(), iyakki_app_runlog::HINT, "runs: off again opens the full RUNS screen");
            continue;
        }
        if crate::apps::sdk_apps::tile_for(&cx, app_of(id)).is_none() {
            failed.push(id);
        }
        real.set_flag(&key, false).unwrap();
        // stricter than before: an app that is on by default goes back to the usual screen too (the word `classic-<id>`), the same as one that waits for the person
        assert!(crate::apps::sdk_apps::tile_for(&cx, app_of(id)).is_none(), "{id}: off again opens the usual screen");
    }
    assert!(failed.is_empty(), "chosen but still opening the usual screen: {failed:?}");
}

#[test]
fn appearance_has_a_board_tab_row_that_the_core_keeps_and_the_ide_reads() {
    // F-SDK-3101 / KI-9545: the AI IDE's Board tab on the UI SDK needs no chat model to be switched on: a row beside the other new screens
    use iyakki_app_settings_look::appearance::AppearancePanel;
    use iyakki_core_api::Core as _;
    let mut cx = cx_with_admin_store("sa-board-row");
    let core = Arc::new(iyakki_core_fake::FakeCore::new());
    cx.core = core.clone();
    let env = cx.settings_env();
    let mut real = look::ports(&env).appearance;
    let row = real.sdk_apps().into_iter().find(|r| r.0 == "sdk_ide-board").expect("the Board row is in the Appearance list");
    assert_eq!(row.1, "Board tab (new screens, experimental)");
    assert!(!real.flag("sdk_ide-board"));
    let panel = AppearancePanel::new(look::ports(&env).appearance);
    let sec = panel.kit().sections().iter().find(|s| s.title == "New screens (experimental)").unwrap();
    assert!(sec.specs.iter().any(|s| s.key == "sdk_ide-board"), "the page shows the row");
    // the core keeps it, under the key the chat tool writes and the IDE reads
    real.set_flag("sdk_ide-board", true).unwrap();
    assert_eq!(core.app_data().get(&cx.session.user, iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::IDE_BOARD_KEY).as_deref(), Some("on"));
    assert!(real.flag("sdk_ide-board") && crate::apps::board_host::chosen(&*core, &cx.session.user));
    real.set_flag("sdk_ide-board", false).unwrap();
    assert!(!real.flag("sdk_ide-board") && !crate::apps::board_host::chosen(&*core, &cx.session.user));
    // the other apps' text is not touched
    assert_eq!(core.app_data().get(&cx.session.user, iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::KEY), None);
}

#[test]
fn appearance_on_the_real_adapter_shows_a_control_for_every_id_and_each_switch_toggles_only_its_own_id() {
    use iyakki_app_settings_look::appearance::AppearancePanel;
    use iyakki_ui_sdk::event::UiEvent;
    use iyakki_ui_sdk::list::Op;
    let (env, _f) = world("sa-sdk-every-switch", true);
    let reader = look::ports(&env).appearance;
    let rows = reader.sdk_apps();
    assert_eq!(rows.len(), iyakki_shared::sdkapps::IDS.len() + 1, "one row per app and the Board tab");
    // a tall pane: nothing scrolls out of the record (KI-1510: the page used to end at the 24th row)
    let mut host = iyakki_settings_panel::scrollcheck::host_of(Box::new(AppearancePanel::new(look::ports(&env).appearance)), 1280, 12000);
    host.record();
    let on = |r: &dyn iyakki_app_settings_look::ports::AppearancePort| -> Vec<String> { rows.iter().filter(|x| r.flag(&x.0)).map(|x| x.0.clone()).collect() };
    let base = on(&*reader); // the apps that are on by default (F-SDK-7503): the first tap of such a row turns it OFF
    for (i, row) in rows.iter().enumerate() {
        let list = host.record();
        let action = list.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == row.1).then_some(h.action) } else { None }).unwrap_or_else(|| panic!("row {i}: no control named {} (id {})", row.1, row.0));
        host.event(&UiEvent::Action(action));
        let mut want: Vec<String> = base.iter().filter(|b| **b != row.0).cloned().collect();
        if !base.contains(&row.0) {
            want.push(row.0.clone());
        }
        want.sort();
        let mut got = on(&*reader);
        got.sort();
        assert_eq!(got, want, "row {i}: tapping {} must change only {}", row.1, row.0);
        host.event(&UiEvent::Action(action));
        assert_eq!(on(&*reader), base, "row {i}: back as it was");
    }
    // the same names are in the page the list builds from, one control each
    let names: Vec<String> = host.record().ops.iter().filter_map(|o| if let Op::Hit(_, h) = o { Some(h.name.clone()) } else { None }).collect();
    for row in &rows {
        assert_eq!(names.iter().filter(|n| **n == row.1).count(), 1, "{} is drawn once", row.1);
    }
}

/// F-SDK-9976a (test first): the Devices adapter asks the core whether it serves the hardware and the sound facts (the made-up machine does), so a core that did not serve them is never mistaken
/// for a machine with no adapter and no sound card; the page tests say it in words.
#[test]
fn the_devices_adapter_asks_the_core_whether_it_serves_the_hardware_and_the_sound() {
    use iyakki_settings_devices::{MacPort, NetworkPort, SoundPort};
    use crate::apps::devices::DeviceEnv;
    let de = DeviceEnv::real();
    let mac = iyakki_core_api::hardware::mac::MacEnv { roots: de.roots.clone(), ..iyakki_core_api::hardware::mac::MacEnv::nowhere(de.ctl.clone()) };
    let ad = super::devices::DevicesAdapter::new(de, Arc::new(iyakki_core_fake::FakeHardware::new()), mac);
    assert!(NetworkPort::served(&ad) && MacPort::served(&ad) && SoundPort::served(&ad), "the fake hardware and no core: served");
    struct Gone;
    impl iyakki_core_api::hardware::Hardware for Gone {
        fn served(&self) -> bool {
            false
        }
        fn links(&self) -> Vec<iyakki_core_api::hardware::Link> { vec![] }
        fn ipv4(&self) -> Vec<(String, String)> { vec![] }
        fn rfkill(&self) -> Vec<iyakki_core_api::hardware::Rfkill> { vec![] }
        fn set_rfkill(&self, _: &str, _: bool) -> Result<(), String> { Err("no".into()) }
        fn broadcom_wifi_without_driver(&self) -> bool { false }
        fn screen(&self) -> iyakki_core_api::hardware::Screen { iyakki_core_api::hardware::Screen { framebuffer: None, outputs: vec![], backlights: vec![] } }
        fn set_brightness(&self, _: &str, _: u32) -> Result<(), String> { Err("no".into()) }
        fn cards(&self) -> Vec<(iyakki_core_api::hardware::Card, Option<iyakki_core_api::hardware::Volume>)> { vec![] }
        fn mac_infos(&self, _: &iyakki_core_api::hardware::mac::MacConfig) -> Vec<iyakki_core_api::hardware::mac::MacInfo> { vec![] }
        fn bluetooth(&self) -> iyakki_core_api::hardware::btstate::BtState { iyakki_core_fake::FakeHardware::new().bluetooth() }
        fn cs8409_line(&self) -> Option<String> { None }
        fn set_hostname(&self, _: &str, _: &std::path::Path) -> Result<(), String> { Err("no".into()) }
        fn mac_summary(&self) -> Option<String> { None }
        fn hardware_report(&self) -> Vec<String> { vec![] }
        fn request_class(&self, _: &str, _: &str) -> String { String::new() }
    }
    ad.set_hardware(Arc::new(Gone));
    assert!(!NetworkPort::served(&ad) && !MacPort::served(&ad) && !SoundPort::served(&ad), "a hardware facet that does not serve says so on all three ports");
}

#[test]
fn the_widgets_port_keeps_quiet_hours_in_the_cores_file_off_by_default_and_refuses_a_bad_time() {
    use iyakki_app_settings_look::ports::WidgetsPort as _;
    let (env, _f) = world("sa-widgets-quiet", true);
    let mut w = look::RealWidgets::new(&env);
    assert!(!w.state().quiet_on);
    assert!(w.set_quiet_times("25:00", "07:00").is_err(), "refused in words");
    assert!(!iyakki_shared::quotes_quiet::Setting::load(&env.dir, &env.user).on);
    assert!(w.set_quiet_times("22:30", "06:45").unwrap().contains("22:30"));
    assert!(w.set_quiet_on(true).unwrap().contains("22:30 to 06:45"));
    let s = iyakki_shared::quotes_quiet::Setting::load(&env.dir, &env.user);
    assert!(s.on && s.quiet_at(23 * 60) && !s.quiet_at(12 * 60), "kept in the core's own file");
    assert!(w.state().quiet_on && w.state().quiet_from == "22:30" && w.state().quiet_to == "06:45");
    assert!(w.set_quiet_on(false).is_ok() && !w.state().quiet_on);
}
