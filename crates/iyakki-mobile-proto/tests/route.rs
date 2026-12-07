//! The choice between the VPN and a direct connection, on a fake network.
use iyakki_mobile_proto::route::fake::FakeNet;
use iyakki_mobile_proto::route::*;

const PIN: [u8; 32] = [7; 32];
const OTHER: [u8; 32] = [9; 32];
const LAN: &str = "192.168.1.20:8443";
const NAME: &str = "iyakki-box.local:8443";
const HOME: &str = "10.77.0.2:8443";

fn inst() -> Instance {
    Instance { id: [1; 8], name: "Study".into(), pin: PIN, direct: vec![LAN.into(), NAME.into()], vpn: vec![HOME.into()] }
}

fn vias(net: &FakeNet) -> Vec<Via> {
    net.log.iter().map(|(v, _)| *v).collect()
}

#[test]
fn at_home_automatic_goes_directly_and_never_looks_at_the_vpn() {
    let mut net = FakeNet::new(Tunnel::Up).answer(Via::Direct, LAN, PIN).answer(Via::Vpn, HOME, PIN);
    assert_eq!(choose(Mode::Auto, &inst(), &mut net), Ok(Route { via: Via::Direct, addr: LAN.into(), wrong_pin: vec![] }));
    assert_eq!(net.log, [(Via::Direct, LAN.to_string())]);
    // the second direct address is used when the first is silent
    let mut net = FakeNet::new(Tunnel::NotSetUp).answer(Via::Direct, NAME, PIN);
    assert_eq!(choose(Mode::Auto, &inst(), &mut net).unwrap().addr, NAME);
}

#[test]
fn away_from_home_automatic_goes_through_the_vpn() {
    let mut net = FakeNet::new(Tunnel::Up).answer(Via::Vpn, HOME, PIN);
    assert_eq!(choose(Mode::Auto, &inst(), &mut net), Ok(Route { via: Via::Vpn, addr: HOME.into(), wrong_pin: vec![] }));
    assert_eq!(vias(&net), [Via::Direct, Via::Direct, Via::Vpn], "direct first, then the tunnel");
}

#[test]
fn vpn_only_never_touches_a_direct_address_and_fails_closed() {
    // the instance would answer directly: VPN only still does not look there
    let mut net = FakeNet::new(Tunnel::Down).answer(Via::Direct, LAN, PIN);
    assert_eq!(choose(Mode::VpnOnly, &inst(), &mut net), Err(RouteError::VpnDown));
    assert!(net.log.is_empty(), "nothing was looked at: {:?}", net.log);
    let mut net = FakeNet::new(Tunnel::NotSetUp).answer(Via::Direct, LAN, PIN);
    assert_eq!(choose(Mode::VpnOnly, &inst(), &mut net), Err(RouteError::VpnNotSetUp));
    assert!(net.log.is_empty());
    let mut net = FakeNet::new(Tunnel::Up).answer(Via::Direct, LAN, PIN).answer(Via::Vpn, HOME, PIN);
    assert_eq!(choose(Mode::VpnOnly, &inst(), &mut net).unwrap().via, Via::Vpn);
    assert_eq!(vias(&net), [Via::Vpn]);
    // tunnel up, home silent
    let mut net = FakeNet::new(Tunnel::Up);
    assert_eq!(choose(Mode::VpnOnly, &inst(), &mut net), Err(RouteError::Unreachable { tried: 1 }));
}

#[test]
fn direct_only_never_uses_the_tunnel() {
    let mut net = FakeNet::new(Tunnel::Up).answer(Via::Vpn, HOME, PIN);
    assert_eq!(choose(Mode::DirectOnly, &inst(), &mut net), Err(RouteError::Unreachable { tried: 2 }));
    assert_eq!(vias(&net), [Via::Direct, Via::Direct]);
    let mut net = FakeNet::new(Tunnel::Down).answer(Via::Direct, LAN, PIN);
    assert_eq!(choose(Mode::DirectOnly, &inst(), &mut net).unwrap().via, Via::Direct);
}

#[test]
fn an_address_with_another_certificate_is_never_used() {
    // a stranger's device sits at the home address on this network; the tunnel reaches the real one
    let mut net = FakeNet::new(Tunnel::Up).answer(Via::Direct, LAN, OTHER).answer(Via::Vpn, HOME, PIN);
    let r = choose(Mode::Auto, &inst(), &mut net).unwrap();
    assert_eq!((r.via, r.addr.as_str()), (Via::Vpn, HOME));
    assert_eq!(r.wrong_pin, [(Via::Direct, LAN.to_string())], "the screen is told about it");
    // nothing right answers: the wrong certificate is the reason given, before 'VPN is off'
    let mut net = FakeNet::new(Tunnel::Down).answer(Via::Direct, LAN, OTHER);
    assert_eq!(choose(Mode::Auto, &inst(), &mut net), Err(RouteError::WrongPin(vec![(Via::Direct, LAN.to_string())])));
    // also through the tunnel
    let mut net = FakeNet::new(Tunnel::Up).answer(Via::Vpn, HOME, OTHER);
    assert_eq!(choose(Mode::VpnOnly, &inst(), &mut net), Err(RouteError::WrongPin(vec![(Via::Vpn, HOME.to_string())])));
    // a wrong one first and the right one second: the right one is used, the wrong one reported
    let mut net = FakeNet::new(Tunnel::NotSetUp).answer(Via::Direct, LAN, OTHER).answer(Via::Direct, NAME, PIN);
    let r = choose(Mode::DirectOnly, &inst(), &mut net).unwrap();
    assert_eq!((r.addr.as_str(), r.wrong_pin.len()), (NAME, 1));
}

