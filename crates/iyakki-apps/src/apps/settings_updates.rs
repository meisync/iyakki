//! Settings -> System update: the Update centre for a person who is not a developer (docs/UPDATES.md).
//!
//! Shows the installed version and the one kept before it, finds update packs in a folder or on a USB stick, says in plain words
//! what an install changes and what needs a yes (another variant, an older version, no signature), installs with the previous
//! version kept (the engine is `iyakki_agent::devmode::centre`, which is the developer-mode update with its safety rules), rolls back
//! to the kept version, and tells what the first start after an update found. It writes only the device's own boot files and the
//! engine's folders on the data volume, and it never restarts the computer: it says when to.

use super::*;
use super::system_port::UpdatesPort;
use iyakki_agent_api::{UpdateCentre, UpdateFound, UpdatePreview, UpdateTrust, UpdateVersions};
use iyakki_shared::store_updatecheck as chk;

/// What the next `y` confirms.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum UpdAsk {
    #[default]
    None,
    Install,
    Rollback,
    /// The review of the system components the pinned store offers is shown; `y` approves it.
    Components,
    /// The switch of the GitHub releases source is shown; `y` flips it (F-UPD-39).
    GhSwitch,
}

/// The store, the channel and the review the person is looking at (what `y` approves).
pub(super) type CompReview = iyakki_agent_api::ComponentReview;

#[derive(Default)]
pub(super) struct UpdPanel {
    /// A fake machine for the setup wizards (tests); `None`: this machine's store.
    pub(super) wiz_be: Option<Arc<dyn iyakki_shared::wizardtools::Backend>>,
    pub(super) centre: Option<Arc<dyn UpdateCentre>>,
    /// Folders to look in instead of the usual mount points (tests), and the folder the person typed.
    pub(super) roots: Option<Vec<std::path::PathBuf>>,
    pub(super) folder: String,
    pub(super) found: Vec<UpdateFound>,
    pub(super) sel: usize,
    pub(super) preview: Option<Result<UpdatePreview, String>>,
    pub(super) ask: UpdAsk,
    pub(super) versions: Option<UpdateVersions>,
    pub(super) notice: Option<String>,
    pub(super) loaded: bool,
    /// An install or a rollback is running in the background job.
    pub(super) running: bool,
    pub(super) boot_id: Option<String>,
    /// The last update check as read from the data folder (re-read every two seconds while the page shows).
    pub(super) check: Option<(std::time::Instant, Option<chk::Report>)>,
    /// The component review shown now (filled by the background job that reads the store's list).
    pub(super) comp_review: Arc<std::sync::Mutex<Option<CompReview>>>,
    /// "Components from <store>: N newer" lines from the last check, re-read every two seconds.
    pub(super) comp_lines: Option<(std::time::Instant, Vec<String>)>,
    /// The last component install's result as read from the data folder (re-read every two seconds).
    pub(super) comp_result: Option<(std::time::Instant, Option<iyakki_shared::store_compapply::ApplyResult>)>,
}

/// Where USB sticks and other drives appear when they are mounted.
fn mount_dirs() -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    let subs = |p: &str| -> Vec<std::path::PathBuf> { std::fs::read_dir(p).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect() };
    for base in ["/media", "/mnt"] {
        out.extend(subs(base));
    }
    for u in subs("/run/media") {
        out.extend(subs(&u.to_string_lossy()));
    }
    out.truncate(16);
    out
}

impl SettingsApp {
    /// Use another engine, places to look and boot id (tests).
    #[cfg(any(test, feature = "testing"))]
    pub(crate) fn with_updates(mut self, centre: Arc<dyn UpdateCentre>, roots: Vec<std::path::PathBuf>, boot_id: &str) -> SettingsApp {
        self.storage.data_dir = centre.data();
        self.upd.centre = Some(centre);
        self.upd.roots = Some(roots);
        self.upd.boot_id = Some(boot_id.into());
        self
    }

    fn upd_centre(&mut self) -> Arc<dyn UpdateCentre> {
        let data = self.storage.data_dir.clone();
        self.upd.centre.get_or_insert_with(|| crate::agent().host_probe().update_centre(&data)).clone()
    }

