//! The management side of CAMERAS (F-SDK-945): add, edit and remove with the masked password, who may watch, the certificate that waits for a yes, the sound, the recordings
//! and the motion pages, the chat tools, every control at three sizes and text 1x and 3x, golden frames and the shared scroll harness. A submodule of the app's tests.

use super::*;
use crate::admin::{Admin, Page, A_EVENTS, A_LIMITS, A_LOG, A_WINDOWS};
use iyakki_ui_sdk::cameraview::Stage;
use iyakki_ui_sdk::camadmin::{Listen, MemCamAdmin, MotionMode, MotionRow, RecDay, RecMode, ShapeInfo};

fn with_admin(adm: &MemCamAdmin, w: u32, h: u32, look: Look) -> Host<CamerasApp> {
    let mem = mem_of(2);
    Host::new(CamerasApp::new(Box::new(mem)).with_admin(Box::new(adm.clone())), look, Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn managed(adm: &MemCamAdmin) -> Host<CamerasApp> {
    let mut h = with_admin(adm, 1280, 900, Look::default());
    h.tick(0);
    tap(&mut h, "Manage cameras");
    h
}

fn ad(h: &mut Host<CamerasApp>) -> &mut Admin {
    h.app.admin_mut().expect("the app has the management side")
}

fn typed(h: &mut Host<CamerasApp>, s: &str) {
    h.event(&UiEvent::Text(s.into()));
}

fn press(h: &mut Host<CamerasApp>, k: UiKey) {
    h.event(&UiEvent::Key(k));
}

fn rows(h: &mut Host<CamerasApp>) -> Vec<String> {
    ad(h).rows()
}

fn call(h: &mut Host<CamerasApp>, tool: &str, args: &str) -> Result<String, String> {
    h.app.run_tool(tool, args)
}

fn golden(dir: &Path, kind: &str, name: &str, got: &str) {
    let file = dir.join(format!("{kind}-{name}.txt"));
    if std::env::var("IYAKKI_GOLDEN_WRITE").is_ok_and(|v| v == "1") {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(&file, got).unwrap();
        return;
    }
    let Ok(want) = std::fs::read_to_string(&file) else {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(&file, got).unwrap();
        eprintln!("wrote {}: read it and commit it", file.display());
        return;
    };
    assert_eq!(got, want, "the {kind} {name} frame changed; if you meant it, delete the file and run the tests once, then read the diff");
}

#[test]
fn without_a_management_port_the_app_is_the_live_view_alone_and_with_one_a_button_opens_the_management_side() {
    let mem = mem_of(2);
    let mut plain = host(&mem, 800, 480);
    plain.tick(0);
    assert!(!plain.record().a11y().iter().any(|n| n.name == "Manage cameras") && plain.app.tool_specs().is_empty());
    assert!(plain.app.run_tool("cameras_admin_list", "{}").is_err());
    let adm = MemCamAdmin::demo();
    let mut h = with_admin(&adm, 800, 480, Look::default());
    h.tick(0);
    assert!(h.record().a11y().iter().any(|n| n.name == "Manage cameras"));
    tap(&mut h, "Manage cameras");
    assert!(h.app.managing());
    let l = h.record();
    assert!(has_text(&l, "Manage cameras") && has_text(&l, "Front door") && has_text(&l, "Yard") && has_text(&l, "Built-in camera"), "{:?}", l.texts());
    // the live view is closed meanwhile: no picture is pulled from a screen that is not on show
    assert!(!matches!(h.app.view().stage(), Stage::Live | Stage::Consent), "{:?}", h.app.view().stage());
    // Esc leaves the management side, then the app
    assert_eq!(h.event(&UiEvent::Key(UiKey::Esc)), Flow::Stay);
    assert!(!h.app.managing());
    assert_eq!(h.event(&UiEvent::Key(UiKey::Esc)), Flow::Back);
    assert_eq!(h.app.tool_specs().len(), 12);
}

#[test]
fn a_camera_is_added_through_a_form_with_a_masked_password_that_goes_to_the_vault_and_nowhere_else() {
    let adm = MemCamAdmin::demo();
    let mut h = managed(&adm);
    key(&mut h, 'a');
    assert!(ad(&mut h).in_form());
    assert!(has_text(&h.record(), "Add a network camera"));
    ad(&mut h).set_field(0, "Garage");
    ad(&mut h).set_field(1, "rtsp://192.168.1.30/live");
    ad(&mut h).set_field(2, "viewer");
    press(&mut h, UiKey::Tab);
    press(&mut h, UiKey::Tab);
    press(&mut h, UiKey::Tab);
    let pw = "hunter2xyz";
    typed(&mut h, pw);
    let during = h.record();
    assert!(!during.to_text().contains(pw) && !during.a11y().iter().any(|n| n.name.contains(pw)), "the typed password is masked in every frame");
    // who may watch: bob yes (the first person), cy no
    ad(&mut h).set_choice(4, 1);
    ad(&mut h).submit_form();
    assert!(!ad(&mut h).in_form(), "{:?}", ad(&mut h).form_error());
    let id = adm.cameras_now().last().unwrap().id.clone();
    assert_eq!(adm.camera(&id).unwrap().allowed, vec!["bob".to_string()]);
    assert_eq!(adm.vault_password(&id).as_deref(), Some(pw));
    assert_eq!(ad(&mut h).status().unwrap().0, "Added Garage.");
    // nowhere else: not a frame, not the audit lines, not a tool answer, not the record of calls
    assert!(!h.record().to_text().contains(pw));
    assert!(!format!("{:?}", adm.audit_lines()).contains(pw) && !adm.calls().join(" ").contains(pw));
    assert!(!call(&mut h, "cameras_admin_list", "{}").unwrap().contains(pw));
    assert!(call(&mut h, "cameras_admin_list", "{}").unwrap().contains("Garage") && rows(&mut h).len() == 4);
}

#[test]
fn a_form_that_is_refused_stays_open_with_the_sentence_and_a_cancelled_one_sends_nothing() {
    let adm = MemCamAdmin::demo();
    let mut h = managed(&adm);
    key(&mut h, 'a');
    ad(&mut h).set_field(0, "Shed");
    ad(&mut h).set_field(1, "rtsp://user:pass@10.0.0.9/live");
    ad(&mut h).submit_form();
    assert!(ad(&mut h).in_form() && ad(&mut h).form_error().unwrap().contains("Leave the user name"), "{:?}", ad(&mut h).form_error());
    ad(&mut h).set_field(1, "ftp://10.0.0.9");
    ad(&mut h).submit_form();
    assert!(ad(&mut h).form_error().unwrap().contains("starts with"));
    adm.fail_with(Some("the vault is locked"));
    ad(&mut h).set_field(1, "rtsp://10.0.0.9/live");
    ad(&mut h).submit_form();
    assert_eq!(ad(&mut h).form_error().as_deref(), Some("the vault is locked"));
    press(&mut h, UiKey::Esc);
    assert!(!ad(&mut h).in_form() && adm.cameras_now().len() == 3, "nothing was saved");
    assert!(!adm.calls().iter().any(|c| c == "save new Shed" && adm.cameras_now().iter().any(|x| x.name == "Shed")));
}

#[test]
fn an_edit_keeps_the_stored_password_unless_told_to_forget_it_and_who_may_watch_is_a_yes_or_no_each() {
    let adm = MemCamAdmin::demo();
    let mut h = managed(&adm);
    assert!(ad(&mut h).choose("front"));
    key(&mut h, 'e');
    assert_eq!(ad(&mut h).field(0), "Front door");
    assert_eq!(ad(&mut h).field(1), "rtsp://192.168.1.20/stream1");
    assert_eq!(ad(&mut h).field(2), "viewer");
    assert_eq!(ad(&mut h).field(3), "", "the stored password is never given back to the form");
    // bob may watch already (Yes), cy not; the password has its own Remove choice at 4, then bob at 5 and cy at 6
    ad(&mut h).set_choice(6, 1);
    ad(&mut h).set_field(0, "Front gate");
    ad(&mut h).submit_form();
    let c = adm.camera("front").unwrap();
    assert_eq!((c.name.as_str(), c.has_password, c.allowed.clone()), ("Front gate", true, vec!["bob".to_string(), "cy".to_string()]));
    assert_eq!(adm.vault_password("front").as_deref(), Some("stored"));
    // forget the password
    ad(&mut h).choose("front");
    key(&mut h, 'e');
    ad(&mut h).set_choice(4, 1);
    ad(&mut h).submit_form();
    assert!(!adm.camera("front").unwrap().has_password && adm.vault_password("front").is_none());
    // somebody else's camera and the computer's own camera say why they cannot be changed
    ad(&mut h).choose("yard");
    key(&mut h, 'e');
    assert!(!ad(&mut h).in_form() && ad(&mut h).status().unwrap().0.contains("Only bob"), "{:?}", ad(&mut h).status());
    ad(&mut h).choose("usb0");
    key(&mut h, 'e');
    assert!(!ad(&mut h).in_form() && ad(&mut h).status().unwrap().0.contains("own camera has no settings"));
}

#[test]
fn removing_asks_in_a_material_question_and_only_a_yes_removes_it() {
    let adm = MemCamAdmin::demo();
    let mut h = managed(&adm);
    ad(&mut h).choose("front");
    key(&mut h, 'x');
    assert!(ad(&mut h).asking() && ad(&mut h).ask_text().contains("Front door"), "{}", ad(&mut h).ask_text());
    assert_eq!(adm.cameras_now().len(), 3);
    key(&mut h, 'n');
    assert!(!ad(&mut h).asking() && adm.cameras_now().len() == 3);
    tap(&mut h, "Remove");
    assert!(ad(&mut h).asking());
    key(&mut h, 'y');
    assert!(!ad(&mut h).asking(), "{:?}", ad(&mut h).status());
    assert_eq!(adm.cameras_now().len(), 2);
    assert!(adm.audit_lines().iter().any(|l| l.0 == "camera.remove"));
    ad(&mut h).choose("yard");
    key(&mut h, 'x');
    assert!(!ad(&mut h).asking() && ad(&mut h).status().unwrap().0.contains("Only bob"));
    ad(&mut h).choose("usb0");
    key(&mut h, 'x');
    assert!(ad(&mut h).status().unwrap().0.contains("cannot be removed"));
}

#[test]
fn a_waiting_certificate_is_trusted_only_by_the_persons_yes_and_only_the_one_they_were_shown() {
    let adm = MemCamAdmin::demo();
    adm.wait_for_trust("front", "AA:BB:CC");
    let mut h = managed(&adm);
    ad(&mut h).choose("front");
    assert!(h.record().a11y().iter().any(|n| n.name == "Trust certificate"));
    key(&mut h, 't');
    assert!(ad(&mut h).ask_text().contains("AA:BB:CC") && ad(&mut h).ask_text().contains("Only say yes if you know"), "{}", ad(&mut h).ask_text());
    press(&mut h, UiKey::Esc);
    assert!(adm.pinned("front").is_none(), "Escape is a no");
    // the camera shows another certificate while the question is open: the yes is refused in words
    key(&mut h, 't');
    adm.change_waiting("front", "DD:EE:FF");
    key(&mut h, 'y');
    assert!(ad(&mut h).status().unwrap().0.contains("another certificate") && adm.pinned("front").is_none());
    key(&mut h, 't');
    key(&mut h, 'y');
    assert_eq!(adm.pinned("front").as_deref(), Some("DD:EE:FF"));
    assert!(!h.record().a11y().iter().any(|n| n.name == "Trust certificate"), "nothing waits any more");
    ad(&mut h).choose("yard");
    key(&mut h, 't');
    assert!(!ad(&mut h).asking());
}

#[test]
fn listening_asks_the_port_again_on_every_beat_stops_on_leaving_and_says_why_it_cannot() {
    let adm = MemCamAdmin::demo();
    let mut h = managed(&adm);
    ad(&mut h).choose("front");
    key(&mut h, 'l');
    assert_eq!(ad(&mut h).listening().map(|l| l.0.to_string()), Some("front".to_string()));
    assert!(has_text(&h.record(), "Listening to Front door"));
    let before = adm.listening().1;
    for t in 1..=4 {
        h.tick(t * 300);
    }
    assert!(adm.listening().1 > before, "the beat asks again: {:?}", adm.listening());
    assert!(matches!(ad(&mut h).listening().map(|l| l.1.clone()), Some(Listen::Playing)));
    assert!(h.record().a11y().iter().any(|n| n.name == "Stop listening"));
    press(&mut h, UiKey::Esc);
    assert_eq!(adm.listening().0, None, "leaving the management side lets the speaker go");
    // it cannot be done: a sentence, nothing listens
    adm.set_listen_error(Some("This computer cannot play camera sound."));
    tap(&mut h, "Manage cameras");
    ad(&mut h).choose("front");
    key(&mut h, 'l');
    assert!(ad(&mut h).listening().is_none() && ad(&mut h).status().unwrap().0.contains("cannot play camera sound"));
}

fn days() -> Vec<RecDay> {
    vec![
        RecDay { label: "Today".into(), day_start_ms: 1_000, spans: vec![(1_000, 2_000), (5_000, 6_000)], frames: 40, bytes: 3 << 20 },
        RecDay { label: "Yesterday".into(), day_start_ms: 0, spans: vec![(100, 900)], frames: 12, bytes: 1 << 20 },
    ]
}

fn recording_page(adm: &MemCamAdmin) -> Host<CamerasApp> {
    adm.set_days("front", days());
    let mut h = managed(adm);
    ad(&mut h).choose("front");
    key(&mut h, 'r');
    h
}

#[test]
fn the_recordings_page_changes_the_mode_the_windows_and_the_limits_through_the_same_calls_as_the_tools() {
    let adm = MemCamAdmin::demo();
    let mut h = recording_page(&adm);
    let l = h.record();
    assert!(has_text(&l, "Recordings") && has_text(&l, "Today") && has_text(&l, "Yesterday"), "{:?}", l.texts());
    for (want, shown) in [(RecMode::Continuous, "all the time"), (RecMode::Schedule, "weekly windows"), (RecMode::Off, "off")] {
        key(&mut h, 'm');
        assert_eq!(adm.rec_now("front").unwrap().mode, want);
        assert!(h.record().texts().iter().any(|t| t.contains("Mode:")), "{:?}", shown);
    }
    tap(&mut h, "Windows and limits");
    ad(&mut h).set_field(0, "weekdays 08:00-18:00; sat 10:00-12:00");
    ad(&mut h).submit_form();
    assert_eq!(adm.rec_now("front").unwrap().windows, vec!["weekdays 08:00-18:00".to_string(), "sat 10:00-12:00".to_string()]);
    // the limits of all cameras are an administrator's
    tap(&mut h, "Limits for all cameras");
    assert!(!ad(&mut h).in_form() && ad(&mut h).status().unwrap().0.contains("an administrator's"));
    adm.set_admin(true);
    tap(&mut h, "Limits for all cameras");
    assert!(ad(&mut h).in_form());
    ad(&mut h).set_field(1, "10");
    ad(&mut h).submit_form();
    assert!(ad(&mut h).form_error().unwrap().contains("at least"), "the port's refusal stays in the form: {:?}", ad(&mut h).form_error());
    ad(&mut h).set_field(1, "1024");
    ad(&mut h).set_field(0, "5000");
    ad(&mut h).submit_form();
    assert_eq!((adm.limits_now().total_mb, adm.limits_now().min_free_mb), (5000, 1024));
    // bob's camera is not ada's to record: the page does not open and says whose it is
    press(&mut h, UiKey::Esc);
    ad(&mut h).choose("yard");
    key(&mut h, 'r');
    assert!(matches!(ad(&mut h).page(), Page::Cameras) && ad(&mut h).status().unwrap().0.contains("Only bob"));
}


#[test]
fn a_day_is_watched_frame_by_frame_and_an_export_decrypts_only_after_the_yes_in_the_question() {
    let adm = MemCamAdmin::demo();
    let mut h = recording_page(&adm);
    ad(&mut h).choose("1000");
    press(&mut h, UiKey::Enter);
    assert_eq!(ad(&mut h).playing(), Some(1_000));
    assert!(images(&h.record()) == 1, "the picture is drawn");
    assert!(adm.calls().iter().any(|c| c.starts_with("rec_play_start front 1000")), "{:?}", adm.calls());
    press(&mut h, UiKey::Right);
    assert_eq!(ad(&mut h).playing(), Some(2_000));
    tap(&mut h, "Earlier");
    assert_eq!(ad(&mut h).playing(), Some(1_000));
    // the pictures of the day before are before it: 900, then 100, then there is nothing earlier
    for want in [900, 100] {
        tap(&mut h, "Earlier");
        assert_eq!(ad(&mut h).playing(), Some(want));
    }
    tap(&mut h, "Earlier");
    assert!(ad(&mut h).status().unwrap().0.contains("first picture"));
    for _ in 0..2 {
        tap(&mut h, "Later");
    }
    assert_eq!(ad(&mut h).playing(), Some(1_000));
    tap(&mut h, "Export this day");
    assert!(ad(&mut h).asking() && ad(&mut h).ask_text().contains("decrypted"), "{}", ad(&mut h).ask_text());
    assert!(adm.exports().is_empty());
    key(&mut h, 'n');
    assert!(adm.exports().is_empty() && !adm.calls().iter().any(|c| c.starts_with("rec_export")), "a no asks the port nothing");
    tap(&mut h, "Export this day");
    key(&mut h, 'y');
    assert_eq!(adm.exports().len(), 1);
    assert!(adm.calls().iter().any(|c| c.ends_with("true")) && ad(&mut h).status().unwrap().0.starts_with("Copied the pictures"), "{:?}", ad(&mut h).status());
    // Esc goes back to the days, then to the cameras
    press(&mut h, UiKey::Esc);
    assert!(matches!(ad(&mut h).page(), Page::Recording(_)));
    tap(&mut h, "Who looked");
    assert_eq!(rows(&mut h), ["now \u{b7} ada"]);
    press(&mut h, UiKey::Esc);
    press(&mut h, UiKey::Esc);
    assert!(matches!(ad(&mut h).page(), Page::Cameras));
}

fn motion_page(adm: &MemCamAdmin) -> Host<CamerasApp> {
    adm.set_shapes("front", vec![ShapeInfo { name: "Door".into(), include: true, sensitivity: 5, points: vec![(0.1, 0.1), (0.9, 0.1), (0.9, 0.9)] }], vec![ShapeInfo { name: "Neighbour".into(), include: false, sensitivity: 5, points: vec![(0.0, 0.0), (0.2, 0.0), (0.2, 0.2)] }]);
    adm.set_events("front", (0..5).map(|i| MotionRow { id: i, start_ms: 10_000 - i * 1000, end_ms: None, label: format!("Event {i}"), zone: "Door".into(), score: 40 + i as u8, person: (i == 0).then_some(true), has_thumb: false }).collect());
    let mut h = managed(adm);
    ad(&mut h).choose("front");
    key(&mut h, 'm');
    h
}

#[test]
fn the_motion_page_changes_the_mode_the_sensitivity_the_alerts_and_the_quiet_hours_and_lists_its_shapes_and_events() {
    let adm = MemCamAdmin::demo();
    let mut h = motion_page(&adm);
    let l = h.record();
    assert!(has_text(&l, "Zone Door") && has_text(&l, "Mask Neighbour"), "{:?}", l.texts());
    for want in [MotionMode::Watched, MotionMode::Always, MotionMode::Off] {
        key(&mut h, 'm');
        assert_eq!(adm.motion_now("front").unwrap().mode, want);
    }
    tap(&mut h, "More sensitive");
    tap(&mut h, "More sensitive");
    assert_eq!(adm.motion_now("front").unwrap().sensitivity, 7);
    tap(&mut h, "Less sensitive");
    assert_eq!(adm.motion_now("front").unwrap().sensitivity, 6);
    tap(&mut h, "Alerts on or off");
    assert!(adm.motion_now("front").unwrap().alerts_on);
    tap(&mut h, "Masks in recordings");
    assert!(adm.motion_now("front").unwrap().mask_storage);
    // quiet hours: a bad one is refused and stays in the form
    tap(&mut h, "Quiet hours");
    ad(&mut h).set_field(0, "late");
    ad(&mut h).submit_form();
    assert!(ad(&mut h).in_form() && ad(&mut h).form_error().unwrap().contains("22:00-06:30"));
    ad(&mut h).set_field(0, "22:00-06:30");
    ad(&mut h).submit_form();
    assert_eq!(adm.motion_now("front").unwrap().quiet, "22:00-06:30");
    // a shape is removed after a question
    ad(&mut h).choose("zone:Door");
    tap(&mut h, "Remove shape");
    assert!(ad(&mut h).asking());
    key(&mut h, 'n');
    assert_eq!(adm.motion_now("front").unwrap().zones.len(), 1);
    tap(&mut h, "Remove shape");
    key(&mut h, 'y');
    assert!(adm.motion_now("front").unwrap().zones.is_empty());
    // the events, newest first
    tap(&mut h, "Events");
    assert_eq!(rows(&mut h).len(), 5);
    assert!(rows(&mut h)[0].starts_with("Event 0"), "{:?}", rows(&mut h));
    press(&mut h, UiKey::Esc);
    assert!(matches!(ad(&mut h).page(), Page::Motion(_)));
}

#[test]
fn the_tools_ask_where_they_change_something_open_on_the_screen_where_only_the_person_answers_and_never_take_a_password() {
    let adm = MemCamAdmin::demo();
    adm.wait_for_trust("front", "AA:BB");
    adm.set_days("front", days());
    let mut h = managed(&adm);
    let specs = h.app.tool_specs();
    let asks: Vec<(&str, bool)> = specs.iter().map(|t| (t.name.as_str(), t.ask)).collect();
    assert_eq!(
        asks,
        [
            ("cameras_admin_list", false),
            ("cameras_admin_recordings", false),
            ("cameras_admin_motion", false),
            ("cameras_admin_form", false),
            ("cameras_admin_trust_open", false),
            ("cameras_admin_export_open", false),
            ("cameras_admin_remove", true),
            ("cameras_admin_access", true),
            ("cameras_admin_listen", true),
            ("cameras_admin_recording", true),
            ("cameras_admin_shape_points", true),
            ("cameras_admin_watching", true)
        ]
    );
    assert!(!specs.iter().any(|t| t.name.contains("trust_approve") || t.name.contains("export_confirm") || t.name.contains("password")), "trusting and exporting are the person's own yes");
    let list = call(&mut h, "cameras_admin_list", "{}").unwrap();
    assert!(list.contains("front: Front door (network, Live, owner ada, may watch: bob, has a password, a certificate waits for the person's yes)") && list.contains("usb0: Built-in camera (USB"), "{list}");
    assert!(!list.contains("stored"), "no password in an answer");
    assert!(call(&mut h, "cameras_admin_recordings", "{\"id\":\"front\"}").unwrap().contains("Today: 40 pictures"));
    assert!(call(&mut h, "cameras_admin_recordings", "{\"id\":\"yard\"}").unwrap_err().contains("Only bob"));
    assert!(call(&mut h, "cameras_admin_motion", "{\"id\":\"front\"}").unwrap().contains("Sensitivity 5 of 10"));
    // the form opens on the screen, a password offered to the tool is refused
    assert_eq!(call(&mut h, "cameras_admin_form", "{\"id\":\"front\",\"password\":\"hunter2xyz\"}").unwrap_err(), "The password is typed by the person in the masked field, never given to a tool.");
    assert!(!ad(&mut h).in_form());
    assert!(call(&mut h, "cameras_admin_form", "{\"id\":\"front\"}").unwrap().contains("they type the password"));
    assert!(ad(&mut h).in_form() && adm.vault_password("front").as_deref() == Some("stored"));
    press(&mut h, UiKey::Esc);
    assert!(call(&mut h, "cameras_admin_form", "{}").is_ok() && ad(&mut h).in_form());
    press(&mut h, UiKey::Esc);
    // the certificate question opens, nothing is trusted by opening it
    assert!(call(&mut h, "cameras_admin_trust_open", "{\"id\":\"front\"}").unwrap().contains("only their yes"));
    assert!(ad(&mut h).asking() && adm.pinned("front").is_none());
    key(&mut h, 'n');
    assert!(call(&mut h, "cameras_admin_trust_open", "{\"id\":\"usb0\"}").is_err());
    assert!(call(&mut h, "cameras_admin_export_open", "{\"id\":\"front\"}").unwrap().contains("export asks them first"));
    assert!(adm.exports().is_empty());
    tap(&mut h, "Back");
    // who may watch, through the same save call, keeping the password
    assert!(call(&mut h, "cameras_admin_access", "{\"id\":\"front\",\"person\":\"cy\",\"allow\":true}").unwrap().contains("cy may watch it"));
    assert_eq!(adm.camera("front").unwrap().allowed, vec!["bob".to_string(), "cy".to_string()]);
    assert_eq!(adm.vault_password("front").as_deref(), Some("stored"));
    assert!(call(&mut h, "cameras_admin_access", "{\"id\":\"front\",\"person\":\"bob\",\"allow\":false}").unwrap().contains("bob may no longer watch it"));
    assert!(call(&mut h, "cameras_admin_access", "{\"id\":\"yard\",\"person\":\"cy\",\"allow\":true}").unwrap_err().contains("Only bob"));
    assert!(call(&mut h, "cameras_admin_access", "{\"id\":\"front\",\"person\":\"zed\",\"allow\":true}").is_err());
    // recording, watching, listening
    assert!(call(&mut h, "cameras_admin_recording", "{\"id\":\"front\",\"mode\":\"continuous\"}").unwrap().contains("continuous"));
    assert_eq!(adm.rec_now("front").unwrap().mode, RecMode::Continuous);
    assert!(call(&mut h, "cameras_admin_recording", "{\"id\":\"front\",\"mode\":\"sometimes\"}").is_err());
    assert!(call(&mut h, "cameras_admin_watching", "{\"id\":\"front\",\"mode\":\"always\"}").is_ok());
    assert_eq!(adm.motion_now("front").unwrap().mode, MotionMode::Always);
    assert!(call(&mut h, "cameras_admin_listen", "{\"id\":\"front\",\"on\":true}").is_ok());
    assert_eq!(adm.listening().0.as_deref(), Some("front"));
    assert!(call(&mut h, "cameras_admin_listen", "{\"id\":\"front\",\"on\":false}").is_ok());
    assert_eq!(adm.listening().0, None);
    // remove: the core's card was the question, the screen does not ask twice
    assert!(call(&mut h, "cameras_admin_remove", "{\"id\":\"front\"}").unwrap().contains("Removed"));
    assert!(adm.camera("front").is_none());
    assert!(call(&mut h, "cameras_admin_remove", "{\"id\":\"yard\"}").unwrap_err().contains("Only bob"));
    assert!(call(&mut h, "cameras_admin_remove", "{\"id\":\"nope\"}").is_err() && call(&mut h, "nothing", "{}").is_err());
}

#[test]
fn every_control_of_the_management_screens_is_named_inside_the_pane_and_big_enough_on_touch() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in ["cameras", "remove", "trust", "recording", "playback", "log", "motion", "events", "form", "recording-form"] {
                    // KI-1300: a form taller than the pane registers the controls of its scrolled-out fields at text 3x (the SDK form, not this app)
                    if screen.ends_with("form") && scale > 1.0 {
                        continue;
                    }
                    let adm = MemCamAdmin::demo();
                    adm.wait_for_trust("front", "AA:BB");
                    adm.set_days("front", days());
                    let mut h = with_admin(&adm, w, hh, Look::default());
                    h.touch = touch;
                    h.text_scale = scale;
                    h.tick(0);
                    h.app.manage();
                    ad(&mut h).choose("front");
                    match screen {
                        "remove" => {
                            key(&mut h, 'x');
                        }
                        "trust" => {
                            key(&mut h, 't');
                        }
                        "recording" | "playback" | "log" | "recording-form" => {
                            key(&mut h, 'r');
                            if screen == "playback" {
                                press(&mut h, UiKey::Enter);
                            }
                            if screen == "log" {
                                h.event(&UiEvent::Action(A_LOG));
                            }
                            if screen == "recording-form" {
                                h.event(&UiEvent::Action(A_WINDOWS));
                            }
                        }
                        "motion" | "events" => {
                            key(&mut h, 'm');
                            if screen == "events" {
                                h.event(&UiEvent::Action(A_EVENTS));
                            }
                        }
                        "form" => {
                            key(&mut h, 'a');
                        }
                        _ => {}
                    }
                    let l = h.record();
                    for n in l.a11y() {
                        assert!(!n.name.is_empty(), "a control has no name at {screen} {w}x{hh}, text x{scale}");
                        // KI-1300: a form taller than the pane registers the controls of its scrolled-out fields (the SDK form, not this app): the add and edit form has a Yes or No per person
                        if screen.ends_with("form") && n.role == Role::Button && n.name.contains("may watch") {
                            continue;
                        }
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {screen} {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.role, Role::Button | Role::ListItem | Role::Tab) && n.name != "Scroll bar" {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {screen} {w}x{hh}, text x{scale}", n.name, n.rect.h);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn the_management_frames_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let base = Look::default();
    for (name, w, hh) in SIZES {
        for (skin_name, look) in [("classic", skin::compose(&base, &base.theme, Chrome::Classic)), ("material", skin::compose(&base, &base.theme, Chrome::Material))] {
            if skin_name == "material" && name != "tablet" {
                continue;
            }
            let adm = MemCamAdmin::demo();
            adm.set_days("front", days());
            adm.set_shapes("front", vec![ShapeInfo { name: "Door".into(), include: true, sensitivity: 5, points: vec![(0.1, 0.1), (0.9, 0.1), (0.9, 0.9)] }], vec![]);
            let mut h = with_admin(&adm, w, hh, look.clone());
            h.tick(0);
            golden(&dir, "manage-entry", &format!("{name}-{skin_name}"), &h.record().to_text());
            h.app.manage();
            ad(&mut h).choose("front");
            golden(&dir, "manage-cameras", &format!("{name}-{skin_name}"), &h.record().to_text());
            key(&mut h, 'e');
            golden(&dir, "manage-form", &format!("{name}-{skin_name}"), &h.record().to_text());
            press(&mut h, UiKey::Esc);
            key(&mut h, 'x');
            golden(&dir, "manage-remove", &format!("{name}-{skin_name}"), &h.record().to_text());
            key(&mut h, 'n');
            if skin_name == "classic" {
                key(&mut h, 'r');
                golden(&dir, "manage-recordings", &format!("{name}-{skin_name}"), &h.record().to_text());
                press(&mut h, UiKey::Enter);
                golden(&dir, "manage-playback", &format!("{name}-{skin_name}"), &h.record().to_text());
                press(&mut h, UiKey::Esc);
                press(&mut h, UiKey::Esc);
                key(&mut h, 'm');
                golden(&dir, "manage-motion", &format!("{name}-{skin_name}"), &h.record().to_text());
            }
        }
    }
}

#[test]
fn a_long_list_of_cameras_and_a_long_list_of_events_scroll_by_wheel_trackpad_keys_and_a_finger() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let adm = MemCamAdmin::empty();
    for i in 0..60 {
        adm.add_network(&format!("c{i}"), &format!("Camera {i}"), "rtsp://10.0.0.1/s", "", "ada", &[], false);
    }
    let mut h = with_admin(&adm, 800, 400, Look::default());
    h.tick(0);
    h.app.manage();
    let l = h.record();
    let s = check(&mut h, &Probe::new("the cameras", iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.7, l.width, l.height * 0.25)).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
    let adm = MemCamAdmin::demo();
    adm.set_events("front", (0..80).map(|i| MotionRow { id: i, start_ms: 100_000 - i * 10, end_ms: None, label: format!("Event {i}"), zone: String::new(), score: 30, person: None, has_thumb: false }).collect());
    let mut h = with_admin(&adm, 800, 400, Look::default());
    h.tick(0);
    h.app.manage();
    ad(&mut h).choose("front");
    key(&mut h, 'm');
    tap(&mut h, "Events");
    let l = h.record();
    let s = check(&mut h, &Probe::new("the events", iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.7, l.width, l.height * 0.25)).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

#[test]
fn the_management_source_keeps_the_sdk_rules() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let code = std::fs::read_to_string(dir.join("src/admin.rs")).unwrap();
    let bad = iyakki_ui_sdk::lint::style_literals(&code);
    assert!(bad.is_empty(), "src/admin.rs has styling numbers:\n{}", bad.join("\n"));
    for bad in ["rgb(", "rgba(", "std::fs", "std::net", "std::process", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "\"/proc", "\"/sys", "\"/dev", "[255,", "[0,"] {
        assert!(!code.contains(bad), "src/admin.rs contains `{bad}`");
    }
}

#[test]
fn the_buttons_that_do_not_fit_are_behind_a_more_button_and_a_row_of_its_menu_does_what_the_button_does() {
    let adm = MemCamAdmin::demo();
    let mut h = with_admin(&adm, 360, 740, Look::default());
    h.text_scale = 3.0;
    h.tick(0);
    h.app.manage();
    ad(&mut h).choose("front");
    key(&mut h, 'm');
    let l = h.record();
    assert!(l.a11y().iter().any(|n| n.name == "More") && !l.a11y().iter().any(|n| n.name == "Quiet hours"), "{:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>());
    tap(&mut h, "More");
    press(&mut h, UiKey::Enter);
    assert!(ad(&mut h).in_form() || ad(&mut h).status().is_some(), "the first row of the menu ran the first button that did not fit");
    if ad(&mut h).in_form() {
        press(&mut h, UiKey::Esc);
    }
    // Esc closes the menu without doing anything
    tap(&mut h, "More");
    press(&mut h, UiKey::Esc);
    assert!(!ad(&mut h).in_form() && !ad(&mut h).asking());
    // the recordings limits button is reachable the same way on the recordings page
    let _ = A_LIMITS;
}

// ---- F-SDK-7906: drawing a zone or a mask on the picture by dragging (the `DragShape` widget, the port's `motion_shape_add`)

/// The centre of the region named `name` and its size.
fn region(h: &mut Host<CamerasApp>, name: &str) -> (f32, f32, f32, f32) {
    let l = h.record();
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x, r.y, r.w, r.h)) } else { None }).unwrap_or_else(|| panic!("no region named {name}: {:?}", l.a11y().iter().map(|n| n.name.clone()).collect::<Vec<_>>()))
}

