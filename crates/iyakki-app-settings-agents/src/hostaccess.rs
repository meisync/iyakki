//! Settings -> Host access as a `SettingsPanel` (deep link `tab:hostaccess`): the folders of the host computer shared with this account (window mode), what each one
//! allows, its size and whether it can be reached, and the actions on one: share a folder read-only, switch it to read-write, make it a copy, unlink it (each of
//! the last two asked first), import files, and the audit trail of everything done with host files. Where host files do not exist the page says so and why.
//! The path is typed into a form and the port checks it (inside the home folder, not hidden); F-SDK-9700 adds a chooser over the host computer's own files
//! (`f` a folder to share, `o` a folder to import, `p` a file to import: the SDK `PathField` over the port's [`HostAccessPort::host_files`]), and F-SDK-9701 a
//! plan before any copy (how many files, how big, which are already in the account), the copy on the port's worker with a progress bar read at each heartbeat, and
//! the choice to keep both or replace. A port that cannot plan (`can_plan` false) keeps the direct import. To remove the slice: delete `hostcopy_tests.rs`, the
//! `chooser`, `job` and `Plan` parts here and the F-SDK-9700 and F-SDK-9701 section of the port.
//!
//! Keys: Up and Down choose; `a` add a folder, `i` import, `m` change mode, `c` convert to a copy, `u` unlink, `l` the audit trail, `f` choose a folder to share,
//! `o` choose a folder to import, `p` choose a file to import. Esc leaves.

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::tokens::Space;

use crate::draw::{Ink, Tone};
use crate::kit::{Frame, Got, A_FORM};
use crate::ports::{CopyProgress, HostAccessPort, ImportPlan, Mount, Overwrite};
use iyakki_settings_panel::pick::PICK_BASE;
use iyakki_ui_sdk::canvas::{Hit, Role};
use iyakki_ui_sdk::files::{join, FilesPort};
use iyakki_ui_sdk::pathfield::{PathEvent, PathField, PickMode};
use crate::{AREA, GROUP};

/// The words the search finds the page by (the old `Tab::keywords`).
pub const KEYWORDS: &str = "host files folders share import export drag drop computer home read-only link copy unplugged audit";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Row(usize),
    Add,
    Import,
    Mode,
    Convert,
    ConvertYes,
    Unlink,
    UnlinkYes,
    Trail,
    /// F-SDK-9700: the chooser over the host computer's files, for a folder to share, a folder to import or a file to import.
    ChooseShare,
    ChooseImport,
    ChooseImportFile,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum FormKind {
    Add,
    Import,
    /// F-SDK-9701: the plan of a copy: the path, the share to end afterwards (a convert) and how many files the plan lists.
    Plan(String, Option<String>, usize),
}

/// What the chooser was opened for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Then {
    Share,
    Import,
}

/// The open chooser over the host computer's files (F-SDK-9700).
struct Chooser {
    field: PathField,
    port: Box<dyn FilesPort>,
    then: Then,
}

/// A copy that runs on the port's worker (F-SDK-9701).
struct Job {
    total: usize,
    done: usize,
    on_exists: Overwrite,
    /// The share to end once the copy worked (a convert to a copy).
    convert: Option<String>,
}

pub struct HostAccessPanel {
    port: Box<dyn HostAccessPort>,
    fr: Frame<Act, FormKind>,
    trail: bool,
    target: Option<String>,
    chooser: Option<Chooser>,
    job: Option<Job>,
    /// The words of the plan form that is open (what is copied, what is already there).
    plan_note: String,
}

impl HostAccessPanel {
    pub fn new(port: Box<dyn HostAccessPort>) -> HostAccessPanel {
        HostAccessPanel { port, fr: Frame::new(), trail: false, target: None, chooser: None, job: None, plan_note: String::new() }
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.fr.status()
    }

    pub fn asking(&self) -> Option<String> {
        self.fr.ask_text()
    }

    pub fn trail_open(&self) -> bool {
        self.trail
    }

    /// Whether the chooser over the host computer's files is open.
    pub fn choosing(&self) -> bool {
        self.chooser.is_some()
    }

    /// Whether a copy is running.
    pub fn copying(&self) -> bool {
        self.job.is_some()
    }

    /// The words of the plan the last plan form showed.
    pub fn plan_note(&self) -> &str {
        &self.plan_note
    }

    /// Whether a form is open.
    pub fn form_open(&self) -> bool {
        self.fr.form_open()
    }

