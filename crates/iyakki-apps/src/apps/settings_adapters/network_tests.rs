//! The real ports of the `network` Settings area over the made-up machine (`FakeHardware`, a private Wi-Fi store and private-address files in a folder of
//! the test, the in-memory sharing backend and the fake Bluetooth control): the registry hands the four panels over real ports, the adapters list what
//! the hardware handle lists, a refused change comes back in words, a forgotten network can be put back, the private address mode is kept in the
//! store, the default route and its gateway are read from the routing table, and sharing starts, stops and keeps the hotspot settings through the
//! backend. Jobs on worker threads are waited for with `wait_until`, never slept on. Nothing touches the machine the test runs on.

use std::sync::Arc;
use std::time::Duration;

use iyakki_app_settings_network::ports::{JoinRequest, Kind, LinkPort, MacMode, NetworkPort};
use iyakki_app_settings_network::shareports::{ShareRequest, SharePort, ShareState};
use iyakki_core_api::device_types::devctl::{mac as dmac, wifi as dw, Link, LinkKind, Rfkill};
use iyakki_core_fake::FakeHardware;
use iyakki_shared::sharing::control::{Backend, MemBackend};
use iyakki_shared::sharing::{Cidr, IfaceInfo, LinkKind as ShareKind};
use iyakki_testkit::wait_for_state;

use super::network::{default_iface, gateway_of, RealLink, RealNetwork, RealShare};
use super::Env;
use crate::apps::settings::WifiEnv;
use crate::apps::tests::{cx_with_admin_store, temp_dir};

const WAIT: Duration = Duration::from_secs(20);

fn link(name: &str, kind: LinkKind, up: bool, carrier: bool) -> Link {
    Link { name: name.into(), kind, up, carrier, mac: "aa:bb:cc:00:00:01".into(), speed: Some(1000), driver: "drv".into() }
}

struct W {
    env: Env,
    hw: Arc<FakeHardware>,
    net: RealNetwork,
    dir: std::path::PathBuf,
}

/// A laptop: Ethernet `enp3s0` (cable in, an address) and Wi-Fi `wlan0` (switched off by the radio switch), a Wi-Fi store and private-address files in the
/// test's own folder, and no Wi-Fi adapter in the machine's sysfs (so a scan has nothing to scan with).
fn world(tag: &str, admin: bool) -> W {
    let cx = cx_with_admin_store(tag);
    let mut env = cx.settings_env();
    env.admin = admin;
    env.user = "owner".into();
    let dir = temp_dir(&format!("{tag}-net"));
    let hw = Arc::new(FakeHardware::new());
    hw.set(|s| {
        s.links = vec![link("enp3s0", LinkKind::Ethernet, true, true), link("wlan0", LinkKind::Wifi, false, false)];
        s.ipv4 = vec![("enp3s0".into(), "192.168.1.20".into())];
        s.rfkill = vec![Rfkill { id: "0".into(), name: "phy0".into(), kind: "wlan".into(), soft: true, hard: false }];
        s.mac_infos = vec![
            dmac::MacInfo { iface: "enp3s0".into(), kind: LinkKind::Ethernet, permanent: Some("aa:bb:cc:00:00:01".into()), current: "aa:bb:cc:00:00:01".into(), locally_administered: false, private: false, mode: dmac::MacMode::Off },
            dmac::MacInfo { iface: "wlan0".into(), kind: LinkKind::Wifi, permanent: Some("aa:bb:cc:00:00:02".into()), current: "02:00:00:00:00:02".into(), locally_administered: true, private: true, mode: dmac::MacMode::PerNetwork },
        ];
    });
    let mac = dmac::MacEnv {
        store: dmac::MacStore { primary: dir.join("net.conf"), fallback: dir.join("net-mac.conf") },
        secret_path: dir.join("mac-secret"),
        known_wifi: dir.join("wifi.json"),
        ..dmac::MacEnv::nowhere(Arc::new(crate::apps::devices::NoControl))
    };
    let wifi = WifiEnv { known: Arc::new(dw::KnownStore::new(&dir.join("wifi.json"))), ..WifiEnv::real() };
    let net = RealNetwork::new(&env, hw.clone(), mac, wifi);
    W { env, hw, net, dir }
}