    /// Read the versions, the note about the last start and the packs. Done once when the page opens and again on "Look again".
    fn upd_load(&mut self) {
        let c = self.upd_centre();
        let v = c.versions();
        let boot_id = self.upd.boot_id.clone().unwrap_or_else(|| crate::agent().host_probe().boot_id_now());
        if let Some(n) = c.after_boot(&v.running, &boot_id) {
            self.upd.notice = Some(n);
        }
        self.upd.versions = Some(c.versions());
        let mut roots = self.upd.roots.clone().unwrap_or_else(mount_dirs);
        // signed update files opened by the person or the assistant are unpacked here (F-UPD-01)
        roots.push(crate::agent().sysupdate_staged_root(&c.data()));
        if !self.upd.folder.is_empty() {
            roots.insert(0, std::path::PathBuf::from(&self.upd.folder));
        }
        let mut found = Vec::new();
        for r in roots {
            for f in c.find_packs(&r) {
                if !found.iter().any(|x: &UpdateFound| x.dir == f.dir) {
                    found.push(f);
                }
            }
        }
        self.upd.found = found;
        self.upd.sel = self.upd.sel.min(self.upd.found.len().saturating_sub(1));
        self.upd.loaded = true;
        self.upd.ask = UpdAsk::None;
        self.upd_preview();
    }

    pub(super) fn upd_preview(&mut self) {
        let c = self.upd_centre();
        self.upd.preview = self.upd.found.get(self.upd.sel).map(|f| c.preview(f));
    }

    pub(super) fn upd_len(&self) -> usize {
        self.upd.found.len()
    }

    pub(super) fn upd_folder_submit(&mut self, form: &Form) -> Result<String, String> {
        let pv = form.value(0).trim().to_string();
        if !pv.is_empty() && !std::path::Path::new(&pv).is_dir() {
            return Err(format!("{pv} is not a folder"));
        }
        self.upd.folder = pv;
        self.upd_load();
        Ok(format!("{} update(s) found.", self.upd.found.len()))
    }

    /// A signed update file (`.tgz` with its `.sig` next to it) is checked, unpacked where this page lists updates and selected.
    pub(super) fn upd_bundle_submit(&mut self, form: &Form, p: &dyn UpdatesPort) -> Result<String, String> {
        if !p.policy().manage_settings {
            return Err("only an administrator can open a system update file".into());
        }
        let pv = form.value(0).trim().to_string();
        if pv.is_empty() {
            return Err("give the path of the update file".into());
        }
        let c = self.upd_centre();
        let staged = c.open_file(std::path::Path::new(&pv))?;
        p.audit("system.update.bundle", &format!("opened {}", staged.version));
        self.upd_load();
        if let Some(i) = self.upd.found.iter().position(|f| f.dir == staged.dir) {
            self.upd.sel = i;
            self.upd.ask = UpdAsk::None;
            self.upd_preview();
        }
        Ok(format!("The signature is good. IYAKKI {} ({}) is listed below; press i to install it (nothing is installed yet).", staged.version, staged.variant))
    }

    /// A signed update at an https channel address is downloaded with its signature, checked before anything is unpacked, listed and selected
    /// (the same as opening a file; nothing is installed). The address is the person's: the official channel address waits for the owner.
    pub(super) fn upd_fetch_submit(&mut self, form: &Form, p: &dyn UpdatesPort) -> Result<String, String> {
        if !p.policy().manage_settings {
            return Err("only an administrator can download a system update".into());
        }
        let url = form.value(0).trim().to_string();
        if !url.starts_with("https://") {
            return Err("give the https address of the update file (it ends in .tgz; its signature is the same address with .sig added)".into());
        }
        let host = url.trim_start_matches("https://").split('/').next().unwrap_or("").to_string();
        let c = self.upd_centre();
        let staged = c.fetch_file(&url).inspect_err(|_| p.audit("system.update.fetch", &format!("refused from {host}")))?;
        p.audit("system.update.fetch", &format!("opened {} from {host}", staged.version));
        self.upd_load();
        if let Some(i) = self.upd.found.iter().position(|f| f.dir == staged.dir) {
            self.upd.sel = i;
            self.upd.ask = UpdAsk::None;
            self.upd_preview();
        }
        Ok(format!("The signature is good. IYAKKI {} ({}) was downloaded from {host} and is listed below; press i to install it (nothing is installed yet).", staged.version, staged.variant))
    }

