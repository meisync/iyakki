//! STORE's Setup page on the UI SDK, the shell's side (row F-SDK-1083): the app's `SetupPort` over the same Setup engine the usual Store screen's Setup tab runs
//! (`iyakki_tile_store::store::setup::Setup` with the quick-install facet, the hardware facts and the services port behind the shell's `CxPort`), so a card here says what
//! the card of the usual screen says, an install starts the same jobs (the ones beside the clock), and every change leaves the same audit lines and obeys the same rule
//! (administrators only, the plan first, a firmware pack's licence first, the restart asked twice).
//!
//! The engine is driven, not copied: [`SetupDriver`] holds one `Setup` and turns its cards, plans and notes into the port's plain answers. What the SDK page does not do yet
//! stays on the usual screen: the hardware firmware's cable and received-files routes and the NVIDIA option, the popups with the technical details and the cluster switcher.

use iyakki_tile_api::store_qi::{self as qi, Item};
use iyakki_tile_store::port::StorePort as TileStorePort;
use iyakki_tile_store::setup_svc::K3s;
use iyakki_tile_store::store::setup::remove::{Phase, RemoveCard};
use iyakki_tile_store::store::setup::{short_about, size_text, Act, Card, CardState, Gk, Setup};
use iyakki_ui_sdk::setup::{SetupCluster, SetupCard, SetupDetails, SetupExtra, SetupHardware, SetupLicence, SetupPage, SetupPlan, SetupPort, SetupRemoval, SetupRoute, SetupSection, SetupServices, SetupStep, SetupTone};

use super::store_port::{install_table, CxPort};
use super::AppCx;

/// What the plan on the screen is besides the engine's own confirm: the voice pack's removal asks its question the same way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Special {
    VoicePackRemove,
    HardwareRemove,
}

/// The section id of a category: its short name in lower case with dashes.
fn section_id(g: Gk) -> String {
    g.short().to_lowercase().replace(' ', "-")
}

pub(crate) struct SetupDriver {
    pub(crate) setup: Setup,
    started: bool,
    /// The ids of the jobs that had ended at the last look (`None` before the first): a job that ended since changes what is installed, whatever
    /// other jobs still run (KI-47007).
    ended_ids: Option<Vec<String>>,
    special: Option<Special>,
}

impl SetupDriver {
    pub(crate) fn new() -> SetupDriver {
        install_table();
        SetupDriver { setup: Setup::new(), started: false, ended_ids: None, special: None }
    }

    fn ensure(&mut self, cx: &dyn TileStorePort) {
        if !self.started {
            let _m = iyakki_shared::stallmark::scope("setup.enter");
            self.setup.enter(cx);
            self.started = true;
        }
    }

    /// The same words and the same permission the tile uses before it changes the machine.
    fn admin(&self, cx: &dyn TileStorePort) -> Result<(), String> {
        if cx.manage_settings() {
            Ok(())
        } else {
            Err(format!("Only an administrator can install software for the whole machine (your role is {}). Ask an administrator.", cx.role_name()))
        }
    }

    fn tone(card: &Card) -> SetupTone {
        match &card.state {
            CardState::Installing(_) => SetupTone::Busy,
            CardState::Failed => SetupTone::Bad,
            CardState::Installed => SetupTone::Good,
            CardState::NotRunnable(_) | CardState::Earlier | CardState::Elsewhere => SetupTone::Warn,
            CardState::Checking | CardState::Missing => SetupTone::Plain,
        }
    }

    /// The extra buttons of a card: what the usual screen's popup offers besides its main button and Remove.
    fn extras_of(&self, cx: &dyn TileStorePort, item: Item, ds: &Option<(String, String)>) -> Vec<SetupExtra> {
        let mut v = Vec::new();
        if !self.setup.admin {
            return v;
        }
        let c = self.setup.card(item);
        let extra = |id: &str, label: &str, danger: bool| SetupExtra { id: id.into(), label: label.into(), danger };
        match item {
            Item::Ollama if self.setup.ollama_on_host() && self.setup.running_job(Item::Ollama).is_none() => {
                v.push(extra("ollama-move", "Move into the cluster", false));
                v.push(extra("ollama-fresh", "Start fresh in the cluster", false));
            }
            Item::VoicePack if matches!(c.state, CardState::Installed | CardState::Earlier) => v.push(extra("voicepack-remove", "Remove the voice pack (undo)", true)),
            Item::DataScience if matches!(c.state, CardState::Installed) => {
                let st = ds.as_ref().map(|s| s.0.as_str());
                if matches!(st, Some("current" | "upgrade")) {
                    v.push(extra("datasci-verify", "Run the self-test", false));
                }
                if st == Some("upgrade") {
                    v.push(extra("datasci-upgrade", "Upgrade to this IYAKKI's pins", false));
                }
            }
            Item::FwHardware if matches!(c.state, CardState::Installed) => v.push(extra("hw-remove", "Remove the extra firmware", true)),
            Item::FfmpegLibs if self.setup.card(Item::K3s).running == Some(true) && !self.setup.build_unavailable(cx) => v.push(extra("build-here", "Build it here (k3s)", false)),
            _ => {}
        }
        v
    }

