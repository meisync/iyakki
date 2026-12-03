//! Tests of the Net scan app: the tests of the older tile (`iyakki-tile-scan`) ported one by one onto `Host` and the made-up network (`MemScan`), what the SDK
//! version adds (a machine opens its own screen, buttons for every key), the rules every SDK app follows (names, bounds, targets, no machine access, no
//! styling numbers), golden frames at three sizes and skin variants, and the shared scroll harness over a long list of machines.

use std::net::Ipv4Addr as Ip;
use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::scan::{base_url, human_duration, is_lemonade, provider_id, Confidence, Device, Event as Ev, HostInfo, Kind, MemScan, Neighbor, Service, FILTERS};

use super::{ScanApp, HELP, HINT, ID};

mod tools;

const SIZES: [(&str, u32, u32); 3] = [("phone", 360, 740), ("tablet", 800, 480), ("desktop", 1280, 720)];

/// The app inside its host (the host drives the events and records the frames); the app's own methods are reachable through it.
struct T {
    h: Host<ScanApp>,
}

impl std::ops::Deref for T {
    type Target = ScanApp;
    fn deref(&self) -> &ScanApp {
        &self.h.app
    }
}

impl std::ops::DerefMut for T {
    fn deref_mut(&mut self) -> &mut ScanApp {
        &mut self.h.app
    }
}

impl T {
    fn of(app: ScanApp) -> T {
        T { h: Host::new(app, Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default())) }
    }
    fn record(&mut self) -> DisplayList {
        self.h.record()
    }
}

fn host_of(mut a: T, w: u32, h: u32) -> T {
    a.h.resize(w as f32, h as f32);
    a
}

fn app(mem: &MemScan) -> T {
    T::of(ScanApp::new(Box::new(mem.clone())))
}

fn key(a: &mut T, k: UiKey) -> Flow {
    a.h.event(&UiEvent::Key(k))
}

fn ch(a: &mut T, c: char) -> Flow {
    key(a, UiKey::Char(c))
}

fn tick(a: &mut T) {
    a.h.event(&UiEvent::Tick);
}

fn enters(a: &mut T, n: usize) {
    for _ in 0..n {
        key(a, UiKey::Enter);
    }
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", names_of(l)))
}

fn tap(h: &mut T, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.h.mouse(x, y, Phase::Down, 0);
    h.h.mouse(x, y, Phase::Up, 60);
}

fn names_of(l: &DisplayList) -> Vec<String> {
    l.a11y().iter().map(|n| n.name.clone()).collect()
}

fn host(ip: Ip, svcs: Vec<Service>) -> HostInfo {
    let mut h = HostInfo::new(ip);
    h.services = svcs;
    h
}

fn ollama() -> Service {
    let mut s = Service::new(11434, Kind::Ollama, "Ollama 0.5.7");
    s.models = vec!["llama3.2:3b".into(), "qwen3:32b".into()];
    s.url = Some("http://192.168.7.6:11434".into());
    s
}

/// An app that has scanned and found a model server at 192.168.7.6.
fn scanned(mem: &MemScan) -> T {
    let mut a = app(mem);
    mem.say(Ev::Started { hosts: 1, ports: 2 });
    mem.say(Ev::Progress { done: 1, total: 2 });
    mem.say(Ev::Host(host(Ip::new(192, 168, 7, 6), vec![ollama()])));
    mem.say(Ev::Finished { hosts: 1, services: 1, cancelled: false });
    ch(&mut a, 's');
    tick(&mut a);
    a
}

/// An app with five machines of different kinds (a model server, a camera with a risk, media, a printer and a plain web server).
fn mixed(mem: &MemScan) -> T {
    let mut a = app(mem);
    let mut cam = Service::new(554, Kind::Camera, "Camera");
    cam.risk = Some("no password".into());
    mem.say(Ev::Started { hosts: 5, ports: 2 });
    for h in [
        host(Ip::new(192, 168, 7, 6), vec![ollama()]),
        host(Ip::new(192, 168, 7, 7), vec![cam]),
        host(Ip::new(192, 168, 7, 8), vec![Service::new(8096, Kind::Media, "Jellyfin")]),
        host(Ip::new(192, 168, 7, 9), vec![Service::new(9100, Kind::Printer, "Printer")]),
        host(Ip::new(192, 168, 7, 10), vec![Service::new(80, Kind::Web, "nginx")]),
    ] {
        mem.say(Ev::Host(h));
    }
    mem.say(Ev::Finished { hosts: 5, services: 5, cancelled: false });
    ch(&mut a, 's');
    tick(&mut a);
    a
}

