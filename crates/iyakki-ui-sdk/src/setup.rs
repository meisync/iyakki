//! What the STORE app's Setup page asks of the rest of the system (row F-SDK-1083): the system's building blocks (runtimes, the managed k3s node, model servers, voices, coding
//! agents, firmware), what each says about itself on this machine, and what pressing its button does. The app is `iyakki-app-store`; the shell's port is `CoreSetupPort`
//! (`apps/setup_sdk.rs`) over the same quick-install engine, hardware facts and services port the usual Store screen uses, so an install started here is the same install
//! (the same plan, the same audit lines, the same jobs beside the clock).
//!
//! The app reads no machine and starts no job itself: it draws what the port says and asks the port. **Nothing is installed without a plan the person has read** (the steps in
//! order, the sizes, where it runs, the warnings), and a restricted firmware pack never starts before its vendor's licence was accepted. Everything that changes the machine is
//! for administrators; the port says so in a sentence. The in-memory [`MemSetup`] follows the same rules, so a test of the app is faithful.

use std::cell::RefCell;
use std::rc::Rc;

/// How a card's chip is coloured (the app picks the colour from the theme).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SetupTone {
    #[default]
    Plain,
    Good,
    Warn,
    Bad,
    /// A job runs.
    Busy,
}

/// One building block of the system as the page shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetupCard {
    /// The word the engine knows it by (also the chat tool's `id`).
    pub id: String,
    pub title: String,
    pub about: String,
    /// "Not installed", "Installing 40 %", "Running", "Failed" ...
    pub chip: String,
    pub tone: SetupTone,
    /// The one button's words; empty when there is nothing to press.
    pub button: String,
    /// The button cannot be pressed (and the first warning in `notes` says why).
    pub blocked: bool,
    /// Lines under the description: the text and whether it is a problem.
    pub notes: Vec<(String, bool)>,
    /// "Installs k3s first".
    pub deps: String,
    /// "Needed by ..." for a recommended card.
    pub recommended: String,
    /// "about 80 MB, 2 minutes".
    pub size: String,
    /// The version the engine knows and the newer one found, when any.
    pub version: String,
    pub update: String,
    /// A Remove button is on offer (an administrator, and what is there is IYAKKI's own).
    pub can_remove: bool,
    /// More buttons this card has beyond its one: the self-test of a toolkit, moving a model server into the cluster, taking a voice pack away again.
    pub extras: Vec<SetupExtra>,
    /// Why this machine does not suit the tool ("this machine has no graphics card for it"); empty when it does. Shown on the card as "Not recommended: ..." (KI-10301).
    pub not_recommended: String,
}

/// A button of a card besides its main one and Remove.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetupExtra {
    /// The word the engine knows it by (what `SetupPort::act` takes).
    pub id: String,
    pub label: String,
    /// It takes something away: drawn as a danger button.
    pub danger: bool,
}

/// One cluster of the person, as the switcher lists it (F-SDK-3404).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetupCluster {
    pub id: String,
    pub name: String,
    /// "local" or "remote".
    pub kind: String,
    /// How it stands in a word (running, stopped, unknown...).
    pub state: String,
    /// What the GPUs of it are, when known.
    pub gpu: Option<String>,
    /// The cluster the installs go to now.
    pub active: bool,
}

/// What a card says about itself in full: the facts and the technical details (the usual screen's popup).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetupDetails {
    pub id: String,
    pub title: String,
    pub about: String,
    /// "Recommended: ..." when it is.
    pub recommended: String,
    /// `(label, text)` rows: size and time, licence, where it goes, what it needs, what needs it, memory, where it deploys, how it stands, the installer steps.
    pub rows: Vec<(String, String)>,
    /// Notes of the card (the text and whether it is a problem).
    pub notes: Vec<(String, bool)>,
    /// Installing it puts something into a cluster: the page offers to choose another cluster.
    pub deploys_to: bool,
}

/// A group of cards under one heading.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetupSection {
    pub id: String,
    pub title: String,
    pub note: String,
    pub cards: Vec<SetupCard>,
}

/// Everything the page draws.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetupPage {
    /// The machine in words ("Macmini8,1, 16 GB, 1 graphics card").
    pub machine: String,
    /// The person may change the machine.
    pub admin: bool,
    pub sections: Vec<SetupSection>,
    /// What is being installed now, one line each.
    pub working: Vec<String>,
    /// How many cards are recommended for this machine and not installed yet.
    pub recommended: usize,
    /// A firmware install says a restart is still wanted.
    pub restart_pending: bool,
    /// What is installed is still being read.
    pub checking: bool,
    /// The answer of a removal that ran on its own thread, given once: the sentence and whether it went well.
    pub notice: Option<(String, bool)>,
    /// What this machine can do for local AI, in a line ("Apple M2 Pro, 32 GB: about 21 GB usable for models"); empty when it is not known.
    pub ai_line: String,
    /// "3 AI tools are hidden because ..." (empty when none is hidden): the cards of tools the hardware does not suit are left out until Show all AI tools is on.
    pub hidden_ai: String,
    pub show_all_ai: bool,
}

impl SetupPage {
    pub fn card(&self, id: &str) -> Option<&SetupCard> {
        self.sections.iter().flat_map(|s| s.cards.iter()).find(|c| c.id == id)
    }
    pub fn card_count(&self) -> usize {
        self.sections.iter().map(|s| s.cards.len()).sum()
    }
}

