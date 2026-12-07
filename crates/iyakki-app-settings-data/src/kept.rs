//! Settings -> Kept app data as a `SettingsPanel` (deep link `tab:kept`; F-SDK-9905, F-APPFS-02): the folders of apps that were removed with "keep my data", each with its size per
//! folder, and a way to delete one for good later. WHAT: [`KeptRootsPort`] is what the page asks of the core (`Roots::retained` and `Roots::delete_retained` behind it in the shell's
//! adapter); [`MemKept`] is the made-up core for the tests and the browser preview; [`KeptPanel`] draws the list (name, total, one line per standard folder) and `x` or the button
//! "Delete for good" asks for the app's name TYPED (the core checks it again, and a wrong word deletes nothing). Stricter choice (the plan was silent): the page lists and deletes only
//! what was kept; a live app's folder is never offered here. Keys: Up and Down choose, `x` deletes the chosen one, Esc leaves. WHY a panel of its own: the Storage page is about disks,
//! this one is about what a removed app left behind. NOT here: registering the page in `panels()`/`PAGES` (the lead wires it with the shell adapter that holds the real port) and the
//! export offered before a delete (the Store's removal review, the other half of F-SDK-9905). HOW to remove: delete this file, `kept_tests.rs` and their `mod` lines in `lib.rs`.

use std::sync::{Arc, Mutex};

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::toolargs::Args;

use crate::cards::{self, CardSpec};
use crate::draw::{Ink, Tone};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::settingrows::{self, Group, Row};
use crate::page::{Acts, Modals, Out, Shell};
use crate::ports::{AreaPort, AuditLog};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "kept data removed app folder retention delete for good uninstall leftovers size";

const A_FORM: u32 = 2000;

/// One folder kept after its app was removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeptRoot {
    pub app: String,
    /// The size of each standard folder.
    pub folders: Vec<(String, u64)>,
}

impl KeptRoot {
    pub fn total(&self) -> u64 {
        self.folders.iter().map(|(_, n)| n).sum()
    }
}

/// F-SDK-9571: one app's live folder on the usage block: the app, what it uses and its limit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppUse {
    pub app: String,
    pub used: u64,
    pub limit: Option<u64>,
}

pub trait KeptRootsPort: AreaPort {
    /// F-SDK-9571: every live app's folder with what it uses and its limit, biggest first, as the core serves it. `Err` is the reason in words (the core did not answer): the page says so,
    /// never "none". The default says this port cannot ask.
    fn usage(&self) -> Result<Vec<AppUse>, String> {
        Err("this page cannot ask the core for the folders of the apps here".into())
    }
    /// What is kept, by app name.
    fn kept(&self) -> Vec<KeptRoot>;
    /// Delete the kept folder of `app` for good; `typed` is what the person typed and the core checks it against the app's name.
    fn delete_kept(&self, app: &str, typed: &str) -> Result<String, String>;
}

struct MemInner {
    kept: Vec<KeptRoot>,
    admin: bool,
    usage: Option<Result<Vec<AppUse>, String>>,
    usage_calls: u32,
}

/// The made-up core: it keeps the list in memory and follows the rule of the real one (the app's name typed).
#[derive(Clone)]
pub struct MemKept {
    inner: Arc<Mutex<MemInner>>,
    pub audit: AuditLog,
}

impl MemKept {
    pub fn new(kept: Vec<KeptRoot>, admin: bool) -> MemKept {
        MemKept { inner: Arc::new(Mutex::new(MemInner { kept, admin, usage: None, usage_calls: 0 })), audit: Default::default() }
    }
}

impl MemKept {
    /// F-SDK-9571: what the made-up core answers to the usage question (`Err` is "the core did not answer").
    pub fn with_usage(self, usage: Result<Vec<AppUse>, String>) -> MemKept {
        lock(&self.inner).usage = Some(usage);
        self
    }