fn device(mac: &str, trusted: bool) -> Device {
    Device { mac: mac.into(), ip: "192.168.7.4".into(), iface: "eth0".into(), first_seen: 10_000 - 3_700, last_seen: 10_000 - 65, trusted, name: String::new() }
}

// ---- the networks and a scan

#[test]
fn the_networks_come_from_the_port_and_this_machine_is_always_last() {
    let a = app(&MemScan::new());
    let labels = a.network_labels();
    assert_eq!(labels.len(), 2);
    assert!(labels[0].starts_with("eth0  192.168.7.4/30  (1 addresses)"), "{}", labels[0]);
    assert_eq!(labels[1], "This machine (127.0.0.1)");
}

#[test]
fn a_scan_asks_the_scanner_audits_start_and_finish_and_follows_the_events() {
    let mem = MemScan::new();
    let mut a = app(&mem);
    mem.say(Ev::Started { hosts: 1, ports: 4 });
    key(&mut a, UiKey::Enter);
    assert!(a.is_running() && a.status_text().is_none());
    assert_eq!(mem.started()[0].0, vec![Ip::new(192, 168, 7, 6)]);
    assert_eq!(mem.started()[0].1, None, "the scanner's own port list unless the test sets one");
    tick(&mut a);
    assert_eq!(a.progress, (0, 4), "started: the probes to ask");
    mem.say(Ev::Progress { done: 3, total: 4 });
    tick(&mut a);
    assert_eq!((a.progress, a.is_running()), ((3, 4), true));
    mem.say(Ev::Host(host(Ip::new(192, 168, 7, 6), vec![ollama()])));
    mem.say(Ev::Finished { hosts: 1, services: 1, cancelled: false });
    tick(&mut a);
    assert!(!a.is_running());
    assert_eq!(a.summary(), Some((1, 1, false)));
    assert_eq!(a.hosts().len(), 1);
    let log = mem.audit_text();
    assert!(log.contains("netscan.start eth0") && log.contains("netscan.done 1 hosts, 1 services") && !log.contains("stopped"), "{log}");
}

#[test]
fn stopping_asks_the_scanner_to_stop_and_a_stopped_scan_is_audited_as_stopped() {
    let mem = MemScan::new();
    let mut a = app(&mem);
    ch(&mut a, 's');
    ch(&mut a, 'x');
    assert_eq!(mem.stops(), 1);
    tick(&mut a);
    assert_eq!(a.summary(), Some((0, 0, true)));
    assert!(mem.audit_text().contains("netscan.done 0 hosts, 0 services, stopped"));
}

#[test]
fn leaving_while_a_scan_runs_stops_it_and_a_second_start_while_running_does_nothing() {
    let mem = MemScan::new();
    let mut a = app(&mem);
    ch(&mut a, 's');
    ch(&mut a, 's');
    assert_eq!(mem.started().len(), 1);
    assert_eq!(key(&mut a, UiKey::Esc), Flow::Back);
    assert_eq!(mem.stops(), 1);
}

#[test]
fn only_administrators_feed_the_device_watch_and_it_gets_the_lower_cased_hardware_addresses_of_the_hosts_that_have_one() {
    let mem = MemScan::new();
    let mut a = app(&mem);
    let mut with_mac = host(Ip::new(192, 168, 7, 6), vec![]);
    with_mac.mac = Some("AA:BB:CC:00:11:22".into());
    mem.say(Ev::Host(with_mac));
    mem.say(Ev::Host(host(Ip::new(192, 168, 7, 7), vec![])));
    mem.say(Ev::Finished { hosts: 2, services: 0, cancelled: false });
    ch(&mut a, 's');
    tick(&mut a);
    let seen = mem.observed();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0], vec![Neighbor { ip: "192.168.7.6".into(), mac: "aa:bb:cc:00:11:22".into(), iface: "scan".into() }]);
    let q = MemScan::new();
    q.set_admin(false);
    let mut u = app(&q);
    q.say(Ev::Finished { hosts: 0, services: 0, cancelled: false });
    ch(&mut u, 's');
    tick(&mut u);
    assert!(q.observed().is_empty());
    assert!(q.audit_text().contains("netscan.done"));
}