/// What removing an item does: read by the person before anything is removed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetupRemoval {
    pub id: String,
    pub title: String,
    /// What goes.
    pub goes: Vec<String>,
    /// What stays (the data is kept unless the person chooses otherwise).
    pub stays: Vec<String>,
    /// What deleting the data as well would take, and how much room it frees; empty when the item keeps no data.
    pub data: Vec<String>,
    pub frees: String,
    /// Installed items that need this one (they are removed first only when the person says so).
    pub needed_by: Vec<String>,
    /// The ones of `needed_by` that live inside this item and are only their own data (a model in its server): removed first only when the data is chosen too (KI-10040).
    pub data_dependants: Vec<String>,
    pub notes: Vec<String>,
    /// This item is its own data: removing it deletes it, so the person must choose to delete the data.
    pub data_required: bool,
}

impl SetupRemoval {
    /// Why Remove cannot go on with these choices (`None`: it can).
    pub fn blocked(&self, delete_data: bool, with_dependants: bool) -> Option<String> {
        if !self.needed_by.is_empty() && !with_dependants {
            return Some(format!("{} need it: choose to remove them first, or remove them yourself.", self.needed_by.join(", ")));
        }
        if with_dependants && !delete_data && !self.data_dependants.is_empty() {
            return Some(format!("{} lives inside {} and is only its own data: choose Also delete its data to remove it with it, or remove it on its own card first.", self.data_dependants.join(", "), self.title));
        }
        if self.data_required && !delete_data {
            return Some("This item is its own data: choose to delete the data to confirm.".into());
        }
        None
    }
}

/// What would run: read by the person before anything starts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetupPlan {
    /// "Install Ollama?".
    pub title: String,
    /// One line per step in order, with its size, then the total.
    pub lines: Vec<String>,
    /// A longer review (the voice pack's licences, the memory warning).
    pub review: Vec<String>,
}

/// A restricted firmware pack asks for the vendor's licence before anything is fetched.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetupLicence {
    pub id: String,
    pub title: String,
    pub vendor: String,
    /// The licence in a sentence.
    pub licence: String,
    /// What stays broken without the pack.
    pub without: String,
    /// Files may be read from a folder or stick instead of downloaded.
    pub folder_ok: bool,
    /// More ways the files can come, besides the download and a folder (the files another computer sent, the other computer's internet through a cable).
    pub routes: Vec<SetupRoute>,
    /// One more choice the person may make with the licence (the NVIDIA firmware as well).
    pub option: Option<SetupRoute>,
}

/// A way the files of a firmware pack come, or an option of the install: the word the engine knows it by and what the person reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetupRoute {
    pub id: String,
    pub label: String,
}

/// What pressing a card's button came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetupStep {
    /// It is done (or started); the sentence is shown.
    Done(String),
    /// The plan to read; `confirm_plan` starts it, `cancel_plan` drops it.
    Plan(SetupPlan),
    /// Read the licence first; `accept_licence` answers it.
    Licence(SetupLicence),
    /// Another app does the rest: `(app id, item)`.
    Open(String, String),
    /// A restart finishes the install: ask first, then `restart`.
    RestartAsk,
}

/// What the Hardware page shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetupHardware {
    pub machine: String,
    pub ram_mb: u64,
    /// One line per graphics card kind ("NVIDIA: CUDA can be installed").
    pub graphics: Vec<String>,
    /// The camera's state in a sentence; empty when this machine has no such camera.
    pub camera: String,
    pub camera_ok: bool,
    /// Bytes of a half or finished camera download that may be deleted.
    pub camera_kept: u64,
    /// The Mac firmware's last result, and the state of its download cache.
    pub mac: String,
    /// The hardware firmware card: its summary, vendors with their licence class and the offers.
    pub firmware: Vec<String>,
    /// This computer is a desktop window of another: no cluster is installed.
    pub window: bool,
    /// Cloud mode: no hardware cards.
    pub cloud: bool,
}

/// What the Services page shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SetupServices {
    /// The managed k3s node's state in a word.
    pub k3s: String,
    pub k3s_installed: bool,
    pub k3s_running: bool,
    /// Start or stop is on offer (installed, an administrator, and not changing now).
    pub can_change: bool,
    /// Add-ons and toolkits: `(name, state)`.
    pub addons: Vec<(String, String)>,
}

