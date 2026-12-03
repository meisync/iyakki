//! Settings -> Shared folders as a `SettingsPanel`: share a folder of yours over HTTP on the local network (browse and download, optionally
//! upload), or serve it as a small website. Everything is off until a share is made here, read-only until uploads are switched on, and stops at
//! sign-out. The rules and the server are the core's; this panel asks its [`SharesPort`] and nothing else.
//!
//! The shares are a tree (the widget of the SDK): each share is a branch, and below it, one row each, its folder, who can open it, what visitors
//! may do (the permission of the folder), whether hidden files show, how long it runs and every address it answers to. A table widget does not
//! exist in the SDK yet, so the rows of a branch are plain tree rows with a detail text.
//!
//! The QR code of the chosen share's link (q), receiving a package (r) and the casting buttons (find players, next player, play, pause or resume,
//! jump 30 s, progress, stop) are here (F-SDK-403); a casting call runs on the port's worker and the page reads its answer on the heartbeat. The
//! media server on/off and the firewall prompt are here too. The players that follow the media server are listed under its line (the core's `upnp_subscribers`).

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::Select;
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::treeview::{Node, TreeView};

use crate::ports::*;
use crate::ui::*;

pub const ID: &str = "shares";
const A_TREE: u32 = 200;
const A_DIALOG: u32 = 400;
const A_FORM: u32 = 500;
const BTN: u32 = 1000;

/// The line at the top of the form: the folder rule (the manager enforces it).
pub const FOLDER_RULE_HINT: &str = "Administrators can map any folder; everyone else only folders in their own home.";
pub const INTRO: &str = "Share a folder of yours with other devices on this network: browse and download, or serve a small website. Nothing is shared until you make a share and start it; it is read-only unless you allow uploads; everything stops when you sign out.";
pub const PASSWORD_HINT_TOP: &str = "A secret link is the safest choice here: anyone who has the link can open it, nobody else. A password is sent in clear over plain HTTP, so someone on the same network could read it. 'Anyone on the local network' needs no link or password.";
pub const PASSWORD_HINT_ROW: &str = "Visitors type any name and the password. The page is not encrypted, so use this only on a network you trust.";
const MODES: [&str; 2] = ["Files: browse and download", "Website: serve index.html (no list)"];

#[derive(Clone, Debug, PartialEq, Eq)]
enum Act {
    OpenFirewall,
    StopAll,
    MediaOn,
}

#[derive(Clone, Debug)]
enum FormKind {
    /// The first page of a share form (`Some(id)` when editing), then the second with the rest.
    Main(Option<String>),
    More(Option<String>, Box<ShareDraft>),
    Delete(String),
    /// The player and the item to play: the ids of the items offered, in the order of the form's choice.
    Play(Vec<String>),
}

enum Modal {
    Confirm(Dialog, Act),
    Form(ModalForm, FormKind),
}

/// One line about who may open a share and what they may do.
pub fn who(i: &ShareInfo) -> String {
    format!("{} \u{b7} {}{}", i.access.label(), if i.mode == ShareMode::Website { "website" } else if i.uploads != Uploads::ReadOnly { "files, uploads on" } else { "files, read only" }, if i.show_hidden { " \u{b7} hidden files shown" } else { "" })
}

/// The tree of the shares: a branch per share, one row per fact about it.
pub fn tree_of(rows: &[ShareInfo]) -> Vec<Node> {
    rows.iter()
        .map(|r| {
            let mut kids = vec![
                Node::leaf(&format!("{}/folder", r.id), "Folder").with_detail(&r.folder),
                Node::leaf(&format!("{}/access", r.id), "Who can open it").with_detail(r.access.label()),
                Node::leaf(&format!("{}/perm", r.id), "Visitors may").with_detail(if r.mode == ShareMode::Website { "only read the website (no uploads)" } else { Uploads::CHOICES[r.uploads.index()] }),
                Node::leaf(&format!("{}/hidden", r.id), "Hidden files (.name)").with_detail(if r.show_hidden { "are shown" } else { "stay hidden" }),
                Node::leaf(&format!("{}/expiry", r.id), "Stops after").with_detail(&match (r.running, r.left) {
                    (true, Some(l)) => left_text(l),
                    _ => EXPIRIES.iter().find(|(_, s)| *s == r.expiry_secs).map_or("never".to_string(), |(l, _)| l.to_string()),
                }),
            ];
            for (n, u) in r.urls.iter().take(4).enumerate() {
                kids.push(Node::leaf(&format!("{}/url{n}", r.id), "Address").with_detail(u));
            }
            let exp = if r.running { "running" } else { "stopped" };
            Node::branch(&r.id, &format!("{}  :{}", r.name, r.port), kids).with_detail(&format!("{exp} \u{b7} {} \u{b7} {} visitor(s)", who(r), r.clients))
        })
        .collect()
}