    /// Why this machine does not suit the tool, for the card's own mark (KI-10301): the hardware profile's reason, or too little memory.
    fn not_recommended(&self, item: Item) -> String {
        let m = &self.setup.machine;
        if let iyakki_tile_store::ai::Vis::NotRecommended(r) = m.ai_vis(item) {
            return r;
        }
        if m.too_small(item) {
            return format!("it needs about {} GB of memory and this machine has {:.1} GB", item.min_ram_mb().div_ceil(1024), m.ram_mb as f64 / 1024.0);
        }
        String::new()
    }

    fn card(&self, item: Item, extras: Vec<SetupExtra>) -> SetupCard {
        let c = self.setup.card(item);
        let notes = c.notes.clone();
        let blocked = c.blocked;
        SetupCard {
            id: item.id().into(),
            title: item.title().into(),
            about: short_about(item).into(),
            chip: c.chip.clone(),
            tone: SetupDriver::tone(&c),
            button: if matches!(c.act, Act::None) { String::new() } else { c.label.clone() },
            blocked,
            notes,
            deps: c.deps.clone().unwrap_or_default(),
            recommended: c.reason.map(str::to_string).unwrap_or_default(),
            size: size_text(item),
            version: c.version.clone(),
            update: c.update.clone().unwrap_or_default(),
            can_remove: self.setup.can_remove(item),
            not_recommended: self.not_recommended(item),
            extras,
        }
    }

    pub(crate) fn page(&mut self, cx: &dyn TileStorePort) -> SetupPage {
        let _m = iyakki_shared::stallmark::scope("setup.page");
        self.ensure(cx);
        self.setup.tick(cx);
        // the jobs are read on every look (the tile reads them on its own beat), and what is installed again when one ended
        self.setup.refresh_jobs(cx);
        // a job that ended since the last look changes what is installed, even while another job (a long add-on build) still runs: each item reads
        // its own record again then (KI-47007; it used to wait for the moment when no job ran at all)
        let ended: Vec<String> = self.setup.jobs.iter().filter(|j| !j.running()).map(|j| j.id.clone()).collect();
        if self.ended_ids.as_ref().is_some_and(|before| ended.iter().any(|id| !before.contains(id))) {
            self.setup.forget_slow_facts();
            self.setup.fixed = false;
            self.setup.latest.clear();
            self.setup.refresh_facts(cx);
        }
        self.ended_ids = Some(ended);
        let m = &self.setup.machine;
        let model = if m.model.is_empty() { "unknown model".to_string() } else { m.model.clone() };
        let machine = format!("{model}, {} GB of memory, {} graphics card{}", m.ram_mb.div_ceil(1024), m.gpus, if m.gpus == 1 { "" } else { "s" });
        // the toolkit's state is read with the slow facts (every ten seconds), not at every look
        let ds = self.setup.datasci.clone();
        let sections = self
            .setup
            .sections()
            .into_iter()
            .map(|s| SetupSection { id: section_id(s.gk), title: s.gk.title().into(), note: s.gk.note().into(), cards: s.items.iter().map(|i| self.card(*i, self.extras_of(cx, *i, &ds))).collect() })
            .collect();
        let mut notice = None;
        let mut removing = None;
        if let Some(c) = self.setup.rm.as_ref() {
            match &c.phase {
                Phase::Running => removing = Some(format!("Removing {}: {}", c.item.title(), self.setup.rm_progress.lock().map(|p| p.clone()).unwrap_or_default())),
                Phase::Done(m) => notice = Some((m.clone(), true)),
                Phase::Failed(e) => notice = Some((e.clone(), false)),
                Phase::Review => {}
            }
        }
        if notice.is_some() {
            // the answer is given once, then the card is closed
            self.setup.rm = None;
        }
        // what a thread of the engine said (k3s, the voice pack's removal, the toolkit's self-test) is given once, too
        if notice.is_none() {
            notice = self.setup.note.take();
        }
        let mut working: Vec<String> = self
            .setup
            .jobs
            .iter()
            .filter(|j| j.running())
            .filter_map(|j| qi::item_of(j).map(|i| (i, j)))
            .map(|(i, j)| match j.progress {
                Some(p) => format!("Installing {} ({:.0} %)", i.title(), p.clamp(0.0, 100.0)),
                None => format!("Installing {}", i.title()),
            })
            .collect();
        working.extend(removing);
        let recommended = self.setup.eligible().into_iter().filter(|i| self.setup.recommended(*i).is_some() && i.runs_as_job() && self.setup.running_job(*i).is_none()).count();
        let restart_pending = Item::ALL.iter().any(|i| i.fw_def().is_some() && self.setup.fw_reboot_pending(*i)) || self.setup.hw_reboot_pending();
        SetupPage { machine, admin: self.setup.admin, sections, working, recommended, restart_pending, checking: self.setup.facts.is_none(), notice, ai_line: self.setup.machine.ai_line().unwrap_or_default(), hidden_ai: self.setup.machine.hidden_ai_note().unwrap_or_default(), show_all_ai: self.setup.machine.show_all_ai }
    }