#[test]
fn addresses_the_policy_refuses_are_never_scanned_and_nothing_is_audited() {
    let mem = MemScan::new();
    mem.set_allow(false);
    let mut a = app(&mem);
    ch(&mut a, 's');
    assert!(!a.is_running() && mem.started().is_empty() && mem.audit_text().is_empty());
    assert!(a.status_text().unwrap().starts_with("Your account may not scan 192.168.7.6"), "{:?}", a.status_text());
}

#[test]
fn a_scanner_that_refuses_says_why_and_nothing_is_audited() {
    let mem = MemScan::new();
    mem.set_start_error(Some("net.scan was not allowed"));
    let mut a = app(&mem);
    ch(&mut a, 's');
    assert!(!a.is_running());
    assert_eq!(a.status_text().as_deref(), Some("The scan did not start: net.scan was not allowed"));
    assert!(mem.audit_text().is_empty());
}

#[test]
fn n_changes_the_network_only_while_nothing_runs_and_the_test_port_list_goes_to_the_scanner() {
    let mem = MemScan::new();
    let mut a = app(&mem);
    a.set_ports(Some(vec![8080]));
    ch(&mut a, 'n');
    assert_eq!(a.network(), 1);
    ch(&mut a, 's');
    assert_eq!(mem.started()[0].0, vec![Ip::LOCALHOST]);
    assert_eq!(mem.started()[0].1, Some(vec![8080]));
    ch(&mut a, 'n');
    assert_eq!(a.network(), 1, "not while a scan runs");
}

#[test]
fn a_typed_target_is_checked_by_the_port_and_a_good_one_is_scanned_at_once() {
    let mem = MemScan::new();
    let mut a = app(&mem);
    ch(&mut a, 't');
    assert!(a.in_form() && a.form_title().as_deref() == Some("Scan this"));
    a.set_field(0, "nonsense");
    key(&mut a, UiKey::Enter);
    assert_eq!(a.form_error().as_deref(), Some("nonsense is not an IPv4 address"), "the form stays open");
    key(&mut a, UiKey::Esc);
    assert!(!a.in_form());
    ch(&mut a, 't');
    a.set_field(0, "192.168.7.20");
    key(&mut a, UiKey::Enter);
    assert!(a.is_running() && !a.in_form());
    assert_eq!(mem.started()[0].0, vec![Ip::new(192, 168, 7, 20)]);
    assert_eq!(a.network(), 0);
    assert!(a.network_labels()[0].starts_with("typed: 192.168.7.20  (1 addresses)"), "{}", a.network_labels()[0]);
}

// ---- filters, the list and the pictures

#[test]
fn each_filter_shows_its_kind_of_machine_and_the_keys_and_the_tabs_choose_it() {
    let mem = MemScan::new();
    let mut a = mixed(&mem);
    let n = |a: &T| a.shown().len();
    assert_eq!(n(&a), 5);
    for (k, want) in [('2', 1), ('3', 1), ('4', 1), ('5', 1), ('6', 1), ('1', 5)] {
        ch(&mut a, k);
        assert_eq!(n(&a), want, "filter {k}");
        assert_eq!(a.items().len(), want, "the list follows the filter {k}");
    }
    tap(&mut a, "Cameras 1");
    assert_eq!((a.filter(), n(&a)), (2, 1));
    ch(&mut a, 'f');
    assert_eq!(a.filter(), 3);
    a.h.app.set_filter(FILTERS.len() - 1);
    ch(&mut a, 'f');
    assert_eq!(a.filter(), 0, "the filter wraps round");
}

#[test]
fn the_cursor_moves_over_machines_and_stays_inside_the_list() {
    let mem = MemScan::new();
    let mut a = mixed(&mem);
    key(&mut a, UiKey::Down);
    key(&mut a, UiKey::Down);
    assert_eq!(a.h.app.list.pick.cursor, 2);
    for _ in 0..10 {
        key(&mut a, UiKey::Down);
    }
    assert_eq!(a.h.app.list.pick.cursor, 4);
    key(&mut a, UiKey::Up);
    assert_eq!(a.h.app.list.pick.cursor, 3);
    key(&mut a, UiKey::Home);
    assert_eq!(a.h.app.list.pick.cursor, 0);
}