/// Settings -> Shared folders.
pub struct SharesPanel {
    port: Box<dyn SharesPort>,
    tree: TreeView,
    rows: Vec<ShareInfo>,
    error: Option<String>,
    msg: Option<(String, bool)>,
    modal: Option<Modal>,
    open: Option<Open>,
    /// A folder asked for by "Share this folder..." in the IDE: the form opens with it on the next frame.
    pending_folder: Option<String>,
    /// The first page of a share form, kept while the second page is open.
    stash: Option<ShareDraft>,
    /// Show the QR code of the chosen share's first address.
    qr: bool,
    cast: Cast,
}

/// What the casting buttons know: the players found, the one chosen, whether it was paused by us, the last progress line and whether a call runs.
#[derive(Default)]
struct Cast {
    players: Vec<String>,
    player: usize,
    paused: bool,
    progress: Option<String>,
    running: bool,
}

/// The most followers listed one by one under the media server's line.
const MAX_FOLLOWERS_SHOWN: usize = 4;

/// One line for the page: how many players follow the server and which (the old page's words).
pub fn followers_text(list: &[(String, String, i64)]) -> String {
    if list.is_empty() {
        return "No player follows the server for changes.".into();
    }
    let mut peers: Vec<&str> = Vec::new();
    for (p, _, _) in list {
        if !peers.contains(&p.as_str()) {
            peers.push(p);
        }
    }
    format!("{} subscription(s) from {} player(s): {}.", list.len(), peers.len(), peers.iter().take(6).cloned().collect::<Vec<_>>().join(", "))
}

impl SharesPanel {
    pub fn new(port: Box<dyn SharesPort>) -> SharesPanel {
        let mut tree = TreeView::new(A_TREE, Select::Single);
        tree.pick.searchable = false;
        let mut p = SharesPanel { port, tree, rows: Vec::new(), error: None, msg: None, modal: None, open: None, pending_folder: None, stash: None, qr: false, cast: Cast::default() };
        p.refresh();
        p
    }

    pub fn message(&self) -> Option<(&str, bool)> {
        self.msg.as_ref().map(|m| (m.0.as_str(), m.1))
    }

    pub fn rows(&self) -> &[ShareInfo] {
        &self.rows
    }

    pub fn has_dialog(&self) -> bool {
        self.modal.is_some()
    }

    /// The error the port gave when the list could not be read (shown instead of the tree).
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Open the form for a new share with `folder` filled in ("Share this folder..." in the IDE).
    pub fn share_folder(&mut self, folder: &str) {
        self.pending_folder = Some(folder.to_string());
    }

    fn ok(&mut self, t: impl Into<String>) {
        self.msg = Some((t.into(), true));
    }

    fn fail(&mut self, t: impl Into<String>) {
        self.msg = Some((t.into(), false));
    }

    fn refresh(&mut self) {
        match self.port.list() {
            Ok(r) => {
                self.error = None;
                self.rows = r;
            }
            Err(e) => {
                self.error = Some(e);
                self.rows.clear();
            }
        }
        self.tree.set_roots(tree_of(&self.rows));
    }

    /// The share the cursor is on, or in (a row below a share belongs to it).
    fn current(&self) -> Option<ShareInfo> {
        let id = self.tree.cursor_id()?;
        let id = id.split('/').next()?;
        self.rows.iter().find(|r| r.id == id).cloned()
    }

    fn buttons(&self) -> Vec<Btn> {
        let b = |l: &str, k: char, p: bool| btn(l, BTN + k as u32, p);
        let mut v = vec![b("New share\u{2026}", 'n', true), b("Start/Stop", 's', false), b("Copy link", 'c', false), b("QR", 'q', false), b("Edit", 'e', false), b("New secret", 't', false), b("Delete", 'd', false), b("Stop all", 'x', false), b("Media server", 'm', false), b("Firewall", 'f', false), b("Receive a package", 'r', false)];
        // casting needs the media server: its buttons come with it
        if self.port.media_status().is_some() {
            v.push(b("Find players", 'p', false));
            if !self.cast.players.is_empty() {
                v.extend([b("Next player", 'l', false), b("Play on player\u{2026}", 'g', false), b("Pause / resume", 'u', false), b("Back 30 s", ',', false), b("Forward 30 s", '.', false), b("Cast progress", 'i', false), b("Stop cast", 'o', false)]);
            }
        }
        v
    }