    /// The plan the engine holds, as the port's plain answer.
    fn plan(&self) -> Option<SetupPlan> {
        if self.special == Some(Special::HardwareRemove) {
            return Some(SetupPlan {
                title: "Remove the extra firmware?".into(),
                lines: vec!["1. The driver pack and the downloaded pieces of the extra firmware are removed.".into()],
                review: vec!["Drivers that already loaded the files keep them until the next restart.".into()],
            });
        }
        if self.special == Some(Special::VoicePackRemove) {
            return Some(SetupPlan {
                title: "Remove the voice pack?".into(),
                lines: vec!["1. The speech engines that were set before come back (when you have not changed them since).".into(), "2. The models the pack downloaded are deleted from Lemonade.".into()],
                review: vec!["Nothing else on this computer changes.".into()],
            });
        }
        let c = self.setup.confirm.as_ref()?;
        let mut lines = Setup::confirm_lines(c);
        if c.steps.is_empty() {
            // an item with a job of its own (Apple's camera firmware) is not a step of the installer's order: name the targets
            lines = c.targets.iter().enumerate().map(|(n, t)| format!("{}. {} · {}", n + 1, t.title(), size_text(*t))).collect();
        }
        Some(SetupPlan { title: c.title.clone(), lines, review: c.review.clone() })
    }

    pub(crate) fn press(&mut self, cx: &dyn TileStorePort, id: &str) -> Result<SetupStep, String> {
        self.ensure(cx);
        let item = Item::parse(id).filter(|i| self.setup.eligible().contains(i)).ok_or_else(|| format!("There is no setup item called \"{id}\" on this machine."))?;
        self.special = None;
        self.setup.note = None;
        self.setup.confirm = None;
        self.setup.fw_ask = None;
        self.setup.hw_ask = false;
        self.setup.reboot_ask = false;
        self.setup.request = None;
        let card = self.setup.card(item);
        // a button that installs shows its plan first, always: the tile starts the job at once, the SDK page asks for a yes on the steps
        let own_flow = item.fw_def().is_some() || matches!(item, Item::FwHardware | Item::VoicePack | Item::FfmpegLibs | Item::MacHost | Item::BrowserPackage);
        if matches!(card.act, Act::Install | Act::Retry | Act::Reinstall | Act::Update | Act::OwnCopy) && !own_flow {
            if card.blocked {
                return Err(card.notes.iter().find(|n| n.1).map(|n| n.0.clone()).unwrap_or_else(|| format!("{} cannot be installed here.", item.title())));
            }
            self.admin(cx)?;
            if let Some(why) = Setup::cluster_refusal(cx, item) {
                return Err(why);
            }
            if self.setup.running_job(item).is_some() {
                return Err(format!("{} is being installed: its progress is beside the clock.", item.title()));
            }
            let title = match card.act {
                Act::Retry => format!("Try {} again?", item.title()),
                Act::Reinstall => format!("Reinstall {}?", item.title()),
                Act::Update => format!("Upgrade {}?", item.title()),
                Act::OwnCopy => format!("Install IYAKKI's own copy of {}?", item.title()),
                _ => format!("Install {}?", item.title()),
            };
            self.setup.confirm = Some(self.setup.plan_for(vec![item], title));
            return self.plan().map(SetupStep::Plan).ok_or_else(|| "There is no plan.".to_string());
        }
        self.setup.press(item, cx);
        if card.act == Act::SignIn {
            return Ok(SetupStep::Done(format!("The sign-in of {} is opening.", item.title())));
        }
        if let Some(p) = self.plan() {
            return Ok(SetupStep::Plan(p));
        }
        if let Some(it) = self.setup.fw_ask.take() {
            let d = it.fw_def().ok_or_else(|| format!("{} is not a firmware pack.", it.title()))?;
            return Ok(SetupStep::Licence(SetupLicence { id: it.id().into(), title: d.title.clone(), vendor: d.vendor.clone(), licence: d.licence_note.clone(), without: d.without.clone(), folder_ok: true, routes: Vec::new(), option: None }));
        }
        if std::mem::take(&mut self.setup.hw_ask) {
            let v = self.setup.hw_view.clone().unwrap_or_default();
            let vendors = v.vendors.iter().map(|(t, c)| format!("{t}: {c}")).collect::<Vec<_>>().join("; ");
            let licence = if vendors.is_empty() { v.summary.clone() } else { format!("{} The licences by vendor: {vendors}.", v.summary) };
            let mut routes = Vec::new();
            if v.staging.is_some() {
                routes.push(SetupRoute { id: "received".into(), label: "The files the other computer sent".into() });
            }
            if v.link_iface.is_some() {
                routes.push(SetupRoute { id: "link".into(), label: "The other computer's internet through the cable (for this job only)".into() });
            }
            let option = self.setup.machine.nvidia.then(|| SetupRoute { id: "nvidia".into(), label: "Also the NVIDIA firmware".into() });
            return Ok(SetupStep::Licence(SetupLicence { id: Item::FwHardware.id().into(), title: Item::FwHardware.title().into(), vendor: "the vendors of the firmware this computer asks for".into(), licence, without: "the devices that ask for these files may not work".into(), folder_ok: true, routes, option }));
        }
        if std::mem::take(&mut self.setup.reboot_ask) {
            return Ok(SetupStep::RestartAsk);
        }
        if let Some((app, it)) = self.setup.request.take() {
            return Ok(SetupStep::Open(app, it));
        }
        match self.setup.note.take() {
            Some((m, true)) => Ok(SetupStep::Done(m)),
            Some((m, false)) => Err(m),
            None => Ok(SetupStep::Done(format!("{}: nothing to do now.", item.title()))),
        }
    }

