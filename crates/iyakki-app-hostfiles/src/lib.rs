//! HOST FILES as an SDK app (owner decision 2026-11-26: every app on the UI SDK; moved from the native dialog `iyakki-tile-hostfiles`, F-DATA-05): bring
//! files from the computer the window runs on into the account, share one of its folders read-only (or read-write, on purpose), stop sharing, turn a
//! share into a copy, and save an account file back out to the computer. Window mode only: in the OS image the first screen says why it is not there.
//!
//! The computer is reached only through a [`HostFilesPort`] (the shell's, over the rules crate: the browser is rooted at the host home, `..` stops
//! there, hidden folders and links that lead out are never listed, nothing is copied over a file without asking, a share is read-only until writing
//! is on). The port writes the audit lines. The screens are the older dialog's, one step at a time:
//!
//! * first use: a dialog that says what is being allowed; no answer, no grant.
//! * the menu: Import, Share, and one row for each shared folder (`host:NAME`); a row opens its options (read-write or read-only, browse it, convert
//!   to a copy, stop sharing).
//! * the host browser (import, share or save): shortcuts, the shared folders, `../`, folders and (importing) files to tick.
//! * a folder to bring in: link it (read-only) or copy it, with the recommendation by size and media share, remembered per folder.
//! * files that exist already: keep both or replace, or cancel; a copy that runs shows its progress and keeps going while other apps are used.
//! * save: a name (plain, never replacing), then it is saved.
//!
//! Lists are [`ListView`]s (wheel, trackpad, finger and keys scroll them), questions are SDK [`Dialog`]s, the name is a [`ModalForm`]. Every colour comes
//! from the Look and every size from the skin's tokens.
//!
//! Also here (F-SDK-921): the drop overlay (`set_drop_hover`: the host tells the app that files are dragged over the window, the app draws the SDK's
//! `drop_overlay`) and the app's chat tools ([`tool_specs`], [`HostFilesApp::run_tool`]): a free list of the shared folders and a free copy status, and the
//! asking tools to browse a host folder, to import a file or a folder (copy it, or link it read-only), and to save an account file or some text onto the
//! computer. A tool never replaces a file (neither on the computer nor in the account) and never turns writing on for a share: those stay the person's own
//! on screen, and every tool refuses until the person has accepted what host files allows.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{fit, Canvas, TextStyle};
use iyakki_ui_sdk::cards::{progress_bar, Tone};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::dialogparts::{Footer, FooterButton, FooterRole};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::hostfiles::{check_save_name, Choice, CopyState, HostFilesPort, Listing, MemHostFiles, OnExists, PlanInfo, Stats};
use iyakki_ui_sdk::listview::{Item, ListView, Select};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets;

#[cfg(feature = "tile")]
pub mod core_port;
#[cfg(all(target_arch = "wasm32", feature = "tile"))]
mod guest;

/// `tile.wasm`: the wasm32 build of this app (`cargo build --release --lib --target wasm32-unknown-unknown -p iyakki-app-hostfiles --features tile`, recorded in
/// `tile.wasm.sha256`), the module the browser host serves as the HOST FILES tile (F-SDK-2700). `tests/wasm32_guest.rs` builds it again and checks it behaves.
#[cfg(not(target_arch = "wasm32"))]
pub const TILE_WASM: &[u8] = include_bytes!("../tile.wasm");

/// The capabilities the tile asks for (the same as `tile_caps` in `app.toml`): the browser tile host serves the `hostfiles` domain (`tilehostfiles.rs`) and the dock.
pub const TILE_CAPS: [&str; 2] = ["hostfiles", "dock"];

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "hostfiles";
/// One line of key help for the header.
pub const HINT: &str = "Up Down choose · Enter open or tick · Esc back";
/// The lines of the help popup.
pub const HELP: [&str; 5] = [
    "Up, Down, wheel · choose a row; Enter or a tap does it.",
    "Import · pick files (tick them, then Import the selected) or a whole folder; nothing on the computer is changed.",
    "Share · let IYAKKI and the assistant read one folder where it is, read-only unless you turn writing on.",
    "Esc · one step back; on the first screen, leave. A copy in progress cannot be stopped from here.",
    "Nothing is copied over a file without asking, and a saved file never replaces one.",
];

/// What the consent dialog's button says.
pub const CONSENT: &str = "I understand, continue";

// ---- action numbers
const A_BACK: u32 = 10;
const A_DLG: u32 = 300;
const A_FORM: u32 = 600;
const A_LIST: u32 = 3000;
/// A button is this many label heights high (at least the smallest target for the pointer in use).
const BUTTON_EM: f32 = 2.1;
/// The progress card is this many label heights wide at most.
const CARD_EM: f32 = 40.0;