    /// The casting buttons: each makes one call to the player on the port's worker; pressing the button is the person's approval and every call is audited.
    fn cast_key(&mut self, c: char) {
        if self.cast.running {
            return self.fail("Wait until the last call to the player has finished.");
        }
        if c == 'p' {
            self.port.audit("media.cast", "look for players");
            return self.cast_go(CastJob::Find);
        }
        let n = self.cast.players.len();
        if n == 0 {
            return self.fail("Find players first (p).");
        }
        if c == 'l' {
            self.cast.player = (self.cast.player + 1) % n;
            self.cast.progress = None;
            return self.ok(format!("Player: {}.", self.cast.players[self.cast.player]));
        }
        let player = self.cast.players[self.cast.player.min(n - 1)].clone();
        if c == 'g' {
            let items = self.port.cast_items();
            if items.is_empty() {
                return self.fail("The media server has nothing to play: share a folder with audio or video and switch the media server on.");
            }
            let ids: Vec<String> = items.iter().map(|i| i.0.clone()).collect();
            let titles: Vec<String> = items.iter().map(|i| format!("{} ({})", i.1, if i.2 { "video" } else { "audio" })).collect();
            let refs: Vec<&str> = titles.iter().map(String::as_str).collect();
            let pl: Vec<&str> = self.cast.players.iter().map(String::as_str).collect();
            let f = ModalForm::new(A_FORM, "Play on a player")
                .with_note("The player fetches the file from this computer's media server on the local network. Nothing is sent anywhere else.")
                .choice("Player", &pl, self.cast.player, "")
                .choice("What to play", &refs, 0, "");
            self.modal = Some(Modal::Form(f, FormKind::Play(ids)));
            return;
        }
        self.port.audit("media.cast", &format!("{c} {player}"));
        let job = match c {
            'i' => CastJob::Progress { player },
            'o' => CastJob::Stop { player },
            'u' if self.cast.paused => CastJob::Resume { player },
            'u' => CastJob::Pause { player },
            ',' => CastJob::Jump { player, secs: -30 },
            _ => CastJob::Jump { player, secs: 30 },
        };
        self.cast_go(job);
    }

    fn cast_go(&mut self, job: CastJob) {
        match self.port.cast_start(job.clone()) {
            Ok(()) => {
                self.cast.running = true;
                self.ok(match job {
                    CastJob::Find => "Looking for players on the local network\u{2026}",
                    _ => "Asking the player\u{2026}",
                });
            }
            Err(e) => self.fail(e),
        }
    }

    /// The heartbeat: take the answer of the casting call that ended.
    fn poll_cast(&mut self) {
        let Some(r) = self.port.cast_poll() else { return };
        self.cast.running = false;
        match r {
            Ok(CastAnswer::Found(list)) => {
                self.ok(format!("Found {} player(s): {}.", list.len(), list.join(", ")));
                self.cast = Cast { players: list, ..Cast::default() };
            }
            Ok(CastAnswer::Said(t)) => {
                if t.starts_with("Paused") {
                    self.cast.paused = true;
                } else if t.starts_with("Resumed") || t.contains("is playing") {
                    self.cast.paused = false;
                }
                self.ok(t);
            }
            Ok(CastAnswer::Progress(t, _)) => {
                self.cast.progress = Some(t.clone());
                self.ok(t);
            }
            Err(e) => self.fail(e),
        }
    }

    /// Receive a package: open the package drop for ten minutes (administrators); the command to send with is copied.
    fn package_key(&mut self) {
        if !self.port.is_admin() {
            self.port.audit("settings.denied", "Shared folders");
            return self.fail("Only administrators can change this.");
        }
        match self.port.package_drop() {
            Ok(d) => {
                self.port.audit("share.package_drop", &d.port.to_string());
                self.ok(format!("Ready for 10 minutes. From the other computer: {}   (copied). Then open Store, Setup, Browser audio and video to install it.", d.how));
                if self.port.firewall_blocks(d.port) {
                    let msg = format!("The package drop is on, but the firewall blocks other computers from reaching it (port {}). Open the firewall for shared folders on your local network? Only devices on your own network can then reach your shares.", d.port);
                    self.modal = Some(Modal::Confirm(Dialog::ask(A_DIALOG, "Open the firewall?", &msg, "Open it", false), Act::OpenFirewall));
                }
            }
            Err(e) => self.fail(e),
        }
    }

    fn may_share(&mut self) -> bool {
        // anyone who may open the page may share; the manager enforces the folder rule. Nothing to refuse here.
        true
    }