    pub(crate) fn set_show_all_ai(&mut self, cx: &dyn TileStorePort, on: bool) -> Result<String, String> {
        self.ensure(cx);
        if !on {
            return Err("Turn Show all AI tools off in Settings, Cloud mode.".into());
        }
        self.setup.note = None;
        self.setup.show_all_ai_tools(cx);
        match self.setup.note.take() {
            Some((m, true)) => Ok(m),
            Some((m, false)) => Err(m),
            None => Err("Show all AI tools was not changed.".into()),
        }
    }

    /// The review of a removal as the port's plain answer.
    fn removal_of(c: &RemoveCard) -> SetupRemoval {
        let (kept, deleted) = (&c.plan.review_kept, &c.plan.review_deleted);
        SetupRemoval {
            id: c.item.id().into(),
            title: c.item.title().into(),
            goes: kept.goes.clone(),
            stays: kept.stays.clone(),
            data: deleted.data.clone(),
            frees: if deleted.data.is_empty() { String::new() } else { deleted.space_if_ticked.clone() },
            needed_by: c.deps.iter().map(|d| d.title().to_string()).collect(),
            data_dependants: c.data_deps.iter().map(|d| d.title().to_string()).collect(),
            notes: kept.notes.iter().chain(c.warn.iter()).cloned().collect(),
            data_required: c.plan.data_requires,
        }
    }

    pub(crate) fn plan_remove(&mut self, cx: &dyn TileStorePort, id: &str) -> Result<SetupRemoval, String> {
        self.ensure(cx);
        let item = Item::parse(id).filter(|i| self.setup.eligible().contains(i)).ok_or_else(|| format!("There is no setup item called \"{id}\" on this machine."))?;
        self.setup.note = None;
        self.setup.rm = None;
        self.setup.open_remove(item, cx);
        match self.setup.rm.as_ref() {
            Some(c) => Ok(SetupDriver::removal_of(c)),
            None => Err(self.setup.note.take().map(|n| n.0).unwrap_or_else(|| format!("{} is not something IYAKKI can remove right now.", item.title()))),
        }
    }

    pub(crate) fn remove(&mut self, cx: &dyn TileStorePort, id: &str, delete_data: bool, with_dependants: bool) -> Result<String, String> {
        self.ensure(cx);
        self.admin(cx)?;
        let item = Item::parse(id).ok_or_else(|| format!("There is no setup item called \"{id}\"."))?;
        let Some(c) = self.setup.rm.as_mut().filter(|c| c.item == item && c.phase == Phase::Review) else {
            return Err("Read what removing it does first: there is no review of this item.".into());
        };
        if let Some(why) = SetupDriver::removal_of(c).blocked(delete_data, with_dependants) {
            return Err(why);
        }
        c.delete_data = delete_data;
        c.with_deps = with_dependants;
        self.setup.start_remove(cx);
        match self.setup.rm.as_ref().map(|c| c.phase.clone()) {
            Some(Phase::Done(m)) => {
                self.setup.rm = None;
                Ok(m)
            }
            Some(Phase::Failed(e)) => {
                self.setup.rm = None;
                Err(e)
            }
            _ => Ok(format!("Removing {}… its progress is on the page.", item.title())),
        }
    }