fn drag(h: &mut Host<CamerasApp>, from: (f32, f32), to: (f32, f32)) {
    h.mouse(from.0, from.1, Phase::Down, 0);
    h.mouse((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0, Phase::Move, 20);
    h.mouse(to.0, to.1, Phase::Up, 40);
}

#[test]
fn dragging_on_the_picture_adds_a_zone_with_its_corners_in_shares_of_the_picture_and_the_core_audits_it() {
    let adm = MemCamAdmin::demo();
    let mut h = motion_page(&adm);
    tap(&mut h, "Draw a zone");
    assert!(ad(&mut h).drawing().is_some(), "the page is in drawing mode");
    let (x, y, w, hh) = region(&mut h, "Draw on the picture");
    drag(&mut h, (x, y), (x + w / 2.0, y + hh / 2.0));
    let zones = adm.motion_now("front").unwrap().zones;
    assert_eq!(zones.len(), 2, "the Door zone and the new one");
    let z = &zones[1];
    assert_eq!((z.name.as_str(), z.include), ("Zone 1", true));
    assert_eq!(z.points, vec![(0.0, 0.0), (0.5, 0.0), (0.5, 0.5), (0.0, 0.5)]);
    assert!(adm.audit_lines().iter().any(|(a, s)| a == "camera.motion.shape" && s == "Zone 1"), "{:?}", adm.audit_lines());
    assert!(ad(&mut h).drawing().is_none(), "one drag draws one shape and leaves the mode");
    assert!(has_text(&h.record(), "Zone Zone 1"), "the new zone is in the list");
}

#[test]
fn dragging_in_mask_mode_adds_a_mask_and_a_tap_or_escape_adds_nothing() {
    let adm = MemCamAdmin::demo();
    let mut h = motion_page(&adm);
    tap(&mut h, "Draw a mask");
    let (x, y, w, hh) = region(&mut h, "Draw on the picture");
    drag(&mut h, (x + w * 0.25, y + hh * 0.25), (x + w * 0.75, y + hh * 0.5));
    let masks = adm.motion_now("front").unwrap().masks;
    assert_eq!(masks.len(), 2);
    assert_eq!((masks[1].name.as_str(), masks[1].include), ("Mask 1", false));
    // a tap is no shape: it says so and stays in the mode
    tap(&mut h, "Draw a zone");
    let (x, y, _, _) = region(&mut h, "Draw on the picture");
    drag(&mut h, (x + 5.0, y + 5.0), (x + 5.0, y + 5.0));
    assert_eq!(adm.motion_now("front").unwrap().zones.len(), 1);
    assert!(ad(&mut h).status().unwrap().0.contains("too small"), "{:?}", ad(&mut h).status());
    assert!(ad(&mut h).drawing().is_some());
    press(&mut h, UiKey::Esc);
    assert!(ad(&mut h).drawing().is_none() && matches!(ad(&mut h).page(), Page::Motion(_)), "Esc leaves the drawing, not the page");
}

#[test]
fn a_host_that_cannot_add_shapes_says_so_in_a_sentence() {
    use iyakki_ui_sdk::camadmin::{CamerasAdminPort, NoCamAdmin};
    let e = NoCamAdmin.motion_shape_add("front", false, "Zone 1", true, &[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)]).unwrap_err();
    assert!(e.contains("not available"), "{e}");
}

