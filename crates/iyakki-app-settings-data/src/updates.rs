//! Settings -> System update as a `SettingsPanel` (deep links `tab:updates`, `tab:update`): the Update centre for a person who is not a developer. It shows the
//! installed version and the one kept before it, finds update packs in a folder or on a USB stick, says in plain words what an install changes and what needs a
//! yes (another variant, an older version, no signature), installs with the previous version kept, rolls back, checks for updates and reviews the system
//! components of the pinned store. The work is the port's: a job is started with one call and the page reads how far it has come on every beat (no thread
//! here). It never restarts the computer. Only administrators change anything (open, download, install, roll back, check, the switches); each is audited.
//! Keys: `i` install, `r` roll back, `f` folder, `b` open a signed file, `d` download one, `s` look again, `c` check now, `m` how often, `t` use a store's list,
//! `u` the address of the list, `g` channel, `v` review the components, `w` answer the waiting setup steps (the Setup page), Up and Down choose a pack.

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;

use crate::cards::{self, CardSpec};
use crate::draw::{Ink, Tone};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::settingrows::{self, Group, Row};
use crate::page::{Acts, Modals, Out, Shell};
use crate::ports::{LineTone, Pack, Preview, Trust, UpdJob, UpdState, UpdatesPort, Versions};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "update updates upgrade version new release install previous rollback roll back undo older newer usb stick folder pack signed restart";

const A_FORM: u32 = 2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Install,
    Rollback,
    Folder,
    File,
    Download,
    Look,
    Check,
    Mode,
    Store,
    Source,
    Channel,
    Review,
    Setup,
    /// Read the versions from the core again after it did not serve them (F-SDK-7498). Everyone may: it only reads.
    Retry,
    Pick(usize),
    /// The menu of the card of one update found.
    PackMenu(usize),
    /// Install the update of that card (the same question as Install).
    PackInstall(usize),
    Menu,
    Body,
}

/// The page's words when the core did not serve the versions (F-SDK-7498, KI-3922): never "there is none".
const NOT_SERVED: &str = "Cannot read the installed version from the core: the core did not serve this, so the page cannot say which version is kept before it. This does not mean none is kept. Choose Retry.";
/// Roll back while the versions are unknown: the page cannot tell whether one is kept.
const ROLLBACK_NOT_SERVED: &str = "The page cannot read the kept version from the core, so it cannot roll back now. Choose Retry.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Folder,
    File,
    Download,
    Source,
    Install,
    Rollback,
    Components,
}

pub struct UpdatesPanel {
    shell: Shell<Act>,
    modals: Modals<Kind>,
    st: State,
}

struct State {
    port: Box<dyn UpdatesPort>,
    folder: String,
    found: Vec<Pack>,
    sel: usize,
    preview: Option<Result<Preview, String>>,
    versions: Option<Versions>,
    notice: Option<String>,
    loaded: bool,
    progress: Option<(String, u64, u64)>,
    status: Option<(bool, String)>,
    open: Option<Open>,
    /// The component review was asked for: when the job ends the person is asked for a yes.
    want_review: bool,
    menu: bool,
    /// The update found whose menu is open.
    pack_menu: Option<usize>,
    shown: bool,
}

impl UpdatesPanel {
    pub fn new(port: Box<dyn UpdatesPort>) -> UpdatesPanel {
        UpdatesPanel { shell: Shell::default(), modals: Modals::default(), st: State { port, folder: String::new(), found: vec![], sel: 0, preview: None, versions: None, notice: None, loaded: false, progress: None, status: None, open: None, want_review: false, menu: false, pack_menu: None, shown: false } }
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.st.status.as_ref()
    }

    pub fn modal_open(&self) -> bool {
        self.modals.is_open()
    }

    /// The packs listed now (for a test).
    pub fn found(&self) -> usize {
        self.st.found.len()
    }
}

impl State {
    fn say(&mut self, ok: bool, t: impl Into<String>) {
        self.status = Some((ok, t.into()));
    }