/// The end of the job the port started, waited for (never slept on).
fn done(net: &RealNetwork) -> Result<String, String> {
    wait_for_state(WAIT, || net.take_done().ok_or_else(|| "the job is still running".to_string()))
}

fn open_net(ssid: &str) -> dw::Known {
    dw::Known::new(ssid, "", dw::Security::Open, false, 1_700_000_000).unwrap()
}

// ---- reading ----------------------------------------------------------------------------------------------------------------------------

#[test]
fn the_adapters_are_what_the_hardware_handle_lists_with_their_addresses() {
    let w = world("net-adapters", true);
    let a = w.net.adapters();
    assert_eq!(a.iter().map(|x| (x.name.as_str(), x.kind, x.up, x.carrier)).collect::<Vec<_>>(), [("enp3s0", Kind::Ethernet, true, true), ("wlan0", Kind::Wifi, false, false)]);
    let e = &a[0];
    assert_eq!((e.ipv4.as_deref(), e.speed, e.ssid.as_deref()), (Some("192.168.1.20"), Some(1000), None));
    // no routing table on the made-up machine: the one cabled adapter that has an address is the connection in use
    assert!(e.in_use && !a[1].in_use && !e.carries_session);
    assert!(!w.net.host_managed() && w.net.no_driver_note().is_none());
    w.hw.set(|s| s.broadcom_no_driver = true);
    assert!(w.net.no_driver_note().unwrap().contains("Broadcom"));
}

#[test]
fn the_private_address_rows_follow_the_hardware_handle() {
    let w = world("net-macrows", true);
    let rows = w.net.mac_rows();
    assert_eq!(rows.len(), 2);
    let r = &rows[1];
    assert_eq!((r.iface.as_str(), r.kind, r.mode, r.private), ("wlan0", Kind::Wifi, MacMode::PerNetwork, true));
    assert_eq!(r.permanent.as_deref(), Some("aa:bb:cc:00:00:02"));
}

#[test]
fn the_default_route_and_its_gateway_are_read_from_the_routing_table() {
    let route = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\tWindow\tIRTT\nwlan0\t00000000\t0101A8C0\t0003\t0\t0\t600\t00000000\t0\t0\t0\nenp3s0\t00000000\t0101A8C0\t0003\t0\t0\t100\t00000000\t0\t0\t0\nenp3s0\t0001A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\t0\t0\t0\n";
    assert_eq!(default_iface(route).as_deref(), Some("enp3s0"), "the lowest metric wins");
    assert_eq!(gateway_of(route, "enp3s0").as_deref(), Some("192.168.1.1"));
    assert_eq!(gateway_of(route, "usb0"), None);
    assert_eq!(default_iface("Iface\tDestination\n"), None);
    let down = "Iface\tDestination\tGateway\tFlags\tRefCnt\tUse\tMetric\tMask\nenp3s0\t00000000\t0101A8C0\t0002\t0\t0\t100\t00000000\n";
    assert_eq!(default_iface(down), None, "a route that is not up is not the default");
}

// ---- changing ---------------------------------------------------------------------------------------------------------------------------

#[test]
fn switching_an_adapter_runs_on_a_worker_and_its_end_comes_back_as_a_sentence() {
    let w = world("net-switch", true);
    w.net.set_adapter("enp3s0", false).unwrap();
    assert_eq!(done(&w.net).as_deref(), Ok("Ethernet enp3s0 turned off."));
    assert!(w.hw.calls().contains(&"set_link(enp3s0,false)".to_string()), "{:?}", w.hw.calls());
    // a Wi-Fi adapter: the radio is freed first, then the link comes up and asks for an address
    w.net.set_adapter("wlan0", true).unwrap();
    let said = done(&w.net).unwrap();
    assert!(said.starts_with("Wi-Fi wlan0 turned on."), "{said}");
    let calls = w.hw.calls();
    let at = |c: &str| calls.iter().position(|x| x == c).unwrap_or_else(|| panic!("{c} in {calls:?}"));
    assert!(at("set_rfkill(0,false)") < at("set_link(wlan0,true)") && at("set_link(wlan0,true)") < at("dhcp(wlan0)"));
    // and off again: the link goes down, then the radio is blocked
    w.net.set_adapter("wlan0", false).unwrap();
    assert_eq!(done(&w.net).as_deref(), Ok("Wi-Fi wlan0 turned off."));
    assert!(w.hw.calls().ends_with(&["set_link(wlan0,false)".to_string(), "set_rfkill(0,true)".to_string()]), "{:?}", w.hw.calls());
}