/// What the Setup page asks of the system. An `Err` is the sentence to show.
pub trait SetupPort {
    /// The cards as they stand now (installed, running, failed, recommended).
    fn page(&mut self) -> SetupPage;
    /// The card's one button: a plan to read, a licence to read, a thing another app does, a restart to ask, or the thing done.
    fn press(&mut self, id: &str) -> Result<SetupStep, String>;
    /// The plan for everything recommended for this machine.
    fn plan_recommended(&mut self) -> Result<SetupPlan, String>;
    /// The plan for what is missing in one section (`SetupSection::id`).
    fn plan_section(&mut self, section: &str) -> Result<SetupPlan, String>;
    /// The person read the plan and said yes: start exactly that plan.
    fn confirm_plan(&mut self) -> Result<String, String>;
    fn cancel_plan(&mut self);
    /// The licence was accepted (`folder` is empty to download, else a folder or stick holding the files): record it, then start the pack's job.
    fn accept_licence(&mut self, id: &str, folder: &str) -> Result<String, String>;
    fn hardware(&mut self) -> SetupHardware;
    fn services(&mut self) -> SetupServices;
    /// Start or stop the managed k3s node.
    fn k3s(&mut self, start: bool) -> Result<String, String>;
    /// The restart was asked and confirmed.
    fn restart(&mut self) -> Result<String, String>;
    /// Delete what is kept of the camera firmware download (the installed firmware stays).
    fn delete_camera_download(&mut self) -> Result<String, String>;
    /// A card's extra button (`extra` from `SetupCard::extras`): a plan or a question to read first, or the thing done. The same rules as `press`: administrators only, nothing starts before a yes.
    fn act(&mut self, _card: &str, _extra: &str) -> Result<SetupStep, String> {
        Err("This card has no such button.".into())
    }
    /// The licence was accepted with a choice of where the files come from (`route`: download, folder, or one of the licence's routes) and of the option the licence offered.
    /// The default knows the download and the folder only.
    fn accept_licence_with(&mut self, id: &str, route: &str, folder: &str, _with_option: bool) -> Result<String, String> {
        match route {
            "" | "download" => self.accept_licence(id, ""),
            "folder" => self.accept_licence(id, folder),
            other => Err(format!("This computer cannot take the files from \"{other}\".")),
        }
    }
    /// Where the person chooses another cluster (the app and item the shell opens); `None` when this computer has one cluster only.
    fn manage_clusters(&mut self) -> Option<(String, String)> {
        None
    }
    /// The clusters of the person with a mark on the one in use (reads only); empty when this computer has one cluster only.
    fn clusters(&mut self) -> Vec<SetupCluster> {
        Vec::new()
    }
    /// Make `id` the cluster the installs go to (an administrator's choice, audited as `cluster.switch`); the page asked the person first.
    fn use_cluster(&mut self, _id: &str) -> Result<String, String> {
        Err("This computer has one cluster: there is nothing to choose.".into())
    }
    /// The facts and technical details of one card (reads only).
    fn details(&mut self, _id: &str) -> Result<SetupDetails, String> {
        Err("This computer has no details to show for that card.".into())
    }
    /// The plan on the screen as it reads now: a line of it may be read on a thread (the full web engine's package card), so the page asks again while the plan is open. `None`: there is no plan.
    fn plan_now(&mut self) -> Option<SetupPlan> {
        None
    }
    /// Show the AI tools the hardware profile hides (an administrator's switch, audited). Turning it off again is a setting of Settings, Cloud mode.
    fn set_show_all_ai(&mut self, _on: bool) -> Result<String, String> {
        Err("This computer has no AI hardware profile to switch.".into())
    }
    /// What removing the item does (reads only); `remove` goes with exactly this review.
    fn plan_remove(&mut self, _id: &str) -> Result<SetupRemoval, String> {
        Err("This computer cannot remove software from the Setup page.".into())
    }
    /// The person read the review and said Remove: remove the item. The data is kept unless `delete_data`; what needs the item is removed first only with `with_dependants`. A removal that takes
    /// time answers at once and its result comes in the next `page().notice`.
    fn remove(&mut self, _id: &str, _delete_data: bool, _with_dependants: bool) -> Result<String, String> {
        Err("This computer cannot remove software from the Setup page.".into())
    }
}

// ------------------------------------------------------------------------------------------------ the in-memory port

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum St {
    Missing,
    Installing,
    Installed,
    Failed,
}

#[derive(Clone, Debug)]
struct MemCard {
    id: &'static str,
    title: &'static str,
    about: &'static str,
    section: &'static str,
    needs: &'static [&'static str],
    mb: u32,
    st: St,
    /// A restricted firmware pack: its licence comes first.
    firmware: bool,
    /// The card opens another app when installed: `(app, item)`.
    opens: Option<(&'static str, &'static str)>,
    recommended: bool,
    /// The item keeps data a removal may delete as well.
    has_data: bool,
    /// A model that lives inside the item it needs: only its own data.
    own_data: bool,
    not_recommended: Option<&'static str>,
}

#[derive(Debug)]
struct MemSetupState {
    admin: bool,
    cards: Vec<MemCard>,
    plan: Option<Vec<usize>>,
    k3s_running: bool,
    audit: Vec<String>,
    licences: Vec<String>,
    restart_pending: bool,
    restarts: usize,
    camera_kept: u64,
    /// The removal the person read last.
    reviewed: Option<String>,
    /// `(id, data deleted)` of every removal.
    removed: Vec<(String, bool)>,
    show_all_ai: bool,
    /// The package line of the web engine plan is still being read.
    reading: bool,
    plan_review: Vec<String>,
    /// What the extra buttons did: `(card, extra)`.
    acted: Vec<(String, String)>,
    /// `(id, route, folder, option)` of every licence accepted with a choice.
    accepted_with: Vec<(String, String, String, bool)>,
    clusters: Vec<SetupCluster>,
}

/// The in-memory port: a small machine with a handful of cards and the engine's rules.
#[derive(Clone, Debug)]
pub struct MemSetup(Rc<RefCell<MemSetupState>>);

const SECTIONS: [(&str, &str); 4] = [("runtimes", "Runtimes"), ("cluster", "Cluster"), ("models", "Local models"), ("firmware", "Firmware")];

fn card(id: &'static str, title: &'static str, about: &'static str, section: &'static str, needs: &'static [&'static str], mb: u32) -> MemCard {
    MemCard { id, title, about, section, needs, mb, st: St::Missing, firmware: false, opens: None, recommended: false, has_data: false, own_data: false, not_recommended: None }
}