    /// A card's extra button: a plan or a question to read first, or the thing done (the self-test).
    pub(crate) fn act(&mut self, cx: &dyn TileStorePort, card: &str, extra: &str) -> Result<SetupStep, String> {
        self.ensure(cx);
        let item = Item::parse(card).filter(|i| self.setup.eligible().contains(i)).ok_or_else(|| format!("There is no setup item called \"{card}\" on this machine."))?;
        self.admin(cx)?;
        self.special = None;
        self.setup.note = None;
        self.setup.confirm = None;
        let ds = if item == Item::DataScience { Some(cx.setup_svc().datasci_state(cx.data_dir())) } else { None };
        if !self.extras_of(cx, item, &ds).iter().any(|e| e.id == extra) {
            return Err(format!("{} has no button \"{extra}\" now.", item.title()));
        }
        match extra {
            "ollama-move" | "ollama-fresh" => {
                self.setup.ollama_review(if extra == "ollama-move" { qi::ollama_cluster::Mode::Move } else { qi::ollama_cluster::Mode::Fresh }, cx);
            }
            "build-here" => self.setup.build_here(cx),
            "hw-remove" => {
                self.special = Some(Special::HardwareRemove);
                return self.plan().map(SetupStep::Plan).ok_or_else(|| "There is no plan.".to_string());
            }
            "voicepack-remove" => {
                if self.setup.running_job(Item::VoicePack).is_some() {
                    return Err("The voice pack is being installed: remove it when that is done.".into());
                }
                self.special = Some(Special::VoicePackRemove);
                return self.plan().map(SetupStep::Plan).ok_or_else(|| "There is no plan.".to_string());
            }
            "datasci-verify" => {
                self.setup.verify_toolkit(cx);
                return match self.setup.note.take() {
                    Some((m, true)) => Ok(SetupStep::Done(m)),
                    Some((m, false)) => Err(m),
                    None => Err("The self-test did not run.".into()),
                };
            }
            "datasci-upgrade" => {
                self.setup.ds_state = ds;
                if self.setup.ds_state.as_ref().map(|s| s.0.as_str()) != Some("upgrade") {
                    return Err("The toolkit is not behind this IYAKKI's pins: nothing to upgrade.".into());
                }
                if self.setup.running_job(Item::DataScience).is_some() {
                    return Err("The toolkit is being installed: its progress is beside the clock.".into());
                }
                self.setup.confirm = Some(self.setup.plan_for(vec![Item::DataScience], "Upgrade the data science toolkit?".into()));
            }
            _ => return Err(format!("{} has no button \"{extra}\".", item.title())),
        }
        if let Some(p) = self.plan() {
            return Ok(SetupStep::Plan(p));
        }
        match self.setup.note.take() {
            Some((m, true)) => Ok(SetupStep::Done(m)),
            Some((m, false)) => Err(m),
            None => Err(format!("{}: nothing to do now.", item.title())),
        }
    }

    /// The facts and technical details of a card (the usual screen's popup body).
    /// The clusters of the person with the one in use marked (the usual screen's switcher rows); empty with one cluster or for a guest.
    pub(crate) fn clusters(&mut self, cx: &dyn TileStorePort) -> Vec<SetupCluster> {
        cx.cluster_host(0, "").rows().into_iter().map(|r| SetupCluster { id: r.id, name: r.name, kind: r.kind, state: r.state, gpu: r.gpu, active: r.active }).collect()
    }

    /// The same switch the usual screen's popup makes (the registry's role check and the audit line `cluster.switch`); only an administrator changes where installs go.
    pub(crate) fn use_cluster(&mut self, cx: &dyn TileStorePort, id: &str) -> Result<String, String> {
        self.admin(cx)?;
        let mut host = cx.cluster_host(0, "");
        if host.rows().iter().any(|r| r.id == id && r.active) {
            return Err("Installs already go to that cluster.".into());
        }
        let e = host.switch_to(id)?;
        Ok(format!("Installs go to {} now.", e.phrase()))
    }

