//! The Settings page of STORE (row F-SDK-1561): the catalogs the person added (add by address or by folder, switch on and off, remove after a question), the catalog switch
//! that shows or hides Discover, the daily check for updates, a licence from a file, trusted publisher keys and the release keys this build trusts. Everyone reads the page;
//! changing it is for administrators, and the port refuses anyone else in words (the app also leaves the buttons out for them, with a sentence saying why).
//! And (F-SDK-1562): a store added by web address is read first and its key's fingerprint is compared before it is added with the key pinned (`jobs.rs`, KI-1722); the official IYAKKI
//! store with the same check; find USB sticks; the publish target; the private store's status with Deploy and Repair (the shell opens the page that does them); install from a file
//! (through the review); a licence from a file, from what was copied or the one a seller's page left waiting.

use super::*;

const NOT_ADMIN: &str = "Only administrators can change the store's settings.";

impl StoreApp {
    // ---- events

    pub(crate) fn settings_event(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Char('a')) | UiEvent::Action(A_ADD_URL) => self.open_add_catalog(false),
            UiEvent::Key(UiKey::Char('f')) | UiEvent::Action(A_ADD_FOLDER) => self.open_add_catalog(true),
            UiEvent::Key(UiKey::Char('g')) | UiEvent::Action(A_SHOW) => self.toggle_shown(),
            UiEvent::Key(UiKey::Char('d')) | UiEvent::Action(A_DAILY) => self.toggle_daily(),
            UiEvent::Key(UiKey::Char('l')) | UiEvent::Action(A_LICENCE) => self.open_licence(),
            UiEvent::Key(UiKey::Char('t')) | UiEvent::Action(A_TRUST_KEY) => self.open_trust_key(),
            UiEvent::Key(UiKey::Char('w')) | UiEvent::Action(A_OFFICIAL) => self.add_official(),
            UiEvent::Key(UiKey::Char('u')) | UiEvent::Action(A_STICKS) => self.find_sticks(),
            UiEvent::Key(UiKey::Char('i')) | UiEvent::Action(A_FROM_FILE) => self.open_install_file(),
            UiEvent::Action(A_LICENCE_WAITING) => self.add_waiting_licence(),
            UiEvent::Action(A_DEPLOY) => self.ask_platform("platform:private-store"),
            UiEvent::Action(A_REPAIR) => self.ask_platform("platform:private-store:manage"),
            UiEvent::Action(a) if (A_SRC_PUBLISH..A_SRC_PUBLISH + MAX_SOURCES as u32).contains(a) => self.publish_here((*a - A_SRC_PUBLISH) as usize),
            UiEvent::Action(a) if (A_SRC_TOGGLE..A_SRC_TOGGLE + MAX_SOURCES as u32).contains(a) => self.toggle_source((*a - A_SRC_TOGGLE) as usize),
            UiEvent::Action(a) if (A_SRC_REMOVE..A_SRC_REMOVE + MAX_SOURCES as u32).contains(a) => self.ask_remove_source((*a - A_SRC_REMOVE) as usize),
            other => {
                self.scroll.event(other);
            }
        }
        Flow::Stay
    }

    fn need_admin(&mut self) -> bool {
        if self.settings.admin {
            return false;
        }
        self.say(NOT_ADMIN, false);
        true
    }

    fn open_add_catalog(&mut self, folder: bool) {
        if self.need_admin() {
            return;
        }
        let f = if folder {
            ModalForm::new(A_FORM, "Add a folder or USB stick").with_submit("Add").with_note("A folder with catalog.json and its packages, for example on a stick.").text("Name", "", "for example My stick").text("Folder", "/mnt/", "/mnt/usb/iyakki-store").required()
        } else {
            ModalForm::new(A_FORM, "Add a catalog").with_submit("Add").with_note("The address of a catalog. Its items are reviewed like any other before they are installed.").text("Name", "", "optional: shown in the store switcher").text("Address", "https://", "https://store.example.org/catalog.json").required()
        };
        self.form = Some((FormFor::AddCatalog { folder }, f));
    }

    fn open_licence(&mut self) {
        let f = ModalForm::new(A_FORM, "Add a licence").with_submit("Add").with_note("The licence file the seller gave you for a paid app, or leave the file empty to use the text you copied. It is checked on this computer before it is kept.").path("Licence file", "", "a licence file, or empty for what you copied");
        self.form = Some((FormFor::Licence, f));
    }

    fn open_install_file(&mut self) {
        let f = ModalForm::new(A_FORM, "Install from a file").with_submit("Read the package").with_note("A package (.iyp) from a stick or a download. It is read and shown to you first, like anything from a catalog; nothing is installed until you say so.").path("File path", "", "/mnt/usb/notes.iyp").required().choice("For", &["Me only", "Everyone"], 0, "");
        self.form = Some((FormFor::InstallFile, f));
    }

    /// The official IYAKKI store: read it and compare its key like any other store before it is added.
    fn add_official(&mut self) {
        if self.need_admin() {
            return;
        }
        if self.settings.official_address.is_empty() {
            self.say("The official store is coming soon: its address has not been published yet. Until then add a store with its address (Add a catalog).", false);
            return;
        }
        let address = self.settings.official_address.clone();
        self.probe_name = "IYAKKI store".into();
        self.start_job(StoreJob::Probe { address }, false);
    }

    fn find_sticks(&mut self) {
        if self.need_admin() {
            return;
        }
        match self.port.find_sticks() {
            Ok(m) => {
                self.load();
                self.say(m, true);
            }
            Err(e) => self.say(e, false),
        }
    }

    fn add_waiting_licence(&mut self) {
        match self.port.add_licence_waiting() {
            Ok(m) => {
                self.load();
                self.say(m, true);
            }
            Err(e) => self.say(e, false),
        }
    }

    /// Deploy, repair or remove the private store: the shell opens the page of Settings that does it.
    fn ask_platform(&mut self, page: &str) {
        if self.need_admin() {
            return;
        }
        self.request = Some(("settings".into(), page.into()));
    }

    fn publish_here(&mut self, i: usize) {
        if self.need_admin() {
            return;
        }
        let Some(s) = self.settings.sources.get(i).cloned() else { return };
        match self.port.set_publish_target(&s.id) {
            Ok(m) => {
                self.load();
                self.say(m, true);
            }
            Err(e) => self.say(e, false),
        }
    }

    fn open_trust_key(&mut self) {
        if self.need_admin() {
            return;
        }
        let f = ModalForm::new(A_FORM, "Trust a publisher key").with_submit("Trust").with_note("Packages signed by this key show as Trusted.").text("Public key (64 hex characters)", "", "from the publisher").required().text("Name", "", "who it is").required();
        self.form = Some((FormFor::TrustKey, f));
    }

    fn toggle_shown(&mut self) {
        if self.need_admin() {
            return;
        }
        match self.port.set_catalog_shown(!self.settings.catalog_switch) {
            Ok(m) => {
                self.load();
                self.say(m, true);
            }
            Err(e) => self.say(e, false),
        }
    }

    fn toggle_daily(&mut self) {
        if self.need_admin() {
            return;
        }
        match self.port.set_daily_check(!self.settings.daily_check) {
            Ok(m) => {
                self.load();
                self.say(m, true);
            }
            Err(e) => self.say(e, false),
        }
    }

    fn toggle_source(&mut self, i: usize) {
        if self.need_admin() {
            return;
        }
        let Some(s) = self.settings.sources.get(i).cloned() else { return };
        match self.port.toggle_catalog(&s.id) {
            Ok(on) => {
                self.load();
                self.say(format!("{} is {}.", s.name, if on { "on" } else { "off" }), true);
            }
            Err(e) => self.say(e, false),
        }
    }

    fn ask_remove_source(&mut self, i: usize) {
        if self.need_admin() {
            return;
        }
        let Some(s) = self.settings.sources.get(i).cloned() else { return };
        let text = format!("Remove the catalog \"{}\"? What you installed from it stays; you can add it again.", s.name);
        self.dlg = Some(Dialog::ask(A_DIALOG, &format!("Remove {}?", s.name), &text, "Remove", true));
        self.confirm = Some(Ask::RemoveCatalog { id: s.id });
    }

    pub(crate) fn remove_catalog_now(&mut self, id: &str) {
        match self.port.remove_catalog(id) {
            Ok(m) => {
                self.load();
                self.say(m, true);
            }
            Err(e) => self.say(e, false),
        }
    }

    // ---- the forms

    fn submit_form(&mut self, what: &FormFor, form: &ModalForm) -> Result<String, String> {
        match what {
            FormFor::AddCatalog { folder: true } => self.port.add_catalog(&form.value(0), &form.value(1), true),
            FormFor::AddCatalog { folder: false } => {
                // KI-1722: an address is read first and its key compared; nothing is added by the form itself
                if self.settings.admin {
                    self.probe_name = form.value(0);
                    self.start_job(StoreJob::Probe { address: form.value(1) }, false);
                    Ok(String::new())
                } else {
                    Err(NOT_ADMIN.into())
                }
            }
            FormFor::Licence => {
                if form.value(0).trim().is_empty() {
                    self.port.add_licence_clipboard()
                } else {
                    self.port.add_licence(&form.value(0))
                }
            }
            FormFor::TrustKey => self.port.trust_key(&form.value(0), &form.value(1)),
            FormFor::DeleteData { key } => {
                let m = self.port.remove_installed(key, true, &form.value(0))?;
                self.view = View::Browse;
                Ok(m)
            }
            other => self.submit_more(other, form),
        }
    }

    fn form_done(&mut self, e: FormEvent) {
        match e {
            FormEvent::Cancel => self.form = None,
            FormEvent::Submit => {
                let Some((what, mut form)) = self.form.take() else { return };
                match self.submit_form(&what, &form) {
                    Ok(m) => {
                        form.clear_secrets();
                        self.scroll.to_top();
                        if self.running.is_none() {
                            self.load();
                        }
                        if !m.is_empty() {
                            self.say(m, true);
                        }
                    }
                    Err(e) => {
                        form.set_error(Some(&e));
                        self.form = Some((what, form));
                    }
                }
            }
            _ => {}
        }
    }

    pub(crate) fn form_event(&mut self, ev: &UiEvent) {
        let Some((_, form)) = self.form.as_mut() else { return };
        let r = match ev {
            UiEvent::Action(a) if form.owns(*a) => form.action(*a),
            UiEvent::Key(k) => form.key(*k),
            UiEvent::KeyMod(k, m) => form.key_mod(*k, m.shift),
            UiEvent::Text(t) => form.text_in(t),
            UiEvent::Wheel(n) => {
                form.wheel(*n);
                FormEvent::None
            }
            _ => FormEvent::None,
        };
        self.form_done(r);
    }

    // ---- drawing

    pub(crate) fn draw_settings_page(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let mut scroll = std::mem::replace(&mut self.scroll, ScrollArea::new(A_SCROLL));
        scroll.draw(c, th, m, area, &mut |cc0, view| {
            let mut cc = HitClip::over(cc0, view, m.min_target());
            self.draw_settings(&mut cc, th, m, view.w)
        });
        self.scroll = scroll;
    }

    fn buttons_row(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32, specs: &[ButtonSpec]) -> f32 {
        widgets::button_flow(c, th, m, Rect::new(0.0, y, w, 0.0), &neutral(specs)).bottom + m.gap(Space::Md)
    }

    fn draw_settings(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32) -> f32 {
        use iyakki_ui_sdk::settingrows::{self, Control, Group, Row as SRow};
        let gap = m.gap(Space::Sm);
        let s = &self.settings;
        let mut y = 0.0;
        if !s.admin {
            y = para(c, th, m, 0.0, y, w, TypeRole::Body, TEXT_WARN, TextStyle::Regular, NOT_ADMIN) + gap;
        }
        let mut draw = |c: &mut dyn Canvas, y: f32, g: Group| y + settingrows::group(c, th, m, Rect::new(0.0, y, w, 0.0), &g);
        // the catalogs: a switch per catalog, the rest of its words under it; Remove is in a group of its own further down (audit fix 16)
        let mut rows = vec![SRow::say("Built-in catalog", "Always there, works offline.")];
        for (i, src) in s.sources.iter().enumerate().take(MAX_SOURCES) {
            let sub = format!("{} \u{b7} {}{}{}", if src.folder { "folder or stick" } else { "address" }, src.location, if src.pinned { " \u{b7} key checked" } else { "" }, if s.publish_target == src.id { " \u{b7} publishing goes here" } else { "" });
            if s.admin {
                rows.push(SRow::switch(&src.name, &sub, src.enabled, A_SRC_TOGGLE + i as u32));
                if src.pinned && s.publish_target != src.id {
                    rows.push(SRow::go(&format!("Publish to {}", src.name), "Your own apps go to this store.", A_SRC_PUBLISH + i as u32));
                }
            } else {
                rows.push(SRow::say(&format!("{}{}", src.name, if src.enabled { "" } else { " (off)" }), &sub));
            }
        }
        y = draw(c, y, Group::new("Catalogs", rows));
        if s.admin {
            let mut add = vec![
                SRow::go("Add a catalog", "Read first: you compare its key's fingerprint with the one its owner gave you, then it is added with the key pinned.", A_ADD_URL),
                SRow::go("Add a folder or USB stick", "", A_ADD_FOLDER),
                SRow::go("Find USB sticks", "", A_STICKS),
            ];
            if !s.official_address.is_empty() {
                add.push(SRow::go("Add the official IYAKKI store", "", A_OFFICIAL));
            }
            y = draw(c, y, Group::new("Add a store", add));
            if !s.sources.is_empty() {
                let rm: Vec<SRow> = s.sources.iter().enumerate().take(MAX_SOURCES).map(|(i, src)| SRow::go(&format!("Remove {}", src.name), "Asks first. What you installed from it stays.", A_SRC_REMOVE + i as u32)).collect();
                y = draw(c, y, Group::new("Remove a catalog", rm));
            }
        }
        // the private store
        let status = if s.private_status.is_empty() { "Your own app store in a cluster: none yet." } else { s.private_status.as_str() };
        let mut ps = vec![SRow::say("Your private store", status)];
        if s.admin {
            ps.push(SRow::go("Deploy a private store to k3s", "", A_DEPLOY));
            ps.push(SRow::go("Repair, reset or remove the private store", "Asks what to do first.", A_REPAIR));
        }
        y = draw(c, y, Group::new("Private store", ps));
        // discover
        let line = if s.catalog_switch {
            "The catalog is shown: Discover and the built-in listings are there."
        } else if !s.sources.is_empty() {
            "The switch is off, but a catalog is added, so Discover stays visible."
        } else {
            "The catalog is hidden: the store shows only what is installed."
        };
        let discover = if s.admin { SRow::switch("Show the catalog", line, s.catalog_switch, A_SHOW) } else { SRow::say("Show the catalog", line) };
        y = draw(c, y, Group::new("Discover", vec![discover]));
        // updates
        let daily = if s.daily_check { "On: once a day it asks only the stores you added and leaves one notice." } else { "Off: nothing is asked unless you press Check for news." };
        let upd = if s.admin { SRow::switch("Daily check", daily, s.daily_check, A_DAILY) } else { SRow::say("Daily check", daily) };
        y = draw(c, y, Group::new("Updates", vec![upd]));
        // licences and keys: the whole key, grouped so it wraps, on its own lines
        let mut lk = vec![SRow::go("Add a licence", "", A_LICENCE), SRow::go("Install from a file", "", A_FROM_FILE)];
        if s.licence_waiting {
            lk.push(SRow::go("Add the licence that is waiting", "", A_LICENCE_WAITING));
        }
        if s.admin {
            lk.push(SRow::go("Trust a publisher key", "", A_TRUST_KEY));
        }
        for (key, label) in &s.trusted_keys {
            let grouped: Vec<String> = key.chars().collect::<Vec<char>>().chunks(8).map(|ch| ch.iter().collect::<String>()).collect();
            lk.push(SRow::say(&format!("Trusted key: {label}"), &grouped.join(" ")));
        }
        if s.release_keys.is_empty() {
            lk.push(SRow::say("IYAKKI release keys", "None pinned in this build yet, so only built-in items are Official."));
        }
        for id in &s.release_keys {
            lk.push(SRow::say(&format!("IYAKKI release key {id}"), ""));
        }
        if !s.revocation.is_empty() {
            lk.push(SRow::say("Revocation list", &s.revocation));
        }
        y = draw(c, y, Group::new("Licences and keys", lk));
        // Q-UX1 (owner 2026-12-03): what is not available yet is a note under one heading at the bottom, never a grey row between the live rows.
        // To remove when the official store is published: delete this block.
        if s.admin && s.official_address.is_empty() {
            y = draw(c, y, Group::new("Not available yet", vec![SRow::say("The official IYAKKI store", "Coming soon: its address has not been published yet.")]));
        }
        let _ = Control::None;
        y + gap
    }
}
