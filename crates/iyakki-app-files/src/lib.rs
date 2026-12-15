//! FILES: the one Files app for every place files live (F-SDK-5900), first two slices. WHAT: a strip of places (the person's own files first, then each connector the person
//! switched on: a host computer, a server, object storage, a cloud drive), and under it the place that is chosen. The person's own files are the SDK's `FilesView` (the whole
//! Files tile: folders, preview, new folder, rename, delete with the core's question). Any other place shows its consent card first (what the app may reach, in plain words, and
//! Allow or Not now); once allowed it lists its folders and files with Up, and a folder opens on a tap. Nothing here reaches a machine, a network or a token: every place is a
//! [`iyakki_ui_sdk::places::PlaceConnector`] the host hands in (a vendor connector is one more implementation, parked), and the person's own files are a `FilesPort`.
//! Keys: `1` to `9` choose a place, Up and Down move in a place's list, Enter opens, Backspace or Esc goes up and then leaves. Chat tools: `files_places` (free) lists the places and
//! their state; `files_place_allow` (asks) says yes on a place's consent card.
//! NOT yet (the next slices of F-SDK-5900, in the row): copy and move between two places with a progress job, share, search, the host and remote and object-storage places as
//! connectors, and removing the three older apps. HOW to remove: delete this crate and its lines in the workspace `Cargo.toml` and `dist/scripts/crate-layers.txt`.