    pub(crate) fn details(&mut self, cx: &dyn TileStorePort, id: &str) -> Result<SetupDetails, String> {
        self.ensure(cx);
        let item = Item::parse(id).filter(|i| self.setup.eligible().contains(i)).ok_or_else(|| format!("There is no setup item called \"{id}\" on this machine."))?;
        let c = self.setup.card(item);
        self.setup.cluster = Some(Setup::active_cluster(cx));
        let mut rows = vec![("Size and time".to_string(), size_text(item)), ("Licence".into(), item.licence().to_string()), ("Where it goes".into(), iyakki_tile_store::store::setup::where_text(item).to_string())];
        if let Some(t) = self.setup.deploy_text(item) {
            rows.push(("Deploys to".into(), t));
        }
        let needs = item.needs();
        if let Some(d) = &c.deps {
            rows.push(("Needs".into(), d.clone()));
        } else if !needs.is_empty() {
            rows.push(("Needs".into(), format!("{} (already on this machine)", needs.iter().map(|n| n.title()).collect::<Vec<_>>().join(", "))));
        }
        let by = self.setup.needed_by(item);
        if !by.is_empty() {
            rows.push(("Needed by".into(), by.iter().map(|n| n.title()).collect::<Vec<_>>().join(", ")));
        }
        if item.min_ram_mb() > 0 {
            rows.push(("Memory".into(), format!("about {} GB or more", item.min_ram_mb().div_ceil(1024))));
        }
        if !(item == Item::Ollama && self.setup.ollama_on_host()) {
            rows.extend(item.info().res_lines.iter().cloned());
        }
        rows.push(("On this machine".into(), self.setup.presence(item).map_or("not read yet".to_string(), |p| p.word())));
        rows.push(("Item id".into(), item.id().into()));
        if item.runs_as_job() {
            let steps = qi::order(item, &|i| self.setup.present(i));
            rows.push(("Installer steps".into(), qi::order_text(&steps)));
            rows.push(("Same as typing".into(), format!("iyakki quick-install {}", item.id())));
        }
        Ok(SetupDetails { id: item.id().into(), title: item.title().into(), about: item.about().into(), recommended: c.reason.map(str::to_string).unwrap_or_default(), rows, notes: c.notes.clone(), deploys_to: iyakki_tile_store::store::setup::deploys_to_cluster(item) })
    }

    /// The plan on the screen as it reads now (the engine reads a package card on a thread).
    pub(crate) fn plan_now(&mut self, cx: &dyn TileStorePort) -> Option<SetupPlan> {
        self.setup.tick(cx);
        self.plan()
    }

    pub(crate) fn plan_recommended(&mut self, cx: &dyn TileStorePort) -> Result<SetupPlan, String> {
        self.ensure(cx);
        self.admin(cx)?;
        let c = self.setup.plan_all();
        if c.targets.is_empty() {
            return Err("Nothing is recommended for this machine that is not installed.".into());
        }
        self.setup.confirm = Some(c);
        self.plan().ok_or_else(|| "There is no plan.".into())
    }

    pub(crate) fn plan_section(&mut self, cx: &dyn TileStorePort, section: &str) -> Result<SetupPlan, String> {
        self.ensure(cx);
        self.admin(cx)?;
        let gk = Gk::ALL.into_iter().find(|g| section_id(*g) == section).ok_or_else(|| format!("There is no section called \"{section}\"."))?;
        let c = self.setup.plan_category(gk);
        if c.targets.is_empty() {
            return Err(format!("Nothing in {} is missing that IYAKKI can install here.", gk.title()));
        }
        self.setup.confirm = Some(c);
        self.plan().ok_or_else(|| "There is no plan.".into())
    }

    pub(crate) fn confirm_plan(&mut self, cx: &dyn TileStorePort) -> Result<String, String> {
        self.admin(cx)?;
        match self.special.take() {
            Some(Special::HardwareRemove) => return self.setup.hardware_remove(cx),
            Some(Special::VoicePackRemove) => {
                self.setup.note = None;
                self.setup.remove_voice_pack(cx);
                return match self.setup.note.take() {
                    Some((m, true)) => Ok(m),
                    Some((m, false)) => Err(m),
                    None => Ok("Removing the voice pack…".into()),
                };
            }
            None => {}
        }
        if self.setup.confirm.is_none() {
            return Err("There is no plan to confirm: press a card first.".into());
        }
        self.setup.note = None;
        self.setup.start_all(cx);
        match self.setup.note.take() {
            Some((m, true)) => Ok(m),
            Some((m, false)) => Err(m),
            None => Err("Nothing was started.".into()),
        }
    }

    pub(crate) fn cancel_plan(&mut self) {
        self.setup.confirm = None;
        self.special = None;
    }

    pub(crate) fn accept_licence(&mut self, cx: &dyn TileStorePort, id: &str, folder: &str) -> Result<String, String> {
        self.accept_licence_with(cx, id, if folder.trim().is_empty() { "download" } else { "folder" }, folder, false)
    }

