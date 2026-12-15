//! Tests of the pure rows (moved from `devices.rs` of `iyakki-apps`) and of the pane over the in-memory fakes.

use super::*;
use fakes::FakeDevices;
use iyakki_shared::voicedesk::{Mic, T2Mic};

fn mic(id: &str, label: &str, usb: bool) -> Mic {
    Mic { id: id.into(), label: label.into(), usb }
}

fn eth(up: bool) -> NetLink {
    NetLink { name: "eno1".into(), kind: NetKind::Ethernet, up, carrier: true, mac: "aa:bb:cc:00:00:01".into(), speed: Some(1000) }
}

fn wlan() -> NetLink {
    NetLink { name: "wlan0".into(), kind: NetKind::Wifi, up: true, carrier: false, mac: "aa:bb:cc:00:00:02".into(), speed: None }
}

fn radio(hard: bool) -> Radio {
    Radio { id: "rfkill0".into(), kind: "wlan".into(), soft: false, hard }
}

fn card(volume: Option<(&str, u32, bool)>) -> CardFacts {
    CardFacts { index: 0, name: "PCH".into(), long_name: "HDA Intel PCH".into(), volume: volume.map(|(c, p, m)| VolumeFacts { control: c.into(), percent: p, muted: m }) }
}

fn mac_row(iface: &str, kind: NetKind) -> MacRow {
    MacRow { iface: iface.into(), kind, permanent: Some("aa:bb:cc:00:00:01".into()), current: "aa:bb:cc:00:00:01".into(), locally_administered: false, private: false, mode: MacChoice::PerNetwork }
}

/// A PC with Ethernet, WiFi, a screen with a backlight and one sound card with a mixer.
fn pc() -> FakeDevices {
    let f = FakeDevices::new();
    f.set(|m| {
        m.links = vec![eth(true), wlan()];
        m.ips = vec![("eno1".into(), "192.168.1.9".into())];
        m.radios = vec![radio(false)];
        m.mac = vec![mac_row("eno1", NetKind::Ethernet), mac_row("wlan0", NetKind::Wifi)];
        m.screen = ScreenFacts { framebuffer: Some("1920x1080 · 32 bit · simpledrmdrmfb".into()), outputs: vec![OutputFacts { name: "HDMI-A-1".into(), connected: true, modes: vec!["1920x1080".into(), "1280x720".into()] }], backlights: vec![BacklightFacts { name: "bl0".into(), percent: 50 }] };
        m.cards = vec![card(Some(("Master", 50, false)))];
    });
    f
}

fn pane(f: &FakeDevices) -> DevicesPane {
    DevicesPane::new(f.ports())
}

#[test]
fn the_pane_is_named_for_the_six_pages_that_share_it_and_the_crate_has_no_dependency_below_shared() {
    assert_eq!(USERS.len(), 6);
    let m = include_str!("../Cargo.toml");
    let deps: Vec<&str> = m.lines().filter(|l| l.starts_with("iyakki-")).collect();
    // the shared types and the toolkit (keys, events, the text field; it depends on no `iyakki-*` crate): nothing of the hardware or the agent
    assert_eq!(deps.len(), 2, "{deps:?}");
    assert!(deps[0].starts_with("iyakki-shared ") && deps[1].starts_with("iyakki-uikit "), "only the shared crate and the toolkit are below it: {deps:?}");
}

