//! Which way to an instance (EXPERIMENTAL): through the VPN to home and on to any of the person's instances, or directly to one.
//!
//! The rules are pure: the network is the [`Net`] trait (is the tunnel up; who answers at this address and with which certificate), so
//! the same code runs against a fake in tests ([`fake::FakeNet`]), against answers collected by a phone shell, and later against a
//! real prober. Rules:
//! * An instance is only ever reached at an address whose certificate has the fingerprint learnt at pairing. An address that answers
//!   with another certificate is never used; it is reported ([`Route::wrong_pin`], [`RouteError::WrongPin`]). On a foreign network a
//!   stranger's device may sit at the home address, so a wrong certificate on one address does not stop the search on the others.
//! * [`Mode::VpnOnly`] never touches a direct address, not even to look (fail closed: with the tunnel down nothing is tried).
//!   [`Mode::DirectOnly`] never uses the tunnel. [`Mode::Auto`] tries the direct addresses first (the short way at home), then the VPN.
//! * Nothing fails silently: every refusal is a [`RouteError`] with a sentence that says what to do.

/// The person's choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Direct when the instance answers on this network, else through the VPN.
    Auto,
    /// Only through the VPN to home.
    VpnOnly,
    /// Only directly.
    DirectOnly,
}

/// The way a connection goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Via {
    Direct,
    Vpn,
}

/// The state of the VPN tunnel to home on this phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tunnel {
    Up,
    /// Set up, not connected.
    Down,
    /// No VPN to home was ever set up on this phone.
    NotSetUp,
}

/// What a look at an address gave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Probe {
    /// Something answered with a certificate of this SHA-256 fingerprint.
    Answered([u8; 32]),
    /// Nothing answered in time.
    Unreachable,
}

/// The network as the chooser sees it.
pub trait Net {
    fn tunnel(&self) -> Tunnel;
    /// Look at `addr` (`host:port`) the given way and say who answers. Must not send anything that identifies the phone.
    fn probe(&mut self, via: Via, addr: &str) -> Probe;
}

/// The most addresses of one kind that are tried for one instance.
pub const MAX_CANDIDATES: usize = 4;

/// One paired instance as the phone remembers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Instance {
    pub id: [u8; 8],
    pub name: String,
    /// SHA-256 of the instance's certificate, learnt at pairing.
    pub pin: [u8; 32],
    /// Addresses on a network the phone may be on itself.
    pub direct: Vec<String>,
    /// Addresses inside the home network, reachable only through the VPN.
    pub vpn: Vec<String>,
}

/// The way that was chosen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Route {
    pub via: Via,
    pub addr: String,
    /// Addresses that answered with another certificate on the way here. They were not used; the screen says so.
    pub wrong_pin: Vec<(Via, String)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteError {
    /// The instance has no address for the chosen mode.
    NothingToTry(Mode),
    /// The VPN to home is set up but not connected, and no other way worked or was allowed.
    VpnDown,
    /// No VPN to home is set up on this phone, and no other way worked or was allowed.
    VpnNotSetUp,
    /// Something answered, but with another certificate, and no address answered with the right one.
    WrongPin(Vec<(Via, String)>),
    /// Nothing answered at any of the addresses that were tried.
    Unreachable { tried: usize },
}

impl RouteError {
    /// The sentence a screen shows.
    pub fn sentence(&self) -> String {
        match self {
            RouteError::NothingToTry(Mode::VpnOnly) => "This computer has no address inside the home network yet. Pair it again at home, or choose Automatic.".into(),
            RouteError::NothingToTry(_) => "This computer has no address to connect to. Pair it again.".into(),
            RouteError::VpnDown => "The VPN to home is off. Turn it on, then try again.".into(),
            RouteError::VpnNotSetUp => "This computer is not on this network, and no VPN to home is set up on this phone.".into(),
            RouteError::WrongPin(seen) => format!("Something answered at {} but it is not this computer (the certificate is different). Nothing was sent to it. If the computer was set up again, pair it again.", seen.iter().map(|(_, a)| a.as_str()).collect::<Vec<_>>().join(", ")),
            RouteError::Unreachable { tried } => format!("The computer did not answer ({tried} address{} tried). Is it on, and on this network?", if *tried == 1 { "" } else { "es" }),
        }
    }
}