impl MemSetup {
    /// A machine with Python installed and nothing else: k3s, Ollama (needs k3s), a Realtek firmware pack and a guide.
    pub fn demo(admin: bool) -> MemSetup {
        let mut python = card("python", "Python", "The language of most data tools.", "runtimes", &[], 40);
        python.st = St::Installed;
        let k3s = card("k3s", "k3s", "The managed development cluster.", "cluster", &[], 80);
        let mut ollama = card("ollama", "Ollama", "Runs local language models in the cluster.", "models", &["k3s"], 900);
        ollama.opens = Some(("chat", "ollama"));
        ollama.recommended = true;
        ollama.has_data = true;
        let mut fw = card("fw-realtek-net", "Realtek network firmware", "Firmware for the Realtek network card of this machine.", "firmware", &[], 3);
        fw.firmware = true;
        MemSetup(Rc::new(RefCell::new(MemSetupState { admin, cards: vec![python, k3s, ollama, fw], plan: None, k3s_running: false, audit: Vec::new(), licences: Vec::new(), restart_pending: false, restarts: 0, camera_kept: 0, reviewed: None, removed: Vec::new(), show_all_ai: false, reading: false, plan_review: Vec::new(), acted: Vec::new(), accepted_with: Vec::new(), clusters: Vec::new() })))
    }

    fn s(&self) -> std::cell::RefMut<'_, MemSetupState> {
        self.0.borrow_mut()
    }

    /// A machine with these clusters `(id, name, kind)`; the first is the one in use.
    pub fn with_clusters(self, list: &[(&str, &str, &str)]) -> MemSetup {
        self.s().clusters = list.iter().enumerate().map(|(i, (id, name, kind))| SetupCluster { id: (*id).into(), name: (*name).into(), kind: (*kind).into(), state: "running".into(), gpu: None, active: i == 0 }).collect();
        self
    }

    /// An installed model that lives inside `parent` and is only its own data (Kokoro in Lemonade).
    pub fn add_model_inside(&self, parent: &'static str) {
        let mut m = card("voice-model", "Voice model", "A model that lives inside its server.", "models", &[], 300);
        m.needs = Box::leak(vec![parent].into_boxed_slice());
        m.st = St::Installed;
        m.own_data = true;
        m.has_data = true;
        self.s().cards.push(m);
    }

    /// The hardware does not suit this tool (the profile's reason).
    pub fn mark_not_recommended(&self, id: &str, why: &'static str) {
        if let Some(c) = self.s().cards.iter_mut().find(|c| c.id == id) {
            c.not_recommended = Some(why);
        }
    }

    /// What the port wrote to the audit log, one line each (a test reads it).
    pub fn audit(&self) -> Vec<String> {
        self.0.borrow().audit.clone()
    }
    /// The ids whose licence was accepted.
    pub fn licences(&self) -> Vec<String> {
        self.0.borrow().licences.clone()
    }
    pub fn restarts(&self) -> usize {
        self.0.borrow().restarts
    }
    /// The jobs ended well: everything that was installing is installed.
    pub fn finish_jobs(&self) {
        let mut s = self.s();
        let mut firmware = false;
        for c in s.cards.iter_mut().filter(|c| c.st == St::Installing) {
            c.st = St::Installed;
            firmware |= c.firmware;
        }
        if firmware {
            s.restart_pending = true;
        }
    }
    /// The jobs ended badly.
    pub fn fail_jobs(&self) {
        for c in self.s().cards.iter_mut().filter(|c| c.st == St::Installing) {
            c.st = St::Failed;
        }
    }
    /// The same machine with a hardware firmware card whose licence offers two more routes and an option.
    pub fn with_hardware(self) -> MemSetup {
        let mut fw = card("fw-hardware", "Hardware firmware", "The firmware files this computer asks for.", "firmware", &[], 40);
        fw.firmware = true;
        self.s().cards.push(fw);
        self
    }
    /// `(id, route, folder, option)` of every licence accepted with a choice, oldest first.
    pub fn accepted_with(&self) -> Vec<(String, String, String, bool)> {
        self.0.borrow().accepted_with.clone()
    }
    /// The same machine with the full web engine card, whose plan has a line that is read on a thread.
    pub fn with_web(self) -> MemSetup {
        self.s().cards.insert(1, card("webengine", "Full web engine", "A separate program for pages the built-in engine cannot show.", "runtimes", &[], 90));
        self
    }
    /// `(card, extra)` of every extra button that went through, oldest first.
    pub fn acted(&self) -> Vec<(String, String)> {
        self.0.borrow().acted.clone()
    }
    /// The store answered: the package line of the web engine plan is read.
    pub fn finish_reading(&self) {
        self.s().reading = false;
    }
    /// `(id, data deleted)` of every removal, oldest first.
    pub fn removed(&self) -> Vec<(String, bool)> {
        self.0.borrow().removed.clone()
    }
    pub fn set_camera_kept(&self, bytes: u64) {
        self.s().camera_kept = bytes;
    }
    pub fn is_installed(&self, id: &str) -> bool {
        self.0.borrow().cards.iter().any(|c| c.id == id && c.st == St::Installed)
    }
    pub fn is_installing(&self, id: &str) -> bool {
        self.0.borrow().cards.iter().any(|c| c.id == id && c.st == St::Installing)
    }

    fn need_admin(s: &MemSetupState) -> Result<(), String> {
        if s.admin {
            Ok(())
        } else {
            Err("Only an administrator can install software for the whole machine (your role is guest). Ask an administrator.".into())
        }
    }

    /// The steps for these targets, dependencies first, leaving out what is there.
    fn order(s: &MemSetupState, targets: &[usize]) -> Vec<usize> {
        fn visit(s: &MemSetupState, i: usize, out: &mut Vec<usize>) {
            for n in s.cards[i].needs {
                if let Some(j) = s.cards.iter().position(|c| c.id == *n) {
                    visit(s, j, out);
                }
            }
            if s.cards[i].st != St::Installed && s.cards[i].st != St::Installing && !out.contains(&i) {
                out.push(i);
            }
        }
        let mut out = Vec::new();
        for t in targets {
            visit(s, *t, &mut out);
        }
        out
    }

    fn plan_of(s: &mut MemSetupState, targets: Vec<usize>, title: String) -> Result<SetupPlan, String> {
        MemSetup::need_admin(s)?;
        let steps = MemSetup::order(s, &targets);
        if steps.is_empty() {
            return Err("There is nothing to install: everything in this plan is there already or on its way.".into());
        }
        let mut lines: Vec<String> = steps.iter().enumerate().map(|(n, i)| format!("{}. {} · about {} MB", n + 1, s.cards[*i].title, s.cards[*i].mb)).collect();
        let total: u32 = steps.iter().map(|i| s.cards[*i].mb).sum();
        lines.push(format!("Total download: about {total} MB"));
        let web = steps.iter().any(|i| s.cards[*i].id == "webengine");
        s.reading = web;
        s.plan = Some(steps);
        Ok(SetupPlan { title, lines, review: if web { vec![MemSetup::READING.into()] } else { Vec::new() } })
    }

    /// The line of the web engine plan while the store is being read.
    pub const READING: &'static str = "Reading the version and size from your store...";

    fn view(c: &MemCard, k3s_running: bool, admin: bool) -> SetupCard {
        let (chip, tone, button) = match c.st {
            St::Missing if c.firmware => ("Not installed".to_string(), SetupTone::Plain, "Read the licence and install"),
            St::Missing => ("Not installed".to_string(), SetupTone::Plain, "Install"),
            St::Installing => ("Installing…".to_string(), SetupTone::Busy, "View log"),
            St::Failed => ("Failed".to_string(), SetupTone::Bad, "Retry"),
            St::Installed if c.id == "k3s" => (if k3s_running { "Running" } else { "Stopped" }.to_string(), SetupTone::Good, if k3s_running { "Stop" } else { "Start" }),
            St::Installed if c.opens.is_some() => ("Installed".to_string(), SetupTone::Good, "Open"),
            St::Installed => ("Installed".to_string(), SetupTone::Good, "Reinstall"),
        };
        SetupCard {
            id: c.id.into(),
            title: c.title.into(),
            about: c.about.into(),
            chip,
            tone,
            button: button.into(),
            blocked: false,
            notes: Vec::new(),
            deps: if c.needs.is_empty() || c.st == St::Installed { String::new() } else { format!("Installs {} first", c.needs.join(", ")) },
            recommended: if c.recommended && c.st == St::Missing { "Needed by the assistant's local models".into() } else { String::new() },
            size: format!("about {} MB", c.mb),
            version: String::new(),
            update: String::new(),
            can_remove: admin && c.st == St::Installed && !c.firmware,
            not_recommended: c.not_recommended.map(str::to_string).unwrap_or_default(),
            extras: match (c.id, c.st) {
                ("python", St::Installed) if admin => vec![SetupExtra { id: "verify".into(), label: "Run the self-test".into(), danger: false }],
                ("ollama", St::Installed) if admin => vec![SetupExtra { id: "move".into(), label: "Move into the cluster".into(), danger: false }, SetupExtra { id: "undo".into(), label: "Undo what it set up".into(), danger: true }],
                _ => Vec::new(),
            },
        }
    }
}