#[test]
fn every_state_draws_at_three_sizes_and_the_buttons_are_hit_regions() {
    for (_, w, h) in SIZES {
        let mem = MemScan::new();
        let mut a = host_of(mixed(&mem), w, h);
        let names = names_of(&a.record());
        for want in ["Scan again", "Devices", "Next network", "Type a target", "Close"] {
            assert!(names.iter().any(|n| n == want), "{want} at {w}: {names:?}");
        }
    }
    let q = MemScan::new();
    let mut r = app(&q);
    ch(&mut r, 's');
    let names = names_of(&r.record());
    assert!(names.iter().any(|n| n == "Stop"), "Stop while running: {names:?}");
    assert!(r.record().texts().iter().any(|t| t.contains("Scanning")));
    assert!(!r.help().is_empty() && !r.hint().is_empty());
}

#[test]
fn a_machine_opens_its_own_screen_with_its_services_and_add_to_models_for_a_model_server_only() {
    let mem = MemScan::new();
    let mut a = scanned(&mem);
    assert!(a.press("192.168.7.6"));
    assert!(a.in_machine());
    let names = names_of(&a.record());
    assert!(names.iter().any(|n| n == "Add to models") && names.iter().any(|n| n == "Copy address"), "{names:?}");
    assert!(a.items().iter().any(|i| i.starts_with("Ollama")));
    key(&mut a, UiKey::Esc);
    assert!(!a.in_machine());
    let cam = MemScan::new();
    let mut b = mixed(&cam);
    ch(&mut b, '4');
    assert!(b.press("192.168.7.8"));
    let names = names_of(&b.record());
    assert!(!names.iter().any(|n| n == "Add to models"), "a media server cannot be added: {names:?}");
    assert!(names.iter().any(|n| n == "Copy address"));
}

#[test]
fn a_long_machine_name_keeps_the_address_at_the_front() {
    let mem = MemScan::new();
    let mut a = app(&mem);
    let ip = Ip::new(192, 168, 100, 200);
    let mut h = HostInfo::new(ip);
    h.name = Some("living-room-television-with-a-very-long-friendly-name".into());
    h.mac = Some("aa:bb:cc:dd:ee:ff".into());
    h.services = vec![Service::new(80, Kind::Web, "nginx")];
    a.h.app.hosts.insert(ip, h);
    a.h.app.refill_hosts();
    let l = host_of(a, 360, 740).record();
    assert!(l.texts().iter().any(|t| t.starts_with("192.168.100.200")), "{:?}", l.texts());
}

// ---- copying and adding a model server

#[test]
fn c_copies_the_services_address_or_ip_and_port_and_says_so() {
    let mem = MemScan::new();
    let mut a = scanned(&mem);
    ch(&mut a, 'c');
    assert_eq!(a.status_text().as_deref(), Some("Copied http://192.168.7.6:11434"));
    assert_eq!(mem.copied(), vec!["http://192.168.7.6:11434".to_string()]);
    a.h.app.hosts.get_mut(&Ip::new(192, 168, 7, 6)).unwrap().services[0].url = None;
    ch(&mut a, 'c');
    assert_eq!(a.status_text().as_deref(), Some("Copied 192.168.7.6:11434"));
}

#[test]
fn the_add_form_is_named_after_the_machine_and_its_submit_goes_to_the_port_with_the_chosen_model_and_key() {
    let mem = MemScan::new();
    let mut a = scanned(&mem);
    ch(&mut a, 'a');
    assert_eq!(a.form_title().as_deref(), Some("Add to models"));
    a.set_field(2, "tok-123");
    a.set_choice(3, 1);
    enters(&mut a, 4);
    assert!(!a.in_form(), "{:?}", a.form_error());
    assert_eq!(a.status_text().as_deref(), Some("Added"));
    assert_eq!(mem.added()[0], (Ip::new(192, 168, 7, 6), "ollama-192-168-7-6".into(), "http://192.168.7.6:11434".into(), "qwen3:32b".into(), "tok-123".into()));
    assert!(!a.record().texts().iter().any(|t| t.contains("tok-123")), "the key is never drawn");
}

#[test]
fn a_refused_add_keeps_the_form_open_with_the_reason() {
    let mem = MemScan::new();
    mem.set_add_result(Err("Only an administrator can add models."));
    let mut a = scanned(&mem);
    ch(&mut a, 'a');
    enters(&mut a, 4);
    assert!(a.in_form());
    assert_eq!(a.form_error().as_deref(), Some("Only an administrator can add models."));
}