#[test]
fn the_microphone_section_says_which_input_is_used_and_why_and_what_to_do_when_there_is_none() {
    let cam = mic("plughw:2,0", "EMEET SmartCam Nova 4K (USB)", true);
    let desk = mic("plughw:3,0", "USB Audio (USB)", true);
    // Automatic: the first one, marked AUTO, with the Test row
    let rows = mic_rows(&[cam.clone(), desk.clone()], "", T2Mic::Absent);
    assert_eq!(rows[0].title, "Microphone");
    assert!(rows[0].sub.contains("Automatic") && rows[0].sub.contains("EMEET") && rows[0].chips.iter().any(|c| c.0 == "AUTO"), "{:?}", rows[0]);
    assert!(rows.iter().any(|r| r.target == Target::SoundMicTest), "a Test row when there is a microphone");
    let used: Vec<&str> = rows.iter().filter(|r| r.chips.iter().any(|c| c.0 == "IN USE")).map(|r| r.title.as_str()).collect();
    assert_eq!(used, vec!["EMEET SmartCam Nova 4K (USB)"], "exactly one input is marked in use");
    // a choice that is there
    let rows = mic_rows(&[cam.clone(), desk.clone()], "plughw:3,0", T2Mic::Absent);
    assert!(rows[0].chips.iter().any(|c| c.0 == "CHOSEN") && rows[0].sub.contains("USB Audio"), "{:?}", rows[0]);
    assert!(rows.iter().any(|r| r.target == Target::SoundMic("plughw:3,0".into()) && r.chips.iter().any(|c| c.0 == "IN USE")));
    // a choice that was unplugged: said, and the first one is used instead
    let rows = mic_rows(&[cam], "plughw:9,0", T2Mic::Absent);
    assert!(rows[0].sub.contains("missing") && rows[0].chips.iter().any(|c| c.0 == "AUTO"), "{:?}", rows[0]);
    // none at all: what to plug in; no Test row; the T2 reason when the built-in microphones are hidden
    let rows = mic_rows(&[], "", T2Mic::Absent);
    assert!(rows[0].sub.contains("plug in") && rows[0].chips.iter().any(|c| c.0 == "NO MIC") && rows.iter().all(|r| r.target != Target::SoundMicTest), "{:?}", rows[0]);
    assert!(mic_rows(&[], "", T2Mic::Off)[0].sub.contains("hidden on purpose"));
    // the switch for the Mac's own microphone: only where a T2 sound chip is, off or on, never on a PC
    let sw = |t2| mic_rows(&[], "", t2).into_iter().find(|r| r.target == Target::SoundT2Mic);
    assert!(sw(T2Mic::Absent).is_none());
    assert!(sw(T2Mic::Off).is_some_and(|r| r.chips.iter().any(|c| c.0 == "off") && r.sub.contains("freeze")));
    assert!(sw(T2Mic::On).is_some_and(|r| r.chips.iter().any(|c| c.0 == "on")));
}

#[test]
fn the_card_carrying_iyakkis_software_volume_moves_the_iyakki_volume_and_others_keep_their_mixer() {
    let t2 = CardFacts { index: 1, name: "AppleT2x1".into(), long_name: "Apple T2 Audio".into(), volume: None };
    let prefs = iyakki_shared::audioout::SoundSettings { volume_pct: 35, ..Default::default() };
    let soft = VolumeFacts { control: iyakki_shared::softvol::CONTROL.into(), percent: 35, muted: false };
    // the Mac mini 2018's T2 card: its only control is the softvol, so the row is the IYAKKI volume (mute keeps the level)
    for v in [Some(soft.clone()), None] {
        let r = card_row(&CardFacts { volume: v, ..t2.clone() }, Some(1), None, &prefs);
        assert!(matches!(r.target, Target::SoftVolume) && r.sub.contains("software volume"), "{r:?}");
        assert_eq!(r.slider.unwrap().value, 35);
        assert_eq!(r.chips[0].0, "35%");
    }
    let muted = iyakki_shared::audioout::SoundSettings { muted: true, ..prefs.clone() };
    assert_eq!(card_row(&CardFacts { volume: Some(soft.clone()), ..t2.clone() }, Some(1), None, &muted).chips[0].0, "muted");
    // another card, or a card with a hardware control, keeps its own mixer
    let pch = CardFacts { index: 0, name: "HDA-Intel".into(), long_name: "HDA Intel PCH".into(), volume: None };
    assert!(matches!(card_row(&pch, Some(1), None, &prefs).target, Target::Nothing));
    let master = VolumeFacts { control: "Master".into(), percent: 70, muted: false };
    assert!(matches!(card_row(&CardFacts { volume: Some(master), ..pch }, Some(0), None, &prefs).target, Target::Card(0)), "a hardware Master stays the card's own");
    assert!(matches!(card_row(&CardFacts { volume: Some(soft), ..t2 }, None, None, &prefs).target, Target::Card(1)), "without IYAKKI's softvol in use the control is a plain mixer");
}