impl SetupPort for MemSetup {
    fn page(&mut self) -> SetupPage {
        let s = self.0.borrow();
        let mut sections = Vec::new();
        for (id, title) in SECTIONS {
            let cards: Vec<SetupCard> = s.cards.iter().filter(|c| c.section == id).map(|c| MemSetup::view(c, s.k3s_running, s.admin)).collect();
            if !cards.is_empty() {
                sections.push(SetupSection { id: id.into(), title: title.into(), note: String::new(), cards });
            }
        }
        SetupPage {
            machine: "a test machine, 8 GB".into(),
            admin: s.admin,
            sections,
            working: s.cards.iter().filter(|c| c.st == St::Installing).map(|c| format!("Installing {}", c.title)).collect(),
            recommended: s.cards.iter().filter(|c| c.recommended && c.st == St::Missing).count(),
            restart_pending: s.restart_pending,
            checking: false,
            notice: None,
            ai_line: "A test machine, 8 GB: about 5 GB usable for models".into(),
            hidden_ai: if s.show_all_ai { String::new() } else { "1 AI tool is hidden because this machine has no graphics card for it. An administrator can switch on Show all AI tools.".into() },
            show_all_ai: s.show_all_ai,
        }
    }

    fn press(&mut self, id: &str) -> Result<SetupStep, String> {
        let mut s = self.s();
        let Some(i) = s.cards.iter().position(|c| c.id == id) else { return Err(format!("There is no setup item called \"{id}\".")) };
        let c = s.cards[i].clone();
        match c.st {
            St::Installing => Ok(SetupStep::Done(format!("{} is being installed: its progress is beside the clock.", c.title))),
            St::Installed if c.firmware && s.restart_pending => {
                MemSetup::need_admin(&s)?;
                Ok(SetupStep::RestartAsk)
            }
            St::Installed if c.id == "k3s" => {
                MemSetup::need_admin(&s)?;
                s.k3s_running = !s.k3s_running;
                let word = if s.k3s_running { "started" } else { "stopped" };
                let on = s.k3s_running;
                s.audit.push(format!("quickinstall.k3s.{}", if on { "start" } else { "stop" }));
                Ok(SetupStep::Done(format!("k3s {word}.")))
            }
            St::Installed => match c.opens {
                Some((app, item)) => Ok(SetupStep::Open(app.into(), item.into())),
                None => {
                    let title = format!("Reinstall {}?", c.title);
                    // a reinstall of what is there asks for the plan of this one step
                    MemSetup::need_admin(&s)?;
                    s.plan = Some(vec![i]);
                    Ok(SetupStep::Plan(SetupPlan { title, lines: vec![format!("1. {} · about {} MB", c.title, c.mb)], review: Vec::new() }))
                }
            },
            St::Missing | St::Failed if c.firmware => {
                MemSetup::need_admin(&s)?;
                let (routes, option) = if c.id == "fw-hardware" { (vec![SetupRoute { id: "received".into(), label: "The files the other computer sent".into() }, SetupRoute { id: "link".into(), label: "The other computer's internet through the cable".into() }], Some(SetupRoute { id: "nvidia".into(), label: "Also the NVIDIA firmware".into() })) } else { (Vec::new(), None) };
                Ok(SetupStep::Licence(SetupLicence { id: c.id.into(), title: c.title.into(), vendor: "Realtek".into(), licence: "Redistributable as is; no changes, no warranty.".into(), without: "the network card may not work".into(), folder_ok: true, routes, option }))
            }
            St::Missing | St::Failed => {
                let plan = MemSetup::plan_of(&mut s, vec![i], format!("Install {}?", c.title))?;
                Ok(SetupStep::Plan(plan))
            }
        }
    }

