//! Settings -> Backup and restore as a `SettingsPanel` (deep link `tab:backup`, alias `restore`): one file with a person's own data, written to a folder or stick
//! they choose, and a restore from such a file. The rules, the format and the checks are the engine's, behind [`BackupPort`]; the page asks, shows what is
//! included and what a file contains, and follows the work by asking the port how far it has come (no thread here).
//!
//! Passphrases are typed in masked fields and go to the port as [`Secret`]s; they are never in an audit line, a message or the display list. Keys: `b` back up,
//! `o` open a file, Space or Enter include or leave out (restore or skip in an opened file), `r` restore the chosen, `c` close the file, `k` look again, `h`
//! schedule, `u` schedule off, `n` to a network share, `y` the machine's own data, `z` restore it, `l` add a link to a chain, `t` restore from a chain, `s` stop
//! the running backup, Esc leaves.

use std::collections::BTreeSet;

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::tokens::Space;

use crate::cards::{self, CardSpec};
use crate::draw::{Ink, Tone};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::settingrows::{self, Group, Row};
use crate::page::{Acts, Modals, Out, Shell};
use crate::ports::{BackupArea, BackupContents, BackupJob, BackupPort, BackupState, ScheduleView, Secret};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "backup restore copy save data usb stick drive archive export import recover lost passphrase encrypt bookmarks flows dashboards recordings chats vault";

const A_FORM: u32 = 2000;
/// A pane narrower than this many text sizes shows each area of the list in two short lines.
const SMALL_WINDOW_EM: f32 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Make,
    Open,
    Close,
    Restore,
    Look,
    Schedule,
    ScheduleOff,
    Share,
    System,
    SystemRestore,
    Chain,
    Link,
    Stop,
    Toggle(usize),
    /// The "More" menu of the backup card, and its details.
    Menu,
    Body,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Make,
    Open,
    Restore,
    Schedule,
    Share,
    System,
    Link,
    SystemRestore,
    ChainRestore,
}

pub struct BackupPanel {
    shell: Shell<Act>,
    modals: Modals<Kind>,
    st: State,
}

struct State {
    port: Box<dyn BackupPort>,
    off: BTreeSet<String>,
    pick: BTreeSet<String>,
    loaded: Option<BackupContents>,
    sel: usize,
    status: Option<(bool, String)>,
    progress: Option<(String, u64, u64)>,
    last_dir: String,
    menu: bool,
    shown: bool,
}

fn secret_pair(f: &ModalForm, a: usize, b: usize, min: usize, required: bool, why: &str) -> Result<Option<Secret>, String> {
    let (x, y) = (f.raw(a), f.raw(b));
    if x != y {
        return Err("The two passphrases differ.".into());
    }
    if x.is_empty() {
        return if required { Err(why.into()) } else { Ok(None) };
    }
    if x.chars().count() < min {
        return Err(format!("The passphrase needs at least {min} characters{}.", if required { "" } else { " (or leave it empty for no encryption)" }));
    }
    Ok(Some(Secret::new(&x)))
}

fn split(s: &str, by: char) -> Vec<String> {
    s.split(by).map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect()
}

impl BackupPanel {
    pub fn new(port: Box<dyn BackupPort>) -> BackupPanel {
        let last_dir = port.default_folder();
        BackupPanel { shell: Shell::default(), modals: Modals::default(), st: State { port, off: BTreeSet::new(), pick: BTreeSet::new(), loaded: None, sel: 0, status: None, progress: None, last_dir, menu: false, shown: false } }
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.st.status.as_ref()
    }

    /// A form or question is open over the page.
    pub fn modal_open(&self) -> bool {
        self.modals.is_open()
    }
}

impl State {
    fn say(&mut self, ok: bool, t: impl Into<String>) {
        self.status = Some((ok, t.into()));
    }

    fn on(&self) -> Vec<String> {
        self.port.all_area_ids().into_iter().filter(|a| !self.off.contains(a)).collect()
    }