#[test]
fn screen_in_use_shows_the_size_the_shell_drives() {
    // sysfs said 1920x1080 at the last refresh, the shell draws 3840x2160
    let fb = "1920x1080 · 32 bit · i915drmfb";
    assert_eq!(screen_in_use(Some(fb), Some((3840, 2160)), &[]), "3840x2160 drawn by the shell · framebuffer 1920x1080 · 32 bit · i915drmfb");
    assert_eq!(screen_in_use(Some(fb), Some((1920, 1080)), &[]), fb, "same size: the framebuffer line as before");
    assert_eq!(screen_in_use(Some(fb), None, &[]), fb);
    assert_eq!(screen_in_use(None, Some((3840, 2160)), &[]), "3840x2160 drawn by the shell");
    assert_eq!(screen_in_use(None, None, &[]), "no framebuffer found");
    assert_eq!(screen_in_use(Some(fb), Some((1920, 1080)), &[("DP-1".into(), (3840, 2160)), ("DP-3".into(), (1920, 1080))]), "DP-1 3840x2160, DP-3 1920x1080 (the shell draws on each display itself)");
}

#[test]
fn a_machine_with_nothing_shows_every_page_as_not_found_and_cannot_be_switched() {
    let f = FakeDevices::new();
    let mut p = pane(&f);
    for tab in [DevTab::Network, DevTab::Sound] {
        let rows = p.rows(tab, 0);
        assert!(rows.iter().all(|r| !r.actionable()), "{tab:?}");
        assert!(rows.iter().any(|r| r.chips.iter().any(|c| c.0 == "not found")), "{tab:?} says nothing was detected");
    }
    let net = p.rows(DevTab::Network, 0);
    assert_eq!(net.len(), 2, "one line each for Ethernet and WiFi");
    assert!(net[1].sub.contains("WiFi stays disabled"));
    assert!(p.act(DevTab::Network, 1, &Press::Enter, 0).unwrap().result.is_err(), "pressing Enter on a missing adapter explains why");
    assert!(p.act(DevTab::Network, 1, &Press::Char('x'), 0).is_none(), "other keys do nothing");
    assert!(f.calls().iter().all(|c| c.starts_with("request_class")), "nothing was switched: {:?}", f.calls());
}

#[test]
fn ethernet_and_wifi_rows_show_their_state_and_a_driverless_card_is_named() {
    let f = pc();
    let mut p = pane(&f);
    let rows = p.rows(DevTab::Network, 0);
    assert_eq!(rows.len(), 4, "the two adapters, then the private MAC address row of each");
    assert!(rows[2].title.contains("Private MAC") && rows[2].title.contains("eno1") && matches!(rows[2].target, Target::Mac(_, NetKind::Ethernet)) && rows[3].title.contains("wlan0"), "{rows:?}");
    assert!(rows[0].title.contains("eno1") && rows[0].sub.contains("192.168.1.9") && rows[0].sub.contains("1000 Mb/s"), "{:?}", rows[0]);
    assert_eq!(rows[0].chips[0].0, "ON");
    assert!(rows[1].title.contains("wlan0") && rows[1].sub.contains("not connected"), "{:?}", rows[1]);
    // a card the machine has no driver for is named on the WiFi row
    let g = FakeDevices::new();
    g.set(|m| m.wifi_without_driver = Some("Broadcom BCM43xx: use a USB Wi-Fi adapter or tether".into()));
    let rows = pane(&g).rows(DevTab::Network, 0);
    let w = rows.iter().find(|r| r.title == "WiFi").unwrap();
    assert!(w.sub.contains("Broadcom BCM43xx") && w.chips.iter().any(|c| c.0 == "no driver"), "{w:?}");
}

#[test]
fn switching_ethernet_off_and_on_goes_through_the_link_and_asks_for_an_address() {
    let f = pc();
    let mut p = pane(&f);
    let d = p.act(DevTab::Network, 0, &Press::Enter, 0).unwrap();
    assert_eq!(d.result.unwrap(), "Ethernet eno1 turned off.");
    assert_eq!(d.audit, "ethernet eno1 off");
    // the fake machine now reports it down, and the pane looked again after the change
    assert_eq!(p.rows(DevTab::Network, 1)[0].chips[0].0, "OFF");
    let d = p.act(DevTab::Network, 0, &Press::Char('e'), 1).unwrap();
    assert_eq!(d.result.unwrap(), "Ethernet eno1 turned on.");
    let calls: Vec<String> = f.calls().into_iter().filter(|c| !c.starts_with("request_class")).collect();
    assert_eq!(calls, ["set_link(eno1,false)", "private_address_note(eno1)", "set_link(eno1,true)", "dhcp(eno1)"]);
}