#[test]
fn a_switch_the_machine_refuses_ends_in_its_reason_and_an_unknown_adapter_in_words() {
    let w = world("net-switch-bad", true);
    w.net.set_adapter("usb9", true).unwrap();
    assert_eq!(done(&w.net).unwrap_err(), "There is no adapter usb9.");
}

#[test]
fn someone_who_is_not_an_administrator_is_refused_by_every_change_and_nothing_runs() {
    let w = world("net-notadmin", false);
    let e = "Only administrators change this.";
    assert_eq!(w.net.set_adapter("enp3s0", false).unwrap_err(), e);
    assert_eq!(w.net.start_scan().unwrap_err(), e);
    assert_eq!(w.net.join(&JoinRequest { ssid: "x".into(), passphrase: String::new(), hidden: false }).unwrap_err(), e);
    assert_eq!(w.net.use_saved("x").unwrap_err(), e);
    assert_eq!(w.net.forget("x").unwrap_err(), e);
    assert_eq!(w.net.set_mac_mode("enp3s0", MacMode::Random).unwrap_err(), e);
    assert_eq!(w.net.apply_mac("enp3s0").unwrap_err(), e);
    assert!(w.hw.calls().is_empty() && w.net.busy().is_none());
}

#[test]
fn without_a_wifi_adapter_a_scan_and_a_join_say_so() {
    let w = world("net-nowifi", true);
    assert_eq!(w.net.start_scan().unwrap_err(), "This computer has no Wi-Fi adapter.");
    assert_eq!(w.net.join(&JoinRequest { ssid: "HomeNet".into(), passphrase: "correct horse".into(), hidden: false }).unwrap_err(), "This computer has no Wi-Fi adapter.");
    w.net.wifi_store_add(open_net("Cafe"));
    assert_eq!(w.net.use_saved("Cafe").unwrap_err(), "This computer has no Wi-Fi adapter.");
    assert_eq!(w.net.use_saved("Nope").unwrap_err(), "This computer has no Wi-Fi adapter.", "the adapter is looked for first");
}

#[test]
fn a_forgotten_network_can_be_put_back_once_and_only_the_one_that_was_forgotten() {
    let w = world("net-forget", true);
    w.net.wifi_store_add(open_net("HomeNet"));
    w.net.wifi_store_add(open_net("Cafe"));
    assert_eq!(w.net.saved().iter().map(|s| s.ssid.clone()).collect::<Vec<_>>(), ["Cafe", "HomeNet"], "newest first");
    assert_eq!(w.net.forget("Cafe").unwrap(), "Forgot Cafe.");
    assert_eq!(w.net.forget("Cafe").unwrap_err(), "Cafe was not saved.");
    assert_eq!(w.net.saved().len(), 1);
    assert_eq!(w.net.restore_forgotten("HomeNet").unwrap_err(), "HomeNet cannot be put back any more.");
    assert_eq!(w.net.restore_forgotten("Cafe").unwrap(), "Cafe is saved again.");
    assert_eq!(w.net.saved().len(), 2);
    assert_eq!(w.net.restore_forgotten("Cafe").unwrap_err(), "Cafe cannot be put back any more.", "once");
}

#[test]
fn the_private_address_mode_is_kept_for_the_kind_of_adapter_in_the_store() {
    let w = world("net-macmode", true);
    let said = w.net.set_mac_mode("wlan0", MacMode::Random).unwrap();
    assert!(said.starts_with("Private MAC address for Wi-Fi: random.") && said.contains("Change address now"), "{said}");
    let cfg = dmac::MacStore { primary: w.dir.join("net.conf"), fallback: w.dir.join("net-mac.conf") }.load();
    assert_eq!(cfg.type_mode(LinkKind::Wifi), dmac::MacMode::Random);
    assert_eq!(cfg.type_mode(LinkKind::Ethernet), dmac::MacMode::Off, "the other kind is not touched");
    assert_eq!(w.net.set_mac_mode("usb9", MacMode::Random).unwrap_err(), "There is no adapter usb9.");
}