    fn rows(&self) -> Vec<BackupArea> {
        self.rows_result().unwrap_or_default()
    }

    /// F-SDK-7498: the areas, or the core's refusal to answer (never shown as an empty list).
    fn rows_result(&self) -> Result<Vec<BackupArea>, String> {
        match &self.loaded {
            Some(l) => Ok(l.areas.clone()),
            None => self.port.areas(),
        }
    }

    fn busy(&self) -> bool {
        self.progress.is_some()
    }

    fn poll(&mut self) {
        match self.port.poll() {
            BackupState::Idle => self.progress = None,
            BackupState::Running { words, done, total } => self.progress = Some((words, done, total)),
            BackupState::Finished(r) => {
                self.progress = None;
                match r {
                    Ok((msg, contents)) => {
                        if let Some(c) = contents {
                            self.pick.clear();
                            self.loaded = Some(c);
                            self.sel = 0;
                        }
                        self.say(true, msg);
                    }
                    Err(e) => self.say(false, e),
                }
            }
        }
    }

    fn start(&mut self, job: BackupJob, working: &str) -> Result<String, String> {
        self.port.start(job)?;
        self.progress = Some((working.to_string(), 0, 0));
        Ok(working.to_string())
    }

    fn need_some(&mut self) -> bool {
        if self.on().is_empty() {
            self.say(false, "Everything is switched off: choose at least one thing to include (Space).");
            return false;
        }
        true
    }

