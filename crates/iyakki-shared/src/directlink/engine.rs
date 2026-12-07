//! The direct-link engine as ONE object with words in and plain outputs out (KI-1097, `direct_link_b8`).
//!
//! The pages of Settings used to hold the machine itself ([`Env`]: raw ARP and UDP sockets, the Thunderbolt key store, the pairing call) and ran the
//! checks over it. In the split the screen program must not: it asks a [`LinkEngine`] and gets the outputs (the check list, a note, the speed, the
//! settings). [`EnvEngine`] is the engine over a machine (the core's real one, or [`super::fake::FakeEnv`] in tests); the UI program's end is
//! `RemoteLinkEngine` of `iyakki-ui-rpc`, which asks the core. The report a person's authorize, pair or speed acts on is the engine's OWN last
//! check, never one a screen sends, and no Thunderbolt key, pairing code or socket crosses this trait.

use std::sync::{Arc, Mutex, PoisonError};

use serde::{Deserialize, Serialize};

use super::checks::{self, Action, Check, Report, Speed, State, TITLES};
use super::{Config, Env, NetIf, Peer, SpeedSample, Transport};

/// The longest pairing code the engine hands on (the codes of the developer mode are a few words or digits).
pub const MAX_CODE_CHARS: usize = 64;

/// What a page asks of the direct link. Every call is blocking (the pages run them on a worker thread).
pub trait LinkEngine: Send + Sync {
    /// Look at the cable now and keep the answer as this engine's report.
    fn check(&self) -> Report;
    /// Approve the Thunderbolt device the last check offered (administrators).
    fn authorize(&self) -> Result<String, String>;
    /// Pair with the other computer with the code shown there (administrators); the code is never kept or written down.
    fn pair(&self, code: &str) -> Result<String, String>;
    /// One bounded speed run through the paired link (administrators).
    fn speed(&self) -> Result<Speed, String>;
    /// Watch the port while the cable is plugged out and in: (the other computer appeared, the result in words).
    fn watch(&self, secs: u64) -> (bool, String);
    /// The diagnostic text of the last check (no secrets); `None` before the first check.
    fn diagnostic(&self) -> Option<String>;
    fn config(&self) -> Config;
    /// Save the settings (administrators).
    fn save_config(&self, c: &Config) -> Result<(), String>;
}

/// The words a pairing code must pass before it is handed on: not empty, short, no control characters.
pub fn check_code(code: &str) -> Result<String, String> {
    let code = code.trim();
    if code.is_empty() {
        return Err("type the code shown on the other computer".into());
    }
    if code.chars().count() > MAX_CODE_CHARS || code.chars().any(char::is_control) {
        return Err("that is not a pairing code".into());
    }
    Ok(code.to_string())
}

#[derive(Default)]
struct Kept {
    report: Option<Report>,
    speed: Option<Speed>,
}

/// The engine over a machine.
pub struct EnvEngine {
    env: Arc<dyn Env>,
    kept: Mutex<Kept>,
}

impl EnvEngine {
    pub fn new(env: Arc<dyn Env>) -> EnvEngine {
        EnvEngine { env, kept: Mutex::new(Kept::default()) }
    }

    fn kept(&self) -> std::sync::MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn report_or_check(&self) -> Report {
        let have = self.kept().report.clone();
        have.unwrap_or_else(|| self.check())
    }
}

impl LinkEngine for EnvEngine {
    fn check(&self) -> Report {
        let speed = self.kept().speed;
        let fresh = checks::run(self.env.as_ref(), speed.as_ref());
        self.kept().report = Some(fresh.clone());
        fresh
    }
    fn authorize(&self) -> Result<String, String> {
        checks::authorize_pending(self.env.as_ref(), &self.report_or_check())
    }
    fn pair(&self, code: &str) -> Result<String, String> {
        let code = check_code(code)?;
        checks::pair(self.env.as_ref(), &self.report_or_check(), &code)
    }
    fn speed(&self) -> Result<Speed, String> {
        let s = checks::speed_test(self.env.as_ref(), &self.report_or_check())?;
        self.kept().speed = Some(s);
        Ok(s)
    }
    fn watch(&self, secs: u64) -> (bool, String) {
        let w = checks::watch(self.env.as_ref(), secs, &mut |_| {});
        (w.peer.is_some(), w.words())
    }
    fn diagnostic(&self) -> Option<String> {
        let r = self.kept().report.clone()?;
        Some(r.diagnostic(self.env.as_ref()))
    }
    fn config(&self) -> Config {
        self.env.config()
    }
    fn save_config(&self, c: &Config) -> Result<(), String> {
        self.env.save_config(c)
    }
}