    /// One line per setup wizard that an install or update of the person's apps queued, with what it asks and runs when the app is installed.
    pub(super) fn upd_wizard_lines(&self, p: &dyn UpdatesPort) -> Vec<String> {
        p.store_api()
            .pending_wizards(&p.user_name())
            .iter()
            .map(|w| {
                let pv = &w.pending;
                let what = if w.outline.is_empty() { String::new() } else { format!(": {}", w.outline) };
                format!("{} - {} ({}){what}", pv.app, if pv.title.is_empty() { &pv.wizard } else { &pv.title }, pv.trigger)
            })
            .collect()
    }

    pub(super) fn handle_updates(&mut self, k: &Key, p: &dyn UpdatesPort) {
        if !self.upd.loaded {
            self.upd_load();
        }
        // a finished install or rollback: read everything again
        if self.upd.running && self.job.is_none() {
            self.upd.running = false;
            self.upd_load();
        }
        match k {
            Key::Up | Key::Down => {
                let n = self.upd.found.len();
                if n > 0 {
                    self.upd.sel = if matches!(k, Key::Up) { (self.upd.sel + n - 1) % n } else { (self.upd.sel + 1) % n };
                    self.upd.ask = UpdAsk::None;
                    self.upd_preview();
                }
            }
            Key::Char('w') if self.wiz_available(p) => {
                self.wiz_start(p);
            }
            Key::Char('a') if !self.upd_wizard_lines(p).is_empty() => {
                self.hw.ask_open_item("chat", "");
            }
            Key::Char('s') => {
                self.upd_load();
                self.ok(format!("Looked again: {} update(s) found.", self.upd.found.len()));
            }
            Key::Char('f') => {
                if !self.admin(p) {
                    return;
                }
                let f = Form::new("Folder with an update").path("Folder (a USB stick shows up under /media or /run/media)", &self.upd.folder, "the folder that holds update.json, or a folder with such folders in it", crate::filepicker::PathKind::Folder, &[]);
                self.open_form(FormKind::UpdateFolder, f);
            }
            Key::Char('b') => {
                if !self.admin(p) {
                    return;
                }
                let f = Form::new("Open a signed update file").path("Update file (.tgz; its .sig file must be next to it)", "", "a system update file from a USB stick or a folder; the signature is checked before anything is unpacked", crate::filepicker::PathKind::File, &["tgz"]);
                self.open_form(FormKind::UpdateBundle, f);
            }
            Key::Char('d') => {
                if !self.admin(p) {
                    return;
                }
                let f = Form::new("Download a signed update").text("Address (https, ends in .tgz)", "", "https://example.org/iyakki-x.tgz: the signature is fetched from the same address with .sig added and checked before anything is unpacked");
                self.open_form(FormKind::UpdateFetch, f);
            }
            Key::Char('c') | Key::Char('m') | Key::Char('u') | Key::Char('t') => self.upd_check_key(k, p),
            Key::Char('g') => {
                if self.admin(p) {
                    self.upd_channel_next(p);
                }
            }
            Key::Char('v') => {
                if self.admin(p) {
                    self.upd_components_review(p);
                }
            }
            Key::Char('h') => {
                if !self.admin(p) {
                    return;
                }
                match p.store_api().components_github() {
                    Some((on, repo)) => {
                        self.upd.ask = UpdAsk::GhSwitch;
                        self.ok(format!("{} looking for IYAKKI updates on GitHub ({repo})? Nothing is downloaded by looking; you still approve every install. Press y to do it, n to cancel.", if on { "Stop" } else { "Start" }));
                    }
                    None => self.fail("The core did not serve the GitHub update setting, so this page cannot change it. Press s to look again."),
                }
            }
            Key::Char('n') => {
                self.upd.ask = UpdAsk::None;
                self.ok("Nothing was changed.");
            }
            Key::Char('i') | Key::Char('r') | Key::Char('y') => {
                if !self.admin(p) {
                    return;
                }
                self.upd_act(k, p);
            }
            _ => {}
        }
    }