    fn command(&mut self, k: char) {
        if !self.may_share() {
            return;
        }
        self.refresh();
        let cur = self.current();
        match k {
            'n' => {
                let home = self.port.home_folder();
                self.open_main(None, ShareDraft::new(&home));
            }
            's' => match cur {
                Some(i) if i.running => {
                    match self.port.stop(&i.id) {
                        Ok(()) => {
                            self.port.audit("share.stop", &i.name);
                            self.ok(format!("Stopped sharing {}.", i.name));
                        }
                        Err(e) => self.fail(e),
                    }
                }
                Some(i) => match self.port.start(&i.id) {
                    Ok(()) => {
                        self.port.audit("share.start", &format!("{} on port {}", i.name, i.port));
                        self.ok(format!("{} is shared now.", i.name));
                        // other devices reach a share only if the firewall lets them in: ask, with the consequences in plain words
                        if i.access != ShareAccess::Local && self.port.is_admin() && self.port.firewall_blocks(i.port) {
                            let msg = format!("{} is shared, but the firewall blocks other devices from reaching it (port {}). Open the firewall for shared folders on your local network? Only devices on your own network (not the internet) can then reach your shares.", i.name, i.port);
                            self.modal = Some(Modal::Confirm(Dialog::ask(A_DIALOG, "Open the firewall?", &msg, "Open it", false), Act::OpenFirewall));
                        }
                    }
                    Err(e) => self.fail(e),
                },
                None => self.fail("Make a share first (n)."),
            },
            'c' => match cur.as_ref().and_then(|i| i.urls.first().map(|u| (i, u.clone()))) {
                Some((i, u)) => {
                    self.port.audit("share.copy_link", &i.name);
                    self.ok(format!("The link of {}{}: {u}", i.name, if i.running { "" } else { " (it is stopped: press s to start it)" }));
                }
                None => self.fail("Choose a share first (Up/Down)."),
            },
            'e' => match cur.and_then(|i| self.port.draft_of(&i.id).map(|d| (i.id, d))) {
                Some((id, d)) => self.open_main(Some(id), d),
                None => self.fail("Choose a share first (Up/Down)."),
            },
            't' => match cur {
                Some(i) if i.access == ShareAccess::Token => match self.port.new_token(&i.id) {
                    Ok(()) => {
                        self.port.audit("share.new_token", &i.name);
                        self.ok("The link has a new secret; the old address stopped working. Copy the new link (c).");
                    }
                    Err(e) => self.fail(e),
                },
                Some(_) => self.fail("Only a share with a secret link has a secret to change."),
                None => self.fail("Choose a share first (Up/Down)."),
            },
            'd' => match cur {
                Some(i) => {
                    let f = ModalForm::new(A_FORM, &format!("Delete the share {}", i.name)).with_submit("Delete share").text("Type DELETE", "", "stops and removes the share; your files are not touched");
                    self.modal = Some(Modal::Form(f, FormKind::Delete(i.id)));
                }
                None => self.fail("Choose a share first (Up/Down)."),
            },
            'x' => {
                let n = self.rows.iter().filter(|r| r.running).count();
                if n == 0 {
                    self.ok("Nothing was being shared.");
                } else {
                    let msg = format!("Stop all {n} running share(s)? People who are downloading right now are cut off.");
                    self.modal = Some(Modal::Confirm(Dialog::ask(A_DIALOG, "Stop all sharing", &msg, "Stop them", true), Act::StopAll));
                }
            }
            'm' => {
                if self.port.media_status().is_some() {
                    match self.port.media_set(false) {
                        Ok(_) => {
                            self.port.audit("settings.media_server", "off");
                            self.ok("The media server is off. Players can no longer see or play your files.");
                        }
                        Err(e) => self.fail(e),
                    }
                } else {
                    let n = self.port.media_folders();
                    if n == 0 {
                        self.fail("There is no folder shared as Files to offer: make a share first (n). Websites and package drops are not offered.");
                    } else {
                        let msg = format!("Switch the media server on? TVs, phones and speakers on your local network will be able to list and play the audio and video files in {n} shared folder(s), without a password. Hidden files are not offered. It stops when you sign out.");
                        self.modal = Some(Modal::Confirm(Dialog::ask(A_DIALOG, "Media server", &msg, "Switch on", false), Act::MediaOn));
                    }
                }
            }
            'f' => self.open_firewall(true),
            'q' => {
                self.qr = !self.qr;
                if self.qr && cur.is_none() {
                    self.qr = false;
                    self.fail("Choose a share first (Up/Down).");
                }
            }
            'r' => self.package_key(),
            'p' | 'l' | 'g' | 'u' | ',' | '.' | 'i' | 'o' => self.cast_key(k),
            _ => {}
        }
        self.refresh();
    }

    /// Switch the Shared folders preset on (the firewall keeps it at once, it only opens); `go` shows the Firewall page afterwards.
    fn open_firewall(&mut self, go: bool) {
        if !self.port.is_admin() {
            self.port.audit("settings.denied", "Shared folders");
            return self.fail("Only administrators can change this.");
        }
        match self.port.open_firewall_for_shares() {
            Ok(kept) => {
                self.port.audit("firewall.preset", "shares on, from Shared folders");
                if go {
                    self.open = Some(Open::Tab("firewall".into()));
                }
                self.ok(if kept { "Opened the firewall for shared folders. It stays open until you close it." } else { "Opened the firewall for shared folders. Choose Keep within 60 seconds on the Firewall page, or it goes back." });
            }
            Err(e) => self.fail(format!("Not applied: {e}")),
        }
    }

    fn open_main(&mut self, id: Option<String>, d: ShareDraft) {
        let edit = id.is_some();
        let f = ModalForm::new(A_FORM, if edit { "Edit shared folder" } else { "Share a folder on the network" })
            .with_note(FOLDER_RULE_HINT)
            .with_submit("Next")
            .text("Name", &d.name, "shown to visitors; letters, digits, space - _ .")
            .path("Folder", &d.folder, "full path of the folder, for example one in your home folder")
            .choice("Show it as", &MODES, usize::from(d.mode == ShareMode::Website), "")
            .choice("Who can open it", &ShareAccess::CHOICES, d.access.index(), PASSWORD_HINT_ROW)
            .secret("Password (password mode only)", if edit { "8 or more characters; leave empty to keep the current one" } else { "8 or more characters" })
            .text("Type OPEN to confirm", if d.access == ShareAccess::Open { "OPEN" } else { "" }, "only when you chose 'Anyone on the local network': then everyone on this network can see these files")
            .choice("Visitors may", &Uploads::CHOICES, d.uploads.index(), "");
        self.modal = Some(Modal::Form(f, FormKind::Main(id)));
        self.stash = Some(d);
    }