    pub(crate) fn accept_licence_with(&mut self, cx: &dyn TileStorePort, id: &str, route: &str, folder: &str, with_nvidia: bool) -> Result<String, String> {
        self.ensure(cx);
        self.admin(cx)?;
        let item = Item::parse(id).ok_or_else(|| format!("There is no setup item called \"{id}\"."))?;
        let source = match route {
            "" | "download" => "download",
            "folder" => "folder",
            "received" | "link" if item == Item::FwHardware => route,
            other => return Err(format!("{} cannot take the files from \"{other}\".", item.title())),
        };
        let from = (source == "folder" && !folder.trim().is_empty()).then(|| std::path::PathBuf::from(folder.trim()));
        if source == "folder" && from.is_none() {
            return Err("Choose the folder or USB stick with the firmware files.".into());
        }
        if let Some(f) = &from {
            if !f.is_absolute() {
                return Err(format!("{folder} is not a folder: give its full path."));
            }
        }
        if item == Item::FwHardware {
            return self.setup.hardware_accept_and_start(cx, source, from, with_nvidia);
        }
        if item.fw_def().is_none() {
            return Err(format!("{} is not a firmware pack.", item.title()));
        }
        self.setup.firmware_accept_and_start(cx, item, from)
    }

    pub(crate) fn hardware(&mut self, cx: &dyn TileStorePort) -> SetupHardware {
        self.ensure(cx);
        self.setup.tick(cx);
        let m = self.setup.machine.clone();
        let mut graphics = Vec::new();
        if m.gpus == 0 {
            graphics.push("No graphics card with a render node was found.".to_string());
        } else {
            graphics.push(format!("{} graphics card{} with a render node.", m.gpus, if m.gpus == 1 { "" } else { "s" }));
        }
        if m.nvidia {
            graphics.push("An NVIDIA card: its compute libraries can be installed from the Software page.".into());
        }
        if m.amd_rocm {
            graphics.push("An AMD card the compute stack can be tried on.".into());
        }
        let camera_note = self.setup.camera_outcome.as_ref().filter(|o| !o.headline.is_empty());
        let camera = if m.camera { camera_note.map_or("The MacBook's camera is on the bus; its firmware is installed from the Software page.".to_string(), |o| o.headline.clone()) } else { String::new() };
        let mac = [self.setup.mac_outcome.as_ref().map(|o| o.headline.clone()).unwrap_or_default(), self.setup.mac_cache.clone()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ");
        let mut firmware: Vec<String> = m.fw.iter().map(|i| format!("{}: {}", i.title(), self.setup.card(*i).chip)).collect();
        if let Some(v) = &self.setup.hw_view {
            firmware.push(v.summary.clone());
            firmware.extend(v.vendors.iter().map(|(t, c)| format!("{t}: {c}")));
        }
        SetupHardware {
            machine: m.model.clone(),
            ram_mb: m.ram_mb,
            graphics,
            camera,
            camera_ok: m.camera && self.setup.camera_outcome.as_ref().is_some_and(|o| o.installed),
            camera_kept: self.setup.camera_kept,
            mac,
            firmware,
            window: m.window,
            cloud: m.cloud,
        }
    }

    pub(crate) fn services(&mut self, cx: &dyn TileStorePort) -> SetupServices {
        self.ensure(cx);
        let st = cx.setup_svc().k3s_state();
        let (installed, running) = (st != K3s::NotInstalled, st == K3s::Running);
        let word = match &st {
            K3s::NotInstalled => "Not installed".to_string(),
            K3s::Stopped => "Stopped".into(),
            K3s::Starting => "Starting…".into(),
            K3s::Running => "Running".into(),
            K3s::Stopping => "Stopping…".into(),
            K3s::Failed(why) => format!("Failed: {why}"),
        };
        let mut addons = Vec::new();
        let (ds, detail) = cx.setup_svc().datasci_state(cx.data_dir());
        if !ds.is_empty() {
            addons.push(("Data science toolkit".to_string(), if detail.is_empty() { ds } else { format!("{ds}: {detail}") }));
        }
        SetupServices { k3s: word, k3s_installed: installed, k3s_running: running, can_change: cx.manage_settings() && matches!(st, K3s::Running | K3s::Stopped | K3s::Failed(_)), addons }
    }

    pub(crate) fn k3s(&mut self, cx: &dyn TileStorePort, start: bool) -> Result<String, String> {
        self.ensure(cx);
        self.admin(cx)?;
        if cx.setup_svc().k3s_state() == K3s::NotInstalled {
            return Err("k3s is not installed: install it from the Software page first.".into());
        }
        self.setup.note = None;
        self.setup.control(cx, Item::K3s, start);
        match self.setup.note.take() {
            Some((m, true)) => Ok(m),
            Some((m, false)) => Err(m),
            None => Ok(if start { "k3s is starting." } else { "k3s is stopping." }.into()),
        }
    }

    pub(crate) fn restart(&mut self, cx: &dyn TileStorePort) -> Result<String, String> {
        self.ensure(cx);
        self.setup.reboot_now(cx)
    }

    pub(crate) fn delete_camera_download(&mut self, cx: &dyn TileStorePort) -> Result<String, String> {
        self.ensure(cx);
        self.admin(cx)?;
        self.setup.refresh_jobs(cx);
        if self.setup.camera_kept == 0 {
            return Err("There is no camera firmware download to delete.".into());
        }
        self.setup.note = None;
        self.setup.delete_download(cx);
        match self.setup.note.take() {
            Some((m, true)) => Ok(m),
            Some((m, false)) => Err(m),
            None => Err("There is no camera firmware download to delete.".into()),
        }
    }
}

/// The port the app is handed: the driver over the shell's context.
pub struct CoreSetupPort {
    cx: AppCx,
    d: SetupDriver,
}

impl CoreSetupPort {
    pub fn new(cx: &AppCx) -> CoreSetupPort {
        CoreSetupPort { cx: cx.clone(), d: SetupDriver::new() }
    }
}

impl SetupPort for CoreSetupPort {
    fn page(&mut self) -> SetupPage {
        self.d.page(&CxPort(&self.cx))
    }
    fn press(&mut self, id: &str) -> Result<SetupStep, String> {
        self.d.press(&CxPort(&self.cx), id)
    }
    fn plan_recommended(&mut self) -> Result<SetupPlan, String> {
        self.d.plan_recommended(&CxPort(&self.cx))
    }
    fn plan_section(&mut self, section: &str) -> Result<SetupPlan, String> {
        self.d.plan_section(&CxPort(&self.cx), section)
    }
    fn confirm_plan(&mut self) -> Result<String, String> {
        self.d.confirm_plan(&CxPort(&self.cx))
    }
    fn cancel_plan(&mut self) {
        self.d.cancel_plan()
    }
    fn accept_licence(&mut self, id: &str, folder: &str) -> Result<String, String> {
        self.d.accept_licence(&CxPort(&self.cx), id, folder)
    }
    fn hardware(&mut self) -> SetupHardware {
        self.d.hardware(&CxPort(&self.cx))
    }
    fn services(&mut self) -> SetupServices {
        self.d.services(&CxPort(&self.cx))
    }
    fn k3s(&mut self, start: bool) -> Result<String, String> {
        self.d.k3s(&CxPort(&self.cx), start)
    }
    fn restart(&mut self) -> Result<String, String> {
        self.d.restart(&CxPort(&self.cx))
    }
    fn delete_camera_download(&mut self) -> Result<String, String> {
        self.d.delete_camera_download(&CxPort(&self.cx))
    }
    fn set_show_all_ai(&mut self, on: bool) -> Result<String, String> {
        self.d.set_show_all_ai(&CxPort(&self.cx), on)
    }
    fn act(&mut self, card: &str, extra: &str) -> Result<SetupStep, String> {
        self.d.act(&CxPort(&self.cx), card, extra)
    }
    fn details(&mut self, id: &str) -> Result<SetupDetails, String> {
        self.d.details(&CxPort(&self.cx), id)
    }
    fn accept_licence_with(&mut self, id: &str, route: &str, folder: &str, with_option: bool) -> Result<String, String> {
        self.d.accept_licence_with(&CxPort(&self.cx), id, route, folder, with_option)
    }
    fn manage_clusters(&mut self) -> Option<(String, String)> {
        Some(CxPort(&self.cx).manage_request())
    }
    fn clusters(&mut self) -> Vec<SetupCluster> {
        self.d.clusters(&CxPort(&self.cx))
    }
    fn use_cluster(&mut self, id: &str) -> Result<String, String> {
        self.d.use_cluster(&CxPort(&self.cx), id)
    }
    fn plan_now(&mut self) -> Option<SetupPlan> {
        self.d.plan_now(&CxPort(&self.cx))
    }
    fn plan_remove(&mut self, id: &str) -> Result<SetupRemoval, String> {
        self.d.plan_remove(&CxPort(&self.cx), id)
    }
    fn remove(&mut self, id: &str, delete_data: bool, with_dependants: bool) -> Result<String, String> {
        self.d.remove(&CxPort(&self.cx), id, delete_data, with_dependants)
    }
}

#[cfg(test)]
#[path = "setup_sdk_tests.rs"]
mod tests;