    fn plan_recommended(&mut self) -> Result<SetupPlan, String> {
        let mut s = self.s();
        let targets: Vec<usize> = s.cards.iter().enumerate().filter(|(_, c)| c.recommended && c.st == St::Missing).map(|(i, _)| i).collect();
        if targets.is_empty() {
            return Err("Nothing is recommended for this machine that is not installed.".into());
        }
        let title = format!("Install {} recommended item{}?", targets.len(), if targets.len() == 1 { "" } else { "s" });
        MemSetup::plan_of(&mut s, targets, title)
    }

    fn plan_section(&mut self, section: &str) -> Result<SetupPlan, String> {
        let mut s = self.s();
        let Some((_, title)) = SECTIONS.iter().find(|(id, _)| *id == section) else { return Err(format!("There is no section called \"{section}\".")) };
        let targets: Vec<usize> = s.cards.iter().enumerate().filter(|(_, c)| c.section == section && c.st == St::Missing && !c.firmware).map(|(i, _)| i).collect();
        if targets.is_empty() {
            return Err(format!("Nothing in {title} is missing."));
        }
        MemSetup::plan_of(&mut s, targets, format!("Install what is missing in {title}?"))
    }

    fn confirm_plan(&mut self) -> Result<String, String> {
        let mut s = self.s();
        MemSetup::need_admin(&s)?;
        let Some(steps) = s.plan.take() else { return Err("There is no plan to confirm: press a card first.".into()) };
        // the plans of an extra button (move, undo) change the card's own setup, not its install state
        if let Some(first) = s.plan_review.first().cloned() {
            s.plan_review.clear();
            let what = if first.starts_with("Everything") { "undo" } else { "move" };
            s.acted.push(("ollama".into(), what.into()));
            s.audit.push(format!("quickinstall.ollama {what}"));
            return Ok(format!("Done: {what}."));
        }
        let mut ids = Vec::new();
        for i in &steps {
            s.cards[*i].st = St::Installing;
            ids.push(s.cards[*i].id);
        }
        s.audit.push(format!("quickinstall.start {}", ids.join(", ")));
        Ok(format!("Started {} install step{}. Progress is on the cards and beside the clock.", steps.len(), if steps.len() == 1 { "" } else { "s" }))
    }

    fn cancel_plan(&mut self) {
        let mut s = self.s();
        s.plan = None;
        s.plan_review.clear();
    }

    fn accept_licence(&mut self, id: &str, folder: &str) -> Result<String, String> {
        let mut s = self.s();
        MemSetup::need_admin(&s)?;
        let Some(i) = s.cards.iter().position(|c| c.id == id && c.firmware) else { return Err(format!("\"{id}\" is not a firmware pack.")) };
        if !folder.trim().is_empty() && !folder.trim().starts_with('/') {
            return Err(format!("{folder} is not a folder: give its full path."));
        }
        s.licences.push(id.into());
        s.audit.push(format!("firmware.accept {id}"));
        s.cards[i].st = St::Installing;
        s.audit.push(format!("quickinstall.start {id}"));
        Ok(format!("Started: {}. {}; progress is on the card and beside the clock.", s.cards[i].title, if folder.trim().is_empty() { "The files are downloaded and checked" } else { "The files are read from the folder and checked" }))
    }

    fn hardware(&mut self) -> SetupHardware {
        let s = self.0.borrow();
        SetupHardware {
            machine: "a test machine".into(),
            ram_mb: 8192,
            graphics: vec!["One graphics card; no compute stack installed.".into()],
            camera: String::new(),
            camera_ok: false,
            camera_kept: s.camera_kept,
            mac: String::new(),
            firmware: s.cards.iter().filter(|c| c.firmware).map(|c| format!("{}: {}", c.title, if c.st == St::Installed { "installed" } else { "not installed" })).collect(),
            window: false,
            cloud: false,
        }
    }