    /// The text of field `i` of the open form (empty when none is open).
    pub fn form_value(&self, i: usize) -> String {
        self.fr.form_ref().map(|f| f.value(i)).unwrap_or_default()
    }

    /// The forms, one place each so the chooser and the keys open the same ones.
    fn share_form(&mut self, path: &str) {
        self.fr.open_form(ModalForm::new(A_FORM, "Share a folder of this computer").text("Folder", path, "inside your home folder, for example Documents").text("Name (optional)", "", "how it is listed: host:<name>").with_note("It is shared read-only. Hidden folders and everything outside your home folder stay out of reach."), FormKind::Add);
    }

    fn import_form(&mut self, path: &str) {
        self.fr.open_form(ModalForm::new(A_FORM, "Import files into your account").text("File or folder", path, "inside your home folder").with_note("Import copies the files into your account; the originals stay where they are."), FormKind::Import);
    }

    /// Open the chooser over the host computer's files (F-SDK-9700); with no files to choose from the page says to type the path.
    fn choose(&mut self, folder: bool, then: Then) {
        let Some(mut port) = self.port.host_files() else { return self.fr.fail("There are no host files to choose from here: type the path.") };
        let mut field = PathField::new(PICK_BASE, if folder { "Folder of this computer" } else { "File of this computer" }, if folder { PickMode::Folder } else { PickMode::File });
        field.open(port.as_mut());
        self.chooser = Some(Chooser { field, port, then });
    }

    /// An event for the open chooser; true when it took it. A choice closes the chooser and opens the form for it with the full path in the field.
    fn feed_chooser(&mut self, ev: &UiEvent) -> bool {
        let Some(c) = self.chooser.as_mut() else { return false };
        let r = match ev {
            UiEvent::Key(k) => c.field.key(*k, c.port.as_mut()),
            UiEvent::Text(t) => {
                c.field.text(t);
                PathEvent::None
            }
            UiEvent::Action(x) if c.field.owns(*x) => c.field.action(*x, c.port.as_mut()),
            UiEvent::Wheel(n) => {
                c.field.wheel(*n);
                PathEvent::None
            }
            UiEvent::Gesture(g) => {
                c.field.gesture(g);
                PathEvent::None
            }
            _ => PathEvent::None,
        };
        let then = c.then;
        if let PathEvent::Changed(rel) = r {
            self.chooser = None;
            let home = self.port.home();
            let full = if rel.is_empty() { home } else { join(home.trim_end_matches('/'), &rel) };
            match then {
                Then::Share => self.share_form(&full),
                Then::Import => self.import_form(&full),
            }
            return true;
        }
        if !c.field.is_open() {
            self.chooser = None;
        }
        true
    }

    /// Show what copying `path` would do and ask what to do with files that are already there; nothing is copied yet. `Err` is the reason in words.
    fn plan_form(&mut self, path: &str, convert: Option<String>) -> Result<(), String> {
        let plan: ImportPlan = self.port.plan(path)?;
        if plan.files == 0 {
            let why = if plan.refused.is_empty() { String::new() } else { format!(" {}", plan.refused.join(" ")) };
            self.fr.fail(format!("Nothing to copy from {path}.{why}"));
            return Ok(());
        }
        let mut note = format!("{} file{} ({}): {}.", plan.files, if plan.files == 1 { "" } else { "s" }, plan.size, plan.sample.iter().take(5).cloned().collect::<Vec<_>>().join(", "));
        if !plan.conflicts.is_empty() {
            note.push_str(&format!(" These are already in your account: {}.", plan.conflicts.iter().take(5).cloned().collect::<Vec<_>>().join(", ")));
        }
        note.push_str(" Nothing is replaced unless you choose Replace. The originals stay on the computer.");
        self.plan_note = note.clone();
        let title = if convert.is_some() { "Convert to a copy" } else { "Copy these files into your account" };
        self.fr.open_form(ModalForm::new(A_FORM, title).with_note(&note).choice("If a file is already there", &["Keep both", "Replace"], 0, "Keep both adds a number to the new name").with_submit("Copy"), FormKind::Plan(path.to_string(), convert, plan.files));
        Ok(())
    }