#[test]
fn a_server_that_lists_no_models_asks_for_the_model_in_a_text_field() {
    let mem = MemScan::new();
    let mut a = app(&mem);
    let mut s = Service::new(1234, Kind::LlmServer, "LM Studio");
    s.url = Some("http://192.168.7.9:1234/v1".into());
    let h = host(Ip::new(192, 168, 7, 9), vec![s]);
    a.h.app.hosts.insert(h.ip, h);
    a.h.app.refill_hosts();
    ch(&mut a, 'a');
    a.set_field(3, "my-model");
    enters(&mut a, 4);
    assert_eq!(mem.added()[0].3, "my-model");
    assert_eq!(mem.added()[0].1, "llm-192-168-7-9");
}

#[test]
fn only_a_model_server_and_only_an_administrator_can_add() {
    let mem = MemScan::new();
    let mut a = mixed(&mem);
    ch(&mut a, '4');
    ch(&mut a, 'a');
    assert!(!a.in_form());
    assert!(a.status_text().unwrap().starts_with("Only model servers"), "{:?}", a.status_text());
    let q = MemScan::new();
    q.set_admin(false);
    let mut u = scanned(&q);
    ch(&mut u, 'a');
    assert!(!u.in_form());
    assert!(u.status_text().unwrap().contains("administrator"), "{:?}", u.status_text());
    assert!(q.added().is_empty());
}

#[test]
fn the_provider_names_and_addresses_follow_the_kind_of_server() {
    let ip = Ip::new(192, 168, 1, 50);
    let ol = Service::new(11434, Kind::Ollama, "Ollama");
    assert_eq!((provider_id(ip, &ol).as_str(), base_url(ip, &ol).as_str()), ("ollama-192-168-1-50", "http://192.168.1.50:11434"));
    let mut lm = Service::new(1234, Kind::LlmServer, "LM Studio");
    assert_eq!(provider_id(ip, &lm), "llm-192-168-1-50");
    assert_eq!(base_url(ip, &lm), "http://192.168.1.50:1234/v1", "an OpenAI-compatible server is reached through /v1");
    lm.port = 8000;
    assert_eq!(provider_id(ip, &lm), "llm-192-168-1-50-8000", "the port is in the name when it is not a default one");
    lm.url = Some("https://box.local:8000/v1".into());
    assert_eq!(base_url(ip, &lm), "https://box.local:8000/v1");
    let lem = Service::new(8000, Kind::LlmServer, "Lemonade Server 1.0");
    assert!(is_lemonade(&lem) && !is_lemonade(&lm) && !is_lemonade(&ollama()));
    assert_eq!(provider_id(ip, &lem), "lemonade-192-168-1-50-8000");
}

// ---- the devices view

#[test]
fn the_devices_view_lists_the_devices_with_ages_from_the_ports_clock_and_the_button_says_how_many_are_new() {
    let mem = MemScan::new();
    mem.set_devices(vec![device("bb:bb:bb:bb:bb:09", false), device("aa:aa:aa:aa:aa:01", true)]);
    let mut a = app(&mem);
    assert!(names_of(&a.record()).iter().any(|n| n == "Devices (1 new)"));
    ch(&mut a, 'd');
    assert!(a.in_devices());
    assert_eq!(a.items().len(), 2);
    let l = a.record();
    assert!(l.texts().iter().any(|t| t.contains("first seen 1h 1m ago") && t.contains("last seen 1m 5s ago")), "{:?}", l.texts());
    assert_eq!(key(&mut a, UiKey::Esc), Flow::Stay);
    assert!(!a.in_devices(), "Esc leaves the devices view first");
    assert_eq!(key(&mut a, UiKey::Esc), Flow::Back);
}

