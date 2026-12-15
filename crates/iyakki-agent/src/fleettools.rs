//! The assistant's tools for pair groups (F-FLEET-09, chat half) and the one place that asks the core before the hub changes anything
//! (F-FLEET-07). `fleet_status` is free (it reads, through `fleet.read`); `fleet_pair`, `fleet_leave`, `fleet_assign` and `fleet_receive` change
//! who this computer is paired with, or send or accept work, so each ALWAYS asks, even in Auto mode (`agent::hard_ask`), asks the core
//! (`fleet.join`, `fleet.manage`, `fleet.assign`, `fleet.receive`: a card every time) and writes an audit line with ids and numbers, never the
//! goal. The Settings page calls the same [`FleetApi`], so the screen and the chat are one thing.
//!
//! Nothing here reaches the machine or the network itself: it asks the core, then uses the hub (`fleet_hub.rs`), which reads the machine only
//! through the core API (`fleet::OsSource`).

use std::sync::Arc;

use iyakki_core_api::fleet::Fleet;
use serde_json::{json, Value};

use crate::agent::{Risk, ToolDef, Tools};
use crate::chat::ToolSpec;
use crate::cloudkeys::{hex, random};
use crate::fleet::{fingerprint, HeartbeatSource};
use crate::fleet_hub::{Accept, AssignBody, Hub, Status};

pub const STATUS: &str = "fleet_status";
pub const PAIR: &str = "fleet_pair";
pub const LEAVE: &str = "fleet_leave";
pub const ASSIGN: &str = "fleet_assign";
/// F-SDK-8001a: run one command line on a paired computer through the job channel (a pod of its own developer namespace); the result is read with action `result`.
pub const TOOLBOX_JOB: &str = "toolbox_job";
pub const RECEIVE: &str = "fleet_receive";
pub const WORK: &str = "fleet_work";
/// The master's own four calls as tools (F-FLEET-51, 52, 53): `fleet_plan` (asks), `fleet_review` (the card is the ask), `fleet_merge` (asks every time) and `fleet_work_log` (a read).
pub const FLEET_PLAN: &str = "fleet_plan";
pub const FLEET_MEMBER_SET: &str = "fleet_member_set";
pub const FLEET_REVIEW: &str = "fleet_review";
pub const FLEET_MERGE: &str = "fleet_merge";
pub const FLEET_WORK_LOG: &str = "fleet_work_log";
/// Switching between mini PCs from one master (F-FLEET-22; docs/development/MULTI-MACHINE-SWITCH-PLAN.md).
pub const MACHINES_LIST: &str = "machines_list";
pub const MACHINE_SHOW: &str = "machine_show";
pub const MACHINE_BACK: &str = "machine_back";
pub const MACHINE_HOST: &str = "machine_host";
/// Fleet work: a master hands items to members, which report progress and results (F-FLEET-25; docs/development/FLEET-WORK-DESIGN.md).
pub const WORK_STATUS: &str = "work_status";
pub const WORK_ASSIGN: &str = "work_assign";
pub const WORK_CANCEL: &str = "work_cancel";
pub const WORK_PAUSE: &str = "work_pause";
pub const WORK_RESUME: &str = "work_resume";
pub const WORK_CARD: &str = "work_card";
pub const WORK_ROLE: &str = "work_role";
/// Advice about a work item, and the commands a host lets other members ask for (F-FLEET-28).
pub const WORK_SUGGEST: &str = "work_suggest";
pub const WORK_POLICY: &str = "work_policy";
/// Plans (F-FLEET-27): a drawing of items and which waits for which; nothing in it runs until a person accepts it.
pub const WORK_PLAN_PROPOSE: &str = "work_plan_propose";
pub const WORK_PLAN_SHOW: &str = "work_plan_show";
pub const WORK_PLAN_ACCEPT: &str = "work_plan_accept";
pub const WORK_PLAN_REJECT: &str = "work_plan_reject";
/// The limits (F-FLEET-29): the kill switch, the limits in words, and the drain before an update.
pub const WORK_KILL: &str = "work_kill";
pub const WORK_LIMITS: &str = "work_limits";
pub const WORK_DRAIN: &str = "work_drain";
pub const WORK_NAMESPACE: &str = "work_namespace";
/// Hand an AI IDE run on to another computer of the fleet (F-IDE-140).
pub const HAND_ON: &str = "work_hand_on";
pub const WORK_SOURCE: &str = "work_source";

/// The port the channel listens on unless the person's settings say another.
pub const DEFAULT_PORT: u16 = 7671;

pub const PROMPT_RULE: &str = "\nFLEET: a fleet is a pair group of two or more IYAKKI computers. fleet_status shows the fleets, members, their numbers (disk, load, memory), pending join requests and the inbox of work from other members; it never shows a join code. Creating a fleet, offering a one-time join code, joining with a code, approving or removing a member, leaving, sending work (fleet_assign) and accepting or declining work or changing whether work is accepted (fleet_receive) all ask the person every time, and the person on the other computer is asked too. To run one command line (git, cargo, bash) on a paired computer when this computer has no shell, git or cargo, use toolbox_job (it asks every time and shows the line; read the result with action result). Never join, pair or send work the person did not ask for. No secret goes in a task: leave passwords, keys and tokens out; the other computer uses its own vault.";

pub fn is_fleet_tool(n: &str) -> bool {
    matches!(n, STATUS | PAIR | LEAVE | ASSIGN | RECEIVE | WORK | TOOLBOX_JOB)
}

/// A typed command from a tool call: `{"name": "run_tests", "profile": "quick"}` and the like. Arguments are checked by the model.
fn parse_command(c: &Value) -> Result<iyakki_work_model::Command, String> {
    use iyakki_work_model::Command as C;
    let arg = |k: &str| c.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let cmd = match arg("name").as_str() {
        "run_tests" => C::RunTests { profile: arg("profile") },
        "build" => C::Build { target: arg("target") },
        "git_fetch" => C::GitFetch { remote: arg("remote"), branch: arg("branch") },
        "collect_logs" => C::CollectLogs { lines: c.get("lines").and_then(Value::as_u64).unwrap_or(0).min(u32::MAX as u64) as u32 },
        "layer_versions" => C::LayerVersions,
        "shell" => C::Shell { line: arg("line") },
        other => return Err(format!("no command is called {other:?}; the commands are run_tests, build, git_fetch, collect_logs, layer_versions and shell")),
    };
    cmd.check().map_err(|e| e.words)?;
    Ok(cmd)
}

/// A work item's spec from the JSON of a tool call or of a file (`iyakki dev work assign FILE.json`): title, goal, priority, branch, base_commit, rows
/// and an optional typed `command`. A shell command always asks for each run. Checked; nothing is made.
pub(crate) fn spec_from_json(a: &Value) -> Result<iyakki_work_model::WorkSpec, String> {
    let mut spec = iyakki_work_model::WorkSpec::simple(&format!("w-{}", hex(&random::<8>()?)));
    spec.title = text(a, "title").into();
    spec.goal = text(a, "goal").into();
    spec.priority = a.get("priority").and_then(Value::as_u64).unwrap_or(0).min(255) as u8;
    spec.inputs.branch = text(a, "branch").into();
    spec.inputs.base_commit = text(a, "base_commit").into();
    spec.inputs.rows = a.get("rows").and_then(Value::as_array).map(|v| v.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default();
    if let Some(c) = a.get("command").filter(|c| !c.is_null()) {
        let cmd = parse_command(c)?;
        spec.kind = iyakki_work_model::WorkKind::Command;
        if matches!(cmd, iyakki_work_model::Command::Shell { .. }) {
            spec.approval = iyakki_work_model::ApprovalPolicy::AlwaysAsk;
        }
        spec.command = Some(cmd);
    }
    spec.check().map_err(|e| e.words)?;
    Ok(spec)
}

/// The steps of a `work_plan_propose` call: the shape of `task_plan` (title, goal, files, `depends_on` as step numbers from 1) with two more
/// kinds of edge, `optional_on` and `on_failure_of`.
pub(crate) fn parse_plan_steps(a: &Value) -> Result<Vec<iyakki_work_model::PlanStep>, String> {
    let list = a.get("steps").and_then(Value::as_array).ok_or("give `steps`: a list of steps")?;
    let nums = |v: &Value, k: &str| -> Vec<usize> { v.get(k).and_then(Value::as_array).map(|l| l.iter().filter_map(Value::as_u64).map(|n| (n as usize).wrapping_sub(1)).collect()).unwrap_or_default() };
    Ok(list
        .iter()
        .map(|v| {
            let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string();
            iyakki_work_model::PlanStep {
                title: s("title"),
                goal: s("goal"),
                files: v.get("files").and_then(Value::as_array).map(|l| l.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default(),
                depends_on: nums(v, "depends_on"),
                optional_on: nums(v, "optional_on"),
                on_failure_of: nums(v, "on_failure_of"),
            }
        })
        .collect())
}

pub fn is_work_tool(n: &str) -> bool {
    matches!(n, WORK_STATUS | WORK_ASSIGN | WORK_CANCEL | WORK_PAUSE | WORK_RESUME | WORK_CARD | WORK_ROLE | WORK_SUGGEST | WORK_POLICY | WORK_PLAN_PROPOSE | WORK_PLAN_SHOW | WORK_PLAN_ACCEPT | WORK_PLAN_REJECT | WORK_KILL | WORK_LIMITS | WORK_DRAIN | WORK_NAMESPACE | HAND_ON | WORK_SOURCE | FLEET_PLAN | FLEET_MEMBER_SET | FLEET_REVIEW | FLEET_MERGE | FLEET_WORK_LOG)
}

pub fn is_machine_tool(n: &str) -> bool {
    matches!(n, MACHINES_LIST | MACHINE_SHOW | MACHINE_BACK | MACHINE_HOST)
}

/// One computer of the pair group as the Machines switcher shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MachineRow {
    pub fleet: String,
    pub id: String,
    pub name: String,
    pub fingerprint: String,
    /// This computer (the master itself).
    pub me: bool,
    /// `this computer`, `up`, `not reachable`, `not heard yet` or `refused`, in words the person reads.
    pub state: String,
    /// The computer is shown on this one right now.
    pub shown: bool,
    /// Its heartbeat says tasks are running on it.
    pub working: bool,
}

/// What the screen and the tools share: the hub, the core's door and the audit callback.
#[derive(Clone)]
pub struct FleetApi {
    pub hub: Arc<Hub>,
    /// The data folder, for the certificate of the TLS channel (the developer-mode one); none in tests that do not use TLS.
    dir: Option<std::path::PathBuf>,
    gate: Arc<dyn Fleet>,
    source: Arc<dyn HeartbeatSource>,
    /// The relay of F-CORE-17 as the fleet posts to it (F-FLEET-10); none until there is a relay to point at (the owner's, KI-725).
    relay: Option<Arc<dyn crate::fleet_hub::RelayPost>>,
    /// Where the relay's address comes from when no relay was given: asked each time the person switches the relay on, so an address set by
    /// chat after the door was made is used (the machine's own developer-mode relay setting; see [`relay_from_settings`]).
    relay_source: Option<RelaySource>,
    /// This computer's cluster for fleet jobs, asked each time (a cluster may appear after the core started); none in tests that have no cluster (F-FLEET-44).
    cluster: Option<ClusterFn>,
}

/// This computer's cluster as the fleet door needs it (F-FLEET-44): the access, the computer's name and what installs the job runner over it.
pub struct ClusterSeam {
    pub access: Arc<dyn crate::fleet_job_kube::KubeAccess>,
    pub computer: String,
    /// Install the job runner on the hub when it has none; true when this call installed it.
    pub install_runner: Arc<dyn Fn(&Hub) -> bool + Send + Sync>,
}

/// Asked each time: `None` when this computer has no cluster (yet).
pub type ClusterFn = Arc<dyn Fn() -> Option<ClusterSeam> + Send + Sync>;

/// Builds the fleet's post to the relay from the person's settings at the moment it is wanted.
pub type RelaySource = Arc<dyn Fn() -> Result<Arc<dyn crate::fleet_hub::RelayPost>, String> + Send + Sync>;

const NO_RELAY: &str = "there is no relay to connect to yet: give the relay's address first (the relay_switch tool, address argument; an https relay also needs its certificate fingerprint), and nothing is sent anywhere until then";

/// The relay's HTTP wire (F-CORE-33) as the fleet's mailbox post: the same address and certificate fingerprint the developer-mode relay
/// uses, the same fail-closed rules (`relay_link::link_for`). A fetched envelope that does not decode is dropped.
pub struct LinkPost(pub Arc<dyn crate::devmode::relay_link::RelayLink>);

impl crate::fleet_hub::RelayPost for LinkPost {
    fn post(&self, envelope: &[u8], _now_ms: u64) -> Result<(), String> {
        self.0.post(envelope)
    }
    fn fetch(&self, mailbox: &str, _now_ms: u64) -> Result<Vec<crate::devmode::relay::Envelope>, String> {
        Ok(self.0.fetch(mailbox)?.iter().filter_map(|b| crate::devmode::relay::Envelope::decode(b).ok()).collect())
    }
}

/// The fleet's relay from the machine's relay settings in `dir`: its address and, for https, its certificate fingerprint. No address, or an
/// https address without a fingerprint, is an error and nothing is connected to.
pub fn relay_from_settings(dir: &std::path::Path, plain: Arc<dyn iyakki_proxy::Upstream>) -> Result<Arc<dyn crate::fleet_hub::RelayPost>, String> {
    let dm = crate::devmode::DevMode::open(dir);
    let url = dm.relay_url();
    if url.is_empty() {
        return Err(NO_RELAY.into());
    }
    let link = crate::devmode::relay_link::link_for(&url, &dm.relay_pin(), plain)?;
    Ok(Arc::new(LinkPost(Arc::new(link))))
}

fn text<'a>(a: &'a Value, k: &str) -> &'a str {
    a.get(k).and_then(Value::as_str).unwrap_or("").trim()
}

/// The `display` argument of `machine_show`: absent is fine, otherwise a whole number (its range is checked by the call).
fn display_arg(a: &Value) -> Result<Option<u32>, String> {
    match a.get("display") {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_u64().and_then(|n| u32::try_from(n).ok()).map(Some).ok_or_else(|| format!("display is a whole number from 1 to {}", FleetApi::MAX_DISPLAYS)),
    }
}

/// Ask the core with the press that approved the call (the tool runs on another thread than the card's).
/// The words the core is asked with for a job: the kind and the computer, and the command line when a person must read it.
fn job_words(kind: &str, who: &str, shown: Option<&str>) -> String {
    match shown {
        Some(line) => format!("run the command `{line}` on {who}"),
        None => format!("send one {kind} job to {who}"),
    }
}

/// The check that says a planned task is done (F-FLEET-51): the feature's own `acceptance`, or the workspace's tests when it names none.
fn acceptance_of(f: &Value) -> String {
    let a = text(f, "acceptance").trim();
    if a.is_empty() { "the tests of the workspace pass".to_string() } else { a.chars().take(300).collect() }
}

fn ask<R>(f: impl FnOnce() -> R) -> R {
    crate::routertools::with_press(f)
}