#[test]
fn switching_wifi_off_blocks_the_radio_and_on_unblocks_it_with_the_private_address_note() {
    let f = pc();
    f.set(|m| m.mac_note = " Private MAC address not applied (stand-in); the hardware address is used.".into());
    let mut p = pane(&f);
    let d = p.act(DevTab::Network, 1, &Press::Enter, 0).unwrap();
    assert_eq!(d.result.unwrap(), "WiFi wlan0 turned off.");
    assert_eq!(f.calls().into_iter().filter(|c| !c.starts_with("request_class")).collect::<Vec<_>>(), ["set_link(wlan0,false)", "set_radio_blocked(rfkill0,true)"]);
    assert_eq!(p.rows(DevTab::Network, 1)[1].chips[0].0, "OFF");
    let said = p.act(DevTab::Network, 1, &Press::Enter, 1).unwrap().result.unwrap();
    assert!(said.starts_with("WiFi wlan0 turned on.") && said.contains("Private MAC address not applied"), "{said}");
    assert!(f.calls().contains(&"dhcp(wlan0)".to_string()));
    assert!(f.calls().contains(&"set_radio_blocked(rfkill0,false)".to_string()));
}

#[test]
fn a_hardware_switch_cannot_be_overridden_and_a_host_managed_machine_leaves_the_addresses_alone() {
    let f = pc();
    f.set(|m| m.radios = vec![radio(true)]);
    let mut p = pane(&f);
    let rows = p.rows(DevTab::Network, 0);
    assert!(!rows[1].actionable() && rows[1].sub.contains("switched off by a key"), "{:?}", rows[1]);
    assert!(rows[1].chips.iter().any(|c| c.0 == "hardware off"));
    // host managed: the MAC rows only say so, and switching on never touches the address
    let g = pc();
    let mut q = pane(&g);
    assert!(!q.host_managed());
    q.set_host_managed(true);
    let rows = q.rows(DevTab::Network, 0);
    assert!(rows[2].chips[0].0 == "host" && !rows[2].actionable() && rows[2].sub.contains("managed by the host operating system"), "{:?}", rows[2]);
    q.act(DevTab::Network, 0, &Press::Enter, 1).unwrap();
    q.act(DevTab::Network, 0, &Press::Enter, 2).unwrap();
    assert!(!g.calls().iter().any(|c| c.starts_with("private_address_note")), "{:?}", g.calls());
}

#[test]
fn a_failing_switch_reports_the_error_and_changes_nothing_else() {
    let f = pc();
    f.set(|m| m.fail = Some("refused".into()));
    let mut p = pane(&f);
    let d = p.act(DevTab::Network, 0, &Press::Enter, 0).unwrap();
    assert_eq!(d.result.unwrap_err(), "refused");
    assert!(d.audit.is_empty(), "nothing changed, nothing to audit");
    assert!(f.calls().iter().all(|c| c.starts_with("request_class")), "{:?}", f.calls());
}

#[test]
fn brightness_moves_in_steps_never_goes_dark_and_a_click_sets_an_exact_value() {
    let f = pc();
    let mut p = pane(&f);
    let rows = p.rows(DevTab::Display, 0);
    assert!(rows[0].sub.contains("1920x1080"), "{:?}", rows[0]);
    assert!(rows.iter().any(|r| r.title.contains("HDMI-A-1") && r.sub.contains("best 1920x1080")));
    assert!(rows.iter().any(|r| r.target == Target::LookAgain));
    let bl = rows.iter().position(|r| matches!(r.target, Target::Backlight(_))).unwrap();
    assert_eq!(rows[bl].slider, Some(SliderVal { value: 50, min: 5, max: 100, step: 5, unit: "%" }));
    assert_eq!(p.act(DevTab::Display, bl, &Press::Char('+'), 0).unwrap().result.unwrap(), "Brightness 60%.");
    for t in 1..12 {
        p.act(DevTab::Display, bl, &Press::Char('-'), t);
    }
    assert!(f.calls().contains(&"set_brightness(bl0,5)".to_string()), "the floor is 5 %: {:?}", f.calls());
    assert!(p.act(DevTab::Display, 0, &Press::Char('+'), 20).unwrap().result.is_err(), "the screen row has no brightness");
    assert_eq!(p.set_value(DevTab::Display, bl, 85, 21).unwrap().result.unwrap(), "Brightness 85%.");
    assert_eq!(p.set_value(DevTab::Display, bl, 0, 22).unwrap().result.unwrap(), "Brightness 5%.", "the lowest brightness is the floor");
    assert!(p.set_value(DevTab::Display, 0, 50, 23).is_none(), "the screen row has no slider");
}