#[test]
fn an_administrator_trusts_names_and_forgets_devices_and_each_change_is_audited_where_it_should_be() {
    let mem = MemScan::new();
    mem.set_devices(vec![device("bb:bb:bb:bb:bb:09", false), device("cc:cc:cc:cc:cc:03", false), device("aa:aa:aa:aa:aa:01", true)]);
    let mut a = app(&mem);
    ch(&mut a, 'd');
    ch(&mut a, 't');
    assert_eq!(mem.trusted(), vec!["bb:bb:bb:bb:bb:09".to_string()]);
    assert_eq!(a.status_text().as_deref(), Some("bb:bb:bb:bb:bb:09 is trusted now."));
    ch(&mut a, 'T');
    assert_eq!(a.status_text().as_deref(), Some("1 device(s) trusted."));
    ch(&mut a, 'r');
    assert_eq!(a.form_title().as_deref(), Some("Name this device"));
    a.set_field(0, "Guest phone");
    key(&mut a, UiKey::Enter);
    assert_eq!(mem.renamed(), vec![("bb:bb:bb:bb:bb:09".to_string(), "Guest phone".to_string())]);
    assert_eq!(a.status_text().as_deref(), Some("Renamed."));
    assert!(a.in_devices(), "back on the devices after the name");
    ch(&mut a, 'x');
    assert_eq!(mem.forgotten(), vec!["bb:bb:bb:bb:bb:09".to_string()]);
    ch(&mut a, 'w');
    assert!(mem.watch_on());
    ch(&mut a, 'w');
    assert!(!mem.watch_on());
    let log = mem.audit_text();
    for line in ["netsec.trust bb:bb:bb:bb:bb:09", "netsec.trust_all 1", "netsec.watch on", "netsec.watch off"] {
        assert!(log.contains(line), "{line} in {log}");
    }
}

#[test]
fn a_device_that_is_no_longer_listed_says_so_when_renamed_and_the_cursor_stays_in_the_list() {
    let mem = MemScan::new();
    mem.set_devices(vec![device("gone", false)]);
    let mut a = app(&mem);
    ch(&mut a, 'd');
    ch(&mut a, 'r');
    key(&mut a, UiKey::Enter);
    assert_eq!(a.status_text().as_deref(), Some("That device is no longer listed."));
    for _ in 0..5 {
        key(&mut a, UiKey::Down);
    }
    assert_eq!(a.h.app.devices.pick.cursor, 0, "one device: Down stays on it");
}

#[test]
fn an_ordinary_account_can_look_at_the_devices_but_change_nothing() {
    let mem = MemScan::new();
    mem.set_admin(false);
    mem.set_devices(vec![device("aa:aa:aa:aa:aa:01", false)]);
    let mut a = app(&mem);
    ch(&mut a, 'd');
    for k in ['t', 'T', 'r', 'x', 'w'] {
        ch(&mut a, k);
        assert_eq!(a.status_text().as_deref(), Some("Only administrators can change the device list."), "{k}");
    }
    assert!(mem.trusted().is_empty() && mem.forgotten().is_empty() && mem.audit_text().is_empty());
    a.record();
}

#[test]
fn the_data_keeps_the_better_answer_only_in_the_scanner_and_the_app_keeps_what_it_is_given() {
    let mut s = Service::new(80, Kind::Web, "nginx");
    assert_eq!((s.proto, s.confidence), ("tcp", Confidence::Medium));
    s.confidence = Confidence::High;
    assert!(Confidence::Low < Confidence::Medium && Confidence::Medium < Confidence::High);
    let h = host(Ip::new(1, 2, 3, 4), vec![s, Service::new(554, Kind::Camera, "Cam")]);
    assert_eq!(h.main_kind(), Kind::Camera, "cameras outrank plain web");
    assert!(h.has(Kind::Web) && !h.risky());
    assert_eq!(HostInfo::new(Ip::new(1, 2, 3, 4)).main_kind(), Kind::Other);
}

#[test]
fn ages_are_written_the_way_the_system_page_writes_them() {
    assert_eq!(human_duration(5), "5s");
    assert_eq!(human_duration(65), "1m 5s");
    assert_eq!(human_duration(3700), "1h 1m");
    assert_eq!(human_duration(90_000), "1d 1h");
}

// ---- what the SDK version adds or changes

#[test]
fn every_key_has_a_button_and_a_tap_does_what_the_key_does() {
    let mem = MemScan::new();
    let mut a = app(&mem);
    tap(&mut a, "Scan");
    assert!(a.is_running());
    tap(&mut a, "Stop");
    assert_eq!(mem.stops(), 1);
    tick(&mut a);
    assert!(!a.is_running());
    tap(&mut a, "Next network");
    assert_eq!(a.network(), 1);
    tap(&mut a, "Type a target");
    assert!(a.in_form());
    key(&mut a, UiKey::Esc);
    tap(&mut a, "Devices");
    assert!(a.in_devices());
    for name in ["Trust", "Trust all", "Name", "Forget", "Watch", "Back"] {
        assert!(names_of(&a.record()).iter().any(|n| n == name), "no button {name}");
    }
    tap(&mut a, "Back");
    assert!(!a.in_devices());
}