    /// At each heartbeat: read how far the copy is and, when it has ended, say how it went (and end the share of a convert only after a good copy).
    fn poll(&mut self) {
        let Some(job) = self.job.as_mut() else { return };
        let Some(CopyProgress { done, total, finished }) = self.port.copy_progress() else {
            self.job = None;
            return self.fr.fail("The copy stopped without an answer.");
        };
        job.done = done;
        job.total = total;
        match finished {
            None => self.fr.ok(format!("Copying {done} of {total} files ({}%).", done * 100 / total.max(1))),
            Some(Err(e)) => {
                self.job = None;
                self.fr.fail(e);
            }
            Some(Ok(msg)) => {
                let (convert, on_exists) = (job.convert.clone(), job.on_exists);
                self.job = None;
                self.port.audit("host.import", &format!("{total} files ({})", if on_exists == Overwrite::Replace { "replaced" } else { "kept both" }));
                match convert {
                    None => self.fr.ok(msg),
                    Some(n) => match self.port.unlink(&n) {
                        Ok(()) => {
                            self.port.audit("host.mount.remove", &format!("host:{n} (converted to a copy)"));
                            self.fr.ok(format!("host:{n} is now a copy inside your account."));
                        }
                        Err(e) => self.fr.fail(format!("The files were copied but the folder is still shared: {e}")),
                    },
                }
            }
        }
    }

    /// The bar of a running copy, under the status line, named for a screen reader.
    fn bar(&self, c: &mut dyn Canvas, ink: Ink, y: f32, w: f32) -> f32 {
        let Some(j) = &self.job else { return y };
        let pct = j.done * 100 / j.total.max(1);
        let h = ink.m.gap(Space::Md);
        let track = Rect::new(0.0, y, w, h);
        c.rrect(track, h / 2.0, ink.th.card);
        c.rrect(Rect::new(0.0, y, (w * pct as f32 / 100.0).max(h.min(w)), h), h / 2.0, ink.th.ok);
        c.hit(track, Hit::new(0, format!("Copy progress: {pct} percent"), Role::Text));
        y + h + ink.m.gap(Space::Sm)
    }

    fn mount(&mut self) -> Option<Mount> {
        let m = self.port.mounts();
        let r = m.get(self.fr.sel.min(m.len().saturating_sub(1))).cloned();
        if r.is_none() {
            self.fr.fail("No folder is shared. Press a to share one (read-only), or i to import files.");
        }
        r
    }