#[test]
fn look_again_is_a_row_and_the_size_in_use_is_the_one_the_shell_drives() {
    let f = pc();
    f.set(|m| m.driven = DrivenFacts { driven: Some((3840, 2160)), kms: vec![] });
    let mut p = pane(&f);
    let rows = p.rows(DevTab::Display, 0);
    assert!(rows[0].sub.contains("3840x2160 drawn by the shell"), "{:?}", rows[0]);
    let at = rows.iter().position(|r| r.target == Target::LookAgain).expect("a Look again row");
    assert!(Target::LookAgain.activates_on_click());
    let done = p.act(DevTab::Display, at, &Press::Enter, 1).unwrap();
    assert!(done.result.unwrap().contains("Looking at the displays again"));
    assert_eq!(done.audit, "display look again");
    assert!(f.calls().contains(&"look_again".to_string()));
}

#[test]
fn volume_and_mute_go_to_the_card_and_a_click_sets_an_exact_value() {
    let f = pc();
    let mut p = pane(&f);
    let rows = p.rows(DevTab::Sound, 0);
    let c = rows.iter().position(|r| matches!(r.target, Target::Card(0))).unwrap();
    assert!(rows[c].title.contains("HDA Intel PCH") && rows[c].chips[0].0 == "50%");
    assert_eq!(rows[c].slider, Some(SliderVal { value: 50, min: 0, max: 100, step: 5, unit: "%" }));
    assert_eq!(p.act(DevTab::Sound, c, &Press::Char('+'), 0).unwrap().result.unwrap(), "Volume 55%.");
    assert_eq!(p.act(DevTab::Sound, c, &Press::Char('-'), 1).unwrap().result.unwrap(), "Volume 50%.");
    assert_eq!(p.act(DevTab::Sound, c, &Press::Char('m'), 2).unwrap().result.unwrap(), "Muted.");
    assert_eq!(p.rows(DevTab::Sound, 3)[c].chips[0].0, "muted");
    assert_eq!(p.set_value(DevTab::Sound, c, 999, 4).unwrap().result.unwrap(), "Muted.", "the mute stays; the value is kept in range");
    assert!(f.calls().contains(&"set_volume(0,100)".to_string()), "{:?}", f.calls());
    // a card without a mixer is listed but has no slider and cannot be adjusted
    let g = pc();
    g.set(|m| m.cards = vec![card(None)]);
    let rows = pane(&g).rows(DevTab::Sound, 0);
    let c = rows.iter().find(|r| r.title.contains("HDA Intel PCH")).unwrap();
    assert!(!c.actionable() && c.sub.contains("no volume control") && c.slider.is_none());
}

#[test]
fn the_mixer_status_and_the_bluetooth_sound_row_come_from_the_ports() {
    let f = pc();
    let mut p = pane(&f);
    p.set_sound(iyakki_shared::audioout::SoundSettings { mixer: true, ..Default::default() });
    let status = |p: &mut DevicesPane, t| p.rows(DevTab::Sound, t).into_iter().find(|r| r.title == "Mixer status").expect("status row while the mixer is on");
    let idle = status(&mut p, 0);
    assert!(idle.sub.starts_with("idle") && idle.chips[0].0 == "idle", "{idle:?}");
    f.set(|m| m.mixer = Some(MixerFacts { sink_open: true, detail: "2 source(s) from the fake".into(), last_error: Some("late".into()) }));
    let r = status(&mut p, 1);
    assert!(r.sub.starts_with("running") && r.sub.contains("2 source(s) from the fake") && r.sub.contains("last problem: late") && r.chips[0].0 == "running", "{r:?}");
    // the Bluetooth sound row: nothing paired, then a pair that is sending
    let bt = |p: &mut DevicesPane, t| p.rows(DevTab::Sound, t).into_iter().find(|r| r.title == BT_SOUND_TITLE).unwrap();
    assert!(bt(&mut p, 2).sub.contains("No headphones or speaker are paired") && bt(&mut p, 2).chips[0].0 == "off");
    f.set(|m| m.bt_sound = BtSound { active: true, line: "Sending.".into(), sinks: vec![("AA:01".into(), "Buds".into())] });
    let r = bt(&mut p, 3);
    assert!(r.sub.contains("Paired: Buds") && r.sub.contains("stop sending") && r.chips[0].0 == "sending", "{r:?}");
}