    fn upd_act(&mut self, k: &Key, p: &dyn UpdatesPort) {
        if self.job.is_some() {
            return self.fail("An update is being written. Do not remove the drive or switch the computer off.");
        }
        let c = self.upd_centre();
        let user = p.user_name();
        match (k, self.upd.ask) {
            (Key::Char('i'), _) => {
                let Some(f) = self.upd.found.get(self.upd.sel) else { return self.fail("Choose an update first (f to pick a folder, s to look again).") };
                match &self.upd.preview {
                    Some(Ok(pv)) => {
                        self.upd.ask = UpdAsk::Install;
                        let extra = if pv.confirm.is_empty() { String::new() } else { format!(" It needs your yes: {}.", pv.confirm.join("; ")) };
                        self.ok(format!("Install IYAKKI {} over {}?{extra} Press y to do it, n to cancel.", f.version, pv.from));
                    }
                    Some(Err(e)) => self.fail(format!("This update cannot be installed: {e}")),
                    None => {}
                }
            }
            (Key::Char('r'), _) => {
                let v = c.versions();
                match v.previous {
                    Some(pv) => {
                        self.upd.ask = UpdAsk::Rollback;
                        self.ok(format!("Roll back to IYAKKI {pv}? The version on the boot partition ({}) is kept. Your files are not touched and nothing restarts by itself. Press y to do it, n to cancel.", v.on_disk));
                    }
                    None => self.fail("No previous version is kept on this device, so there is nothing to roll back to."),
                }
            }
            (Key::Char('y'), UpdAsk::Install) => {
                let Some(f) = self.upd.found.get(self.upd.sel).cloned() else { return };
                self.upd.ask = UpdAsk::None;
                self.upd.running = true;
                p.audit("system.update.install", &format!("{} from {}", f.version, f.dir.display()));
                self.start("Installing the update", move || JobOut::Msg(c.install(&f, true, &user)));
            }
            (Key::Char('y'), UpdAsk::Rollback) => {
                self.upd.ask = UpdAsk::None;
                self.upd.running = true;
                p.audit("system.update.rollback", "to the previous version");
                self.start("Rolling back", move || JobOut::Msg(c.rollback(&user)));
            }
            (Key::Char('y'), UpdAsk::Components) => {
                let Some(review) = self.upd.comp_review.lock().ok().and_then(|g| g.clone()) else { return self.fail("The review is not ready yet.") };
                self.upd.ask = UpdAsk::None;
                self.upd.running = true;
                p.audit("system.components.apply", &format!("{} ({} part(s), {} to download)", review.store, review.review.parts, iyakki_shared::store_compapply::human(review.review.download)));
                let api = p.store_api().clone();
                self.upd.comp_result = None;
                self.start("Installing system components", move || {
                    // pressing y is the approval of exactly this review; the result (applied, refused with the reason, or failed and rolled back)
                    // is kept on the page and in the inbox, not only in this message
                    JobOut::Msg(api.components_apply(&review, &user))
                });
            }
            (Key::Char('y'), UpdAsk::GhSwitch) => {
                self.upd.ask = UpdAsk::None;
                let Some((on, _)) = p.store_api().components_github() else { return self.fail("The core did not serve the GitHub update setting.") };
                p.audit("settings.github_update", if on { "off" } else { "on" });
                match p.store_api().components_github_set(Some(!on), "") {
                    Ok(m) => self.ok(m),
                    Err(e) => self.fail(e),
                }
            }
            (Key::Char('y'), UpdAsk::None) => self.fail("There is nothing to confirm. Press i to install or r to roll back."),
            _ => {}
        }
    }

    pub(super) fn updates_buttons(&self) -> Vec<Btn> {
        let mut v = vec![("Install", ACCENT, 'i'), ("Roll back", TEXT, 'r'), ("Choose folder", TEXT, 'f'), ("Open update file", TEXT, 'b'), ("Download update", TEXT, 'd'), ("Look again", TEXT, 's'), ("Check for updates", TEXT, 'c'), ("How often", TEXT, 'm'), ("Update list address", TEXT, 'u'), ("Use a store", TEXT, 't'), ("Review and apply", TEXT, 'v'), ("Channel", TEXT, 'g'), ("GitHub updates", TEXT, 'h')];
        if self.upd.ask != UpdAsk::None {
            v.insert(0, ("Yes, do it", ERR, 'y'));
            v.insert(1, ("No", TEXT, 'n'));
        }
        v
    }