impl FleetApi {
    pub fn new(hub: Arc<Hub>, gate: Arc<dyn Fleet>, source: Arc<dyn HeartbeatSource>, audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> FleetApi {
        hub.set_audit(audit);
        let (weak, g) = (Arc::downgrade(&hub), gate.clone());
        hub.set_lost_hook(Arc::new(move || {
            if let Some(h) = weak.upgrade() {
                let _ = requeue_with(&h, g.as_ref(), false);
            }
        }));
        FleetApi { hub, dir: None, gate, source, relay: None, relay_source: None, cluster: None }
    }

    /// Give the door a relay to post to (the fake one in tests; the owner's relay when there is one).
    pub fn with_relay(mut self, post: Arc<dyn crate::fleet_hub::RelayPost>) -> FleetApi {
        self.relay = Some(post);
        self
    }

    /// Give the door a way to build the relay's post from the person's settings when the relay is switched on.
    pub fn with_relay_source(mut self, source: RelaySource) -> FleetApi {
        self.relay_source = Some(source);
        self
    }

    /// Switch the relay on or off for this computer (asks first). On: other members can be given `relay://MAILBOX` for this computer, and a
    /// member's address may be a mailbox. Messages are the same signed and sealed ones as on the LAN; the relay sees who writes to which mailbox.
    pub fn use_relay(&self, on: bool) -> Result<String, String> {
        self.manage(if on { "switch on the relay for the fleet channel" } else { "switch off the relay for the fleet channel" })?;
        if !on {
            self.hub.stop_relay();
            self.hub.relay_off();
            return Ok("The relay is off for the fleet; members given a relay address are not reached.".into());
        }
        let post = match (&self.relay, &self.relay_source) {
            (Some(p), _) => p.clone(),
            (None, Some(src)) => src()?,
            (None, None) => return Err(NO_RELAY.into()),
        };
        let mailbox = self.hub.set_relay(post, std::time::Duration::from_secs(60));
        self.hub.start_relay(std::time::Duration::from_secs(2))?;
        Ok(format!("The relay is on. Another member reaches this computer at relay://{mailbox} (give it with the address action); messages stay sealed with the group key, and the relay sees only who writes to which mailbox and when."))
    }

    /// Give the door this computer's cluster (asked each time, so one that appears after the start is found).
    pub fn with_cluster(mut self, c: ClusterFn) -> FleetApi {
        self.cluster = Some(c);
        self
    }

    /// A cluster that appeared after the core started gets the fleet's job runner now (F-FLEET-44). True when this call installed it. Called when a
    /// work role starts and by `work_namespace`.
    pub fn cluster_appeared(&self) -> bool {
        let Some(seam) = self.cluster.as_ref().and_then(|c| c()) else { return false };
        let installed = (seam.install_runner)(&self.hub);
        if installed {
            self.hub.audit_line("work.runner", "the job runner was installed because a cluster appeared");
        }
        installed
    }

    /// `work_source`: the setting of source delivery for fleet jobs (`status` is a free read; `set` and `clear` ask the person).
    pub fn work_source(&self, a: &Value) -> Result<String, String> {
        match text(a, "action") {
            "" | "status" => Ok(match self.hub.work_source_net() {
                Ok(n) => format!("Jobs that name a source are fetched from the work master and unpacked by the image {} ; a pod reaches this computer at {}.", n.fetch_image, n.advertise),
                Err(w) => format!("Not set: {w}."),
            }),
            "set" => {
                let (image, address) = (text(a, "image"), text(a, "address"));
                if image.is_empty() || address.is_empty() {
                    return Err("set needs an image and an address".into());
                }
                self.manage(&format!("set the image {image} and the address {address} that fetch the source of fleet jobs on this computer"))?;
                self.hub.work_source_set(image, address)?;
                Ok("Jobs that name a source can now be fetched here.".into())
            }
            "clear" => {
                self.manage("clear the image and address that fetch the source of fleet jobs on this computer")?;
                self.hub.work_source_set("", "")?;
                Ok("Cleared: jobs that name a source are refused here until it is set again.".into())
            }
            _ => Err("action is one of status, set, clear".into()),
        }
    }

    /// `work_namespace`: where this computer's `dev-<computer>` namespace stands (`status`, a free read) or make it (`make`: asks the person first).
    pub fn work_namespace(&self, a: &Value) -> Result<String, String> {
        let Some(seam) = self.cluster.as_ref().and_then(|c| c()) else {
            return Ok("This computer has no dev cluster (Settings, Linux / dev cluster): fleet jobs have nowhere to run.".into());
        };
        let mut out: Option<Result<crate::fleet_namespace::NsState, String>> = None;
        seam.access.with(&mut |run| out = Some(crate::fleet_namespace::state(run, &seam.computer)));
        let st = out.unwrap_or_else(|| Err("the cluster did not answer".into()))?;
        use crate::fleet_namespace::NsState;
        match text(a, "action") {
            "" | "status" => Ok(match st {
                NsState::NoCluster => "This computer has no dev cluster: fleet jobs have nowhere to run.".into(),
                NsState::Ready(ns) => format!("{ns} is ready: jobs from your fleet run in it."),
                NsState::Missing(ns) => format!("{ns} is not there yet. work_namespace with action make asks you and then makes it; until then jobs from your fleet cannot run here."),
                NsState::Foreign(ns) => format!("A namespace {ns} exists that IYAKKI did not make for this computer: it is left as it is, and fleet jobs will not run in it."),
            }),
            "make" => {
                if let NsState::Missing(ns) = &st {
                    self.manage(&crate::fleet_namespace::question(ns))?;
                }
                let mut res: Option<Result<(bool, String), String>> = None;
                seam.access.with(&mut |run| res = Some(crate::fleet_namespace::ensure(run, &seam.computer, true)));
                let (_, words) = res.unwrap_or_else(|| Err("the cluster did not answer".into()))?;
                if matches!(st, NsState::Missing(_)) {
                    self.hub.audit_line("work.namespace", "made for fleet jobs");
                }
                let _ = (seam.install_runner)(&self.hub);
                Ok(words)
            }
            _ => Err("action is one of status, make".into()),
        }
    }

    /// Give the door the data folder: the certificate of the TLS channel is kept there (`tls/`, the developer-mode one).
    pub fn with_dir(mut self, dir: &std::path::Path) -> FleetApi {
        self.dir = Some(dir.to_path_buf());
        self
    }

    /// Load the certificate when the person turned the TLS channel on, so the node about to start listens over TLS.
    fn apply_tls(&self) -> Result<(), String> {
        if !self.hub.tls_wanted() {
            return Ok(());
        }
        let dir = self.dir.as_ref().ok_or("this system has no certificate folder")?;
        let id = crate::webservice::tls::self_signed(&crate::devmode::tls_dir(dir), &[])?;
        self.hub.set_tls(id.config, &id.fingerprint);
        Ok(())
    }

    /// Turn the TLS channel on or off (it asks first). The channel restarts, so members learn the new transport from the next heartbeat.
    pub fn use_tls(&self, on: bool) -> Result<String, String> {
        self.manage(if on { "make the fleet channel use TLS" } else { "make the fleet channel plain again" })?;
        self.hub.set_tls_wanted(on);
        self.apply_tls()?;
        let was = self.hub.listening().is_some();
        self.hub.stop_node();
        if was || on {
            self.ensure_node()?;
        }
        match (on, self.hub.tls_fingerprint()) {
            (true, Some(fp)) => Ok(format!("The fleet channel now uses TLS on port {}. Its certificate fingerprint is {}; another computer far away reaches this one at tls://THIS-ADDRESS:{}#{} after the person compared the fingerprint.", self.hub.listening().map(|a| a.port()).unwrap_or(0), crate::fleet_hub::colon_fp(&fp), self.hub.listening().map(|a| a.port()).unwrap_or(0), crate::fleet_hub::colon_fp(&fp))),
            _ => Ok("The fleet channel is plain again (LAN only).".into()),
        }
    }

    /// How often this computer shares its figures with the other members, 10 to 30 seconds (it asks first).
    pub fn set_interval(&self, secs: u64) -> Result<String, String> {
        self.manage(&format!("share this computer's figures every {secs} seconds"))?;
        self.hub.set_person_interval(secs)?;
        Ok(format!("This computer now shares its figures every {secs} seconds."))
    }

    /// Tell this computer where a member is: `host:port`, or `tls://host:port#fingerprint` for a member beyond the LAN (it asks first).
    pub fn address(&self, fleet: &str, member: &str, addr: &str) -> Result<String, String> {
        let id = self.hub.fleet_id(fleet)?;
        self.manage(&format!("set where {member} is reached ({})", addr.trim().split('#').next().unwrap_or("")))?;
        let t = self.hub.set_member_address(&id, member, addr.trim())?;
        Ok(format!("This computer will reach that member at {t}."))
    }

    /// Start the channel when this computer is in a fleet or is making one. Listening is the person's doing (a card made the fleet), never automatic
    /// for a computer that has never paired.
    pub fn ensure_node(&self) -> Result<(), String> {
        if self.hub.listening().is_some() {
            return Ok(());
        }
        self.apply_tls()?;
        let bind = self.hub.bind();
        match self.hub.start_node(&bind, self.source.clone()) {
            Ok(_) => Ok(()),
            Err(_) if bind.ends_with(&format!(":{DEFAULT_PORT}")) => self.hub.start_node("0.0.0.0:0", self.source.clone()).map(|_| ()),
            Err(e) => Err(e),
        }
    }

    /// Start the channel again after a restart if this computer is already in a fleet. Reads nothing from the network.
    pub fn resume(&self) {
        if !self.hub.status().fleets.is_empty() {
            let _ = self.ensure_node();
        }
    }

    fn manage(&self, label: &str) -> Result<(), String> {
        ask(|| self.gate.manage(label))
    }

    pub fn status(&self) -> Result<Status, String> {
        self.gate.read("fleet members and numbers")?;
        self.hub.poll_pending();
        Ok(self.hub.status())
    }

    /// The same as a plain text for the chat.
    pub fn status_text(&self) -> Result<String, String> {
        let s = self.status()?;
        let mut out = vec![format!("This computer: {} (fingerprint {}); channel {}; work from other members: {}.", s.me.get(..8).unwrap_or(&s.me), s.my_fingerprint, s.listening.map(|p| format!("listening on port {p}")).unwrap_or_else(|| "not listening".into()), s.accept.label())];
        if s.fleets.is_empty() {
            out.push("This computer is in no fleet.".into());
        }
        for f in &s.fleets {
            out.push(format!("Fleet {} ({}), version {}, key generation {}{}:", f.name, f.short, f.version, f.generation, if f.i_am_admin { ", you administer it" } else { "" }));
            let entries = self.hub.role_entries(&f.id);
            for m in &f.members {
                let hb = m.heartbeat.as_ref().map(|h| h.line()).unwrap_or_else(|| "no numbers yet".into());
                let shown = entries.iter().find(|e| e.id == m.id).map(|e| crate::fleet_roles::label_with(&entries, e, &m.fingerprint)).unwrap_or_else(|| format!("{} [{}]", m.name, m.fingerprint));
                let seen = m.seen_secs_ago.map(|s| format!(", seen {s}s ago")).unwrap_or_default();
                out.push(format!("  {shown}{}{}{}{} {}: {}{seen}", if m.admin { " administrator" } else { "" }, if m.me { " (this computer)" } else { "" }, if m.trusted { " trusted" } else { "" }, match m.transport.as_str() { "tls" => " over TLS", "tls-left" => " (it left TLS: set its new address)", _ => "" }, m.state, hb));
            }
        }
        for n in self.hub.leaving_pending() {
            out.push(format!("Leave notice for {n}: not delivered yet, sent again at every heartbeat."));
        }
        for o in &s.offers {
            out.push(format!("A join code for {} is open for {} more seconds (the person sees it on the Fleet page; it is never shown here).", o.short, o.expires_in));
        }
        for r in &s.requests {
            out.push(format!("Join request {}: {} (fingerprint {}) wants to join {}. Approve with fleet_pair approve after the person compared the fingerprint.", &r.id[..8], r.name, r.fingerprint, r.short));
        }
        for p in &s.pending {
            out.push(format!("Our request {}: {}{}", &p.ticket[..8.min(p.ticket.len())], p.state, p.offer.as_ref().map(|o| format!(". {o} Accept with fleet_pair accept.")).unwrap_or_default()));
        }
        for x in s.inbox.iter().rev().take(10) {
            out.push(format!("Work in: {} from {} [{}]: {}", &x.id[..8], x.from_name, x.state, x.body.title));
        }
        for x in s.outbox.iter().rev().take(10) {
            out.push(format!("Work sent: {} to {} [{}]: {}{}", &x.id[..8], x.to_name, x.state, x.title, if x.detail.is_empty() { String::new() } else { format!(" ({})", x.detail) }));
        }
        for r in self.hub.rows_with_members() {
            out.push(format!("Board row {} is with {} [{}].", r.row, r.member, if r.state == "needs_you" { "waiting on their person".to_string() } else { r.state.clone() }));
        }
        for r in self.hub.returned("") {
            out.push(format!("Handed back: {} from {} [{}], head {}, tests: {}", &r.id[..8], r.from_name, r.status, r.head.get(..10).unwrap_or(""), r.tests.lines().next().unwrap_or("")));
        }
        if let Some(a) = self.hub.attached() {
            for f in &s.fleets {
                for c in a.ctx.conflicts(&f.id) {
                    out.push(format!("Context conflict: \"{}\" exists in two versions (from {}); settle it with fleet_work context_resolve (note {}).", c.title, c.from, c.theirs));
                }
            }
        }
        Ok(out.join("\n"))
    }

    fn my_name(a: &Value) -> String {
        let n = text(a, "my_name");
        if n.is_empty() { "IYAKKI computer".into() } else { n.to_string() }
    }

    pub fn create(&self, fleet_name: &str, my_name: &str) -> Result<String, String> {
        self.manage(&format!("create the fleet {} (the firewall then opens the fleet port for the local network while this computer is in a fleet)", crate::fleet::clean(fleet_name, 60)))?;
        let id = self.hub.create_fleet(fleet_name, my_name)?;
        self.ensure_node()?;
        Ok(format!("Created the fleet {} ({}). This computer is its administrator. Offer a join code with fleet_pair offer when another computer should join.", crate::fleet::clean(fleet_name, 60), crate::fleet::short_id(&id)))
    }

    pub fn offer(&self, fleet: &str) -> Result<String, String> {
        let id = self.hub.fleet_id(fleet)?;
        self.manage(&format!("offer a join code for {}", crate::fleet::short_id(&id)))?;
        self.ensure_node()?;
        let (code, life) = self.hub.offer_code(&id)?;
        let port = self.hub.listening().map(|a| a.port()).unwrap_or(0);
        Ok(format!("Join code {code} (works once, for {} minutes). The other computer joins with this code and this computer's address and port {port}. When it asks, compare its fingerprint, then approve the request.", life / 60))
    }

    pub fn join(&self, addr: &str, code: &str, my_name: &str) -> Result<String, String> {
        if addr.trim().is_empty() || code.trim().is_empty() {
            return Err("give the other computer's address (host:port) and the join code".into());
        }
        ask(|| self.gate.join(&format!("ask {} to let this computer join (the firewall then opens the fleet port for the local network while this computer is in a fleet)", addr.trim())))?;
        self.ensure_node()?;
        let t = self.hub.join_start(addr.trim(), code, my_name)?;
        Ok(format!("Asked {} to let this computer join (request {}). An administrator there must approve it; look at fleet_status until the offer arrives, then accept it.", addr.trim(), &t[..8.min(t.len())]))
    }

    fn pending_ticket(&self, what: &str) -> Result<String, String> {
        self.hub.poll_pending();
        let s = self.hub.status();
        let hits: Vec<_> = s.pending.iter().filter(|p| what.is_empty() || p.ticket.starts_with(what)).collect();
        match hits.len() {
            1 => Ok(hits[0].ticket.clone()),
            0 => Err("there is no such join request of this computer".into()),
            _ => Err("more than one join request: say which".into()),
        }
    }

    pub fn accept_offer(&self, what: &str) -> Result<String, String> {
        let t = self.pending_ticket(what)?;
        let card = self.hub.offer_card(&t)?;
        ask(|| self.gate.join(&card))?;
        let id = self.hub.join_accept(&t)?;
        self.ensure_node()?;
        Ok(format!("Joined the fleet {}.", crate::fleet::short_id(&id)))
    }

    pub fn drop_offer(&self, what: &str) -> Result<String, String> {
        let t = self.pending_ticket(what)?;
        ask(|| self.gate.join("drop a join request"))?;
        self.hub.join_decline(&t)?;
        Ok("Dropped the join request.".into())
    }

    fn request_id(&self, what: &str) -> Result<(String, String), String> {
        let s = self.hub.status();
        let hits: Vec<_> = s.requests.iter().filter(|r| what.is_empty() || r.id.starts_with(what) || r.fingerprint == what).collect();
        match hits.len() {
            1 => Ok((hits[0].id.clone(), format!("{} ({})", hits[0].name, hits[0].fingerprint))),
            0 => Err("there is no such join request waiting".into()),
            _ => Err("more than one join request is waiting: say which".into()),
        }
    }

    pub fn approve(&self, what: &str) -> Result<String, String> {
        let (id, who) = self.request_id(what)?;
        self.manage(&format!("let {who} join"))?;
        let f = self.hub.approve_join(&id)?;
        Ok(format!("Approved {who} for the fleet {}. They must accept on their side.", crate::fleet::short_id(&f)))
    }

    pub fn reject(&self, what: &str) -> Result<String, String> {
        let (id, who) = self.request_id(what)?;
        self.manage(&format!("refuse {who}"))?;
        self.hub.decline_join(&id)?;
        Ok(format!("Refused {who}."))
    }

    pub fn remove(&self, fleet: &str, who: &str) -> Result<String, String> {
        let id = self.hub.fleet_id(fleet)?;
        self.manage(&format!("remove {who} from {} (the group key changes)", crate::fleet::short_id(&id)))?;
        let n = self.hub.remove_member(&id, who)?;
        Ok(format!("Removed {n}. The group key changed; {n} can no longer read or send fleet messages."))
    }

    pub fn admin(&self, fleet: &str, who: &str, on: bool) -> Result<String, String> {
        let id = self.hub.fleet_id(fleet)?;
        self.manage(&format!("make {who} {} an administrator of {}", if on { "" } else { "no longer" }, crate::fleet::short_id(&id)))?;
        let n = self.hub.set_admin(&id, who, on)?;
        Ok(format!("{n} is {} an administrator.", if on { "now" } else { "no longer" }))
    }

    pub fn leave(&self, fleet: &str) -> Result<String, String> {
        let id = self.hub.fleet_id(fleet)?;
        self.manage(&format!("leave the fleet {}", crate::fleet::short_id(&id)))?;
        let n = self.hub.leave(&id)?;
        Ok(format!("Left the fleet {n}."))
    }

    /// The job a `fleet_assign` call describes (`job`: kind, image, command, cpu in processors, memory_mb, gpu, timeout_s; the title is the call's).
    pub fn job_spec(a: &Value, id: String) -> Result<crate::fleet_job::JobSpec, String> {
        let j = a.get("job").ok_or("no job in the call")?;
        let num = |k: &str, d: u64| j.get(k).and_then(Value::as_u64).unwrap_or(d);
        let spec = crate::fleet_job::JobSpec {
            id,
            title: text(a, "title").into(),
            kind: text(j, "kind").into(),
            image: text(j, "image").into(),
            command: j.get("command").and_then(Value::as_array).map(|v| v.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default(),
            cpu_m: (j.get("cpu").and_then(Value::as_f64).unwrap_or(1.0) * 1000.0).round().clamp(0.0, 1e9) as u32,
            mem_mb: num("memory_mb", 1024).min(u64::from(u32::MAX)) as u32,
            gpu: j.get("gpu").and_then(Value::as_bool).unwrap_or(false),
            timeout_s: num("timeout_s", 1800).min(u64::from(u32::MAX)) as u32,
            source: text(j, "source").into(),
            source_sha256: text(j, "source_sha256").into(),
        };
        spec.check()?;
        Ok(spec)
    }

    /// Send one job (a builder pod, a test run) to a member of a fleet: the member is named or chosen from the heartbeats and what it says it
    /// can take. Asks the core first; the other computer's person has a card of their own (a trusted member does not skip it).
    fn assign_job(&self, a: &Value) -> Result<String, String> {
        self.assign_job_shown(a, None)
    }

    /// [`Self::assign_job`]; `shown` is the command line a person must read on the card (the chat tool `toolbox_job`).
    fn assign_job_shown(&self, a: &Value, shown: Option<&str>) -> Result<String, String> {
        let mut spec = Self::job_spec(a, hex(&random::<16>()?))?;
        // the master makes the bundle of the commit of its open project, once, and writes its digest into the item (F-FLEET-47, D-FLEET-5)
        let send_source = a["job"]["send_source"].as_bool() == Some(true);
        if send_source && spec.source_sha256.is_empty() {
            let root = self.hub.attached().map(|x| x.root.clone()).ok_or("send_source needs the project of this computer open in the IDE: the source is a commit of that project")?;
            spec.source_sha256 = self.hub.work_make_source(&root, &spec.source)?;
        }
        // this computer is the fleet's work master and the member speaks the work protocol (or none is named and some host does): the job is a
        // lease over the master's ledger, with the card on the worker as ever; anyone else gets the old job message
        let fid = self.hub.fleet_id(text(a, "fleet"))?;
        let named = text(a, "to");
        let member = if named.is_empty() { None } else { self.hub.work_member(&fid, named).ok() };
        let routed = if named.is_empty() { !self.hub.work_known_hosts(&fid).is_empty() } else { member.as_ref().is_some_and(|m| self.hub.work_member_speaks(&fid, m)) };
        if routed {
            let who = if named.is_empty() { "any computer that asks for work and runs jobs".to_string() } else { named.to_string() };
            ask(|| self.gate.assign(&format!("{} through the fleet's work master", job_words(&spec.kind, &who, shown))))?;
            let id = self.hub.work_route_job(&fid, member.as_deref(), &spec)?;
            return Ok(format!("The fleet's work master has the job {id} (for {who}); the person on the worker answers its card, and it runs in that computer's own developer namespace under its quota. Follow it with work_status."));
        }
        if send_source {
            return Err("send_source works for jobs given to the fleet's work master (this computer must be it, and the member must take work); the older job message does not carry a source".into());
        }
        let book = self.hub.jobs().ok_or("this computer cannot send jobs yet (no job book is installed)")?;
        let chosen;
        let to = if text(a, "to").is_empty() {
            chosen = crate::fleet_job::pick_worker(&self.hub.status(), &fid, &spec, &|m| book.ask_caps(&fid, &m.id).ok())?.id;
            chosen.as_str()
        } else {
            text(a, "to")
        };
        let who = self.hub.status().fleets.iter().find(|f| f.id == fid).and_then(|f| f.members.iter().find(|m| m.id == to || m.name.eq_ignore_ascii_case(to) || m.fingerprint == to || (to.len() >= 6 && m.id.starts_with(to))).map(|m| format!("{} [{}]", m.name, m.fingerprint))).unwrap_or_else(|| to.to_string());
        ask(|| self.gate.assign(&job_words(&spec.kind, &who, shown)))?;
        let state = book.send(&fid, to, &spec)?;
        Ok(format!("Sent the job {} to {who}: {state}. {}", &spec.id[..8], if state == "waiting" { "Their person decides whether to accept; it runs in that computer's own developer namespace under its quota." } else { "" }))
    }

    /// F-SDK-8001a: the tool `toolbox_job`. Run: one command line goes to a paired computer as a job (`bash -c LINE` in the pinned toolbox image, in that
    /// computer's own developer namespace). The core is asked first with the line in the words (a hard ask, every time) and the other computer's person has a
    /// card of their own. Result: the exit code and the end of the output of a job this computer sent.
    pub fn toolbox_job(&self, a: &Value) -> Result<String, String> {
        if text(a, "action") == "result" {
            return self.toolbox_result(text(a, "id"));
        }
        let line = Self::toolbox_line(a)?;
        let mut shown_title: String = line.chars().take(100).collect();
        shown_title.insert_str(0, "Toolbox: ");
        let mut call = json!({
            "fleet": text(a, "fleet"), "to": text(a, "to"), "title": shown_title,
            "job": {"kind": "test", "image": crate::toolbox_run::IMAGE, "command": ["bash", "-c", line], "cpu": 2, "memory_mb": 4096, "timeout_s": 1800,
                    "source": text(a, "source"), "send_source": a.get("send_source").and_then(Value::as_bool).unwrap_or(false)},
        });
        if text(a, "source").is_empty() {
            call["job"].as_object_mut().map(|o| o.remove("source"));
        }
        self.assign_job_shown(&call, Some(line))
    }

    /// The command line of a `toolbox_job` call: one line, no control character, no secret.
    pub fn toolbox_line(a: &Value) -> Result<&str, String> {
        let line = text(a, "command");
        if line.is_empty() {
            return Err("say the command line to run (command)".into());
        }
        if line.chars().count() > 500 || line.chars().any(char::is_control) {
            return Err("the command is one line of at most 500 characters without control characters".into());
        }
        if iyakki_shared::fleetview::looks_secret(line) {
            return Err("the command looks like it holds a secret; no secret travels between computers, leave it out and let the other computer use its own vault".into());
        }
        Ok(line)
    }

    fn toolbox_result(&self, id: &str) -> Result<String, String> {
        let book = self.hub.jobs().ok_or("this computer cannot send jobs yet (no job book is installed)")?;
        if id.len() < 4 {
            return Err("say the job (the first letters of its id, as the answer of the run gave them)".into());
        }
        let out = book.outbox().into_iter().find(|j| j.spec.id.starts_with(id)).ok_or_else(|| format!("no job {id} was sent from this computer (a job given to the fleet's work master is followed with work_status)"))?;
        let short = &out.spec.id[..8];
        match out.result {
            None => Ok(format!("Job {short} is {}: no result yet. Ask again in a little while.", out.state)),
            Some(r) => {
                let exit = r.exit.map_or("no exit code".to_string(), |c| format!("exit {c}"));
                let log = r.withheld.clone().unwrap_or_else(|| format!("Output (end):\n{}", r.log.trim_end()));
                Ok(format!("Job {short} {} ({exit}, {} bytes of output).\n{log}", out.state, r.log_len))
            }
        }
    }

    pub fn assign(&self, a: &Value) -> Result<String, String> {
        if a.get("job").is_some() {
            return self.assign_job(a);
        }
        let id = if crate::fleet_hub::is_task_id(text(a, "id")) { text(a, "id").to_string() } else { hex(&random::<16>()?) };
        let body = AssignBody {
            id,
            title: text(a, "title").into(),
            goal: text(a, "goal").into(),
            base_branch: text(a, "base_branch").into(),
            base_commit: text(a, "base_commit").into(),
            rows: a.get("rows").and_then(Value::as_array).map(|v| v.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default(),
            context_digest: text(a, "context_digest").into(),
            budget_tokens: a.get("budget_tokens").and_then(Value::as_u64).unwrap_or(0),
            model_class: text(a, "model_class").into(),
            after: a.get("after").and_then(Value::as_array).map(|v| v.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default(),
        };
        body.check()?;
        let fid = self.hub.fleet_id(text(a, "fleet"))?;
        // no member named: the one whose models and load fit (from the heartbeats)
        let chosen;
        let to = if text(a, "to").is_empty() {
            chosen = crate::fleet_work::pick_member(&self.hub.status(), &fid, &crate::fleet_work::Want { vision: text(a, "model_class") == "vision", audio: text(a, "model_class") == "audio", not: vec![] }).ok_or("no member fits right now (none is up with a free place, enough memory and disk and a model for the kind of work): say who, or try later")?.id;
            chosen.as_str()
        } else {
            text(a, "to")
        };
        let who = self.hub.status().fleets.iter().find(|f| f.id == fid).and_then(|f| f.members.iter().find(|m| m.id == to || m.name.eq_ignore_ascii_case(to) || m.fingerprint == to || (to.len() >= 6 && m.id.starts_with(to))).map(|m| format!("{} [{}]", m.name, m.fingerprint))).unwrap_or_else(|| to.to_string());
        // a member that speaks the work protocol gets the task as a lease over the master's ledger (an `after` list and a model class stay on the
        // old message: the ledger's edges are work ids and the hosts' model lists are not carried yet)
        let route = if self.hub.is_work_master() && body.after.is_empty() && body.model_class.is_empty() { self.hub.work_member(&fid, to).ok().filter(|m| self.hub.work_member_speaks(&fid, m)) } else { None };
        ask(|| self.gate.assign(&format!("send one task to {who}")))?;
        if let Some(m) = route {
            let id = self.hub.work_route_task(&fid, &m, &body)?;
            return Ok(format!("The fleet's work master has {id} (for {who}): a lease the person there answers with a card. Follow it with work_status."));
        }
        let state = self.hub.assign(&fid, to, &body)?;
        Ok(format!("Sent the task {} to {who}: {state}. {}", &body.id[..8], if state == "waiting" { "Their person decides whether to accept." } else { "" }))
    }

    // ------------------------------------------------------------------------------------------ fleet work (F-FLEET-25)

    pub fn work_status_text(&self, id: &str) -> Result<String, String> {
        self.gate.read("fleet work")?;
        if !id.is_empty() {
            let s = self.hub.work_status(id)?;
            let advice = self.hub.work_suggestions(id).map(|v| v.len()).unwrap_or(0);
            let built = if s.built_under.is_empty() { String::new() } else { format!(" Built under {}.", s.built_under.join(", ")) };
            // the end of the log of a job the host sent after its result (F-FLEET-39); the master never keeps one that looks like a credential
            let log = self.hub.work_log(id).ok().flatten().map(|t| {
                let tail: Vec<&str> = t.lines().rev().take(12).collect();
                let text = tail.into_iter().rev().collect::<Vec<_>>().join("\n");
                let (cut, _) = iyakki_work_model::cut(&text, 1500);
                format!(" Log (end): {cut}")
            }).unwrap_or_default();
            let result = s.result.as_ref().map(|r| format!(" Result: {}{built}{log}", r.summary)).unwrap_or_default();
            return Ok(format!("{}: {:?}{}{} ({}%, {} cents){}. {}{result}", s.id.0, s.state, s.host.as_ref().map(|h| format!(" on {}", h.0)).unwrap_or_default(), if s.paused { ", paused" } else { "" }, s.pct, s.cost_cents, if advice > 0 { format!(", {advice} advice") } else { String::new() }, s.last_text));
        }
        let role = self.hub.work_role_text();
        let Ok(d) = self.hub.work_digest(None) else { return Ok(format!("This computer is not the fleet's work master. {role}")) };
        let counts: Vec<String> = d.counts.iter().map(|(k, v)| format!("{v} {k}")).collect();
        let hosts: Vec<String> = d.hosts.iter().map(|h| format!("{} {:?} {}/{}", h.0 .0, h.1, h.2, h.3)).collect();
        let plans = if d.plans.is_empty() { String::new() } else { format!(" Plans: {}.", d.plans.iter().map(|p| format!("{} \"{}\" {:?} ({} items, {} done, {} failed, {} blocked)", p.id, p.title, p.state, p.items, p.done, p.failed, p.blocked)).collect::<Vec<_>>().join("; ")) };
        // limits that are not at their quiet defaults are always said
        let limits = if d.killed || d.quiet || d.limits.first().is_some_and(|l| !l.contains("no cap")) { format!(" Limits: {}", d.limits.join(" ")) } else { String::new() };
        Ok(format!("Fleet work: {}. Waiting for a person: {}. Hosts: {}.{plans}{limits} This computer: {role}", if counts.is_empty() { "nothing yet".into() } else { counts.join(", ") }, if d.needs_approval.is_empty() { "none".into() } else { d.needs_approval.iter().map(|w| w.0.clone()).collect::<Vec<_>>().join(", ") }, if hosts.is_empty() { "none".into() } else { hosts.join("; ") }))
    }

    pub fn work_assign(&self, a: &Value) -> Result<String, String> {
        let spec = spec_from_json(a)?;
        let to = text(a, "to");
        let who = if to.is_empty() { "any computer that asks for work".to_string() } else { to.to_string() };
        let fid = self.hub.fleet_id(text(a, "fleet"))?;
        let member = if to.is_empty() { None } else { Some(self.hub.work_member(&fid, to)?) };
        ask(|| self.gate.assign(&format!("give the fleet work \"{}\" to {who}", spec.title)))?;
        let id = self.hub.work_assign_to(&fid, spec, member)?;
        Ok(format!("The fleet's work master has {id} (for {who}). Follow it with work_status."))
    }

    pub fn work_cancel(&self, id: &str) -> Result<String, String> {
        ask(|| self.gate.assign(&format!("cancel the fleet work {id}")))?;
        self.hub.work_cancel(id)?;
        Ok(format!("Cancelled {id}; the computer running it is told to stop."))
    }

    /// Hold a fleet work item back (`on`) or let it go again. Asks the person, like cancelling.
    pub fn work_pause(&self, id: &str, on: bool) -> Result<String, String> {
        ask(|| self.gate.assign(&format!("{} the fleet work {id}", if on { "hold back" } else { "let go again" })))?;
        self.hub.work_pause(id, on)?;
        Ok(if on { format!("{id} is held back: nothing starts it until work_resume.") } else { format!("{id} may go again.") })
    }

    pub fn work_card(&self, a: &Value) -> Result<String, String> {
        let id = text(a, "id");
        if id.is_empty() {
            self.gate.read("the cards of fleet work")?;
            let cards: Vec<String> = self.hub.work_jobs()?.into_iter().filter_map(|j| j.card.map(|c| format!("{}: {} (card {})", j.work.0, c.summary, c.id))).collect();
            return Ok(if cards.is_empty() { "No card of fleet work waits here.".into() } else { cards.join("\n") });
        }
        let yes = a.get("approve").and_then(Value::as_bool).ok_or("say approve true or false")?;
        ask(|| self.gate.receive(&format!("{} the fleet work {id} on this computer", if yes { "let run" } else { "refuse" })))?;
        self.hub.work_card_answer(id, yes)?;
        Ok(if yes { format!("{id} may run on this computer.") } else { format!("{id} refused; the master is told.") })
    }

    /// Advice about a work item. With `text`: on the master it is recorded and goes to the item's host with the next renewal; on a host it
    /// goes to the master. Without `text`: the advice recorded (master) or received (host), a free read. Advice changes no state.
    pub fn work_suggest(&self, a: &Value) -> Result<String, String> {
        let (id, words) = (text(a, "id"), text(a, "text"));
        if words.is_empty() {
            self.gate.read("the advice about fleet work")?;
            let have: Vec<String> = if self.hub.is_work_master() {
                self.hub.work_suggestions(id)?.into_iter().map(|(_, t)| t).collect()
            } else {
                self.hub.work_advice()?.into_iter().filter(|(w, _)| id.is_empty() || w == id).map(|(_, t)| t).collect()
            };
            return Ok(if have.is_empty() { "No advice about that work.".into() } else { have.iter().enumerate().map(|(i, t)| format!("{}. {t}", i + 1)).collect::<Vec<_>>().join("\n") });
        }
        if self.hub.is_work_master() {
            ask(|| self.gate.assign(&format!("give advice about the fleet work {id} (it changes nothing; the computer running it shows it)")))?;
            self.hub.work_suggest(id, words)?;
            Ok(format!("Advice recorded about {id}; its computer gets it with the next renewal. It changes nothing by itself."))
        } else {
            ask(|| self.gate.receive(&format!("send the master advice about the fleet work {id}")))?;
            self.hub.work_advise(id, words)?;
            Ok(format!("The master was sent your advice about {id}. It changes nothing by itself."))
        }
    }

    /// The commands other members may ask this computer to run: a list that only its person changes (`fleet.manage`).
    pub fn work_policy(&self, a: &Value) -> Result<String, String> {
        let name = text(a, "name");
        match text(a, "action") {
            "" | "list" => {
                self.gate.read("the commands this computer runs for other members")?;
                let p = self.hub.work_policy()?;
                let list = if p.allowed.is_empty() { "No command is on the list.".to_string() } else { format!("Commands other members may ask for: {}.", p.allowed.iter().cloned().collect::<Vec<_>>().join(", ")) };
                Ok(format!("{list} Shell lines from the fleet: {}. A shell line asks you every time.", if p.shell_scope { "on" } else { "off" }))
            }
            "allow" => {
                self.manage(&format!("let other members ask this computer to run {name}"))?;
                self.hub.work_policy_set(name, true)?;
                Ok(format!("{name} is on the list. Other members may ask this computer to run it."))
            }
            "deny" => {
                self.manage(&format!("take {name} off the list of commands other members may ask for"))?;
                self.hub.work_policy_set(name, false)?;
                Ok(format!("{name} is off the list."))
            }
            "shell_on" | "shell_off" => {
                let on = text(a, "action") == "shell_on";
                self.manage(&format!("switch shell lines from other members {} (each line still asks you)", if on { "on" } else { "off" }))?;
                self.hub.work_shell_scope(on)?;
                Ok(format!("Shell lines from the fleet are {}. Each one still asks you.", if on { "on" } else { "off" }))
            }
            _ => Err("action is one of list, allow, deny, shell_on, shell_off".into()),
        }
    }

    /// This computer's part in fleet work. Every change asks (`fleet.manage`). The part is kept: after a restart the channel starts it again
    /// (`Hub::work_roles_restore`) and its timers run by themselves, so nobody ticks anything by hand.
    pub fn work_role(&self, a: &Value) -> Result<String, String> {
        match text(a, "action") {
            "master_on" => {
                self.manage("keep the work ledger of this fleet and hand its items to the members")?;
                self.hub.work_role_master_on(text(a, "fleet"))?;
                self.ensure_node()?;
                Ok("This computer is now the fleet's work master. Its ledger is a file; it survives a restart, and so does this role.".into())
            }
            "master_off" => {
                self.manage("stop being the fleet's work master (the ledger file stays)")?;
                self.hub.work_role_master_off()?;
                Ok("This computer no longer hands out work. The ledger file is kept.".into())
            }
            "host_on" => {
                self.manage("take work from the fleet's work master (under this computer's own accept setting)")?;
                let slots = a.get("slots").and_then(Value::as_u64).unwrap_or(1).clamp(1, 64) as u32;
                // a cluster that appeared after the core started gets its job runner before the role says what it can take (F-FLEET-44)
                self.cluster_appeared();
                self.hub.work_role_host_on(text(a, "fleet"), text(a, "master"), slots)?;
                self.ensure_node()?;
                Ok("This computer takes work from the master, under its accept setting (ask, members or never), and keeps doing so after a restart.".into())
            }
            "host_off" => {
                self.manage("stop taking work from the fleet's work master")?;
                self.hub.work_role_host_off()?;
                Ok("This computer takes no more work from the master.".into())
            }
            _ => Err("action is one of master_on, master_off, host_on, host_off".into()),
        }
    }

    // ------------------------------------------------------------------------------------------ plans, limits, kill switch, drain (F-FLEET-27, F-FLEET-29)

    /// Draw a plan. Nothing runs and nobody is asked: a plan is only a drawing until a person accepts it.
    pub fn work_plan_propose(&self, a: &Value) -> Result<String, String> {
        let steps = parse_plan_steps(a)?;
        let id = text(a, "id");
        let id = if id.is_empty() { format!("plan-{}", hex(&random::<4>()?)) } else { id.to_string() };
        self.hub.work_plan_propose(&id, text(a, "title"), &steps)
    }

    pub fn work_plan_show(&self, id: &str) -> Result<String, String> {
        self.gate.read("fleet work plans")?;
        self.hub.work_plan_show(id)
    }

    /// Accept a plan: all its items arrive together. The person's yes goes through the core, and Auto mode never gives it.
    pub fn work_plan_accept(&self, id: &str) -> Result<String, String> {
        let shown = self.hub.work_plan_show(id)?;
        ask(|| self.gate.assign(&format!("accept the fleet work plan {id}: its items start once their edges are met ({})", shown.lines().next().unwrap_or(""))))?;
        self.hub.work_plan_accept(id)
    }

    pub fn work_plan_reject(&self, id: &str) -> Result<String, String> {
        self.hub.work_plan_reject(id)
    }

    /// The kill switch. On: never asks anybody (it only stops work) and is audited. Off: starts work again, so it asks.
    pub fn work_kill(&self, on: bool) -> Result<String, String> {
        if !on {
            self.manage("switch the fleet work kill switch off (work is handed out again)")?;
        }
        self.hub.work_kill(on)
    }

    /// The Settings page's quiet-hours card (F-FLEET-35): the master's window with its rule and this computer's own window. A blank leaves that one as it
    /// is, `off` removes it. It is the same change as `work_limits` set, so the same check comes before the same question.
    pub fn set_quiet_hours(&self, master: &str, rule: &str, host: &str) -> Result<String, String> {
        let (master, rule, host) = (master.trim(), rule.trim(), host.trim());
        if master.is_empty() && host.is_empty() {
            return Err("Give a window for the master, for this computer, or both (like mon-fri 22:00-06:30, or off).".into());
        }
        let mut a = serde_json::Map::new();
        a.insert("action".into(), json!("set"));
        if !master.is_empty() {
            a.insert("schedule".into(), json!(master));
        }
        if !rule.is_empty() {
            a.insert("schedule_rule".into(), json!(rule));
        }
        if !host.is_empty() {
            a.insert("host_schedule".into(), json!(host));
        }
        self.work_limits(&Value::Object(a))
    }

    /// The limits in words (a free read), or change them (asks): `quiet` is `finish`, `pause` or `off`; `fleet_cap_cents` 0 clears the cap.
    pub fn work_limits(&self, a: &Value) -> Result<String, String> {
        match text(a, "action") {
            "" | "show" | "list" => {
                self.gate.read("the limits of fleet work")?;
                Ok(format!("{}\n{}", self.hub.work_limits_text()?, self.hub.work_schedule_words()?))
            }
            "set" => {
                let quiet = match text(a, "quiet") {
                    "" => None,
                    "finish" => Some(Some(iyakki_work_model::QuietRule::Finish)),
                    "pause" => Some(Some(iyakki_work_model::QuietRule::PauseRunning)),
                    "off" => Some(None),
                    _ => return Err("quiet is finish, pause or off".into()),
                };
                let cap = a.get("fleet_cap_cents").and_then(Value::as_u64).map(|c| if c == 0 { None } else { Some(c) });
                // the clock schedules (F-FLEET-35): `schedule` is the master's quiet window, `host_schedule` this computer's own; `off` removes one
                let sched = a.get("schedule").and_then(Value::as_str).map(str::trim);
                let host_sched = a.get("host_schedule").and_then(Value::as_str).map(str::trim);
                let sched_rule = match text(a, "schedule_rule") {
                    "" | "finish" => iyakki_work_model::QuietRule::Finish,
                    "pause" => iyakki_work_model::QuietRule::PauseRunning,
                    _ => return Err("schedule_rule is finish or pause".into()),
                };
                if quiet.is_none() && cap.is_none() && sched.is_none() && host_sched.is_none() {
                    return Err("give quiet (finish, pause or off), fleet_cap_cents (0 clears the cap), schedule (like mon-fri 22:00-06:30, or off) and/or host_schedule".into());
                }
                for t in [sched, host_sched].into_iter().flatten().filter(|t| *t != "off") {
                    crate::fleet_hub::QuietSchedule::parse(t)?;
                }
                self.manage("change the limits of fleet work (quiet hours, their clock schedule, the fleet's cost cap)")?;
                match sched {
                    Some("off") => {
                        self.hub.work_schedule_clear()?;
                    }
                    Some(t) => {
                        self.hub.work_schedule_set(t, sched_rule)?;
                    }
                    None => {}
                }
                match host_sched {
                    Some("off") => {
                        self.hub.work_host_quiet_set(None)?;
                    }
                    Some(t) => {
                        self.hub.work_host_quiet_set(Some(t))?;
                    }
                    None => {}
                }
                match quiet {
                    Some(None) => {
                        self.hub.work_quiet_off()?;
                    }
                    Some(Some(rule)) => {
                        self.hub.work_limits_set(Some(rule), None)?;
                    }
                    None => {}
                }
                match cap {
                    Some(c) => self.hub.work_limits_set(None, Some(c))?,
                    None => self.hub.work_limits_text()?,
                };
                Ok(format!("{}\n{}", self.hub.work_limits_text()?, self.hub.work_schedule_words()?))
            }
            _ => Err("action is one of show, set".into()),
        }
    }

    /// Drain before an update: on (free: it only stops taking new items) or off (asks), or, with no `on`, where it stands.
    pub fn work_drain(&self, a: &Value) -> Result<String, String> {
        match a.get("on").and_then(Value::as_bool) {
            Some(true) => Ok(format!("This computer: {}.", self.hub.work_drain_for_update()?.words())),
            Some(false) => {
                self.manage("take fleet work again (end the drain before an update)")?;
                self.hub.work_drain_release()?;
                Ok(format!("This computer: {}.", self.hub.work_drain_state()?.words()))
            }
            None => Ok(format!("This computer: {}.", self.hub.work_drain_state()?.words())),
        }
    }

    // ------------------------------------------------------------------------------------------ switching between mini PCs (F-FLEET-22)

    /// The master itself and each computer of the pair group, with a state in words (a free read, through `fleet.read`).
    pub fn machines(&self) -> Result<Vec<MachineRow>, String> {
        // what the hub already knows, without asking the network: the Machines screen reads this on the path of its keys, and a member that does
        // not answer must never hold it (the channel's own thread keeps the members current)
        let s = self.view()?;
        let shown = self.hub.display_state().and(self.hub.display_shown_member());
        let mut out = vec![];
        for f in &s.fleets {
            for m in &f.members {
                let state = match m.state.as_str() {
                    "this computer" => "this computer".to_string(),
                    "up" => "up".to_string(),
                    "lost" => format!("not reachable (silent for {} seconds)", m.seen_secs_ago.unwrap_or(0)),
                    "refused" => "refused (it says this computer is not a member)".to_string(),
                    _ => "not heard yet".to_string(),
                };
                out.push(MachineRow { fleet: f.id.clone(), id: m.id.clone(), name: m.name.clone(), fingerprint: m.fingerprint.clone(), me: m.me, state, shown: shown.as_deref() == Some(m.id.as_str()), working: m.heartbeat.as_ref().is_some_and(|h| h.tasks_running > 0) });
            }
        }
        Ok(out)
    }

    pub fn machines_text(&self) -> Result<String, String> {
        let rows = self.machines()?;
        if rows.is_empty() {
            return Ok("This computer is in no pair group, so there is no other computer to show.".into());
        }
        let mut out: Vec<String> = rows.iter().map(|r| format!("{} [{}]: {}, {}{}", r.name, r.fingerprint, r.state, if r.working { "working" } else { "idle" }, if r.shown { " (shown on this computer now)" } else { "" })).collect();
        out.push(self.hub.display_link_words());
        if let (Some(d), Some(_)) = (self.hub.display_wanted(), self.hub.display_shown_member()) {
            out.push(format!("It is shown on display {d}."));
        }
        Ok(out.join("\n"))
    }

    fn machine_target(&self, who: &str) -> Result<(String, String, String), String> {
        let rows = self.machines()?;
        let w = who.trim().to_lowercase();
        let hits: Vec<&MachineRow> = rows.iter().filter(|r| !r.me && (r.name.to_lowercase() == w || r.fingerprint == w || r.id == w || (w.len() >= 6 && r.id.starts_with(&w)))).collect();
        match hits.as_slice() {
            [r] => Ok((r.fleet.clone(), r.id.clone(), format!("{} [{}]", r.name, r.fingerprint))),
            [] => Err(format!("no other computer of the pair group matches {who}")),
            _ => Err(format!("more than one computer matches {who}: use the fingerprint")),
        }
    }

    /// Show another computer of the pair group on this one: asks first (a card with the name and fingerprint); this computer's keyboard and
    /// mouse then drive that computer until the person goes back. The sentence says whether the picture is open or waits for the other person.
    pub fn machine_show(&self, who: &str) -> Result<String, String> {
        self.machine_show_on(who, None)
    }

    /// The most displays one computer can name in a `display` argument (the switch lists at most this many computers too).
    pub const MAX_DISPLAYS: u32 = 8;

    /// `display`: the display (counted from 1) that should show the computer; the core keeps it for the shell, which puts the Machines pane
    /// there (F-FLEET-49). Checked before anything is asked.
    pub fn machine_show_on(&self, who: &str, display: Option<u32>) -> Result<String, String> {
        if let Some(d) = display {
            if d == 0 || d > Self::MAX_DISPLAYS {
                return Err(format!("display is a whole number from 1 to {}: {d} is not", Self::MAX_DISPLAYS));
            }
        }
        let (fleet, id, label) = self.machine_target(who)?;
        let at = display.map(|d| format!(" on display {d}")).unwrap_or_default();
        self.manage(&format!("show {label} on this computer{at}, with this keyboard and mouse driving it"))?;
        use crate::fleet_display::LinkState;
        let r = self.hub.display_show(&fleet, &id)?;
        self.hub.display_want(display);
        match r {
            LinkState::Live => Ok(format!("Showing {label}{at}. This computer's keyboard and mouse drive it; press Control + Alt + Home to come back.")),
            LinkState::Waiting => Ok(format!("{label} has to approve this view once: a card is shown on that computer with this computer's name and fingerprint. Ask again after the person there has approved it.")),
            other => Err(format!("{label} could not be shown: {other:?}")),
        }
    }

    /// Back to this computer's own screen. Never asks: it only returns to what the person already had.
    pub fn machine_back(&self) -> Result<String, String> {
        self.gate.record("display.view.back", "");
        self.hub.display_back();
        Ok("Back on this computer's own screen.".into())
    }

    /// The role of this computer as a screen others may view (`on`/`off`), and who may: `approve`, `refuse`, `revoke`. Every change asks.
    pub fn machine_host(&self, a: &Value) -> Result<String, String> {
        match text(a, "action") {
            "on" => {
                self.manage("let the computers of the pair group ask to see this computer's screen (each one still needs your approval)")?;
                self.hub.display_host_set(true)?;
                Ok("This computer now shares its screen with approved computers of the pair group. Each master that asks waits for your approval first.".into())
            }
            "off" => {
                self.manage("stop sharing this computer's screen with the pair group")?;
                self.hub.display_host_set(false)?;
                Ok("This computer no longer shares its screen; a running view ended.".into())
            }
            "approve" => {
                let r = self.hub.display_requests().into_iter().find(|r| r.id == text(a, "request") || r.name.eq_ignore_ascii_case(text(a, "request")) || r.fingerprint == text(a, "request")).ok_or("nobody waits to see this screen")?;
                self.manage(&format!("let {} [{}] see this computer's screen and type on it (until you withdraw it)", r.name, r.fingerprint))?;
                let n = self.hub.display_approve(&r.id)?;
                Ok(format!("{n} may now view this screen and type on it. Withdraw it with machine_host revoke."))
            }
            "refuse" => {
                self.manage(&format!("refuse the view requested by {}", text(a, "request")))?;
                Ok(format!("Refused {}.", self.hub.display_refuse(text(a, "request"))?))
            }
            "revoke" => {
                self.manage(&format!("withdraw {}'s approval to see this computer's screen", text(a, "request")))?;
                Ok(format!("{} may no longer view this screen.", self.hub.display_revoke(text(a, "request"))?))
            }
            "list" => {
                self.gate.read("who may see this screen")?;
                let mut out = vec![format!("This computer shares its screen: {}.", if self.hub.display_host_on() { "yes" } else { "no" })];
                for r in self.hub.display_requests() {
                    out.push(format!("Waiting for your approval: {} [{}] (machine_host approve, request {}).", r.name, r.fingerprint, r.name));
                }
                for v in self.hub.display_approved() {
                    out.push(format!("Approved: {} [{}]{}.", v.name, v.fingerprint, if self.hub.display_active().as_deref() == Some(v.name.as_str()) { ", viewing now" } else { "" }));
                }
                Ok(out.join("\n"))
            }
            _ => Err("action is one of on, off, approve, refuse, revoke, list".into()),
        }
    }

    // ------------------------------------------------------------------------------------------ what the Machines screen is handed

    /// How long one look at the shown computer keeps the pull thread running, and how often it pulls.
    const LEASE_SECS: u64 = 3;
    const PULL_EVERY: std::time::Duration = std::time::Duration::from_millis(100);

    /// Everything the Machines screen reads in one call (a free read, through `fleet.read`): the computers, the link in words, the role of this
    /// computer and the masters waiting for its person to decide.
    pub fn machines_data(&self) -> Result<iyakki_shared::fleetdisplay::MachinesData, String> {
        use iyakki_shared::fleetdisplay::{MachineData, MachinesData, ViewAsk};
        let rows = self.machines()?;
        Ok(MachinesData {
            machines: rows.into_iter().map(|r| MachineData { fleet: r.fleet, id: r.id, name: r.name, fingerprint: r.fingerprint, me: r.me, state: r.state, shown: r.shown, working: r.working }).collect(),
            link_words: self.hub.display_link_words(),
            host_on: self.hub.display_host_on(),
            requests: self.hub.display_requests().into_iter().map(|r| ViewAsk { id: r.id, name: r.name, fingerprint: r.fingerprint }).collect(),
            viewed_by: self.hub.display_active(),
            secret_focus: self.hub.display_secret_focus(),
            picture_seq: self.hub.display_tiles_received() as u64,
            shown_display: self.hub.display_wanted(),
        })
    }

    /// What a person does on the Machines screen. Each change asks the core first, in the same words as the chat tool (the tool and the screen
    /// are one thing); coming back and the look lease never ask.
    pub fn machines_act(&self, act: iyakki_shared::fleetdisplay::MachineAct) -> Result<String, String> {
        use iyakki_shared::fleetdisplay::MachineAct as A;
        let on = |action: &str, request: &str| self.machine_host(&json!({"action": action, "request": request}));
        match act {
            A::Show(who) => {
                let r = self.machine_show(&who);
                self.hub.display_lease(Self::LEASE_SECS, Self::PULL_EVERY);
                r
            }
            A::Back => {
                self.hub.display_lease(0, Self::PULL_EVERY);
                self.machine_back()
            }
            A::HostOn(true) => on("on", ""),
            A::HostOn(false) => on("off", ""),
            A::Approve(r) => on("approve", &r),
            A::Refuse(r) => on("refuse", &r),
            A::Revoke(r) => on("revoke", &r),
            A::Lease(secs) => {
                self.hub.display_lease(secs.min(30), Self::PULL_EVERY);
                Ok(String::new())
            }
        }
    }

    /// The shown computer's picture, cut down to fit `max_w` by `max_h`, when it is newer than `after` (`None` when nothing changed or nothing is
    /// shown). Looking renews the lease, so the pull thread runs exactly while somebody reads this.
    pub fn machines_picture(&self, after: u64, max_w: u32, max_h: u32) -> Result<Option<iyakki_shared::fleetdisplay::MachinePicture>, String> {
        self.hub.display_lease(Self::LEASE_SECS, Self::PULL_EVERY);
        let seq = self.hub.display_tiles_received() as u64;
        if seq == 0 || seq == after {
            return Ok(None);
        }
        let Some(fb) = self.hub.display_picture() else { return Ok(None) };
        if fb.w == 0 || fb.h == 0 {
            return Ok(None);
        }
        let (src_w, src_h) = (fb.w, fb.h);
        let scale = (f64::from(max_w.max(1)) / f64::from(fb.w)).min(f64::from(max_h.max(1)) / f64::from(fb.h)).min(1.0);
        // the canvas refuses an image over MAX_PICTURE_BYTES and draws nothing then (KI-5994): the area asked for may be bigger than one image
        let room = (iyakki_shared::fleetdisplay::MAX_PICTURE_BYTES as f64 / (f64::from(fb.w) * f64::from(fb.h) * 4.0)).sqrt() * 0.99;
        let scale = scale.min(room);
        let fb = if scale < 1.0 { fb.downscale(((f64::from(fb.w) * scale) as u32).max(1), ((f64::from(fb.h) * scale) as u32).max(1)) } else { fb };
        Ok(Some(iyakki_shared::fleetdisplay::MachinePicture { seq, w: fb.w, h: fb.h, src_w, src_h, rgba_b64: crate::fleet_display::encode(&fb.rgba) }))
    }

    /// The master's keyboard and pointer, to the shown computer only. No ask per key: the person approved the view when they showed it, and the
    /// host checks it again with every message; what is typed is in no log line.
    pub fn machines_send(&self, events: Vec<crate::fleet_display::InputEvent>) -> Result<(), String> {
        self.hub.display_lease(Self::LEASE_SECS, Self::PULL_EVERY);
        // queued and sent by a thread of the view: a link that died mid-session refuses in words at once and never holds the keyboard
        self.hub.display_send_queued(events)
    }

    /// A small picture of another computer for the switcher (its host blanks protected fields); needs the host's approval of the view.
    pub fn machines_preview(&self, who: &str, w: u32, h: u32) -> Result<iyakki_shared::fleetdisplay::MachinePicture, String> {
        self.gate.read("a small picture of another computer")?;
        let (fleet, id, label) = self.machine_target(who)?;
        // the one the hub holds (at most a few seconds old); a new one is fetched in the background at a low rate, so a computer that does not
        // answer never holds the switcher
        let fb = self.hub.display_peek_cached(&fleet, &id, w, h)?.ok_or_else(|| format!("no small picture of {label} yet: it is being fetched, or that computer does not let this one see it"))?;
        Ok(iyakki_shared::fleetdisplay::MachinePicture { seq: 0, w: fb.w, h: fb.h, src_w: fb.w, src_h: fb.h, rgba_b64: crate::fleet_display::encode(&fb.rgba) })
    }

    pub fn set_accept(&self, mode: Accept) -> Result<String, String> {
        ask(|| self.gate.receive(&format!("work from other members: {}", mode.label())))?;
        self.hub.set_accept(mode);
        Ok(format!("Work from other members: {}.", mode.label()))
    }

    /// The setting by its word (`ask`, `never`, `members`), for a screen that keeps words.
    pub fn set_accept_word(&self, w: &str) -> Result<String, String> {
        self.set_accept(Accept::parse(w).ok_or("the setting is ask, never or members")?)
    }

    pub fn trust(&self, fleet: &str, who: &str, on: bool) -> Result<String, String> {
        ask(|| self.gate.receive(&format!("{} work from {who} without asking", if on { "accept" } else { "stop accepting" })))?;
        let n = self.hub.trust(fleet, who, on)?;
        Ok(format!("{n} is {} trusted. Takes effect when the setting is \"members\".", if on { "now" } else { "no longer" }))
    }

    pub fn decide(&self, id: &str, accept: bool) -> Result<String, String> {
        if let Some(book) = self.hub.jobs().filter(|b| !id.is_empty() && b.waiting().iter().any(|j| j.spec.id.starts_with(id))) {
            ask(|| self.gate.receive(&format!("{} a job from another member (it runs in this computer's developer namespace)", if accept { "accept" } else { "decline" })))?;
            let said = book.decide(id, accept)?;
            if accept {
                book.tick();
            }
            return Ok(said);
        }
        ask(|| self.gate.receive(&format!("{} a task from another member", if accept { "accept" } else { "decline" })))?;
        let t = self.hub.inbox_decide(id, accept)?;
        if !accept {
            return Ok(format!("Declined \"{t}\"."));
        }
        match self.hub.attached() {
            Some(a) => {
                let lines = a.worker.tick();
                Ok(format!("Accepted \"{t}\". {}", if lines.is_empty() { "It is queued as a task of the open workspace.".to_string() } else { lines.join(" ") }))
            }
            None => Ok(format!("Accepted \"{t}\". No IDE workspace is open on this computer, so it waits in the inbox as accepted; it starts as a task when a workspace is opened in the IDE.")),
        }
    }
}

/// The tools: wraps another set (the chat chain).
pub struct FleetTools {
    inner: Arc<dyn Tools>,
    api: FleetApi,
}

impl FleetTools {
    pub fn new(inner: Arc<dyn Tools>, api: FleetApi) -> FleetTools {
        FleetTools { inner, api }
    }

    fn pair(&self, a: &Value) -> Result<String, String> {
        match text(a, "action") {
            "create" => self.api.create(text(a, "name"), &FleetApi::my_name(a)),
            "offer" => self.api.offer(text(a, "fleet")),
            "join" => self.api.join(text(a, "address"), text(a, "code"), &FleetApi::my_name(a)),
            "accept" => self.api.accept_offer(text(a, "request")),
            "drop" => self.api.drop_offer(text(a, "request")),
            "approve" => self.api.approve(text(a, "request")),
            "refuse" => self.api.reject(text(a, "request")),
            "remove" => self.api.remove(text(a, "fleet"), text(a, "member")),
            "admin" => self.api.admin(text(a, "fleet"), text(a, "member"), a.get("on").and_then(Value::as_bool).unwrap_or(true)),
            "address" => self.api.address(text(a, "fleet"), text(a, "member"), text(a, "address")),
            "tls" => self.api.use_tls(a.get("on").and_then(Value::as_bool).unwrap_or(true)),
            "relay" => self.api.use_relay(a.get("on").and_then(Value::as_bool).unwrap_or(true)),
            "interval" => self.api.set_interval(a.get("seconds").and_then(Value::as_u64).unwrap_or(0)),
            _ => Err("action is one of create, offer, join, accept, drop, approve, refuse, remove, admin, address, tls, relay, interval".into()),
        }
    }

    fn receive(&self, a: &Value) -> Result<String, String> {
        match text(a, "action") {
            "accept" => self.api.decide(text(a, "task"), true),
            "decline" => self.api.decide(text(a, "task"), false),
            "mode" => match Accept::parse(text(a, "mode")) {
                Some(m) => self.api.set_accept(m),
                None => Err("mode is ask, never or members".into()),
            },
            "trust" => self.api.trust(text(a, "fleet"), text(a, "member"), a.get("on").and_then(Value::as_bool).unwrap_or(true)),
            _ => Err("action is one of accept, decline, mode, trust".into()),
        }
    }
}

impl Tools for FleetTools {
    fn inner_tools(&self) -> Option<&dyn Tools> {
        Some(&*self.inner)
    }

    fn defs(&self) -> Vec<ToolDef> {
        let mut v = self.inner.defs();
        v.retain(|d| !is_fleet_tool(&d.spec.name) && !is_machine_tool(&d.spec.name) && !is_work_tool(&d.spec.name));
        let t = |name: &str, d: &str, schema: Value, risk: Risk| ToolDef { spec: ToolSpec { name: name.into(), description: d.into(), schema }, risk, untrusted: false };
        v.push(t(STATUS, "Show the fleets (pair groups of IYAKKI computers) this computer is in: members, their disk, load, memory and models, join requests, and the work sent and received. Never shows a join code. Reads only.", json!({"type": "object", "properties": {}}), Risk::Safe));
        v.push(t(
            PAIR,
            "Pair computers. action: create (name, my_name), offer (fleet: make a one-time join code the person shows to the other computer), join (address host:port, or tls://host:port#fingerprint for a computer beyond the LAN, code, my_name: ask another computer to let this one join), accept (request: accept the offer that arrived), drop, approve (request: let a computer that asked to join in), refuse, remove (fleet, member: the group key changes), admin (fleet, member, on), address (fleet, member, address: where a member is reached, host:port or tls://host:port#fingerprint), tls (on: make this computer's fleet channel use TLS with the developer-mode certificate; other computers pin the fingerprint), relay (on: use the relay for a computer that cannot be reached directly; its address is then relay://MAILBOX, given with the address action), interval (seconds, 10 to 30: how often this computer shares its figures). Always asks the person.",
            json!({"type": "object", "properties": {"action": {"type": "string"}, "name": {"type": "string"}, "my_name": {"type": "string"}, "fleet": {"type": "string"}, "address": {"type": "string"}, "code": {"type": "string"}, "request": {"type": "string"}, "member": {"type": "string"}, "on": {"type": "boolean"}, "seconds": {"type": "integer"}}, "required": ["action"]}),
            Risk::Ask,
        ));
        v.push(t(
            TOOLBOX_JOB,
            "Run one command line (bash, git, grep, cargo) on a paired computer in a pod of its own developer namespace, for work this computer cannot do (no shell, no git, no cargo). action run (default): command, to (a name or fingerprint; leave it out and the member that fits is chosen); the person is asked every time, with the command shown, and the other computer's person is asked too. action result: id (the first letters of the job id the run gave): the exit code and the end of the output, or that it has not finished. No secret is sent.",
            json!({"type": "object", "properties": {"action": {"type": "string"}, "command": {"type": "string"}, "to": {"type": "string"}, "fleet": {"type": "string"}, "id": {"type": "string"}}}),
            Risk::Ask,
        ));
        v.push(t(LEAVE, "Leave a fleet: the other members are told and this computer forgets the fleet. Always asks the person.", json!({"type": "object", "properties": {"fleet": {"type": "string"}}}), Risk::Ask));
        v.push(t(
            ASSIGN,
            "Send one task to another member of a fleet (to: a name or fingerprint; leave it out and the member whose models and load fit is chosen): title, goal, after (ids of tasks that must be applied first), optional base_branch, base_commit, rows, budget_tokens, model_class. No secrets in it. The other computer's person decides whether to accept. Or send a JOB instead of a task (job: kind build or test, image, command as a list, cpu in processors, memory_mb, gpu, timeout_s; no goal needed): the member is chosen from the heartbeats and what it can take, and the job runs as a pod in that computer's own developer namespace under its quota; its person always gets a card. Always asks the person.",
            json!({"type": "object", "properties": {"fleet": {"type": "string"}, "to": {"type": "string"}, "title": {"type": "string"}, "goal": {"type": "string"}, "base_branch": {"type": "string"}, "base_commit": {"type": "string"}, "rows": {"type": "array", "items": {"type": "string"}}, "budget_tokens": {"type": "integer"}, "model_class": {"type": "string"}, "job": {"type": "object", "properties": {"kind": {"type": "string"}, "image": {"type": "string"}, "command": {"type": "array", "items": {"type": "string"}}, "cpu": {"type": "number"}, "memory_mb": {"type": "integer"}, "gpu": {"type": "boolean"}, "timeout_s": {"type": "integer"}, "source": {"type": "string"}, "send_source": {"type": "boolean"}}}}, "required": ["title"]}),
            Risk::Ask,
        ));
        v.push(t(
            RECEIVE,
            "Answer work another member sent (action accept or decline, task), choose whether this computer accepts work (action mode: ask, never or members), or trust a member (action trust, fleet, member, on). Always asks the person.",
            json!({"type": "object", "properties": {"action": {"type": "string"}, "task": {"type": "string"}, "mode": {"type": "string"}, "fleet": {"type": "string"}, "member": {"type": "string"}, "on": {"type": "boolean"}}, "required": ["action"]}),
            Risk::Ask,
        ));
        v.push(t(
            WORK,
            "Plan, review and finish fleet work, and share the project Context. action: plan (fleet, work, features: a list of {title, goal, files, depends_on as numbers from 1, rows, model_class, to}: break the work into features, open each in the feature ledger and hand each task to the host that fits, spread over the hosts), review (fleet, task: one card per handed-back result showing the host, its start and end, its steps and decisions and the tests it saw; the person approves or refuses; a refused result is never merged), integrate (fleet, send_followups: apply the bundles the other members handed back to an integration branch in dependency order, run the tests, and make work that did not apply into new tasks), finalize (fleet: put the integration branch into the workspace's own branch), requeue (send the tasks of a silent member to another member that fits), answer (task, text: answer the question a member's task asked, shown as `asks: ...` in fleet_status), auto_requeue_on / auto_requeue_off (do that by itself after each heartbeat round; off until switched on), context_on / context_off (fleet: whether this computer shares the project Context), context_push (fleet: send the notes that changed), context_resolve (fleet, note, keep: mine, theirs, both or merge, which joins the two texts line by line). Always asks the person.",
            json!({"type": "object", "properties": {"action": {"type": "string"}, "fleet": {"type": "string"}, "work": {"type": "string"}, "features": {"type": "array", "items": {"type": "object"}}, "send_followups": {"type": "boolean"}, "note": {"type": "string"}, "keep": {"type": "string"}, "task": {"type": "string"}, "text": {"type": "string"}}, "required": ["action"]}),
            Risk::Ask,
        ));
        v.push(t(WORK_STATUS, "Fleet work as the master sees it: with an id, that item (state, host, progress, result); without one, the counts by state, what waits for a person, what is blocked and why, and the hosts. Names and numbers only. Reads only.", json!({"type": "object", "properties": {"id": {"type": "string"}}}), Risk::Safe));
        v.push(t(
            WORK_ASSIGN,
            "Give the fleet's work master one item: title, goal, to (a member's name: only that computer takes it; leave it out and a computer that asks for work takes it), priority 0 to 255, optional branch, base_commit, rows. No secret in it: name a vault entry instead. The member's own settings and approvals decide whether and how it runs. Always asks the person.",
            json!({"type": "object", "properties": {"title": {"type": "string"}, "goal": {"type": "string"}, "to": {"type": "string"}, "fleet": {"type": "string"}, "priority": {"type": "integer"}, "branch": {"type": "string"}, "base_commit": {"type": "string"}, "rows": {"type": "array", "items": {"type": "string"}}, "command": {"type": "object", "description": "make it a command item: name (run_tests with profile, build with target, git_fetch with remote and branch, collect_logs with lines, layer_versions, shell with line). The member runs it only if its own list names it; a shell line always asks its person."}}, "required": ["title", "goal"]}),
            Risk::Ask,
        ));
        v.push(t(WORK_PAUSE, "Hold a fleet work item back (id): a queued one is not handed out while held, a running one is told to pause with its next renewal and keeps its lease. Always asks the person.", json!({"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"]}), Risk::Ask));
        v.push(t(WORK_RESUME, "Let a held fleet work item go again (id). Always asks the person.", json!({"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"]}), Risk::Ask));
        v.push(t(WORK_CANCEL, "Cancel a fleet work item: its lease ends and the computer running it is told to stop. Always asks the person.", json!({"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"]}), Risk::Ask));
        v.push(t(
            WORK_CARD,
            "Answer the card of work a master gave this computer (id: the work id; approve: true or false), or list the cards that wait (no id). Only the person on this computer decides; nothing the master sends can answer it. Always asks the person.",
            json!({"type": "object", "properties": {"id": {"type": "string"}, "approve": {"type": "boolean"}}}),
            Risk::Ask,
        ));
        v.push(t(
            WORK_SUGGEST,
            "Advice about a fleet work item (id; text: at most 2000 bytes, no secret). On the master it is recorded and the computer running the item shows it to its person and agent with the next renewal; on a computer that runs the item it goes to the master. Advice never changes anything by itself. Without text: list the advice (reads). Always asks the person when it sends.",
            json!({"type": "object", "properties": {"id": {"type": "string"}, "text": {"type": "string"}}, "required": ["id"]}),
            Risk::Ask,
        ));
        v.push(t(
            WORK_POLICY,
            "The commands other members may ask this computer to run, set only by its person. action: list (reads), allow or deny (name: run_tests, build, git_fetch, collect_logs or layer_versions), shell_on or shell_off (shell lines from the fleet; each line still asks the person here, whatever the settings). A command not on the list is refused in words. Always asks the person when it changes something.",
            json!({"type": "object", "properties": {"action": {"type": "string"}, "name": {"type": "string"}}}),
            Risk::Ask,
        ));
        v.push(t(
            WORK_ROLE,
            "Set this computer's part in fleet work. action: master_on (this computer keeps the work ledger and hands out items), master_off, host_on (master: the member's name: this computer takes work from it, under its own accept setting), host_off. Always asks the person.",
            json!({"type": "object", "properties": {"action": {"type": "string"}, "fleet": {"type": "string"}, "master": {"type": "string"}, "slots": {"type": "integer"}}, "required": ["action"]}),
            Risk::Ask,
        ));
        v.push(t(
            FLEET_PLAN,
            "Break a piece of work into features and hand the tasks to the paired hosts: work (what the whole is), features: a list of {title, goal, files, depends_on as numbers from 1, rows, model_class, to (a member), assignee (a member's name or a role such as tester or code reviewer; an unknown or ambiguous one is refused), kind (code, test, review, integrate or tag: goes to a member whose role takes it), acceptance: the check that says the task is done, the tests of the workspace pass when left out}. A name or role only says who gets the task: it grants nothing, and every card still asks. The plan is shown on one card (every feature, the host it goes to, its acceptance check) before anything is sent; each task then asks again. Same as fleet_work action plan.",
            json!({"type": "object", "properties": {"fleet": {"type": "string"}, "work": {"type": "string"}, "features": {"type": "array", "items": {"type": "object"}}}, "required": ["work", "features"]}),
            Risk::Ask,
        ));
        v.push(t(
            FLEET_MEMBER_SET,
            "Give a fleet member a display name and roles, as labels for the plan and the cards: member (its name, the first letters of its fingerprint or `me`), name (at most 40 characters, no brackets), roles (a list: software engineer, tester, individual contributor, code reviewer, merge and release tagger, or your own words), note, clear (true removes them). Fields you leave out stay as they were. A name is never an identity (the key stays) and a role grants nothing. Only the fleet's administrator names other members; a member may name its own computer. Always asks.",
            json!({"type": "object", "properties": {"fleet": {"type": "string"}, "member": {"type": "string"}, "name": {"type": "string"}, "roles": {"type": "array", "items": {"type": "string"}}, "note": {"type": "string"}, "clear": {"type": "boolean"}}, "required": ["member"]}),
            Risk::Ask,
        ));
        v.push(t(
            FLEET_REVIEW,
            "Review the work the hosts handed back: one card per result with the host, its start and end, the steps and decisions it logged, what the bundle changes (counted here) and the tests the host says it saw. Approve to allow the merge; refuse to keep it out, and the refused work goes back to its host with the reason (that send asks again). task: the first letters of one task id.",
            json!({"type": "object", "properties": {"fleet": {"type": "string"}, "task": {"type": "string"}}}),
            Risk::Safe,
        ));
        v.push(t(
            FLEET_MERGE,
            "Merge the work approved in review, in plan order, into an integration branch of the open workspace and run its tests (fleet_work action finalize then puts it in your own branch). Refused or unreviewed work is not merged. send_followups: make work that did not apply into new tasks. Asks every time.",
            json!({"type": "object", "properties": {"fleet": {"type": "string"}, "send_followups": {"type": "boolean"}}}),
            Risk::Ask,
        ));
        v.push(t(
            FLEET_WORK_LOG,
            "Read what the hosts did for the work they handed back: when each started and ended, the steps it took and the decisions it made with the reason (from the host's own feature ledger; nothing that looks like a credential). task: the first letters of one task id. A free read.",
            json!({"type": "object", "properties": {"fleet": {"type": "string"}, "task": {"type": "string"}}}),
            Risk::Safe,
        ));
        v.push(t(
            WORK_NAMESPACE,
            "This computer's own namespace for fleet jobs (`dev-<computer>` in its dev cluster). action status (a free read): where it stands. action make: makes it with the same limits as a developer namespace, after asking the person; Auto mode never approves it. A namespace IYAKKI did not make is never touched.",
            json!({"type": "object", "properties": {"action": {"type": "string"}}}),
            Risk::Safe,
        ));
        v.push(t(
            WORK_SOURCE,
            "How a fleet job's source reaches this computer. A job sent with send_source carries the commit of the master's open project as a Git bundle; this computer fetches it from the work master over the fleet channel and an init container unpacks it into the job's /src. action status (a free read): whether the image and address are set. action set (image: the image of the init container, which needs git, wget and sha256sum, for example one the person trusts; address: the host name or IP address a pod reaches this computer by): asks the person; Auto mode never approves it. action clear: removes the setting, after asking. Nothing is chosen for the person.",
            json!({"type": "object", "properties": {"action": {"type": "string"}, "image": {"type": "string"}, "address": {"type": "string"}}}),
            Risk::Safe,
        ));
        v.push(t(
            WORK_PLAN_PROPOSE,
            "Draw a plan for the fleet's work master: steps (each: title, goal, optional files, depends_on: step numbers from 1 that must succeed first, optional_on: steps that must only have ended, on_failure_of: steps this one runs after only if they failed), plus id and title. Nothing runs and no item exists until a person accepts the plan with work_plan_accept; a cycle is refused with a sentence. Never asks.",
            json!({"type": "object", "properties": {"id": {"type": "string"}, "title": {"type": "string"}, "steps": {"type": "array", "items": {"type": "object"}}}, "required": ["steps"]}),
            Risk::Safe,
        ));
        v.push(t(WORK_PLAN_SHOW, "Show a plan (id) with each item, what it waits for, and if it was accepted its state and why; without an id the list of plans. Reads only.", json!({"type": "object", "properties": {"id": {"type": "string"}}}), Risk::Safe));
        v.push(t(WORK_PLAN_ACCEPT, "Accept a plan (id): all its items arrive in the master's queue in one step and the ones with nothing to wait for are offered. Always asks the person; Auto mode never approves it.", json!({"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"]}), Risk::Ask));
        v.push(t(WORK_PLAN_REJECT, "Reject a proposed plan (id): nothing of it ever runs. Never asks (it only stops).", json!({"type": "object", "properties": {"id": {"type": "string"}}, "required": ["id"]}), Risk::Safe));
        v.push(t(
            WORK_KILL,
            "The fleet work kill switch (on: true ends every lease at once with no blame on the items, tells every computer running work to stop, and hands out nothing until it is off). Switching it ON never asks and is always available, and is audited. Switching it off (on: false) asks the person.",
            json!({"type": "object", "properties": {"on": {"type": "boolean"}}, "required": ["on"]}),
            Risk::Safe,
        ));
        v.push(t(
            WORK_LIMITS,
            "The limits of fleet work in words (action show, a free read): the fleet's cost cap, quiet hours and their rule, the kill switch. action set changes them and asks the person: quiet (finish: running work finishes; pause: running work is paused until quiet hours end; off) and fleet_cap_cents (0 clears the cap). schedule (a window by the clock like 22:00-06:30 or mon-fri 22:00-06:30, or off) turns the master's quiet hours on and off by itself with schedule_rule finish or pause; host_schedule is this computer's own window, in which it drains. Auto mode never approves a change.",
            json!({"type": "object", "properties": {"action": {"type": "string"}, "quiet": {"type": "string"}, "fleet_cap_cents": {"type": "integer"}, "schedule": {"type": "string"}, "schedule_rule": {"type": "string"}, "host_schedule": {"type": "string"}}}),
            Risk::Ask,
        ));
        v.push(t(
            WORK_DRAIN,
            "Drain this computer before an update: on: true stops it taking new fleet work and lets what it holds finish (never asks); with no `on` it says where the drain stands (ready when nothing is held); on: false takes work again and asks the person.",
            json!({"type": "object", "properties": {"on": {"type": "boolean"}}}),
            Risk::Safe,
        ));
        v.push(t(MACHINES_LIST, "List the computers of the pair group that can be shown on this computer (the Machines switcher): name, fingerprint, state (up, not reachable, refused) and which one is shown now. Reads only.", json!({"type": "object", "properties": {}}), Risk::Safe));
        v.push(t(
            MACHINE_SHOW,
            "Show another computer of the pair group on this computer (who: name or fingerprint). This computer's keyboard and mouse then drive that computer; its own sign-in applies and this computer never keeps its password. The first view of each master is approved on that computer. Always asks the person.",
            json!({"type": "object", "properties": {"who": {"type": "string"}, "display": {"type": "integer", "description": "optional: the display (counted from 1) that shows it; the others keep this computer's own screen"}}, "required": ["who"]}),
            Risk::Ask,
        ));
        v.push(t(
            HAND_ON,
            "Hand a run of the AI IDE on to another computer of the fleet: work is the task's work id (task-...), to the member's name. What moves is the run's goal and its working copy's changes as a patch against the same commit; its conversation does NOT move. The person at the other computer answers a card each time. The run here keeps its work item and goes on until the person stops it. A patch that is too big or holds a credential is refused in words. Always asks the person.",
            json!({"type": "object", "properties": {"work": {"type": "string"}, "to": {"type": "string"}, "fleet": {"type": "string"}}, "required": ["work", "to"]}),
            Risk::Ask,
        ));
        v.push(t(MACHINE_BACK, "Go back to this computer's own screen from a shown computer. Never asks (it only returns).", json!({"type": "object", "properties": {}}), Risk::Safe));
        v.push(t(
            MACHINE_HOST,
            "Let other computers of the pair group see and drive this computer's screen. action: on, off, approve (request: the name or fingerprint of the master that asked), refuse, revoke, list (reads). Always asks the person on this computer.",
            json!({"type": "object", "properties": {"action": {"type": "string"}, "request": {"type": "string"}}, "required": ["action"]}),
            Risk::Ask,
        ));
        v
    }

    fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        match name {
            WORK => self.work(args),
            WORK_STATUS => self.api.work_status_text(text(args, "id")),
            WORK_ASSIGN => self.api.work_assign(args),
            HAND_ON => self.api.hand_on(args),
            WORK_CANCEL => self.api.work_cancel(text(args, "id")),
            WORK_PAUSE => self.api.work_pause(text(args, "id"), true),
            WORK_RESUME => self.api.work_pause(text(args, "id"), false),
            WORK_CARD => self.api.work_card(args),
            WORK_ROLE => self.api.work_role(args),
            FLEET_PLAN => self.api.plan_work(args),
            FLEET_MEMBER_SET => self.api.member_set(args),
            FLEET_REVIEW => self.api.review(text(args, "fleet"), text(args, "task")),
            FLEET_MERGE => self.api.integrate(text(args, "fleet"), args.get("send_followups").and_then(Value::as_bool).unwrap_or(false)),
            FLEET_WORK_LOG => self.api.work_log_text(text(args, "fleet"), text(args, "task")),
            WORK_NAMESPACE => self.api.work_namespace(args),
            WORK_SOURCE => self.api.work_source(args),
            WORK_SUGGEST => self.api.work_suggest(args),
            WORK_POLICY => self.api.work_policy(args),
            WORK_PLAN_PROPOSE => self.api.work_plan_propose(args),
            WORK_PLAN_SHOW => self.api.work_plan_show(text(args, "id")),
            WORK_PLAN_ACCEPT => self.api.work_plan_accept(text(args, "id")),
            WORK_PLAN_REJECT => self.api.work_plan_reject(text(args, "id")),
            WORK_KILL => self.api.work_kill(args.get("on").and_then(Value::as_bool).ok_or("say on true or false")?),
            WORK_LIMITS => self.api.work_limits(args),
            WORK_DRAIN => self.api.work_drain(args),
            MACHINES_LIST => self.api.machines_text(),
            MACHINE_SHOW => self.api.machine_show_on(text(args, "who"), display_arg(args)?),
            MACHINE_BACK => self.api.machine_back(),
            MACHINE_HOST => self.api.machine_host(args),
            STATUS => self.api.status_text(),
            PAIR => self.pair(args),
            LEAVE => self.api.leave(text(args, "fleet")),
            ASSIGN => self.api.assign(args),
            TOOLBOX_JOB => self.api.toolbox_job(args),
            RECEIVE => self.receive(args),
            _ => self.inner.call(name, args),
        }
    }

    fn describe(&self, name: &str, args: &Value) -> String {
        match name {
            STATUS => "Show the fleets of this computer".into(),
            PAIR => match text(args, "action") {
                "create" => format!("Create the fleet {}", text(args, "name")),
                "offer" => "Make a one-time join code".into(),
                "join" => format!("Ask {} to let this computer join its fleet", text(args, "address")),
                "accept" => "Accept the offer to join a fleet".into(),
                "approve" => "Let a computer join the fleet".into(),
                "remove" => format!("Remove {} from the fleet", text(args, "member")),
                "address" => format!("Set where {} is reached", text(args, "member")),
                "tls" => "Make the fleet channel use TLS (for members beyond the LAN)".into(),
                "relay" => "Switch the fleet relay on or off (for members that cannot be reached directly)".into(),
                "interval" => format!("Share this computer's figures every {} seconds", args.get("seconds").and_then(Value::as_u64).unwrap_or(0)),
                a => format!("Fleet: {a}"),
            },
            LEAVE => "Leave the fleet".into(),
            ASSIGN => format!("Send the task \"{}\" to {}", text(args, "title"), text(args, "to")),
            TOOLBOX_JOB if text(args, "action") == "result" => format!("Read the result of the toolbox job {}", text(args, "id")),
            TOOLBOX_JOB => format!("Run `{}` on {}", text(args, "command"), if text(args, "to").is_empty() { "a paired computer" } else { text(args, "to") }),
            RECEIVE => format!("Fleet work: {}", text(args, "action")),
            WORK_STATUS => "Show fleet work".into(),
            WORK_ASSIGN => format!("Give the fleet work \"{}\"", text(args, "title")),
            HAND_ON => format!("Hand the run {} on to {} (its goal and changes, not its conversation)", text(args, "work"), text(args, "to")),
            WORK_CANCEL => format!("Cancel the fleet work {}", text(args, "id")),
            WORK_PAUSE => format!("Hold back the fleet work {}", text(args, "id")),
            WORK_RESUME => format!("Let the fleet work {} go again", text(args, "id")),
            WORK_CARD => format!("Answer the card of fleet work {}", text(args, "id")),
            WORK_ROLE => format!("Fleet work role: {}", text(args, "action")),
            FLEET_PLAN => format!("Plan the work \"{}\" and hand its tasks to hosts", text(args, "work")),
            FLEET_MEMBER_SET => format!("Give {} the name {} and roles {}", text(args, "member"), text(args, "name"), args.get("roles").map(|r| r.to_string()).unwrap_or_default()),
            FLEET_REVIEW => "Review the work the hosts handed back".into(),
            FLEET_MERGE => "Apply the approved work other members handed back to an integration branch".into(),
            FLEET_WORK_LOG => "Read the work log of the hosts".into(),
            WORK_NAMESPACE => format!("Fleet work namespace: {}", text(args, "action")),
            WORK_SOURCE => format!("Fleet job source delivery: {}", text(args, "action")),
            WORK_SUGGEST => format!("Advice about the fleet work {}", text(args, "id")),
            WORK_POLICY => format!("Commands other members may run here: {} {}", text(args, "action"), text(args, "name")),
            WORK_PLAN_PROPOSE => format!("Draw the fleet work plan \"{}\"", text(args, "title")),
            WORK_PLAN_SHOW => "Show a fleet work plan".into(),
            WORK_PLAN_ACCEPT => format!("Accept the fleet work plan {}", text(args, "id")),
            WORK_PLAN_REJECT => format!("Reject the fleet work plan {}", text(args, "id")),
            WORK_KILL => format!("Fleet work kill switch {}", if args.get("on").and_then(Value::as_bool) == Some(false) { "off" } else { "ON" }),
            WORK_LIMITS => format!("Fleet work limits: {}", text(args, "action")),
            WORK_DRAIN => "Drain this computer's fleet work".into(),
            MACHINES_LIST => "List the computers that can be shown on this one".into(),
            MACHINE_SHOW => format!("Show {} on this computer{}", text(args, "who"), display_arg(args).ok().flatten().map(|d| format!(", on display {d}")).unwrap_or_default()),
            MACHINE_BACK => "Go back to this computer's own screen".into(),
            MACHINE_HOST => format!("Screen sharing: {}", text(args, "action")),
            WORK => match text(args, "action") {
                "plan" => format!("Plan the work \"{}\" and hand its tasks to hosts", text(args, "work")),
                "review" => "Review the work the hosts handed back".into(),
                "integrate" => "Apply the work other members handed back to an integration branch".into(),
                "finalize" => "Merge the integration branch into your branch".into(),
                a => format!("Fleet: {a}"),
            },
            _ => self.inner.describe(name, args),
        }
    }

    fn preview(&self, name: &str, args: &Value) -> Option<String> {
        match name {
            TOOLBOX_JOB if text(args, "action") != "result" => Some(format!("Computer: {}\nCommand: {}\n\nRuns as `bash -c` in a pod of that computer's own developer namespace ({}), under its limits, with no secret and no access to its files. The person there answers a card of their own before anything starts.", if text(args, "to").is_empty() { "the member that fits" } else { text(args, "to") }, text(args, "command"), crate::toolbox_run::IMAGE)),
            ASSIGN => Some(format!("To: {}\nTitle: {}\nBase: {} {}\nBudget: {} tokens\nGoal:\n{}\n\nNo secret is sent; the other computer's own approvals and limits apply.", text(args, "to"), text(args, "title"), text(args, "base_branch"), text(args, "base_commit"), args.get("budget_tokens").and_then(Value::as_u64).unwrap_or(0), text(args, "goal"))),
            WORK_PLAN_ACCEPT => self.api.hub.work_plan_show(text(args, "id")).ok(),
            PAIR if text(args, "action") == "accept" => self.api.pending_ticket(text(args, "request")).ok().and_then(|t| self.api.hub.offer_card(&t).ok()),
            PAIR if text(args, "action") == "approve" => self.api.request_id(text(args, "request")).ok().map(|(_, w)| format!("{w} asked to join. Approve only if the fingerprint is the one the other computer shows.")),
            MACHINE_SHOW => Some(format!("Show: {}{}\nThis computer's keyboard and mouse will drive that computer until you press Control + Alt + Home. The first view of this computer is approved by the person at that computer. Its own sign-in applies: type the password there; this computer does not keep it. The picture is not recorded.", text(args, "who"), display_arg(args).ok().flatten().map(|d| format!(" (on display {d})")).unwrap_or_default())),
            MACHINE_HOST if text(args, "action") == "approve" => self.api.hub.display_requests().into_iter().find(|r| r.name.eq_ignore_ascii_case(text(args, "request")) || r.id == text(args, "request") || r.fingerprint == text(args, "request")).map(|r| format!("{} asked to see this computer's screen and to type on it. Fingerprint {}. Approve only if it is the fingerprint that computer shows. Keyboard and mouse of that computer's person drive this one while it is shown; protected fields are never previewed or logged.", r.name, r.fingerprint)),
            _ if is_fleet_tool(name) || is_machine_tool(name) || is_work_tool(name) => None,
            _ => self.inner.preview(name, args),
        }
    }

    fn refusal(&self, name: &str, args: &Value) -> Option<String> {
        if name == TOOLBOX_JOB && text(args, "action") != "result" {
            return FleetApi::toolbox_line(args).err();
        }
        if name == ASSIGN && args.get("job").is_some() {
            return FleetApi::job_spec(args, "0".repeat(32)).err();
        }
        if name == ASSIGN {
            if let Err(e) = (AssignBody { id: "0".repeat(32), title: text(args, "title").into(), goal: text(args, "goal").into(), base_branch: text(args, "base_branch").into(), base_commit: text(args, "base_commit").into(), rows: vec![], context_digest: String::new(), budget_tokens: args.get("budget_tokens").and_then(Value::as_u64).unwrap_or(0), model_class: text(args, "model_class").into(), after: vec![] }).check() {
                return Some(e);
            }
        }
        if is_fleet_tool(name) || is_machine_tool(name) || is_work_tool(name) {
            return None;
        }
        self.inner.refusal(name, args)
    }
}