#[test]
fn a_cs8409_mac_and_a_slow_starting_card_are_said_and_the_advanced_rows_come_and_go() {
    let f = pc();
    let mut p = pane(&f);
    assert!(!p.rows(DevTab::Sound, 0).iter().any(|r| r.title == "Built-in speakers"), "another machine: no such row");
    f.set(|m| m.cs8409 = Some("This Mac's speakers need the CS8409 driver (not loaded) on MacBookPro14,1".into()));
    p.invalidate();
    let rows = p.rows(DevTab::Sound, 0);
    let r = rows.iter().find(|r| r.title == "Built-in speakers").expect("the explaining row");
    assert!(!r.actionable() && r.chips[0].0 == "no driver");
    f.set(|m| m.sound.starting = Some("waiting for the sound card: these Macs start up slowly".into()));
    p.invalidate();
    assert!(p.rows(DevTab::Sound, 1).iter().any(|r| r.title == "Built-in speakers" && r.chips.iter().any(|c| c.0 == "starting")));
    // hidden by default; the switch shows them (no output here, so only the highlight offset appears)
    assert!(!p.rows(DevTab::Sound, 2).iter().any(|r| r.target == Target::SoundHighlightOffset));
    assert!(p.toggle_advanced());
    assert!(p.rows(DevTab::Sound, 3).iter().any(|r| r.target == Target::SoundHighlightOffset));
    assert!(p.rows(DevTab::Sound, 3).iter().any(|r| matches!(r.target, Target::SoundAdvanced) && r.chips[0].0 == "shown"));
}

#[test]
fn the_hardware_is_looked_at_again_every_two_seconds_or_after_a_change_and_the_broker_is_asked_once() {
    let f = pc();
    let mut p = pane(&f);
    assert_eq!(p.rows(DevTab::Network, 0)[0].chips[0].0, "ON");
    f.set(|m| m.links[0].up = false);
    assert_eq!(p.rows(DevTab::Network, 30)[0].chips[0].0, "ON", "within two seconds the picture is reused");
    assert_eq!(p.rows(DevTab::Network, 61)[0].chips[0].0, "OFF", "then it is refreshed");
    p.prime(0);
    p.prime(1_000_000);
    let asks: Vec<String> = f.calls().into_iter().filter(|c| c.starts_with("request_class")).collect();
    assert_eq!(asks, vec!["request_class(bluetooth,settings)".to_string(), "request_class(audio,core)".to_string()]);
}

#[test]
fn firmware_and_open_requests_are_taken_once() {
    let f = pc();
    let mut p = pane(&f);
    assert!(!p.bt_needs_firmware(), "nothing looked at yet");
    f.set(|m| m.needs_firmware = true);
    p.prime(0);
    assert!(p.bt_needs_firmware());
    assert!(p.take_request().is_none());
    p.ask_open("DISKS");
    assert_eq!(p.take_request(), Some(("DISKS".into(), String::new())));
    assert!(p.take_request().is_none());
    p.ask_open_item("DOCTOR", "preview");
    assert_eq!(p.take_request(), Some(("DOCTOR".into(), "preview".into())));
    p.ask_shell("BROWSER", "http://x".into());
    assert_eq!(p.take_request(), Some(("BROWSER".into(), "http://x".into())));
}

