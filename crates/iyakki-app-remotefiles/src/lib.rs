//! REMOTE FILES as an SDK app (owner decision 2026-11-26: every app on the UI SDK; moved from the native tile `iyakki-tile-remotefiles`, F-DATA-31): an SFTP
//! and FTPS client. Saved connections (the password or key is in the vault, never in a settings file), the server's identity shown to confirm the first
//! time and refused loudly when it changes, a folder browser with sorting, upload and download with progress and resume, rename, new folder and delete
//! (after asking), and a transfer queue with cancel and resume.
//!
//! The app never touches the network, the vault or a disk: everything goes through a [`RemoteFilesPort`] (the core's manager of the person's sessions).
//! A job on the server is submitted and its answer is asked for on every heartbeat, so the screen never freezes; Esc stops waiting. Screens:
//!
//! * the connections: a card for each saved connection (`ListView` cards with Edit and Remove on the one under the cursor), New connection, Transfers.
//! * a form for a connection (a Material form: name, protocol, host, port, user, password, vault key, the plain-FTP warning).
//! * the server's identity: a dialog with the fingerprint to compare; on a changed identity the connection is refused, and the only way on is to
//!   forget the old identity on purpose (a second dialog).
//! * the folder browser: the path, sort chips, the entries (folders first), buttons for Up, Upload, Download, New folder, Rename, Delete, Reload, Queue.
//! * a plain name form for a new folder or a rename, a path form for an upload (a file of the person's own files, chosen with the SDK's file chooser) or
//!   for a folder to download into, questions as Material dialogs (delete, replace, forget an identity, remove a connection).
//! * the queue: one card for each transfer with its state, a progress bar for the one under the cursor, Cancel, Resume, Replace, Clear finished.
//!
//! Every colour comes from the Look and every size from the skin's tokens.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{fit, Canvas, TextStyle};
use iyakki_ui_sdk::cards::{chip, empty_state_icon, progress_bar, Tone};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::dialogparts::{Footer, FooterButton, FooterRole};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::{Item, ListStyle, ListView, Select};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::pathfield::{PathEvent, PathField, PickMode};
use iyakki_ui_sdk::remotefiles::{
    check_name, clean_path, conn_from_fields, date_text, join, parent, rate_text, safe_name, size_text, sort_entries, Auth, Conn, Entry, HostCard, Job, JobResult, MemRemote, Opened, Proto, RemoteFilesPort, SortBy,
    State, TransferInfo, TransferReq,
};
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::toolbar::button_flow_more;
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

#[cfg(feature = "tile")]
pub mod core_port;
#[cfg(all(target_arch = "wasm32", feature = "tile"))]
mod guest;

/// `tile.wasm`: the wasm32 build of this app (`cargo build --release --lib --target wasm32-unknown-unknown -p iyakki-app-remotefiles --features tile`, recorded
/// in `tile.wasm.sha256`), the module the browser host serves as the REMOTE FILES tile (F-SDK-2702). `tests/wasm32_guest.rs` builds it again and checks it behaves.
#[cfg(not(target_arch = "wasm32"))]
pub const TILE_WASM: &[u8] = include_bytes!("../tile.wasm");

/// The capabilities the tile asks for (the same as `tile_caps` in `app.toml`): the browser tile host serves the `remote` domain (`tileremote.rs`), the person's own
/// files for an upload or a download come through `home`, and the dock.
pub const TILE_CAPS: [&str; 3] = ["remote", "home", "dock"];

/// The app id the launcher, the dock and the policy know it by (the policy calls Remote files `remote`).
pub const ID: &str = "remote";
/// One line of key help for the header.
pub const HINT: &str = "Enter connect or open · n new · e edit · d download · u upload · t transfers · Esc back";
/// The lines of the help popup.
pub const HELP: [&str; 7] = [
    "Saved connections: New connection adds one (SFTP, FTPS or plain FTP), Edit changes it, Remove deletes it. The password or key is kept in your vault.",
    "The first time you connect, the server's identity (a fingerprint) is shown. Compare it with the one the server's owner gave you, then trust it.",
    "If a trusted server later shows a different identity the connection is refused. Only forget the old one if you know the server was reinstalled.",
    "In a folder: Enter opens a folder or downloads a file, Left or Backspace goes up, Upload sends a file, Download saves one (d; D asks for the folder).",
    "Rename, New folder and Delete work on the server (delete asks first; folders must be empty). 1 2 3 sort by name, size, date; again reverses. F5 reloads.",
    "Transfers shows the queue: Cancel stops one, Resume continues a stopped transfer from the bytes already there, Replace overwrites, Clear finished tidies up.",
    "Plain FTP sends everything unencrypted and is only available after you accept that on the connection.",
];

// ---- action numbers
const A_BACK: u32 = 10;
const A_NEW: u32 = 20;
const A_TRANSFERS: u32 = 21;
const A_UP: u32 = 22;
const A_UPLOAD: u32 = 23;
const A_DOWNLOAD: u32 = 24;
const A_FOLDER: u32 = 25;
const A_RENAME: u32 = 26;
const A_DELETE: u32 = 27;
const A_RELOAD: u32 = 28;
const A_SORT_NAME: u32 = 30;
const A_SORT_SIZE: u32 = 31;
const A_SORT_MOD: u32 = 32;
const A_T_CANCEL: u32 = 33;
const A_T_RESUME: u32 = 34;
const A_T_REPLACE: u32 = 35;
const A_T_CLEAR: u32 = 36;
const A_EDIT: u32 = 37;
const A_REMOVE: u32 = 38;
const A_MORE: u32 = 40;
const A_DLG: u32 = 300;
const A_FORM: u32 = 600;
const A_PATH: u32 = 1000;
const A_LIST: u32 = 3000;
const A_TLIST: u32 = 3200;
/// How many heartbeats (about 30 a second) pass between two looks at the transfer queue.
const POLL_TICKS: u64 = 15;
/// A button is this many label heights high (at least the smallest target for the pointer in use).
const BUTTON_EM: f32 = 2.1;
/// The tool bar takes at most this share of the room above the list; the rest of its buttons are behind More.
const TOOLBAR_SHARE: f32 = 0.6;
/// The list is left at least this many targets of height, so a row can always be seen and pressed.
const MIN_ROWS: f32 = 3.0;

#[derive(Clone, Debug)]
enum PendKind {
    Open(String),
    List,
    /// A change on the server; list this folder again afterwards.
    Change(String),
}

struct Pending {
    ticket: u64,
    kind: PendKind,
}

#[derive(Clone, Debug)]
enum Ask {
    Delete(Entry),
    Overwrite(TransferReq),
    ForgetPin(String),
    RemoveConn(String),
}

#[derive(Clone, Debug)]
enum NameFor {
    Mkdir,
    Rename(String),
}

enum Step {
    Connections,
    ConnForm { form: ModalForm, replacing: Option<String>, keys: Vec<String> },
    Card { card: HostCard, name: String },
    Browse,
    Transfers,
    NameForm { form: ModalForm, what: NameFor },
    PathForm { form: ModalForm, pick: PathField, download: bool },
    Confirm(Ask),
}