    /// How many times the page asked for the usage (the page asks once and again only on Refresh).
    pub fn usage_calls(&self) -> u32 {
        lock(&self.inner).usage_calls
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl AreaPort for MemKept {
    fn is_admin(&self) -> bool {
        lock(&self.inner).admin
    }
    fn audit(&self, action: &str, detail: &str) {
        lock(&self.audit).push((action.to_string(), detail.to_string()));
    }
}

impl KeptRootsPort for MemKept {
    fn usage(&self) -> Result<Vec<AppUse>, String> {
        let mut i = lock(&self.inner);
        i.usage_calls += 1;
        i.usage.clone().unwrap_or_else(|| Ok(Vec::new()))
    }
    fn kept(&self) -> Vec<KeptRoot> {
        lock(&self.inner).kept.clone()
    }
    fn delete_kept(&self, app: &str, typed: &str) -> Result<String, String> {
        let mut i = lock(&self.inner);
        let Some(pos) = i.kept.iter().position(|k| k.app == app) else { return Err(format!("Nothing is kept for {app}.")) };
        if typed != app {
            return Err("Type the app's name to delete its data.".into());
        }
        i.kept.remove(pos);
        Ok(format!("Deleted what was kept for {app}."))
    }
}

/// A size in words (`3.5 MB`).
pub fn size_words(n: u64) -> String {
    match n {
        0 => "empty".into(),
        1..=1023 => format!("{n} bytes"),
        1024..=1_048_575 => format!("{:.1} KB", n as f64 / 1024.0),
        1_048_576..=1_073_741_823 => format!("{:.1} MB", n as f64 / 1_048_576.0),
        _ => format!("{:.1} GB", n as f64 / 1_073_741_824.0),
    }
}

/// "mail: 2.9 KB of 64.0 MB" or "notes: 100 bytes (no limit)".
pub fn use_line(r: &AppUse) -> String {
    match r.limit {
        Some(max) => format!("{}: {} of {}", r.app, size_words(r.used), size_words(max)),
        None => format!("{}: {} (no limit)", r.app, size_words(r.used)),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Pick(usize),
    Delete,
    Refresh,
    Menu(usize),
}

struct State {
    port: Box<dyn KeptRootsPort>,
    sel: usize,
    status: Option<(bool, String)>,
    /// The app a delete form is open for.
    asked: Option<String>,
    /// F-SDK-9571: the usage as the core last answered (asked once, and again on Refresh: the page does not call the core on every frame).
    usage: Option<Result<Vec<AppUse>, String>>,
    menu: Option<usize>,
}

pub struct KeptPanel {
    shell: Shell<Act>,
    modals: Modals<u8>,
    st: State,
}

impl KeptPanel {
    pub fn new(port: Box<dyn KeptRootsPort>) -> KeptPanel {
        KeptPanel { shell: Shell::default(), modals: Modals::default(), st: State { port, sel: 0, status: None, asked: None, usage: None, menu: None } }
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.st.status.as_ref()
    }
}

impl State {
    fn say(&mut self, ok: bool, t: impl Into<String>) {
        self.status = Some((ok, t.into()));
    }

    fn act(&mut self, a: Act, m: &mut Modals<u8>) {
        if let Act::Menu(i) = a {
            self.sel = i;
            self.menu = if self.menu == Some(i) { None } else { Some(i) };
            return;
        }
        self.menu = None;
        match a {
            Act::Menu(_) => {}
            Act::Pick(i) => self.sel = i,
            Act::Refresh => self.usage = None,
            Act::Delete => {
                let Some(k) = self.port.kept().get(self.sel).cloned() else { return self.say(false, "Nothing is kept.") };
                let f = ModalForm::new(A_FORM, &format!("Delete what was kept for {} for good? It is {}. There is no way back.", k.app, size_words(k.total()))).text(&format!("Type {} to confirm", k.app), "", "the app's name").required();
                self.asked = Some(k.app);
                m.open_form(0, f);
            }
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let kept = self.port.kept();
        self.sel = self.sel.min(kept.len().saturating_sub(1));
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        y = ink.para(c, 0.0, y, w, "Data of removed apps that you chose to keep. A reinstall gets it back.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        // F-SDK-9571: the space each app's folder uses (the core's rows; a core that does not answer is said in words, never shown as "none")
        let usage = self.usage.get_or_insert_with(|| self.port.usage()).clone();
        let refresh = acts.reg(Act::Refresh);
        match &usage {
            Ok(rows) if rows.is_empty() => y = ink.para(c, 0.0, y, w, "No app keeps data in a folder of its own yet.", TypeRole::Small, Tone::Muted, TextStyle::Regular),
            Ok(rows) => {
                let list: Vec<Row> = rows.iter().map(|r| Row::say(&r.app, &use_line(r))).collect();
                y += settingrows::group(c, ink.th, ink.m, Rect::new(0.0, y, w, 0.0), &Group::new("Space used by each app's folder", list));
            }
            Err(e) => {
                y = ink.para(c, 0.0, y, w, &format!("The core did not answer: {e}"), TypeRole::Small, Tone::Warn, TextStyle::Regular);
                y = ink.buttons(c, 0.0, y, w, &[("Retry".to_string(), refresh, false)]);
            }
        }
        if kept.is_empty() {
            return ink.para(c, 0.0, y, w, "No app data is kept.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        y += settingrows::group(c, ink.th, ink.m, Rect::new(0.0, y, w, 0.0), &Group::new("Kept data", vec![]));
        for (i, k) in kept.iter().enumerate() {
            let parts: Vec<String> = k.folders.iter().filter(|(_, n)| *n > 0).map(|(f, n)| format!("{f} {}", size_words(*n))).collect();
            let state = format!("{}{}", size_words(k.total()), if parts.is_empty() { String::new() } else { format!(" ({})", parts.join(", ")) });
            let spec = CardSpec::new(&k.app, &state, Tone::Text).body(acts.reg(Act::Pick(i)), false).menu(acts.reg(Act::Menu(i)), self.menu == Some(i), vec![("Delete for good".to_string(), acts.reg(Act::Delete), true)]).focused(i == self.sel);
            y = cards::draw(ink, c, 0.0, y, w, &spec);
        }
        y
    }
}

impl SettingsPanel for KeptPanel {
    fn id(&self) -> &'static str {
        "kept"
    }
    fn title(&self) -> String {
        "Kept app data".into()
    }
    fn area(&self) -> &'static str {
        crate::AREA
    }
    fn group(&self) -> &'static str {
        crate::GROUP
    }
    fn keywords(&self) -> &'static str {
        KEYWORDS
    }
    fn gate(&self) -> Gate {
        Gate::EVERYONE
    }
    fn port(&self) -> &'static str {
        "KeptRootsPort"
    }
    fn summary(&self) -> Option<String> {
        let k = self.st.port.kept();
        Some(if k.is_empty() { "Nothing kept".into() } else { format!("{} kept, {}", k.len(), size_words(k.iter().map(KeptRoot::total).sum())) })
    }
    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the list as the page shows it, and the delete with the name the person typed (the port checks it against the app's name again; the
    /// audit line names the app, never what was in it). A call with no `confirm` is refused before the port.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        match tool {
            "kept_data_status" => {
                let kept = self.st.port.kept();
                if kept.is_empty() {
                    return Ok("No app data is kept.".into());
                }
                let lines: Vec<String> = kept
                    .iter()
                    .map(|k| {
                        let parts: Vec<String> = k.folders.iter().filter(|(_, n)| *n > 0).map(|(f, n)| format!("{f} {}", size_words(*n))).collect();
                        format!("{}: {}{}", k.app, size_words(k.total()), if parts.is_empty() { String::new() } else { format!(" ({})", parts.join(", ")) })
                    })
                    .collect();
                Ok(lines.join("\n"))
            }
            "kept_data_delete" => {
                let a = Args::parse(args_json)?;
                let (Some(app), Some(typed)) = (a.str("app"), a.str("confirm")) else { return Err("Say the app and `confirm`, the app's name typed by the person.".into()) };
                let said = self.st.port.delete_kept(app, typed.trim())?;
                self.st.port.audit("appdata.kept.delete", app);
                Ok(said)
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        let none = r#"{"type":"object","properties":{}}"#;
        vec![
            ToolSpec::new("kept_data_status", "List the folders kept after apps were removed, with their size per folder. Changes nothing.", none, false),
            ToolSpec::new("kept_data_delete", "Delete the kept folder of one removed app for good. `confirm` must be the app's name, typed by the person (ask with ask_user; never fill it in). Always asks.", r#"{"type":"object","properties":{"app":{"type":"string"},"confirm":{"type":"string"}},"required":["app","confirm"]}"#, true),
        ]
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if self.modals.is_open() {
            match self.modals.feed(ev) {
                Out::Submit(_, mut f) => {
                    let app = self.st.asked.clone().unwrap_or_default();
                    let typed = f.value(0).trim().to_string();
                    match self.st.port.delete_kept(&app, &typed) {
                        Ok(m) => {
                            // the audit line names the app, never what was in it
                            self.st.port.audit("appdata.kept.delete", &app);
                            f.clear_secrets();
                            self.st.asked = None;
                            self.st.say(true, m);
                        }
                        Err(e) => self.modals.reopen(0, f, &e),
                    }
                }
                Out::No(_) | Out::Yes(_) => self.st.asked = None,
                Out::None => {}
            }
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(UiKey::Esc) => return if self.st.menu.take().is_some() { Flow::Stay } else { Flow::Back },
            UiEvent::Key(UiKey::Up) => self.st.sel = self.st.sel.saturating_sub(1),
            UiEvent::Key(UiKey::Down) => self.st.sel = (self.st.sel + 1).min(self.st.port.kept().len().saturating_sub(1)),
            UiEvent::Key(UiKey::Char('x')) => self.st.act(Act::Delete, &mut self.modals),
            UiEvent::Key(UiKey::Char('r')) => self.st.act(Act::Refresh, &mut self.modals),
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