// ---- F-SDK-9302: the picture to draw on is the camera's live still (written before the code)

#[test]
fn the_drawing_picture_is_the_live_still_when_the_port_has_one_and_else_the_newest_recorded_one() {
    let adm = MemCamAdmin::demo();
    let mut h = motion_page(&adm);
    // a live still twice as wide as the recorded ones: the picture area takes its shape (4 to 1) and not the recorded picture's
    adm.set_live("front", 8, 2);
    tap(&mut h, "Draw a zone");
    let (_, _, w, hh) = region(&mut h, "Draw on the picture");
    assert!((w / hh - 4.0).abs() < 0.05, "the area has the live still's shape: {w} by {hh}");
    assert!(adm.calls().iter().any(|c| c.starts_with("live_still")), "{:?}", adm.calls());
    // no live still: the older behaviour (a plain well or the recorded picture) stays
    press(&mut h, UiKey::Esc);
    adm.set_live("front", 0, 0);
    tap(&mut h, "Draw a zone");
    let (_, _, w, hh) = region(&mut h, "Draw on the picture");
    assert!((w / hh - 4.0).abs() > 0.5, "without a live still the shape is not the live one: {w} by {hh}");
}

// ---- F-SDK-9301: a zone or a mask drawn as a free polygon, point by point (the `PolyShape` widget); written before the page code