    fn act(&mut self, a: Act, m: &mut Modals<Kind>) {
        let free = self.loaded.is_none();
        match a {
            Act::Menu => {
                self.menu = !self.menu;
                return;
            }
            Act::Body => {
                self.shown = !self.shown;
                return;
            }
            _ => self.menu = false,
        }
        match a {
            Act::Menu | Act::Body => {}
            Act::Toggle(i) => {
                self.sel = i;
                self.toggle();
            }
            Act::Look => {}
            Act::Stop => {
                if self.busy() {
                    self.port.stop();
                    self.say(true, "Stopping the backup: the half file is removed.");
                } else {
                    self.say(false, "No backup is running.");
                }
            }
            Act::Make if free => {
                if self.need_some() {
                    let f = ModalForm::new(A_FORM, "Back up your data")
                        .path("Folder or stick to write to", &self.last_dir, "a folder you choose, for example on your USB stick; nothing is chosen for you")
                        .secret("Passphrase (optional)", "empty: the file is NOT encrypted. 8 or more characters to encrypt it")
                        .secret("Repeat the passphrase", "only when you typed one above");
                    m.open_form(Kind::Make, f);
                }
            }
            Act::Open => {
                let f = ModalForm::new(A_FORM, "Open a backup file").path("Backup file", "", "a file ending in .iybak").secret("Passphrase (only if it was encrypted)", "leave empty for a file that is not encrypted");
                m.open_form(Kind::Open, f);
            }
            Act::Close if !free => {
                self.loaded = None;
                self.pick.clear();
                self.port.close_file();
                self.say(true, "Closed the backup file.");
            }
            Act::Restore => {
                let Some(l) = &self.loaded else { return self.say(false, "Open a backup file first (o).") };
                let names: Vec<&str> = l.areas.iter().filter(|a| self.pick.contains(&a.id)).map(|a| a.id.as_str()).collect();
                if names.is_empty() {
                    return self.say(false, "Choose what to restore first: Up/Down and Space on each thing you want back.");
                }
                let mut f = ModalForm::new(A_FORM, &format!("Restore {}", names.join(", "))).text("Type RESTORE to confirm (what is there now is kept as a copy)", "", "RESTORE");
                if !l.same_account {
                    f = f.text(&format!("This backup belongs to \u{201C}{}\u{201D}: type that name to restore it into your folder", l.account), "", &l.account);
                }
                m.open_form(Kind::Restore, f);
            }
            Act::Schedule if free => {
                let s = self.port.schedule();
                let dest = if s.dest.is_empty() { self.last_dir.clone() } else { s.dest.clone() };
                let f = ModalForm::new(A_FORM, "Back up on a schedule")
                    .text("Every how many days (1 to 31)", &s.every_days.to_string(), "1 is every day")
                    .text("From which hour (0 to 23)", &s.hour.to_string(), "a computer that was off runs it when you next sign in")
                    .path("Folder to write to", &dest, "a folder that exists, for example on your USB stick")
                    .text("Keep how many files (1 to 50)", &s.keep.to_string(), "older ones of yours in that folder are removed after a good run")
                    .path("Passphrase file (empty: NOT encrypted)", &s.passphrase_file, "a file you made; its first line is the passphrase (8 or more characters). Nothing is typed here")
                    .text("Network share instead of the folder (optional)", &s.share, "smb://host/share/folder or nfs://host/export; mounted only while the backup runs")
                    .path("Share credentials file (SMB)", &s.credentials_file, "a file you made: user name on the first line, password on the second")
                    .text("Full file after how many files (0: always full)", &s.full_every.to_string(), "0, or 2 to 50: a full file, then small links that hold only what changed");
                m.open_form(Kind::Schedule, f);
            }
            Act::ScheduleOff if free => match self.port.schedule_off() {
                Ok(true) => {
                    self.port.audit("backup.schedule", "off");
                    self.say(true, "The scheduled backup is off (its settings are kept).");
                }
                Ok(false) => self.say(true, "There is no scheduled backup."),
                Err(e) => self.say(false, e),
            },
            Act::Share if free => {
                if self.need_some() {
                    let f = ModalForm::new(A_FORM, "Back up to a network share")
                        .text("Share address", "", "smb://host/share/folder or nfs://host/export")
                        .path("Credentials file (SMB only)", "", "a file you made: user name on the first line, password on the second; nothing is typed here")
                        .secret("Passphrase (optional)", "empty: the file is NOT encrypted. 8 or more characters to encrypt it")
                        .secret("Repeat the passphrase", "only when you typed one above");
                    m.open_form(Kind::Share, f);
                }
            }
            Act::System if free => {
                if !self.port.may_manage_settings() {
                    return self.say(false, "Only an administrator may back up the machine's own settings and keys.");
                }
                let f = ModalForm::new(A_FORM, "Back up the machine's own settings and keys")
                    .path("Folder or stick to write to", &self.last_dir, "a folder you choose; nothing is chosen for you")
                    .secret("Passphrase (required, 8 or more characters)", "these files hold keys and tokens: they are never written without a passphrase")
                    .secret("Repeat the passphrase", "");
                m.open_form(Kind::System, f);
            }
            Act::SystemRestore if free => {
                if !self.port.may_manage_settings() {
                    return self.say(false, "Only an administrator may restore the machine's own settings and keys.");
                }
                let f = ModalForm::new(A_FORM, "Restore the machine's own settings and keys")
                    .path("System backup file", "", "a file ending in .iybak made with Machine data")
                    .secret("Passphrase it was made with", "")
                    .secret("Repeat the passphrase", "")
                    .text("Type RESTORE to confirm (what is there now is kept as a copy)", "", "RESTORE");
                m.open_form(Kind::SystemRestore, f);
            }
            Act::Chain if free => {
                let f = ModalForm::new(A_FORM, "Restore from a chain of backups")
                    .text("The backups, in order", "", "the full file first, then each link, separated by a semicolon")
                    .text("What to bring back", "", "area names separated by commas, as shown in the list")
                    .secret("Passphrase the chain was made with (empty: plain files)", "")
                    .text("Type RESTORE to confirm (what is there now is kept as a copy)", "", "RESTORE");
                m.open_form(Kind::ChainRestore, f);
            }
            Act::Link if free => {
                if self.need_some() {
                    let f = ModalForm::new(A_FORM, "Add a link to a chain of backups")
                        .path("Folder to write the new link to", &self.last_dir, "a folder you choose")
                        .text("The backups so far, in order", "", "the full file first, then each link, separated by a semicolon")
                        .secret("Passphrase the chain was made with (empty: plain files)", "");
                    m.open_form(Kind::Link, f);
                }
            }
            _ => {}
        }
    }

