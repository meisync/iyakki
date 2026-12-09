//! When the phone's own tunnel runs (EXPERIMENTAL, F-MOB-19): the per-computer setting, the count of the computers that need the tunnel, and the
//! way the route choice reads both. Pure: the shell tells what happened and is told what to do.
use crate::route::Mode;
use std::collections::BTreeMap;

/// The setting kept for each computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UseMode {
    #[default]
    Off,
    WhenConnecting,
    Always,
}

impl UseMode {
    /// `off`, `when` or `always`; anything else is Off (a setting that cannot be read never turns a tunnel on).
    pub fn parse(word: &str) -> UseMode {
        match word {
            "when" => UseMode::WhenConnecting,
            "always" => UseMode::Always,
            _ => UseMode::Off,
        }
    }
    pub fn word(self) -> &'static str {
        match self {
            UseMode::Off => "off",
            UseMode::WhenConnecting => "when",
            UseMode::Always => "always",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            UseMode::Off => "Off",
            UseMode::WhenConnecting => "When connecting",
            UseMode::Always => "Always on",
        }
    }
    /// What the setting does, in the words the screen shows.
    pub fn help(self) -> &'static str {
        match self {
            UseMode::Off => "This computer does not use the app's VPN tunnel. It is reached the way the route setting says.",
            UseMode::WhenConnecting => "The app's VPN tunnel starts when you open this computer and stops after, unless another computer still needs it.",
            UseMode::Always => "The app's VPN tunnel starts when the app starts and stays on until you stop it or switch this off.",
        }
    }
}

/// What the shell should do now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Start,
    Stop,
    Keep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ours {
    Off,
    Starting,
    Up,
    Stopping,
}

/// Who needs the tunnel, and what the tunnel is doing. One tunnel is shared by every computer that uses it.
#[derive(Debug)]
pub struct Users {
    modes: BTreeMap<String, UseMode>,
    open: BTreeMap<String, u32>,
    state: Ours,
}

impl Default for Users {
    fn default() -> Users {
        Users::new()
    }
}

impl Users {
    pub fn new() -> Users {
        Users { modes: BTreeMap::new(), open: BTreeMap::new(), state: Ours::Off }
    }

    fn mode(&self, id: &str) -> UseMode {
        self.modes.get(id).copied().unwrap_or_default()
    }

    fn wanted(&self) -> bool {
        self.modes.values().any(|m| *m == UseMode::Always) || self.open.keys().any(|id| self.mode(id) != UseMode::Off)
    }

    /// `may_start`: only a new need (a connection, "always on", the app starting) may start the tunnel; a connection that closes, a computer that
    /// is forgotten or a tunnel that went down never does (a start that failed, or a Stop by the person, is obeyed).
    fn step(&mut self, may_start: bool) -> Step {
        match (self.wanted(), self.state) {
            (true, Ours::Off) if may_start => {
                self.state = Ours::Starting;
                Step::Start
            }
            (false, Ours::Up | Ours::Starting) => {
                self.state = Ours::Stopping;
                Step::Stop
            }
            _ => Step::Keep,
        }
    }

    pub fn set_mode(&mut self, id: &str, mode: UseMode) -> Step {
        if mode == UseMode::Off {
            self.modes.remove(id);
        } else {
            self.modes.insert(id.to_string(), mode);
        }
        // switching Always on starts the tunnel; switching on "when connecting" waits for a connection
        if mode == UseMode::Always || !self.wanted() {
            self.step(mode == UseMode::Always)
        } else {
            Step::Keep
        }
    }

    pub fn forget(&mut self, id: &str) -> Step {
        self.modes.remove(id);
        self.open.remove(id);
        self.step(false)
    }

    /// Reads a saved setting at start without starting anything; [`Users::app_started`] then starts the tunnel if a computer is always on.
    pub fn load(&mut self, id: &str, mode: UseMode) {
        if mode != UseMode::Off {
            self.modes.insert(id.to_string(), mode);
        }
    }

    pub fn app_started(&mut self) -> Step {
        self.step(true)
    }

    /// A connection to this computer is about to open.
    pub fn acquire(&mut self, id: &str) -> Step {
        if self.mode(id) == UseMode::Off {
            return Step::Keep;
        }
        *self.open.entry(id.to_string()).or_insert(0) += 1;
        self.step(true)
    }

    /// A connection to this computer closed.
    pub fn release(&mut self, id: &str) -> Step {
        if let Some(n) = self.open.get_mut(id) {
            *n -= 1;
            if *n == 0 {
                self.open.remove(id);
            }
        } else {
            return Step::Keep;
        }
        self.step(false)
    }

    /// The shell reports the tunnel: it is up (`true`) or it is down (`false`: stopped as asked, failed, or stopped by the person).
    pub fn tunnel_changed(&mut self, up: bool) -> Step {
        if up {
            self.state = Ours::Up;
            return self.step(false);
        }
        let was = self.state;
        self.state = Ours::Off;
        // only a stop that was asked for may be followed by a start; a failure or the person's own Stop is obeyed
        if was == Ours::Stopping && self.wanted() {
            return self.step(true);
        }
        Step::Keep
    }

    /// The tunnel's state as a word (`off`, `starting`, `up`, `stopping`), for a shell that keeps the state between calls.
    pub fn state_word(&self) -> &'static str {
        match self.state {
            Ours::Off => "off",
            Ours::Starting => "starting",
            Ours::Up => "up",
            Ours::Stopping => "stopping",
        }
    }
    pub fn restore_state(&mut self, word: &str) {
        self.state = match word {
            "starting" => Ours::Starting,
            "up" => Ours::Up,
            "stopping" => Ours::Stopping,
            _ => Ours::Off,
        };
    }
    pub fn restore_open(&mut self, id: &str, n: u32) {
        if n > 0 && n <= 1000 {
            self.open.insert(id.to_string(), n);
        }
    }
    pub fn open_counts(&self) -> Vec<(String, u32)> {
        self.open.iter().map(|(k, v)| (k.clone(), *v)).collect()
    }

    /// How many connections hold the tunnel now (a count for the screen and the tests).
    pub fn holders(&self) -> usize {
        self.open.values().map(|n| *n as usize).sum()
    }
}

/// The route mode to use for one computer: its own setting decides when it is on.
pub fn effective_mode(global: Mode, per: UseMode) -> Mode {
    match (global, per) {
        (Mode::DirectOnly, UseMode::WhenConnecting | UseMode::Always) => Mode::VpnOnly,
        (g, _) => g,
    }
}
