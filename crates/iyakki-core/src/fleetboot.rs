//! The core starts the fleet's channel and its work roles at boot (F-FLEET-25, F-FLEET-26).
//!
//! Until now the channel resumed only when a chat or a workspace was opened, and nothing ticked the work master or the host: a restarted
//! computer sat deaf until someone typed. [`start`] is the one place the core's start-up calls (`main.rs`, `desktop_start_steps`); the tests
//! call the same function over real services, so the composition they prove is the one that runs. A computer that is in no fleet does nothing.
//!
//! What it does: builds the fleet door over the services (which also gives the hub the person's "Trusted dev computer" switch), and resumes
//! the channel when this computer is in a fleet. Starting the channel restores the saved work roles (the master replays its ledger, the host
//! reads its saved state) and starts the channel's own timers (master about every second, host about every ten). Nobody is asked: the person
//! chose these roles when they set them.

use std::sync::Arc;

use iyakki_agent::services::Services;

/// Start the fleet channel and its work roles over `services`. `Ok(true)`: this computer is in a fleet and the channel listens; `Ok(false)`:
/// it is in no fleet (nothing started). `audit` is the machine's audit log: `(person, event, detail)`.
pub fn start(services: &Arc<Services>, os: Arc<dyn iyakki_core_api::Os>, audit: Arc<dyn Fn(&str, &str, &str) + Send + Sync>) -> Result<bool, String> {
    // F-FLEET-32: the hub is given this computer's own screen before the channel answers anybody, so a kept role `display-host` has something to
    // serve from the first message on. Nothing is mirrored by this: the program is asked only when an approved master looks.
    #[cfg(feature = "web")]
    if let Err(e) = attach_host_screen(services, iyakki_websession::global()) {
        log::warn!("fleet: this computer's screen could not be given to the pair group's display host ({e}); it will say it has no screen to share");
    }
    let gate = os.fleet();
    services.fleet_boot(os, gate, Arc::new(move |what: &str, detail: &str| audit("system", what, detail)))
}

/// F-FLEET-32: give the fleet hub of `services` this computer's OWN screen and input (what the program `iyakki-ui` shows on the machine's display,
/// mirrored by the program while an approved master looks) over the core's `broker` of the UI socket. The role `display-host` can be taken once
/// this ran. Called by [`start`]; apart so a test can hand in a broker of its own. To remove: drop this function and its call; the hub then
/// says "this computer has no session screen to share yet".
#[cfg(feature = "web")]
pub fn attach_host_screen(services: &Arc<Services>, broker: Arc<iyakki_websession::Broker>) -> Result<Arc<iyakki_remote::fleet_screen::HostScreen>, String> {
    let hub = iyakki_agent::fleet_hub::Hub::open(services.dir())?;
    Ok(iyakki_remote::fleet_screen::attach_host(&hub, broker))
}