    fn act(&mut self, a: Act) {
        if let Act::Row(i) = a {
            self.fr.sel = i;
            return;
        }
        if !self.port.enabled() {
            return;
        }
        match a {
            Act::Add => self.share_form(""),
            Act::Import => self.import_form(""),
            Act::ChooseShare => self.choose(true, Then::Share),
            Act::ChooseImport => self.choose(true, Then::Import),
            Act::ChooseImportFile => self.choose(false, Then::Import),
            Act::Trail => self.trail = !self.trail,
            Act::Mode => {
                let Some(m) = self.mount() else { return };
                let to = !m.write;
                match self.port.set_write(&m.name, to) {
                    Ok(()) => {
                        self.port.audit("host.mount.mode", &format!("host:{} {}", m.name, if to { "read-write" } else { "read-only" }));
                        self.fr.ok(format!("host:{} is now {}.", m.name, if to { "read-write: changes are made on the computer" } else { "read-only" }));
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::Convert if self.port.can_plan() => {
                let Some(m) = self.mount() else { return };
                if self.job.is_some() {
                    return self.fr.fail("A copy is running: wait for it to end.");
                }
                if let Err(e) = self.plan_form(&m.path, Some(m.name)) {
                    self.fr.fail(e);
                }
            }
            Act::Convert => {
                let Some(m) = self.mount() else { return };
                self.fr.ask(Act::ConvertYes, "Convert to a copy", &format!("Copy everything in host:{} into your account and stop sharing the folder? The original stays on the computer.", m.name), "Copy", false);
                self.target = Some(m.name);
            }
            Act::Unlink => {
                let Some(m) = self.mount() else { return };
                self.fr.ask(Act::UnlinkYes, "Unlink", &format!("Stop sharing host:{}? Access ends at once; the folder itself is not touched.", m.name), "Unlink", true);
                self.target = Some(m.name);
            }
            Act::ConvertYes => {
                let Some(n) = self.target.take() else { return };
                match self.port.convert_to_copy(&n) {
                    Ok(()) => {
                        self.port.audit("host.mount.remove", &format!("host:{n} (converted to a copy)"));
                        self.fr.ok(format!("host:{n} is now a copy inside your account."));
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::UnlinkYes => {
                let Some(n) = self.target.take() else { return };
                match self.port.unlink(&n) {
                    Ok(()) => {
                        self.port.audit("host.mount.remove", &format!("host:{n}"));
                        self.fr.ok(format!("host:{n} is no longer shared."));
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::Row(_) => {}
        }
    }

    fn submit(&mut self, k: FormKind, f: ModalForm) {
        if let FormKind::Plan(path, convert, files) = k.clone() {
            // the plan was read and the person chose what to do with a file that is already there: start the copy on the port's worker
            if self.job.is_some() {
                return self.fr.refuse(k, f, "A copy is running: wait for it to end.");
            }
            let on_exists = if f.choice_of(0) == 1 { Overwrite::Replace } else { Overwrite::KeepBoth };
            return match self.port.copy_start(&path, on_exists) {
                Ok(()) => {
                    self.job = Some(Job { total: files, done: 0, on_exists, convert });
                    self.fr.ok(format!("Copying 0 of {files} files (0%)."));
                }
                Err(e) => self.fr.refuse(k, f, &e),
            };
        }
        let path = f.value(0).trim().to_string();
        let name = if k == FormKind::Add { f.value(1).trim().to_string() } else { String::new() };
        if path.is_empty() {
            return self.fr.refuse(k, f, "Write the folder.");
        }
        match k {
            FormKind::Plan(..) => {}
            FormKind::Add => match self.port.share(&path, &name) {
                Ok(m) => {
                    self.port.audit("host.mount.add", &format!("host:{} {} read-only", m.name, m.path));
                    self.fr.ok(format!("host:{} is shared read-only.", m.name));
                }
                Err(e) => self.fr.refuse(k, f, &e),
            },
            FormKind::Import if self.port.can_plan() => match self.plan_form(&path, None) {
                Ok(()) => {}
                Err(e) => self.fr.refuse(k, f, &e),
            },
            FormKind::Import => match self.port.import(&path) {
                Ok(n) => {
                    self.port.audit("host.import", &format!("{n} files"));
                    self.fr.ok(format!("Imported {n} file{}.", if n == 1 { "" } else { "s" }));
                }
                Err(e) => self.fr.refuse(k, f, &e),
            },
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        if !self.port.enabled() {
            let y = ink.section(c, 0.0, 0.0, w, "Not available here");
            return ink.para(c, 0.0, y, w, &self.port.unavailable_text(), TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        let mut y = ink.status(c, 0.0, 0.0, w, &self.fr.status_clone());
        y = self.bar(c, ink, y, w);
        y = ink.section(c, 0.0, y, w, "What you are allowing");
        for l in [format!("Host files lets IYAKKI use files from the computer this window runs on ({}), only what you choose:", self.port.home()), "Import copies files into your account. A shared folder is read in place, read-only unless you turn writing on.".to_string(), "Hidden folders and everything outside your home folder stay out of reach. Stopping a share ends access at once.".to_string()] {
            y = ink.para(c, 0.0, y, w, &l, TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
        let mut b: Vec<(String, u32, bool)> = Vec::new();
        for (l, a, p) in [("Add folder", Act::Add, true), ("Import files", Act::Import, false), ("Choose folder to share", Act::ChooseShare, false), ("Choose folder to import", Act::ChooseImport, false), ("Choose file to import", Act::ChooseImportFile, false), ("Change mode", Act::Mode, false), ("Convert to copy", Act::Convert, false), ("Unlink", Act::Unlink, false), (if self.trail { "Show folders" } else { "Audit trail" }, Act::Trail, false)] {
            let id = self.fr.reg(a);
            b.push((l.into(), id, p));
        }
        y = ink.buttons(c, 0.0, y, w, &b);
        if self.trail {
            y = ink.section(c, 0.0, y, w, "Audit trail: host files");
            let lines: Vec<String> = self.port.trail().into_iter().take(40).collect();
            if lines.is_empty() {
                y = ink.para(c, 0.0, y, w, "Nothing yet.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
            }
            for l in lines {
                y = ink.para(c, 0.0, y, w, &l, TypeRole::Small, Tone::Text, TextStyle::Mono);
            }
            return y;
        }
        y = ink.section(c, 0.0, y, w, "Shared folders");
        let mounts = self.port.mounts();
        if mounts.is_empty() {
            return ink.para(c, 0.0, y, w, "No folder is shared. Press a to share one (read-only), or i to import files.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        let sel = self.fr.sel.min(mounts.len() - 1);
        for (i, m) in mounts.iter().enumerate() {
            let size = if !m.available { "folder not available".to_string() } else { m.size.clone().unwrap_or_else(|| "counting...".into()) };
            let id = self.fr.reg(Act::Row(i));
            let line = format!("host:{} \u{b7} {} \u{b7} {size} [{}, {}]", m.name, m.path, if m.write { "read-write" } else { "read-only" }, if m.available { "available" } else { "unplugged or moved" });
            y = ink.tap(c, 0.0, y, w, &line, if m.available { if m.write { Tone::Warn } else { Tone::Good } } else { Tone::Bad }, id, Some(i == sel));
        }
        y + ink.m.gap(Space::Sm)
    }
}

impl SettingsPanel for HostAccessPanel {
    fn id(&self) -> &'static str {
        "hostaccess"
    }
    fn title(&self) -> String {
        "Host access".into()
    }
    fn area(&self) -> &'static str {
        AREA
    }
    fn group(&self) -> &'static str {
        GROUP
    }
    fn keywords(&self) -> &'static str {
        KEYWORDS
    }
    fn gate(&self) -> Gate {
        Gate::EVERYONE
    }
    fn port(&self) -> &'static str {
        "HostAccessPort"
    }
    fn summary(&self) -> Option<String> {
        Some(if self.port.enabled() { format!("{} shared folder(s)", self.port.mounts().len()) } else { "Not available in this window".into() })
    }
    fn take_open(&mut self) -> Option<Open> {
        self.fr.take_open()
    }
    // F-SDK-2900: the panel's READ tool runs here (a status line from the port). The changing tools keep going through the core's own tool and its card,
    // so no step of a cycled value is audited here. To remove: delete `run_tool` and `runs_tools` below.
    fn runs_tools(&self) -> bool {
        true
    }
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        match tool {
            "host_files_status" => {
                if !self.port.enabled() {
                    return Ok(self.port.unavailable_text());
                }
                let m = self.port.mounts();
                if m.is_empty() {
                    return Ok(format!("No folder of the computer ({}) is shared with this account.", self.port.home()));
                }
                let rows: Vec<String> = m.iter().map(|m| format!("host:{} is {} ({}, {})", m.name, m.path, if m.write { "read-write" } else { "read-only" }, if m.available { "available" } else { "not available" })).collect();
                Ok(format!("Folders of {} shared with this account: {}.", self.port.home(), rows.join("; ")))
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![ToolSpec::new("host_files_status", "List the folders of the host computer shared with this account, their mode and whether they can be reached. Changes nothing.", r#"{"type":"object","properties":{}}"#, false)]
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        // the chooser over the host computer's files takes every event while it is open (Esc closes it, not the page)
        if self.feed_chooser(ev) {
            return Flow::Stay;
        }
        match self.fr.route(ev) {
            Got::Leave => {
                if self.trail {
                    self.trail = false;
                    return Flow::Stay;
                }
                return Flow::Back;
            }
            Got::Act(a) | Got::Confirmed(a) => self.act(a),
            Got::Submitted(k, f) => self.submit(k, f),
            Got::Tick => self.poll(),
            Got::Browse | Got::Nothing => {}
            Got::Key(k) => {
                let len = self.port.mounts().len();
                match k {
                    UiKey::Up => self.fr.move_sel(-1, len),
                    UiKey::Down => self.fr.move_sel(1, len),
                    UiKey::Char(c) => {
                        let a = match c {
                            'a' => Act::Add,
                            'i' => Act::Import,
                            'm' => Act::Mode,
                            'c' => Act::Convert,
                            'u' => Act::Unlink,
                            'l' => Act::Trail,
                            'f' => Act::ChooseShare,
                            'o' => Act::ChooseImport,
                            'p' => Act::ChooseImportFile,
                            _ => return Flow::Stay,
                        };
                        self.act(a);
                    }
                    other => self.fr.scroll_key(other),
                }
            }
        }
        Flow::Stay
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = canvas.size();
        let th = *cx.colors();
        let m = cx.metrics();
        let ink = Ink { th: &th, m: &m };
        let g = m.gutter();
        let area = Rect::new(g, 0.0, (w - 2.0 * g).max(0.0), h);
        let mut sc = self.fr.begin();
        sc.draw(canvas, &th, &m, area, &mut |c, v| self.body(c, ink, v.w));
        self.fr.end(sc);
        self.fr.overlays(canvas, &th, &m);
        if let Some(c) = self.chooser.as_mut() {
            let (w, h) = canvas.size();
            c.field.draw_overlay(canvas, &th, &m, Rect::new(0.0, 0.0, w, h));
        }
    }
}