pub struct RemoteFilesApp {
    port: Box<dyn RemoteFilesPort>,
    /// The port has been asked for the saved connections (a deferred app does it at its first heartbeat).
    loaded: bool,
    step: Step,
    dlg: Option<Dialog>,
    /// The saved connections, or the entries of the folder.
    list: ListView,
    /// The transfers.
    tlist: ListView,
    pending: Option<Pending>,
    // the browser
    session: Option<u64>,
    conn: String,
    path: String,
    entries: Vec<Entry>,
    sort: SortBy,
    ascending: bool,
    transfers: Vec<TransferInfo>,
    /// An upload into the open folder finished: read the folder again as soon as nothing else is pending (F-SDK-2471).
    relist: bool,
    /// The uploads already seen finished (so each one reads the folder again once).
    seen_done: Vec<u64>,
    note: Option<(String, bool)>,
    tick: u64,
    /// The buttons the last frame left out of the tool bar (their label and action): the rows of the More menu.
    hidden: Vec<(String, u32)>,
    /// The actions of the More menu while it is open (the dialog's rows, in order).
    more_open: Vec<u32>,
}

impl RemoteFilesApp {
    /// The connections screen over a port.
    pub fn new(port: Box<dyn RemoteFilesPort>) -> RemoteFilesApp {
        let mut a = RemoteFilesApp::deferred(port);
        a.loaded = true;
        a.fill_connections();
        a
    }

    /// The app over a port that is not asked yet: the first heartbeat reads the saved connections. A WASM tile starts like this, because its door to the core
    /// opens with the first heartbeat, not while the module is being made (F-SDK-2702).
    pub fn deferred(port: Box<dyn RemoteFilesPort>) -> RemoteFilesApp {
        let mut list = ListView::new(A_LIST, Select::Single);
        list.pick.searchable = false;
        let mut tlist = ListView::new(A_TLIST, Select::Single);
        tlist.pick.searchable = false;
        tlist.style = ListStyle::Cards;
        RemoteFilesApp { port, loaded: false, step: Step::Connections, dlg: None, list, tlist, pending: None, session: None, conn: String::new(), path: "/".into(), entries: Vec::new(), sort: SortBy::Name, ascending: true, transfers: Vec::new(), relist: false, seen_done: Vec::new(), note: None, tick: 0, hidden: Vec::new(), more_open: Vec::new() }
    }

    /// An app over a manager that is not there: what a host shows before it has the core (every call says so in words).
    pub fn empty() -> RemoteFilesApp {
        RemoteFilesApp::new(Box::new(MemRemote::unavailable()))
    }

    // ------------------------------------------------------------------ what the screens show (tests read these)

    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn connected(&self) -> bool {
        self.session.is_some()
    }

    /// The names of the entries of the folder, in the order shown.
    pub fn names(&self) -> Vec<String> {
        self.entries.iter().map(|e| e.name.clone()).collect()
    }

    pub fn in_browser(&self) -> bool {
        matches!(self.step, Step::Browse)
    }

    pub fn in_queue(&self) -> bool {
        matches!(self.step, Step::Transfers)
    }

    /// The card of the server's identity on screen, when there is one.
    pub fn on_card(&self) -> Option<&HostCard> {
        match &self.step {
            Step::Card { card, .. } => Some(card),
            _ => None,
        }
    }

    pub fn sort_state(&self) -> (SortBy, bool) {
        (self.sort, self.ascending)
    }

    /// The last sentence the app told the person, and whether it was good news.
    pub fn note(&self) -> Option<(String, bool)> {
        self.note.clone()
    }

    /// Waiting for the server.
    pub fn is_waiting(&self) -> bool {
        self.pending.is_some()
    }

    /// The title of the screen now.
    pub fn screen_title(&self) -> String {
        match (&self.step, &self.dlg) {
            (_, Some(d)) => d.title.clone(),
            (Step::ConnForm { form, .. }, _) | (Step::NameForm { form, .. }, _) | (Step::PathForm { form, .. }, _) => form.title.clone(),
            (Step::Browse, _) => format!("Remote files · {}", self.conn),
            (Step::Transfers, _) => "Transfers".into(),
            _ => "Remote files".into(),
        }
    }

    /// The rows of the list on screen (empty on a dialog or a form).
    pub fn items(&self) -> Vec<String> {
        match self.step {
            Step::Connections | Step::Browse => self.list.shown(),
            Step::Transfers => self.tlist.shown(),
            _ => Vec::new(),
        }
    }

    pub fn dialog_text(&self) -> String {
        self.dlg.as_ref().map(|d| d.message.clone()).unwrap_or_default()
    }

    pub fn dialog_buttons(&self) -> Vec<String> {
        self.dlg.as_ref().map(|d| d.buttons().to_vec()).unwrap_or_default()
    }

    /// The error under the field of a form, when there is one.
    pub fn form_error(&self) -> Option<String> {
        match &self.step {
            Step::ConnForm { form, .. } | Step::NameForm { form, .. } | Step::PathForm { form, .. } => form.error().map(String::from),
            _ => None,
        }
    }

    pub fn in_form(&self) -> bool {
        matches!(self.step, Step::ConnForm { .. } | Step::NameForm { .. } | Step::PathForm { .. })
    }

    /// Set the text of field `i` of the form on screen (what typing it would do).
    pub fn set_field(&mut self, i: usize, text: &str) {
        match &mut self.step {
            Step::ConnForm { form, .. } | Step::NameForm { form, .. } | Step::PathForm { form, .. } => form.set_value(i, text),
            _ => {}
        }
    }

    /// Choose option `n` of the choice field `i` of the form on screen.
    pub fn set_choice(&mut self, i: usize, n: usize) {
        if let Step::ConnForm { form, .. } = &mut self.step {
            form.set_choice(i, n);
        }
    }

    /// Where the rows of the list on screen were drawn last.
    pub fn list_area(&self) -> Rect {
        if matches!(self.step, Step::Transfers) { self.tlist.rows_area() } else { self.list.rows_area() }
    }

    /// One heartbeat of the background work (the answer of the server, the queue), as the host's tick does.
    pub fn beat(&mut self) {
        self.tick += 1;
        self.poll();
        if self.tick % POLL_TICKS == 0 {
            self.refresh_transfers();
        }
    }

    /// Press the row whose label starts with `prefix` (what a tap on it does); false when there is none.
    pub fn press(&mut self, prefix: &str) -> bool {
        let list = if matches!(self.step, Step::Transfers) { &self.tlist } else { &self.list };
        let rows = list.rows();
        let items = list.items();
        let Some(id) = rows.into_iter().map(|i| &items[i]).find(|it| it.label.starts_with(prefix)).map(|it| it.id.clone()) else { return false };
        if let Some(k) = rows_position(list, &id) {
            if matches!(self.step, Step::Transfers) {
                self.tlist.pick.cursor = k;
            } else {
                self.list.pick.cursor = k;
            }
        }
        self.activate(&id, false);
        true
    }

    /// Press the dialog button that starts with `prefix`; false when there is none.
    pub fn press_button(&mut self, prefix: &str) -> bool {
        let Some(id) = self.dlg.as_ref().and_then(|d| d.answer_ids().into_iter().zip(d.buttons().to_vec()).find(|(_, l)| l.starts_with(prefix)).map(|(i, _)| i)) else { return false };
        self.answer(&id);
        true
    }