use std::rc::Rc;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{fit, Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::files::{join, parent, FilesPort};
use iyakki_ui_sdk::filesdrives::{DriveRow, DriveState, DrivesPort};
use iyakki_ui_sdk::filesview::FilesView;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::{Item, ListView, Select};
use iyakki_ui_sdk::openaddress::OpenAddressPort;
use iyakki_ui_sdk::places::{Place, PlaceConnector, PlaceState, Places, SharedFiles};
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets::{self, ButtonSpec};
use iyakki_ui_sdk::cards::{progress_bar, Tone};

use share::{Protocol, ShareServer, ShareSwitch};
use iyakki_ui_sdk::hostdoor::{DoorAction, DoorExists, DoorJobState, DoorJobView, DoorPlace, HostDoorPort, DOOR_PLACE_ID};
use download::{Download, LocalSink};
use transfer::{Ctx, Job, Plan};

/// The app id the dock, the launcher and the policy use.
pub const ID: &str = "files";
/// What the host door tools say when the window has no door.
const NO_DOOR: &str = "this window has no door to its computer";
/// The most places the strip carries (the rest are reached by the keys and the chat tool).
pub const MAX_PLACES: usize = 16;
/// How many rows the strip of places may take before the rest are left to the keys and the chat tool.
const STRIP_ROWS: usize = 4;

const A_PLACE: u32 = 10;
const A_ALLOW: u32 = 40;
const A_NOT_NOW: u32 = 41;
const A_UP: u32 = 42;
const A_COPY: u32 = 43;
const A_MOVE: u32 = 44;
const A_PASTE: u32 = 45;
const A_SHARE: u32 = 46;
const A_SEARCH: u32 = 47;
const A_YES: u32 = 48;
const A_NO: u32 = 49;
/// F-SDK-2465 / F-SDK-2466: the Drives list, the Share-on-the-network switch of the picked folder, and Eject of the picked drive.
const A_DRIVES: u32 = 51;
const A_NETSHARE: u32 = 52;
const A_EJECT: u32 = 53;
/// F-SDK-9910: the buttons of a vendor drive (Google Drive): remove the drive, switch its share links.
const A_REMOVE: u32 = 54;
const A_SHARELINKS: u32 = 55;
/// F-SDK-9910b: a service account drive's full-access button (one tap is the person's yes).
const A_FULLACCESS: u32 = 56;
/// F-SDK-9950a / b / d: Rename, Reconnect and Download.
const A_RENAME: u32 = 57;
const A_RECONNECT: u32 = 58;
const A_DOWNLOAD: u32 = 59;
const A_SEND: u32 = 64;
/// F-SDK-9900: the buttons of the queue of copies with This computer (they act on the chosen copy).
const A_QPAUSE: u32 = 60;
const A_QRESUME: u32 = 61;
const A_QRUN: u32 = 62;
const A_QCANCEL: u32 = 63;
/// The most copies shown in the queue panel (the newest).
const QUEUE_ROWS: usize = 4;
/// The most steps of a job done in one tick (the window keeps answering between ticks).
const STEPS_PER_TICK: usize = 8;
const A_LIST: u32 = 200;
const A_OWN: u32 = 2000;

pub struct FilesApp {
    places: Places,
    own: FilesView,
    /// The chosen place (index in [`Places::list`]; 0 is the person's own files).
    sel: usize,
    /// The folder open in a connector place.
    dir: String,
    list: ListView,
    /// What the last action did or why not, in a sentence.
    note: Option<(String, bool)>,
    /// The person's own files, as the transfer calls need them.
    shared: SharedFiles,
    /// What Copy or Move marked: (place id, path, is a move).
    clip: Option<(String, String, bool)>,
    /// The plan waiting for the person's Yes or No.
    question: Option<Plan>,
    job: Option<Job>,
    /// A search: the text typed so far, whether it is being typed, and the paths found (shown in the list).
    search: Option<Search>,
    /// F-SDK-2465: the removable drives (the host's port, over the core; none here when the host gives none), the list on screen, the drives seen at the last look
    /// (an open drive that is gone ends the shares inside it).
    drives: Option<Box<dyn DrivesPort>>,
    drives_mode: bool,
    drive_rows: Vec<DriveRow>,
    prev_open: Vec<(String, String)>,
    /// F-SDK-2466: the server of network shares (the core's), the switches made, and the card that waits for Yes or No.
    server: Option<Box<dyn ShareServer>>,
    shares: Vec<ShareSwitch>,
    pending: Option<Pending>,
    /// F-SDK-9910: the core's open-address call (the card before a provider's sign-in page is opened in the Browser) and the place whose sign-in waits.
    opener: Option<Box<dyn OpenAddressPort>>,
    signing: Option<String>,
    /// F-SDK-9900: the core's host door of the window's computer (`None`: this window has none), the queue as last seen and the chosen copy (by number).
    door: Option<Rc<dyn HostDoorPort>>,
    door_jobs: Vec<DoorJobView>,
    door_job: Option<u64>,
    /// F-SDK-9977: the look the host allows for a folder offered later, and how many beats have passed.
    door_watch: Option<Box<dyn Fn() -> Option<Rc<dyn HostDoorPort>>>>,
    door_beat: u32,
    /// F-SDK-5903: the place on screen answered "still working": the next beat asks again.
    place_busy: bool,
    /// F-SDK-9950a: the new name being typed for an entry of a place: (place id, path, the text so far).
    rename: Option<(String, String, String)>,
    /// F-SDK-9950b: where a big download goes (the host gives it; `None`: no Download button), and the download that runs.
    sink: Option<Box<dyn LocalSink>>,
    download: Option<Download>,
    /// F-SDK-5903a: the file a server place brings to the person's folder through the core's queue (place, transfer id, name, bytes done, bytes in all).
    fetch: Option<drive2::FetchRun>,
    /// F-SDK-5903a (D-BULKCOPY-1): the copy into a server place the core's queue runs.
    send: Option<send::SendRun>,
    /// F-SDK-5903a: what the last listing of the open folder of a place showed (place, folder, then name, is a folder, size): a far place is not asked again just to read a size.
    listed: (String, String, Vec<(String, bool, u64)>),
    /// F-SDK-9978a: what to say instead of "This folder is empty." (a service account with nothing shared: what to do).
    empty_note: Option<String>,
}

/// What a card of a place asks: a rename or a move inside the place (F-SDK-9950a).
enum PlaceChange {
    Rename { path: String, new_name: String },
    Move { path: String, to: String },
}

/// A card of this app other than a paste: an eject, or a share of a folder on the network. Nothing happens before the person's Yes.
enum Pending {
    Eject { call: String, text: String },
    /// `call` is the server's own question (F-SDK-9966), `None` when the app worded the card itself.
    NetShare { sw: ShareSwitch, text: String, call: Option<String> },
    /// F-SDK-9910: the open-address card of a provider's sign-in page (`card` is the core's id of it, `place` the drive that waits).
    OpenSignIn { card: String, place: String, text: String },
    /// F-SDK-9910: the card before a share link of a vendor drive is made (the drive's own question).
    ShareLink { place: String, call: String, text: String },
    /// F-SDK-9900: the card of a copy with This computer (the core's own words); nothing is queued before Yes.
    DoorCopy { call: String, text: String },
    /// F-SDK-9950a: the card before a rename or a move inside a place; nothing changes before Yes.
    PlaceChange { place: String, change: PlaceChange, text: String },
    /// F-SDK-9950d: the card before a drive is reconnected (the access is taken back, then the sign-in card comes again).
    Reconnect { place: String, text: String },
    /// F-SDK-9950b: the card before a download starts.
    Download { place: String, path: String, size: u64, held: u64, text: String },
    /// F-SDK-5903a (D-BULKCOPY-1): the one warning card before a copy of files into a server place.
    Send { place: String, dir: String, files: Vec<iyakki_ui_sdk::places::SendFile>, text: String },
}

impl Pending {
    fn text(&self) -> &str {
        match self {
            Pending::Eject { text, .. } | Pending::NetShare { text, .. } | Pending::OpenSignIn { text, .. } | Pending::ShareLink { text, .. } | Pending::DoorCopy { text, .. } | Pending::PlaceChange { text, .. } | Pending::Reconnect { text, .. } | Pending::Download { text, .. } | Pending::Send { text, .. } => text,
        }
    }
}

struct Search {
    typing: bool,
    text: String,
    found: bool,
}

/// How many beats pass between two looks for a folder offered later.
const DOOR_LOOK_EVERY: u32 = 8;

impl FilesApp {
    /// The app over the person's own files and the connectors that are switched on.
    pub fn new(own: Box<dyn FilesPort>, connectors: Vec<Box<dyn PlaceConnector>>) -> FilesApp {
        let shared = SharedFiles::new(own);
        let mut places = Places::new(Box::new(shared.clone()));
        let mut note = None;
        for c in connectors.into_iter().take(MAX_PLACES - 1) {
            if !places.add(c) {
                note = Some(("A place with the same name was left out.".to_string(), false));
            }
        }
        let mut list = ListView::new(A_LIST, Select::Single);
        list.pick.searchable = false;
        FilesApp { places, own: FilesView::new(Box::new(shared.clone()), A_OWN), sel: 0, dir: String::new(), list, note, shared, clip: None, question: None, job: None, search: None, drives: None, drives_mode: false, drive_rows: Vec::new(), prev_open: Vec::new(), server: None, shares: Vec::new(), pending: None, opener: None, signing: None, door: None, door_jobs: Vec::new(), door_job: None, door_watch: None, door_beat: 0, place_busy: false, rename: None, sink: None, download: None, fetch: None, send: None, listed: Default::default(), empty_note: None }
    }

    /// The app before the core answers (the launcher's first frame): My files with nothing behind them.
    pub fn empty() -> FilesApp {
        FilesApp::new(Box::new(iyakki_ui_sdk::files::MemFiles::unavailable()), Vec::new())
    }

    /// The names of the places, in the order of the strip.
    pub fn place_names(&self) -> Vec<String> {
        self.places.list().into_iter().map(|p| p.name).collect()
    }

    /// The chosen place.
    pub fn chosen(&self) -> Place {
        self.places.list().into_iter().nth(self.sel).expect("the own files are always there")
    }

    /// The folder open in the chosen place (`""` is its top; always `""` for the person's own files, which keep their own folder).
    pub fn folder(&self) -> &str {
        &self.dir
    }

    pub fn note(&self) -> Option<&(String, bool)> {
        self.note.as_ref()
    }

    /// The names the list of the chosen connector place shows.
    pub fn names(&self) -> Vec<String> {
        self.list.items().iter().map(|i| i.label.clone()).collect()
    }

    pub fn own_view(&self) -> &FilesView {
        &self.own
    }


    /// F-SDK-2465: the host gives the app the removable drives of the signed-in person (over the core; the app never touches a device).
    pub fn with_drives(mut self, d: Box<dyn DrivesPort>) -> FilesApp {
        self.drives = Some(d);
        self
    }

    /// F-SDK-2466: the host gives the app the server of network shares (the core's SFTP and DLNA servers; the app opens no port).
    pub fn with_shares(mut self, s: Box<dyn ShareServer>) -> FilesApp {
        self.server = Some(s);
        self
    }

    /// F-SDK-9900: the host gives the app the core's host door: "This computer" joins the strip, copies with it ask first and wait in the core's queue (Pause, Resume, Cancel, Run now).
    pub fn with_host_door(mut self, d: Rc<dyn HostDoorPort>) -> FilesApp {
        if self.places.add(Box::new(DoorPlace::new(d.clone()))) {
            self.door_jobs = d.jobs().unwrap_or_default();
            self.door = Some(d);
        }
        self
    }

    /// F-SDK-9977: the host gives the app a look it may take now and then (every few beats, only while no door is attached): when a folder of the window's computer is offered while Files is already
    /// open, "This computer" joins the strip at once and the app says so, without reopening Files. Nothing is asked once the place is there.
    pub fn with_host_door_watch(mut self, watch: Box<dyn Fn() -> Option<Rc<dyn HostDoorPort>>>) -> FilesApp {
        self.door_watch = Some(watch);
        self
    }

    /// A tick: look for an offered folder (every `DOOR_LOOK_EVERY` beats) when no door is attached yet.
    fn look_for_door(&mut self) {
        if self.door.is_some() {
            return;
        }
        let Some(watch) = self.door_watch.as_ref() else { return };
        let beat = self.door_beat;
        self.door_beat = self.door_beat.wrapping_add(1);
        if beat % DOOR_LOOK_EVERY != 0 {
            return;
        }
        if let Some(d) = watch() {
            if self.places.add(Box::new(DoorPlace::new(d.clone()))) {
                self.door_jobs = d.jobs().unwrap_or_default();
                self.door = Some(d);
                self.say("This computer offers a folder: it is in the list of places.", true);
            }
        }
    }

    /// F-SDK-9571: the host gives the app the core's app-data rows: "Apps' files" joins the strip with the four views (Documents, Pictures, Videos, Audio) gathered across the apps, by each app's own path.
    /// It only reads what the core serves; the chat tools `app_data_view` and `app_data_usage` are the same rows in words.
    pub fn with_app_data(mut self, port: Box<dyn iyakki_ui_sdk::appdata::AppDataPort>) -> FilesApp {
        self.places.add(Box::new(iyakki_ui_sdk::appdata::AppDataPlace::new(port)));
        self
    }

    /// F-SDK-9910: the host gives the app the core's open-address call, so a drive's sign-in page is opened in the Browser only after a card and the person's yes.
    pub fn with_open_address(mut self, o: Box<dyn OpenAddressPort>) -> FilesApp {
        self.opener = Some(o);
        self
    }

    /// The text of the card that waits for Yes or No (an eject or a share), if one does.
    pub fn pending_text(&self) -> Option<String> {
        self.pending.as_ref().map(|p| p.text().to_string())
    }

    /// The names the Drives list shows (empty when it is not the list on screen).
    pub fn drive_names(&self) -> Vec<String> {
        if self.drives_mode { self.names() } else { Vec::new() }
    }

    /// The share switches made so far (on or stopped).
    pub fn shares(&self) -> &[ShareSwitch] {
        &self.shares
    }

    /// The people connected to the share of `path` (none while it is off).
    pub fn connected(&self, path: &str) -> Vec<String> {
        match (&self.server, self.shares.iter().find(|s| s.path == path)) {
            (Some(srv), Some(sw)) => sw.connected(srv.as_ref()),
            _ => Vec::new(),
        }
    }

    /// Show the drives (the button Drives): the list with size and whether each is open. Enter on an open drive goes into its folder; Eject asks a card.
    pub fn open_drives(&mut self) {
        if self.drives.is_none() {
            self.say("This computer shows no drives here.", false);
            return;
        }
        if self.sel != 0 {
            self.choose(0);
        }
        self.search = None;
        self.drives_mode = true;
        self.refresh_drives();
    }

    fn leave_drives(&mut self) {
        self.drives_mode = false;
        self.list.set_items(Vec::new());
    }

    /// Look at the drives again: the list follows, and an open drive that is gone ends the shares inside its folder (and says so).
    fn refresh_drives(&mut self) {
        let Some(port) = self.drives.as_mut() else { return };
        let rows = match port.drives() {
            Ok(r) => r,
            Err(e) => {
                self.say(e.sentence(), false);
                return;
            }
        };
        let was = std::mem::take(&mut self.prev_open);
        for (name, folder) in &was {
            let still = rows.iter().any(|r| &r.name == name && matches!(&r.state, DriveState::Open { folder: f } if f == folder));
            if !still {
                self.unplugged(folder);
            }
        }
        self.prev_open = rows.iter().filter_map(|r| if let DriveState::Open { folder } = &r.state { Some((r.name.clone(), folder.clone())) } else { None }).collect();
        if self.drives_mode {
            let items: Vec<Item> = rows
                .iter()
                .map(|r| {
                    let state = if matches!(r.state, DriveState::Open { .. }) { if r.read_only { "open, read only" } else { "open" } } else { "not open" };
                    Item::new(&format!("drive:{}", r.name), &format!("{} ({}) · {state}", r.label, iyakki_ui_sdk::filesview::size_text(r.size_bytes)))
                })
                .collect();
            self.list.set_items(items);
        }
        self.drive_rows = rows;
    }

    /// The folder of a drive that was open is gone: stop every share inside it, one sentence each.
    fn unplugged(&mut self, folder: &str) {
        let inside: Vec<usize> = (0..self.shares.len()).filter(|&i| self.shares[i].on && (self.shares[i].path == folder || self.shares[i].path.starts_with(&format!("{folder}/")))).collect();
        for i in inside {
            let path = self.shares[i].path.clone();
            self.stop_index(i);
            self.say(format!("The share of {path} stopped because its drive was unplugged."), false);
        }
    }

    /// Stop one share. The server stops them all, so the others that are on are started again.
    fn stop_index(&mut self, i: usize) {
        let Some(srv) = self.server.as_mut() else { return };
        // F-SDK-9966: a server that stops one share at a time (the core) leaves the others alone
        if srv.stop_one(&self.shares[i].path) {
            self.shares[i].on = false;
            self.shares[i].address = None;
            return;
        }
        srv.stop();
        self.shares[i].on = false;
        self.shares[i].address = None;
        for (j, sw) in self.shares.iter_mut().enumerate() {
            if j != i && sw.on && srv.start(sw.protocol, &sw.path, sw.effective_read_only()).is_err() {
                sw.on = false;
                sw.address = None;
            }
        }
    }

    /// Open the drive `name` of the list: an open one goes into its folder in My files; one that is not open says so.
    fn open_drive(&mut self, name: &str) {
        let Some(r) = self.drive_rows.iter().find(|r| r.name == name).cloned() else { return };
        match r.state {
            DriveState::Open { folder } => {
                self.leave_drives();
                self.own.go_to(&folder);
                self.say(format!("{} is open: its files are in {folder}.", r.label), true);
            }
            DriveState::NotOpen => self.say(format!("{} is not open: open it in Disks first.", r.label), false),
        }
    }

    /// Ask to eject the drive `name`; the card says what will happen and nothing is ejected before Yes.
    pub fn begin_eject(&mut self, name: &str) -> Result<(), String> {
        if self.pending.is_some() || self.question.is_some() {
            return Err("answer the question that is waiting first".into());
        }
        let port = self.drives.as_mut().ok_or("this computer shows no drives here")?;
        let a = port.eject(name).map_err(|e| e.sentence())?;
        self.pending = Some(Pending::Eject { call: a.call, text: a.summary });
        self.note = None;
        Ok(())
    }

    /// The Eject button: the drive on the cursor row of the Drives list.
    fn eject_picked(&mut self) {
        let name = self.list.cursor_id().and_then(|id| id.strip_prefix("drive:").map(str::to_string));
        match name {
            Some(n) if self.drives_mode => {
                if let Err(e) = self.begin_eject(&n) {
                    self.say(e, false);
                }
            }
            _ => self.say("Open the Drives list and pick a drive first.", false),
        }
    }

    /// Ask to share the folder `path` of the person's files on the network. The card names the protocol, the folder, the address and whether others can change files; nothing starts before Yes.
    pub fn share_network(&mut self, path: &str, protocol: Protocol, read_only: bool) -> Result<(), String> {
        if self.pending.is_some() || self.question.is_some() {
            return Err("answer the question that is waiting first".into());
        }
        let srv = self.server.as_mut().ok_or("this computer cannot share folders from here")?;
        let mut sw = ShareSwitch::new("own", path, protocol);
        sw.read_only = read_only;
        // the app's own checks first (a plain path, plain FTP only read only on the local network), then the server's card when it asks its own (F-SDK-9966)
        let mut text = share::ask_text(&sw, srv.as_ref())?;
        let call = match srv.ask(protocol, path, sw.effective_read_only())? {
            Some((call, card)) => {
                text = card;
                Some(call)
            }
            None => None,
        };
        self.pending = Some(Pending::NetShare { sw, text, call });
        self.note = None;
        Ok(())
    }

    /// The Share on network button: the folder the person picked in My files, over SFTP.
    fn net_share_picked(&mut self) {
        match self.own.selected_path() {
            Some(p) => {
                if let Err(e) = self.share_network(&p, Protocol::Sftp, false) {
                    self.say(e, false);
                }
            }
            None => self.say("Pick a folder first.", false),
        }
    }

    /// Stop the share of `path`; the server stops and the address is forgotten.
    pub fn stop_share(&mut self, path: &str) -> Result<(), String> {
        let i = self.shares.iter().position(|s| s.path == path && s.on).ok_or_else(|| format!("{path} is not shared"))?;
        self.stop_index(i);
        self.say(format!("Sharing of {path} stopped."), true);
        Ok(())
    }

    /// The person's answer to the card of an eject or a share.
    fn answer_pending(&mut self, yes: bool) {
        let Some(p) = self.pending.take() else { return };
        match p {
            Pending::DoorCopy { call, .. } => self.answer_door_copy(&call, yes),
            Pending::PlaceChange { place, change, .. } => self.answer_place_change(&place, &change, yes),
            Pending::Reconnect { place, .. } => self.answer_reconnect(&place, yes),
            Pending::Download { place, path, size, held, .. } => self.answer_download(&place, &path, size, held, yes),
            Pending::Send { place, dir, files, .. } => self.answer_send(&place, &dir, &files, yes),
            Pending::OpenSignIn { card, place, .. } => self.answer_sign_in(&card, &place, yes),
            Pending::ShareLink { place, call, .. } => match self.places.share_answer(&place, &call, yes) {
                Ok(Some(link)) => self.say(format!("Link: {link}"), true),
                Ok(None) => self.say("Nothing was shared: you said no.", true),
                Err(e) => self.say(e.sentence(), false),
            },
            Pending::Eject { call, .. } => {
                let r = self.drives.as_mut().map(|d| d.decide(&call, yes));
                match r {
                    Some(Ok(t)) => self.say(t, true),
                    Some(Err(e)) => self.say(e.sentence(), false),
                    None => {}
                }
                self.refresh_drives();
            }
            Pending::NetShare { mut sw, call, .. } => {
                if !yes {
                    if let (Some(call), Some(srv)) = (&call, self.server.as_mut()) {
                        let _ = srv.answer(call, false);
                    }
                    self.say("Not shared: you said no.", true);
                    return;
                }
                let Some(srv) = self.server.as_mut() else { return };
                // the server's own question: its answer starts exactly that share
                if let Some(call) = call {
                    match srv.answer(&call, true) {
                        Ok(Some(addr)) => {
                            sw.on = true;
                            sw.address = Some(addr.clone());
                            self.say(format!("Sharing {} over {} at {addr}. Stop ends it.", sw.path, sw.protocol.name()), true);
                            self.shares.retain(|x| !(x.path == sw.path && x.protocol == sw.protocol));
                            self.shares.push(sw);
                        }
                        Ok(None) => self.say("Not shared.", false),
                        Err(e) => self.say(e, false),
                    }
                    return;
                }
                match share::turn_on(&mut sw, srv.as_mut(), true) {
                    Ok(()) => {
                        let addr = sw.address.clone().unwrap_or_default();
                        self.say(format!("Sharing {} over {} at {addr}. Stop ends it.", sw.path, sw.protocol.name()), true);
                        self.shares.retain(|x| !(x.path == sw.path && x.protocol == sw.protocol));
                        self.shares.push(sw);
                        self.refresh_drives();
                    }
                    Err(e) => self.say(e, false),
                }
            }
        }
    }

    fn say(&mut self, t: impl Into<String>, ok: bool) {
        self.note = Some((t.into(), ok));
    }

    /// The plan that waits for the person's Yes or No.
    pub fn question(&self) -> Option<&Plan> {
        self.question.as_ref()
    }

    /// A copy or move is running.
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// The place and folder the person is looking at.
    fn here(&self) -> (String, String) {
        if self.sel == 0 {
            ("own".to_string(), self.own.dir.clone())
        } else {
            (self.chosen().id, self.dir.clone())
        }
    }

    /// The place and path of the entry the person picked (the selected row of My files, the cursor row of a connector list or of the search results).
    fn selection(&self) -> Option<(String, String)> {
        if self.drives_mode {
            return None;
        }
        if self.sel == 0 && !self.found() {
            return self.own.selected_path().map(|p| ("own".to_string(), p));
        }
        let id = self.list.cursor_id()?;
        let place = if self.sel == 0 { "own".to_string() } else { self.chosen().id };
        let path = if let Some(p) = id.strip_prefix("s:") {
            p.to_string()
        } else {
            join(&self.dir, id.split_once(':')?.1)
        };
        Some((place, path))
    }

    fn found(&self) -> bool {
        self.drives_mode || self.search.as_ref().is_some_and(|s| s.found)
    }

    /// Mark the picked entry for a copy or a move.
    fn mark(&mut self, mv: bool) {
        match self.selection() {
            Some((place, path)) => {
                let name = path.rsplit('/').next().unwrap_or(&path).to_string();
                self.say(format!("{} marked for {}. Open the place and folder it should go to, then press Paste here.", name, if mv { "a move" } else { "a copy" }), true);
                self.clip = Some((place, path, mv));
            }
            None => self.say("Pick a file or folder first.", false),
        }
    }

    /// Plan the paste of the mark into the folder the person is looking at; the plan becomes the question.
    fn paste(&mut self) {
        let Some((from, path, mv)) = self.clip.clone() else { return };
        let (to, dir) = self.here();
        if from == DOOR_PLACE_ID || to == DOOR_PLACE_ID {
            return self.paste_door(&from, &path, &to, &dir, mv);
        }
        // F-SDK-9950a: a move inside one place that moves in one call is one change at the provider, never a copy and a delete
        if mv && from == to && from != transfer::OWN && self.places.renames(&from) {
            return self.paste_in_place(&from, &path, &dir);
        }
        let planned = plan_in(&mut self.places, &mut self.shared, &from, &path, &to, &dir, mv);
        match planned {
            Ok(p) => {
                self.question = Some(p);
                self.note = None;
            }
            Err(e) => self.say(e, false),
        }
    }

    /// F-SDK-9900: a paste that has This computer on one side: the core's card first; the copy is queued only after Yes. A move and a copy inside the one place are not offered.
    fn paste_door(&mut self, from: &str, path: &str, to: &str, dir: &str, mv: bool) {
        let Some(door) = self.door.clone() else { return };
        if mv {
            return self.say("Move is not offered with This computer: copy it, then delete the original yourself.", false);
        }
        if from == to {
            return self.say("Copy to another place: open My files first, then press Paste here.", false);
        }
        if (from != DOOR_PLACE_ID && from != transfer::OWN) || (to != DOOR_PLACE_ID && to != transfer::OWN) {
            return self.say("This computer exchanges files with My files only.", false);
        }
        match door.copy_ask(from == DOOR_PLACE_ID, &[path.to_string()], dir, DoorExists::Fail) {
            Ok((call, text)) => {
                self.pending = Some(Pending::DoorCopy { call, text });
                self.note = None;
            }
            Err(e) => self.say(e, false),
        }
    }

    fn answer_door_copy(&mut self, call: &str, yes: bool) {
        let Some(door) = self.door.clone() else { return };
        match door.copy_answer(call, yes) {
            Ok(w) => {
                self.say(w, true);
                self.refresh_door_jobs();
            }
            Err(e) => self.say(e, false),
        }
    }

    fn refresh_door_jobs(&mut self) {
        if let Some(d) = self.door.clone() {
            self.door_jobs = d.jobs().unwrap_or_default();
            self.keep_door_job();
        }
    }

    fn keep_door_job(&mut self) {
        if self.door_job.is_none_or(|id| !self.door_jobs.iter().any(|j| j.id == id)) {
            self.door_job = self.door_jobs.iter().find(|j| !j.state.finished()).or(self.door_jobs.last()).map(|j| j.id);
        }
    }

    /// The copy the buttons and keys act on.
    fn chosen_door_job(&self) -> Option<&DoorJobView> {
        self.door_job.and_then(|id| self.door_jobs.iter().find(|j| j.id == id))
    }

    /// Pause, Resume, Cancel or Run now on the chosen copy (the person pressed it, which is the yes; the core audits each).
    fn door_control(&mut self, action: DoorAction) {
        let (Some(door), Some(id)) = (self.door.clone(), self.door_job) else { return };
        match door.control(id, action) {
            Ok(w) => self.say(w, true),
            Err(e) => self.say(e, false),
        }
        self.refresh_door_jobs();
    }

    /// Tab: the next copy of the queue.
    fn door_next(&mut self) {
        if self.door_jobs.is_empty() {
            return;
        }
        let i = self.door_job.and_then(|id| self.door_jobs.iter().position(|j| j.id == id)).map(|i| (i + 1) % self.door_jobs.len()).unwrap_or(0);
        self.door_job = Some(self.door_jobs[i].id);
    }

    /// A tick: the core does the next small step of every running copy; the end of one is said in words and the lists read again. A door with nothing to do is not asked.
    fn step_door(&mut self) {
        let Some(door) = self.door.clone() else { return };
        if !self.door_jobs.iter().any(|j| !j.state.finished()) {
            return;
        }
        let before: Vec<(u64, DoorJobState)> = self.door_jobs.iter().map(|j| (j.id, j.state)).collect();
        match door.step() {
            Ok(now) => {
                let mut ended = None;
                for j in &now {
                    if j.state.finished() && before.iter().any(|(id, st)| *id == j.id && !st.finished()) {
                        ended = Some((j.words.clone(), j.state == DoorJobState::Done));
                    }
                }
                self.door_jobs = now;
                self.keep_door_job();
                if let Some((w, ok)) = ended {
                    self.say(w, ok);
                    self.own.reload();
                    self.refill();
                }
            }
            Err(e) => self.say(e, false),
        }
    }

    /// The queue panel: the newest copies, the chosen one marked, and the buttons that fit its state.
    fn draw_door_queue(&self, c: &mut dyn Canvas, cx: &UiCx, top: f32, g: f32, width: f32) -> f32 {
        let th = cx.colors();
        let m = cx.metrics();
        let gap = m.gap(Space::Md);
        let cap = m.size(TypeRole::Caption);
        let mut top = top;
        let head = fit(c, cap, "Copies with this computer. Keys here: Tab next, p pause, r resume, n run now, x cancel.", TextStyle::Bold, width);
        c.text(g, top, cap, th.muted, &head, TextStyle::Bold);
        top += m.leading(cap);
        let skip = self.door_jobs.len().saturating_sub(QUEUE_ROWS);
        for j in self.door_jobs.iter().skip(skip) {
            let mark = if Some(j.id) == self.door_job { "> " } else { "  " };
            let line = fit(c, cap, &format!("{mark}Copy {} {}: {} ({} of {})", j.id, j.state.word(), j.words, j.done_files, j.files), TextStyle::Regular, width);
            c.text(g, top, cap, if matches!(j.state, DoorJobState::Failed) { th.err } else { th.text }, &line, TextStyle::Regular);
            top += m.leading(cap);
        }
        if let Some(j) = self.chosen_door_job() {
            let mut specs = Vec::new();
            match j.state {
                DoorJobState::Queued => {
                    specs.push(ButtonSpec::new("Run now", A_QRUN, false));
                    specs.push(ButtonSpec::new("Pause", A_QPAUSE, false));
                }
                DoorJobState::Running => specs.push(ButtonSpec::new("Pause", A_QPAUSE, false)),
                DoorJobState::Paused => {
                    specs.push(ButtonSpec::new("Resume", A_QRESUME, false));
                    specs.push(ButtonSpec::new("Run now", A_QRUN, false));
                }
                _ => {}
            }
            if !j.state.finished() {
                specs.push(ButtonSpec::new("Cancel", A_QCANCEL, false));
                top = widgets::button_flow(c, th, &m, Rect::new(g, top + gap / 2.0, width, m.control_h()), &specs).bottom + gap;
            }
        }
        top + gap / 2.0
    }

    fn answer(&mut self, yes: bool) {
        let Some(plan) = self.question.take() else { return };
        if yes {
            self.job = Some(Job::new(plan));
        } else {
            self.say("Nothing was copied: you said no.", true);
        }
    }

    /// A few steps of the running job; at its end the sentence, and the lists read again.
    fn run_job(&mut self) {
        let Some(mut job) = self.job.take() else { return };
        for _ in 0..STEPS_PER_TICK {
            if job.finished() {
                break;
            }
            job.step(&mut Ctx { places: &mut self.places, own: &mut self.shared });
        }
        if job.finished() {
            let ok = job.error().is_none();
            self.say(job.summary(), ok);
            if ok && job.plan().mv {
                self.clip = None;
            }
            self.own.reload();
            self.refill();
        } else {
            self.job = Some(job);
        }
    }

    fn share_picked(&mut self) {
        let Some((place, path)) = self.selection() else {
            self.say("Pick a file or folder first.", false);
            return;
        };
        // F-SDK-9910: a drive with its own question (Google Drive: anyone with the link can read) puts it on a card first; the link is made only on Yes
        if place != transfer::OWN {
            match self.places.share_ask(&place, &path) {
                Ok(Some((call, text))) => {
                    self.pending = Some(Pending::ShareLink { place, call, text });
                    self.note = None;
                    return;
                }
                Ok(None) => {}
                Err(e) => return self.say(e.sentence(), false),
            }
        }
        match transfer::share(&mut Ctx { places: &mut self.places, own: &mut self.shared }, &place, &path) {
            Ok(link) => self.say(format!("Link for {path}: {link}"), true),
            Err(e) => self.say(e, false),
        }
    }

    fn begin_search(&mut self) {
        self.search = Some(Search { typing: true, text: String::new(), found: false });
        self.note = None;
    }

    fn run_search(&mut self) {
        let Some(sr) = self.search.as_mut() else { return };
        let q = sr.text.clone();
        sr.typing = false;
        let (place, dir) = self.here();
        let f = transfer::search(&mut Ctx { places: &mut self.places, own: &mut self.shared }, &place, &dir, &q);
        let mut items: Vec<Item> = f.hits.iter().map(|h| Item::new(&format!("s:{h}"), h)).collect();
        if f.capped {
            items.push(Item::new("note:more", "(more matches than are shown)"));
        }
        if let Some(e) = &f.error {
            self.say(e.clone(), false);
        } else if items.is_empty() {
            self.say(format!("Nothing here has \"{q}\" in its name."), true);
        }
        if let Some(sr) = self.search.as_mut() {
            sr.found = !items.is_empty();
        }
        self.list.set_items(items);
    }

    fn end_search(&mut self) {
        self.search = None;
        self.refill();
    }

    fn choose(&mut self, i: usize) {
        if i >= self.places.list().len() {
            return;
        }
        // KI-9961: a press on a place while the drives list is on screen leaves it (My files was already chosen, so the press did nothing)
        if self.drives_mode {
            self.leave_drives();
        } else if i == self.sel {
            return;
        }
        self.sel = i;
        self.dir.clear();
        self.note = None;
        self.search = None;
        self.refill();
        if self.chosen().id == DOOR_PLACE_ID {
            self.refresh_door_jobs();
        }
    }

    /// Fill the list from the chosen connector place (nothing for the own files or a place that is not allowed).
    fn refill(&mut self) {
        if self.found() {
            return;
        }
        self.list.set_items(Vec::new());
        self.empty_note = None;
        self.place_busy = false;
        if self.sel == 0 {
            return;
        }
        let id = self.chosen().id;
        match self.places.open(&id, &self.dir) {
            Ok(l) => {
                self.listed = (id.clone(), self.dir.clone(), l.entries.iter().map(|e| (e.name.clone(), e.is_dir, e.size)).collect());
                if l.entries.is_empty() {
                    self.empty_note = self.places.empty_note(&id, &self.dir);
                }
                let mut items: Vec<Item> = Vec::new();
                for e in &l.entries {
                    let label = if e.is_dir { format!("{}/", e.name) } else { format!("{} ({})", e.name, iyakki_ui_sdk::filesview::size_text(e.size)) };
                    items.push(Item::new(&format!("{}:{}", if e.is_dir { "d" } else { "f" }, e.name), &label));
                }
                if l.truncated {
                    items.push(Item::new("note:more", "(more entries than are shown)"));
                }
                self.list.set_items(items);
            }
            Err(iyakki_ui_sdk::places::PlaceError::NotAllowed) => {}
            // F-SDK-5903: a far place is working on it: the folder says so (never "empty") and the beats ask again
            Err(iyakki_ui_sdk::places::PlaceError::Busy(w)) => {
                self.empty_note = Some(w.clone());
                self.say(w, true);
                self.place_busy = true;
            }
            Err(e) => self.say(e.sentence(), false),
        }
    }

    fn allow(&mut self) {
        let id = self.chosen().id;
        if self.sel == 0 {
            return;
        }
        match self.places.grant(&id) {
            Ok(()) => {
                self.say("Allowed. You can sign out of this place at any time.", true);
                self.dir.clear();
                self.refill();
                // F-SDK-9910: a vendor drive signs in on the provider's own page: the core's card first, the page only after the person's yes
                if let Some(address) = self.places.sign_in_address(&id) {
                    self.begin_sign_in(&id, &address);
                }
            }
            Err(e) => self.say(e.sentence(), false),
        }
    }

    /// Ask the core to open the provider's sign-in page: its card is shown here and nothing is opened before Yes.
    fn begin_sign_in(&mut self, id: &str, address: &str) {
        let Some(o) = self.opener.as_mut() else {
            self.places.sign_in_cancel(id);
            self.say("This computer cannot open the sign-in page from here.", false);
            return;
        };
        match o.ask(ID, address) {
            Ok(card) => {
                self.pending = Some(Pending::OpenSignIn { card: card.id, place: id.to_string(), text: card.words });
                self.note = None;
            }
            Err(e) => {
                self.places.sign_in_cancel(id);
                self.say(e, false);
            }
        }
    }

    fn answer_sign_in(&mut self, card: &str, place: &str, yes: bool) {
        let Some(o) = self.opener.as_mut() else { return };
        match o.answer(card, yes) {
            Ok(Some(address)) if yes => match o.open(&address) {
                Ok(()) => {
                    self.signing = Some(place.to_string());
                    self.say("The sign-in page is open in the Browser. Sign in there and allow IYAKKI; this place fills when you are done.", true);
                }
                Err(e) => {
                    self.places.sign_in_cancel(place);
                    self.say(e, false);
                }
            },
            Ok(_) => {
                self.places.sign_in_cancel(place);
                self.say("Not connected: you said no.", true);
            }
            Err(e) => {
                self.places.sign_in_cancel(place);
                self.say(e, false);
            }
        }
    }

    /// A tick while a sign-in waits: when the provider's page is done the place opens (or the reason is said).
    fn poll_sign_in(&mut self) {
        let Some(id) = self.signing.clone() else { return };
        match self.places.poll_sign_in(&id) {
            None => {}
            Some(Ok(account)) => {
                self.signing = None;
                self.say(format!("Connected as {account}."), true);
                self.refill();
            }
            Some(Err(w)) => {
                self.signing = None;
                self.say(w, false);
            }
        }
    }

    /// The Remove this drive button: the grant is revoked at the provider and the saved sign-in deleted. The person pressed it, which is the yes.
    fn remove_drive(&mut self) {
        let id = self.chosen().id;
        match self.places.remove(&id) {
            Some(Ok(w)) => {
                self.signing = None;
                self.say(w, true);
                self.dir.clear();
                self.refill();
            }
            Some(Err(e)) => self.say(e.sentence(), false),
            None => self.say("This place has nothing to remove.", false),
        }
    }

    /// Turn the share-link switch of the chosen drive on or off.
    fn switch_share_links(&mut self) {
        let id = self.chosen().id;
        let on = !self.places.details(&id).iter().any(|l| l.contains("Share links are on"));
        match self.places.switch(&id, "share", on) {
            Ok(w) => self.say(w, true),
            Err(e) => self.say(e.sentence(), false),
        }
    }

    /// F-SDK-9910b: turn the full-access switch of the chosen service account drive (the button press is the person's yes). Without it the drive is read only.
    fn switch_full_access(&mut self) {
        let id = self.chosen().id;
        let on = !self.places.details(&id).iter().any(|l| l.contains("Full access is on"));
        match self.places.switch(&id, "fullaccess", on) {
            Ok(w) => self.say(w, true),
            Err(e) => self.say(e.sentence(), false),
        }
    }

    fn up(&mut self) -> bool {
        if self.sel == 0 || self.dir.is_empty() {
            return false;
        }
        self.dir = parent(&self.dir);
        self.refill();
        true
    }

    fn activate(&mut self, id: &str) {
        if let Some(name) = id.strip_prefix("drive:") {
            self.open_drive(name);
            return;
        }
        if let Some(path) = id.strip_prefix("s:") {
            // a search hit: go to the folder it is in and leave the search
            let up = parent(path);
            if self.sel == 0 {
                self.search = None;
                self.refill();
                self.say(format!("{path} is in {}.", if up.is_empty() { "the top".to_string() } else { up }), true);
                return;
            }
            self.search = None;
            self.dir = up;
            self.refill();
            let leaf = path.rsplit('/').next().unwrap_or(path);
            if !self.list.cursor_to(&format!("f:{leaf}")) {
                self.list.cursor_to(&format!("d:{leaf}"));
            }
        } else if let Some(name) = id.strip_prefix("d:") {
            self.dir = join(&self.dir, name);
            self.refill();
        } else if let Some(name) = id.strip_prefix("f:") {
            self.say(format!("{name} is picked: press Copy, Move or Share."), true);
        }
    }

    fn state_line(p: &Place) -> String {
        match &p.state {
            PlaceState::Ready => String::new(),
            PlaceState::NeedsConsent(_) => "not allowed yet".into(),
            PlaceState::SignedOut => "signed out".into(),
            PlaceState::Offline(why) => format!("not reachable: {why}"),
        }
    }
}

impl UiApp for FilesApp {
    /// F-SDK-740 (lane LD): a finger drags the lists of this app (the shell gives it the finger's drags instead of wheel steps).
    fn wants_touch(&self) -> bool {
        true
    }
    /// F-SDK-9963a: the place and the TOP folder name shown (`state:place=ID;dir=NAME`), for the core's resume ticket. Never a path: only one folder name (D-TRIAGE-3);
    /// a name the text cannot carry is left out, and so is the typed search.
    fn resume_item(&self) -> Option<String> {
        let carries = |t: &str| !t.is_empty() && !t.contains([';', '=', '/', '\\']) && t != ".." && t != "." && !t.chars().any(char::is_control);
        let id = self.chosen().id;
        if !carries(&id) {
            return None;
        }
        let dir = if self.sel == 0 { self.own.dir.as_str() } else { self.dir.as_str() };
        let top = dir.split('/').next().unwrap_or("");
        let mut out = format!("state:place={id}");
        if carries(top) {
            out.push_str(&format!(";dir={top}"));
        }
        Some(out)
    }

    /// F-SDK-9963a: take the place and the top folder back. It only moves the view: nothing is allowed, signed in or changed. Another app's request, damaged text or a place
    /// that is not there changes nothing; a folder name that is a path leaves the place chosen at its top.
    fn open_item(&mut self, item: &str) {
        // F-SDK-9581: another app (Disks, after Mount and open) asks for a folder of the person's own files: only a relative path inside them, never a dotted or a drive-letter one
        if let Some(rel) = item.strip_prefix("folder:") {
            let rel = rel.trim_matches('/');
            let odd = rel.is_empty() || item.strip_prefix("folder:").is_some_and(|r| r.starts_with('/')) || rel.contains(['\\', ':', '\0']) || rel.split('/').any(|c| c.is_empty() || c == "." || c == "..");
            if odd {
                return;
            }
            self.choose(0);
            self.own.tick();
            self.own.go_to(rel);
            return;
        }
        let Some(rest) = item.strip_prefix("state:") else { return };
        let (mut place, mut dir) = (None, None);
        for part in rest.split(';') {
            match part.split_once('=') {
                Some(("place", v)) => place = Some(v.to_string()),
                Some(("dir", v)) => dir = Some(v.to_string()),
                _ => return,
            }
        }
        let Some(place) = place else { return };
        let Some(i) = self.places.list().iter().position(|p| p.id == place) else { return };
        self.choose(i);
        let top = dir.filter(|d| !d.is_empty() && !d.contains(['/', '\\']) && d != ".." && d != ".");
        if i == 0 {
            self.own.tick();
            if let Some(d) = top {
                self.own.go_to(&d);
            }
        } else if let Some(d) = top {
            self.dir = d;
            self.refill();
        }
    }

    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Files".into()
    }

    fn hint(&self) -> String {
        "1-9 choose a place · / search · Enter open · Backspace up · Esc back".into()
    }

    fn wants_keyboard(&self) -> bool {
        self.search.as_ref().is_some_and(|s| s.typing) || (self.sel == 0 && self.own.wants_keyboard())
    }

    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("files_places", "List the places files live in (the person's own files first, then each connected place) and whether each is allowed. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("files_copy", "Copy a file or folder from one place to a folder of another (or the same) place; `from` and `to` are place ids from files_places, `path` is in `from`, `dir` is the target folder (default the top). A name already there is refused. The person approves first.", r#"{"type":"object","properties":{"from":{"type":"string"},"path":{"type":"string"},"to":{"type":"string"},"dir":{"type":"string"}},"required":["from","path","to"]}"#, true),
            ToolSpec::new("files_move", "Move a file or folder like files_copy, then remove the original only after everything arrived. The person approves first.", r#"{"type":"object","properties":{"from":{"type":"string"},"path":{"type":"string"},"to":{"type":"string"},"dir":{"type":"string"}},"required":["from","path","to"]}"#, true),
            ToolSpec::new("files_share", "Get the share link of a file or folder in a connected place (not My files, which are shared on the Sharing page). The person approves first.", r#"{"type":"object","properties":{"place":{"type":"string"},"path":{"type":"string"}},"required":["place","path"]}"#, true),
            ToolSpec::new("files_search", "Find names containing `query` in a folder of a place and below it (at most 50 are listed). Changes nothing.", r#"{"type":"object","properties":{"place":{"type":"string"},"dir":{"type":"string"},"query":{"type":"string"}},"required":["place","query"]}"#, false),
            ToolSpec::new("files_drives", "List the removable drives (pendrive, card, external disk): their size and whether each is open and where. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("files_drive_eject", "Eject a removable drive so it can be taken out (`drive` is its name from files_drives). The person approves first.", r#"{"type":"object","properties":{"drive":{"type":"string"}},"required":["drive"]}"#, true),
            ToolSpec::new("files_share_network", "Share a folder of the person's files on the network: `protocol` is sftp, dlna (media, read only), ftps or ftp (plain FTP only when read only on the local network); `read_only` limits others to reading. The person approves first; the answer names the address.", r#"{"type":"object","properties":{"path":{"type":"string"},"protocol":{"type":"string"},"read_only":{"type":"boolean"}},"required":["path","protocol"]}"#, true),
            ToolSpec::new("files_share_stop", "Stop sharing a folder on the network (`path` as it was shared). Changes nothing else.", r#"{"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}"#, false),
            ToolSpec::new("files_place_allow", "Say yes on the consent card of one place (`place` is its id from files_places). For a cloud drive this starts the sign-in: a card then asks before the provider's own page opens in the Browser. The person approves a card first.", r#"{"type":"object","properties":{"place":{"type":"string"}},"required":["place"]}"#, true),
            ToolSpec::new("files_list", "List the folders and files of one folder of a connected place (`dir` empty is the top; at most 500 names). Changes nothing.", r#"{"type":"object","properties":{"place":{"type":"string"},"dir":{"type":"string"}},"required":["place"]}"#, false),
            ToolSpec::new("files_read", "Read the text of one file of a connected place (at most 64 KB; a file that is not text is refused). A Google document is exported first. Changes nothing.", r#"{"type":"object","properties":{"place":{"type":"string"},"path":{"type":"string"}},"required":["place","path"]}"#, false),
            ToolSpec::new("files_delete", "Delete a file or folder in a connected place or in My files (place own). On Google Drive it is moved to the Google Drive trash (30 days to restore), never removed for good; in My files it goes to the trash. The person approves first.", r#"{"type":"object","properties":{"place":{"type":"string"},"path":{"type":"string"}},"required":["place","path"]}"#, true),
            ToolSpec::new("files_place_switch", "Turn one switch of a cloud drive on or off: `share` (links anyone with them can open; default off), `readonly` (the next sign-in asks for read-only access), `place` (a service account drive: switch it on or off) or `fullaccess` (a Google service account drive: allow changes, default read only). The person approves first.", r#"{"type":"object","properties":{"place":{"type":"string"},"which":{"type":"string"},"on":{"type":"boolean"}},"required":["place","which","on"]}"#, true),
            ToolSpec::new("hostdoor_offer_status", "Say whether the window's own computer offers a folder (its name, the computer's name, whether the person said yes) and how many copies run or wait. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("hostdoor_copy", "Copy a file or folder between the person's files and the folder the window's computer offers: `direction` is `in` (from the computer into the person's files, `dest` is a folder of My files) or `out` (from My files to the computer, `dest` is a folder of the offered folder), `path` is on the source side. The copy then waits in the queue. The person approves first.", r#"{"type":"object","properties":{"direction":{"type":"string"},"path":{"type":"string"},"dest":{"type":"string"},"exists":{"type":"string"}},"required":["direction","path"]}"#, true),
            ToolSpec::new("hostdoor_queue", "List the copies with the window's computer: queued, running, paused and finished, with how far each is. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("hostdoor_pause", "Pause a copy with the window's computer after the file it is on (`job` is its number from hostdoor_queue). Nothing is lost; the next waiting copy starts.", r#"{"type":"object","properties":{"job":{"type":"integer"}},"required":["job"]}"#, false),
            ToolSpec::new("hostdoor_resume", "Put a paused copy back in the queue; it goes on where it stopped. The person approves first.", r#"{"type":"object","properties":{"job":{"type":"integer"}},"required":["job"]}"#, true),
            ToolSpec::new("hostdoor_cancel", "Cancel a copy with the window's computer; what was copied before stays. The person approves first.", r#"{"type":"object","properties":{"job":{"type":"integer"}},"required":["job"]}"#, true),
            ToolSpec::new("hostdoor_run_now", "Start a waiting or paused copy now, also while other copies run. The person approves first.", r#"{"type":"object","properties":{"job":{"type":"integer"}},"required":["job"]}"#, true),
            ToolSpec::new("files_rename", "Give a file or folder of a connected place (a Google Drive) a new name in the same folder (`new_name` is one plain name). A drive connected read only refuses in words. The person approves first.", r#"{"type":"object","properties":{"place":{"type":"string"},"path":{"type":"string"},"new_name":{"type":"string"}},"required":["place","path","new_name"]}"#, true),
            ToolSpec::new("files_place_reconnect", "Reconnect a cloud drive that signs in through a page: the access is taken back and the sign-in starts again; its cards then wait on the screen for the person's own yes. The person approves first.", r#"{"type":"object","properties":{"place":{"type":"string"}},"required":["place"]}"#, true),
            ToolSpec::new("files_download", "Download a file of any size from a connected place into the place this window saves big files to, in pieces of at most 4 MB (it goes on where it stopped, and the whole is checked at the end). A file of a server (SFTP or FTPS) is brought to the person's download folder by the core's transfer queue instead. The job runs in the Files window. The person approves first.", r#"{"type":"object","properties":{"place":{"type":"string"},"path":{"type":"string"}},"required":["place","path"]}"#, true),
            ToolSpec::new("files_copy_to_place_card", "Say the warning card of a copy into a server place: the server, host and port, the folder, how many files and bytes, and that files of the same name there WILL BE REPLACED. Same arguments as files_copy_to_place. Changes nothing, queues nothing, logs nothing: call it before files_copy_to_place and tell the person what it says.", r#"{"type":"object","properties":{"place":{"type":"string"},"path":{"type":"string"},"dir":{"type":"string"}},"required":["place","path"]}"#, false),
            ToolSpec::new("files_copy_to_place", "Copy a file or folder of the person's own files (`path`) into a server place (SFTP or FTPS, `place` is its id from files_places) folder `dir` (empty is the top). A folder is walked and counted. Files of the same name on the server WILL BE REPLACED. Call files_copy_to_place_card first and tell the person what it says. The person approves every time; one approval covers this copy only, and the core records the approval and the result in the activity log.", r#"{"type":"object","properties":{"place":{"type":"string"},"path":{"type":"string"},"dir":{"type":"string"}},"required":["place","path"]}"#, true),
            ToolSpec::new("files_download_status", "Say how far the running download is. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("files_place_remove", "Remove a cloud drive: the access is revoked at the provider and the saved sign-in is deleted from the vault. The person approves first.", r#"{"type":"object","properties":{"place":{"type":"string"}},"required":["place"]}"#, true),
        ]
    }

    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        match tool {
            "files_places" => Ok(self.places.list().iter().map(|p| format!("{} ({}){}", p.id, p.name, if Self::state_line(p).is_empty() { String::new() } else { format!(": {}", Self::state_line(p)) })).collect::<Vec<_>>().join("\n")),
            "files_drives" => {
                let port = self.drives.as_mut().ok_or("this computer has no drives to show here")?;
                let rows = port.drives().map_err(|e| e.sentence())?;
                if rows.is_empty() {
                    return Ok("no removable drive is plugged in".into());
                }
                Ok(rows
                    .iter()
                    .map(|r| format!("{}: {} ({}), {}", r.name, r.label, iyakki_ui_sdk::filesview::size_text(r.size_bytes), match &r.state { DriveState::Open { folder } => format!("open at {folder}"), DriveState::NotOpen => "not open".to_string() }))
                    .collect::<Vec<_>>()
                    .join("\n"))
            }
            "files_drive_eject" => {
                let a = Args::parse(args_json)?;
                let name = a.str("drive").ok_or("which drive?")?.to_string();
                // the tool's own approval is the person's yes
                let port = self.drives.as_mut().ok_or("this computer has no drives to show here")?;
                let ask = port.eject(&name).map_err(|e| e.sentence())?;
                let said = port.decide(&ask.call, true).map_err(|e| e.sentence());
                self.refresh_drives();
                said
            }
            "files_share_network" => {
                let a = Args::parse(args_json)?;
                let path = a.str("path").ok_or("which folder?")?.to_string();
                let protocol = match a.str("protocol").ok_or("which protocol?")?.to_ascii_lowercase().as_str() {
                    "sftp" => Protocol::Sftp,
                    "dlna" => Protocol::Dlna,
                    "ftps" => Protocol::Ftps,
                    "ftp" => Protocol::FtpPlain,
                    other => return Err(format!("{other} is not a protocol of this app: sftp, dlna, ftps or ftp")),
                };
                self.share_network(&path, protocol, a.bool("read_only").unwrap_or(false))?;
                // the tool's own approval is the person's yes
                self.answer_pending(true);
                match self.note() {
                    Some((t, true)) => Ok(t.clone()),
                    Some((t, false)) => Err(t.clone()),
                    None => Err("nothing happened".into()),
                }
            }
            "files_share_stop" => {
                let a = Args::parse(args_json)?;
                let path = a.str("path").ok_or("which folder?")?.to_string();
                self.stop_share(&path)?;
                Ok(format!("Sharing of {path} stopped."))
            }
            "files_place_allow" => {
                let a = Args::parse(args_json)?;
                let id = a.str("place").ok_or("which place?")?.to_string();
                let i = self.places.list().iter().position(|p| p.id == id).ok_or_else(|| format!("there is no place {id}: see files_places"))?;
                if i == 0 {
                    return Err("the person's own files need no allowing".into());
                }
                self.choose(i);
                self.allow();
                // F-SDK-9910: a sign-in page is never opened by a tool alone: the core's card waits on the screen for the person's own yes
                if let Some(p) = &self.pending {
                    if matches!(p, Pending::OpenSignIn { .. }) {
                        return Ok("The sign-in card is on the Files screen: say yes there and Google's own page opens in the Browser.".into());
                    }
                }
                match self.note() {
                    Some((t, true)) => Ok(t.clone()),
                    Some((t, false)) => Err(t.clone()),
                    None => Err("nothing happened".into()),
                }
            }
            "files_rename" => {
                let a = Args::parse(args_json)?;
                let (place, path, new_name) = (a.str("place").ok_or("which place?")?.to_string(), a.str("path").ok_or("which path?")?.to_string(), a.str("new_name").ok_or("which new name?")?.trim().to_string());
                if place == transfer::OWN {
                    return Err("files in My files are renamed in the Files view, which asks the core".into());
                }
                if new_name.is_empty() || new_name.contains('/') || !iyakki_ui_sdk::places::plain_path(&new_name) {
                    return Err("a new name is one plain name: no slash and no .. in it".into());
                }
                // the tool's own approval is the person's yes; a place that may not be changed refuses in words first
                self.places.allows_changes(&place).map_err(|e| e.sentence())?;
                let words = self.places.rename(&place, &path, &new_name).map_err(|e| e.sentence())?;
                self.refill();
                Ok(words)
            }
            "files_place_reconnect" => {
                let a = Args::parse(args_json)?;
                let id = a.str("place").ok_or("which place?")?.to_string();
                let i = self.places.list().iter().position(|p| p.id == id).ok_or_else(|| format!("there is no place {id}: see files_places"))?;
                if i == 0 {
                    return Err("the person's own files need no reconnecting".into());
                }
                self.choose(i);
                self.begin_reconnect();
                match self.pending {
                    Some(Pending::Reconnect { .. }) => Ok("The reconnect card is on the Files screen: say yes there to take the access back and sign in again.".into()),
                    _ => Err(self.note().map(|(t, _)| t.clone()).unwrap_or_else(|| "nothing happened".into())),
                }
            }
            "files_download" => {
                let a = Args::parse(args_json)?;
                let (place, path) = (a.str("place").ok_or("which place?")?.to_string(), a.str("path").ok_or("which path?")?.to_string());
                self.tool_download(&place, &path)
            }
            "files_download_status" => Ok(self.download_status()),
            "files_copy_to_place_card" => {
                let a = Args::parse(args_json)?;
                let (place, path) = (a.str("place").ok_or("which server place?")?.to_string(), a.str("path").ok_or("which path of My files?")?.to_string());
                self.tool_copy_card(&place, &path, a.str("dir").unwrap_or(""))
            }
            "files_copy_to_place" => {
                let a = Args::parse(args_json)?;
                let (place, path) = (a.str("place").ok_or("which server place?")?.to_string(), a.str("path").ok_or("which path of My files?")?.to_string());
                self.tool_copy_to_place(&place, &path, a.str("dir").unwrap_or(""))
            }
            "files_copy" | "files_move" => {
                let a = Args::parse(args_json)?;
                let (from, path, to) = (a.str("from").ok_or("from which place?")?.to_string(), a.str("path").ok_or("which path?")?.to_string(), a.str("to").ok_or("to which place?")?.to_string());
                let dir = a.str("dir").unwrap_or("").to_string();
                let mv = tool == "files_move";
                // F-SDK-9950a: a move inside one place that moves in one call is that call, not a copy and a delete (the tool's own approval is the yes)
                if mv && from == to && from != transfer::OWN && self.places.renames(&from) {
                    let name = path.rsplit('/').next().unwrap_or(&path).to_string();
                    self.places.allows_changes(&from).map_err(|e| e.sentence())?;
                    let words = self.places.move_within(&from, &path, &join(&dir, &name)).map_err(|e| e.sentence())?;
                    self.refill();
                    return Ok(words);
                }
                let p = plan_in(&mut self.places, &mut self.shared, &from, &path, &to, &dir, mv)?;
                let mut job = Job::new(p);
                // the tool's own approval is the person's yes; the job runs to its end here
                while !job.finished() {
                    job.step(&mut Ctx { places: &mut self.places, own: &mut self.shared });
                }
                self.own.reload();
                self.refill();
                match job.error() {
                    Some(e) => Err(e.to_string()),
                    None => Ok(job.summary()),
                }
            }
            "files_list" => {
                let a = Args::parse(args_json)?;
                let (place, dir) = (a.str("place").ok_or("which place?")?.to_string(), a.str("dir").unwrap_or("").to_string());
                let l = Ctx { places: &mut self.places, own: &mut self.shared }.list(&place, &dir)?;
                if l.entries.is_empty() {
                    // F-SDK-9978a: an empty top that says what to do
                    return Ok(self.places.empty_note(&place, &dir).unwrap_or_else(|| "this folder is empty".to_string()));
                }
                Ok(l.entries.iter().map(|e| if e.is_dir { format!("{}/", e.name) } else { format!("{} ({} bytes)", e.name, e.size) }).collect::<Vec<_>>().join("\n") + if l.truncated { "\n(more entries than are listed)" } else { "" })
            }
            "files_read" => {
                let a = Args::parse(args_json)?;
                let (place, path) = (a.str("place").ok_or("which place?")?.to_string(), a.str("path").ok_or("which path?")?.to_string());
                let b = Ctx { places: &mut self.places, own: &mut self.shared }.read(&place, &path)?;
                if b.len() > 64 * 1024 {
                    return Err("that file is bigger than 64 KB: copy it to My files instead".into());
                }
                String::from_utf8(b).map_err(|_| "that file is not text: copy it to My files instead".to_string())
            }
            "files_delete" => {
                let a = Args::parse(args_json)?;
                let (place, path) = (a.str("place").ok_or("which place?")?.to_string(), a.str("path").ok_or("which path?")?.to_string());
                if place == transfer::OWN {
                    // F-SDK-5900: My files go to the core's trash through the files port; the tool's own approval is the person's yes, the core checks the path
                    if path.trim().is_empty() {
                        return Err("say which file or folder of My files".into());
                    }
                    Ctx { places: &mut self.places, own: &mut self.shared }.delete(transfer::OWN, &path)?;
                    self.refill();
                    return Ok(format!("Moved `{}` to the trash.", path.rsplit('/').next().unwrap_or(&path)));
                }
                // the tool's own approval is the person's yes; the drive says in words where the file went
                let words = self.places.ready(&place).map_err(|e| e.sentence())?.delete_words(&path).map_err(|e| e.sentence())?;
                self.refill();
                Ok(words)
            }
            "files_place_switch" => {
                let a = Args::parse(args_json)?;
                let (place, which) = (a.str("place").ok_or("which place?")?.to_string(), a.str("which").ok_or("which switch?")?.to_string());
                self.places.switch(&place, &which, a.bool("on").ok_or("on or off?")?).map_err(|e| e.sentence())
            }
            "files_place_remove" => {
                let a = Args::parse(args_json)?;
                let place = a.str("place").ok_or("which place?")?.to_string();
                match self.places.remove(&place) {
                    Some(Ok(w)) => {
                        self.signing = None;
                        self.refill();
                        Ok(w)
                    }
                    Some(Err(e)) => Err(e.sentence()),
                    None => Err("this place has nothing to remove".into()),
                }
            }
            "files_share" => {
                let a = Args::parse(args_json)?;
                let (place, path) = (a.str("place").ok_or("which place?")?.to_string(), a.str("path").ok_or("which path?")?.to_string());
                // F-SDK-9910: a drive with its own question asks it; the tool's own approval is the person's yes
                if place != transfer::OWN {
                    if let Some((call, _card)) = self.places.share_ask(&place, &path).map_err(|e| e.sentence())? {
                        return match self.places.share_answer(&place, &call, true).map_err(|e| e.sentence())? {
                            Some(link) => Ok(link),
                            None => Err("nothing was shared".into()),
                        };
                    }
                }
                transfer::share(&mut Ctx { places: &mut self.places, own: &mut self.shared }, &place, &path)
            }
            "files_search" => {
                let a = Args::parse(args_json)?;
                let (place, query) = (a.str("place").ok_or("which place?")?.to_string(), a.str("query").ok_or("what to look for?")?.to_string());
                let f = transfer::search(&mut Ctx { places: &mut self.places, own: &mut self.shared }, &place, a.str("dir").unwrap_or(""), &query);
                if let Some(e) = f.error {
                    return Err(e);
                }
                Ok(if f.hits.is_empty() { "no names match".to_string() } else { format!("{}{}", f.hits.join("\n"), if f.capped { "\n(more matches than are listed)" } else { "" }) })
            }
            "hostdoor_offer_status" => {
                let door = self.door.clone().ok_or(NO_DOOR)?;
                let s = door.state()?;
                let open = if s.active { format!("The folder \"{}\" of {} is open.", s.folder, s.computer) } else if s.offered { format!("The folder \"{}\" of {} is offered and waits for the person's yes.", s.folder, s.computer) } else { "No folder of the window's computer is offered. The person picks one in the connector.".to_string() };
                let n = |st: DoorJobState| self.door_jobs.iter().filter(|j| j.state == st).count();
                Ok(format!("{open} {} running, {} queued, {} paused.", n(DoorJobState::Running), n(DoorJobState::Queued), n(DoorJobState::Paused)))
            }
            "hostdoor_copy" => {
                let door = self.door.clone().ok_or(NO_DOOR)?;
                let a = Args::parse(args_json)?;
                let inbound = match a.str("direction") {
                    Some("in") => true,
                    Some("out") => false,
                    _ => return Err("`direction` is `in` or `out`".into()),
                };
                let path = a.str("path").ok_or("which path?")?.to_string();
                let exists = match a.str("exists") {
                    None | Some("fail") => DoorExists::Fail,
                    Some("keep_both") => DoorExists::KeepBoth,
                    Some("replace") => DoorExists::Replace,
                    Some(_) => return Err("`exists` is `fail`, `keep_both` or `replace`".into()),
                };
                // the tool's own approval is the person's yes; the card's words are returned so the answer says what was approved
                let (call, card) = door.copy_ask(inbound, &[path], a.str("dest").unwrap_or(""), exists)?;
                let words = door.copy_answer(&call, true)?;
                self.refresh_door_jobs();
                Ok(format!("{card}\n{words}"))
            }
            "hostdoor_queue" => {
                let door = self.door.clone().ok_or(NO_DOOR)?;
                self.door_jobs = door.jobs()?;
                self.keep_door_job();
                let n = |st: DoorJobState| self.door_jobs.iter().filter(|j| j.state == st).count();
                if !self.door_jobs.iter().any(|j| !j.state.finished()) && self.door_jobs.is_empty() {
                    return Ok("no copy is queued or running".into());
                }
                let mut lines = vec![format!("{} running, {} queued, {} paused", n(DoorJobState::Running), n(DoorJobState::Queued), n(DoorJobState::Paused))];
                for j in &self.door_jobs {
                    lines.push(format!("#{} {} {}: {} ({} of {} files, {} of {} bytes)", j.id, j.state.word(), if j.inbound { "in" } else { "out" }, j.words, j.done_files, j.files, j.done_bytes, j.bytes));
                }
                Ok(lines.join("\n"))
            }
            "hostdoor_pause" | "hostdoor_resume" | "hostdoor_cancel" | "hostdoor_run_now" => {
                let door = self.door.clone().ok_or(NO_DOOR)?;
                let a = Args::parse(args_json)?;
                let job = a.uint("job").ok_or("which copy? (`job` is its number from hostdoor_queue)")?;
                let action = match tool {
                    "hostdoor_pause" => DoorAction::Pause,
                    "hostdoor_resume" => DoorAction::Resume,
                    "hostdoor_cancel" => DoorAction::Cancel,
                    _ => DoorAction::RunNow,
                };
                let r = door.control(job, action);
                self.refresh_door_jobs();
                r
            }
            other => Err(format!("{other} is not a tool of FILES")),
        }
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if matches!(ev, UiEvent::Tick) {
            self.own.tick();
            self.run_job();
            self.step_download();
            self.step_door();
            self.look_for_door();
            if self.place_busy {
                self.refill();
            }
            self.poll_sign_in();
            // F-SDK-9966: a share the server ended on its own (its folder or drive is gone) turns the switch off and says why
            if self.shares.iter().any(|s| s.on) {
                let gone = self.server.as_mut().map(|s| s.ended()).unwrap_or_default();
                for (path, note) in gone {
                    for sw in self.shares.iter_mut().filter(|s| s.path == path) {
                        sw.on = false;
                        sw.address = None;
                    }
                    self.say(note, false);
                }
            }
            // a drive that is pulled out ends the shares inside it: looked at on every tick while a share runs or the list is open (the host's port answers cheaply when nothing changed)
            if self.drives.is_some() && (self.drives_mode || self.shares.iter().any(|s| s.on)) {
                self.refresh_drives();
            }
            return Flow::Stay;
        }
        // the card of an eject or a share: Yes or No (Enter and Esc too); nothing else moves until it is answered
        if self.pending.is_some() {
            match ev {
                UiEvent::Action(A_YES) | UiEvent::Key(UiKey::Enter) => self.answer_pending(true),
                UiEvent::Action(A_NO) | UiEvent::Key(UiKey::Esc) => self.answer_pending(false),
                _ => {}
            }
            return Flow::Stay;
        }
        if self.drives_mode && matches!(ev, UiEvent::Key(UiKey::Esc) | UiEvent::Key(UiKey::Backspace)) {
            self.leave_drives();
            return Flow::Stay;
        }
        // the question of a paste: Yes or No (Enter and Esc too); nothing else moves until it is answered
        if self.question.is_some() {
            match ev {
                UiEvent::Action(A_YES) | UiEvent::Key(UiKey::Enter) => self.answer(true),
                UiEvent::Action(A_NO) | UiEvent::Key(UiKey::Esc) => self.answer(false),
                _ => {}
            }
            return Flow::Stay;
        }
        // F-SDK-9900: the buttons of the queue of copies with This computer, and its keys while that place is open (p pause, r resume, n run now, x cancel, Tab the next copy)
        match ev {
            UiEvent::Action(A_QPAUSE) => {
                self.door_control(DoorAction::Pause);
                return Flow::Stay;
            }
            UiEvent::Action(A_QRESUME) => {
                self.door_control(DoorAction::Resume);
                return Flow::Stay;
            }
            UiEvent::Action(A_QRUN) => {
                self.door_control(DoorAction::RunNow);
                return Flow::Stay;
            }
            UiEvent::Action(A_QCANCEL) => {
                self.door_control(DoorAction::Cancel);
                return Flow::Stay;
            }
            UiEvent::Key(k) if self.door.is_some() && !self.door_jobs.is_empty() && self.search.is_none() && self.chosen().id == DOOR_PLACE_ID => {
                match k {
                    UiKey::Tab => self.door_next(),
                    UiKey::Char('p') => self.door_control(DoorAction::Pause),
                    UiKey::Char('r') => self.door_control(DoorAction::Resume),
                    UiKey::Char('n') => self.door_control(DoorAction::RunNow),
                    UiKey::Char('x') => self.door_control(DoorAction::Cancel),
                    _ => {}
                }
                if matches!(k, UiKey::Tab | UiKey::Char('p' | 'r' | 'n' | 'x')) {
                    return Flow::Stay;
                }
            }
            _ => {}
        }
        // F-SDK-9950a: typing the new name of an entry
        if self.rename.is_some() {
            self.rename_event(ev);
            return Flow::Stay;
        }
        // typing a search
        if self.search.as_ref().is_some_and(|s| s.typing) {
            match ev {
                UiEvent::Text(t) => {
                    if let Some(sr) = self.search.as_mut() {
                        sr.text.push_str(t);
                    }
                }
                UiEvent::Key(UiKey::Char(c)) => {
                    if let Some(sr) = self.search.as_mut() {
                        sr.text.push(*c);
                    }
                }
                UiEvent::Key(UiKey::Backspace) => {
                    if let Some(sr) = self.search.as_mut() {
                        sr.text.pop();
                    }
                }
                UiEvent::Key(UiKey::Enter) => self.run_search(),
                UiEvent::Key(UiKey::Esc) => self.end_search(),
                _ => {}
            }
            return Flow::Stay;
        }
        if self.search.is_some() && matches!(ev, UiEvent::Key(UiKey::Esc)) {
            self.end_search();
            return Flow::Stay;
        }
        // the person's own files take what their view takes first (a question of the core, a field, the preview)
        if self.sel == 0 && !self.found() {
            let used = match ev {
                UiEvent::Action(a) if self.own.owns(*a) => self.own.action(*a),
                UiEvent::Key(UiKey::Char(c)) if !c.is_ascii_digit() || self.own.wants_keyboard() => self.own.key(UiKey::Char(*c)),
                UiEvent::Key(k) if !matches!(k, UiKey::Char(_)) => self.own.key(*k),
                UiEvent::Text(t) => self.own.text(t),
                UiEvent::Wheel(n) => {
                    self.own.wheel(*n);
                    true
                }
                // a finger's drag over the folder list scrolls it as the wheel does (F-SDK-740, lane LD)
                UiEvent::Gesture(g) => self.own.gesture(g),
                _ => false,
            };
            if used {
                return Flow::Stay;
            }
        }
        match ev {
            UiEvent::Action(a) if (A_PLACE..A_PLACE + MAX_PLACES as u32).contains(a) => self.choose((*a - A_PLACE) as usize),
            UiEvent::Action(A_ALLOW) => self.allow(),
            UiEvent::Action(A_NOT_NOW) => self.choose(0),
            UiEvent::Action(A_COPY) => self.mark(false),
            UiEvent::Action(A_MOVE) => self.mark(true),
            UiEvent::Action(A_PASTE) => self.paste(),
            UiEvent::Action(A_SHARE) => self.share_picked(),
            UiEvent::Action(A_SEARCH) => self.begin_search(),
            UiEvent::Action(A_DRIVES) => self.open_drives(),
            UiEvent::Action(A_NETSHARE) => self.net_share_picked(),
            UiEvent::Action(A_EJECT) => self.eject_picked(),
            UiEvent::Action(A_REMOVE) => self.remove_drive(),
            UiEvent::Action(A_SHARELINKS) => self.switch_share_links(),
            UiEvent::Action(A_FULLACCESS) => self.switch_full_access(),
            UiEvent::Action(A_RENAME) => self.begin_rename(),
            UiEvent::Action(A_RECONNECT) => self.begin_reconnect(),
            UiEvent::Action(A_DOWNLOAD) => self.begin_download(),
            UiEvent::Action(A_SEND) => self.begin_send(),
            UiEvent::Key(UiKey::Char('/')) => self.begin_search(),
            UiEvent::Action(A_UP) => {
                self.up();
            }
            UiEvent::Action(a) if self.list.owns(*a) => {
                self.list.action(*a);
                if let Some(id) = self.list.take_activated() {
                    self.activate(&id);
                }
            }
            UiEvent::Key(UiKey::Char(c)) if c.is_ascii_digit() && *c != '0' => self.choose(*c as usize - '1' as usize),
            UiEvent::Key(UiKey::Esc) => {
                if !self.up() {
                    return Flow::Back;
                }
            }
            UiEvent::Key(UiKey::Backspace) => {
                if self.sel == 0 && !self.found() {
                    self.own.up();
                } else {
                    self.up();
                }
            }
            UiEvent::Key(k) if self.sel != 0 || self.found() => {
                self.list.key(*k);
                if let Some(id) = self.list.take_activated() {
                    self.activate(&id);
                }
            }
            UiEvent::Wheel(n) if self.sel != 0 || self.found() => self.list.wheel(*n),
            // a finger's drag over the folder list moves the rows as the wheel does (F-SDK-740, lane LD)
            UiEvent::Gesture(g) if self.sel != 0 || self.found() => {
                self.list.gesture(g);
            }
            _ => {}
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
        let ts = m.size(TypeRole::Title);
        let mut top = gap;
        let t = fit(c, ts, "Files", TextStyle::Bold, width);
        c.text(g, top, ts, th.text, &t, TextStyle::Bold);
        top += m.leading(ts) + gap;
        // the strip of places: one button each, wrapped onto further rows when the width is used up (a person with several Google accounts must see every one on a small
        // screen); past STRIP_ROWS rows the rest stay reachable by the keys and the chat tool
        let bh = m.control_h();
        let mut x = g;
        let mut row = 0usize;
        let list = self.places.list();
        for (i, p) in list.iter().enumerate() {
            let bw = widgets::button_width(c, &m, &p.name).min(width);
            if x + bw > g + width && x > g {
                if row + 1 >= STRIP_ROWS {
                    break;
                }
                row += 1;
                x = g;
                top += bh + gap;
            }
            widgets::button(c, th, &m, Rect::new(x, top, bw, bh), &p.name, A_PLACE + i as u32, i == self.sel);
            x += bw + gap;
        }
        top += bh + gap;
        let ready = self.sel == 0 || matches!(self.chosen().state, PlaceState::Ready);
        if ready {
            // Copy, Move, Share and Search act on the picked entry; Paste here appears once something is marked
            let mut specs = vec![ButtonSpec::new("Copy", A_COPY, false), ButtonSpec::new("Move", A_MOVE, false), ButtonSpec::new("Share", A_SHARE, false), ButtonSpec::new("Search", A_SEARCH, false)];
            if self.sel != 0 && self.places.renames(&self.chosen().id) {
                specs.push(ButtonSpec::new("Rename", A_RENAME, self.rename.is_some()));
            }
            if self.sel != 0 && (self.sink.is_some() || self.places.fetches(&self.chosen().id)) {
                specs.push(ButtonSpec::new("Download", A_DOWNLOAD, self.download.is_some() || self.fetch.is_some()));
            }
            if self.sel != 0 && self.clip.as_ref().is_some_and(|c| c.0 == "own") && self.places.sends(&self.chosen().id) {
                specs.push(ButtonSpec::new("Copy to server", A_SEND, self.send.is_some()));
            }
            if self.clip.is_some() {
                specs.push(ButtonSpec::new("Paste here", A_PASTE, true));
            }
            if self.drives.is_some() {
                specs.push(ButtonSpec::new("Drives", A_DRIVES, self.drives_mode));
            }
            if self.drives_mode {
                specs.push(ButtonSpec::new("Eject", A_EJECT, false));
            } else if self.server.is_some() && self.sel == 0 {
                specs.push(ButtonSpec::new("Share on network", A_NETSHARE, false));
            }
            // F-SDK-9910: a vendor drive (Google Drive) also shows what it holds and can be removed (the grant is revoked at the provider)
            let facts = if self.sel == 0 { Vec::new() } else { self.places.details(&self.chosen().id) };
            if !facts.is_empty() {
                if facts.iter().any(|l| l.contains("Share links are")) {
                    specs.push(ButtonSpec::new("Share links", A_SHARELINKS, facts.iter().any(|l| l.contains("Share links are on"))));
                }
                if facts.iter().any(|l| l.contains("Full access is")) {
                    specs.push(ButtonSpec::new("Full access", A_FULLACCESS, facts.iter().any(|l| l.contains("Full access is on"))));
                }
                // F-SDK-9950d: a drive that is connected offers Disconnect (the access is revoked and the saved sign-in deleted) and, when it signs in through a page, Reconnect
                if self.places.connects(&self.chosen().id) {
                    specs.push(ButtonSpec::new("Reconnect", A_RECONNECT, false));
                }
                specs.push(ButtonSpec::new("Disconnect", A_REMOVE, false));
            }
            top = widgets::button_flow(c, th, &m, Rect::new(g, top, width, bh), &specs).bottom + gap;
            for line in &facts {
                let cap = m.size(TypeRole::Caption);
                let l = fit(c, cap, line, TextStyle::Regular, width);
                c.text(g, top, cap, th.muted, &l, TextStyle::Regular);
                top += m.leading(cap);
            }
            if !facts.is_empty() {
                top += gap;
            }
            if !self.door_jobs.is_empty() {
                top = self.draw_door_queue(c, cx, top, g, width);
            }
            if let Some(sr) = &self.search {
                let line = fit(c, m.size(TypeRole::Body), &format!("Search in {}: {}{}", self.chosen().name, sr.text, if sr.typing { "_" } else { "" }), TextStyle::Regular, width);
                c.text(g, top, m.size(TypeRole::Body), th.text, &line, TextStyle::Regular);
                top += m.leading(m.size(TypeRole::Body)) + gap;
            }
            if let Some((_, path, text)) = &self.rename {
                let line = fit(c, m.size(TypeRole::Body), &format!("Rename {} to: {text}_", path.rsplit('/').next().unwrap_or(path)), TextStyle::Regular, width);
                c.text(g, top, m.size(TypeRole::Body), th.text, &line, TextStyle::Regular);
                top += m.leading(m.size(TypeRole::Body)) + gap;
            }
            if let Some(d) = &self.download {
                let (done, all) = d.progress();
                let used = progress_bar(c, th, &m, Rect::new(g, top, width, bh), "Downloading", if all == 0 { 0.0 } else { done as f32 / all as f32 }, &format!("{} of {}", drive2::mb(done), drive2::mb(all)), Tone::Accent);
                top += used.h + gap;
            }
            if let Some(f) = &self.fetch {
                let used = progress_bar(c, th, &m, Rect::new(g, top, width, bh), "Downloading", if f.total == 0 { 0.0 } else { f.done as f32 / f.total as f32 }, &format!("{} of {}", drive2::mb(f.done), drive2::mb(f.total)), Tone::Accent);
                top += used.h + gap;
            }
            if let Some(job) = &self.job {
                let (done, all) = job.progress();
                let used = progress_bar(c, th, &m, Rect::new(g, top, width, bh), if job.plan().mv { "Moving" } else { "Copying" }, if all == 0 { 0.0 } else { done as f32 / all as f32 }, &format!("{done} of {all}"), Tone::Accent);
                top += used.h + gap;
            }
        }
        let room = Rect::new(g, top, width, (h - top - gap).max(0.0));
        let card = self.question.as_ref().map(|p| p.question()).or_else(|| self.pending.as_ref().map(|p| p.text().to_string()));
        if let Some(q) = card {
            let body = m.size(TypeRole::Body);
            let mut y = room.y;
            for line in wrap(c, body, &q, room.w) {
                c.text(room.x, y, body, th.text, &line, TextStyle::Regular);
                y += m.leading(body);
            }
            y += gap;
            let yw = widgets::button_width(c, &m, "Yes");
            widgets::button(c, th, &m, Rect::new(room.x, y, yw, bh), "Yes", A_YES, true);
            let nw = widgets::button_width(c, &m, "No");
            widgets::button(c, th, &m, Rect::new(room.x + yw + gap, y, nw, bh), "No", A_NO, false);
            return;
        }
        if self.sel == 0 && !self.found() {
            let keep = if self.note.is_some() { m.leading(m.size(TypeRole::Caption)) + gap } else { 0.0 };
            self.own.draw(c, th, &m, Rect::new(room.x, room.y, room.w, (room.h - keep).max(0.0)));
            self.draw_note(c, cx, room);
            return;
        }
        if self.sel == 0 {
            self.list.draw(c, th, &m, Rect::new(room.x, room.y, room.w, (room.h - m.leading(m.size(TypeRole::Caption)) - gap).max(0.0)));
            self.draw_note(c, cx, room);
            return;
        }
        let p = self.chosen();
        let body = m.size(TypeRole::Body);
        let small = m.size(TypeRole::Caption);
        match &p.state {
            PlaceState::NeedsConsent(card) => {
                let l = fit(c, ts, &format!("Allow {}?", p.name), TextStyle::Bold, room.w);
                c.text(room.x, room.y, ts, th.text, &l, TextStyle::Bold);
                let mut y = room.y + m.leading(ts) + gap;
                for line in wrap(c, body, card, room.w) {
                    c.text(room.x, y, body, th.text, &line, TextStyle::Regular);
                    y += m.leading(body);
                }
                y += gap;
                // F-SDK-9950d: a drive that signs in through a page offers Connect; any other place keeps Allow
                let allow = if self.places.connects(&p.id) { "Connect" } else { "Allow" };
                let aw = widgets::button_width(c, &m, allow);
                widgets::button(c, th, &m, Rect::new(room.x, y, aw, bh), allow, A_ALLOW, true);
                let nw = widgets::button_width(c, &m, "Not now");
                widgets::button(c, th, &m, Rect::new(room.x + aw + gap, y, nw, bh), "Not now", A_NOT_NOW, false);
            }
            PlaceState::Ready => {
                let path = if self.dir.is_empty() { p.name.clone() } else { format!("{} / {}", p.name, self.dir.replace('/', " / ")) };
                let l = fit(c, body, &path, TextStyle::Bold, room.w);
                c.text(room.x, room.y, body, th.text, &l, TextStyle::Bold);
                let mut y = room.y + m.leading(body) + gap / 2.0;
                if !self.dir.is_empty() {
                    let uw = widgets::button_width(c, &m, "Up");
                    widgets::button(c, th, &m, Rect::new(room.x, y, uw, bh), "Up", A_UP, false);
                    y += bh + gap / 2.0;
                }
                if self.names().is_empty() {
                    // F-SDK-9978a: an empty top that says what to do (a service account with nothing shared) is a calm sentence, not a refusal line
                    let words = self.empty_note.clone().unwrap_or_else(|| "This folder is empty.".to_string());
                    for line in wrap(c, body, &words, room.w) {
                        c.text(room.x, y, body, th.muted, &line, TextStyle::Regular);
                        y += m.leading(body);
                    }
                } else {
                    let rest = Rect::new(room.x, y, room.w, (room.bottom() - y - m.leading(small) - gap).max(0.0));
                    self.list.draw(c, th, &m, rest);
                }
                self.draw_note(c, cx, room);
            }
            other => {
                let line = Self::state_line(&Place { state: other.clone(), ..p.clone() });
                let l = fit(c, body, &format!("{}: {line}", p.name), TextStyle::Regular, room.w);
                c.text(room.x, room.y, body, th.muted, &l, TextStyle::Regular);
            }
        }
    }
}

impl FilesApp {
    fn draw_note(&self, c: &mut dyn Canvas, cx: &UiCx, room: Rect) {
        let Some((t, ok)) = &self.note else { return };
        let th = cx.colors();
        let m = cx.metrics();
        let s = m.size(TypeRole::Caption);
        let line = fit(c, s, t, TextStyle::Regular, room.w);
        c.text(room.x, room.bottom() - m.leading(s), s, if *ok { th.muted } else { th.err }, &line, TextStyle::Regular);
    }
}

/// Plan a copy or move over the app's places (a plain function so the borrow of the two fields is clear).
fn plan_in(places: &mut Places, shared: &mut SharedFiles, from: &str, path: &str, to: &str, dir: &str, mv: bool) -> Result<Plan, String> {
    transfer::plan(&mut Ctx { places, own: shared }, from, path, to, dir, mv)
}

/// Break a sentence into lines that fit `width` (words are never cut).
fn wrap(c: &mut dyn Canvas, size: f32, text: &str, width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let next = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if !cur.is_empty() && c.measure(size, &next, TextStyle::Regular) > width {
            lines.push(std::mem::take(&mut cur));
            cur = word.to_string();
        } else {
            cur = next;
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

pub mod download;
mod drive2;
mod send;
pub mod transfer;
/// F-SDK-2466: the per-folder Share switch (asks first, names the address, FTP off by default, DLNA read only, stops on an unplug).
/// Pure: the server is behind the `ShareServer` port. HOW to remove: delete `share.rs`, `share_tests.rs` and these lines.
pub mod share;
#[cfg(test)]
mod share_tests;
#[cfg(test)]
mod drives_share_tests;
#[cfg(test)]
mod core_share_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod transfer_tests;
#[cfg(test)]
mod vendor_drive_tests;
#[cfg(test)]
mod drive2_tests;
#[cfg(test)]
mod hostdoor_tests;
#[cfg(test)]
mod send_tests;
#[cfg(test)]
mod appdata_tests;
#[cfg(test)]
mod resume_tests;