    pub(super) fn render_updates(&mut self, g: &mut Gfx, a: R, s: f32, p: &dyn UpdatesPort) {
        if !self.upd.loaded || (self.upd.running && self.job.is_none()) {
            self.upd.running = false;
            self.upd_load();
        }
        let mut y = a.y;
        let bottom = a.y + a.h;
        let line = |g: &mut Gfx, y: &mut f32, size: f32, col: [u8; 4], face: Face, text: &str| {
            for l in g.wrap(size * s, text, face, a.w) {
                if *y + size * s * 1.3 > bottom {
                    return;
                }
                g.text(a.x, *y, size * s, col, &l, face);
                *y += size * s * 1.45;
            }
        };
        if let Some(v) = self.upd.versions.clone() {
            line(g, &mut y, 15.0, TEXT, Face::Bold, &format!("Installed: IYAKKI {} ({})", v.on_disk, if v.variant.is_empty() { "variant unknown" } else { &v.variant }));
            if v.on_disk != v.running {
                line(g, &mut y, 13.0, crate::fx::AMBER, Face::Sans, &format!("Running now: {}. Restart to use {}; the computer does not restart by itself.", v.running, v.on_disk));
            }
            line(g, &mut y, 13.0, MUTED, Face::Sans, &match &v.previous {
                Some(pv) => format!("Kept before it: IYAKKI {pv} (Roll back puts it back; the boot menu also lists it as \"IYAKKI (previous version)\")."),
                None => "No previous version is kept yet. The first update keeps the one you have now.".to_string(),
            });
            if let Some(t) = &v.interrupted {
                line(g, &mut y, 13.0, crate::fx::AMBER, Face::Bold, t);
            }
        }
        if let Some(n) = self.upd.notice.clone() {
            line(g, &mut y, 13.0, OK, Face::Sans, &n);
        }
        if self.job.is_some() {
            line(g, &mut y, 14.0, crate::fx::AMBER, Face::Bold, "Writing the update. Do not remove the drive or switch the computer off.");
        }
        y += 6.0 * s;
        for (text, col, face) in self.upd_check_lines(p) {
            line(g, &mut y, 13.0, col, face, &text);
        }
        y += 6.0 * s;
        // the compat report in short (F-CORE-19): which versions meet here; the full lines are in `iyakki dev info` and the support bundle
        for text in self.upd_compat_lines(p) {
            line(g, &mut y, 12.0, DIM, Face::Sans, &text);
        }
        y += 6.0 * s;
        // setup steps that an installed or updated app brought (F-CORE-24): a plain list; the assistant runs them with the person
        let waiting = self.upd_wizard_lines(p);
        if !waiting.is_empty() {
            line(g, &mut y, 14.0, TEXT, Face::Bold, "Setup steps waiting");
            for text in &waiting {
                line(g, &mut y, 13.0, MUTED, Face::Sans, text);
            }
            line(g, &mut y, 13.0, DIM, Face::Sans, "Press w to answer the questions here (a secret is typed here, never in the chat); the steps that check or move data show what they do and wait for y. Press a to do it with the assistant instead.");
            y += 6.0 * s;
        }
        if self.upd.found.is_empty() {
            line(g, &mut y, 14.0, MUTED, Face::Sans, "No update found. Put the update folder or USB stick in, then press Look again, or Choose folder.");
        } else {
            line(g, &mut y, 13.0, DIM, Face::Sans, "Updates found (Up/Down to choose):");
            for (i, f) in self.upd.found.clone().iter().enumerate() {
                if y + 20.0 * s > bottom {
                    break;
                }
                let trust = match &f.trust {
                    UpdateTrust::Signed => "signed",
                    UpdateTrust::Unsigned => "not signed",
                    UpdateTrust::Bad(_) => "WRONG signature",
                };
                let t = g.fit(14.0 * s, &format!("{} IYAKKI {} ({}, {trust}) {}", if i == self.upd.sel { ">" } else { " " }, f.version, f.variant, f.dir.display()), if i == self.upd.sel { Face::Bold } else { Face::Sans }, a.w);
                g.text(a.x, y, 14.0 * s, if i == self.upd.sel { ACCENT } else { TEXT }, &t, if i == self.upd.sel { Face::Bold } else { Face::Sans });
                y += 20.0 * s;
            }
            y += 4.0 * s;
            match self.upd.preview.clone() {
                Some(Ok(pv)) => {
                    for l in pv.lines.clone() {
                        let col = if l.starts_with("Needs your yes") { crate::fx::AMBER } else { MUTED };
                        line(g, &mut y, 13.0, col, Face::Sans, &l);
                    }
                }
                Some(Err(e)) => line(g, &mut y, 13.0, ERR, Face::Sans, &format!("Cannot be installed: {e}")),
                None => {}
            }
        }
    }
}