/// What the app tells its owner (the shell or a test) about what happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    /// Files were copied into the account.
    Imported(usize),
    /// A host folder was shared (its `host:<name>`).
    Linked(String),
    /// A host folder is no longer shared.
    Unlinked(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Mode {
    Import,
    Share,
    /// Choose the host folder to save this account file into.
    SaveTo(String),
}

enum Step {
    Notice,
    Consent { then: Vec<String> },
    Menu,
    Browse { listing: Listing, mode: Mode },
    MountOptions { name: String },
    FolderChoice { folder: String, stats: Option<Stats> },
    Conflicts { paths: Vec<String>, then_unlink: Option<String>, plan: PlanInfo },
    SaveName { dir: String, src: String, form: ModalForm },
    Running { label: String, done: u64, total: u64 },
}

pub struct HostFilesApp {
    port: Box<dyn HostFilesPort>,
    /// The first screen was decided (a deferred app does it at its first heartbeat).
    started: bool,
    step: Step,
    list: ListView,
    dlg: Option<Dialog>,
    /// Host files ticked in the browser (real paths).
    selected: Vec<String>,
    outcomes: Vec<Out>,
    /// The title of the list screens.
    title: String,
    /// Files are dragged over the window now (the host says so); the overlay shows where a drop will go.
    drop_hover: bool,
    /// F-SDK-2701: the running import has a folder of the person's own files to go into (the port was told); a dropped folder is copied there, not offered as a link.
    into_mode: bool,
}

impl HostFilesApp {
    /// The first screen: not available, the first-use explanation, or the menu.
    pub fn new(port: Box<dyn HostFilesPort>) -> HostFilesApp {
        let mut a = HostFilesApp::bare(port);
        a.start();
        a
    }

    /// The app over a port that is not asked yet: the first heartbeat decides the first screen. A WASM tile starts like this, because its door to the core
    /// opens with the first heartbeat, not while the module is being made (F-SDK-2700).
    pub fn deferred(port: Box<dyn HostFilesPort>) -> HostFilesApp {
        let mut a = HostFilesApp::bare(port);
        a.started = false;
        a
    }

    fn start(&mut self) {
        self.started = true;
        if let Err(why) = self.port.availability() {
            self.notice("Host files are not available here", &[why]);
        } else if !self.port.consented() {
            self.consent(Vec::new());
        } else {
            self.menu();
        }
    }

    /// An app over a computer that is not there: what a host shows before it has the core (it says so in words).
    pub fn empty() -> HostFilesApp {
        HostFilesApp::new(Box::new(MemHostFiles::unavailable()))
    }

    fn bare(port: Box<dyn HostFilesPort>) -> HostFilesApp {
        let mut list = ListView::new(A_LIST, Select::Single);
        list.pick.searchable = false;
        HostFilesApp { port, started: true, step: Step::Menu, list, dlg: None, selected: Vec::new(), outcomes: Vec::new(), title: String::new(), drop_hover: false, into_mode: false }
    }

    /// Files and folders dropped on the window (or picked elsewhere): straight to "link or copy" for one folder, otherwise to the copy.
    pub fn import_paths(port: Box<dyn HostFilesPort>, paths: Vec<String>) -> HostFilesApp {
        let mut a = HostFilesApp::bare(port);
        a.import_here(&paths);
        a
    }

    /// Take dropped or picked paths into this app where it stands (F-SDK-2701): the same steps as [`HostFilesApp::import_paths`] (availability, the paths made real, the first-use
    /// consent, then "link or copy" or the copy). The app stays what it was otherwise: a copy that is running is not interrupted (the caller checks `is_running` first).
    fn import_here(&mut self, paths: &[String]) {
        if let Err(why) = self.port.availability() {
            self.notice("Host files are not available here", &[why]);
            return;
        }
        let real: Vec<String> = paths.iter().filter_map(|p| self.port.resolve(p)).collect();
        if real.is_empty() {
            self.notice("Nothing to import", &["The dropped items could not be read.".to_string()]);
        } else if !self.port.consented() {
            self.consent(real);
        } else {
            self.start_import(real);
        }
    }

    /// F-SDK-2701: bring `paths` into the folder `into` of the person's own files (relative, an existing folder; `label` is its name in words) instead of Uploads: the same steps as a
    /// drop (availability, the paths made real, the first-use consent, the plan, the conflict question), and a dropped folder is copied there (no link choice). `None`: it began; `Some`:
    /// the sentence why not (a copy is running, or this computer copies only into Uploads). The next import goes to Uploads again.
    pub fn import_into(&mut self, paths: &[String], into: &str, label: &str) -> Option<String> {
        if self.is_running() {
            return Some("A copy is still running: try again when it is done.".to_string());
        }
        if !self.port.set_destination(Some((into.to_string(), label.to_string()))) {
            return Some(format!("This computer copies only into your Uploads folder, so {label} cannot be the destination."));
        }
        self.into_mode = true;
        self.import_here(paths);
        None
    }

    /// The import that had a folder of its own is over: the next one goes to Uploads.
    fn end_into(&mut self) {
        if self.into_mode {
            self.into_mode = false;
            let _ = self.port.set_destination(None);
        }
    }

    /// Straight to "share a folder" (Settings, Host access).
    pub fn share(port: Box<dyn HostFilesPort>) -> HostFilesApp {
        let mut a = HostFilesApp::new(port);
        if matches!(a.step, Step::Menu) {
            a.browse("", Mode::Share);
        }
        a
    }

    /// The options of one shared folder.
    pub fn mount_menu(port: Box<dyn HostFilesPort>, name: &str) -> HostFilesApp {
        let mut a = HostFilesApp::new(port);
        if matches!(a.step, Step::Menu) {
            a.mount_options(name);
        }
        a
    }

    /// Save an account file out to the computer (a folder chooser, then a name).
    pub fn export_file(port: Box<dyn HostFilesPort>, src: &str) -> HostFilesApp {
        let mut a = HostFilesApp::new(port);
        if matches!(a.step, Step::Menu) {
            a.browse("", Mode::SaveTo(src.to_string()));
        }
        a
    }

    /// The save API for apps: these bytes on the computer under a suggested name. The port keeps them in the account's out folder first.
    pub fn save_bytes(mut port: Box<dyn HostFilesPort>, name: &str, bytes: &[u8]) -> HostFilesApp {
        match port.stage_bytes(name, bytes) {
            Ok(staged) => HostFilesApp::export_file(port, &staged),
            Err(e) => {
                let mut a = HostFilesApp::bare(port);
                a.notice("Could not prepare the file", &[e]);
                a
            }
        }
    }

    /// The host says that files are being dragged over the window (or that they left): the drop overlay shows where a drop will go.
    pub fn set_drop_hover(&mut self, on: bool) {
        self.drop_hover = on;
    }

    // ------------------------------------------------------------------ what the screens show (tests read these)

    /// The title of the screen now.
    pub fn screen_title(&self) -> String {
        match (&self.step, &self.dlg) {
            (_, Some(d)) => d.title.clone(),
            (Step::SaveName { form, .. }, _) => form_title(form),
            (Step::Running { label, .. }, _) => label.clone(),
            _ => self.title.clone(),
        }
    }

    /// The rows of the list on screen (empty on a dialog or the progress screen).
    pub fn items(&self) -> Vec<String> {
        match self.step {
            Step::Menu | Step::Browse { .. } | Step::MountOptions { .. } => self.list.shown(),
            _ => Vec::new(),
        }
    }

    /// The words of the dialog on screen: its message, one text.
    pub fn dialog_text(&self) -> String {
        self.dlg.as_ref().map(|d| d.message.clone()).unwrap_or_default()
    }

    /// The buttons of the dialog on screen.
    pub fn dialog_buttons(&self) -> Vec<String> {
        self.dlg.as_ref().map(|d| d.buttons().to_vec()).unwrap_or_default()
    }

    /// One heartbeat of the background work (the count of a folder, a copy), as the host's tick does.
    pub fn beat(&mut self) {
        self.poll();
    }

    /// Where the rows of the list were drawn last.
    pub fn list_area(&self) -> Rect {
        self.list.rows_area()
    }

    pub fn is_running(&self) -> bool {
        matches!(self.step, Step::Running { .. })
    }

    /// The error under the name field of the save screen, when there is one.
    pub fn form_error(&self) -> Option<String> {
        match &self.step {
            Step::SaveName { form, .. } => form.error().map(String::from),
            _ => None,
        }
    }

    /// Type a name into the save screen (replacing what is there).
    pub fn set_save_name(&mut self, name: &str) {
        if let Step::SaveName { form, .. } = &mut self.step {
            form.set_value(0, name);
        }
    }

    /// What happened since the last call (the owner of the app reacts: the shared folders changed, files arrived).
    pub fn take_outcomes(&mut self) -> Vec<Out> {
        std::mem::take(&mut self.outcomes)
    }

    /// The row of the first item of the list that starts with `prefix`.
    pub fn index_of(&self, prefix: &str) -> Option<usize> {
        self.items().iter().position(|i| i.starts_with(prefix))
    }

    /// Press the row whose label starts with `prefix` (what a tap on it does); false when there is none.
    pub fn press(&mut self, prefix: &str) -> bool {
        let Some(id) = self.id_of(prefix) else { return false };
        self.activate(&id);
        true
    }

    /// Press the dialog button that starts with `prefix`; false when there is none.
    pub fn press_button(&mut self, prefix: &str) -> bool {
        let Some(id) = self.dlg.as_ref().and_then(|d| d.answer_ids().into_iter().zip(d.buttons().to_vec()).find(|(_, l)| l.starts_with(prefix)).map(|(i, _)| i)) else { return false };
        self.answer(&id);
        true
    }

    fn id_of(&self, prefix: &str) -> Option<String> {
        let rows = self.list.rows();
        let items = self.list.items();
        rows.into_iter().map(|i| &items[i]).find(|it| it.label.starts_with(prefix)).map(|it| it.id.clone())
    }

    // ------------------------------------------------------------------ steps

    fn set_list(&mut self, title: &str, items: Vec<Item>) {
        self.title = title.to_string();
        self.list.set_items(items);
        self.list.pick.cursor = 0;
        self.dlg = None;
    }

    fn notice(&mut self, title: &str, lines: &[String]) {
        self.step = Step::Notice;
        self.dlg = Some(Dialog::with_footer(A_DLG, title, Footer::Ok).text(&lines.join("\n\n")));
    }

    fn consent(&mut self, then: Vec<String>) {
        let home = self.port.home().unwrap_or_else(|| "your home folder".to_string());
        let lines = [
            format!("Host files lets IYAKKI use files from the computer this window runs on ({home})."),
            "Import copies files you choose into your account. Nothing is changed on the computer.".to_string(),
            "Share a folder lets IYAKKI and its assistant read that one folder in place, read-only unless you turn writing on.".to_string(),
            "Nothing else of the computer is reachable: not hidden folders, not other people's folders, not anything you did not choose.".to_string(),
            "You can stop sharing a folder at any time and access ends at once.".to_string(),
        ];
        let footer = Footer::Custom(vec![FooterButton::new("Cancel", "cancel", FooterRole::Secondary).with_key_hint("Esc"), FooterButton::new(CONSENT, "agree", FooterRole::Primary)]);
        self.step = Step::Consent { then };
        self.dlg = Some(Dialog::with_footer(A_DLG, "Host files: what you are allowing", footer).text(&lines.join("\n\n")).modal_strict());
    }

    fn menu(&mut self) {
        let mounts = self.port.mounts();
        let mut items = vec![Item::new("import", "Import files or folders from your computer…"), Item::new("share", "Share a folder of your computer…")];
        for m in &mounts {
            items.push(Item::new(&format!("mount:{}", m.name), &format!("host:{} · {} · {}", m.name, if m.write { "read-write" } else { "read-only" }, m.path)));
        }
        let title = if mounts.is_empty() { "Host files".to_string() } else { format!("Host files · access to {} folder{}", mounts.len(), if mounts.len() == 1 { "" } else { "s" }) };
        self.end_into();
        self.step = Step::Menu;
        self.set_list(&title, items);
    }

    fn browse(&mut self, dir: &str, mode: Mode) {
        let keep = matches!(&self.step, Step::Browse { listing, .. } if listing.dir == dir).then_some(self.list.pick.cursor);
        if self.port.home().is_none() {
            return self.notice("No host home folder", &["The computer's home folder could not be found.".to_string()]);
        }
        let listing = match self.port.listing(dir) {
            Ok(l) => l,
            Err(e) => return self.notice("Could not open the folder", &[e]),
        };
        let mounts = self.port.mounts();
        let here = listing.dir.rsplit('/').next().unwrap_or("").to_string();
        let mut items: Vec<Item> = Vec::new();
        match &mode {
            Mode::Import => {
                if !self.selected.is_empty() {
                    items.push(Item::new("act:import_sel", &format!("Import the {} selected", self.selected.len())));
                }
                if !listing.at_home {
                    items.push(Item::new("act:import_dir", &format!("Import this whole folder ({here})")));
                }
            }
            Mode::Share => {
                if !listing.at_home {
                    items.push(Item::new("act:share", &format!("Share this folder ({here})")));
                }
            }
            Mode::SaveTo(_) => {
                if listing.writable {
                    items.push(Item::new("act:save", "Save here…"));
                } else {
                    items.push(Item::new("note:ro", "(this shared folder is read-only: turn writing on for it first)"));
                }
            }
        }
        for (label, path) in &listing.quick {
            items.push(Item::new(&format!("q:{path}"), label).with_sub("Shortcut"));
        }
        if mode != Mode::Share {
            for m in &mounts {
                items.push(Item::new(&format!("q:{}", m.path), &format!("host:{}", m.name)).with_sub("Shared folder"));
            }
        }
        if let Some(p) = &listing.parent {
            items.push(Item::new(&format!("q:{p}"), "../"));
        }
        for d in &listing.dirs {
            items.push(Item::new(&format!("d:{}", d.path), &format!("{}/", d.name)));
        }
        if mode == Mode::Import {
            for f in &listing.files {
                items.push(Item::new(&format!("f:{}", f.path), &format!("[{}] {}", if self.selected.contains(&f.path) { "x" } else { " " }, f.name)));
            }
        }
        let what = match &mode {
            Mode::Import => "Import from your computer",
            Mode::Share => "Share a folder",
            Mode::SaveTo(_) => "Save to your computer",
        };
        let title = format!("{what}: {}", listing.shown);
        self.step = Step::Browse { listing, mode };
        self.set_list(&title, items);
        if let Some(cursor) = keep {
            let n = self.list.rows().len();
            self.list.pick.cursor = cursor.min(n.saturating_sub(1));
        }
    }

    /// Start bringing in these host paths (already real paths).
    fn start_import(&mut self, paths: Vec<String>) {
        if paths.len() == 1 && self.port.is_dir(&paths[0]) && !self.into_mode {
            let folder = paths[0].clone();
            self.port.stats_start(&folder);
            self.step = Step::FolderChoice { folder, stats: None };
            self.rebuild_choice();
        } else {
            self.plan_and_copy(paths, None);
        }
    }

    fn rebuild_choice(&mut self) {
        let Step::FolderChoice { folder, stats } = &self.step else { return };
        let name = folder.rsplit('/').next().unwrap_or("").to_string();
        let default = self.port.remembered(folder).unwrap_or_else(|| stats.map_or(Choice::Copy, |s| s.default_choice()));
        let (info, tag_link, tag_copy) = match stats {
            Some(s) => (s.hint(), if default == Choice::Link { "  (recommended)" } else { "" }, if default == Choice::Copy { "  (recommended)" } else { "" }),
            None => ("counting what is in it…".to_string(), "", ""),
        };
        let footer = Footer::Custom(vec![
            FooterButton::new("Cancel", "cancel", FooterRole::Secondary).with_key_hint("Esc"),
            FooterButton::new(&format!("Link read-only{tag_link}"), "link", if default == Choice::Link { FooterRole::Primary } else { FooterRole::Secondary }),
            FooterButton::new(&format!("Copy into IYAKKI{tag_copy}"), "copy", if default == Choice::Copy { FooterRole::Primary } else { FooterRole::Secondary }),
        ]);
        self.dlg = Some(Dialog::with_footer(A_DLG, &format!("Bring in “{name}”: link it or copy it?"), footer).text(&info).modal_strict());
    }

    fn plan_and_copy(&mut self, paths: Vec<String>, then_unlink: Option<String>) {
        let plan = self.port.plan(&paths);
        if plan.files == 0 {
            let mut lines = vec!["Nothing was copied.".to_string()];
            lines.extend(plan.refused.iter().take(4).cloned());
            return self.notice("Nothing to copy", &lines);
        }
        if !plan.conflicts.is_empty() {
            let dest = self.port.dest_label();
            let more = if plan.conflicts.len() > 1 { format!(" (and {} more)", plan.conflicts.len() - 1) } else { String::new() };
            let text = format!("{}{more} already exists in {dest}.", plan.conflicts[0]);
            let footer = Footer::Custom(vec![
                FooterButton::new("Cancel", "cancel", FooterRole::Secondary).with_key_hint("Esc"),
                FooterButton::new("Replace the existing ones", "replace", FooterRole::Danger),
                FooterButton::new("Keep both (the new one gets a number)", "keep", FooterRole::Primary),
            ]);
            self.dlg = Some(Dialog::with_footer(A_DLG, "Some files exist already", footer).text(&text).modal_strict());
            self.step = Step::Conflicts { paths, then_unlink, plan };
            return;
        }
        self.run(paths, plan.files, plan.bytes, OnExists::Fail, then_unlink);
    }

    fn run(&mut self, paths: Vec<String>, files: usize, bytes: u64, on: OnExists, then_unlink: Option<String>) {
        self.port.copy_start(&paths, on, then_unlink);
        self.dlg = None;
        self.step = Step::Running { label: format!("Copying {} file{} ({} MB)…", files, if files == 1 { "" } else { "s" }, bytes.div_ceil(1 << 20)), done: 0, total: bytes };
    }

    /// Link: share the folder read-only where it is.
    fn link(&mut self, folder: &str) {
        match self.port.link(folder) {
            Ok(m) => {
                self.outcomes.push(Out::Linked(m.name.clone()));
                self.notice(
                    "Shared read-only",
                    &[
                        format!("host:{} now shows {}.", m.name, m.path),
                        "IYAKKI and the assistant can read it there; nothing is copied and nothing on the computer can be changed.".to_string(),
                        "Stop sharing any time from Host files.".to_string(),
                    ],
                );
            }
            Err(e) => self.notice("Could not share it", &[e, "Choose Copy instead, or pick a folder inside your home folder.".to_string()]),
        }
    }

    fn mount_options(&mut self, name: &str) {
        let Some(m) = self.port.mounts().into_iter().find(|m| m.name == name) else { return self.menu() };
        let items = vec![
            Item::new("note:info", &format!("{}: {}", m.path, if m.write { "read-write (changes are made on the computer)" } else { "read-only" })),
            Item::new("toggle", if m.write { "Make it read-only" } else { "Allow writing (be careful: changes are made on the computer)" }),
            Item::new("browse", "Browse it and import files from it…"),
            Item::new("convert", "Convert to a copy (copy it into IYAKKI, then stop sharing)"),
            Item::new("stop", "Stop sharing (access ends now)"),
            Item::new("back", "Back"),
        ];
        self.step = Step::MountOptions { name: name.to_string() };
        self.set_list(&format!("host:{name}"), items);
    }

    fn mount_choice(&mut self, name: &str, id: &str) {
        match id {
            "toggle" => {
                let on = self.port.mounts().iter().find(|m| m.name == name).is_some_and(|m| !m.write);
                if let Err(e) = self.port.set_write(name, on) {
                    return self.notice("Could not change it", &[e]);
                }
                self.mount_options(name);
            }
            "stop" => match self.port.unlink(name) {
                Ok(()) => {
                    self.outcomes.push(Out::Unlinked(name.to_string()));
                    self.notice("Stopped sharing", &[format!("host:{name} is gone: nothing can reach it any more, including tables that were open from it.")]);
                }
                Err(_) => self.menu(),
            },
            "browse" => {
                self.selected.clear();
                match self.port.mounts().into_iter().find(|x| x.name == name) {
                    Some(m) => self.browse(&m.path, Mode::Import),
                    None => self.menu(),
                }
            }
            "convert" => match self.port.mounts().into_iter().find(|x| x.name == name) {
                Some(m) => self.plan_and_copy(vec![m.path], Some(name.to_string())),
                None => self.menu(),
            },
            "back" => self.menu(),
            _ => {}
        }
    }

    // ------------------------------------------------------------------ events

    /// A row was pressed (a tap or Enter).
    fn activate(&mut self, id: &str) {
        match &self.step {
            Step::Menu => {
                if id == "import" {
                    self.selected.clear();
                    self.browse("", Mode::Import);
                } else if id == "share" {
                    self.browse("", Mode::Share);
                } else if let Some(n) = id.strip_prefix("mount:") {
                    let n = n.to_string();
                    self.mount_options(&n);
                }
            }
            Step::Browse { listing, mode } => {
                let (listing, mode) = (listing.clone(), mode.clone());
                self.browse_choice(id, listing, mode);
            }
            Step::MountOptions { name } => {
                let name = name.clone();
                self.mount_choice(&name, id);
            }
            _ => {}
        }
    }

    fn browse_choice(&mut self, id: &str, listing: Listing, mode: Mode) {
        if let Some(p) = id.strip_prefix("q:").or_else(|| id.strip_prefix("d:")) {
            return self.browse(p, mode);
        }
        match id {
            "act:import_sel" => {
                let sel = std::mem::take(&mut self.selected);
                self.plan_and_copy(sel, None);
            }
            "act:import_dir" => self.start_import(vec![listing.dir]),
            "act:share" => self.link(&listing.dir),
            "act:save" => {
                let Mode::SaveTo(src) = mode else { return };
                let name = src.rsplit('/').next().unwrap_or("").to_string();
                let form = ModalForm::new(A_FORM, "Save to your computer").with_note(&format!("saved in {}", listing.shown)).with_submit("Save").text("File name", &name, "a plain file name");
                self.dlg = None;
                self.step = Step::SaveName { dir: listing.dir, src, form };
            }
            _ => {
                if let Some(path) = id.strip_prefix("f:") {
                    match self.selected.iter().position(|p| p == path) {
                        Some(i) => {
                            self.selected.remove(i);
                        }
                        None => self.selected.push(path.to_string()),
                    }
                    self.browse(&listing.dir, mode);
                }
            }
        }
    }

    /// What a button of the open dialog does.
    fn answer(&mut self, id: &str) -> Flow {
        let step = std::mem::replace(&mut self.step, Step::Menu);
        match step {
            Step::Notice => return Flow::Back,
            Step::Consent { then } => {
                if id == "agree" {
                    self.port.consent();
                    if then.is_empty() {
                        self.menu();
                    } else {
                        self.start_import(then);
                    }
                } else {
                    return Flow::Back;
                }
            }
            Step::FolderChoice { folder, stats } => match id {
                "link" => self.link(&folder),
                "copy" => {
                    self.port.remember(&folder, Choice::Copy);
                    self.plan_and_copy(vec![folder], None);
                }
                "cancel" => self.menu(),
                _ => self.step = Step::FolderChoice { folder, stats },
            },
            Step::Conflicts { paths, then_unlink, plan } => match id {
                "keep" => self.run(paths, plan.files, plan.bytes, OnExists::KeepBoth, then_unlink),
                "replace" => self.run(paths, plan.files, plan.bytes, OnExists::Replace, then_unlink),
                "cancel" => self.menu(),
                _ => self.step = Step::Conflicts { paths, then_unlink, plan },
            },
            other => self.step = other,
        }
        Flow::Stay
    }

    fn dialog_event(&mut self, ev: &UiEvent) -> Option<DialogEvent> {
        let d = self.dlg.as_mut()?;
        Some(match ev {
            UiEvent::Action(a) if d.owns(*a) => d.action(*a),
            UiEvent::Key(k) => d.key(*k),
            UiEvent::KeyMod(k, m) => d.key_mod(*k, m.shift),
            UiEvent::Wheel(n) => {
                d.wheel(*n);
                DialogEvent::None
            }
            UiEvent::Gesture(g) => {
                d.gesture(g);
                DialogEvent::None
            }
            _ => DialogEvent::None,
        })
    }

    /// Finish whatever runs in the background (a copy, the folder count).
    fn poll(&mut self) {
        if let Step::FolderChoice { folder: _, stats: None } = &self.step {
            if let Some(s) = self.port.stats_poll() {
                if let Step::FolderChoice { stats, .. } = &mut self.step {
                    *stats = Some(s);
                }
                self.rebuild_choice();
            }
        }
        if self.is_running() {
            match self.port.copy_poll() {
                CopyState::Running { done, total } => {
                    if let Step::Running { done: d, total: t, .. } = &mut self.step {
                        (*d, *t) = (done, total.max(1));
                    }
                }
                CopyState::Done(Ok(r)) => {
                    let dest = self.port.dest_label();
                    let mut lines = vec![format!("Copied {} file{} into {dest}.", r.files, if r.files == 1 { "" } else { "s" })];
                    self.outcomes.push(Out::Imported(r.files));
                    self.end_into();
                    if let Some(name) = r.unlinked {
                        lines.push(format!("host:{name} is no longer shared; the copy does not depend on the computer's folder."));
                        self.outcomes.push(Out::Unlinked(name));
                    }
                    self.notice("Done", &lines);
                }
                CopyState::Done(Err(e)) => {
                    self.end_into();
                    self.notice("The copy stopped", &[e]);
                }
                CopyState::Idle => {}
            }
        }
    }

    fn save(&mut self) {
        let Step::SaveName { dir, src, form } = &mut self.step else { return };
        let name = match check_save_name(&form.value(0)) {
            Ok(n) => n,
            Err(e) => return form.set_error(Some(&e)),
        };
        match self.port.export(dir, &name, src) {
            Ok(to) => self.notice("Saved", &[format!("Saved {to}.")]),
            Err(e) => {
                if let Step::SaveName { form, .. } = &mut self.step {
                    form.set_error(Some(&e));
                }
            }
        }
    }

    fn back_from_form(&mut self) {
        let Step::SaveName { dir, src, .. } = &self.step else { return };
        let (dir, src) = (dir.clone(), src.clone());
        self.browse(&dir, Mode::SaveTo(src));
    }

    /// One step back (Esc or the Back button): the menu from a browser or a share's options, the previous browser from the name; leave from the menu.
    fn back(&mut self) -> Flow {
        match &self.step {
            Step::Menu | Step::Notice | Step::Consent { .. } | Step::Running { .. } => {
                if self.is_running() {
                    // a copy cannot be stopped half way from here; Esc only waits
                    return Flow::Stay;
                }
                Flow::Back
            }
            Step::SaveName { .. } => {
                self.back_from_form();
                Flow::Stay
            }
            _ => {
                self.menu();
                Flow::Stay
            }
        }
    }
}

/// The tools the app offers to the person's assistant. The free ones only read what the person already shares or the copy that runs; every one that looks into the
/// computer or changes something asks (the core's approval card is shown before it runs). No tool replaces a file or turns writing on.
pub fn tool_specs() -> Vec<ToolSpec> {
    let none = "{\"type\":\"object\",\"properties\":{}}";
    vec![
        ToolSpec::new("hostfiles_shares_list", "List the folders of the computer that are shared with IYAKKI (name, read-only or read-write, where)", none, false),
        ToolSpec::new("hostfiles_copy_status", "Say how far the copy that runs is (or that none runs)", none, false),
        ToolSpec::new("hostfiles_browse", "List the folders and files of a folder of the computer (dir; empty is the home folder). Hidden folders and links that lead out are never listed", "{\"type\":\"object\",\"properties\":{\"dir\":{\"type\":\"string\"}}}", true),
        ToolSpec::new(
            "hostfiles_import",
            "Bring a file or folder of the computer into the account: a copy (how=copy, the default) or, for a folder, a read-only link (how=link). Never replaces a file: names that exist are refused unless keep_both is true",
            "{\"type\":\"object\",\"properties\":{\"path\":{\"type\":\"string\"},\"how\":{\"type\":\"string\"},\"keep_both\":{\"type\":\"boolean\"}},\"required\":[\"path\"]}",
            true,
        ),
        ToolSpec::new(
            "hostfiles_save",
            "Save a file of the account (from) or some text (text) onto the computer under a plain name in a folder (dir; empty is the home folder). Never replaces a file there",
            "{\"type\":\"object\",\"properties\":{\"name\":{\"type\":\"string\"},\"from\":{\"type\":\"string\"},\"text\":{\"type\":\"string\"},\"dir\":{\"type\":\"string\"}},\"required\":[\"name\"]}",
            true,
        ),
    ]
}

impl HostFilesApp {
    /// Why a tool may not look at or change the computer yet, else `None`.
    fn tool_gate(&mut self) -> Option<String> {
        if let Err(why) = self.port.availability() {
            return Some(why);
        }
        if !self.port.consented() {
            return Some("The person has not yet accepted what host files allows: they open HOST FILES once and read it.".to_string());
        }
        None
    }

    /// Run one of the app's tools (what the person's assistant asked); every change goes through the calls the screens use, and the port writes the audit lines.
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        match tool {
            "hostfiles_shares_list" => {
                if let Err(why) = self.port.availability() {
                    return Err(why);
                }
                let mounts = self.port.mounts();
                if mounts.is_empty() {
                    return Ok("No folder of the computer is shared.".into());
                }
                Ok(mounts.iter().map(|m| format!("host:{} {} {}", m.name, if m.write { "read-write" } else { "read-only" }, m.path)).collect::<Vec<_>>().join("\n"))
            }
            "hostfiles_copy_status" => Ok(match self.port.copy_poll() {
                CopyState::Idle => "No copy is running.".to_string(),
                CopyState::Running { done, total } => format!("Copying: {} of {} MB.", done >> 20, total.div_ceil(1 << 20)),
                CopyState::Done(Ok(r)) => format!("The last copy finished: {} file{}.", r.files, if r.files == 1 { "" } else { "s" }),
                CopyState::Done(Err(e)) => return Err(e),
            }),
            "hostfiles_browse" => {
                if let Some(why) = self.tool_gate() {
                    return Err(why);
                }
                let l = self.port.listing(args.str("dir").unwrap_or(""))?;
                let mut out = vec![format!("{} ({} folders, {} files)", l.shown, l.dirs.len(), l.files.len())];
                out.extend(l.dirs.iter().map(|d| format!("{}/", d.name)));
                out.extend(l.files.iter().map(|f| f.name.clone()));
                Ok(out.join("\n"))
            }
            "hostfiles_import" => {
                if let Some(why) = self.tool_gate() {
                    return Err(why);
                }
                let given = args.str("path").unwrap_or("").trim().to_string();
                let real = self.port.resolve(&given).ok_or("That path cannot be read: browse for it first, it must be inside the home folder.")?;
                let how = args.str("how").unwrap_or("copy");
                if how != "copy" && how != "link" {
                    return Err("how is copy or link.".into());
                }
                if how == "link" {
                    if !self.port.is_dir(&real) {
                        return Err("Only a folder can be linked; a file is copied.".into());
                    }
                    let m = self.port.link(&real)?;
                    self.outcomes.push(Out::Linked(m.name.clone()));
                    return Ok(format!("host:{} now shows {} (read-only).", m.name, m.path));
                }
                let plan = self.port.plan(std::slice::from_ref(&real));
                if plan.files == 0 {
                    return Err(format!("Nothing was copied. {}", plan.refused.iter().take(2).cloned().collect::<Vec<_>>().join(" ")).trim().to_string());
                }
                let keep = args.bool("keep_both").unwrap_or(false);
                if !plan.conflicts.is_empty() && !keep {
                    return Err(format!("{} already exists in {}: nothing was copied. Say keep_both to give the new ones a number; a tool never replaces a file.", plan.conflicts[0], self.port.dest_label()));
                }
                self.run(vec![real], plan.files, plan.bytes, if keep { OnExists::KeepBoth } else { OnExists::Fail }, None);
                Ok(format!("Copying {} file{} ({} MB); ask hostfiles_copy_status for how far it is.", plan.files, if plan.files == 1 { "" } else { "s" }, plan.bytes.div_ceil(1 << 20)))
            }
            "hostfiles_save" => {
                if let Some(why) = self.tool_gate() {
                    return Err(why);
                }
                let name = check_save_name(args.str("name").unwrap_or(""))?;
                let src = match (args.str("from"), args.str("text")) {
                    (Some(_), Some(_)) => return Err("Give either from or text, not both.".into()),
                    (Some(f), None) => f.to_string(),
                    (None, Some(t)) => self.port.stage_bytes(&name, t.as_bytes())?,
                    (None, None) => return Err("Give from (a file of the account) or text.".into()),
                };
                let dir = match args.str("dir").unwrap_or("") {
                    "" => self.port.listing("")?.dir,
                    d => self.port.resolve(d).ok_or("That folder cannot be read: it must be inside the home folder.")?,
                };
                let to = self.port.export(&dir, &name, &src)?;
                Ok(format!("Saved {to}."))
            }
            other => Err(format!("this app has no tool `{other}`")),
        }
    }
}