    // ------------------------------------------------------------------ the lists

    fn say(&mut self, t: impl Into<String>, ok: bool) {
        self.note = Some((t.into(), ok));
    }

    fn fill_connections(&mut self) {
        let conns = self.port.connections();
        let items: Vec<Item> = conns
            .iter()
            .map(|c| {
                let who = if c.user.is_empty() { "?" } else { c.user.as_str() };
                let how = if c.auth == Auth::Key { format!("key {}", c.key) } else if c.has_password { "password in the vault".to_string() } else { "no password stored".to_string() };
                Item::new(&format!("c:{}", c.name), &c.name).with_sub(&format!("{} · {}@{}:{} · {}", c.proto.label(), who, c.host, c.port, how))
            })
            .collect();
        self.list.style = ListStyle::Cards;
        self.list.row_buttons = Vec::new();
        let keep = self.list.pick.cursor;
        self.list.set_items(items);
        self.list.pick.cursor = keep.min(conns.len().saturating_sub(1));
    }

    fn fill_browse(&mut self, keep: Option<&str>) {
        let items: Vec<Item> = self
            .entries
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let shown: String = e.name.chars().map(|c| if c.is_control() { '?' } else { c }).collect();
                let label = format!("{shown}{}", if e.is_dir { "/" } else if e.is_link { " ->" } else { "" });
                let detail = if e.is_dir { date_text(e.modified) } else { format!("{}  {}", size_text(e.size), date_text(e.modified)).trim().to_string() };
                Item::new(&format!("e:{i}"), &label).with_detail(&detail)
            })
            .collect();
        self.list.style = ListStyle::Rows;
        self.list.row_buttons = Vec::new();
        self.list.set_items(items);
        self.list.pick.cursor = keep.and_then(|n| self.entries.iter().position(|e| e.name == n)).unwrap_or(0);
    }

    fn fill_transfers(&mut self) {
        let keep = self.tlist.pick.cursor;
        let items: Vec<Item> = self
            .transfers
            .iter()
            .map(|t| {
                let name = t.remote.rsplit('/').next().unwrap_or("");
                Item::new(&format!("t:{}", t.id), &format!("{} {}", if t.download { "Download" } else { "Upload" }, name)).with_sub(&transfer_line(t)).with_detail(&percent(t))
            })
            .collect();
        let n = items.len();
        self.tlist.set_items(items);
        self.tlist.pick.cursor = keep.min(n.saturating_sub(1));
    }

    fn refresh_transfers(&mut self) {
        self.transfers = self.port.transfers();
        // an upload that finished into the folder on screen: the listing must show the file, so a second drop of its name asks before it replaces
        let folder = clean_path(&self.path);
        for t in self.transfers.iter().filter(|t| !t.download && t.state == State::Done) {
            if self.seen_done.contains(&t.id) {
                continue;
            }
            self.seen_done.push(t.id);
            if self.session.is_some() && clean_path(t.remote.rsplit_once('/').map(|(d, _)| d).filter(|d| !d.is_empty()).unwrap_or("/")) == folder {
                self.relist = true;
            }
        }
        if self.relist && self.pending.is_none() && matches!(self.step, Step::Browse) {
            self.relist = false;
            self.go(&folder);
        }
        if matches!(self.step, Step::Transfers) {
            self.fill_transfers();
        }
    }

    fn selected(&self) -> Option<&Entry> {
        let id = self.list.cursor_id()?;
        let i: usize = id.strip_prefix("e:")?.parse().ok()?;
        self.entries.get(i)
    }

    fn selected_conn(&self) -> Option<String> {
        self.list.cursor_id().and_then(|id| id.strip_prefix("c:")).map(String::from)
    }

    fn selected_transfer(&self) -> Option<TransferInfo> {
        let id = self.tlist.cursor_id()?;
        let n: u64 = id.strip_prefix("t:")?.parse().ok()?;
        self.transfers.iter().find(|t| t.id == n).cloned()
    }

    // ------------------------------------------------------------------ jobs

    fn submit(&mut self, job: Job, kind: PendKind) {
        let ticket = self.port.submit(job);
        self.pending = Some(Pending { ticket, kind });
        self.poll();
    }

    fn go(&mut self, path: &str) {
        let Some(s) = self.session else { return };
        let p = clean_path(path);
        self.submit(Job::List(s, p), PendKind::List);
    }

    fn open_connection(&mut self, name: &str) {
        self.conn = name.to_string();
        self.submit(Job::Open(name.to_string()), PendKind::Open(name.to_string()));
    }

    /// Take a finished answer, if there is one.
    fn poll(&mut self) {
        let Some(p) = self.pending.as_ref() else { return };
        let Some(r) = self.port.take(p.ticket) else { return };
        let Some(p) = self.pending.take() else { return };
        match (p.kind, r) {
            (PendKind::Open(name), JobResult::Opened(o)) => match o {
                Opened::Ready(id) => {
                    self.session = Some(id);
                    self.step = Step::Browse;
                    self.entries.clear();
                    self.fill_browse(None);
                    self.note = None;
                    self.go("/");
                }
                Opened::Unknown(card) | Opened::Changed(card) => self.show_card(card, name),
            },
            (PendKind::List, JobResult::Listing(path, entries)) => {
                self.path = clean_path(&path);
                self.entries = entries;
                sort_entries(&mut self.entries, self.sort, self.ascending);
                self.fill_browse(None);
            }
            (PendKind::Change(dir), JobResult::Done(msg)) => {
                self.say(msg, true);
                self.go(&dir);
            }
            (_, JobResult::Failed(e)) => {
                if self.session.is_none() {
                    self.step = Step::Connections;
                    self.fill_connections();
                }
                self.say(e, false);
            }
            (_, _) => self.say("the answer did not match the request", false),
        }
    }

    fn disconnect(&mut self) {
        if let Some(s) = self.session.take() {
            self.port.close(s);
        }
        self.step = Step::Connections;
        self.entries.clear();
        self.path = "/".into();
        self.fill_connections();
    }

    // ------------------------------------------------------------------ dialogs

    fn show_card(&mut self, card: HostCard, name: String) {
        let changed = card.pinned.is_some();
        let mut lines: Vec<String> = Vec::new();
        if changed {
            lines.push(format!("The connection “{name}” to {}:{} was REFUSED. The server now shows a different {} than the one you trusted.", card.host, card.port, card.kind));
            lines.push("This happens when the server was reinstalled, but also when someone is listening in between. Nothing was sent to it: no password, no file.".into());
        } else {
            lines.push(format!("First contact with {}:{} for “{name}”. Compare this fingerprint with the one the server's owner gave you.", card.host, card.port));
        }
        lines.push(format!("NOW ({}): {}", card.kind, card.fingerprint));
        if let Some(old) = &card.pinned {
            lines.push(format!("PINNED BEFORE: {old}"));
        }
        let footer = if changed {
            Footer::Custom(vec![FooterButton::new("Close", "close", FooterRole::Primary).with_key_hint("Esc"), FooterButton::new("Forget the old identity…", "forget", FooterRole::Danger)])
        } else {
            Footer::Custom(vec![FooterButton::new("Cancel", "cancel", FooterRole::Secondary).with_key_hint("Esc"), FooterButton::new("Trust and connect", "trust", FooterRole::Primary)])
        };
        let title = if changed { "The server's identity has changed" } else { "Is this the right server?" };
        self.dlg = Some(Dialog::with_footer(A_DLG, title, footer).text(&lines.join("\n\n")).modal_strict());
        self.step = Step::Card { card, name };
    }

    fn ask(&mut self, ask: Ask) {
        let (title, text, yes) = match &ask {
            Ask::Delete(e) => ("Delete from the server?".to_string(), format!("Delete the {} “{}” on the server?", if e.is_dir { "empty folder" } else { "file" }, e.name), "Delete"),
            Ask::Overwrite(r) => ("Replace the file?".to_string(), format!("Replace “{}” {}?", r.remote.rsplit('/').next().unwrap_or(""), if r.download { "on this computer" } else { "on the server" }), "Replace"),
            Ask::ForgetPin(n) => ("Forget the pinned identity?".to_string(), format!("Forget the pinned identity of “{n}”? Do this only if you know the server was reinstalled."), "Forget"),
            Ask::RemoveConn(n) => ("Remove the connection?".to_string(), format!("Remove the connection “{n}” and its stored password?"), "Remove"),
        };
        let footer = Footer::Custom(vec![FooterButton::new("Cancel", "cancel", FooterRole::Secondary).with_key_hint("Esc"), FooterButton::new(yes, "yes", FooterRole::Danger)]);
        self.dlg = Some(Dialog::with_footer(A_DLG, &title, footer).text(&text).modal_strict());
        self.step = Step::Confirm(ask);
    }

    fn back_screen(&self, ask: &Ask) -> bool {
        // true: the connections list; false: the browser
        matches!(ask, Ask::RemoveConn(_) | Ask::ForgetPin(_)) || (matches!(ask, Ask::Overwrite(_)) && self.session.is_none())
    }

    /// What a button of the open dialog does.
    fn answer(&mut self, id: &str) -> Flow {
        let step = std::mem::replace(&mut self.step, Step::Connections);
        self.dlg = None;
        match step {
            Step::Card { card, name } => {
                let changed = card.pinned.is_some();
                match id {
                    "trust" if !changed => match self.port.trust(&name, &card.fingerprint) {
                        Ok(()) => {
                            self.fill_connections();
                            self.open_connection(&name);
                        }
                        Err(e) => {
                            self.fill_connections();
                            self.say(e, false);
                        }
                    },
                    "forget" if changed => self.ask(Ask::ForgetPin(name)),
                    _ => self.fill_connections(),
                }
            }
            Step::Confirm(ask) => {
                let to_list = self.back_screen(&ask);
                self.step = if to_list { Step::Connections } else { Step::Browse };
                if to_list {
                    self.fill_connections();
                }
                if id != "yes" {
                    return Flow::Stay;
                }
                match ask {
                    Ask::Delete(e) => {
                        if let Some(s) = self.session {
                            let dir = self.path.clone();
                            self.submit(Job::Delete(s, join(&dir, &e.name), e.is_dir), PendKind::Change(dir));
                        }
                    }
                    Ask::Overwrite(mut req) => {
                        req.overwrite = true;
                        self.queue(&req);
                    }
                    Ask::ForgetPin(name) => match self.port.forget_host(&name) {
                        Ok(()) => self.say("The old identity is forgotten. The next connection will ask you to confirm the new one.", true),
                        Err(e) => self.say(e, false),
                    },
                    Ask::RemoveConn(name) => match self.port.remove(&name) {
                        Ok(()) => {
                            self.list.pick.cursor = 0;
                            self.fill_connections();
                            self.say(format!("Removed {name} (its password is removed from the vault)"), true);
                        }
                        Err(e) => self.say(e, false),
                    },
                }
            }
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

    // ------------------------------------------------------------------ forms

    fn conn_form(&mut self, edit: Option<&Conn>) {
        let keys = self.port.key_names();
        let mut key_opts: Vec<&str> = vec!["(none: use the password)"];
        key_opts.extend(keys.iter().map(|k| k.as_str()));
        let proto = edit.map_or(0, |c| Proto::ALL.iter().position(|p| *p == c.proto).unwrap_or(0));
        let key_sel = edit.filter(|c| c.auth == Auth::Key).and_then(|c| keys.iter().position(|k| *k == c.key)).map_or(0, |i| i + 1);
        let form = ModalForm::new(A_FORM, if edit.is_some() { "Edit connection" } else { "New connection" })
            .with_note("The password or key stays in your vault, never in a settings file. Leave the password empty when editing to keep the one stored.")
            .with_submit("Save")
            .text("Name", edit.map_or("", |c| c.name.as_str()), "a short name, such as office-nas")
            .choice("Protocol", &["SFTP (over SSH)", "FTPS (FTP with TLS)", "FTP (plain, not encrypted)"], proto, "")
            .text("Host", edit.map_or("", |c| c.host.as_str()), "name or address")
            .text("Port", &edit.map_or(String::new(), |c| c.port.to_string()), "empty: the protocol's usual port")
            .text("User", edit.map_or("", |c| c.user.as_str()), "login name")
            .secret("Password", if edit.is_some_and(|c| c.has_password) { "stored; empty keeps it" } else { "kept in the vault" })
            .choice("Vault key", &key_opts, key_sel, "for SFTP: sign in with a key from your vault instead of a password")
            .choice("Plain FTP", &["I do not accept sending everything unencrypted", "I accept: my password and files may be read on the way"], usize::from(edit.is_some_and(|c| c.plain_ok)), "");
        self.step = Step::ConnForm { form, replacing: edit.map(|c| c.name.clone()), keys };
    }

    fn submit_conn(&mut self) {
        let Step::ConnForm { form, replacing, keys } = &mut self.step else { return };
        let key = match form.choice_of(6) {
            0 => String::new(),
            n => keys.get(n - 1).cloned().unwrap_or_default(),
        };
        let made = conn_from_fields(&form.value(0), form.choice_of(1), &form.value(2), &form.value(3), &form.value(4), !key.is_empty(), &form.raw(5), &key, form.choice_of(7) == 1);
        match made {
            Err(e) => form.set_error(Some(&e)),
            Ok((conn, pw)) => {
                let replacing = replacing.clone();
                match self.port.save(&conn, pw.as_deref(), replacing.as_deref()) {
                    Ok(()) => {
                        if let Step::ConnForm { form, .. } = &mut self.step {
                            form.clear_secrets();
                        }
                        self.step = Step::Connections;
                        self.fill_connections();
                        self.say(format!("Saved {}", conn.name), true);
                    }
                    Err(e) => {
                        if let Step::ConnForm { form, .. } = &mut self.step {
                            form.set_error(Some(&e));
                        }
                    }
                }
            }
        }
    }

    fn name_form(&mut self, what: NameFor) {
        let form = match &what {
            NameFor::Mkdir => ModalForm::new(A_FORM, "New folder").with_submit("Make it").text("Name", "", "folder name"),
            NameFor::Rename(old) => ModalForm::new(A_FORM, "Rename").with_submit("Rename").text("New name", old, "a name, not a path"),
        };
        self.step = Step::NameForm { form, what };
    }

    fn submit_name(&mut self) {
        let Step::NameForm { form, what } = &mut self.step else { return };
        let name = match check_name(&form.value(0)) {
            Ok(n) => n,
            Err(e) => return form.set_error(Some(&e)),
        };
        let what = what.clone();
        let Some(s) = self.session else { return };
        self.step = Step::Browse;
        let dir = self.path.clone();
        match what {
            NameFor::Mkdir => self.submit(Job::Mkdir(s, join(&dir, &name)), PendKind::Change(dir)),
            NameFor::Rename(old) => self.submit(Job::Rename(s, join(&dir, &old), join(&dir, &name)), PendKind::Change(dir)),
        }
    }

    fn path_form(&mut self, download: bool) {
        let (title, label, init, mode) = if download { ("Download to which folder?", "Folder on this computer", self.port.download_dir(), PickMode::Folder) } else { ("Upload which file?", "File on this computer", String::new(), PickMode::File) };
        let form = ModalForm::new(A_FORM, title).with_submit(if download { "Download" } else { "Upload" }).path(label, &init, "a path in your files; Browse chooses one").required();
        self.step = Step::PathForm { form, pick: PathField::new(A_PATH, label, mode), download };
    }

    fn submit_path(&mut self) {
        let Step::PathForm { form, download, .. } = &mut self.step else { return };
        let (path, download) = (form.value(0).trim().to_string(), *download);
        if path.is_empty() {
            return form.set_error(Some("Type or choose a path."));
        }
        self.step = Step::Browse;
        if download {
            if let Some(e) = self.selected().cloned() {
                self.start_download(&e, Some(path));
            }
        } else {
            self.start_upload(&path);
        }
    }

    fn form_event(&mut self, ev: &UiEvent) {
        // the file chooser over a path form takes everything while it is open
        if let Step::PathForm { form, pick, .. } = &mut self.step {
            if pick.is_open() {
                let r = match ev {
                    UiEvent::Action(a) if pick.owns(*a) => pick.action(*a, self.port.files()),
                    UiEvent::Key(k) if pick.wants_keys() => pick.key(*k, self.port.files()),
                    UiEvent::Text(t) => {
                        pick.text(t);
                        PathEvent::None
                    }
                    UiEvent::Wheel(n) => {
                        pick.wheel(*n);
                        PathEvent::None
                    }
                    UiEvent::Gesture(g) => {
                        pick.gesture(g);
                        PathEvent::None
                    }
                    _ => PathEvent::None,
                };
                if let PathEvent::Changed(v) = r {
                    form.set_value(0, &v);
                }
                return;
            }
        }
        let r = match &mut self.step {
            Step::ConnForm { form, .. } | Step::NameForm { form, .. } | Step::PathForm { form, .. } => match ev {
                UiEvent::Action(a) if form.owns(*a) => form.action(*a),
                UiEvent::Key(k) => form.key(*k),
                UiEvent::KeyMod(k, m) => form.key_mod(*k, m.shift),
                UiEvent::Text(t) => form.text_in(t),
                UiEvent::Wheel(n) => {
                    form.wheel(*n);
                    FormEvent::None
                }
                _ => FormEvent::None,
            },
            _ => return,
        };
        match r {
            FormEvent::Submit => match &self.step {
                Step::ConnForm { .. } => self.submit_conn(),
                Step::NameForm { .. } => self.submit_name(),
                _ => self.submit_path(),
            },
            FormEvent::Cancel => {
                let to_list = matches!(self.step, Step::ConnForm { .. });
                self.step = if to_list { Step::Connections } else { Step::Browse };
                if to_list {
                    self.fill_connections();
                }
            }
            FormEvent::Browse(_) => {
                if let Step::PathForm { form, pick, .. } = &mut self.step {
                    pick.set_value(&form.value(0));
                    pick.open(self.port.files());
                }
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------------ transfers

    fn start_download(&mut self, e: &Entry, dest: Option<String>) {
        let Some(s) = self.session else { return };
        if e.is_dir {
            self.say("Open the folder and pick the files in it (folders are not downloaded whole).", false);
            return;
        }
        let Some(name) = safe_name(&e.name) else {
            self.say("That file name cannot be used on this computer.", false);
            return;
        };
        let dir = dest.unwrap_or_else(|| self.port.download_dir());
        let req = TransferReq { session: s, download: true, remote: join(&self.path, &e.name), local: join(&dir, &name), overwrite: false };
        match self.port.start_transfer(&req) {
            Ok(_) => self.say(format!("Downloading {} (Transfers shows the queue)", e.name), true),
            Err(err) => self.say(err, false),
        }
    }

    fn start_upload(&mut self, local: &str) {
        let Some(s) = self.session else { return };
        let Some(base) = local.rsplit('/').next().and_then(safe_name) else {
            self.say("That file has no usable name.", false);
            return;
        };
        let req = TransferReq { session: s, download: false, remote: join(&self.path, &base), local: local.to_string(), overwrite: false };
        if self.entries.iter().any(|e| e.name == base) {
            self.ask(Ask::Overwrite(req));
            return;
        }
        self.queue(&req);
    }

    fn queue(&mut self, req: &TransferReq) {
        match self.port.start_transfer(req) {
            Ok(_) => self.say(if req.download { "Download queued (Transfers shows the queue)" } else { "Upload queued (Transfers shows the queue)" }, true),
            Err(e) => self.say(e, false),
        }
    }

    fn set_sort(&mut self, by: SortBy) {
        if self.sort == by {
            self.ascending = !self.ascending;
        } else {
            self.sort = by;
            self.ascending = true;
        }
        let keep = self.selected().map(|e| e.name.clone());
        sort_entries(&mut self.entries, self.sort, self.ascending);
        self.fill_browse(keep.as_deref());
    }

    fn show_transfers(&mut self) {
        self.refresh_transfers();
        self.step = Step::Transfers;
        self.fill_transfers();
    }

    // ------------------------------------------------------------------ events

    /// A row was activated: a tap, or Enter when `by_key`.
    fn activate(&mut self, id: &str, by_key: bool) {
        match self.step {
            Step::Connections => {
                if let Some(name) = id.strip_prefix("c:") {
                    let name = name.to_string();
                    self.open_connection(&name);
                }
            }
            Step::Browse => {
                let Some(e) = id.strip_prefix("e:").and_then(|n| n.parse::<usize>().ok()).and_then(|i| self.entries.get(i)).cloned() else { return };
                if e.is_dir {
                    let p = join(&self.path, &e.name);
                    self.go(&p);
                } else if by_key {
                    self.start_download(&e, None);
                } else {
                    self.say(format!("{} chosen: Download saves it (d).", e.name), true);
                }
            }
            _ => {}
        }
    }

    fn up(&mut self) {
        let up = parent(&self.path);
        if up != self.path {
            self.go(&up);
        }
    }

    fn do_browse_action(&mut self, a: u32) {
        match a {
            A_UP => self.up(),
            A_UPLOAD => self.path_form(false),
            A_DOWNLOAD => {
                if let Some(e) = self.selected().cloned() {
                    self.start_download(&e, None);
                }
            }
            A_FOLDER => self.name_form(NameFor::Mkdir),
            A_RENAME => {
                if let Some(e) = self.selected().cloned() {
                    self.name_form(NameFor::Rename(e.name));
                }
            }
            A_DELETE => {
                if let Some(e) = self.selected().cloned() {
                    self.ask(Ask::Delete(e));
                }
            }
            A_RELOAD => {
                let p = self.path.clone();
                self.go(&p);
            }
            A_TRANSFERS => self.show_transfers(),
            A_SORT_NAME => self.set_sort(SortBy::Name),
            A_SORT_SIZE => self.set_sort(SortBy::Size),
            A_SORT_MOD => self.set_sort(SortBy::Modified),
            _ => {}
        }
    }

    /// Do what a button of the tool bar does (the More menu chose it).
    fn perform(&mut self, a: u32) {
        let ev = UiEvent::Action(a);
        match self.step {
            Step::Connections => {
                self.ev_connections(&ev);
            }
            Step::Browse => {
                self.ev_browse(&ev);
            }
            Step::Transfers => {
                self.ev_transfers(&ev);
            }
            _ => {}
        }
    }

    fn ev_connections(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc | UiKey::Char('q')) | UiEvent::Action(A_BACK) => return Flow::Back,
            UiEvent::Action(A_NEW) | UiEvent::Key(UiKey::Char('n')) => self.conn_form(None),
            UiEvent::Action(A_TRANSFERS) | UiEvent::Key(UiKey::Char('t')) => self.show_transfers(),
            UiEvent::Action(A_EDIT) | UiEvent::Key(UiKey::Char('e')) => {
                if let Some(name) = self.selected_conn() {
                    if let Some(c) = self.port.connections().into_iter().find(|c| c.name == name) {
                        self.conn_form(Some(&c));
                    }
                }
            }
            UiEvent::Action(A_REMOVE) | UiEvent::Key(UiKey::Char('d') | UiKey::Delete) => {
                if let Some(name) = self.selected_conn() {
                    self.ask(Ask::RemoveConn(name));
                }
            }
            _ => {}
        }
        Flow::Stay
    }

    fn ev_browse(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc | UiKey::Char('q')) | UiEvent::Action(A_BACK) => self.disconnect(),
            UiEvent::Key(UiKey::Left | UiKey::Backspace) => self.up(),
            UiEvent::Key(UiKey::Right) => {
                if let Some(e) = self.selected().cloned().filter(|e| e.is_dir) {
                    let p = join(&self.path, &e.name);
                    self.go(&p);
                }
            }
            UiEvent::Key(UiKey::Char('1')) => self.do_browse_action(A_SORT_NAME),
            UiEvent::Key(UiKey::Char('2')) => self.do_browse_action(A_SORT_SIZE),
            UiEvent::Key(UiKey::Char('3')) => self.do_browse_action(A_SORT_MOD),
            UiEvent::Key(UiKey::F(5)) => self.do_browse_action(A_RELOAD),
            UiEvent::Key(UiKey::Char('d')) => self.do_browse_action(A_DOWNLOAD),
            UiEvent::Key(UiKey::Char('D')) => {
                if self.selected().is_some_and(|e| !e.is_dir) {
                    self.path_form(true);
                }
            }
            UiEvent::Key(UiKey::Char('u')) => self.do_browse_action(A_UPLOAD),
            UiEvent::Key(UiKey::Char('n')) => self.do_browse_action(A_FOLDER),
            UiEvent::Key(UiKey::Char('m') | UiKey::F(2)) => self.do_browse_action(A_RENAME),
            UiEvent::Key(UiKey::Delete | UiKey::Char('x')) => self.do_browse_action(A_DELETE),
            UiEvent::Key(UiKey::Char('t')) => self.do_browse_action(A_TRANSFERS),
            UiEvent::Action(a) if *a == A_TRANSFERS || (A_UP..=A_SORT_MOD).contains(a) => self.do_browse_action(*a),
            _ => {}
        }
        Flow::Stay
    }

    fn ev_transfers(&mut self, ev: &UiEvent) -> Flow {
        let back = |me: &mut RemoteFilesApp| {
            me.step = if me.session.is_some() { Step::Browse } else { Step::Connections };
            if me.session.is_none() {
                me.fill_connections();
            }
        };
        match ev {
            UiEvent::Key(UiKey::Esc | UiKey::Char('q')) | UiEvent::Action(A_BACK) => back(self),
            UiEvent::Action(A_T_CANCEL) | UiEvent::Key(UiKey::Char('c')) => {
                if let Some(t) = self.selected_transfer() {
                    self.port.cancel_transfer(t.id);
                }
            }
            UiEvent::Action(A_T_RESUME) | UiEvent::Key(UiKey::Char('r')) => {
                if let Some(t) = self.selected_transfer().filter(|t| matches!(t.state, State::Failed | State::Cancelled)) {
                    match self.port.retry_transfer(t.id) {
                        Ok(_) => self.say("Continuing from the bytes already there", true),
                        Err(e) => self.say(e, false),
                    }
                }
            }
            UiEvent::Action(A_T_REPLACE) | UiEvent::Key(UiKey::Char('o')) => {
                if let (Some(t), Some(s)) = (self.selected_transfer(), self.session) {
                    if t.state == State::Failed {
                        let req = TransferReq { session: s, download: t.download, remote: t.remote.clone(), local: t.local.clone(), overwrite: true };
                        self.ask(Ask::Overwrite(req));
                    }
                }
            }
            UiEvent::Action(A_T_CLEAR) | UiEvent::Key(UiKey::Char('x')) => self.port.clear_finished(),
            _ => {}
        }
        self.refresh_transfers();
        Flow::Stay
    }
}