impl SettingsApp {
    /// Two lines of the compat report: the versions, and the peers and deprecated names (administrators see the peers by name in `dev info`).
    pub(super) fn upd_compat_lines(&self, p: &dyn UpdatesPort) -> Vec<String> {
        let l = p.compat_lines();
        let mut v = vec![format!("Compatibility: {}", l.first().cloned().unwrap_or_default())];
        let peers = l.iter().filter(|x| x.starts_with("peer ")).count();
        let dep = l.iter().find(|x| x.starts_with("deprecated names:")).cloned().unwrap_or_else(|| format!("{} deprecated name(s) announced", l.iter().filter(|x| x.starts_with("deprecated ")).count()));
        v.push(format!("{peers} paired computer(s) shown · {dep}"));
        v
    }
}

// -------------------------------------------------------------------------------------------- the update check (F-UPD-04)

impl SettingsApp {
    fn upd_report(&mut self, p: &dyn UpdatesPort) -> Option<chk::Report> {
        if let Some((at, r)) = &self.upd.check {
            if at.elapsed() < std::time::Duration::from_secs(2) {
                return r.clone();
            }
        }
        let r = p.store_api().update_report();
        self.upd.check = Some((std::time::Instant::now(), r.clone()));
        r
    }

    fn upd_check_settings(p: &dyn UpdatesPort) -> chk::CheckSettings {
        p.settings_get().update_check
    }

    fn upd_check_save(&mut self, p: &dyn UpdatesPort, what: &str, f: impl FnOnce(&mut chk::CheckSettings)) -> bool {
        let mut f = Some(f);
        match p.settings_update(&mut |s| {
            if let Some(f) = f.take() {
                f(&mut s.update_check)
            }
        }) {
            Ok(()) => {
                p.audit("settings.update_check", what);
                true
            }
            Err(e) => {
                self.fail(e.message());
                false
            }
        }
    }

    /// `v`: read the signed component list of the pinned store, show the review (what changes, sizes, restart, what is kept) and wait for
    /// `y`. Nothing is downloaded or written until then.
    fn upd_components_review(&mut self, p: &dyn UpdatesPort) {
        if self.job.is_some() {
            return self.fail("Another operation is still running.");
        }
        self.upd.ask = UpdAsk::Components;
        *self.upd.comp_review.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let (api, slot) = (p.store_api().clone(), self.upd.comp_review.clone());
        let channel = api.components_channel();
        self.start("Reading the component list", move || match api.components_review(&channel) {
            Ok(rev) => {
                let first = rev.review.text.lines().next().unwrap_or("").to_string();
                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some(rev);
                JobOut::Msg(Ok(format!("{first} Press y to install it, n to cancel.")))
            }
            Err(e) => JobOut::Msg(Err(e)),
        });
    }

    /// `g`: the next channel (stable, beta, nightly), kept for this computer; check, review and install use it.
    fn upd_channel_next(&mut self, p: &dyn UpdatesPort) {
        use iyakki_shared::store_compapply as ca;
        let next = ca::next_channel(&p.store_api().components_channel());
        match p.store_api().components_set_channel(next) {
            Ok(()) => {
                p.audit("settings.components_channel", next);
                // what was reviewed or counted belonged to the other channel
                self.upd.ask = UpdAsk::None;
                *self.upd.comp_review.lock().unwrap_or_else(|e| e.into_inner()) = None;
                self.upd.comp_lines = None;
                self.ok(format!("{} Press Check for updates to look again.", ca::channel_sentence(next)));
            }
            Err(e) => self.fail(e),
        }
    }