    fn services(&mut self) -> SetupServices {
        let s = self.0.borrow();
        let k3s = s.cards.iter().find(|c| c.id == "k3s").map(|c| c.st);
        SetupServices {
            k3s: match (k3s, s.k3s_running) {
                (Some(St::Installed), true) => "Running".into(),
                (Some(St::Installed), false) => "Stopped".into(),
                (Some(St::Installing), _) => "Installing".into(),
                _ => "Not installed".into(),
            },
            k3s_installed: k3s == Some(St::Installed),
            k3s_running: s.k3s_running,
            can_change: s.admin && k3s == Some(St::Installed),
            addons: Vec::new(),
        }
    }

    fn k3s(&mut self, start: bool) -> Result<String, String> {
        let mut s = self.s();
        MemSetup::need_admin(&s)?;
        if !s.cards.iter().any(|c| c.id == "k3s" && c.st == St::Installed) {
            return Err("k3s is not installed: install it from the Setup page first.".into());
        }
        s.k3s_running = start;
        s.audit.push(format!("quickinstall.k3s.{}", if start { "start" } else { "stop" }));
        Ok(if start { "k3s is starting. The card says Running when the node is ready.".into() } else { "k3s was stopped.".into() })
    }

    fn restart(&mut self) -> Result<String, String> {
        let mut s = self.s();
        MemSetup::need_admin(&s)?;
        s.restarts += 1;
        s.restart_pending = false;
        s.audit.push("power.reboot restricted firmware pack".into());
        Ok("Restarting…".into())
    }

    fn delete_camera_download(&mut self) -> Result<String, String> {
        let mut s = self.s();
        MemSetup::need_admin(&s)?;
        if s.camera_kept == 0 {
            return Err("There is no camera firmware download to delete.".into());
        }
        let n = std::mem::take(&mut s.camera_kept);
        s.audit.push(format!("quickinstall.camera.delete-download {n} bytes"));
        Ok(format!("Deleted the camera firmware download ({:.1} MB). The installed firmware is untouched.", n as f64 / 1e6))
    }

    fn plan_remove(&mut self, id: &str) -> Result<SetupRemoval, String> {
        let mut s = self.s();
        MemSetup::need_admin(&s)?;
        let Some(i) = s.cards.iter().position(|c| c.id == id) else { return Err(format!("There is no setup item called \"{id}\".")) };
        let c = s.cards[i].clone();
        if c.st != St::Installed || c.firmware {
            return Err(format!("{} is not something IYAKKI can remove right now.", c.title));
        }
        let needed_by: Vec<String> = s.cards.iter().filter(|o| o.st == St::Installed && o.needs.contains(&c.id)).map(|o| o.title.to_string()).collect();
        s.reviewed = Some(c.id.into());
        Ok(SetupRemoval {
            id: c.id.into(),
            title: c.title.into(),
            goes: vec![format!("{} and its files", c.title)],
            stays: vec!["Everything else on this computer".into()],
            data: if c.has_data { vec![format!("The data {} keeps (its models)", c.title)] } else { Vec::new() },
            frees: if c.has_data { "about 4 GB".into() } else { String::new() },
            data_dependants: s.cards.iter().filter(|o| o.st == St::Installed && o.needs.contains(&c.id) && o.own_data).map(|o| o.title.to_string()).collect(),
            needed_by,
            notes: Vec::new(),
            data_required: false,
        })
    }

    fn remove(&mut self, id: &str, delete_data: bool, with_dependants: bool) -> Result<String, String> {
        let r = {
            let s = self.0.borrow();
            if s.reviewed.as_deref() != Some(id) {
                return Err("Read what removing it does first: there is no review of this item.".into());
            }
            s.cards.iter().find(|c| c.id == id).map(|c| (c.title, c.has_data))
        };
        let Some((title, has_data)) = r else { return Err(format!("There is no setup item called \"{id}\".")) };
        // read again: what needs it may have changed since the person looked
        let mut review = self.plan_remove(id)?;
        if delete_data && !has_data {
            review.data.clear();
        }
        if let Some(why) = review.blocked(delete_data, with_dependants) {
            return Err(why);
        }
        let mut s = self.s();
        if with_dependants {
            let deps: Vec<usize> = s.cards.iter().enumerate().filter(|(_, o)| o.st == St::Installed && o.needs.contains(&id)).map(|(i, _)| i).collect();
            for i in deps {
                s.cards[i].st = St::Missing;
                let dep = s.cards[i].id.to_string();
                let dd = delete_data && s.cards[i].has_data;
                s.removed.push((dep.clone(), dd));
                s.audit.push(format!("quickinstall.uninstall {dep} data={}", if delete_data { "deleted" } else { "kept" }));
            }
        }
        if let Some(c) = s.cards.iter_mut().find(|c| c.id == id) {
            c.st = St::Missing;
        }
        s.reviewed = None;
        s.removed.push((id.to_string(), delete_data && has_data));
        s.audit.push(format!("quickinstall.uninstall {id} data={}", if delete_data { "deleted" } else { "kept" }));
        Ok(format!("Removed {title}.{}", if delete_data && has_data { " Its data was deleted too." } else { " Its data was kept." }))
    }

    fn set_show_all_ai(&mut self, on: bool) -> Result<String, String> {
        let mut s = self.s();
        if !s.admin {
            return Err("Only an administrator can show all AI tools (your role is guest). Ask an administrator.".into());
        }
        if !on {
            return Err("Turn Show all AI tools off in Settings, Cloud mode.".into());
        }
        s.show_all_ai = true;
        s.audit.push("settings.show_all_ai on".into());
        Ok("Show all AI tools: on. Tools this machine's hardware does not suit are listed as not recommended.".into())
    }