fn rows_position(list: &ListView, id: &str) -> Option<usize> {
    list.rows().into_iter().position(|i| list.items()[i].id == id)
}

fn percent(t: &TransferInfo) -> String {
    match t.state {
        State::Done => "100%".into(),
        _ if t.total == 0 => String::new(),
        _ => format!("{}%", (t.done.saturating_mul(100) / t.total).min(100)),
    }
}

fn fraction(t: &TransferInfo) -> f32 {
    if t.state == State::Done {
        1.0
    } else if t.total == 0 {
        0.0
    } else {
        t.done as f32 / t.total as f32
    }
}

fn transfer_line(t: &TransferInfo) -> String {
    match t.state {
        State::Queued => "waiting".to_string(),
        State::Running => format!("{} · {}", if t.total > 0 { format!("{} of {}", size_text(t.done), size_text(t.total)) } else { size_text(t.done) }, rate_text(t.rate)),
        State::Done => "done".into(),
        State::Failed => format!("failed: {}", t.note),
        State::Cancelled => "cancelled".into(),
    }
}

fn tone(t: &TransferInfo) -> Tone {
    match t.state {
        State::Done => Tone::Ok,
        State::Failed => Tone::Err,
        State::Cancelled | State::Queued => Tone::Neutral,
        State::Running => Tone::Accent,
    }
}