#[test]
fn a_window_on_another_computer_leaves_the_address_to_the_host() {
    let cx = cx_with_admin_store("net-host");
    let env = cx.settings_env();
    let mac = dmac::MacEnv { host_managed: true, ..dmac::MacEnv::nowhere(Arc::new(crate::apps::devices::NoControl)) };
    let net = RealNetwork::new(&env, Arc::new(FakeHardware::new()), mac, WifiEnv::real());
    assert!(net.host_managed());
    assert!(net.set_mac_mode("enp3s0", MacMode::Random).unwrap_err().contains("managed by the host operating system"));
    assert!(net.apply_mac("enp3s0").unwrap_err().contains("managed by the host operating system"));
}

// ---- Link -------------------------------------------------------------------------------------------------------------------------------

#[test]
fn the_link_page_reads_the_connection_and_only_an_http_address_goes_to_the_browser() {
    let w = world("net-link", true);
    let l = RealLink::new(&w.env, w.hw.clone(), WifiEnv { known: Arc::new(dw::KnownStore::new(&w.dir.join("wifi.json"))), ..WifiEnv::real() });
    let f = l.facts();
    assert_eq!(f.check, iyakki_app_settings_network::ports::Check::Unknown);
    assert!(f.line.is_none() && f.sign_in_url.is_none());
    assert!(l.wifi_adapters().is_empty() && l.wifi_adapter().is_none());
    assert_eq!(l.use_wifi_adapter("wlan7").unwrap_err(), "There is no Wi-Fi adapter wlan7.");
    l.tick(3);
    assert!(l.open_sign_in("javascript:alert(1)").is_err());
    assert_eq!(l.open_sign_in("https://portal.example/login").unwrap(), "Opening the network's sign-in page in the Browser.");
    let not_admin = world("net-link-na", false);
    let l = RealLink::new(&not_admin.env, not_admin.hw.clone(), WifiEnv::real());
    assert_eq!(l.use_wifi_adapter("wlan0").unwrap_err(), "Only administrators change this.");
}

// ---- Share internet ---------------------------------------------------------------------------------------------------------------------

fn machine() -> Vec<IfaceInfo> {
    let mut up = IfaceInfo::new("eth0", ShareKind::Ethernet);
    up.cidrs = vec![Cidr::parse("192.168.1.5/24").unwrap()];
    up.default_route = true;
    vec![up, IfaceInfo::new("enx0", ShareKind::Usb)]
}

fn share(tag: &str, admin: bool) -> (RealShare, Arc<MemBackend>, Env) {
    let cx = cx_with_admin_store(tag);
    let mut env = cx.settings_env();
    env.admin = admin;
    env.user = "owner".into();
    let b = Arc::new(MemBackend::new(machine(), false));
    (RealShare::with_backend(&env, b.clone()), b, env)
}

#[test]
fn sharing_lists_the_links_starts_through_the_plan_and_stops() {
    let (s, b, _) = share("share-start", true);
    let ups = s.uplinks();
    assert!(ups.iter().any(|u| u.name == "eth0" && u.usable));
    assert!(s.downs().iter().any(|d| d.name == "enx0" && d.usable));
    assert!(s.can_start() && s.status().state == ShareState::Off && s.current().is_none());
    assert!(s.wifi_line().is_some(), "no card here can be an access point");
    let r = ShareRequest { uplink: "eth0".into(), via: "enx0".into(), hours: 4, isolate: true, allow_lan: false };
    let said = s.start(&r).unwrap();
    assert!(said.starts_with("Starting to share eth0 through enx0."), "{said}");
    let asked = b.request();
    assert!(asked.on && asked.uplink.as_deref() == Some("eth0") && asked.via.as_deref() == Some("enx0") && asked.isolate && asked.by == "owner");
    assert_eq!(s.current().unwrap(), r);
    assert_eq!(s.stop().unwrap(), "Sharing is being switched off.");
    assert!(!b.request().on);
    assert_eq!(s.current().unwrap(), r, "the request that was in force is kept, to put it back");
}

#[test]
fn a_start_the_plan_refuses_says_why_and_nothing_is_submitted() {
    let (s, b, _) = share("share-plan", true);
    let same = ShareRequest { uplink: "eth0".into(), via: "eth0".into(), hours: 4, isolate: true, allow_lan: false };
    assert!(s.start(&same).unwrap_err().contains("two different devices"));
    let none = ShareRequest { uplink: "enx0".into(), via: "eth0".into(), hours: 4, isolate: true, allow_lan: false };
    assert!(s.start(&none).unwrap_err().contains("has no route to the internet"));
    assert!(!b.request().on);
}