    fn act(&mut self, card: &str, extra: &str) -> Result<SetupStep, String> {
        let mut s = self.s();
        MemSetup::need_admin(&s)?;
        let Some(i) = s.cards.iter().position(|c| c.id == card) else { return Err(format!("There is no setup item called \"{card}\".")) };
        if s.cards[i].st != St::Installed {
            return Err(format!("{} is not installed: it has no such button.", s.cards[i].title));
        }
        match (card, extra) {
            ("python", "verify") => {
                s.acted.push((card.into(), extra.into()));
                s.audit.push("quickinstall.python.verify".into());
                Ok(SetupStep::Done("The self-test passed: Python 3 answered.".into()))
            }
            ("ollama", "move") => {
                s.plan = Some(vec![i]);
                s.plan_review = vec!["The models are copied into a volume of the cluster; the host's copy stays where it is.".into()];
                Ok(SetupStep::Plan(SetupPlan { title: "Move Ollama into the cluster?".into(), lines: vec!["1. Ollama · about 900 MB".into()], review: s.plan_review.clone() }))
            }
            ("ollama", "undo") => {
                s.plan = Some(Vec::new());
                s.plan_review = vec!["Everything the install set up is taken away.".into()];
                Ok(SetupStep::Plan(SetupPlan { title: "Undo what Ollama set up?".into(), lines: vec!["It is taken away; nothing else changes.".into()], review: s.plan_review.clone() }))
            }
            _ => Err("This card has no such button.".into()),
        }
    }

    fn plan_now(&mut self) -> Option<SetupPlan> {
        let s = self.0.borrow();
        let steps = s.plan.as_ref()?;
        let web = steps.iter().any(|i| s.cards[*i].id == "webengine");
        if !web {
            return None;
        }
        let total: u32 = steps.iter().map(|i| s.cards[*i].mb).sum();
        let mut lines: Vec<String> = steps.iter().enumerate().map(|(n, i)| format!("{}. {} · about {} MB", n + 1, s.cards[*i].title, s.cards[*i].mb)).collect();
        lines.push(format!("Total download: about {total} MB"));
        let review = if s.reading { MemSetup::READING.to_string() } else { "Full web engine 1.4, about 92 MB, from your store.".to_string() };
        Some(SetupPlan { title: "Install Full web engine?".into(), lines, review: vec![review] })
    }

    fn details(&mut self, id: &str) -> Result<SetupDetails, String> {
        let s = self.0.borrow();
        let Some(c) = s.cards.iter().find(|c| c.id == id) else { return Err(format!("There is no setup item called \"{id}\".")) };
        let state = match c.st {
            St::Missing => "not installed",
            St::Installing => "being installed",
            St::Installed => "installed",
            St::Failed => "the last attempt failed",
        };
        let needed_by: Vec<&str> = s.cards.iter().filter(|o| o.needs.contains(&c.id)).map(|o| o.title).collect();
        let mut rows = vec![("Size and time".to_string(), format!("about {} MB", c.mb)), ("Licence".into(), "Apache-2.0".into()), ("Where it goes".into(), "this computer".into())];
        if !c.needs.is_empty() {
            rows.push(("Needs".into(), c.needs.join(", ")));
        }
        if !needed_by.is_empty() {
            rows.push(("Needed by".into(), needed_by.join(", ")));
        }
        rows.push(("On this machine".into(), state.into()));
        rows.push(("Item id".into(), c.id.into()));
        rows.push(("Same as typing".into(), format!("iyakki quick-install {}", c.id)));
        Ok(SetupDetails { id: c.id.into(), title: c.title.into(), about: c.about.into(), recommended: if c.recommended { "Needed by the assistant's local models".into() } else { String::new() }, rows, notes: Vec::new(), deploys_to: c.id == "ollama" })
    }

    fn accept_licence_with(&mut self, id: &str, route: &str, folder: &str, with_option: bool) -> Result<String, String> {
        let known = ["", "download", "folder", "received", "link"];
        if !known.contains(&route) || (matches!(route, "received" | "link") && id != "fw-hardware") {
            return Err(format!("This computer cannot take the files from \"{route}\"."));
        }
        if route == "folder" && folder.trim().is_empty() {
            return Err("Choose the folder or USB stick with the firmware files.".into());
        }
        let said = self.accept_licence(id, if route == "folder" { folder } else { "" })?;
        self.s().accepted_with.push((id.into(), route.into(), folder.into(), with_option));
        Ok(said)
    }

    fn manage_clusters(&mut self) -> Option<(String, String)> {
        Some(("settings".into(), "clusters".into()))
    }

    fn clusters(&mut self) -> Vec<SetupCluster> {
        let s = self.s();
        if s.clusters.len() < 2 {
            Vec::new()
        } else {
            s.clusters.clone()
        }
    }

    fn use_cluster(&mut self, id: &str) -> Result<String, String> {
        let mut s = self.s();
        MemSetup::need_admin(&s)?;
        let Some(at) = s.clusters.iter().position(|c| c.id == id) else { return Err("There is no such cluster.".into()) };
        if s.clusters[at].active {
            return Err(format!("Installs already go to {}.", s.clusters[at].name));
        }
        for c in s.clusters.iter_mut() {
            c.active = false;
        }
        s.clusters[at].active = true;
        let name = s.clusters[at].name.clone();
        let line = format!("cluster.switch cluster \"{name}\" ({})", s.clusters[at].kind);
        s.audit.push(line);
        Ok(format!("Installs go to {name} now."))
    }
}