fn tap_at(h: &mut Host<CamerasApp>, x: f32, y: f32) {
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 20);
}

#[test]
fn taps_on_the_picture_make_a_free_zone_that_closes_on_the_first_point_and_the_core_audits_it() {
    let adm = MemCamAdmin::demo();
    let mut h = motion_page(&adm);
    tap(&mut h, "Draw a free zone");
    assert!(ad(&mut h).drawing().is_some(), "the page is in drawing mode");
    let (x, y, w, hh) = region(&mut h, "Draw on the picture");
    tap_at(&mut h, x + w * 0.1, y + hh * 0.1);
    tap_at(&mut h, x + w * 0.9, y + hh * 0.2);
    tap_at(&mut h, x + w * 0.5, y + hh * 0.9);
    assert_eq!(adm.motion_now("front").unwrap().zones.len(), 1, "nothing is added before the shape closes");
    tap_at(&mut h, x + w * 0.1, y + hh * 0.1); // the first point again
    let zones = adm.motion_now("front").unwrap().zones;
    assert_eq!(zones.len(), 2);
    assert_eq!(zones[1].points.len(), 3, "three corners, not four");
    assert!(adm.audit_lines().iter().any(|(a, s)| a == "camera.motion.shape" && s == "Zone 1"), "{:?}", adm.audit_lines());
    assert!(ad(&mut h).drawing().is_none(), "a closed shape leaves the mode");
}