impl UiApp for RemoteFilesApp {
    fn id(&self) -> &'static str {
        ID
    }

    /// F-SDK-2471: a file dropped on the window is uploaded into the folder that is open on the server. With no server open it says so and uploads nothing; a name that is already
    /// there asks before it replaces (one question at a time: the next dropped file waits for the answer, the person drops it again). The path goes to the port as it is: the port
    /// reads the file and refuses a folder or a file it may not read, in words.
    fn drop_paths(&mut self, paths: &[String]) -> Option<String> {
        if !self.connected() || !self.in_browser() {
            return Some("Open a server and a folder first, then drop the files again.".to_string());
        }
        let mut waiting = 0usize;
        for (i, p) in paths.iter().enumerate() {
            if self.dlg.is_some() {
                waiting = paths.len() - i;
                break;
            }
            self.start_upload(p);
        }
        if waiting > 0 {
            return Some(format!("{waiting} dropped file(s) wait for the answer above: drop them again afterwards."));
        }
        Some(String::new())
    }

    fn title(&self) -> String {
        "Remote files".into()
    }

    fn hint(&self) -> String {
        HINT.into()
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    fn wants_keyboard(&self) -> bool {
        self.in_form()
    }

    fn wants_all_keys(&self) -> bool {
        true
    }

    /// The keyboard walk (F-SDK-284, F-SDK-7495): Tab and Shift+Tab move a focus ring over the buttons and tabs of REMOTEFILES, Enter or Space press the focused one.
    /// The screen uses no Tab key of its own, and the host does not offer the walk while a text field is in focus ([`UiApp::wants_keyboard`]), so its letter and
    /// Enter keys still work as before. Remove this method (and the test `the_keyboard_walk_reaches_every_button_and_tab`) to turn the walk off.
    fn wants_walk(&self) -> bool {
        true
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if !self.loaded && matches!(ev, UiEvent::Tick) {
            self.loaded = true;
            self.fill_connections();
        }
        if matches!(ev, UiEvent::Tick) {
            self.beat();
            return Flow::Stay;
        }
        self.poll();
        if self.pending.is_some() {
            // waiting for the server: Esc stops waiting (the answer is dropped)
            if matches!(ev, UiEvent::Key(UiKey::Esc)) {
                self.pending = None;
                if self.session.is_none() {
                    self.step = Step::Connections;
                    self.fill_connections();
                }
                self.say("Stopped waiting.", false);
            }
            return Flow::Stay;
        }
        if self.dlg.is_some() && !self.more_open.is_empty() {
            return match self.dialog_event(ev) {
                Some(DialogEvent::Answer(id)) => {
                    let acts = std::mem::take(&mut self.more_open);
                    self.dlg = None;
                    if let Some(a) = Dialog::choice_of(&id).and_then(|i| acts.get(i).copied()) {
                        self.perform(a);
                    }
                    Flow::Stay
                }
                Some(DialogEvent::Cancel) => {
                    self.more_open.clear();
                    self.dlg = None;
                    Flow::Stay
                }
                _ => Flow::Stay,
            };
        }
        if let UiEvent::Action(A_MORE) = ev {
            if self.dlg.is_none() && !self.hidden.is_empty() {
                let labels: Vec<&str> = self.hidden.iter().map(|(l, _)| l.as_str()).collect();
                self.dlg = Some(Dialog::choose(A_DLG, "More", &labels));
                self.more_open = self.hidden.iter().map(|(_, a)| *a).collect();
            }
            return Flow::Stay;
        }
        if self.dlg.is_some() {
            // y and n answer the questions as they always did
            if let UiEvent::Key(UiKey::Char(c)) = ev {
                let id = match (&self.step, c) {
                    (Step::Card { card, .. }, 'y') if card.pinned.is_none() => Some("trust"),
                    (Step::Card { card, .. }, 'f') if card.pinned.is_some() => Some("forget"),
                    (Step::Confirm(_), 'y') => Some("yes"),
                    (Step::Card { .. } | Step::Confirm(_), 'n') => Some("cancel"),
                    _ => None,
                };
                if let Some(id) = id {
                    return self.answer(id);
                }
            }
            return match self.dialog_event(ev) {
                Some(DialogEvent::Answer(id)) => self.answer(&id),
                Some(DialogEvent::Cancel) => self.answer("cancel"),
                _ => Flow::Stay,
            };
        }
        if self.in_form() {
            self.form_event(ev);
            return Flow::Stay;
        }
        // the list that is on screen scrolls by the wheel, a finger and the arrow keys
        let by_key = matches!(ev, UiEvent::Key(UiKey::Enter));
        let list = if matches!(self.step, Step::Transfers) { &mut self.tlist } else { &mut self.list };
        match ev {
            UiEvent::Wheel(n) => {
                list.wheel(*n);
            }
            UiEvent::Gesture(g) => {
                list.gesture(g);
            }
            UiEvent::Action(a) if list.owns(*a) => {
                list.action(*a);
            }
            UiEvent::Key(k @ (UiKey::Up | UiKey::Down | UiKey::Home | UiKey::End | UiKey::PageUp | UiKey::PageDown | UiKey::Enter)) => {
                list.key(*k);
            }
            _ => {}
        }
        if let Some(id) = list.take_activated() {
            self.activate(&id, by_key);
            return Flow::Stay;
        }
        match self.step {
            Step::Connections => self.ev_connections(ev),
            Step::Browse => self.ev_browse(ev),
            Step::Transfers => self.ev_transfers(ev),
            _ => Flow::Stay,
        }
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
        // a form takes the whole pane
        match &mut self.step {
            Step::ConnForm { form, .. } | Step::NameForm { form, .. } => {
                form.run(cx.now_ms);
                form.draw(c, &th, &m, area);
                return;
            }
            Step::PathForm { form, pick, .. } => {
                form.run(cx.now_ms);
                form.draw(c, &th, &m, area);
                pick.draw_overlay(c, &th, &m, area);
                return;
            }
            _ => {}
        }
        // the bottom: Back, and above it one line for the last sentence or the progress of a transfer
        let lab = m.size(TypeRole::Label);
        let bh = m.min_target().max(lab * BUTTON_EM);
        let back_y = h - bh - gap;
        let status_h = m.leading(m.size(TypeRole::Small)) + m.gap(Space::Xxs) + m.gap(Space::Md);
        let status_y = back_y - gap - status_h;
        // everything above the list stays above this line, so the list always has room for some rows
        let limit = (status_y - gap - m.min_target() * MIN_ROWS).max(gap);
        let ts = m.size(TypeRole::Title);
        let mut top = gap;
        if self.dlg.is_none() && top + m.leading(ts) <= limit {
            let t = fit(c, ts, "Remote files", TextStyle::Bold, width);
            c.text(g, top, ts, th.text, &t, TextStyle::Bold);
            top += m.leading(ts) + gap;
        }
        // are the three sort chips one row? when they are not, the sorts are rows of the More menu instead
        let chip_need: f32 = ["Name (down)", "Size (down)", "Modified (down)"].iter().map(|l| c.measure(lab, l, TextStyle::Regular) + 2.0 * m.gap(Space::Lg) + m.gap(Space::Xs)).sum();
        let chips_row = chip_need <= width;
        // the toolbar
        let mut buttons: Vec<ButtonSpec> = Vec::new();
        match self.step {
            Step::Connections => {
                let some = !self.list.items().is_empty();
                buttons.push(ButtonSpec::new("New connection", A_NEW, true));
                let mut b = ButtonSpec::new("Edit", A_EDIT, false);
                b.enabled = some;
                buttons.push(b);
                let mut b = ButtonSpec::new("Remove", A_REMOVE, false);
                b.enabled = some;
                b.danger = true;
                buttons.push(b);
                buttons.push(ButtonSpec::new("Transfers", A_TRANSFERS, false));
            }
            Step::Browse => {
                for (label, a) in [("Up", A_UP), ("Upload", A_UPLOAD), ("Download", A_DOWNLOAD), ("New folder", A_FOLDER), ("Rename", A_RENAME)] {
                    buttons.push(ButtonSpec::new(label, a, false));
                }
                let mut del = ButtonSpec::new("Delete", A_DELETE, false);
                del.danger = true;
                buttons.push(del);
                buttons.push(ButtonSpec::new("Reload", A_RELOAD, false));
                buttons.push(ButtonSpec::new("Queue", A_TRANSFERS, false));
                if !chips_row {
                    for (label, a) in [("Sort by name", A_SORT_NAME), ("Sort by size", A_SORT_SIZE), ("Sort by date", A_SORT_MOD)] {
                        buttons.push(ButtonSpec::new(label, a, false));
                    }
                }
            }
            Step::Transfers => {
                let t = self.selected_transfer();
                let live = t.as_ref().is_some_and(|t| !t.state.finished());
                let stopped = t.as_ref().is_some_and(|t| matches!(t.state, State::Failed | State::Cancelled));
                let failed = t.as_ref().is_some_and(|t| t.state == State::Failed) && self.session.is_some();
                let mut b = ButtonSpec::new("Cancel", A_T_CANCEL, false);
                b.enabled = live;
                buttons.push(b);
                let mut b = ButtonSpec::new("Resume", A_T_RESUME, false);
                b.enabled = stopped;
                buttons.push(b);
                let mut b = ButtonSpec::new("Replace", A_T_REPLACE, false);
                b.enabled = failed;
                buttons.push(b);
                let mut b = ButtonSpec::new("Clear finished", A_T_CLEAR, false);
                b.enabled = self.transfers.iter().any(|t| t.state.finished());
                buttons.push(b);
            }
            _ => {}
        }
        self.hidden.clear();
        if self.dlg.is_none() && !buttons.is_empty() {
            let max_h = ((limit - top).max(0.0) * TOOLBAR_SHARE).max(m.control_h());
            let (end, shown) = button_flow_more(c, &th, &m, Rect::new(g, top, width, 0.0), &buttons, max_h, "More", A_MORE);
            self.hidden = buttons.iter().skip(shown).map(|b| (b.label.to_string(), b.action)).collect();
            top = end.bottom + gap;
        }
        // the path and the sort chips of a folder
        if matches!(self.step, Step::Browse) && self.dlg.is_none() {
            let bs = m.size(TypeRole::Body);
            if top + m.leading(bs) <= limit {
                let p = fit(c, bs, &format!("{}  ·  {}", self.conn, self.path), TextStyle::Mono, width);
                c.text(g, top, bs, th.text, &p, TextStyle::Mono);
                top += m.leading(bs) + m.gap(Space::Xs);
            }
            if chips_row && top + m.control_h() <= limit {
                let mut x = g;
                let mut row_h = 0.0f32;
                for (label, a, by) in [("Name", A_SORT_NAME, SortBy::Name), ("Size", A_SORT_SIZE, SortBy::Size), ("Modified", A_SORT_MOD, SortBy::Modified)] {
                    let shown = if self.sort == by { format!("{label} ({})", if self.ascending { "up" } else { "down" }) } else { label.to_string() };
                    let r = chip(c, &th, &m, (x, top), width, &shown, self.sort == by, a);
                    row_h = row_h.max(r.h);
                    x += r.w + m.gap(Space::Xs);
                }
                top += row_h + gap;
            }
        }
        let room = Rect::new(g, top, width, (status_y - top - gap).max(0.0));
        if self.dlg.is_none() {
            let empty = match self.step {
                Step::Connections => self.list.items().is_empty(),
                Step::Browse => self.entries.is_empty(),
                Step::Transfers => self.transfers.is_empty(),
                _ => false,
            };
            if room.h >= m.min_target() {
                if empty {
                    let (title, body) = match self.step {
                        Step::Connections => ("No saved connections", "Add an SFTP, FTPS or FTP server with New connection. Passwords and keys stay in your vault."),
                        Step::Browse => ("This folder is empty", "Upload a file, or make a folder."),
                        _ => ("No transfers", "Downloads and uploads you start are listed here."),
                    };
                    empty_state_icon(c, &th, &m, room, "data", title, body, None);
                } else {
                    match self.step {
                        Step::Connections | Step::Browse => self.list.draw(c, &th, &m, room),
                        Step::Transfers => self.tlist.draw(c, &th, &m, room),
                        _ => {}
                    }
                }
            }
            // the status line: waiting, the last sentence, or the progress of the transfer that runs
            if self.pending.is_some() {
                let dots = ".".repeat(1 + (self.tick / 10 % 3) as usize);
                let t = fit(c, m.size(TypeRole::Small), &format!("Working{dots}  (Esc stops waiting)"), TextStyle::Bold, width);
                c.text(g, status_y, m.size(TypeRole::Small), th.accent, &t, TextStyle::Bold);
            } else if let Some((t, ok)) = &self.note {
                let t = fit(c, m.size(TypeRole::Small), t, TextStyle::Regular, width);
                c.text(g, status_y, m.size(TypeRole::Small), if *ok { th.ok } else { th.err }, &t, TextStyle::Regular);
            } else if matches!(self.step, Step::Browse | Step::Transfers) {
                let shown = if matches!(self.step, Step::Transfers) { self.selected_transfer() } else { None };
                let running = self.transfers.iter().filter(|t| !t.state.finished()).count();
                if let Some(t) = shown.or_else(|| self.transfers.iter().find(|t| !t.state.finished()).cloned()) {
                    let label = if matches!(self.step, Step::Transfers) { t.remote.rsplit('/').next().unwrap_or("").to_string() } else { format!("{running} transfer(s) running") };
                    progress_bar(c, &th, &m, Rect::new(g, status_y, width.min(m.em(40.0)), 0.0), &label, fraction(&t), &percent(&t), tone(&t));
                }
            }
        }
        let back = match self.step {
            Step::Connections => "Close",
            Step::Browse => "Disconnect",
            _ => "Back",
        };
        if self.dlg.is_none() {
            let bw = (c.measure(lab, back, TextStyle::Bold) + 2.0 * m.gap(Space::Xl)).min(width);
            widgets::button(c, &th, &m, Rect::new(g, back_y, bw, bh), back, A_BACK, false);
        }
        if let Some(d) = &self.dlg {
            d.run(cx.now_ms);
            d.draw(c, &th, &m, area);
        }
    }
}

mod tools;
pub use tools::tool_specs;

#[cfg(test)]
mod tests;