/// Send the tasks of silent members to other members that fit. `first_ask`: the core is asked once for the batch (the person's call); without
/// it (the automatic requeue the person switched on) the moves are written to the access log instead.
pub fn requeue_with(hub: &Arc<Hub>, gate: &dyn Fleet, first_ask: bool) -> Result<String, String> {
    let lost = hub.requeue_lost();
    if lost.is_empty() {
        return Ok("No member holding work is silent.".into());
    }
    if first_ask {
        ask(|| gate.assign(&format!("send {} task(s) of a silent member to other members", lost.len())))?;
    } else {
        gate.record("fleet.requeue.auto", &format!("tasks={}", lost.len()));
    }
    let mut out = vec![];
    for o in lost {
        let Some(mut body) = o.body.clone() else { continue };
        let st = hub.status();
        let want = crate::fleet_work::Want { not: vec![o.to.clone()], ..Default::default() };
        match crate::fleet_work::pick_member(&st, &o.fleet, &want) {
            Some(m) => {
                body.id = hex(&random::<16>()?);
                match hub.assign(&o.fleet, &m.id, &body) {
                    Ok(state) => out.push(format!("\"{}\" went from {} (silent) to {}: {state}.", o.title, o.to_name, m.name)),
                    Err(e) => out.push(format!("\"{}\": could not send to {}: {e}", o.title, m.name)),
                }
            }
            None => out.push(format!("\"{}\" was with {} (silent) and no other member fits; it is marked requeued.", o.title, o.to_name)),
        }
    }
    Ok(out.join("\n"))
}