    fn toggle(&mut self) {
        let rows = self.rows();
        let Some(a) = rows.get(self.sel) else { return };
        let set = if self.loaded.is_some() { &mut self.pick } else { &mut self.off };
        if !set.remove(&a.id) {
            set.insert(a.id.clone());
        }
    }

    fn submit(&mut self, k: Kind, f: &ModalForm) -> Result<String, String> {
        let min = self.port.min_passphrase();
        match k {
            Kind::Make => {
                let dest = f.value(0).trim().to_string();
                if dest.is_empty() {
                    return Err("Choose the folder or stick to write to (use the path box or its folder button).".into());
                }
                let pass = secret_pair(f, 1, 2, min, false, "")?;
                self.last_dir = dest.clone();
                self.port.audit("backup.create", &format!("{} area(s) to {}, {}", self.on().len(), dest, if pass.is_some() { "encrypted" } else { "not encrypted" }));
                self.start(BackupJob::Make { dest, areas: self.on(), passphrase: pass }, "Backing up...")
            }
            Kind::Open => {
                let file = f.value(0).trim().to_string();
                if file.is_empty() {
                    return Err("Choose the backup file.".into());
                }
                let pass = Some(f.raw(1)).filter(|p| !p.is_empty()).map(|p| Secret::new(&p));
                self.start(BackupJob::Open { file, passphrase: pass }, "Reading the backup...")
            }
            Kind::Restore => {
                let Some(l) = &self.loaded else { return Err("Open a backup file first.".into()) };
                if f.value(0).trim() != "RESTORE" {
                    return Err("Type RESTORE exactly to go on.".into());
                }
                if !l.same_account && f.value(1).trim() != l.account {
                    return Err(format!("Type the account name \u{201C}{}\u{201D} to restore a backup that is not yours.", l.account));
                }
                let (areas, other, file) = (self.pick.iter().cloned().collect::<Vec<_>>(), !l.same_account, l.file.clone());
                self.port.audit("backup.restore", &format!("{} area(s) from {}", areas.len(), file));
                self.start(BackupJob::Restore { areas, other_account: other }, "Restoring...")
            }
            Kind::Schedule => {
                let num = |i: usize, what: &str, lo: u32, hi: u32| -> Result<u32, String> { f.value(i).trim().parse::<u32>().ok().filter(|n| (lo..=hi).contains(n)).ok_or_else(|| format!("{what}: a whole number from {lo} to {hi}.")) };
                let s = ScheduleView {
                    every_days: num(0, "Days", 1, 31)?,
                    hour: num(1, "Hour", 0, 23)?,
                    dest: f.value(2).trim().to_string(),
                    keep: num(3, "Keep", 1, 50)?,
                    passphrase_file: f.value(4).trim().to_string(),
                    share: f.value(5).trim().to_string(),
                    credentials_file: f.value(6).trim().to_string(),
                    full_every: f.value(7).trim().parse::<u32>().map_err(|_| "Full file after how many files: 0, or a whole number from 2 to 50.".to_string())?,
                    enabled: true,
                };
                if s.dest.is_empty() && s.share.is_empty() {
                    return Err("Name the folder to write to (or a network share).".into());
                }
                let said = self.port.save_schedule(&s)?;
                self.port.audit("backup.schedule", &format!("on, every {} day(s){}, {}", s.every_days, if s.share.is_empty() { "" } else { ", to a share" }, if s.passphrase_file.is_empty() { "not encrypted" } else { "encrypted" }));
                Ok(said)
            }
            Kind::Share => {
                let address = f.value(0).trim().to_string();
                if address.is_empty() {
                    return Err("Give the share address (smb://... or nfs://...).".into());
                }
                let pass = secret_pair(f, 2, 3, min, false, "")?;
                self.port.audit("backup.share", &format!("{address}, {}", if pass.is_some() { "encrypted" } else { "not encrypted" }));
                self.start(BackupJob::Share { address, credentials_file: f.value(1).trim().to_string(), areas: self.on(), passphrase: pass }, "Backing up to the share...")
            }
            Kind::System => {
                if !self.port.may_manage_settings() {
                    return Err("Only an administrator may back up the machine's own settings and keys.".into());
                }
                let dest = f.value(0).trim().to_string();
                if dest.is_empty() {
                    return Err("Choose the folder or stick to write to.".into());
                }
                let pass = secret_pair(f, 1, 2, min, true, &format!("The passphrase needs at least {min} characters: the machine's own data is never written without one."))?.expect("required");
                self.last_dir = dest.clone();
                self.port.audit("backup.system.create", &dest);
                self.start(BackupJob::System { dest, passphrase: pass }, "Backing up the machine's data...")
            }
            Kind::Link => {
                let dest = f.value(0).trim().to_string();
                let chain = split(&f.value(1), ';');
                if dest.is_empty() || chain.is_empty() || chain.len() > 200 {
                    return Err("Name the folder and the backups so far (the full file first, then each link, separated by a semicolon).".into());
                }
                let pass = Some(f.raw(2)).filter(|p| !p.is_empty()).map(|p| Secret::new(&p));
                self.last_dir = dest.clone();
                self.port.audit("backup.incremental", &format!("{} file(s) before", chain.len()));
                self.start(BackupJob::Link { dest, chain, areas: self.on(), passphrase: pass }, "Adding a link...")
            }
            Kind::SystemRestore => {
                if !self.port.may_manage_settings() {
                    return Err("Only an administrator may restore the machine's own settings and keys.".into());
                }
                let file = f.value(0).trim().to_string();
                if file.is_empty() {
                    return Err("Choose the system backup file.".into());
                }
                let pass = secret_pair(f, 1, 2, 1, true, "The machine's own data is always encrypted: type the passphrase.")?.expect("required");
                if f.value(3).trim() != "RESTORE" {
                    return Err("Type RESTORE exactly to go on.".into());
                }
                self.port.audit("backup.system.restore", &file);
                self.start(BackupJob::SystemRestore { file, passphrase: pass }, "Restoring the machine's data...")
            }
            Kind::ChainRestore => {
                let chain = split(&f.value(0), ';');
                if chain.is_empty() || chain.len() > 200 {
                    return Err("Name the backups (the full file first, then each link, separated by a semicolon).".into());
                }
                let areas = split(&f.value(1), ',');
                if areas.is_empty() {
                    return Err("Name the areas to bring back, separated by commas.".into());
                }
                let known = self.port.all_area_ids();
                if let Some(bad) = areas.iter().find(|a| !known.contains(a)) {
                    return Err(format!("\u{201C}{bad}\u{201D} is not a backup area."));
                }
                let pass = Some(f.raw(2)).filter(|p| !p.is_empty()).map(|p| Secret::new(&p));
                if f.value(3).trim() != "RESTORE" {
                    return Err("Type RESTORE exactly to go on.".into());
                }
                self.port.audit("backup.chain.restore", &format!("{} area(s) from {} file(s)", areas.len(), chain.len()));
                self.start(BackupJob::ChainRestore { chain, areas, passphrase: pass }, "Restoring from the chain...")
            }
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let loaded = self.loaded.clone();
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        y = ink.para(c, 0.0, y, w, "Makes one file with your own data, to keep on a stick or another disk.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        // the card: what the backup is doing, one main button that follows the state, the rest in the menu
        let state = match (&loaded, &self.progress) {
            (_, Some((words, done, total))) => if *total == 0 { format!("{words} (counting the files)") } else { format!("{}% {words}", (done * 100 / (*total).max(1)).min(100)) },
            (Some(l), _) => format!("Opened {}: {}. Every checksum was verified; nothing has been changed yet.", l.file, l.summary),
            (None, _) => self.port.schedule_text(),
        };
        let mut items: Vec<(String, u32, bool)> = Vec::new();
        let main = if self.busy() {
            ("Stop the backup", Act::Stop)
        } else if loaded.is_some() {
            items.push(("Close backup".into(), acts.reg(Act::Close), false));
            items.push(("Open another...".into(), acts.reg(Act::Open), false));
            ("Restore chosen...", Act::Restore)
        } else {
            for (l, a) in [("Open backup...", Act::Open), ("Look again", Act::Look), ("Schedule...", Act::Schedule), ("Schedule off", Act::ScheduleOff), ("To a network share...", Act::Share), ("Add a link...", Act::Link), ("Restore from a chain...", Act::Chain), ("Machine data...", Act::System), ("Restore machine data...", Act::SystemRestore)] {
                items.push((l.into(), acts.reg(a), false));
            }
            ("Back up...", Act::Make)
        };
        let mut spec = CardSpec::new("Backup", &state, if loaded.is_some() { Tone::Good } else { Tone::Text }).body(acts.reg(Act::Body), self.shown).button(main.0, acts.reg(main.1), true).menu(acts.reg(Act::Menu), self.menu, items);
        spec.progress = self.progress.clone().map(|(words, done, total)| (words, (total > 0).then(|| done as f32 / total as f32), String::new()));
        match &loaded {
            None => {
                spec = spec.detail("It holds the things listed below, and only yours.");
                spec.details.push(("The file is NOT encrypted unless you type a passphrase when you back up. Your vault goes in as the encrypted file it already is. Header values, VPN keys and tokens are never written into it.".into(), Tone::Warn));
            }
            Some(l) => {
                let t = if l.same_account { "Choose what to restore, then Restore. What is there now is kept next to it, never overwritten.".to_string() } else { format!("This backup belongs to \u{201C}{}\u{201D}, not to you. Restoring it asks you to type that name.", l.account) };
                spec.details.push((t, if l.same_account { Tone::Muted } else { Tone::Warn }));
            }
        }
        y = cards::draw(ink, c, 0.0, y, w, &spec);
        // F-SDK-7498: a core that did not answer is said so; only an empty answer is "nothing"
        let rows = match self.rows_result() {
            Ok(rows) => rows,
            Err(_) => {
                return ink.para(c, 0.0, y, w, "The core did not answer, so what to back up cannot be listed now. Open this page again to try again.", TypeRole::Body, Tone::Bad, TextStyle::Regular);
            }
        };
        if rows.is_empty() {
            return ink.para(c, 0.0, y, w, "Nothing of yours to back up yet.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        let (mut files, mut bytes) = (0usize, 0u64);
        let mut list = Vec::new();
        for (i, r) in rows.iter().enumerate() {
            let on = if loaded.is_some() { self.pick.contains(&r.id) } else { !self.off.contains(&r.id) };
            if on {
                files += r.files;
                bytes += r.bytes;
            }
            let tag = match (loaded.is_some(), on) {
                (true, true) => "To restore",
                (true, false) => "Skipped",
                (false, true) => "Included",
                (false, false) => "Left out",
            };
            let skipped = r.skipped.as_ref().map(|s| format!(" ({s})")).unwrap_or_default();
            list.push(Row::switch(&r.label, &format!("{} file(s), {} bytes{skipped}. {tag}.", r.files, r.bytes), on, acts.reg(Act::Toggle(i))));
        }
        y += settingrows::group(c, ink.th, ink.m, Rect::new(0.0, y, w, 0.0), &Group::new(if loaded.is_some() { "What to restore" } else { "What goes in the backup" }, list));
        ink.para(c, 0.0, y, w, &format!("{files} file(s), {bytes} bytes {}", if loaded.is_some() { "to restore" } else { "in the backup" }), TypeRole::Small, Tone::Text, TextStyle::Bold)
    }
}

impl SettingsPanel for BackupPanel {
    fn id(&self) -> &'static str {
        "backup"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["restore"]
    }
    fn title(&self) -> String {
        "Backup and restore".into()
    }
    fn area(&self) -> &'static str {
        crate::AREA
    }
    fn group(&self) -> &'static str {
        // the old list put this page under Account and people
        "Account & people"
    }
    fn keywords(&self) -> &'static str {
        KEYWORDS
    }
    fn gate(&self) -> Gate {
        Gate::EVERYONE
    }
    fn port(&self) -> &'static str {
        "BackupPort"
    }
    fn summary(&self) -> Option<String> {
        Some(self.st.port.schedule_text())
    }
    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the page's tools. A reading answers at once; a backup runs only when it needs no passphrase (the person says unencrypted),
    /// and the schedule can be switched off. Everything that needs a passphrase, an open file or a share is refused in words and says it is
    /// done on the Backup page, so no secret is typed through a tool and no job starts without the page's own checks.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let a = Args::parse(args_json)?;
        match tool {
            "backup_status" => {
                let rows = self.st.rows_result()?;
                if rows.is_empty() {
                    return Ok("No area can be backed up now.".into());
                }
                let lines: Vec<String> = rows
                    .iter()
                    .map(|r| {
                        let left = r.skipped.as_deref().map(|s| format!(", left out: {s}")).unwrap_or_default();
                        format!("{} ({}): {} files, {:.1} MB{left}", r.id, r.label, r.files, r.bytes as f64 / 1_000_000.0)
                    })
                    .collect();
                Ok(lines.join("; ") + ".")
            }
            "backup_create" => {
                if self.st.busy() {
                    return Err("A backup is already running; wait for it to finish.".into());
                }
                if self.st.loaded.is_some() {
                    return Err("A backup file is open on the Backup page; close it there first.".into());
                }
                let dest = a.str("folder").unwrap_or("").trim().to_string();
                if dest.is_empty() {
                    return Err("Say the folder or stick to write to.".into());
                }
                if !a.bool("unencrypted").unwrap_or(false) {
                    return Err("A backup is encrypted with a passphrase, and the passphrase is typed on the Backup page, never in chat. Say unencrypted: true for a plain backup.".into());
                }
                let areas = self.st.on();
                if areas.is_empty() {
                    return Err("Choose at least one area on the Backup page first.".into());
                }
                self.st.last_dir = dest.clone();
                self.st.port.audit("backup.create", &format!("{} area(s) to {dest}, not encrypted", areas.len()));
                self.st.start(BackupJob::Make { dest, areas, passphrase: None }, "Backing up...")
            }
            "backup_schedule" => {
                if a.bool("off") != Some(true) {
                    return Err("Setting a schedule is done on the Backup page: it needs a passphrase file and a folder the person picks there. This tool only switches the schedule off.".into());
                }
                match self.st.port.schedule_off()? {
                    true => {
                        self.st.port.audit("backup.schedule", "off");
                        Ok("The scheduled backup is off (its settings are kept).".into())
                    }
                    false => Ok("There is no scheduled backup.".into()),
                }
            }
            "backup_system_create" | "backup_system_restore" => {
                if !self.st.port.may_manage_settings() {
                    return Err("Only an administrator backs up or restores the machine's own settings and keys.".into());
                }
                Err("The machine's settings and keys are backed up and restored on the Backup page: the passphrase is typed there, never in chat.".into())
            }
            "backup_inspect" | "backup_restore" | "backup_share_create" | "backup_incremental_create" | "backup_chain_restore" => {
                Err("This is done on the Backup page: a backup file is opened, a share is used and a restore is chosen there, and a passphrase is typed on that page, never in chat.".into())
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        let none = r#"{"type":"object","properties":{}}"#;
        let file = r#"{"type":"object","properties":{"file":{"type":"string"}},"required":["file"]}"#;
        let make = r#"{"type":"object","properties":{"folder":{"type":"string"},"unencrypted":{"type":"boolean"},"areas":{"type":"array","items":{"type":"string"}}},"required":["folder"]}"#;
        vec![
            ToolSpec::new("backup_status", "Show what a backup of the person's own data would hold: each area with its id, files and size, and what is left out. Changes nothing.", none, false),
            ToolSpec::new("backup_inspect", "Read a backup file made for this account and say what it holds. An encrypted file is opened on the person's screen, never by a passphrase in the chat.", file, false),
            ToolSpec::new("backup_create", "Back up the person's own data to a folder in their home. Asks first; a passphrase is typed on the person's screen, never in the chat.", make, true),
            ToolSpec::new("backup_restore", "Restore chosen areas from a backup file. Asks first; what is there now is kept as a copy.", r#"{"type":"object","properties":{"file":{"type":"string"},"areas":{"type":"array","items":{"type":"string"}}},"required":["file","areas"]}"#, true),
            ToolSpec::new("backup_schedule", "Set or switch off the scheduled backup. Asks first.", r#"{"type":"object","properties":{"every_days":{"type":"integer"},"hour":{"type":"integer"},"folder":{"type":"string"},"off":{"type":"boolean"}}}"#, true),
            ToolSpec::new("backup_share_create", "Back up to a network share that is mounted only for the run. Asks first.", r#"{"type":"object","properties":{"address":{"type":"string"}},"required":["address"]}"#, true),
            ToolSpec::new("backup_system_create", "Back up the machine's own settings and keys (administrators only, always encrypted). Asks first; the passphrase is typed on the screen.", make, true),
            ToolSpec::new("backup_system_restore", "Restore the machine's own settings and keys from a system backup (administrators only). Asks first.", file, true),
            ToolSpec::new("backup_incremental_create", "Add one more link to a chain of backups: only what changed. Asks first.", make, true),
            ToolSpec::new("backup_chain_restore", "Restore areas from a chain of backups, the full file and its links in order. Asks first.", file, true),
        ]
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if let UiEvent::Tick = ev {
            self.st.poll();
            return Flow::Stay;
        }
        if self.modals.is_open() {
            match self.modals.feed(ev) {
                Out::Submit(k, mut f) => match self.st.submit(k, &f) {
                    Ok(m) => {
                        f.clear_secrets();
                        self.st.say(true, m);
                    }
                    Err(e) => self.modals.reopen(k, f, &e),
                },
                Out::Yes(_) | Out::No(_) | Out::None => {}
            }
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(UiKey::Esc) => return if std::mem::take(&mut self.st.menu) { Flow::Stay } else { Flow::Back },
            UiEvent::Key(UiKey::Up) => self.st.sel = self.st.sel.saturating_sub(1),
            UiEvent::Key(UiKey::Down) => self.st.sel = (self.st.sel + 1).min(self.st.rows().len().saturating_sub(1)),
            UiEvent::Key(UiKey::Enter) => self.st.toggle(),
            UiEvent::Key(UiKey::Char(ch)) => {
                let a = match ch {
                    ' ' => {
                        self.st.toggle();
                        return Flow::Stay;
                    }
                    'b' => Act::Make,
                    'o' => Act::Open,
                    'r' => Act::Restore,
                    'c' => Act::Close,
                    'k' => Act::Look,
                    'h' => Act::Schedule,
                    'u' => Act::ScheduleOff,
                    'n' => Act::Share,
                    'y' => Act::System,
                    'z' => Act::SystemRestore,
                    'l' => Act::Link,
                    't' => Act::Chain,
                    's' => Act::Stop,
                    _ => return Flow::Stay,
                };
                self.st.act(a, &mut self.modals);
            }
            other => {
                if let Some(a) = self.shell.event(other) {
                    self.st.act(a, &mut self.modals);
                }
            }
        }
        Flow::Stay
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let st = &mut self.st;
        self.shell.draw(canvas, cx, &mut |c, ink, w, acts| st.body(c, ink, w, acts));
        self.modals.draw(canvas, cx);
    }
}