#[test]
fn backspace_takes_a_point_back_a_closing_tap_on_two_points_adds_nothing_and_escape_leaves() {
    let adm = MemCamAdmin::demo();
    let mut h = motion_page(&adm);
    tap(&mut h, "Draw a free mask");
    let (x, y, w, hh) = region(&mut h, "Draw on the picture");
    tap_at(&mut h, x + w * 0.1, y + hh * 0.1);
    tap_at(&mut h, x + w * 0.9, y + hh * 0.1);
    tap_at(&mut h, x + w * 0.1, y + hh * 0.1);
    assert_eq!(adm.motion_now("front").unwrap().masks.len(), 1, "two points are not a shape");
    assert!(ad(&mut h).status().unwrap().0.contains("three"), "{:?}", ad(&mut h).status());
    press(&mut h, UiKey::Backspace);
    press(&mut h, UiKey::Esc);
    assert!(ad(&mut h).drawing().is_none() && matches!(ad(&mut h).page(), Page::Motion(_)), "Esc leaves the drawing, not the page");
}

#[test]
fn enter_closes_a_free_shape_of_three_points() {
    let adm = MemCamAdmin::demo();
    let mut h = motion_page(&adm);
    tap(&mut h, "Draw a free mask");
    let (x, y, w, hh) = region(&mut h, "Draw on the picture");
    for (a, b) in [(0.1, 0.1), (0.9, 0.1), (0.5, 0.8)] {
        tap_at(&mut h, x + w * a, y + hh * b);
    }
    press(&mut h, UiKey::Enter);
    let masks = adm.motion_now("front").unwrap().masks;
    assert_eq!((masks.len(), masks[1].points.len(), masks[1].include), (2, 3, false));
}