    fn admin(&mut self) -> bool {
        if self.port.is_admin() {
            return true;
        }
        self.say(false, "Only an administrator can change anything here.");
        false
    }

    fn load(&mut self) {
        self.versions = self.port.versions();
        self.notice = self.port.notice();
        self.found = self.port.find(&self.folder);
        self.sel = self.sel.min(self.found.len().saturating_sub(1));
        self.loaded = true;
        self.preview();
    }

    fn preview(&mut self) {
        self.preview = self.found.get(self.sel).map(|f| self.port.preview(&f.id));
    }

    fn poll(&mut self) {
        match self.port.poll() {
            UpdState::Idle => {
                if self.progress.take().is_some() {
                    self.load();
                }
            }
            UpdState::Running { words, done, total } => self.progress = Some((words, done, total)),
            UpdState::Finished(r) => {
                self.progress = None;
                self.load();
                match r {
                    Ok(m) => self.say(true, m),
                    Err(e) => self.say(false, e),
                }
            }
        }
    }

    fn select_pack(&mut self, p: &Pack) {
        self.load();
        if let Some(i) = self.found.iter().position(|f| f.id == p.id) {
            self.sel = i;
            self.preview();
        }
    }

    fn act(&mut self, a: Act, m: &mut Modals<Kind>) {
        if let Act::Pick(i) = a {
            self.sel = i;
            self.preview();
            return;
        }
        if let Act::PackMenu(i) = a {
            self.pack_menu = if self.pack_menu == Some(i) { None } else { Some(i) };
            return;
        }
        let a = if let Act::PackInstall(i) = a {
            self.pack_menu = None;
            self.sel = i;
            self.preview();
            Act::Install
        } else {
            a
        };
        match a {
            Act::Menu => {
                self.menu = !self.menu;
                return;
            }
            Act::Body => {
                self.shown = !self.shown;
                return;
            }
            _ => {
                self.menu = false;
                self.pack_menu = None;
            }
        }
        match a {
            Act::Menu | Act::Body | Act::PackMenu(_) | Act::PackInstall(_) => {}
            Act::Look => {
                self.load();
                self.say(true, format!("Looked again: {} update(s) found.", self.found.len()));
            }
            Act::Setup => self.open = Some(Open::Tab("wizard".into())),
            // F-SDK-7498: read again; say whether the core answered this time
            Act::Retry => {
                self.load();
                if self.versions.is_some() {
                    self.say(true, "The core answered: the versions are read again.");
                } else {
                    self.say(false, "The core still did not answer. Try Retry again in a moment.");
                }
            }
            _ if !self.admin() => {}
            Act::Folder => m.open_form(Kind::Folder, ModalForm::new(A_FORM, "Folder with an update").path("Folder (a USB stick shows up under /media or /run/media)", &self.folder, "the folder that holds update.json, or a folder with such folders in it")),
            Act::File => m.open_form(Kind::File, ModalForm::new(A_FORM, "Open a signed update file").path("Update file (.tgz; its .sig file must be next to it)", "", "the signature is checked before anything is unpacked").required()),
            Act::Download => m.open_form(Kind::Download, ModalForm::new(A_FORM, "Download a signed update").text("Address (https, ends in .tgz)", "", "the signature is fetched from the same address with .sig added and checked before anything is unpacked").required()),
            Act::Source => m.open_form(Kind::Source, ModalForm::new(A_FORM, "Address of the update list").with_note("Where the newest IYAKKI version is announced (a small JSON file with the version). Leave it empty to check apps only. Nothing is downloaded from it.").text("Address (https)", "", "https://example.org/system.json")),
            Act::Install => {
                let Some(f) = self.found.get(self.sel).cloned() else { return self.say(false, "Choose an update first: use Choose folder in the menu, or Look again.") };
                match &self.preview {
                    Some(Ok(pv)) => {
                        let extra = if pv.confirm.is_empty() { String::new() } else { format!(" It needs your yes: {}.", pv.confirm.join("; ")) };
                        m.ask(Kind::Install, "Install the update", &format!("Install IYAKKI {} over {}?{extra}", f.version, pv.from), "Install", true);
                    }
                    Some(Err(e)) => self.say(false, format!("This update cannot be installed: {e}")),
                    None => {}
                }
            }
            // F-SDK-7498: None from the port is "the core did not serve this", told apart from a served answer without a previous version
            Act::Rollback => match self.port.versions().map(|v| (v.previous, v.on_disk)) {
                Some((Some(pv), on_disk)) => m.ask(Kind::Rollback, "Roll back", &format!("Roll back to IYAKKI {pv}? The version on the boot partition ({on_disk}) is kept. Your files are not touched and nothing restarts by itself."), "Roll back", true),
                Some((None, _)) => self.say(false, "No previous version is kept on this device, so there is nothing to roll back to."),
                None => self.say(false, ROLLBACK_NOT_SERVED),
            },
            Act::Check => {
                self.port.audit("system.update.check", "now");
                match self.port.start(UpdJob::Check, None) {
                    Ok(_) => self.progress = Some(("Checking for updates".into(), 0, 0)),
                    Err(e) => self.say(false, e),
                }
            }
            Act::Mode => match self.port.next_check_mode() {
                Ok(msg) => {
                    self.port.audit("settings.update_check", "mode");
                    self.say(true, msg);
                }
                Err(e) => self.say(false, e),
            },
            Act::Store => match self.port.next_store() {
                Ok(msg) => {
                    self.port.audit("settings.update_check", "system_url (store)");
                    self.say(true, msg);
                }
                Err(e) => self.say(false, e),
            },
            Act::Channel => match self.port.next_channel() {
                Ok(msg) => {
                    self.port.audit("settings.components_channel", "next");
                    self.say(true, msg);
                }
                Err(e) => self.say(false, e),
            },
            Act::Review => match self.port.start(UpdJob::ComponentsReview, None) {
                Ok(_) => {
                    self.want_review = true;
                    self.progress = Some(("Reading the component list".into(), 0, 0));
                }
                Err(e) => self.say(false, e),
            },
            _ => {}
        }
    }