/// Look at up to [`MAX_CANDIDATES`] addresses in order; the first that answers with the instance's certificate wins.
fn look(inst: &Instance, via: Via, addrs: &[String], net: &mut dyn Net, wrong: &mut Vec<(Via, String)>, tried: &mut usize) -> Option<String> {
    for addr in addrs.iter().take(MAX_CANDIDATES) {
        *tried += 1;
        match net.probe(via, addr) {
            Probe::Answered(pin) if pin == inst.pin => return Some(addr.clone()),
            Probe::Answered(_) => wrong.push((via, addr.clone())),
            Probe::Unreachable => {}
        }
    }
    None
}

/// Choose the way to `inst`. See the module text for the rules.
pub fn choose(mode: Mode, inst: &Instance, net: &mut dyn Net) -> Result<Route, RouteError> {
    let mut wrong: Vec<(Via, String)> = Vec::new();
    let mut tried = 0usize;
    let want_direct = mode != Mode::VpnOnly;
    let want_vpn = mode != Mode::DirectOnly;
    if (!want_direct || inst.direct.is_empty()) && (!want_vpn || inst.vpn.is_empty()) {
        return Err(RouteError::NothingToTry(mode));
    }
    if want_direct {
        if let Some(addr) = look(inst, Via::Direct, &inst.direct, net, &mut wrong, &mut tried) {
            return Ok(Route { via: Via::Direct, addr, wrong_pin: wrong });
        }
    }
    let mut vpn_state = None;
    if want_vpn && !inst.vpn.is_empty() {
        let state = net.tunnel();
        vpn_state = Some(state);
        if state == Tunnel::Up {
            if let Some(addr) = look(inst, Via::Vpn, &inst.vpn, net, &mut wrong, &mut tried) {
                return Ok(Route { via: Via::Vpn, addr, wrong_pin: wrong });
            }
        }
    }
    // the most useful reason first: a wrong certificate is the one the person must know about
    if !wrong.is_empty() {
        return Err(RouteError::WrongPin(wrong));
    }
    match vpn_state {
        Some(Tunnel::Down) => Err(RouteError::VpnDown),
        Some(Tunnel::NotSetUp) => Err(RouteError::VpnNotSetUp),
        _ => Err(RouteError::Unreachable { tried }),
    }
}

/// The way to each of the person's instances, for the list the phone shows ("any of my computers"). One entry per instance, in order.
pub fn survey(mode: Mode, instances: &[Instance], net: &mut dyn Net) -> Vec<([u8; 8], Result<Route, RouteError>)> {
    instances.iter().map(|i| (i.id, choose(mode, i, net))).collect()
}

/// A network made of a table, for tests here and in other crates, and for a shell that looked at the addresses itself and hands the
/// answers in. Not behind `cfg(test)` on purpose.
pub mod fake {
    use super::{Net, Probe, Tunnel, Via};

    #[derive(Debug, Clone)]
    pub struct FakeNet {
        pub tunnel: Tunnel,
        /// Who answers where. An address that is not listed does not answer.
        pub answers: Vec<(Via, String, [u8; 32])>,
        /// Every look that was made, in order.
        pub log: Vec<(Via, String)>,
    }

    impl FakeNet {
        pub fn new(tunnel: Tunnel) -> FakeNet {
            FakeNet { tunnel, answers: Vec::new(), log: Vec::new() }
        }
        pub fn answer(mut self, via: Via, addr: &str, pin: [u8; 32]) -> FakeNet {
            self.answers.push((via, addr.to_string(), pin));
            self
        }
    }

    impl Net for FakeNet {
        fn tunnel(&self) -> Tunnel {
            self.tunnel
        }
        fn probe(&mut self, via: Via, addr: &str) -> Probe {
            self.log.push((via, addr.to_string()));
            // through the tunnel only an address of the home network answers, and only while the tunnel is up
            if via == Via::Vpn && self.tunnel != Tunnel::Up {
                return Probe::Unreachable;
            }
            self.answers.iter().find(|(v, a, _)| *v == via && a == addr).map_or(Probe::Unreachable, |(_, _, pin)| Probe::Answered(*pin))
        }
    }
}
