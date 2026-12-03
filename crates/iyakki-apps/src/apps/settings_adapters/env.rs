//! The one file of the adapters that reads the shell context: it cuts an [`Env`] from it, so no adapter names `AppCx`.

use std::rc::Rc;

use super::Env;
use crate::apps::AppCx;

impl AppCx {
    /// What the Settings adapters need of the person and the machine (the host is made with this once, when the tile has seen the session).
    pub(crate) fn settings_env(&self) -> Env {
        let user = self.session.user.clone();
        let audit = self.audit.clone();
        Env {
            admin: self.session.policy.manage_settings,
            guest: self.session.role == iyakki_sec::policy::Role::Guest,
            dir: self.data_dir().to_path_buf(),
            audit_log: audit.clone(),
            core: self.core.clone(),
            os: self.os.clone(),
            settings: self.settings(),
            dev: Rc::new(self.clone()),
            git: Rc::new(self.clone()),
            usbc: Rc::new(self.clone()),
            sound: Rc::new(self.clone()),
            syssounds: Rc::new(self.clone()),
            kbd: Rc::new(self.clone()),
            access: Rc::new(self.clone()),
            displays: Rc::new(self.clone()),
            appearance: Rc::new(self.clone()),
            devices: super::devices::SharedDevices::new(self.core.clone()),
            layout: Rc::new(self.clone()),
            net: Rc::new(self.clone()),
            policy: self.session.policy.clone(),
            session: self.session.clone(),
            users: self.store.clone(),
            svc: self.services.clone(),
            host: self.host.clone(),
            vault: self.vault(),
            store_api: self.storeapi(),
            backup: Rc::new(self.clone()),
            storage: Rc::new(self.clone()),
            updates: Rc::new(self.clone()),
            account: Rc::new(self.clone()),
            vault_p: Rc::new(self.clone()),
            providers: Rc::new(self.clone()),
            enchome: Rc::new(self.clone()),
            cluster: Rc::new(self.clone()),
            agents: Rc::new(self.clone()),
            assistant: Rc::new(self.clone()),
            appaccess: Rc::new(self.clone()),
            browser: Rc::new(self.clone()),
            sys: Rc::new(self.clone()),
            overview: Rc::new(self.clone()),
            models: Rc::new(self.clone()),
            rag: Rc::new(self.clone()),
            voice: Rc::new(self.clone()),
            user,
        }
    }
}