    fn submit(&mut self, k: Kind, f: &ModalForm) -> Result<String, String> {
        if !self.port.is_admin() {
            return Err("Only an administrator can change anything here.".into());
        }
        match k {
            Kind::Folder => {
                self.folder = f.value(0).trim().to_string();
                self.load();
                Ok(format!("{} update(s) found.", self.found.len()))
            }
            Kind::File => {
                let path = f.value(0).trim().to_string();
                let p = self.port.open_file(&path)?;
                self.port.audit("system.update.bundle", &format!("opened {}", p.version));
                self.select_pack(&p);
                Ok(format!("The signature is good. IYAKKI {} ({}) is listed below; choose Install to install it (nothing is installed yet).", p.version, p.variant))
            }
            Kind::Download => {
                let url = f.value(0).trim().to_string();
                if !url.starts_with("https://") {
                    return Err("give the https address of the update file (it ends in .tgz; its signature is the same address with .sig added)".into());
                }
                let host = url.trim_start_matches("https://").split('/').next().unwrap_or("").to_string();
                let p = self.port.fetch(&url).inspect_err(|_| self.port.audit("system.update.fetch", &format!("refused from {host}")))?;
                self.port.audit("system.update.fetch", &format!("opened {} from {host}", p.version));
                self.select_pack(&p);
                Ok(format!("The signature is good. IYAKKI {} ({}) was downloaded from {host} and is listed below; choose Install to install it (nothing is installed yet).", p.version, p.variant))
            }
            Kind::Source => {
                let m = self.port.set_source_url(f.value(0).trim())?;
                self.port.audit("settings.update_check", "system_url");
                Ok(m)
            }
            _ => Ok(String::new()),
        }
    }