#[test]
fn every_failure_says_what_is_wrong_and_what_to_do() {
    let silent = |t| FakeNet::new(t);
    assert_eq!(choose(Mode::Auto, &inst(), &mut silent(Tunnel::Down)), Err(RouteError::VpnDown));
    assert_eq!(choose(Mode::Auto, &inst(), &mut silent(Tunnel::NotSetUp)), Err(RouteError::VpnNotSetUp));
    assert_eq!(choose(Mode::Auto, &inst(), &mut silent(Tunnel::Up)), Err(RouteError::Unreachable { tried: 3 }));
    let mut no_vpn = inst();
    no_vpn.vpn.clear();
    assert_eq!(choose(Mode::Auto, &no_vpn, &mut silent(Tunnel::Down)), Err(RouteError::Unreachable { tried: 2 }), "an instance without a home address is not blamed on the VPN");
    assert_eq!(choose(Mode::VpnOnly, &no_vpn, &mut silent(Tunnel::Up)), Err(RouteError::NothingToTry(Mode::VpnOnly)));
    let mut no_direct = inst();
    no_direct.direct.clear();
    assert_eq!(choose(Mode::DirectOnly, &no_direct, &mut silent(Tunnel::Up)), Err(RouteError::NothingToTry(Mode::DirectOnly)));
    for e in [RouteError::NothingToTry(Mode::VpnOnly), RouteError::NothingToTry(Mode::Auto), RouteError::VpnDown, RouteError::VpnNotSetUp, RouteError::WrongPin(vec![(Via::Direct, LAN.into())]), RouteError::Unreachable { tried: 1 }, RouteError::Unreachable { tried: 3 }] {
        let s = e.sentence();
        assert!(s.len() > 30 && (s.ends_with('.') || s.ends_with('?')), "{s}");
    }
    assert!(RouteError::WrongPin(vec![(Via::Direct, LAN.into())]).sentence().contains(LAN));
    assert!(RouteError::Unreachable { tried: 1 }.sentence().contains("1 address tried"));
    assert!(RouteError::Unreachable { tried: 3 }.sentence().contains("3 addresses tried"));
}

#[test]
fn the_number_of_addresses_tried_is_bounded() {
    let mut many = inst();
    many.direct = (0..50).map(|i| format!("192.168.1.{i}:8443")).collect();
    many.vpn = (0..50).map(|i| format!("10.77.0.{i}:8443")).collect();
    let mut net = FakeNet::new(Tunnel::Up);
    assert_eq!(choose(Mode::Auto, &many, &mut net), Err(RouteError::Unreachable { tried: 2 * MAX_CANDIDATES }));
    assert_eq!(net.log.len(), 2 * MAX_CANDIDATES);
}

#[test]
fn through_the_vpn_each_of_the_persons_instances_gets_its_own_answer() {
    let study = inst();
    let lab = Instance { id: [2; 8], name: "Lab".into(), pin: [3; 32], direct: vec!["192.168.1.30:8443".into()], vpn: vec!["10.77.0.3:8443".into()] };
    let attic = Instance { id: [3; 8], name: "Attic".into(), pin: [4; 32], direct: vec![], vpn: vec!["10.77.0.4:8443".into()] };
    let mut net = FakeNet::new(Tunnel::Up).answer(Via::Vpn, HOME, PIN).answer(Via::Vpn, "10.77.0.3:8443", [3; 32]);
    let got = survey(Mode::Auto, &[study, lab, attic], &mut net);
    assert_eq!(got.len(), 3);
    assert_eq!(got[0], ([1; 8], Ok(Route { via: Via::Vpn, addr: HOME.into(), wrong_pin: vec![] })));
    assert_eq!(got[1].1.as_ref().unwrap().addr, "10.77.0.3:8443");
    assert_eq!(got[2], ([3; 8], Err(RouteError::Unreachable { tried: 1 })));
    // one instance's certificate at another instance's address is a wrong certificate, not a way in
    let mut swapped = FakeNet::new(Tunnel::Up).answer(Via::Vpn, HOME, [3; 32]);
    assert!(matches!(choose(Mode::VpnOnly, &inst(), &mut swapped), Err(RouteError::WrongPin(_))));
}
