//! The real port of the Settings Overview (`iyakki-app-settings-system`): the list of what needs attention, built from the same machine state and the same
//! old port object the classic Overview page read (`Env::overview`, the shell context): the firewall engine's status, the model choice, the clock, the Bluetooth
//! firmware flag of the shared Devices pane, the note of an unclean last session, the update state and the place the data is kept. Only pages an
//! administrator has are mentioned to an administrator; the host still says "not for your account" if a page turns out hidden. The panel writes the audit line
//! of what the person did; the adapter writes none of its own.

use iyakki_app_settings_system::ports::{self as p, Attention};
use iyakki_core_api::crashlog as cl;
use iyakki_fw::engine::Status;
use iyakki_fw::service::Handle;

use super::Env;

/// The real Overview port, for this person.
pub(crate) fn port(env: &Env) -> Box<dyn p::OverviewPort> {
    Box::new(RealOverview { env: env.clone() })
}

pub(crate) struct RealOverview {
    env: Env,
}

impl p::AreaPort for RealOverview {
    fn is_admin(&self) -> bool {
        self.env.admin
    }
    fn audit(&self, action: &str, detail: &str) {
        self.env.audit(action, detail);
    }
}

fn item(page: &str, title: &str, why: &str) -> Attention {
    Attention { page: page.into(), title: title.into(), why: why.into() }
}

impl p::OverviewPort for RealOverview {
    fn attention(&self) -> Vec<Attention> {
        let (env, o) = (&self.env, &self.env.overview);
        let mut out = Vec::new();
        if env.admin && !iyakki_shared::hostfiles::enabled() && iyakki_fw::service::engine_is_here() {
            match Handle::Global.lock().status() {
                Status::Off | Status::OffThisBoot => out.push(item("firewall", "The firewall is open", "Nothing coming in from the network is blocked. Choose Standard.")),
                Status::NotProtected(_) | Status::Unavailable(_) => out.push(item("firewall", "The firewall is not protecting this computer", "The rules could not be applied. Open the page to see why.")),
                Status::On | Status::Pending { .. } => {}
            }
        }
        if env.admin && !o.chat_chosen() {
            out.push(item("models", "No AI model is chosen", "The assistant needs one to answer. Add a service or pick a model that runs here."));
        }
        if iyakki_clock::looks_wrong(iyakki_clock::now_unix()) {
            out.push(item("time", "The clock looks wrong", "This computer has not set its time. Ask the time server now."));
        }
        let tick = env.devices.tick();
        if env.devices.with(|d| {
            d.prime(tick);
            d.bt_needs_firmware()
        }) {
            out.push(item("bluetooth", "Bluetooth needs firmware", "The adapter is found but cannot work until its firmware is installed."));
        }
        if env.admin {
            let dir = env.dir.join(cl::LOG_SUBDIR);
            if let Some(u) = env.sys.crashlog().read_unclean(&dir).filter(|u| !u.seen) {
                out.push(item("sessionlog", &format!("The last session ended unexpectedly ({})", cl::wall(u.started).split(' ').next().unwrap_or("")), "Open the log to see the last kernel messages before it stopped."));
            }
        }
        let waiting = o.pending_wizard_count();
        if waiting > 0 {
            out.push(item("updates", &format!("{waiting} setup wizard{} waiting", if waiting == 1 { "" } else { "s" }), "An app you installed or updated brings setup steps. Open System update to see which; the assistant runs them with you."));
        }
        if let Some(t) = o.update_interrupted_text(&env.dir) {
            out.push(item("updates", "A system update did not finish", &t));
        } else if o.update_fell_back(&env.dir) {
            out.push(item("updates", "The last update did not start, the saved version runs", "Open System update to see what happened and what to do."));
        }
        if let Some(b) = o.update_badge() {
            out.push(item("updates", &format!("{b} available"), "The last check found newer versions. Open System update to see which; nothing is installed until you do it."));
        }
        if o.data_in_memory(&env.dir) {
            out.push(item("storage", "Your data is kept in memory only", "Accounts, settings and files are forgotten at power-off. Choose a disk to keep them."));
        }
        out
    }

    fn allows_doctor(&self) -> bool {
        self.env.overview.allows_doctor()
    }
}