// ---------------------------------------------------------------------------------------------------------------- the wire

/// One check as plain words (the `id` is one of [`TITLES`]).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckWire {
    pub id: String,
    /// `pass`, `fail` or `wait`.
    pub state: String,
    pub text: String,
    /// `authorize <device>`, `pair`, `speed` or `watch`; none when the step has no button.
    pub action: Option<String>,
}

/// The report as plain data: no `&'static str`, the titles are looked up again from [`TITLES`] by id.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ReportWire {
    pub checks: Vec<CheckWire>,
    pub link: Option<NetIf>,
    pub transport: Option<Transport>,
    pub peer: Option<Peer>,
    pub at: i64,
    pub last: String,
}

impl ReportWire {
    pub fn from_report(r: &Report) -> ReportWire {
        ReportWire {
            checks: r
                .checks
                .iter()
                .map(|c| CheckWire {
                    id: c.id.to_string(),
                    state: match c.state {
                        State::Pass => "pass",
                        State::Fail => "fail",
                        State::Wait => "wait",
                    }
                    .into(),
                    text: c.text.clone(),
                    action: c.action.as_ref().map(|a| match a {
                        Action::Authorize(d) => format!("authorize {d}"),
                        Action::Pair => "pair".into(),
                        Action::Speed => "speed".into(),
                        Action::Watch => "watch".into(),
                    }),
                })
                .collect(),
            link: r.link.clone(),
            transport: r.transport,
            peer: r.peer.clone(),
            at: r.at,
            last: r.last.clone(),
        }
    }

    /// Back to a report; a check that is not one of the seven, a state or an action that is not a word of the list is refused.
    pub fn into_report(self) -> Result<Report, String> {
        let mut out = Vec::new();
        for c in self.checks {
            let (id, title) = TITLES.iter().find(|(id, _)| *id == c.id).copied().ok_or_else(|| "the check list had a step this program does not know".to_string())?;
            let state = match c.state.as_str() {
                "pass" => State::Pass,
                "fail" => State::Fail,
                "wait" => State::Wait,
                _ => return Err("the check list had a state this program does not know".into()),
            };
            let action = match c.action.as_deref() {
                None => None,
                Some("pair") => Some(Action::Pair),
                Some("speed") => Some(Action::Speed),
                Some("watch") => Some(Action::Watch),
                Some(a) => match a.strip_prefix("authorize ") {
                    Some(d) if !d.is_empty() && d.len() <= 64 && d.chars().all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '.')) => Some(Action::Authorize(d.to_string())),
                    _ => return Err("the check list had a button this program does not know".into()),
                },
            };
            out.push(Check { id, title, state, text: c.text, action });
        }
        Ok(Report { checks: out, link: self.link, transport: self.transport, peer: self.peer, at: self.at, last: self.last })
    }
}

/// The speed result as plain data.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpeedWire {
    pub bytes: u64,
    pub secs: f64,
    pub rtt_ms: Option<f64>,
}

impl SpeedWire {
    pub fn from_speed(s: &Speed) -> SpeedWire {
        SpeedWire { bytes: s.sample.bytes, secs: s.sample.secs, rtt_ms: s.rtt_ms }
    }
    pub fn into_speed(self) -> Speed {
        Speed { sample: SpeedSample { bytes: self.bytes, secs: self.secs }, rtt_ms: self.rtt_ms }
    }
}

/// A report that says why there is nothing to show (a core that serves no direct link, a call that failed): every step waits.
pub fn empty_report(why: &str) -> Report {
    Report { checks: TITLES.iter().map(|(id, title)| Check { id, title, state: State::Wait, text: String::new(), action: None }).collect(), link: None, transport: None, peer: None, at: 0, last: why.to_string() }
}

#[cfg(test)]
#[path = "engine_tests.rs"]
mod tests;