    fn more_form(&self, d: &ShareDraft) -> ModalForm {
        let mut lan = vec!["all network interfaces".to_string()];
        lan.extend(self.port.lan_addresses());
        let lan_refs: Vec<&str> = lan.iter().map(String::as_str).collect();
        let exp: Vec<&str> = EXPIRIES.iter().map(|(l, _)| *l).collect();
        ModalForm::new(A_FORM, "More about this share")
            .with_submit("Save")
            .number("Largest upload (MB)", &d.max_upload_mb.to_string(), Some(1.0), Some(512.0), "1 to 512; uploads are kept in memory while they arrive")
            .choice("Hidden files (.name)", &["stay hidden", "are shown"], usize::from(d.show_hidden), "")
            .choice("Stops after", &exp, EXPIRIES.iter().position(|(_, s)| *s == d.expiry_secs).unwrap_or(1), "")
            .choice("Listen on", &lan_refs, lan.iter().position(|a| *a == d.bind).unwrap_or(0), "")
            .text("Port", &if d.port == 0 { String::new() } else { d.port.to_string() }, "empty: the next free one from 8081; it stays the same for this share")
            .choice("After I sign out", &["it stops", "it starts again when I sign in"], usize::from(d.keep_running), "")
    }

    fn submit(&mut self, kind: FormKind, f: &ModalForm) -> Result<Option<(ModalForm, FormKind)>, String> {
        match kind {
            FormKind::Main(id) => {
                let mut d = self.stash.take().unwrap_or_else(|| ShareDraft::new(""));
                d.name = f.value(0);
                d.folder = f.value(1);
                d.mode = if f.choice_of(2) == 1 { ShareMode::Website } else { ShareMode::Files };
                d.access = ShareAccess::of(f.choice_of(3));
                d.password = f.raw(4);
                d.confirm_open = f.value(5) == "OPEN";
                d.uploads = Uploads::of(f.choice_of(6));
                if d.name.is_empty() {
                    self.stash = Some(d);
                    return Err("Give the share a name.".into());
                }
                if d.access == ShareAccess::Open && !d.confirm_open {
                    self.stash = Some(d);
                    return Err("Type OPEN to confirm that everyone on this network can see these files.".into());
                }
                let next = self.more_form(&d);
                Ok(Some((next, FormKind::More(id, Box::new(d)))))
            }
            FormKind::More(id, mut d) => {
                let mb = f.number_of(0).map(|n| n as u64).filter(|n| (1..=512).contains(n)).ok_or("The largest upload is a whole number of megabytes (1 to 512).")?;
                d.max_upload_mb = mb;
                d.show_hidden = f.choice_of(1) == 1;
                d.expiry_secs = EXPIRIES.get(f.choice_of(2)).map_or(86400, |(_, s)| *s);
                let mut lan = vec!["all".to_string()];
                lan.extend(self.port.lan_addresses());
                d.bind = lan.get(f.choice_of(3)).cloned().unwrap_or_else(|| "all".into());
                d.port = match f.value(4).as_str() {
                    "" => 0,
                    t => t.parse::<u16>().ok().filter(|p| *p >= 1024).ok_or("The port is a number from 1024 to 65535.")?,
                };
                d.keep_running = f.choice_of(5) == 1;
                match id {
                    None => {
                        let new = self.port.create(&d)?;
                        self.port.audit("share.create", &format!("{} ({}, {})", d.name, d.access.label(), Uploads::CHOICES[d.uploads.index()]));
                        let port = self.port.list().ok().and_then(|l| l.into_iter().find(|s| s.id == new)).map(|s| s.port).unwrap_or(0);
                        self.ok(format!("Made the share {}. It is stopped: choose it and press s to start sharing (port {port}).", d.name));
                    }
                    Some(id) => {
                        self.port.update(&id, &d)?;
                        self.port.audit("share.edit", &d.name);
                        self.ok(format!("Saved {}.", d.name));
                    }
                }
                Ok(None)
            }
            FormKind::Play(ids) => {
                let n = self.cast.players.len();
                let player = self.cast.players.get(f.choice_of(0)).cloned().ok_or("Choose a player.")?;
                let item = ids.get(f.choice_of(1)).cloned().ok_or("Choose what to play.")?;
                if n == 0 {
                    return Err("Find players first.".into());
                }
                self.cast.player = f.choice_of(0);
                self.port.audit("media.cast", &format!("play {item} on {player}"));
                self.cast_go(CastJob::Play { player, item });
                Ok(None)
            }
            FormKind::Delete(id) => {
                if f.value(0) != "DELETE" {
                    return Err("Type DELETE exactly to remove the share.".into());
                }
                let name = self.rows.iter().find(|r| r.id == id).map(|r| r.name.clone()).unwrap_or_default();
                self.port.delete(&id)?;
                self.port.audit("share.delete", &name);
                self.ok("The share is removed.");
                Ok(None)
            }
        }
    }

