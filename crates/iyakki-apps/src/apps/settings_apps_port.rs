//! What the Settings pages of the Apps and AI group ask of the rest of the system (lane ST-B, docs/development/SETTINGS-EXTRACTION-PLAN.md).
//!
//! Small traits, one per kind of thing, each naming only what a page calls. They build on [`PagePort`] (administrator or not, the audit line,
//! the data folder, the clock) and add [`UserPort`] (who is signed in, the recent audit lines). The real implementation is `impl X for AppCx`
//! below, the one place of this group that reads the session, the core, the agent and the services; the fake is in
//! `settings_b_fakes_tests.rs`. A page takes `p: &dyn ThePortItUses`, never the shell context.

use iyakki_core_api::appevents::AppEvents;
use iyakki_shared::skills::{Scope, Skill};

use super::super::hostfiles::HostEnv;
use super::super::settings_port::{PagePort, SettingsDataPort};
use super::super::AppCx;

/// Who is signed in, and what the audit log said lately.
pub(crate) trait UserPort: PagePort {
    /// The signed-in person's account name.
    fn user(&self) -> String;
    /// The last `n` audit lines, newest last.
    fn audit_recent(&self, n: usize) -> Vec<String>;
}

impl UserPort for AppCx {
    fn user(&self) -> String {
        self.session.user.clone()
    }
    fn audit_recent(&self, n: usize) -> Vec<String> {
        self.audit.recent(n)
    }
}









/// The machine's settings file and the person, for the pages that change both (the settings, the audit line, the data folder, who is signed in).
pub(crate) trait BasePort: SettingsDataPort + UserPort {
    /// The settings as a handle (for the helpers in `iyakki_shared` that take one and change several things at once).
    fn settings_ref(&self) -> iyakki_shared::settings_ref::SettingsRef;
}

impl BasePort for AppCx {
    fn settings_ref(&self) -> iyakki_shared::settings_ref::SettingsRef {
        self.settings()
    }
}

/// The vault and the secret references, for the pages that keep a key.
pub(crate) trait SecretsPort: UserPort {
    /// The reference (`vault:name`) names a secret that exists and can be read.
    fn secret_has_ref(&self, reference: &str) -> bool;
    /// Put a secret into the system vault (`system`) or the person's own vault; the raw answer of the vault.
    fn secret_set(&self, name: &str, value: &str, system: bool) -> Result<(), iyakki_shared::vault::VaultError>;
    /// The names of the system vault's secrets.
    fn secret_system_names(&self) -> Result<Vec<String>, iyakki_shared::vault::VaultError>;
}

impl SecretsPort for AppCx {
    fn secret_has_ref(&self, reference: &str) -> bool {
        self.secrets_api().has_ref(reference)
    }
    fn secret_set(&self, name: &str, value: &str, system: bool) -> Result<(), iyakki_shared::vault::VaultError> {
        if system {
            self.vault().system_set(name, value)
        } else {
            self.vault().user_set(&self.session.user, name, value)
        }
    }
    fn secret_system_names(&self) -> Result<Vec<String>, iyakki_shared::vault::VaultError> {
        self.vault().system_names()
    }
}

/// Keep a secret the way every page does: the vault's refusal in words, and one audit line by name only (never the value).
pub(crate) fn store_secret(p: &dyn SecretsPort, name: &str, value: &str, system: bool) -> Result<(), String> {
    use iyakki_shared::vault::VaultError;
    p.secret_set(name, value, system).map_err(|e| match e {
        VaultError::Locked if system => "The system vault is locked. Sign in as an administrator who has access to it.".to_string(),
        VaultError::Locked => "Your personal vault is locked (it could not be opened at sign-in).".to_string(),
        other => other.to_string(),
    })?;
    p.audit(if system { "vault.system.set" } else { "vault.user.set" }, name);
    Ok(())
}































/// One macro lists a group of services calls once and makes the trait, the real forwarder over the services handle and nothing else: the fake
/// is written by hand in `settings_b_fakes_tests.rs` (so a test says what each call answers).
macro_rules! service_ops {
    ($(#[$m:meta])* $tr:ident, $real:ident { $( $(#[$fm:meta])* fn $name:ident(&self $(, $arg:ident : $ty:ty)*) -> $ret:ty; )* }) => {
        $(#[$m])*
        pub(crate) trait $tr: Send + Sync {
            $( $(#[$fm])* fn $name(&self $(, $arg: $ty)*) -> $ret; )*
        }
        pub(crate) struct $real(pub(crate) std::sync::Arc<dyn iyakki_agent_api::ServicesHandle>);
        impl $tr for $real {
            $( fn $name(&self $(, $arg: $ty)*) -> $ret { self.0.$name($($arg),*) } )*
        }
    };
}

use iyakki_shared::lemonade::Model as LemModel;
use iyakki_shared::story::StoryStore;

// ---- the areas' parts (one file each; the old paths still work through these re-exports)
#[path = "settings_apps_port/agents.rs"]
mod agents;
pub(crate) use agents::*;
#[path = "settings_apps_port/models.rs"]
mod models;
pub(crate) use models::*;
#[path = "settings_apps_port/voice.rs"]
mod voice;
pub(crate) use voice::*;