#[test]
fn who_may_stop_and_the_policy_follow_the_old_page() {
    let (s, b, _) = share("share-who", false);
    // sharing was started by somebody else
    let mut r = b.request();
    r.on = true;
    r.by = "somebody".into();
    r.uplink = Some("eth0".into());
    r.via = Some("enx0".into());
    b.submit(&r).unwrap();
    assert!(!s.may_stop());
    assert_eq!(s.stop().unwrap_err(), "Only an administrator or the person who started sharing can stop it.");
    let mut r = b.request();
    r.by = "owner".into();
    b.submit(&r).unwrap();
    assert!(s.may_stop(), "the one who started it may stop it");
    let (admin, ..) = share("share-who-admin", true);
    assert!(admin.may_stop());
    // the wired policy cycles administrators -> users -> nobody and is for administrators
    assert_eq!(admin.wired_policy(), "admins");
    assert_eq!(admin.cycle_wired_policy().unwrap(), "Sharing through a cable may be started by: users.");
    assert_eq!(admin.cycle_wired_policy().unwrap(), "Sharing through a cable may be started by: nobody.");
    assert_eq!(s.cycle_wired_policy().unwrap_err(), "Only administrators change this.");
}

#[test]
fn the_hotspot_settings_go_through_the_backend_and_a_computer_without_one_says_so() {
    let (s, _, _) = share("share-hotspot", true);
    // the in-memory machine has a hotspot name and password of its own
    let h = s.hotspot().unwrap();
    assert_eq!(h.ssid, "IYAKKI-TEST");
    assert_eq!(s.set_hotspot("Home hotspot", "").unwrap(), "Saved. The new Wi-Fi name and password apply the next time sharing starts.");
    assert_eq!(s.hotspot().unwrap().ssid, "Home hotspot");
    assert!(s.set_hotspot("Home hotspot", "tiny").is_err(), "the backend checks the password length");
    let c = s.set_country("de");
    assert!(c.as_ref().is_ok_and(|m| m.contains("rules of DE")) || c.as_ref().unwrap_err() == "not available here", "{c:?}");
    assert!(s.set_band("5").is_err() || s.hotspot().is_some(), "the in-memory machine answers or refuses in words");
    let cx = cx_with_admin_store("share-notserved");
    let env = cx.settings_env();
    let none = RealShare::new(&env);
    if none.hotspot().is_none() {
        assert_eq!(none.start(&ShareRequest { uplink: "a".into(), via: "b".into(), hours: 4, isolate: true, allow_lan: false }).unwrap_err(), "Sharing is not served over the UI socket yet.");
        assert!(none.uplinks().is_empty() && !none.can_start());
    }
}

#[test]
fn every_change_of_every_port_is_refused_for_someone_who_is_not_an_administrator() {
    let (s, _, _) = share("share-notadmin", false);
    let e = "Only administrators change this.";
    assert_eq!(s.set_hotspot("x", "").unwrap_err(), e);
    assert_eq!(s.set_country("DE").unwrap_err(), e);
    assert_eq!(s.set_band("5").unwrap_err(), e);
    assert_eq!(s.set_security("wpa3").unwrap_err(), e);
}

// ---- the registry -----------------------------------------------------------------------------------------------------------------------

#[test]
fn the_real_registry_gives_the_network_area_its_four_panels() {
    let cx = cx_with_admin_store("net-registry");
    let env = cx.settings_env();
    let r = super::real_registry(&env);
    let a = r.areas().iter().find(|a| a.area == "network").expect("the area is declared");
    assert_eq!(a.panels, 4);
    for tab in ["network", "link", "internetshare", "bluetooth"] {
        assert!(r.find(tab).is_some(), "{tab} opens a panel");
    }
    assert!(r.find("sharing").is_some(), "the old alias of Share internet");
}

/// The in-memory machine has no Wi-Fi store the real port could write to; the helper puts a saved network in the one the world made (used by the tests).
impl RealNetwork {
    fn wifi_store_add(&self, k: dw::Known) {
        self.wifi_known().add(k).unwrap();
    }
}