    fn modal_event(&mut self, ev: &UiEvent) {
        let Some(m) = self.modal.take() else { return };
        match m {
            Modal::Confirm(mut d, act) => {
                let r = match ev {
                    UiEvent::Key(k) => d.key(*k),
                    UiEvent::Action(a) => d.action(*a),
                    // a long message scrolls like any body: the wheel, a trackpad, a finger and the bar
                    UiEvent::Wheel(n) => {
                        d.wheel(*n);
                        DialogEvent::None
                    }
                    UiEvent::Gesture(g) => {
                        d.gesture(g);
                        DialogEvent::None
                    }
                    UiEvent::Pointer(p) => {
                        d.pointer(p);
                        DialogEvent::None
                    }
                    _ => DialogEvent::None,
                };
                match r {
                    DialogEvent::None | DialogEvent::Button(_) => self.modal = Some(Modal::Confirm(d, act)),
                    DialogEvent::Cancel => {}
                    // the Material confirm answers `confirm` or `cancel` (F-SDK-811)
                    DialogEvent::Answer(id) if id != "confirm" => {}
                    DialogEvent::Answer(_) => match act {
                        Act::OpenFirewall => self.open_firewall(false),
                        Act::StopAll => {
                            let n = self.port.stop_all();
                            self.port.audit("share.stop_all", &n.to_string());
                            self.ok(if n == 0 { "Nothing was being shared.".to_string() } else { format!("Stopped {n} share(s). Nothing is shared now.") });
                        }
                        Act::MediaOn => match self.port.media_set(true) {
                            Ok(m) => {
                                self.port.audit("settings.media_server", "on");
                                self.ok(m);
                            }
                            Err(e) => self.fail(e),
                        },
                    },
                }
            }
            Modal::Form(mut f, kind) => {
                let r = match ev {
                    UiEvent::Key(k) => f.key(*k),
                    UiEvent::Action(a) => f.action(*a),
                    UiEvent::Text(t) => f.text_in(t),
                    UiEvent::Wheel(n) => {
                        f.wheel(*n);
                        iyakki_ui_sdk::modalform::FormEvent::None
                    }
                    _ => FormEvent::None,
                };
                match r {
                    FormEvent::Cancel => {
                        self.stash = None;
                        f.clear_secrets();
                    }
                    FormEvent::Submit => match self.submit(kind.clone(), &f) {
                        Ok(Some((next, k))) => {
                            f.clear_secrets();
                            self.modal = Some(Modal::Form(next, k));
                        }
                        Ok(None) => f.clear_secrets(),
                        Err(e) => {
                            f.set_error(Some(&e));
                            self.modal = Some(Modal::Form(f, kind));
                        }
                    },
                    _ => self.modal = Some(Modal::Form(f, kind)),
                }
            }
        }
    }

    /// What a chat tool of the old page does, over the port. `args` is the JSON text of the arguments; the core asks the person first for the
    /// tools whose spec says `ask`.
    pub fn call_tool(&mut self, name: &str, args: &str) -> Result<String, String> {
        let a = Args::parse(args)?;
        self.refresh();
        let find = |rows: &[ShareInfo], a: &Args| -> Result<ShareInfo, String> {
            let key = a.str("share").ok_or("name the share")?;
            rows.iter().find(|r| r.id == key || r.name.eq_ignore_ascii_case(key)).cloned().ok_or_else(|| format!("there is no share called {key}"))
        };
        match name {
            "share_list" => Ok(if self.rows.is_empty() { "No shares yet.".to_string() } else { self.rows.iter().map(|r| format!("{} (port {}, {}, {})", r.name, r.port, if r.running { "running" } else { "stopped" }, who(r))).collect::<Vec<_>>().join("; ") }),
            "media_server_status" => Ok(match self.port.media_status() {
                Some((port, n)) => format!("The media server is on (port {port}, {n} audio and video files)."),
                None => "The media server is off.".into(),
            }),
            "media_server_set" => {
                let on = a.bool("on").ok_or("say on: true or false")?;
                let r = self.port.media_set(on)?;
                self.port.audit("settings.media_server", if on { "on" } else { "off" });
                Ok(r)
            }
            "share_create" => {
                let mut d = ShareDraft::new(a.str("folder").ok_or("give the folder")?);
                if let Some(n) = a.str("name") {
                    d.name = n.to_string();
                }
                d.access = match a.str("access").unwrap_or("link") {
                    "link" | "token" => ShareAccess::Token,
                    "local" => ShareAccess::Local,
                    "open" => ShareAccess::Open,
                    _ => return Err("a password is set on the Shared folders page, not by a tool: use access link, local or open".into()),
                };
                d.confirm_open = a.bool("confirm_open").unwrap_or(false);
                d.uploads = if a.bool("upload").unwrap_or(false) { Uploads::Upload } else { Uploads::ReadOnly };
                let id = self.port.create(&d)?;
                self.port.audit("share.create", &format!("{} (chat)", d.name));
                self.refresh();
                Ok(format!("Made the share {} ({id}). It is stopped.", d.name))
            }
            "share_start" => {
                let s = find(&self.rows, &a)?;
                self.port.start(&s.id)?;
                self.port.audit("share.start", &format!("{} (chat)", s.name));
                Ok(format!("{} is shared now.", s.name))
            }
            "share_stop" => {
                let s = find(&self.rows, &a)?;
                self.port.stop(&s.id)?;
                self.port.audit("share.stop", &format!("{} (chat)", s.name));
                Ok(format!("Stopped sharing {}.", s.name))
            }
            "share_delete" => {
                let s = find(&self.rows, &a)?;
                self.port.delete(&s.id)?;
                self.port.audit("share.delete", &format!("{} (chat)", s.name));
                Ok(format!("The share {} is removed.", s.name))
            }
            other => Err(format!("{other} is not a tool of this page.")),
        }
    }