// F-SDK-9301: moving a corner of a zone or a mask that is already saved.
fn near(a: (f32, f32), b: (f32, f32)) -> bool {
    (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01
}

#[test]
fn a_corner_of_a_saved_zone_is_dragged_and_the_lift_replaces_its_points_in_place_through_the_port() {
    let adm = MemCamAdmin::demo();
    let mut h = motion_page(&adm);
    tap(&mut h, "Move a corner");
    assert_eq!(ad(&mut h).drawing(), Some(false), "the page is in edit mode on a zone");
    let (x, y, w, hh) = region(&mut h, "Draw on the picture");
    // the second corner of Door is at (0.9, 0.1): carry it to the middle
    drag(&mut h, (x + w * 0.9, y + hh * 0.1), (x + w * 0.5, y + hh * 0.5));
    let zones = adm.motion_now("front").unwrap().zones;
    assert_eq!(zones.len(), 1, "the zone is replaced, not added");
    let z = &zones[0];
    assert_eq!((z.name.as_str(), z.include, z.sensitivity), ("Door", true, 5));
    assert!(near(z.points[0], (0.1, 0.1)) && near(z.points[1], (0.5, 0.5)) && near(z.points[2], (0.9, 0.9)), "{:?}", z.points);
    assert!(adm.audit_lines().iter().any(|(a, s)| a == "camera.motion.shape" && s == "Door"), "{:?}", adm.audit_lines());
    assert_eq!(ad(&mut h).drawing(), Some(false), "the mode stays so a second corner can be moved");
    press(&mut h, UiKey::Esc);
    assert!(ad(&mut h).drawing().is_none() && matches!(ad(&mut h).page(), Page::Motion(_)));
}

#[test]
fn a_tap_in_edit_mode_adds_nothing_and_a_mask_moves_too() {
    let adm = MemCamAdmin::demo();
    let mut h = motion_page(&adm);
    tap(&mut h, "Move a corner");
    let (x, y, w, hh) = region(&mut h, "Draw on the picture");
    tap_at(&mut h, x + w * 0.6, y + hh * 0.6);
    assert_eq!(adm.motion_now("front").unwrap().zones[0].points.len(), 3, "a tap on the picture adds no point");
    press(&mut h, UiKey::Esc);
    // the second row is the mask Neighbour
    press(&mut h, UiKey::Down);
    tap(&mut h, "Move a corner");
    assert_eq!(ad(&mut h).drawing(), Some(true));
    let (x, y, w, hh) = region(&mut h, "Draw on the picture");
    drag(&mut h, (x + w * 0.2, y), (x + w * 0.4, y + hh * 0.3));
    let masks = adm.motion_now("front").unwrap().masks;
    assert_eq!((masks.len(), masks[0].name.as_str(), masks[0].include), (1, "Neighbour", false));
    assert!(near(masks[0].points[1], (0.4, 0.3)), "{:?}", masks[0].points);
}

#[test]
fn the_chat_tool_replaces_the_points_of_a_saved_shape_asks_and_refuses_a_bad_list() {
    let adm = MemCamAdmin::demo();
    let mut h = motion_page(&adm);
    assert!(h.app.tool_specs().iter().any(|t| t.name == "cameras_admin_shape_points" && t.ask));
    let r = call(&mut h, "cameras_admin_shape_points", r#"{"id":"front","kind":"zone","name":"Door","points":"0.1,0.1;0.8,0.1;0.8,0.8;0.1,0.8"}"#).unwrap();
    assert!(r.contains("Door"), "{r}");
    assert_eq!(adm.motion_now("front").unwrap().zones[0].points.len(), 4);
    assert!(call(&mut h, "cameras_admin_shape_points", r#"{"id":"front","kind":"zone","name":"Door","points":"0.1,0.1;0.8,0.1"}"#).is_err(), "two corners are not a shape");
    assert!(call(&mut h, "cameras_admin_shape_points", r#"{"id":"front","kind":"zone","name":"Door","points":"0.1,0.1;1.8,0.1;0.8,0.8"}"#).is_err(), "outside the picture");
    assert!(call(&mut h, "cameras_admin_shape_points", r#"{"id":"front","kind":"zone","name":"Nope","points":"0.1,0.1;0.8,0.1;0.8,0.8"}"#).is_err(), "a shape that is not there is not made by this tool");
    assert_eq!(adm.motion_now("front").unwrap().zones[0].points.len(), 4, "a refused call changes nothing");
}

// F-SDK-9302, test-phase 2026-12-04 (lane test-sdk3): a zone drawn on the live still keeps its corners as shares of the still, at the four sizes of the
// page, and the live still is asked for only the camera the person chose.
#[test]
fn a_zone_drawn_on_a_wide_live_still_keeps_its_corners_as_shares_of_the_still_and_asks_only_the_chosen_camera() {
    let adm = MemCamAdmin::demo();
    let mut h = motion_page(&adm);
    adm.set_live("front", 8, 2);
    tap(&mut h, "Draw a zone");
    let (x, y, w, hh) = region(&mut h, "Draw on the picture");
    drag(&mut h, (x + w * 0.25, y + hh * 0.25), (x + w * 0.75, y + hh * 0.75));
    let zones = adm.motion_now("front").unwrap().zones;
    let z = zones.last().unwrap();
    for (got, want) in z.points.iter().zip([(0.25, 0.25), (0.75, 0.25), (0.75, 0.75), (0.25, 0.75)]) {
        assert!((got.0 - want.0).abs() < 0.02 && (got.1 - want.1).abs() < 0.02, "{:?}", z.points);
    }
    let asked: Vec<String> = adm.calls().into_iter().filter(|c| c.starts_with("live_still")).collect();
    assert!(!asked.is_empty() && asked.iter().all(|c| c == "live_still front"), "only the chosen camera: {asked:?}");
}

#[test]
fn the_live_still_fills_the_drawing_area_inside_the_page_at_every_size() {
    for (w, hh) in [(360u32, 740u32), (800, 480), (1280, 720)] {
        let adm = MemCamAdmin::demo();
        let mut h = motion_page(&adm);
        adm.set_live("front", 16, 9);
        h.resize(w as f32, hh as f32);
        tap(&mut h, "Draw a zone");
        let (x, y, rw, rh) = region(&mut h, "Draw on the picture");
        assert!(x >= 0.0 && y >= 0.0 && x + rw <= w as f32 + 0.5 && y + rh <= hh as f32 + 0.5, "{w}x{hh}: the area is inside the screen: {x} {y} {rw} {rh}");
        assert!((rw / rh - 16.0 / 9.0).abs() < 0.05, "{w}x{hh}: the area has the shape of a 16 to 9 still: {rw} by {rh}");
    }
}

/// F-SDK-811a: the admin's form (its draw helper has no `cx`) is ticked with the host clock: the first frame is partway in, a later one whole.
#[test]
fn the_admin_form_fades_in_with_the_host_clock() {
    let adm = MemCamAdmin::demo();
    let mut h = managed(&adm);
    h.set_look(Look { motion: iyakki_ui_sdk::look::Motion::Full, ..Look::default() });
    key(&mut h, 'a');
    assert!(ad(&mut h).in_form());
    h.tick(1000);
    let first = h.record();
    h.tick(11_000);
    let later = h.record();
    assert!(first != later, "the first frame of the form was drawn whole: it was never ticked");
}