    /// (name, announcement address) of every enabled store that was added with its key checked.
    fn upd_stores(p: &dyn UpdatesPort) -> Vec<(String, String)> {
        p.store_api().update_announce_stores()
    }

    /// `c` check now, `m` how often, `u` the address of the system update list. Administrators only.
    pub(super) fn upd_check_key(&mut self, k: &Key, p: &dyn UpdatesPort) {
        if !self.admin(p) {
            return;
        }
        let cur = Self::upd_check_settings(p);
        match k {
            Key::Char('m') => {
                let mode = cur.mode.next();
                if self.upd_check_save(p, &format!("mode={mode:?}"), |s| s.mode = mode) {
                    self.ok(format!("Checking for updates: {}.", mode.label()));
                }
            }
            Key::Char('t') => {
                // the stores added with their key checked: each announces IYAKKI at <store>/v1/system.json, signed with that key
                let stores = Self::upd_stores(p);
                if stores.is_empty() {
                    return self.fail("No store with a checked key is added yet. Add your private store in the STORE (Settings) first.");
                }
                let at = stores.iter().position(|(_, url)| *url == cur.system_url).map_or(0, |i| (i + 1) % stores.len());
                let (name, url) = stores[at].clone();
                if self.upd_check_save(p, &format!("system_url={url} (store {name})"), |s| s.system_url = url.clone()) {
                    self.upd.check = None;
                    self.ok(format!("The update list is now {name}'s announcement{}. Press Check for updates to try it. Nothing is downloaded from it.", if stores.len() > 1 { " (press Use a store again for the next store)" } else { "" }));
                }
            }
            Key::Char('u') => {
                let f = Form::new("Address of the update list").with_note("Where the newest IYAKKI version is announced (a small JSON file with the version). Leave it empty to check apps only. Nothing is downloaded from it; it only says what is new.").text("Address", &cur.system_url, "https://updates.example.org/iyakki/index.json");
                self.open_form(FormKind::UpdateSource, f);
            }
            _ => {
                if cur.mode == chk::Mode::Off {
                    return self.fail("Checking for updates is off. Press m to turn it on.");
                }
                let v = self.upd.versions.clone().unwrap_or_else(|| self.upd_centre().versions());
                let (api, policy, user) = (p.store_api().clone(), p.policy(), p.user_name());
                p.audit("system.update.check", "now");
                self.upd.check = None;
                self.start("Checking for updates", move || {
                    let rep = api.update_check_run(&policy, &user, &cur, &v.running, &v.variant);
                    // the same look at the pinned stores' system components (reads signed lists only), kept for the page's line
                    api.components_check_all();
                    JobOut::Msg(Ok(match (rep.count(), rep.errors.len()) {
                        (0, 0) => "Everything is up to date.".to_string(),
                        (0, e) => format!("Nothing new found, but {e} source(s) could not be reached."),
                        (n, 0) => format!("{n} update(s) available. Nothing was downloaded or installed."),
                        (n, e) => format!("{n} update(s) available; {e} source(s) could not be reached. Nothing was downloaded or installed."),
                    }))
                });
            }
        }
    }

    pub(super) fn upd_source_submit(&mut self, p: &dyn UpdatesPort, form: &Form) -> Result<String, String> {
        if !self.admin(p) {
            return Ok(String::new());
        }
        let url = chk::check_url(&form.value(0))?;
        if self.upd_check_save(p, "system_url", |s| s.system_url = url.clone()) {
            Ok(if url.is_empty() { "No system update list: only apps are checked.".to_string() } else { "Address saved. Press Check for updates to try it.".to_string() })
        } else {
            Err("Could not save.".into())
        }
    }

