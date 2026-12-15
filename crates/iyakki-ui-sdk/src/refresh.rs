//! Port refresh owned by the host (F-SDK-343). A screen that shows what a port knows (the runs of the assistant, the Bluetooth scan, the update list)
//! used to poll the port in every `Tick`, about thirty times a second, each app with its own counter. Now the app says what it wants to be told and
//! how often, and the host tells it when it is due:
//!
//! ```text
//! impl UiApp:  fn refresh_plan(&self) -> Vec<Refresh> { vec![Refresh::every("runs", 2000)] }
//! event:       UiEvent::Refresh("runs") => self.runs = self.port.list()      // not in Tick
//! host side:   host.port_ready("runs")     // the port has news (a push): the app is told now and its timer starts again
//!              host.set_active(false)      // the pane is hidden or the screen is off: nothing is sent until it is shown again
//! ```
//!
//! The rules live here, one place for every host: the first refresh is due at the first heartbeat (so the screen has its data at once), a port is
//! never asked more often than [`MIN_REFRESH_MS`] whatever the app wrote, a heartbeat that comes late (a hidden pane, a stopped machine) makes one
//! refresh and not a burst, and a port that left the plan is forgotten (so it is refreshed at once when it comes back). The plan is read at every
//! heartbeat, so an app changes it by changing its state (a scan that stops asks for nothing).

/// The shortest time between two refreshes of one port, in milliseconds. An app that asks for less is given this.
pub const MIN_REFRESH_MS: u32 = 250;
/// The most ports one app may have in its plan; the rest are ignored.
pub const MAX_PORTS: usize = 16;

/// One port an app wants to be told about: its name (the app's own word, it comes back in `UiEvent::Refresh`) and how often.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refresh {
    pub port: &'static str,
    pub every_ms: u32,
}

impl Refresh {
    pub fn every(port: &'static str, every_ms: u32) -> Refresh {
        Refresh { port, every_ms }
    }

    /// The time between refreshes the host keeps to: what was asked, but never less than [`MIN_REFRESH_MS`].
    pub fn interval(&self) -> u64 {
        u64::from(self.every_ms.max(MIN_REFRESH_MS))
    }
}

/// When each port was last refreshed. The host owns one; it is also usable on its own (a test, a tile).
#[derive(Debug, Default)]
pub struct Refresher {
    last: Vec<(&'static str, u64)>,
}

impl Refresher {
    pub fn new() -> Refresher {
        Refresher::default()
    }

    /// The ports due at `now_ms` for this plan, in plan order. Nothing is due while `active` is false and nothing is remembered then, so a pane that
    /// is shown again is refreshed at once if its time passed.
    pub fn due(&mut self, now_ms: u64, plan: &[Refresh], active: bool) -> Vec<&'static str> {
        if !active {
            return Vec::new();
        }
        // a port that left the plan is forgotten
        self.last.retain(|(p, _)| plan.iter().take(MAX_PORTS).any(|r| r.port == *p));
        let mut out = Vec::new();
        for r in plan.iter().take(MAX_PORTS) {
            if out.contains(&r.port) {
                continue;
            }
            match self.last.iter_mut().find(|(p, _)| *p == r.port) {
                None => {
                    self.last.push((r.port, now_ms));
                    out.push(r.port);
                }
                Some((_, at)) if now_ms.saturating_sub(*at) >= r.interval() => {
                    *at = now_ms;
                    out.push(r.port);
                }
                Some(_) => {}
            }
        }
        out
    }

    /// The port has just been refreshed some other way (it pushed news): its timer starts again from `now_ms`.
    pub fn touched(&mut self, port: &'static str, now_ms: u64) {
        match self.last.iter_mut().find(|(p, _)| *p == port) {
            Some((_, at)) => *at = now_ms,
            None => self.last.push((port, now_ms)),
        }
    }

    /// How many ports are being kept (for a test).
    pub fn len(&self) -> usize {
        self.last.len()
    }

    pub fn is_empty(&self) -> bool {
        self.last.is_empty()
    }
}