    fn draw_page(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let th = cx.colors();
        let m = cx.metrics();
        let (w, h) = c.size();
        let pad = m.gap(Space::Md);
        let body = Rect::new(pad, pad, (w - 2.0 * pad).max(0.0), (h - 2.0 * pad).max(0.0));
        let gap = m.gap(Space::Sm);
        let btns = self.buttons();
        let bh = buttons_height(c, &m, body.w, &btns).min(body.h * 0.4);
        let mut lines: Vec<(String, Ink)> = vec![(INTRO.into(), Ink::Muted), (PASSWORD_HINT_TOP.into(), Ink::Muted)];
        lines.push(match self.port.media_status() {
            Some((port, n)) => (format!("Media server: on (port {port}, {n} audio and video files). m switches it off."), Ink::Good),
            None => ("Media server: off. m offers the audio and video of your shared folders to TVs and players on this network.".into(), Ink::Muted),
        });
        if self.port.media_status().is_some() {
            let list = self.port.media_followers();
            lines.push((followers_text(&list), Ink::Muted));
            for (peer, service, left) in list.iter().take(MAX_FOLLOWERS_SHOWN) {
                lines.push((format!("{peer} follows {service} ({} min left)", (left + 59) / 60), Ink::Muted));
            }
        }
        let running = self.rows.iter().filter(|r| r.running).count();
        if running > 0 {
            lines.push((format!("{running} share(s) running now. 'Stop all' (x) closes them at once."), Ink::Warn));
        }
        if let Some(e) = &self.error {
            lines.push((e.clone(), Ink::Bad));
        } else if self.rows.is_empty() {
            lines.push(("No shares yet. Press n to share a folder.".into(), Ink::Muted));
        }
        if let Some(r) = self.current() {
            if let Some(e) = &r.error {
                lines.push((e.clone(), Ink::Bad));
            } else if r.running && r.access != ShareAccess::Local && self.port.firewall_blocks(r.port) {
                lines.push((format!("The firewall blocks port {} from the network, so other devices cannot open this share. Press f to open the shared-folder ports to the local network.", r.port), Ink::Warn));
            } else if r.access == ShareAccess::Password {
                lines.push((PASSWORD_HINT_ROW.into(), Ink::Muted));
            }
        }
        if let Some((t, good)) = &self.msg {
            lines.push((t.clone(), if *good { Ink::Good } else { Ink::Bad }));
        }
        if !self.cast.players.is_empty() {
            let p = &self.cast.players[self.cast.player.min(self.cast.players.len() - 1)];
            lines.push((format!("Player: {p}{}. {}", if self.cast.paused { " (paused)" } else { "" }, self.cast.progress.clone().unwrap_or_default()), Ink::Muted));
        }
        let head_max = ((body.h - bh) * 0.45).max(0.0);
        let used = text_block(c, th, &m, Rect::new(body.x, body.y, body.w, head_max), &lines, TypeRole::Small);
        let mut top = body.y + used + gap;
        if self.qr {
            if let Some(q) = self.current().and_then(|r| self.port.qr_of(&r.id)) {
                top += draw_qr(c, th, &m, Rect::new(body.x, top, body.w, (body.bottom() - bh - gap - top).max(0.0) * 0.6), &q) + gap;
            }
        }
        let list = Rect::new(body.x, top, body.w, (body.bottom() - bh - gap - top).max(0.0));
        if list.h >= m.min_target() * 3.0 && self.error.is_none() {
            self.tree.draw(c, th, &m, list);
        }
        draw_buttons(c, th, &m, Rect::new(body.x, body.bottom() - bh, body.w, bh), &btns);
        match &self.modal {
            Some(Modal::Confirm(d, _)) => d.draw(c, th, &m, Rect::new(0.0, 0.0, w, h)),
            Some(Modal::Form(f, _)) => f.draw(c, th, &m, Rect::new(0.0, 0.0, w, h)),
            None => {}
        }
    }
}