#[test]
fn a_scanner_that_is_not_there_says_so_in_words() {
    let mut a = T::of(ScanApp::empty());
    ch(&mut a, 's');
    assert!(!a.is_running());
    assert_eq!(a.status_text().as_deref(), Some("The scan did not start: The scanner is not available here."));
    assert!(a.record().texts().iter().any(|t| t.contains("The scan did not start")));
}

#[test]
fn id_title_hint_and_help_are_the_apps_own_words() {
    let a = ScanApp::empty();
    assert_eq!((a.id(), a.title().as_str(), a.hint().as_str()), ("scan", "Net scan", HINT));
    assert_eq!(a.help().len(), HELP.len());
    assert!(a.dock_status().is_none());
}

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size() {
    for (_, w, h) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                let mem = MemScan::new();
                let a = mixed(&mem);
                let mut hst = host_of(a, w, h);
                hst.h.touch = touch;
                hst.h.text_scale = scale;
                let l = hst.record();
                let nodes = l.a11y();
                assert!(nodes.iter().any(|n| n.name == "Close"), "{w}x{h} x{scale}: {:?}", names_of(&l));
                for n in nodes {
                    assert!(!n.name.is_empty(), "a control has no name at {w}x{h}, text x{scale}");
                    assert!(n.rect.x >= 0.0 && n.rect.y >= 0.0 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= h as f32 + 0.5, "`{}` leaves the pane at {w}x{h}, text x{scale}: {:?}", n.name, n.rect);
                    if touch && matches!(n.name.as_str(), "Close" | "Scan again" | "Devices") {
                        assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {w}x{h}", n.name, n.rect.h);
                    }
                }
            }
        }
    }
}

// ---- source rules and golden frames

#[test]
fn no_styling_numbers_in_the_drawing_code() {
    let code = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs")).unwrap();
    let bad = iyakki_ui_sdk::lint::style_literals(&code);
    assert!(bad.is_empty(), "src/lib.rs has styling numbers:\n{}", bad.join("\n"));
}

#[test]
fn the_source_keeps_the_sdk_rules_and_the_manifest_names_no_other_iyakki_crate() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let code = std::fs::read_to_string(dir.join("src/lib.rs")).unwrap();
    for bad in ["rgb(", "rgba(", "std::fs", "std::process", "TcpStream", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "iyakki_netscan", "\"/proc", "\"/sys", "\"/dev"] {
        assert!(!code.contains(bad), "src/lib.rs contains `{bad}`: colours come from cx.colors(), the network only through the port");
    }
    let m = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    let mut in_deps = false;
    for l in m.lines() {
        if l.starts_with('[') {
            in_deps = l.trim() == "[dependencies]";
        } else if in_deps && l.starts_with("iyakki-") {
            assert!(l.starts_with("iyakki-ui-sdk") || l.starts_with("iyakki-sdk-tile = { path = \"../iyakki-sdk-tile\", optional = true }"), "Cargo.toml [dependencies] has `{l}`");
        }
    }
    let manifest = std::fs::read_to_string(dir.join("app.toml")).unwrap();
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"scan\"]"));
}

fn golden(name: &str, got: &str) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    let file = dir.join(format!("{name}.txt"));
    if std::env::var("IYAKKI_GOLDEN_WRITE").is_ok_and(|v| v == "1") {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&file, got).unwrap();
        return;
    }
    let Ok(want) = std::fs::read_to_string(&file) else {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&file, got).unwrap();
        eprintln!("wrote {}: read it and commit it", file.display());
        return;
    };
    assert_eq!(got, want, "the {name} frame changed; if you meant it, delete tests/golden and run the tests once, then read the diff");
}

