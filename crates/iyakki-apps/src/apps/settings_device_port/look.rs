//! The part of `settings_device_port.rs` that belongs to the `look` area (wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md): its ports, their
//! real implementations and their fakes. Moved as it was; the parent re-exports it, so every old path still works.

use super::*;

// ---- Home layout ---------------------------------------------------------------------------------------------------------------------

/// What the Home layout page asks besides the person's own layout file: may this person manage users (the tiles listed depend on it), and
/// the tile apps of the store this person sees.
pub(crate) trait HomeLayoutPort: UserPort {
    fn can_manage_users(&self) -> bool;
    fn store_tiles(&self) -> Vec<iyakki_shared::store_tilehub::TileEntry>;
}

impl HomeLayoutPort for AppCx {
    fn can_manage_users(&self) -> bool {
        self.session.policy.manage_users
    }
    fn store_tiles(&self) -> Vec<iyakki_shared::store_tilehub::TileEntry> {
        self.storeapi().tiles(&self.session.policy, &self.session.user)
    }
}

// ---- the machine's settings file on the real context ----------------------------------------------------------------------------------
// (`SettingsDataPort for AppCx` is in settings_port.rs; the fake below answers it from memory.)

// ---- Appearance ----------------------------------------------------------------------------------------------------------------------

/// What the Appearance page asks besides the person's own look file: the apps this person may pin, and which apps they chose the SDK
/// version of (kept in the core's app data).
pub(crate) trait AppearancePort: UserPort {
    /// The apps this person may pin on the home screen, in tile order: (id, label).
    fn pinnable(&self) -> Vec<(String, String)>;
    /// The person chose the SDK version of this app.
    fn sdk_app_chosen(&self, app: &str) -> bool;
    /// Choose or leave the SDK version of an app; the sentence to show, or why not.
    fn sdk_app_set(&self, app: &str, on: bool) -> Result<String, String>;
}

impl AppearancePort for AppCx {
    fn pinnable(&self) -> Vec<(String, String)> {
        super::super::pinnable(&self.session.policy).into_iter().map(|(a, l)| (a.to_string(), l.to_string())).collect()
    }
    fn sdk_app_chosen(&self, app: &str) -> bool {
        super::super::sdk_apps::chosen(self, app)
    }
    fn sdk_app_set(&self, app: &str, on: bool) -> Result<String, String> {
        super::super::sdk_apps::set_chosen(&*self.core, &self.session.user, app, on)
    }
}

#[cfg(test)]
impl HomeLayoutPort for FakeDevicePort {
    fn can_manage_users(&self) -> bool {
        self.manage_users.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn store_tiles(&self) -> Vec<iyakki_shared::store_tilehub::TileEntry> {
        self.tiles.lock().unwrap().clone()
    }
}

#[cfg(test)]
impl AppearancePort for FakeDevicePort {
    fn pinnable(&self) -> Vec<(String, String)> {
        self.pinnable_apps.lock().unwrap().clone()
    }
    fn sdk_app_chosen(&self, app: &str) -> bool {
        iyakki_shared::sdkapps::is_chosen(self.sdk_data.lock().unwrap().as_deref(), app)
    }
    fn sdk_app_set(&self, app: &str, on: bool) -> Result<String, String> {
        let mut d = self.sdk_data.lock().unwrap();
        let next = iyakki_shared::sdkapps::with(d.as_deref(), app, on)?;
        *d = Some(next.clone());
        Ok(iyakki_shared::sdkapps::describe(Some(&next)))
    }
}