/// One line per other member of the person's fleets for the IDE Board's member strip: its name, whether it is up, its figures and the Board
/// rows that are with it. Read only; nothing is sent. Empty when this computer is in no fleet.
pub fn member_chips(hub: &Hub) -> Vec<(String, bool)> {
    let st = hub.status();
    let rows = hub.rows_with_members();
    let mut out = vec![];
    for f in &st.fleets {
        for m in f.members.iter().filter(|m| !m.me) {
            let up = m.state == "up";
            let mut label = format!("{} · {}", m.name, m.state);
            if let Some(h) = &m.heartbeat {
                label.push_str(&format!(" · load {}% · memory {}% · {} task{}", h.cpu_load_pct, h.mem_used_pct, h.tasks_running, if h.tasks_running == 1 { "" } else { "s" }));
            }
            let mine: Vec<&str> = rows.iter().filter(|r| r.member == m.name).map(|r| r.row.as_str()).collect();
            if !mine.is_empty() {
                label.push_str(&format!(" · {}", mine.join(", ")));
            }
            out.push((label, up));
        }
    }
    out
}

/// What the screens and the chat need from the agent's services without naming agent types (the UI reaches the agent through the services).
impl crate::services::Services {
    /// The fleet door for a person: the hub of this data folder, the core's `Fleet` handle and the heartbeat source over the core API.
    pub fn fleet_api(self: &Arc<Self>, os: Arc<dyn iyakki_core_api::Os>, gate: Arc<dyn Fleet>, audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> Result<FleetApi, String> {
        let hub = Hub::open(self.dir())?;
        // the person's "Trusted dev computer" switch, read each time an offer of work arrives: only then may work be taken without asking
        let tdir = self.dir().to_path_buf();
        hub.set_dev_trusted(Arc::new(move || crate::devmode::handsoff::trusted_here(&crate::devmode::DevMode::open(&tdir))));
        // the real pieces of fleet work: facts, job runner over this computer's cluster, the local clock (F-FLEET-41)
        self.fleet_wire(&hub, os.clone());
        let os_for_seam = os.clone();
        let svc = self.clone();
        let models = move || {
            let s = svc.settings.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            s.get().providers.iter().filter(|p| p.enabled).flat_map(|p| p.models.iter().chain(p.default_model.iter()).cloned().collect::<Vec<_>>()).collect::<Vec<String>>()
        };
        let source: Arc<dyn HeartbeatSource> = Arc::new(crate::fleet::OsSource { os, data_dir: self.dir().to_path_buf(), tasks: Arc::new(|| 0), models: Arc::new(models) });
        let dir = self.dir().to_path_buf();
        let relay: RelaySource = Arc::new(move || relay_from_settings(&dir, Arc::new(iyakki_proxy::https::UreqUpstream::with_timeout(std::time::Duration::from_secs(10)))));
        crate::bgroute::wire(&hub, self.dir());
        let api = FleetApi::new(hub, gate, source, audit).with_dir(self.dir()).with_relay_source(relay).with_cluster(self.cluster_seam(os_for_seam));
        // F-FLEET-46: a cluster that comes up after the core started gets the fleet's job runner when its node first becomes Ready
        let for_ready = api.clone();
        self.k3sdev.set_ready_hook(Arc::new(move || {
            for_ready.cluster_appeared();
        }));
        Ok(api)
    }

    /// The core's start-up step for fleets: the channel resumes when this computer is in a fleet (which restores the saved work roles and
    /// starts their timers). `Ok(true)` when the channel listens afterwards.
    pub fn fleet_boot(self: &Arc<Self>, os: Arc<dyn iyakki_core_api::Os>, gate: Arc<dyn Fleet>, audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> Result<bool, String> {
        let api = self.fleet_api(os, gate, audit)?;
        api.resume();
        Ok(api.hub.listening().is_some())
    }

    /// The copies of the other members' notes that wait to be settled (the ids of the copy notes), over every fleet this computer shares the
    /// project Context with. Empty when no workspace is open or nothing waits.
    pub fn fleet_context_conflicts(self: &Arc<Self>) -> Vec<String> {
        let Ok(h) = Hub::open(self.dir()) else { return vec![] };
        let Some(a) = h.attached() else { return vec![] };
        h.status().fleets.iter().flat_map(|f| a.ctx.conflicts(&f.id)).map(|c| c.theirs).collect()
    }

    /// Settle one conflict for the person at the Context tab: `keep` is mine, theirs, both or merge. The person's own press on the note's
    /// buttons is the permission (the same call the chat tool makes after its card).
    pub fn fleet_context_settle(self: &Arc<Self>, copy_id: &str, keep: &str) -> Result<String, String> {
        let h = Hub::open(self.dir())?;
        let a = h.attached().ok_or("no project is open on this computer")?;
        let fleets: Vec<String> = h.status().fleets.iter().map(|f| f.id.clone()).collect();
        for f in fleets {
            if a.ctx.conflicts(&f).iter().any(|c| c.theirs == copy_id) {
                let r = a.ctx.resolve(&f, copy_id, keep)?;
                h.audit_line("fleet.context.settle", &format!("fleet={} how={keep}", crate::fleet::short_id(&f)));
                return Ok(r);
            }
        }
        Err("no such conflict".into())
    }

    /// The member strip of the IDE Board (see [`member_chips`]).
    pub fn fleet_member_chips(self: &Arc<Self>) -> Vec<(String, bool)> {
        match Hub::open(self.dir()) {
            Ok(h) => member_chips(&h),
            Err(_) => vec![],
        }
    }

    /// Put the fleet tools on top of `inner` (the chat chain).
    pub fn wrap_fleet_tools(self: &Arc<Self>, inner: Arc<dyn Tools>, os: Arc<dyn iyakki_core_api::Os>, gate: Arc<dyn Fleet>, audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> Arc<dyn Tools> {
        match self.fleet_api(os, gate, audit) {
            Ok(api) => {
                api.resume();
                Arc::new(FleetTools::new(inner, api))
            }
            Err(_) => inner,
        }
    }

    /// The IDE opened a workspace: work other members send runs as a task of its task manager, and its Context can be shared. The last
    /// workspace opened is the one that takes the work.
    pub fn fleet_attach_workspace(self: &Arc<Self>, os: Arc<dyn iyakki_core_api::Os>, gate: Arc<dyn Fleet>, audit: Arc<dyn Fn(&str, &str) + Send + Sync>, mgr: Arc<dyn iyakki_agent_api::TaskMgr>, root: &std::path::Path, test: &str) {
        let Ok(mgr) = mgr.agent_manager_any().downcast::<crate::tasks::Manager>() else { return };
        if let Ok(api) = self.fleet_api(os, gate, audit) {
            api.attach(mgr, root, test, self.dir());
            if let Some(a) = api.hub.attached() {
                let svc = self.clone();
                a.worker.set_models(Arc::new(move || {
                    let providers = svc.settings.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get().providers.clone();
                    crate::router_registry::build(&providers, &Default::default())
                }));
            }
            api.resume();
        }
    }

    /// The cameras of this computer as the router's eyes (F-ROUTER-03): each photo goes through the camera hub, whose broker asks as usual.
    pub fn router_camera_senses(&self, hub: Arc<crate::cameras::Hub>, who: crate::cameras::Who, mic: Option<Arc<dyn crate::router::Listener>>) -> Arc<dyn crate::router::Senses> {
        Arc::new(crate::router::CameraSenses { hub, who, mic })
    }

    /// The fleets as a place router steps may go (F-ROUTER-08, F-ROUTER-15): any fleet this computer is in. A step waits at most two minutes for
    /// the member's answer.
    pub fn router_fleet_runner(self: &Arc<Self>, os: Arc<dyn iyakki_core_api::Os>, gate: Arc<dyn Fleet>, audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> Option<Arc<dyn crate::router::FleetRunner>> {
        let api = self.fleet_api(os, gate.clone(), audit).ok()?;
        // every fleet of this computer: with one, that one; with several, the member that fits best across them (the person's zone and the
        // core's `fleet.assign` card still apply to each step)
        if api.hub.status().fleets.is_empty() {
            return None;
        }
        Some(Arc::new(crate::fleet_work::FleetDispatch::new(api.hub.clone(), gate, "", std::time::Duration::from_secs(120))))
    }

    /// The check the IDE gives the router for a project (F-ROUTER-12): steps whose check says `tests` run the project's test command; any
    /// other step is accepted on the executor's claim as before.
    pub fn router_project_verifier(self: &Arc<Self>, root: &std::path::Path) -> Arc<dyn crate::router::Verifier> {
        match crate::router::ProjectTestCheck::for_project(root) {
            Some(c) => Arc::new(crate::router::CheckedVerifier(vec![Arc::new(c)])),
            None => Arc::new(crate::router::AcceptClaim),
        }
    }

    /// What a setting word means in plain words (for a card).
    pub fn fleet_accept_label(&self, w: &str) -> String {
        Accept::parse(w).map(|a| a.label().to_string()).unwrap_or_else(|| w.to_string())
    }

    /// The line of the chat's system prompt about fleets.
    pub fn fleet_prompt_rule(&self) -> &'static str {
        PROMPT_RULE
    }

    /// Keep the press that approves a fleet tool for the thread that carries the call out (the same ticket the router uses).
    pub fn note_fleet_press(&self, tool: &str) {
        if is_fleet_tool(tool) {
            crate::routertools::note_press();
        }
    }
}

/// A fingerprint, for the screens that show a member.
pub fn fp(id: &str) -> String {
    fingerprint(id)
}

impl crate::services::Services {
    /// Run `f` with the fleet door of this person. The screens use this so they do not have to name the agent's types.
    pub fn with_fleet<R>(self: &Arc<Self>, os: Arc<dyn iyakki_core_api::Os>, gate: Arc<dyn Fleet>, audit: Arc<dyn Fn(&str, &str) + Send + Sync>, f: impl FnOnce(&FleetApi) -> R) -> Result<R, String> {
        self.fleet_api(os, gate, audit).map(|api| f(&api))
    }
}

impl FleetApi {
    /// What a screen shows: the same as [`FleetApi::status`] but without asking the network (the channel's own thread keeps requests current).
    pub fn view(&self) -> Result<Status, String> {
        self.gate.read("fleet members and numbers")?;
        let mut st = self.hub.status();
        // the work part of the page (F-FLEET-18, 40): the names are the fleets' members
        let names: std::collections::BTreeMap<String, String> = st.fleets.iter().flat_map(|f| f.members.iter()).map(|m| (m.id.get(..40).unwrap_or(&m.id).to_string(), m.name.clone())).collect();
        st.work = self.hub.work_panel(&|id| names.get(id).cloned().unwrap_or_else(|| id.chars().take(8).collect()));
        Ok(st)
    }
}

// ------------------------------------------------------------------------------------------------ work: hand-back, integration, context

impl FleetApi {
    /// Make the IDE workspace `root` (its task manager `mgr`) the place work from other members runs and the workspace whose Context is shared.
    pub fn attach(&self, mgr: Arc<crate::tasks::Manager>, root: &std::path::Path, test: &str, data_dir: &std::path::Path) {
        crate::fleet_work::attach(&self.hub, mgr, root, test, &data_dir.join("fleet").join("context"));
    }

    pub(crate) fn attached(&self) -> Result<Arc<crate::fleet_work::Attached>, String> {
        self.hub.attached().ok_or_else(|| "no IDE workspace is open on this computer: open the project in the IDE first".to_string())
    }

    /// Break a piece of work into features and a task plan and hand the tasks to hosts (F-FLEET-51). `work` says what the whole is; `features`
    /// are the pieces (`title`, `goal`, `files`, `depends_on` as numbers from 1, optional `rows`, `model_class`, `to`). The plan is checked whole
    /// with the same rules as a local plan (a circle, an unknown step, a missing goal or scope is refused and nothing is sent); each feature is
    /// opened in this computer's feature ledger, and each task goes to the host whose heartbeat fits, spreading the tasks over the hosts that fit
    /// before giving one host two. Every task asks the person with a card that names the host.
    pub fn plan_work(&self, a: &Value) -> Result<String, String> {
        let work = text(a, "work").trim();
        if work.is_empty() {
            return Err("say what the work is in `work`".into());
        }
        let feats = a.get("features").and_then(Value::as_array).filter(|v| !v.is_empty()).ok_or("give the pieces of the work in `features`")?;
        if feats.len() > 12 {
            return Err("a plan has at most 12 features".into());
        }
        let mut steps = Vec::new();
        for (i, f) in feats.iter().enumerate() {
            if text(f, "title").trim().is_empty() || text(f, "goal").trim().is_empty() {
                return Err(format!("feature {} needs a title and a goal", i + 1));
            }
            let dep = |k: &str| f.get(k).and_then(Value::as_array).map(|v| v.iter().filter_map(Value::as_u64).map(|n| (n as usize).wrapping_sub(1)).collect::<Vec<usize>>()).unwrap_or_default();
            steps.push(crate::tasks::PlanStep { title: text(f, "title").into(), goal: text(f, "goal").into(), files: f.get("files").and_then(Value::as_array).map(|v| v.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default(), depends_on: dep("depends_on"), ..Default::default() });
        }
        let split = crate::tasks::split_plan(&steps)?;
        let at = self.attached()?;
        let fid = self.hub.fleet_id(text(a, "fleet"))?;
        let base_commit = crate::tasks::git_ok(&at.root, &["rev-parse", "HEAD"]).map(|s| s.trim().to_string()).unwrap_or_default();
        let base_branch = crate::tasks::git_ok(&at.root, &["rev-parse", "--abbrev-ref", "HEAD"]).map(|s| s.trim().to_string()).unwrap_or_default();
        let store = at.worker.manager().ledger_store();
        let now = crate::clock::now_unix().max(0) as u64;
        // first the whole plan: which host each feature goes to (the host that fits and has no task of this plan yet; when every fitting host has
        // one, the least loaded of them again) and its acceptance check, shown on ONE card before anything is sent or opened
        let mut used: Vec<String> = vec![];
        let mut hosts: Vec<String> = vec![String::new(); steps.len()];
        let all = self.hub.role_entries(&fid);
        let mut card = vec![format!("approve the plan \"{work}\": {} features in {} wave(s), nothing is sent before you answer (each task asks again).", steps.len(), split.waves.len())];
        for &i in split.waves.iter().flatten() {
            let f = &feats[i];
            let model_class = text(f, "model_class");
            let (to, assignee, kind) = (text(f, "to"), text(f, "assignee"), text(f, "kind"));
            if !to.is_empty() && !assignee.is_empty() {
                return Err(format!("feature {} has both `to` and `assignee`: give one", i + 1));
            }
            if !kind.is_empty() && !crate::fleet_roles::KINDS.contains(&kind) {
                return Err(format!("feature {}: the kind \"{kind}\" is not one of {}", i + 1, crate::fleet_roles::KINDS.join(", ")));
            }
            let want = |not: Vec<String>| crate::fleet_work::Want { vision: model_class == "vision", audio: model_class == "audio", not };
            let st = self.hub.status();
            let spare = |keep: &[String]| -> Vec<String> { all.iter().filter(|e| !keep.contains(&e.id)).map(|e| e.id.clone()).collect() };
            let plain = |used: &[String]| crate::fleet_work::pick_member(&st, &fid, &want(used.to_vec())).or_else(|| crate::fleet_work::pick_member(&st, &fid, &want(vec![]))).map(|m| m.id);
            let who: String = if !assignee.is_empty() {
                // a name or a role (D-ROLES-3): the capability and free-slot rules still apply, among the members the name or role picks out
                let cands = crate::fleet_roles::resolve(&all, assignee)?;
                let named = cands.iter().filter(|c| !c.me).map(|c| c.id.clone()).collect::<Vec<_>>();
                if named.is_empty() {
                    return Err(format!("\"{assignee}\" is this computer: it plans and cannot be given its own tasks; name a host. Members: {}", crate::fleet_roles::who_exists(&all)));
                }
                let not = spare(&named);
                let mut with_used = not.clone();
                with_used.extend(used.iter().cloned());
                crate::fleet_work::pick_member(&st, &fid, &want(with_used)).or_else(|| crate::fleet_work::pick_member(&st, &fid, &want(not))).map(|m| m.id).ok_or_else(|| format!("\"{assignee}\" does not fit the feature \"{}\" right now (not answering, no free slot or no model for it)", steps[i].title))?
            } else if !to.is_empty() {
                to.to_string()
            } else if !kind.is_empty() {
                // a member whose role takes this kind of task first; none that fits: any host that fits, as without roles
                let takers: Vec<String> = all.iter().filter(|e| !e.me && e.profile.as_ref().is_some_and(|p| p.takes(kind))).map(|e| e.id.clone()).collect();
                let by_role = if takers.is_empty() { None } else { let mut w = spare(&takers); w.extend(used.iter().cloned()); crate::fleet_work::pick_member(&st, &fid, &want(w)).or_else(|| crate::fleet_work::pick_member(&st, &fid, &want(spare(&takers)))).map(|m| m.id) };
                by_role.or_else(|| plain(&used)).ok_or_else(|| format!("no host fits the feature \"{}\" right now", steps[i].title))?
            } else {
                plain(&used).ok_or_else(|| format!("no host fits the feature \"{}\" right now", steps[i].title))?
            };
            let name = self.label_of(&all, &who);
            card.push(format!("{}. {} goes to {name}; done when: {}.", i + 1, steps[i].title, acceptance_of(f)));
            used.push(who.clone());
            hosts[i] = who;
        }
        ask(|| self.gate.assign(&card.join(" ")))?;
        let mut ids: Vec<String> = vec![String::new(); steps.len()];
        let mut lines = vec![];
        self.hub.audit_line("fleet.plan", &format!("features={} waves={}", steps.len(), split.waves.len()));
        for &i in split.waves.iter().flatten() {
            let f = &feats[i];
            let id = hex(&random::<16>()?);
            let feature = format!("plan-{}", &id[..8]);
            let model_class = text(f, "model_class");
            let who = hosts[i].clone();
            let acceptance = acceptance_of(f);
            if let Some(s) = &store {
                let _ = iyakki_shared::featureledger_auto::record_planned(&**s, &feature, &steps[i].title, &format!("{work}: {}", steps[i].goal), &steps[i].goal, &[("work", work), ("task", &id), ("acceptance", &acceptance)], "person", now);
            }
            let after: Vec<Value> = steps[i].depends_on.iter().filter_map(|d| ids.get(*d)).filter(|x| !x.is_empty()).map(|x| json!(x)).collect();
            let hint = self.hub.roles().get(&fid, &who).map(|p| p.hints()).filter(|h| !h.is_empty()).map(|h| format!("\nYour part in this plan (a label, not a permission; every action still asks the person): {h}")).unwrap_or_default();
            let goal = format!("{}\nAcceptance check: {acceptance}{hint}", steps[i].goal);
            let mut args = json!({"id": id, "fleet": fid, "to": who, "title": steps[i].title, "goal": goal, "rows": f.get("rows").cloned().unwrap_or(json!([])), "model_class": model_class, "base_commit": base_commit, "base_branch": base_branch, "after": after});
            if let Some(b) = f.get("budget_tokens") {
                args["budget_tokens"] = b.clone();
            }
            let out = self.assign(&args)?;
            ids[i] = id;
            if let Some(s) = &store {
                let _ = iyakki_shared::featureledger_auto::add_note(&**s, &feature, &format!("handed to a host: {out}"), "person", now);
            }
            lines.push(format!("{}. {}: {out}", i + 1, steps[i].title));
        }
        lines.sort();
        Ok(format!("Plan \"{work}\": {} features in {} wave(s).\n{}", steps.len(), split.waves.len(), lines.join("\n")))
    }

    /// `Karthik (code reviewer) [ab12-cd34]` for a member id (or a name given as `to`), the way every card and log names a member (D-ROLES-3).
    fn label_of(&self, all: &[crate::fleet_roles::Entry], who: &str) -> String {
        match all.iter().find(|e| e.id == who || e.joined_name.eq_ignore_ascii_case(who)) {
            Some(e) => crate::fleet_roles::label(all, e),
            None => who.to_string(),
        }
    }

    /// The label of the member that handed work back.
    fn label_of_returned(&self, r: &crate::fleet_hub::Returned) -> String {
        let all = self.hub.role_entries(&r.fleet);
        match all.iter().find(|e| e.id == r.from) {
            Some(e) => crate::fleet_roles::label(&all, e),
            None => r.from_name.clone(),
        }
    }

    /// Name a member and give it roles (F-FLEET-58): labels for the plan and the cards, never an identity and never a grant. Only the fleet's
    /// administrator names other members; a member may name its own computer. Asks the person on this computer. Fields left out stay as they
    /// were; `clear` removes the profile.
    pub fn member_set(&self, a: &Value) -> Result<String, String> {
        let fid = self.hub.fleet_id(text(a, "fleet"))?;
        let st = self.hub.status();
        let fleet = st.fleets.iter().find(|f| f.id == fid).ok_or("no such fleet")?;
        let all = self.hub.role_entries(&fid);
        let who = text(a, "member").trim();
        let target = if who.is_empty() {
            return Err("say which member in `member`".into());
        } else if who.eq_ignore_ascii_case("me") || who.eq_ignore_ascii_case("this computer") {
            all.iter().find(|e| e.me).cloned()
        } else if let Some(e) = all.iter().find(|e| e.id == who) {
            Some(e.clone())
        } else if who.replace('-', "").len() >= 4 && all.iter().filter(|e| e.fingerprint.replace('-', "").starts_with(&who.replace('-', "").to_lowercase())).count() == 1 {
            all.iter().find(|e| e.fingerprint.replace('-', "").starts_with(&who.replace('-', "").to_lowercase())).cloned()
        } else {
            let hits = crate::fleet_roles::resolve(&all, who)?;
            if hits.len() != 1 {
                return Err(format!("\"{who}\" is a role of {} members: say one member by name or by the first letters of its fingerprint", hits.len()));
            }
            hits.into_iter().next()
        }
        .ok_or_else(|| format!("no member matches \"{who}\". Members: {}", crate::fleet_roles::who_exists(&all)))?;
        if !fleet.i_am_admin && !target.me {
            return Err("only the administrator of the fleet may name another member; a member may name its own computer".into());
        }
        let has = |k: &str| a.get(k).is_some_and(|v| !v.is_null());
        let current = target.profile.clone().unwrap_or_default();
        let next = if a.get("clear").and_then(Value::as_bool).unwrap_or(false) {
            None
        } else if !(has("name") || has("roles") || has("note")) {
            return Err("give a name, roles, a note or clear".into());
        } else {
            let roles: Vec<String> = match a.get("roles") {
                Some(Value::Array(l)) => l.iter().filter_map(Value::as_str).map(str::to_string).collect(),
                Some(Value::String(one)) => vec![one.clone()],
                _ => current.roles.clone(),
            };
            let name = if has("name") { text(a, "name").to_string() } else { current.name.clone() };
            let note = if has("note") { text(a, "note").to_string() } else { current.note.clone() };
            Some(crate::fleet_roles::Profile::checked(&name, &roles, &note)?)
        };
        let me_label = crate::fleet_roles::label(&all, &target);
        let card = match &next {
            Some(p) => format!("set the name and roles of {me_label} to name \"{}\", roles {}: labels only, they give no permission and the key stays its identity", if p.name.is_empty() { target.joined_name.as_str() } else { p.name.as_str() }, if p.roles.is_empty() { "none".to_string() } else { p.roles.join(", ") }),
            None => format!("remove the name and roles kept for {me_label}"),
        };
        self.manage(&card)?;
        match &next {
            Some(p) => self.hub.roles().set(&fid, &target.id, p.clone())?,
            None => self.hub.roles().clear(&fid, &target.id)?,
        }
        self.hub.audit_line("fleet.member_set", &format!("fleet={} member={}", crate::fleet::short_id(&fid), target.fingerprint));
        let all = self.hub.role_entries(&fid);
        let e = all.iter().find(|e| e.id == target.id).map(|e| crate::fleet_roles::label(&all, e)).unwrap_or_default();
        Ok(format!("Now {e}."))
    }

    /// Review what the hosts handed back (F-FLEET-53): for each result that has no review yet, one card with the host, the start and end, the
    /// steps, the decisions, the files and the tests it saw; the person's answer is kept, written to the access log and recorded on the feature in
    /// this computer's ledger. `task` (the first characters of a task id) picks one result. A result the person refuses is never merged.
    pub fn review(&self, fleet: &str, task: &str) -> Result<String, String> {
        let fid = self.hub.fleet_id(fleet)?;
        let todo: Vec<_> = self.hub.returned(&fid).into_iter().filter(|r| r.status == "done" && (task.is_empty() || r.id.starts_with(task)) && self.hub.review_of(&r.id).is_none()).collect();
        if todo.is_empty() {
            return Err("nothing handed back is waiting for a review".into());
        }
        Ok(todo.iter().map(|r| self.review_one(r)).collect::<Vec<_>>().join("\n"))
    }

    /// The work log of each handed-back task (F-FLEET-52): start, end, steps and decisions as the host's own ledger holds them; `task` (the first
    /// characters of a task id) picks one. A read: nothing is asked and nothing changes.
    pub fn work_log_text(&self, fleet: &str, task: &str) -> Result<String, String> {
        self.gate.read("fleet work log")?;
        let fid = self.hub.fleet_id(fleet)?;
        let rows: Vec<_> = self.hub.returned(&fid).into_iter().filter(|r| task.is_empty() || r.id.starts_with(task)).collect();
        if rows.is_empty() {
            return Err("no handed-back task matches: nothing has come back yet".into());
        }
        Ok(rows.iter().map(|r| format!("\"{}\" from {} ({}, {}): {}", r.title, self.label_of_returned(r), r.status, &r.id[..8], r.log.as_ref().map(|l| l.words()).unwrap_or_else(|| "the host sent no work log.".into()))).collect::<Vec<_>>().join("\n"))
    }

    /// Send a result the person refused back to the host that did it, with the reason (F-FLEET-53). The send asks like any task; when the person
    /// says no there, or the host cannot be reached, the work stays out and the answer says so.
    fn send_back(&self, r: &crate::fleet_hub::Returned, why: &str) -> String {
        let why: String = why.chars().filter(|c| !c.is_control()).take(300).collect();
        let goal = format!("The master refused your work on \"{}\": {why}\nChange it and hand it back. Your earlier result is on the branch {}.", r.title, r.branch);
        let args = json!({"fleet": r.fleet, "to": r.from, "title": format!("Again: {}", r.title), "goal": goal, "base_commit": r.base, "base_branch": r.branch});
        match self.assign(&args) {
            Ok(_) => format!("sent back to {} with the reason", r.from_name),
            Err(e) => format!("not sent back ({e})"),
        }
    }

    /// The text of the review card. What the work changes is counted on this computer from the bundle (R-4); the worker's own summary and test
    /// line are shown only as what the worker says, and its own file list is not shown at all.
    pub(crate) fn review_card(&self, r: &crate::fleet_hub::Returned) -> String {
        let log = r.log.as_ref().map(|l| l.words()).unwrap_or_else(|| format!("{} sent no work log.", r.from_name));
        let changes = match (self.attached(), self.hub.bundle_path(&r.id)) {
            (Ok(a), Ok(file)) if r.bundle => crate::fleet_integrate::own_diff(&a.root, &file, r).unwrap_or_else(|e| format!("this computer could not work out what it changes ({e}); do not approve it on the worker's word")),
            _ if !r.bundle => "no bundle came with it, so there is nothing to merge".to_string(),
            _ => "this computer could not open the bundle (no workspace is open); do not approve it on the worker's word".to_string(),
        };
        let all = self.hub.role_entries(&r.fleet);
        let tagger = all.iter().filter(|e| !e.me && e.profile.as_ref().is_some_and(|p| p.takes("integrate") && p.roles.iter().any(|x| x == "merge and release tagger"))).map(|e| crate::fleet_roles::label(&all, e)).collect::<Vec<_>>();
        let proposes = if tagger.is_empty() { String::new() } else { format!(" {} proposes the merge; you still decide it.", tagger.join(" and ")) };
        format!("review the work \"{}\" from {}: What it changes: {changes}. The worker says: {} Its test line (not checked here): {}. {log}{proposes} Approve to let it be merged, refuse to keep it out.", r.title, self.label_of_returned(r), r.summary, r.tests)
    }

    fn review_one(&self, r: &crate::fleet_hub::Returned) -> String {
        let card = self.review_card(r);
        let verdict = ask(|| self.gate.receive(&card));
        let (ok, why) = match &verdict {
            Ok(()) => (true, String::new()),
            Err(e) => (false, e.clone()),
        };
        let _ = self.hub.review_set(&r.id, ok, &why);
        // the master's own ledger keeps who did what and what the person decided
        if let Some(store) = self.hub.attached().and_then(|a| a.worker.manager().ledger_store()) {
            let (feature, now) = (format!("plan-{}", &r.id[..8]), crate::clock::now_unix().max(0) as u64);
            let _ = iyakki_shared::featureledger_auto::record_planned(&*store, &feature, &r.title, &r.summary, "", &[("task", &r.id)], "person", now);
            if let Some(l) = &r.log {
                let _ = iyakki_shared::featureledger_auto::add_note(&*store, &feature, &l.words(), &format!("host:{}", l.host), now);
            }
            let d = iyakki_shared::featureledger_auto::DecisionInput { what: format!("{} the work of {} on \"{}\"", if ok { "accepted" } else { "refused" }, r.from_name, r.title), why: if ok { r.summary.clone() } else { why.clone() }, alternatives: vec![], links: vec![format!("commit:{}", r.head)] };
            let _ = iyakki_shared::featureledger_auto::decide(&*store, &feature, &d, "person", now);
        }
        if ok {
            format!("\"{}\" from {}: approved", r.title, self.label_of_returned(r))
        } else {
            format!("\"{}\" from {}: refused ({why}); {}", r.title, self.label_of_returned(r), self.send_back(r, &why))
        }
    }

    /// Apply what the workers handed back to an integration branch in dependency order and run the workspace's tests. Asks the core.
    pub fn integrate(&self, fleet: &str, send_followups: bool) -> Result<String, String> {
        let a = self.attached()?;
        let fid = self.hub.fleet_id(fleet)?;
        let back: Vec<crate::fleet_hub::Returned> = self.hub.returned(&fid).into_iter().filter(|r| r.bundle && r.status == "done").collect();
        if back.is_empty() {
            return Err("nothing has been handed back with a bundle yet".into());
        }
        // F-FLEET-53: nothing is merged that the person has not approved; a result with no review yet gets its card now, a refused one stays out
        let mut refused = vec![];
        let mut items: Vec<(crate::fleet_hub::Returned, std::path::PathBuf)> = vec![];
        for r in back {
            if self.hub.review_of(&r.id).is_none() {
                self.review_one(&r);
            }
            if self.hub.review_of(&r.id).is_some_and(|v| v.approved) {
                if let Ok(p) = self.hub.bundle_path(&r.id) {
                    items.push((r, p));
                }
            } else {
                refused.push(format!("{} from {}", r.title, r.from_name));
            }
        }
        if items.is_empty() {
            return Err(format!("nothing approved in review is left to merge (refused: {})", refused.join(", ")));
        }
        ask(|| self.gate.receive(&format!("apply {} returned task(s) to an integration branch of the open workspace and run its tests", items.len())))?;
        let test = a.test.as_ref().map(|(p, args)| (p.as_str(), args.as_slice()));
        let r = crate::fleet_integrate::integrate(&a.root, &crate::fleet::short_id(&fid).replace('-', ""), &items, test)?;
        self.hub.audit_line("fleet.integrate", &format!("fleet={} applied={} followups={}", crate::fleet::short_id(&fid), r.applied.len(), r.followups.len()));
        let mut out = vec![format!("Integration branch {}: {} applied ({}), {} skipped, {} to do again. Head {}. {}", r.branch, r.applied.len(), r.applied.iter().map(|i| &i[..8]).collect::<Vec<_>>().join(", "), r.skipped.len(), r.followups.len(), r.head.get(..10).unwrap_or(""), r.tests.lines().next().unwrap_or(""))];
        for f in &r.followups {
            out.push(format!("Not applied: task {}: {}. New task: \"{}\" ({}).", &f.task[..8], f.reason, f.next.title, &f.next.id[..8]));
        }
        if send_followups {
            let st = self.hub.status();
            for f in &r.followups {
                let who = crate::fleet_work::pick_member(&st, &fid, &crate::fleet_work::Want::default());
                match who {
                    Some(m) => match ask(|| self.gate.assign(&format!("send the follow-up \"{}\" to {} (with the commits of {} it starts from)", f.next.title, m.name, f.next.base_branch))).and_then(|_| self.ship_base(&a.root, &fid, &m.id, &f.next)).and_then(|_| self.hub.assign(&fid, &m.id, &f.next)) {
                        Ok(state) => out.push(format!("Sent the follow-up {} to {}: {state}.", &f.next.id[..8], m.name)),
                        Err(e) => out.push(format!("Could not send the follow-up {}: {e}", &f.next.id[..8])),
                    },
                    None => out.push(format!("No member fits the follow-up {} right now.", &f.next.id[..8])),
                }
            }
        }
        if !refused.is_empty() {
            out.push(format!("Refused in review and left out: {}.", refused.join(", ")));
        }
        out.push("Nothing is in your own branch yet: finalize puts the integration branch in it, after you say so.".into());
        Ok(out.join("\n"))
    }

    /// Send a worker the commits a follow-up starts from: a bundle of the integration branch (asked once with the follow-up's card).
    fn ship_base(&self, root: &std::path::Path, fleet: &str, to: &str, next: &crate::fleet_hub::AssignBody) -> Result<(), String> {
        if next.base_commit.is_empty() || next.base_branch.is_empty() {
            return Ok(());
        }
        let file = root.join(".iyakki").join(format!("fleet-base-{}.bundle", &next.base_commit[..12.min(next.base_commit.len())]));
        std::fs::create_dir_all(file.parent().unwrap_or(root)).map_err(|e| e.to_string())?;
        let f = file.to_string_lossy().into_owned();
        let (ok, _, err) = crate::tasks::git_run(root, &["bundle", "create", &f, &format!("refs/heads/{}", next.base_branch)]);
        if !ok {
            return Err(format!("could not make the bundle of {}: {}", next.base_branch, err.trim()));
        }
        let r = self.hub.send_base(fleet, to, &next.base_commit, &file);
        let _ = std::fs::remove_file(&file);
        r
    }

    /// Answer the question a member's task asked: `task` is the task's id (or its first characters, from `fleet_status`). Asks the core.
    pub fn answer_task(&self, task: &str, text: &str) -> Result<String, String> {
        if text.trim().is_empty() {
            return Err("give the answer in `text`".into());
        }
        let st = self.hub.status();
        let o = st.outbox.iter().find(|o| !task.is_empty() && o.id.starts_with(task)).ok_or("no task out with a member starts with that")?.clone();
        ask(|| self.gate.assign(&format!("answer the question of the task \"{}\" for {}", o.title, o.to_name)))?;
        self.hub.send_answer(&o.fleet, &o.to, &o.id, text)?;
        Ok(format!("Sent your answer to {}; it goes to the task as guidance.", o.to_name))
    }

    /// Put the integration branch into the person's own branch. Asks the core.
    pub fn finalize(&self, fleet: &str) -> Result<String, String> {
        let a = self.attached()?;
        let fid = self.hub.fleet_id(fleet)?;
        ask(|| self.gate.receive("merge the integration branch into the open workspace's branch"))?;
        let r = crate::fleet_integrate::finalize(&a.root, &crate::fleet::short_id(&fid).replace('-', ""))?;
        self.hub.audit_line("fleet.finalize", &format!("fleet={}", crate::fleet::short_id(&fid)));
        Ok(r)
    }

    /// Send the tasks of silent members to other members that fit. Asks the core once for the batch.
    pub fn requeue_lost(&self) -> Result<String, String> {
        requeue_with(&self.hub, self.gate.as_ref(), true)
    }

    /// The person allows (or stops) the automatic requeue: after each heartbeat round the tasks of a silent member go to a member that fits,
    /// without a card each time (the person's yes here is the standing permission; every move is written to the access log). Asks the core.
    pub fn set_auto_requeue(&self, on: bool) -> Result<String, String> {
        ask(|| self.gate.assign(&format!("{} sending the tasks of a silent member to other members by itself", if on { "start" } else { "stop" })))?;
        self.hub.set_auto_requeue(on);
        Ok(if on { "Automatic requeue is on: the tasks of a silent member go to another member that fits.".into() } else { "Automatic requeue is off.".into() })
    }

    /// `on`/`off`: whether this computer shares the project Context of a fleet (the person's setting; asks the core).
    pub fn context_share(&self, fleet: &str, on: bool) -> Result<String, String> {
        self.attached()?;
        ask(|| self.gate.receive(&format!("{} the project Context shared with the fleet", if on { "start taking part in" } else { "stop taking part in" })))?;
        let fid = self.hub.set_context_sync(fleet, on)?;
        Ok(format!("The project Context is {} for the fleet {}.", if on { "shared" } else { "no longer shared" }, crate::fleet::short_id(&fid)))
    }

    /// Send the notes that changed since the last send to every other member. Asks the core.
    pub fn context_push(&self, fleet: &str) -> Result<String, String> {
        let a = self.attached()?;
        let fid = self.hub.fleet_id(fleet)?;
        if !self.hub.context_sync_on(&fid) {
            return Err("this computer does not share the project Context with that fleet yet (context_on)".into());
        }
        let (msg, pairs) = a.ctx.outgoing(&fid);
        if pairs.is_empty() {
            return Ok("Nothing changed in the project Context since it was last sent.".into());
        }
        ask(|| self.gate.assign(&format!("send {} changed note(s) of the project Context to the other members", pairs.len())))?;
        let results = self.hub.broadcast(&fid, "context", &msg)?;
        let ok = results.iter().all(|r| r.1.is_ok());
        let lines: Vec<String> = results.iter().map(|(n, r)| format!("{n}: {}", r.as_ref().map(|_| "taken".to_string()).unwrap_or_else(|e| e.clone()))).collect();
        if ok {
            a.ctx.sent(&fid, &pairs)?;
        }
        Ok(format!("Sent {} note(s). {}{}", pairs.len(), lines.join("; "), if ok { "" } else { " (not marked as sent: some member did not take it, it is sent again next time)" }))
    }

    pub fn context_resolve(&self, fleet: &str, note: &str, keep: &str) -> Result<String, String> {
        let a = self.attached()?;
        let fid = self.hub.fleet_id(fleet)?;
        ask(|| self.gate.receive("settle a conflict in the shared project Context"))?;
        a.ctx.resolve(&fid, note, keep)
    }
}

impl FleetTools {
    fn work(&self, a: &Value) -> Result<String, String> {
        let fleet = text(a, "fleet");
        match text(a, "action") {
            "integrate" => self.api.integrate(fleet, a.get("send_followups").and_then(Value::as_bool).unwrap_or(false)),
            "finalize" => self.api.finalize(fleet),
            "plan" => self.api.plan_work(a),
            "review" => self.api.review(fleet, text(a, "task")),
            "requeue" => self.api.requeue_lost(),
            "answer" => self.api.answer_task(text(a, "task"), text(a, "text")),
            "auto_requeue_on" => self.api.set_auto_requeue(true),
            "auto_requeue_off" => self.api.set_auto_requeue(false),
            "context_on" => self.api.context_share(fleet, true),
            "context_off" => self.api.context_share(fleet, false),
            "context_push" => self.api.context_push(fleet),
            "context_resolve" => self.api.context_resolve(fleet, text(a, "note"), text(a, "keep")),
            _ => Err("action is one of plan, review, integrate, finalize, requeue, answer, auto_requeue_on, auto_requeue_off, context_on, context_off, context_push, context_resolve".into()),
        }
    }
}