fn form_title(_form: &ModalForm) -> String {
    "Save to your computer".to_string()
}

impl UiApp for HostFilesApp {
    fn drop_hover(&mut self, on: bool) -> bool {
        self.set_drop_hover(on);
        true
    }

    /// F-SDK-2701: files dropped on the window go straight into this app's import (consent first if it was never given). A copy in progress is never interrupted: the person is told
    /// to drop again when it is done.
    fn drop_paths(&mut self, paths: &[String]) -> Option<String> {
        self.set_drop_hover(false);
        if self.is_running() {
            return Some("A copy is still running: drop the files again when it is done.".to_string());
        }
        self.import_here(paths);
        Some(String::new())
    }

    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        tool_specs()
    }
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        HostFilesApp::run_tool(self, tool, args_json)
    }
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Host files".into()
    }

    fn hint(&self) -> String {
        HINT.into()
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    fn wants_keyboard(&self) -> bool {
        matches!(self.step, Step::SaveName { .. })
    }

    /// The keyboard walk (F-SDK-284, F-SDK-7487): Tab and Shift+Tab move a focus ring over the buttons of the Host files screen, Enter or Space press the focused one.
    /// The screen uses no Tab; its own Enter and Space keys still reach it while no control is focused (the walk takes them only after Tab). Remove this
    /// method (and the test `the_keyboard_walk_reaches_every_button*`) to turn the walk off.
    fn wants_walk(&self) -> bool {
        true
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if !self.started && matches!(ev, UiEvent::Tick) {
            self.start();
        }
        if matches!(ev, UiEvent::Tick) {
            self.poll();
            return Flow::Stay;
        }
        if self.is_running() {
            return Flow::Stay;
        }
        if self.dlg.is_some() {
            return match self.dialog_event(ev) {
                Some(DialogEvent::Answer(id)) => self.answer(&id),
                Some(DialogEvent::Cancel) => match &self.step {
                    Step::Consent { .. } | Step::Notice => Flow::Back,
                    _ => self.answer("cancel"),
                },
                _ => Flow::Stay,
            };
        }
        if let Step::SaveName { form, .. } = &mut self.step {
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
            match r {
                FormEvent::Submit => self.save(),
                FormEvent::Cancel => self.back_from_form(),
                _ => {}
            }
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(UiKey::Esc) | UiEvent::Action(A_BACK) => return self.back(),
            UiEvent::Wheel(n) => {
                self.list.wheel(*n);
            }
            UiEvent::Gesture(g) => {
                self.list.gesture(g);
            }
            UiEvent::Action(a) if self.list.owns(*a) => {
                self.list.action(*a);
            }
            UiEvent::Key(k) => {
                self.list.key(*k);
            }
            _ => {}
        }
        if let Some(id) = self.list.take_activated() {
            self.activate(&id);
        }
        Flow::Stay
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors();
        let m = cx.metrics();
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        let g = m.gutter();
        let gap = m.gap(Space::Md);
        let width = (w - 2.0 * g).max(0.0);
        let area = Rect::new(0.0, 0.0, w, h);
        // the title of the screen
        let ts = m.size(TypeRole::Title);
        let shown = match &self.step {
            Step::Running { .. } => "Copying".to_string(),
            Step::SaveName { .. } => String::new(),
            _ => self.title.clone(),
        };
        let mut top = gap;
        if !shown.is_empty() && self.dlg.is_none() {
            let t = fit(c, ts, &shown, TextStyle::Bold, width);
            c.text(g, top, ts, th.text, &t, TextStyle::Bold);
        }
        top += m.leading(ts) + gap;
        match &mut self.step {
            Step::Running { label, done, total } => {
                let card = Rect::new(g, top, width.min(m.size(TypeRole::Label) * CARD_EM), (h - top).max(0.0));
                let ls = m.size(TypeRole::Body);
                let l = fit(c, ls, label, TextStyle::Regular, card.w);
                c.text(card.x, card.y, ls, th.text, &l, TextStyle::Regular);
                let frac = if *total == 0 { 0.0 } else { *done as f32 / *total as f32 };
                let used = progress_bar(c, &th, &m, Rect::new(card.x, card.y + m.leading(ls) + gap, card.w, 0.0), "Copied", frac, &format!("{} of {} MB", *done >> 20, total.div_ceil(1 << 20)), Tone::Ok);
                let cs = m.size(TypeRole::Caption);
                let note = fit(c, cs, "You can keep working; this closes by itself when it is done.", TextStyle::Regular, card.w);
                c.text(card.x, used.bottom() + gap, cs, th.muted, &note, TextStyle::Regular);
            }
            Step::SaveName { form, .. } => { form.run(cx.now_ms); form.draw(c, &th, &m, area); },
            _ => {
                let lab = m.size(TypeRole::Label);
                let bh = m.min_target().max(lab * BUTTON_EM);
                let back = if matches!(self.step, Step::Menu) { "Close" } else { "Back" };
                let room = Rect::new(g, top, width, (h - top - bh - 2.0 * gap).max(0.0));
                if self.dlg.is_none() || matches!(self.step, Step::Menu | Step::Browse { .. } | Step::MountOptions { .. }) {
                    if matches!(self.step, Step::Menu | Step::Browse { .. } | Step::MountOptions { .. }) {
                        self.list.draw(c, &th, &m, room);
                    }
                    let bw = (c.measure(lab, back, TextStyle::Bold) + 2.0 * m.gap(Space::Xl)).min(width);
                    widgets::button(c, &th, &m, Rect::new(g, h - bh - gap, bw, bh), back, A_BACK, false);
                }
                if let Some(d) = &self.dlg {
                    d.run(cx.now_ms);
                    d.draw(c, &th, &m, area);
                }
            }
        }
        if self.drop_hover {
            let dest = self.port.dest_label();
            widgets::drop_overlay(c, &th, &m, area, &dest);
        }
    }
}

#[cfg(test)]
mod tests;