#[test]
fn two_instances_over_one_machine_show_the_same_rows_and_each_sees_the_others_change_after_a_look() {
    // plan 2.5: "not proven that two instances equal one shared instance". Over one machine they list the same rows; a change made through one
    // shows in the other once its two-second picture is old (or it is told to look again). Their scroll and selection are the pages' own.
    let f = pc();
    let (mut a, mut b) = (pane(&f), pane(&f));
    for tab in [DevTab::Network, DevTab::Display, DevTab::Sound] {
        assert_eq!(a.rows(tab, 0), b.rows(tab, 0), "{tab:?}");
    }
    a.act(DevTab::Network, 0, &Press::Enter, 1).unwrap();
    assert_eq!(b.rows(DevTab::Network, 2)[0].chips[0].0, "ON", "b still shows its own two-second picture");
    assert_eq!(b.rows(DevTab::Network, 100)[0].chips[0].0, "OFF", "and sees the change at its next look");
    // the one thing that is per instance: what the page told it (the sound settings, the advanced switch)
    a.toggle_advanced();
    assert_ne!(a.rows(DevTab::Sound, 100).len(), b.rows(DevTab::Sound, 100).len());
}

/// F-SDK-9976a (test first): a core that did not serve the network or the sound facts is said so in one row that cannot be switched, and is never "not found"; the page asks again when it is opened again.
#[test]
fn a_core_that_did_not_serve_the_hardware_is_said_so_and_never_shown_as_not_found() {
    let f = pc();
    f.set(|m| {
        m.net_unserved = true;
        m.sound_unserved = true;
    });
    let mut p = pane(&f);
    for tab in [DevTab::Network, DevTab::Sound] {
        let rows = p.rows(tab, 0);
        assert_eq!(rows.len(), 1, "{tab:?}");
        assert!(rows[0].sub.contains("The core did not answer"), "{tab:?}: {}", rows[0].sub);
        assert!(!rows[0].actionable() && rows[0].chips.iter().all(|c| c.0 != "not found"), "{tab:?}");
        assert!(p.act(tab, 0, &Press::Enter, 0).unwrap().result.is_err(), "{tab:?}: pressing Enter explains and switches nothing");
    }
    assert!(f.calls().iter().all(|c| c.starts_with("request_class")), "nothing was switched: {:?}", f.calls());
    // the core answers again: the same page shows the real rows after it is looked at again
    f.set(|m| {
        m.net_unserved = false;
        m.sound_unserved = false;
    });
    p.invalidate();
    let net = p.rows(DevTab::Network, 0);
    assert!(net.len() > 1 && net[0].title.starts_with("Ethernet"), "{:?}", net.iter().map(|r| &r.title).collect::<Vec<_>>());
    assert!(p.rows(DevTab::Sound, 0).iter().all(|r| !r.sub.contains("did not answer")));
}

/// Only one of the two is unserved: the other page is untouched.
#[test]
fn an_unserved_sound_facet_leaves_the_network_page_as_it_is() {
    let f = pc();
    f.set(|m| m.sound_unserved = true);
    let mut p = pane(&f);
    assert!(p.rows(DevTab::Network, 0).iter().all(|r| !r.sub.contains("did not answer")));
    assert!(p.rows(DevTab::Sound, 0)[0].sub.contains("did not answer"));
}

/// F-SDK-9976b (test first): a core that did not serve the hardware facts is said so on the Display page too (one row that cannot be switched, never "no framebuffer" or an empty list), nothing is
/// switched, the Network and Sound pages are not touched by it, and the page reads again when it is looked at again.
#[test]
fn a_core_that_did_not_serve_the_hardware_is_said_so_on_the_display_page_too() {
    let f = pc();
    f.set(|m| m.display_unserved = true);
    let mut p = pane(&f);
    let rows = p.rows(DevTab::Display, 0);
    assert_eq!(rows.len(), 1, "{:?}", rows.iter().map(|r| &r.title).collect::<Vec<_>>());
    assert!(rows[0].sub.contains("The core did not answer") && rows[0].sub.contains("displays"), "{}", rows[0].sub);
    assert!(!rows[0].actionable() && rows[0].chips.iter().all(|c| c.0 != "free" && c.0 != "not found"));
    assert!(p.act(DevTab::Display, 0, &Press::Enter, 0).unwrap().result.is_err(), "pressing Enter explains and changes nothing");
    assert!(f.calls().iter().all(|c| c.starts_with("request_class")), "nothing was switched: {:?}", f.calls());
    assert!(p.rows(DevTab::Network, 0).iter().all(|r| !r.sub.contains("did not answer")), "the network page is untouched");
    f.set(|m| m.display_unserved = false);
    p.invalidate();
    assert!(p.rows(DevTab::Display, 0).iter().all(|r| !r.sub.contains("did not answer")));
}