#[test]
fn the_first_frames_match_their_golden_files_at_three_sizes() {
    for (name, w, h) in SIZES {
        golden(&format!("first-{name}"), &host_of(app(&MemScan::new()), w, h).record().to_text());
        let mem = MemScan::example();
        let mut a = app(&mem);
        ch(&mut a, 's');
        golden(&format!("running-{name}"), &host_of(a, w, h).record().to_text());
        let found = MemScan::example();
        let mut b = app(&found);
        ch(&mut b, 's');
        tick(&mut b);
        golden(&format!("found-{name}"), &host_of(b, w, h).record().to_text());
        let found2 = MemScan::example();
        let mut c = app(&found2);
        ch(&mut c, 's');
        tick(&mut c);
        assert!(c.press("192.168.7.6"));
        golden(&format!("machine-{name}"), &host_of(c, w, h).record().to_text());
        let dev = MemScan::new();
        dev.set_devices(vec![device("bb:bb:bb:bb:bb:09", false), device("aa:aa:aa:aa:aa:01", true)]);
        let mut d = app(&dev);
        ch(&mut d, 'd');
        golden(&format!("devices-{name}"), &host_of(d, w, h).record().to_text());
        let mut f = app(&MemScan::new());
        ch(&mut f, 't');
        golden(&format!("form-{name}"), &host_of(f, w, h).record().to_text());
    }
}

#[test]
fn the_skins_change_the_drawing_not_the_controls_and_every_skin_fits_the_pane() {
    use iyakki_ui_sdk::look::Chrome;
    use iyakki_ui_sdk::skin;
    let base = Look::default();
    let mut frames = Vec::new();
    for ch_ in [Chrome::Classic, Chrome::Futuristic, Chrome::Material] {
        let mem = MemScan::example();
        let mut a = app(&mem);
        ch(&mut a, 's');
        tick(&mut a);
        let look = skin::compose(&base, &base.theme, ch_);
        let mut h = Host::new(std::mem::replace(&mut *a, ScanApp::empty()), look, Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
        let l = h.record();
        for n in l.a11y() {
            assert!(n.rect.x >= 0.0 && n.rect.x + n.rect.w <= 800.5 && n.rect.y + n.rect.h <= 480.5, "{ch_:?}: `{}` leaves the pane", n.name);
        }
        golden(&format!("found-skin-{ch_:?}"), &l.to_text());
        frames.push((names_of(&l), l.to_text()));
    }
    assert_eq!(frames[0].0, frames[1].0, "the same controls under every skin");
    assert_eq!(frames[0].0, frames[2].0);
    assert_ne!(frames[0].1, frames[2].1, "Material draws differently");
}

// ---- the shared scroll harness over a long list of machines

#[test]
fn a_long_list_of_machines_scrolls_by_wheel_trackpad_finger_and_keys() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemScan::new();
    let mut a = app(&mem);
    mem.say(Ev::Started { hosts: 60, ports: 1 });
    for i in 0..60u8 {
        mem.say(Ev::Host(host(Ip::new(192, 168, 7, 10 + i), vec![Service::new(80, Kind::Web, "nginx")])));
    }
    mem.say(Ev::Finished { hosts: 60, services: 60, cancelled: false });
    ch(&mut a, 's');
    tick(&mut a);
    let mut h = host_of(a, 360, 740);
    h.record();
    let area = h.list_area();
    let s = check(&mut h.h, &Probe::new("the machine list", area).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end >= 1, "{s:?}");
}

/// F-SDK-7495 (F-SDK-284): the keyboard walk reaches every button and tab of SCAN. The key decision: the screen uses no Tab key of its own and
/// the walk is not offered while a text field is in focus, so its own letter and Enter keys still work. Added with the `wants_walk` line in `lib.rs`;
/// remove both together.
#[test]
fn the_keyboard_walk_reaches_every_button_and_tab() {
    let mem = MemScan::new();
    let mut a = app(&mem);
    let frame = a.record();
    let mut names: Vec<String> = Vec::new();
    for op in &frame.ops {
        if let iyakki_ui_sdk::list::Op::Hit(_, hit) = op {
            if matches!(hit.role, iyakki_ui_sdk::canvas::Role::Button | iyakki_ui_sdk::canvas::Role::Tab) && hit.state & iyakki_ui_sdk::canvas::Hit::DISABLED == 0 && !names.contains(&hit.name) {
                names.push(hit.name.clone());
            }
        }
    }
    assert!(!names.is_empty(), "the screen has buttons");
    let mut seen: Vec<String> = Vec::new();
    for _ in 0..names.len() * 2 + 2 {
        a.h.event(&UiEvent::Key(UiKey::Tab));
        if let Some(n) = a.h.walk_name() {
            seen.push(n);
        }
    }
    for n in &names {
        assert!(seen.contains(n), "the walk never reached `{n}`; it visited {seen:?}");
    }
}