    fn confirmed(&mut self, k: Kind) {
        if !self.port.is_admin() {
            return self.say(false, "Only an administrator can change anything here.");
        }
        let r = match k {
            Kind::Install => {
                let Some(f) = self.found.get(self.sel).cloned() else { return };
                self.port.audit("system.update.install", &format!("{} from {}", f.version, f.dir));
                self.port.start(UpdJob::Install, Some(&f.id))
            }
            Kind::Rollback => {
                self.port.audit("system.update.rollback", "to the previous version");
                self.port.start(UpdJob::Rollback, None)
            }
            Kind::Components => {
                self.port.audit("system.components.apply", "the reviewed list");
                self.port.start(UpdJob::ComponentsApply, None)
            }
            _ => return,
        };
        match r {
            Ok(_) => self.progress = Some(("Working".into(), 0, 0)),
            Err(e) => self.say(false, e),
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        if !self.loaded {
            self.load();
        }
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        let unserved = self.versions.is_none();
        let admin = self.port.is_admin();
        // the card: the installed version in words, one main button that follows the state, the rest in the menu
        let (state, tone) = match &self.versions {
            Some(v) => (format!("Installed: IYAKKI {} ({})", v.on_disk, if v.variant.is_empty() { "variant unknown" } else { &v.variant }), if v.on_disk != v.running { Tone::Warn } else { Tone::Good }),
            None => (NOT_SERVED.to_string(), Tone::Bad),
        };
        let mut items: Vec<(String, u32, bool)> = Vec::new();
        if admin {
            for (l, a) in [("Roll back", Act::Rollback), ("Choose folder", Act::Folder), ("Open update file", Act::File), ("Download update", Act::Download), ("Check for updates", Act::Check), ("How often", Act::Mode), ("Use a store's list", Act::Store), ("Address of the list", Act::Source), ("Channel", Act::Channel), ("Review components", Act::Review)] {
                items.push((l.into(), acts.reg(a), false));
            }
        }
        items.push(("Look again".into(), acts.reg(Act::Look), false));
        let waiting = self.port.wizards_waiting();
        let notable = self.versions.as_ref().is_some_and(|v| v.on_disk != v.running || v.interrupted.is_some()) || self.notice.is_some() || self.port.review_text().is_some() || !waiting.is_empty() || !self.port.check_lines().is_empty();
        let mut spec = CardSpec::new("System update", &state, tone).body(acts.reg(Act::Body), self.shown || notable);
        if unserved {
            spec = spec.button("Retry", acts.reg(Act::Retry), true);
        } else if !waiting.is_empty() {
            spec = spec.button("Answer setup steps", acts.reg(Act::Setup), true);
        } else if admin {
            spec = spec.button("Install", acts.reg(Act::Install), true);
        }
        spec = spec.menu(acts.reg(Act::Menu), self.menu, items);
        if let Some(v) = self.versions.clone() {
            if v.on_disk != v.running {
                spec.details.push((format!("Running now: {}. Restart to use {}; the computer does not restart by itself.", v.running, v.on_disk), Tone::Warn));
            }
            spec = spec.detail(&match &v.previous {
                Some(p) => format!("Kept before it: IYAKKI {p} (Roll back puts it back; the boot menu also lists it as \"IYAKKI (previous version)\")."),
                None => "No previous version is kept yet. The first update keeps the one you have now.".to_string(),
            });
            if let Some(t) = &v.interrupted {
                spec.details.push((t.clone(), Tone::Warn));
            }
        }
        if let Some(n) = &self.notice {
            spec.details.push((n.clone(), Tone::Good));
        }
        for (t, tone) in self.port.check_lines() {
            spec.details.push((t, line_tone(tone)));
        }
        if let Some(r) = self.port.review_text() {
            for l in r.lines() {
                spec = spec.detail(l);
            }
        }
        for t in self.port.compat_lines() {
            spec = spec.detail(&t);
        }
        for t in &waiting {
            spec = spec.detail(t);
        }
        if let Some((words, done, total)) = self.progress.clone() {
            let frac = if total == 0 { 0.0 } else { done as f32 / total as f32 };
            spec.progress = Some((words.clone(), Some(frac), format!("{words}. Do not remove the drive or switch the computer off.")));
        }
        y = cards::draw(ink, c, 0.0, y, w, &spec);
        if self.found.is_empty() {
            // F-SDK-7498: the packs come from the same update centre; while the core does not serve it, an empty list is not "none"
            if unserved {
                return ink.para(c, 0.0, y, w, "The update packs cannot be read from the core either, so the page cannot say whether an update is there. Choose Retry.", TypeRole::Body, Tone::Bad, TextStyle::Regular);
            }
            return ink.para(c, 0.0, y, w, "No update found. Put the update folder or USB stick in, then choose Look again, or Choose folder.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        y += settingrows::group(c, ink.th, ink.m, Rect::new(0.0, y, w, 0.0), &Group::new("Updates found", vec![]));
        for (i, f) in self.found.clone().iter().enumerate() {
            let (trust, tone) = match f.trust {
                Trust::Signed => ("Signed", Tone::Good),
                Trust::Unsigned => ("Not signed", Tone::Warn),
                Trust::Bad => ("The signature is wrong", Tone::Bad),
            };
            let mut sp = CardSpec::new(&format!("IYAKKI {}", f.version), &format!("{trust}. {}", f.dir), tone).badge(&f.variant).body(acts.reg(Act::Pick(i)), false).focused(i == self.sel);
            if admin {
                sp = sp.menu(acts.reg(Act::PackMenu(i)), self.pack_menu == Some(i), vec![("Install this update".into(), acts.reg(Act::PackInstall(i)), false)]);
            }
            if i == self.sel {
                match self.preview.clone() {
                    Some(Ok(pv)) => {
                        for l in pv.lines {
                            let tn = if l.starts_with("Needs your yes") { Tone::Warn } else { Tone::Muted };
                            sp.details.push((l, tn));
                        }
                        sp.expanded = true;
                    }
                    Some(Err(e)) => {
                        sp.details.push((format!("Cannot be installed: {e}"), Tone::Bad));
                        sp.expanded = true;
                    }
                    None => {}
                }
            }
            y = cards::draw(ink, c, 0.0, y, w, &sp);
        }
        y
    }
}

fn line_tone(t: LineTone) -> Tone {
    match t {
        LineTone::Plain => Tone::Text,
        LineTone::Muted => Tone::Muted,
        LineTone::Warn => Tone::Warn,
        LineTone::Good => Tone::Good,
        LineTone::Bad => Tone::Bad,
    }
}

impl SettingsPanel for UpdatesPanel {
    fn id(&self) -> &'static str {
        "updates"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["update"]
    }
    fn title(&self) -> String {
        "System update".into()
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
        "UpdatesPort"
    }
    fn summary(&self) -> Option<String> {
        self.st.port.versions().map(|v| format!("IYAKKI {}", v.on_disk))
    }
    fn take_open(&mut self) -> Option<Open> {
        self.st.open.take()
    }
    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the two readings. A core that did not serve the versions is said as that (F-SDK-7498), never as "no previous version". The check mode,
    /// the update list and the channel only cycle on this page (one audited step per press), so a tool would audit every step of a cycled value: the setters
    /// and everything that asks the person a card first are the core's own tools of the same names, said in words.
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        match tool {
            "updates_status" => {
                let Some(v) = self.st.port.versions() else { return Err(NOT_SERVED.into()) };
                let mut out = vec![format!("Installed: IYAKKI {} ({}).", v.on_disk, if v.variant.is_empty() { "variant unknown" } else { &v.variant })];
                if v.on_disk != v.running {
                    out.push(format!("Running now: {}. A restart uses {}.", v.running, v.on_disk));
                }
                out.push(match &v.previous {
                    Some(p) => format!("Kept before it: IYAKKI {p}."),
                    None => "No previous version is kept yet.".to_string(),
                });
                out.extend(v.interrupted.clone());
                let packs = self.st.port.find("");
                out.push(if packs.is_empty() { "No update pack was found.".to_string() } else { format!("Update packs found: {}.", packs.iter().map(|p| format!("{} ({}, {})", p.version, p.variant, match p.trust { Trust::Signed => "signed", _ => "not signed" })).collect::<Vec<_>>().join("; ")) });
                Ok(out.join("\n"))
            }
            "updates_settings_status" => Ok(self.st.port.check_lines().into_iter().map(|(l, _)| l).collect::<Vec<_>>().join("\n")),
            "updates_settings_set" | "components_channel_set" => Err("This setting only goes round one step at a time on this page, and each step would be audited; the core's own tool of the same name sets the value you name.".into()),
            "updates_check_now" | "updates_bundle_open" | "updates_bundle_fetch" | "components_apply" | "components_status" => Err("This one asks the person first (a card), so the core's own tool of the same name runs it.".into()),
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        let none = r#"{"type":"object","properties":{}}"#;
        vec![
            ToolSpec::new("updates_status", "Say which IYAKKI is installed, which is kept before it, and which update packs were found. Changes nothing.", none, false),
            ToolSpec::new("updates_check_now", "Look for updates now (reads signed lists only; nothing is downloaded or installed). The person approves a card first.", none, true),
            ToolSpec::new("updates_bundle_open", "Open a signed update file the person names: the signature is checked, nothing is installed. Asks first.", r#"{"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}"#, true),
            ToolSpec::new("updates_bundle_fetch", "Download a signed update from an https address and check its signature; nothing is installed. Asks first.", r#"{"type":"object","properties":{"url":{"type":"string"}},"required":["url"]}"#, true),
            ToolSpec::new("updates_settings_status", "Say how often updates are checked, the address of the update list and the channel. Changes nothing.", none, false),
            ToolSpec::new("updates_settings_set", "Change how often updates are checked, the address of the update list or the channel. Asks first.", r#"{"type":"object","properties":{"mode":{"type":"string"},"system_url":{"type":"string"},"channel":{"type":"string"}}}"#, true),
            ToolSpec::new("components_status", "Say which system components the pinned store offers newer than the installed ones. Changes nothing.", none, false),
            ToolSpec::new("components_apply", "Install the reviewed system components. The person reads the review and approves a card first.", none, true),
            ToolSpec::new("components_channel_set", "Choose the component channel (stable, beta, nightly). Asks first.", r#"{"type":"object","properties":{"channel":{"type":"string"}},"required":["channel"]}"#, true),
        ]
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if let UiEvent::Tick = ev {
            self.st.poll();
            // the review is ready: ask for the person's yes
            if self.st.want_review && self.st.progress.is_none() && !self.modals.is_open() {
                self.st.want_review = false;
                if self.st.port.review_text().is_some() {
                    self.modals.ask(Kind::Components, "Install the components", "Install the reviewed system components? Nothing is downloaded until you say yes.", "Install", false);
                }
            }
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
                Out::Yes(k) => self.st.confirmed(k),
                Out::No(_) => self.st.say(true, "Nothing was changed."),
                Out::None => {}
            }
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(UiKey::Esc) => return if std::mem::take(&mut self.st.menu) || self.st.pack_menu.take().is_some() { Flow::Stay } else { Flow::Back },
            UiEvent::Key(UiKey::Up) => {
                if !self.st.found.is_empty() {
                    self.st.sel = (self.st.sel + self.st.found.len() - 1) % self.st.found.len();
                    self.st.preview();
                }
            }
            UiEvent::Key(UiKey::Down) => {
                if !self.st.found.is_empty() {
                    self.st.sel = (self.st.sel + 1) % self.st.found.len();
                    self.st.preview();
                }
            }
            UiEvent::Key(UiKey::Char(ch)) => {
                let a = match ch {
                    'i' => Act::Install,
                    'r' => Act::Rollback,
                    'f' => Act::Folder,
                    'b' => Act::File,
                    'd' => Act::Download,
                    's' => Act::Look,
                    'c' => Act::Check,
                    'm' => Act::Mode,
                    't' => Act::Store,
                    'u' => Act::Source,
                    'g' => Act::Channel,
                    'v' => Act::Review,
                    'w' => Act::Setup,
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