    /// The lines under the versions: how often, when it last looked, what it found, and what it does not do.
    pub(super) fn upd_check_lines(&mut self, p: &dyn UpdatesPort) -> Vec<(String, [u8; 4], Face)> {
        let cfg = Self::upd_check_settings(p);
        let mut out = vec![(format!("Checking for updates: {}.{}", cfg.mode.label(), if cfg.system_url.is_empty() { " Apps in your store sources are checked; no system update list is set." } else { " Your apps and the system update list are checked." }), TEXT, Face::Bold)];
        if let Some((name, _)) = Self::upd_stores(p).into_iter().find(|(_, url)| *url == cfg.system_url) {
            out.push((format!("The update list is the announcement of {name} (signed with the key you confirmed)."), MUTED, Face::Sans));
        }
        if cfg.mode == chk::Mode::Daily {
            out.push(("This computer cannot tell a metered connection yet, so a daily check also runs on one.".into(), MUTED, Face::Sans));
        }
        out.push((iyakki_shared::store_compapply::channel_sentence(&p.store_api().components_channel()), MUTED, Face::Sans));
        match p.store_api().components_github() {
            Some((on, repo)) => out.push((format!("Look for IYAKKI updates on GitHub: {} ({repo}).", if on { "on" } else { "off" }), if on { OK } else { MUTED }, Face::Sans)),
            None => out.push(("GitHub updates: not read from the core. Press s to look again.".into(), crate::fx::AMBER, Face::Sans)),
        }
        // the last install's result stays until the next action
        let res = match &self.upd.comp_result {
            Some((at, r)) if at.elapsed() < std::time::Duration::from_secs(2) => r.clone(),
            _ => {
                let r = p.store_api().components_last_result();
                self.upd.comp_result = Some((std::time::Instant::now(), r.clone()));
                r
            }
        };
        if let Some(r) = res {
            use iyakki_shared::store_compapply::{result_headline, Outcome};
            let col = match r.outcome {
                Outcome::Applied => OK,
                Outcome::Refused => crate::fx::AMBER,
                Outcome::Failed | Outcome::RolledBack => ERR,
            };
            out.push((result_headline(&r, iyakki_clock::now_unix()), col, Face::Bold));
            out.extend(r.text.lines().take(6).map(|l| (l.to_string(), col, Face::Sans)));
        }
        let cached = self.upd.comp_lines.as_ref().filter(|(at, _)| at.elapsed() < std::time::Duration::from_secs(2)).map(|(_, l)| l.clone());
        let comp = cached.unwrap_or_else(|| {
            let l: Vec<String> = p.store_api().components_check_lines();
            self.upd.comp_lines = Some((std::time::Instant::now(), l.clone()));
            l
        });
        for l in comp {
            let newer = !l.ends_with("up to date.") && !l.contains("could not check");
            out.push((l, if newer { crate::fx::AMBER } else { MUTED }, Face::Sans));
        }
        if self.upd.ask == UpdAsk::Components {
            if let Some(rev) = self.upd.comp_review.lock().ok().and_then(|g| g.clone()) {
                out.extend(rev.review.text.lines().map(|l| (l.to_string(), TEXT, Face::Sans)));
                out.push(("Press y to approve this and install, n to cancel. Nothing is downloaded until you do.".into(), crate::fx::AMBER, Face::Bold));
            }
        }
        match self.upd_report(p) {
            None => out.push(("Not checked yet. Press Check for updates.".into(), MUTED, Face::Sans)),
            Some(r) => {
                let when = iyakki_shared::store_compapply::ago_text(iyakki_clock::now_unix().saturating_sub(r.checked_at));
                out.push((format!("Last checked {when}. {}", match r.count() { 0 => "Everything is up to date.".to_string(), n => format!("{n} update(s) available. Nothing is downloaded or installed until you do it yourself.") }), if r.count() > 0 { crate::fx::AMBER } else { OK }, Face::Sans));
                for u in r.updates.iter().take(6) {
                    let what = match u.kind {
                        chk::Kind::System => format!("System: IYAKKI {} -> {}. Get the update pack and install it from a folder or stick below.{}", u.from, u.to, if u.note.is_empty() { String::new() } else { format!(" {}", u.note) }),
                        chk::Kind::App => format!("App: {} {} -> {} ({}).{}", u.title, u.from, u.to, u.source, if u.needs_review() { format!(" Asks for new permissions: {}. Read them in the STORE before you update.", u.new_permissions.join(", ")) } else { String::new() }),
                    };
                    out.push((what, if u.needs_review() { crate::fx::AMBER } else { TEXT }, Face::Sans));
                }
                for (src, why) in r.errors.iter().take(3) {
                    out.push((format!("{src}: {why}"), ERR, Face::Sans));
                }
            }
        }
        out
    }
}