/// The QR code: dark modules on a light square with a quiet zone, whole modules so every edge stays sharp; returns the height used.
fn draw_qr(c: &mut dyn Canvas, th: &iyakki_ui_sdk::theme::Theme, m: &iyakki_ui_sdk::size::Metrics, area: Rect, q: &Qr) -> f32 {
    use iyakki_ui_sdk::canvas::{Hit, Role};
    const QUIET: f32 = 2.0;
    let luma = |c: [u8; 4]| 0.299 * f32::from(c[0]) + 0.587 * f32::from(c[1]) + 0.114 * f32::from(c[2]);
    let (dark, light) = if luma(th.text) < luma(th.bg_top) { (th.text, th.bg_top) } else { (th.bg_top, th.text) };
    let cells = q.size as f32 + 2.0 * QUIET;
    let module = (area.w.min(area.h) / cells).min(m.min_target() / 2.0).floor();
    if module < 1.0 {
        return 0.0;
    }
    let side = cells * module;
    c.rect(Rect::new(area.x, area.y, side, side), light);
    for qy in 0..q.size {
        for qx in 0..q.size {
            if q.bits.get(qy * q.size + qx).copied().unwrap_or(false) {
                c.rect(Rect::new(area.x + (qx as f32 + QUIET) * module, area.y + (qy as f32 + QUIET) * module, module, module), dark);
            }
        }
    }
    c.hit(Rect::new(area.x, area.y, side, side), Hit::new(0, "QR code of the link".to_string(), Role::Image));
    side
}

impl SettingsPanel for SharesPanel {
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Shared folders".into()
    }

    fn area(&self) -> &'static str {
        crate::AREA
    }

    fn group(&self) -> &'static str {
        crate::GROUP
    }

    fn keywords(&self) -> &'static str {
        crate::keywords_of(ID)
    }

    fn gate(&self) -> Gate {
        // The old page also showed for a person whose policy allows the IDE or the editor; the host applies that rule (the gate has no policy).
        Gate::EVERYONE
    }

    fn port(&self) -> &'static str {
        "SharesPort"
    }

    fn summary(&self) -> Option<String> {
        let running = self.rows.iter().filter(|r| r.running).count();
        Some(format!("{} share(s), {running} running", self.rows.len()))
    }

    fn deep_links(&self) -> &'static [&'static str] {
        &["share:"]
    }

    fn open_item(&mut self, item: &str) {
        if let Some(folder) = item.strip_prefix("share:") {
            self.share_folder(folder);
        }
    }

    fn take_open(&mut self) -> Option<Open> {
        self.open.take()
    }

    fn tool_specs(&self) -> Vec<ToolSpec> {
        let none = r#"{"type":"object","properties":{}}"#;
        let share = r#"{"type":"object","properties":{"share":{"type":"string"}},"required":["share"]}"#;
        vec![
            ToolSpec::new("share_list", "List the shared folders: name, port, whether it runs and who can open it.", none, false),
            ToolSpec::new("media_server_status", "Say whether the media server (TVs and players on the local network) is on.", none, false),
            ToolSpec::new("share_create", "Share a folder over HTTP on the local network (stopped until started). The card shows who can open it. access is link, local or open.", r#"{"type":"object","properties":{"folder":{"type":"string"},"name":{"type":"string"},"access":{"type":"string"},"upload":{"type":"boolean"},"confirm_open":{"type":"boolean"}},"required":["folder"]}"#, true),
            ToolSpec::new("share_start", "Start sharing a share made earlier. Sharing makes files reachable from the network, so it always asks.", share, true),
            ToolSpec::new("share_stop", "Stop sharing a share.", share, true),
            ToolSpec::new("share_delete", "Stop and remove a share (the files are not touched).", share, true),
            ToolSpec::new("media_server_set", "Switch the media server on or off. On lets every player on the local network list and play the shared audio and video.", r#"{"type":"object","properties":{"on":{"type":"boolean"}},"required":["on"]}"#, true),
        ]
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if self.modal.is_some() {
            self.modal_event(ev);
            self.refresh();
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Action(a) if *a >= BTN => {
                if let Some(k) = char::from_u32(*a - BTN) {
                    self.command(k);
                }
            }
            UiEvent::Action(a) if self.tree.owns(*a) => {
                self.tree.action(*a);
            }
            UiEvent::Key(UiKey::Char(k)) => self.command(*k),
            UiEvent::Key(UiKey::Delete) => self.command('d'),
            UiEvent::Key(k) => {
                self.tree.key(*k);
            }
            UiEvent::Wheel(n) => self.tree.wheel(*n),
            // a finger dragging the shares
            UiEvent::Gesture(g) => {
                self.tree.gesture(g);
            }
            _ => {}
        }
        let _ = self.tree.take_activated();
        if matches!(ev, UiEvent::Tick) {
            self.poll_cast();
        }
        Flow::Stay
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        if let Some(f) = self.pending_folder.take() {
            self.open_main(None, ShareDraft::new(&f));
        }
        self.refresh();
        self.draw_page(c, cx);
    }
}
