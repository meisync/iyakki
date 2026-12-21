//! The port of the BOARD app (a project's features file as a board: the rows by status, one row in full, a row moved to another status, one step back):
//! what the app `iyakki-app-board` may ask of the core. The app never opens the features file and never writes it (the core rule): it is handed a
//! [`BoardPort`], and the port is the shell's (the person's first workspace, the file written atomically with a backup, so one step of undo) or an
//! in-memory one ([`MemBoard`]) in tests and in the browser preview. The port may refuse with a sentence (a workspace opened read-only, no file yet).
//!
//! This is the first slice (F-SDK-966): read, filter and move. Adding, deleting and editing rows, the comment and blocker dialogs, the phases and graph
//! views, the review cards, the test and coverage results and the agents' strip are planned rows. The plain data are written here (not the engine's
//! model): the app and its fake need nothing but this file.

use std::cell::RefCell;
use std::rc::Rc;

pub use crate::boardplus::{AgentCmd, AgentDetail, AgentInfo, HostAct, SharedFile, Member, NewRow, RowEdit, TestReport, TestSummary};
use crate::boardplus::{check_depends, Graph};

/// The statuses the repository's matrix uses, in lane order.
pub const LANES: [&str; 5] = ["planned", "partial", "done", "blocked", "deprecated"];

/// The sentence a move to partial or blocked is refused with when the row says nothing about why.
pub const NEEDS_COMMENT: &str = "A comment is required: say what is left to do, or what blocks it.";

/// One row of the features file.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub phase: String,
    pub status: String,
    pub priority: String,
    /// 0..=100 when the table has a percentage.
    pub progress: Option<u32>,
    pub notes: String,
    /// What blocks the row (empty: nothing is written).
    pub blockers: String,
    pub tests: Vec<String>,
    pub criteria: Vec<String>,
    pub started: String,
    pub finished: String,
    /// The Depends cell as written (row ids, maybe words).
    pub depends: String,
    /// The source files (or globs) the row names.
    pub files: Vec<String>,
    /// The agent that works on the row now (empty: nobody).
    pub agent: String,
}

impl Row {
    /// F-SDK-5950: the row as the task a coding agent gets: its id and title, the notes, then its tests, files and acceptance lines (what the agent has to
    /// make true, and where). The same words go to every agent. A line the row does not have is left out.
    pub fn task_text(&self) -> String {
        let mut t = format!("Row {}: {}", self.id, self.title);
        if !self.notes.trim().is_empty() {
            t.push_str(&format!("\n\n{}", self.notes.trim()));
        }
        t.push('\n');
        let mut list = |label: &str, items: &[String]| {
            if !items.is_empty() {
                t.push_str(&format!("\n{label}: {}", items.join(", ")));
            }
        };
        list("Tests", &self.tests);
        list("Files", &self.files);
        list("Acceptance", &self.criteria);
        t.trim_end().to_string()
    }

    /// A row with the five cells every table has.
    pub fn new(id: &str, title: &str, phase: &str, status: &str, priority: &str) -> Row {
        Row { id: id.into(), title: title.into(), phase: phase.into(), status: status.into(), priority: priority.into(), ..Row::default() }
    }

    /// Moving to `status` needs a comment first: partial and blocked rows say why, and this one says nothing yet.
    pub fn needs_comment(&self, status: &str) -> bool {
        matches!(status, "partial" | "blocked") && self.status != status && self.notes.trim().is_empty() && self.blockers.trim().is_empty()
    }
}

/// What the port read: the file's rows and what the app needs to show them.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Snapshot {
    /// The file's name (`FEATURES.md`).
    pub name: String,
    pub rows: Vec<Row>,
    /// The statuses of the file in lane order (the matrix's five, then any other found).
    pub lanes: Vec<String>,
    /// "12 rows · 40% done" or the file's own summary line.
    pub totals: String,
    /// The workspace is open read-only: moves are refused.
    pub read_only: bool,
    /// One step back is possible.
    pub can_undo: bool,
    /// The board sits inside the AI IDE, which takes hand-offs (open a file, ask the assistant, full screen, close).
    pub hosted: bool,
}

/// What the BOARD app asks of the core. Calls may refuse with a sentence for the person.
pub trait BoardPort {
    /// Read the file again.
    fn read(&mut self) -> Result<Snapshot, String>;
    /// Move a row to another status, with the comment that says why (empty for none). Returns the sentence to show.
    fn move_row(&mut self, id: &str, status: &str, comment: &str) -> Result<String, String>;
    /// Go back one step: the last move, or the version before the last save.
    fn undo(&mut self) -> Result<String, String>;

    // ---- the second layer (F-SDK-1220 to F-SDK-1223): every method refuses by default, so an older port keeps working.
    /// A number that changes whenever the file changes (what an edit form was opened on): the app asks it again before it writes, and shows the
    /// conflict dialog when it moved. A port that cannot tell answers 0 always.
    fn version(&mut self) -> Result<u64, String> {
        Ok(0)
    }
    /// Add a row (status planned). Returns the sentence to show, with the new id.
    fn add(&mut self, _new: &NewRow) -> Result<String, String> {
        Err(NO_EDIT.into())
    }
    /// Remove a row.
    fn delete(&mut self, _id: &str) -> Result<String, String> {
        Err(NO_EDIT.into())
    }
    /// Change fields of a row.
    fn edit(&mut self, _id: &str, _edit: &RowEdit) -> Result<String, String> {
        Err(NO_EDIT.into())
    }
    /// The person's OK on a row in review: it is done and counts as verified. The default is a plain move.
    fn mark_reviewed(&mut self, id: &str) -> Result<String, String> {
        self.move_row(id, "done", "")
    }
    /// The last test and coverage results, mapped onto the rows.
    fn test_report(&mut self) -> Result<TestReport, String> {
        Err(NO_TESTS.into())
    }
    /// Run the project's tests (or its coverage command). Returns what to tell the person.
    fn run_tests(&mut self, _coverage: bool) -> Result<String, String> {
        Err(NO_TESTS.into())
    }
    /// Ask the core to run the project's tests (or coverage) and get the card the person must answer: the EXACT line the core will start and a one-time token
    /// (F-SDK-6201: the yes is two calls). `Ok(None)` means this port has no card and `run_tests` is its only way (the older ports). Nothing starts here.
    fn plan_run(&mut self, _coverage: bool) -> Result<Option<RunPlan>, String> {
        Ok(None)
    }
    /// The person said yes to the card: start it with the token and the line the card showed. Returns what to tell the person.
    fn run_planned(&mut self, _coverage: bool, _plan: &RunPlan) -> Result<String, String> {
        Err(NO_TESTS.into())
    }
    /// The person said no to the card: nothing starts and the core is told.
    fn deny_run(&mut self, _coverage: bool, _plan: &RunPlan) -> Result<String, String> {
        Ok("Nothing was run.".into())
    }
    /// The agents working on rows of this board.
    fn agents(&mut self) -> Result<Vec<AgentInfo>, String> {
        Ok(Vec::new())
    }
    /// Start an agent on rows that are ready (`agent` empty: the port chooses; else the id of an [`AssignTarget`]).
    fn assign(&mut self, _rows: &[String], _agent: &str) -> Result<String, String> {
        Err(NO_AGENTS.into())
    }
    /// F-SDK-5950: the coding agents a row can be handed to (GitHub Copilot, Claude Code, custom ones) with whether each is ready now. Empty: the port names none,
    /// and the board offers only the plain "Assign to an agent".
    fn assign_targets(&mut self) -> Vec<AssignTarget> {
        Vec::new()
    }
    /// One agent's own panel: its timeline, the files it holds, the notes it added and the files another agent holds too (F-SDK-3103).
    fn agent_detail(&mut self, _key: &str) -> Result<AgentDetail, String> {
        Err(NO_AGENTS.into())
    }
    /// Stop, pause or resume an agent, or send it a message.
    fn agent_command(&mut self, _key: &str, _cmd: &AgentCmd) -> Result<String, String> {
        Err(NO_AGENTS.into())
    }
    /// Choose whose change goes first in a file two agents both touched.
    fn agent_choose(&mut self, _key: &str, _path: &str, _first: &str) -> Result<String, String> {
        Err(NO_AGENTS.into())
    }
    /// The view a wide pane opens on, as the person chose it (F-SDK-3101): `Some(true)` the columns, `Some(false)` the list, `None` when the port keeps no choice.
    fn first_view(&mut self) -> Option<bool> {
        None
    }
    /// Keep the person's choice of the view a wide pane opens on (the columns or the list). A preference of the person's, so a read-only board may keep it.
    fn set_first_view(&mut self, _columns: bool) -> Result<String, String> {
        Err("This board keeps no choice of the view it opens on.".into())
    }
    /// A sentence the host (the AI IDE) has for the person about something it was asked to do (an agent that could not start, and why): once, with whether it
    /// went well. The app shows it and reads the agents again.
    fn take_said(&mut self) -> Option<(String, bool)> {
        None
    }
    /// What happens to rows that become ready (`ask`, `auto` or `leave`).
    fn ready_policy(&mut self) -> String {
        "ask".into()
    }
    fn set_ready_policy(&mut self, _policy: &str) -> Result<String, String> {
        Err(NO_AGENTS.into())
    }
    /// The other computers of the person's fleet.
    fn members(&mut self) -> Vec<Member> {
        Vec::new()
    }
    /// Hand something to the AI IDE that hosts the board.
    fn hand_off(&mut self, _act: &HostAct) -> Result<String, String> {
        Err(NO_HOST.into())
    }
}

/// F-SDK-5950: the id of the Copilot CLOUD coding agent among the assign targets (an issue on the person's private mirror repository; the id the core gives it).
pub const CLOUD_AGENT_ID: &str = "copilot-cloud";

/// F-SDK-5950: a coding agent a row can be handed to. `ready` false means it is installed but cannot start (not signed in); `why` then says what to do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AssignTarget {
    pub id: String,
    pub label: String,
    pub ready: bool,
    pub why: String,
}

/// What the core answers to "may I run the tests?": the exact line it will start and the one-time token the yes gives back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunPlan {
    pub line: String,
    pub token: String,
}

/// The sentences a port refuses the second layer with.
pub const NO_EDIT: &str = "This board cannot add, delete or edit rows here.";
pub const NO_TESTS: &str = "No test command is set up for this project, so there are no results to show.";
pub const NO_AGENTS: &str = "No agent can be started from this board here.";
pub const NO_HOST: &str = "This board is not inside the AI IDE, so there is nowhere to hand that to.";

#[derive(Default)]
struct Mem {
    file: String,
    totals: Option<String>,
    rows: Vec<Row>,
    undo: Vec<Vec<Row>>,
    read_only: bool,
    fail: Option<String>,
    asked: Vec<String>,
    version: u64,
    report: Option<TestReport>,
    runner: bool,
    agents: Vec<AgentInfo>,
    /// F-SDK-5950: the agents a row can be handed to, and the (agent id, task text) pairs the port was handed.
    targets: Vec<AssignTarget>,
    tasks: Vec<(String, String)>,
    members: Vec<Member>,
    host: bool,
    details: Vec<(String, AgentDetail)>,
    policy: String,
    first_view: Option<bool>,
    said: Vec<(String, bool)>,
    /// When set, the port answers `plan_run` with a card showing this line (the core's runner behaviour).
    card: Option<String>,
    /// The token of the card handed out and not yet answered.
    live_token: Option<String>,
    tokens: u32,
}

/// An in-memory port. Clones share state, so a test keeps a handle while the app owns the other; every ask is recorded in [`MemBoard::asked`].
#[derive(Clone, Default)]
pub struct MemBoard(Rc<RefCell<Mem>>);

impl MemBoard {
    pub fn new() -> MemBoard {
        let b = MemBoard::default();
        {
            let mut m = b.0.borrow_mut();
            m.file = "FEATURES.md".into();
            m.runner = true;
        }
        b
    }

    /// The host has a sentence for the person (a test of what the port's `take_said` hands the app).
    pub fn host_says(&self, text: &str, ok: bool) {
        self.0.borrow_mut().said.push((text.to_string(), ok));
    }

    /// A small project: nine rows over the five statuses, two phases, notes, blockers and tests.
    pub fn demo() -> MemBoard {
        let b = MemBoard::new();
        let mut rows = vec![
            Row::new("F-APP-01", "Sign in with a password", "P1", "done", "P0"),
            Row::new("F-APP-02", "Lock the screen after a time", "P1", "done", "P1"),
            Row::new("F-APP-03", "Share a folder with another person", "P2", "partial", "P1"),
            Row::new("F-APP-04", "Search inside a document", "P2", "partial", "P2"),
            Row::new("F-APP-05", "Print a page", "P3", "planned", "P2"),
            Row::new("F-APP-06", "Export the calendar", "P3", "planned", "P3"),
            Row::new("F-APP-07", "Read the camera of a paired computer", "P2", "blocked", "P1"),
            Row::new("F-APP-08", "Old sync format", "P1", "deprecated", "P3"),
            Row::new("F-APP-09", "Dark mode for the lock screen", "P3", "planned", "P3"),
        ];
        rows[2].progress = Some(60);
        rows[2].notes = "The sharing dialog is written; the other person's side is not.".into();
        rows[2].tests = vec!["sharing_dialog_asks".into(), "share_revoked".into()];
        rows[2].criteria = vec!["A person can stop sharing at any time.".into()];
        rows[2].started = "2026-11-20 09:12".into();
        rows[3].progress = Some(30);
        rows[3].notes = "Plain text only.".into();
        rows[6].blockers = "Waiting for the driver of the camera.".into();
        rows[0].progress = Some(100);
        rows[0].finished = "2026-11-21 16:40".into();
        b.0.borrow_mut().rows = rows;
        b
    }

    /// Another program wrote the file: the rows change and so does the version (what an open edit form notices).
    pub fn set_rows(&self, rows: Vec<Row>) {
        let mut m = self.0.borrow_mut();
        m.rows = rows;
        m.version += 1;
    }

    pub fn version_now(&self) -> u64 {
        self.0.borrow().version
    }

    /// The results the next `test_report` returns.
    pub fn set_report(&self, r: TestReport) {
        self.0.borrow_mut().report = Some(r);
    }

    /// Whether the project has a test command (off: running tests is refused in words).
    /// The coding agents a row may be handed to (F-SDK-5950).
    pub fn set_targets(&self, t: Vec<AssignTarget>) {
        self.0.borrow_mut().targets = t;
    }

    /// The (agent id, task text) of every row handed to a named agent.
    pub fn tasks(&self) -> Vec<(String, String)> {
        self.0.borrow().tasks.clone()
    }

    pub fn set_runner(&self, on: bool) {
        self.0.borrow_mut().runner = on;
    }

    /// Make the port behave like the core's runner: the next `plan_run` answers with a card showing `line` (None: no card, the older `run_tests` way).
    pub fn set_run_card(&self, line: Option<&str>) {
        self.0.borrow_mut().card = line.map(str::to_string);
    }

    pub fn set_agents(&self, a: Vec<AgentInfo>) {
        self.0.borrow_mut().agents = a;
    }

    /// What the next `agent_detail` of this agent returns.
    pub fn set_detail(&self, key: &str, d: AgentDetail) {
        let mut m = self.0.borrow_mut();
        m.details.retain(|(k, _)| k != key);
        m.details.push((key.to_string(), d));
    }

    pub fn agent(&self, key: &str) -> Option<AgentInfo> {
        self.0.borrow().agents.iter().find(|a| a.key == key).cloned()
    }

    pub fn set_members(&self, m: Vec<Member>) {
        self.0.borrow_mut().members = m;
    }

    /// The header's totals line as the core writes it (the default is the short one of this fake).
    pub fn set_totals(&self, t: &str) {
        self.0.borrow_mut().totals = Some(t.to_string());
    }

    /// Whether a host (the AI IDE) takes hand-offs.
    pub fn set_host(&self, on: bool) {
        self.0.borrow_mut().host = on;
    }

    /// The row `id`, as it is now.
    pub fn row(&self, id: &str) -> Option<Row> {
        self.0.borrow().rows.iter().find(|r| r.id == id).cloned()
    }

    pub fn set_read_only(&self, on: bool) {
        self.0.borrow_mut().read_only = on;
    }

    /// The next call (any) fails with this sentence.
    pub fn fail_next(&self, why: &str) {
        self.0.borrow_mut().fail = Some(why.into());
    }

    pub fn rows(&self) -> Vec<Row> {
        self.0.borrow().rows.clone()
    }

    pub fn status_of(&self, id: &str) -> Option<String> {
        self.0.borrow().rows.iter().find(|r| r.id == id).map(|r| r.status.clone())
    }

    /// Every call so far, in order (`read`, `move F-APP-05 partial`, `undo`).
    pub fn asked(&self) -> Vec<String> {
        self.0.borrow().asked.clone()
    }

    fn enter(&self, what: String) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        m.asked.push(what);
        match m.fail.take() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

fn totals_of(rows: &[Row]) -> String {
    let done = rows.iter().filter(|r| r.status == "done").count();
    let live = rows.iter().filter(|r| r.status != "deprecated").count();
    let pct = if live == 0 { 0 } else { done * 100 / live };
    format!("{} rows \u{b7} {pct}% done", rows.len())
}

impl BoardPort for MemBoard {
    fn read(&mut self) -> Result<Snapshot, String> {
        self.enter("read".into())?;
        let m = self.0.borrow();
        let mut lanes: Vec<String> = LANES.iter().map(|s| s.to_string()).collect();
        for r in &m.rows {
            if !lanes.contains(&r.status) {
                lanes.push(r.status.clone());
            }
        }
        Ok(Snapshot { name: m.file.clone(), rows: m.rows.clone(), lanes, totals: m.totals.clone().unwrap_or_else(|| totals_of(&m.rows)), read_only: m.read_only, can_undo: !m.undo.is_empty(), hosted: m.host })
    }

    fn move_row(&mut self, id: &str, status: &str, comment: &str) -> Result<String, String> {
        self.enter(format!("move {id} {status}"))?;
        let mut m = self.0.borrow_mut();
        if m.read_only {
            return Err("This workspace is open read-only, so nothing can be changed here.".into());
        }
        let Some(i) = m.rows.iter().position(|r| r.id == id) else { return Err(format!("There is no row {id}.")) };
        if m.rows[i].status == status {
            return Ok(format!("{id} is already {status}."));
        }
        if m.rows[i].needs_comment(status) && comment.trim().is_empty() {
            return Err(NEEDS_COMMENT.into());
        }
        let before = m.rows.clone();
        m.undo.push(before);
        m.version += 1;
        let r = &mut m.rows[i];
        r.status = status.into();
        if !comment.trim().is_empty() {
            r.notes = comment.trim().into();
        }
        Ok(format!("{id} moved to {status}."))
    }

    fn undo(&mut self) -> Result<String, String> {
        self.enter("undo".into())?;
        let mut m = self.0.borrow_mut();
        match m.undo.pop() {
            Some(rows) => {
                m.rows = rows;
                m.version += 1;
                Ok("Undone.".into())
            }
            None => Err("There is nothing to undo.".into()),
        }
    }

    fn version(&mut self) -> Result<u64, String> {
        self.enter("version".into())?;
        Ok(self.0.borrow().version)
    }

    fn add(&mut self, new: &NewRow) -> Result<String, String> {
        self.enter(format!("add {}", new.title))?;
        let mut m = self.0.borrow_mut();
        if m.read_only {
            return Err(READ_ONLY.into());
        }
        if new.title.trim().is_empty() {
            return Err("A row needs a title.".into());
        }
        let area = if new.area.trim().is_empty() { "F-NEW".to_string() } else { new.area.trim().to_string() };
        let next = m.rows.iter().filter_map(|r| r.id.strip_prefix(&format!("{area}-")).and_then(|n| n.parse::<u32>().ok())).max().unwrap_or(0) + 1;
        let id = format!("{area}-{next:02}");
        let before = m.rows.clone();
        m.undo.push(before);
        m.version += 1;
        let phase = if new.phase.is_empty() { "P1" } else { new.phase.as_str() };
        let pri = if new.priority.is_empty() { "P2" } else { new.priority.as_str() };
        m.rows.push(Row::new(&id, new.title.trim(), phase, "planned", pri));
        Ok(format!("Added {id}."))
    }

    fn delete(&mut self, id: &str) -> Result<String, String> {
        self.enter(format!("delete {id}"))?;
        let mut m = self.0.borrow_mut();
        if m.read_only {
            return Err(READ_ONLY.into());
        }
        let Some(i) = m.rows.iter().position(|r| r.id == id) else { return Err(format!("There is no row {id}.")) };
        let before = m.rows.clone();
        m.undo.push(before);
        m.version += 1;
        m.rows.remove(i);
        Ok(format!("Deleted {id}."))
    }

    fn edit(&mut self, id: &str, e: &RowEdit) -> Result<String, String> {
        self.enter(format!("edit {id}"))?;
        let mut m = self.0.borrow_mut();
        if m.read_only {
            return Err(READ_ONLY.into());
        }
        let Some(i) = m.rows.iter().position(|r| r.id == id) else { return Err(format!("There is no row {id}.")) };
        if e.title.as_ref().is_some_and(|t| t.trim().is_empty()) {
            return Err("A row needs a title.".into());
        }
        if e.progress.is_some_and(|p| p > 100) {
            return Err("Progress is a number from 0 to 100.".into());
        }
        let deps = match &e.depends {
            Some(d) => Some(check_depends(&m.rows, id, d)?.join(", ")),
            None => None,
        };
        let before = m.rows.clone();
        m.undo.push(before);
        m.version += 1;
        let r = &mut m.rows[i];
        if let Some(t) = &e.title {
            r.title = t.trim().into();
        }
        if let Some(t) = &e.phase {
            r.phase = t.clone();
        }
        if let Some(t) = &e.priority {
            r.priority = t.clone();
        }
        if let Some(p) = e.progress {
            r.progress = Some(p);
        }
        if let Some(t) = &e.comment {
            r.notes = t.trim().into();
        }
        if let Some(t) = e.blocker.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
            r.blockers = if r.blockers.is_empty() { t.into() } else { format!("{}; {t}", r.blockers) };
        }
        if let Some(t) = &e.tests {
            r.tests = t.clone();
        }
        if let Some(t) = &e.files {
            r.files = t.clone();
        }
        if let Some(t) = &e.acceptance {
            r.criteria = t.clone();
        }
        if let Some(d) = deps {
            r.depends = d;
        }
        Ok(format!("Changed {id}."))
    }

    fn mark_reviewed(&mut self, id: &str) -> Result<String, String> {
        self.enter(format!("verify {id}"))?;
        let mut m = self.0.borrow_mut();
        if m.read_only {
            return Err(READ_ONLY.into());
        }
        let Some(i) = m.rows.iter().position(|r| r.id == id) else { return Err(format!("There is no row {id}.")) };
        if m.rows[i].status != "review" {
            return Err(format!("{id} is not waiting for an OK."));
        }
        let before = m.rows.clone();
        m.undo.push(before);
        m.version += 1;
        m.rows[i].status = "done".into();
        Ok(format!("{id} is done, and the OK is recorded as yours."))
    }

    fn test_report(&mut self) -> Result<TestReport, String> {
        self.0.borrow().report.clone().ok_or_else(|| NO_TESTS.to_string())
    }

    fn run_tests(&mut self, coverage: bool) -> Result<String, String> {
        self.enter(if coverage { "run_coverage".into() } else { "run_tests".into() })?;
        let mut m = self.0.borrow_mut();
        if !m.runner {
            return Err(NO_TESTS.into());
        }
        let rep = m.report.get_or_insert_with(TestReport::default);
        rep.ran_at += 1;
        Ok(if coverage { "Ran the coverage command.".into() } else { "Ran the tests.".into() })
    }

    fn plan_run(&mut self, coverage: bool) -> Result<Option<RunPlan>, String> {
        self.enter(format!("plan_run {}", if coverage { "coverage" } else { "test" }))?;
        let mut m = self.0.borrow_mut();
        if !m.runner {
            return Err(NO_TESTS.into());
        }
        let Some(line) = m.card.clone() else { return Ok(None) };
        m.tokens += 1;
        let token = format!("tok{}", m.tokens);
        m.live_token = Some(token.clone());
        Ok(Some(RunPlan { line, token }))
    }

    fn run_planned(&mut self, coverage: bool, plan: &RunPlan) -> Result<String, String> {
        self.enter(format!("run_planned {} {}", if coverage { "coverage" } else { "test" }, plan.line))?;
        let mut m = self.0.borrow_mut();
        // a token is spent by its first answer; a wrong or spent one starts nothing
        if m.live_token.take().as_deref() != Some(plan.token.as_str()) || m.card.as_deref() != Some(plan.line.as_str()) {
            return Err("That answer is not for a question the core asked, so nothing was run.".into());
        }
        let rep = m.report.get_or_insert_with(TestReport::default);
        rep.ran_at += 1;
        Ok(if coverage { "Ran the coverage command.".into() } else { "Ran the tests.".into() })
    }

    fn deny_run(&mut self, coverage: bool, plan: &RunPlan) -> Result<String, String> {
        self.enter(format!("deny_run {}", if coverage { "coverage" } else { "test" }))?;
        let mut m = self.0.borrow_mut();
        if m.live_token.take().as_deref() != Some(plan.token.as_str()) {
            return Err("That answer is not for a question the core asked.".into());
        }
        Ok("Nothing was run: you said no.".into())
    }

    fn agents(&mut self) -> Result<Vec<AgentInfo>, String> {
        Ok(self.0.borrow().agents.clone())
    }

    fn assign_targets(&mut self) -> Vec<AssignTarget> {
        self.0.borrow().targets.clone()
    }

    fn assign(&mut self, rows: &[String], agent: &str) -> Result<String, String> {
        self.enter(format!("assign {} {agent}", rows.join(",")))?;
        let mut m = self.0.borrow_mut();
        if rows.is_empty() {
            return Err("Choose at least one row.".into());
        }
        let g = Graph::build(&m.rows);
        for id in rows {
            match g.state(id) {
                None => return Err(format!("There is no row {id}.")),
                Some(s) if !s.is_ready() => return Err(format!("{id} is not ready: {}.", s.label())),
                _ => {}
            }
        }
        let target = m.targets.iter().find(|t| t.id == agent).cloned();
        if let Some(t) = &target {
            if !t.ready {
                return Err(t.why.clone());
            }
        }
        let name = match &target {
            Some(t) => t.label.clone(),
            None if agent.is_empty() => format!("Agent {}", m.agents.len() + 1),
            None => agent.to_string(),
        };
        let texts: Vec<String> = m.rows.iter().filter(|r| rows.contains(&r.id)).map(Row::task_text).collect();
        if target.is_some() {
            for t in texts {
                m.tasks.push((agent.to_string(), t));
            }
        }
        for r in m.rows.iter_mut().filter(|r| rows.contains(&r.id)) {
            r.agent = name.clone();
        }
        let key = format!("a{}", m.agents.len() + 1);
        m.agents.push(AgentInfo { key, name: name.clone(), state: "working".into(), rows: rows.to_vec(), ..AgentInfo::default() });
        Ok(format!("{name} started on {}.", rows.join(", ")))
    }

    fn agent_detail(&mut self, key: &str) -> Result<AgentDetail, String> {
        self.enter(format!("agent_detail {key}"))?;
        let m = self.0.borrow();
        if !m.agents.iter().any(|a| a.key == key) {
            return Err(format!("There is no agent {key}."));
        }
        Ok(m.details.iter().find(|(k, _)| k == key).map(|(_, d)| d.clone()).unwrap_or_default())
    }

    fn agent_command(&mut self, key: &str, cmd: &AgentCmd) -> Result<String, String> {
        self.enter(format!("agent_command {key} {}", cmd.word()))?;
        let mut m = self.0.borrow_mut();
        if m.read_only {
            return Err(READ_ONLY.into());
        }
        let Some(i) = m.agents.iter().position(|a| a.key == key) else { return Err(format!("There is no agent {key}.")) };
        let (name, state) = (m.agents[i].name.clone(), m.agents[i].state.clone());
        let over = matches!(state.as_str(), "done" | "stopped" | "failed");
        let (new_state, said): (Option<&str>, String) = match cmd {
            AgentCmd::Stop if over => return Err(format!("{name} is already {state}.")),
            AgentCmd::Stop => (Some("stopped"), format!("{name} was stopped.")),
            AgentCmd::Pause if state != "working" && state != "waiting" => return Err(format!("{name} is {state}, so it cannot be paused.")),
            AgentCmd::Pause => (Some("paused"), format!("{name} was paused.")),
            AgentCmd::Resume if state != "paused" => return Err(format!("{name} is {state}, not paused.")),
            AgentCmd::Resume => (Some("working"), format!("{name} goes on.")),
            AgentCmd::Message(t) if t.trim().is_empty() => return Err("Write the message first.".into()),
            AgentCmd::Message(_) if over => return Err(format!("{name} is {state} and cannot read a message.")),
            AgentCmd::Message(_) => (None, format!("Sent to {name}.")),
        };
        if let Some(n) = new_state {
            m.agents[i].state = n.to_string();
        }
        let line = match cmd {
            AgentCmd::Message(t) => format!("You: {}", t.trim()),
            c => format!("You: {}", c.word()),
        };
        match m.details.iter_mut().find(|(k, _)| k == key) {
            Some((_, d)) => d.timeline.push(line),
            None => m.details.push((key.to_string(), AgentDetail { timeline: vec![line], ..AgentDetail::default() })),
        }
        Ok(said)
    }

    fn agent_choose(&mut self, key: &str, path: &str, first: &str) -> Result<String, String> {
        self.enter(format!("agent_choose {key} {path} {first}"))?;
        let mut m = self.0.borrow_mut();
        if m.read_only {
            return Err(READ_ONLY.into());
        }
        let Some((_, d)) = m.details.iter_mut().find(|(k, _)| k == key) else { return Err(format!("There is no agent {key}.")) };
        let Some(f) = d.shared.iter_mut().find(|f| f.path == path) else { return Err(format!("{path} is not held by two agents.")) };
        if first != key && first != f.other {
            return Err(format!("Choose {key} or {}.", f.other));
        }
        f.chosen = first.to_string();
        Ok(format!("{first}'s change to {path} goes first."))
    }

    fn first_view(&mut self) -> Option<bool> {
        self.0.borrow().first_view
    }

    fn take_said(&mut self) -> Option<(String, bool)> {
        let mut m = self.0.borrow_mut();
        if m.said.is_empty() { None } else { Some(m.said.remove(0)) }
    }

    fn set_first_view(&mut self, columns: bool) -> Result<String, String> {
        self.enter(format!("first_view {}", if columns { "columns" } else { "list" }))?;
        self.0.borrow_mut().first_view = Some(columns);
        Ok(format!("A wide pane opens on the {}.", if columns { "columns" } else { "list" }))
    }

    fn ready_policy(&mut self) -> String {
        let m = self.0.borrow();
        if m.policy.is_empty() { "ask".into() } else { m.policy.clone() }
    }

    fn set_ready_policy(&mut self, policy: &str) -> Result<String, String> {
        self.enter(format!("ready_policy {policy}"))?;
        if self.0.borrow().read_only {
            return Err(READ_ONLY.into());
        }
        let Some((k, l)) = crate::boardplus::READY_POLICIES.iter().find(|(k, _)| *k == policy) else { return Err("The choices are ask, auto and leave.".into()) };
        self.0.borrow_mut().policy = (*k).to_string();
        Ok(format!("Rows that become ready: {}.", l.to_lowercase()))
    }

    fn members(&mut self) -> Vec<Member> {
        self.0.borrow().members.clone()
    }

    fn hand_off(&mut self, act: &HostAct) -> Result<String, String> {
        self.enter(format!("host {act:?}"))?;
        if !self.0.borrow().host {
            return Err(NO_HOST.into());
        }
        Ok(act.say())
    }
}

const READ_ONLY: &str = "This workspace is open read-only, so nothing can be changed here.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_move_to_partial_or_blocked_needs_a_comment_when_the_row_says_nothing() {
        let mut b = MemBoard::demo();
        assert_eq!(b.move_row("F-APP-05", "partial", ""), Err(NEEDS_COMMENT.to_string()));
        assert_eq!(b.status_of("F-APP-05").as_deref(), Some("planned"));
        assert!(b.move_row("F-APP-05", "partial", "half done").is_ok());
        assert_eq!(b.rows().iter().find(|r| r.id == "F-APP-05").unwrap().notes, "half done");
        // a row that already says why moves without a new comment
        assert!(b.move_row("F-APP-03", "blocked", "").is_ok());
    }

    #[test]
    fn undo_goes_back_one_move_at_a_time_and_says_when_there_is_nothing() {
        let mut b = MemBoard::demo();
        assert_eq!(b.undo(), Err("There is nothing to undo.".to_string()));
        b.move_row("F-APP-05", "done", "").unwrap();
        b.move_row("F-APP-06", "done", "").unwrap();
        assert!(b.read().unwrap().can_undo);
        b.undo().unwrap();
        assert_eq!(b.status_of("F-APP-06").as_deref(), Some("planned"));
        assert_eq!(b.status_of("F-APP-05").as_deref(), Some("done"));
    }

    #[test]
    fn read_only_refuses_moves_and_a_failed_call_fails_once() {
        let mut b = MemBoard::demo();
        b.set_read_only(true);
        assert!(b.move_row("F-APP-05", "done", "").unwrap_err().contains("read-only"));
        b.fail_next("The features file is not there.");
        assert_eq!(b.read().unwrap_err(), "The features file is not there.");
        assert!(b.read().is_ok());
        assert_eq!(b.asked(), ["move F-APP-05 done", "read", "read"]);
    }

    #[test]
    fn the_snapshot_lists_the_lanes_in_order_and_adds_the_ones_the_file_uses() {
        let b = MemBoard::demo();
        let mut rows = b.rows();
        rows.push(Row::new("F-APP-10", "x", "P1", "review", "P2"));
        b.set_rows(rows);
        let s = b.clone().read().unwrap();
        assert_eq!(s.lanes, ["planned", "partial", "done", "blocked", "deprecated", "review"]);
        assert!(s.totals.starts_with("10 rows"));
    }

    #[test]
    fn add_delete_and_edit_change_the_rows_bump_the_version_and_can_be_undone() {
        let mut b = MemBoard::demo();
        let v0 = b.version().unwrap();
        assert_eq!(b.add(&NewRow { title: "Fax".into(), area: "F-APP".into(), ..Default::default() }).unwrap(), "Added F-APP-10.");
        assert_eq!(b.add(&NewRow { title: " ".into(), ..Default::default() }).unwrap_err(), "A row needs a title.");
        assert!(b.version().unwrap() > v0);
        assert_eq!(b.row("F-APP-10").unwrap().status, "planned");
        b.edit("F-APP-10", &RowEdit { progress: Some(30), blocker: Some("paper".into()), ..Default::default() }).unwrap();
        b.edit("F-APP-10", &RowEdit { blocker: Some("toner".into()), ..Default::default() }).unwrap();
        assert_eq!(b.row("F-APP-10").unwrap().blockers, "paper; toner");
        assert_eq!(b.edit("F-APP-10", &RowEdit { progress: Some(101), ..Default::default() }).unwrap_err(), "Progress is a number from 0 to 100.");
        assert_eq!(b.edit("F-NOPE-01", &RowEdit::default()).unwrap_err(), "There is no row F-NOPE-01.");
        assert_eq!(b.delete("F-APP-10").unwrap(), "Deleted F-APP-10.");
        b.undo().unwrap();
        assert!(b.row("F-APP-10").is_some(), "undo brings the deleted row back");
    }

    #[test]
    fn an_empty_blocker_in_an_edit_adds_nothing_like_the_shell_port() {
        // The shell port drops a blank blocker (board_sdk.rs `filter(|b| !b.trim().is_empty())`); the fake must follow the same rule.
        let mut b = MemBoard::demo();
        let before = b.row("F-APP-07").unwrap().blockers;
        b.edit("F-APP-07", &RowEdit { title: Some("Read a paired camera".into()), blocker: Some("  ".into()), ..Default::default() }).unwrap();
        let r = b.row("F-APP-07").unwrap();
        assert_eq!(r.blockers, before, "a blank blocker leaves the blockers as they were");
        assert_eq!(r.title, "Read a paired camera", "the rest of the edit is still written");
        b.edit("F-APP-05", &RowEdit { blocker: Some(String::new()), ..Default::default() }).unwrap();
        assert_eq!(b.row("F-APP-05").unwrap().blockers, "", "a row with no blocker gets none from a blank one");
    }

    #[test]
    fn a_read_only_board_refuses_agent_commands_the_shared_file_choice_and_the_ready_policy() {
        // The shell port refuses these for a read-only workspace (board_sdk.rs); the fake must follow the same rule.
        let mut b = MemBoard::demo();
        b.set_agents(vec![AgentInfo { key: "a1".into(), name: "Scout".into(), state: "working".into(), ..AgentInfo::default() }]);
        b.set_detail("a1", AgentDetail { shared: vec![SharedFile { path: "src/a.rs".into(), other: "a2".into(), chosen: String::new() }], ..AgentDetail::default() });
        b.set_read_only(true);
        assert_eq!(b.agent_command("a1", &AgentCmd::Pause).unwrap_err(), READ_ONLY);
        assert_eq!(b.agent_command("a1", &AgentCmd::Message("hi".into())).unwrap_err(), READ_ONLY);
        assert_eq!(b.agent("a1").unwrap().state, "working", "nothing changed");
        assert_eq!(b.agent_choose("a1", "src/a.rs", "a1").unwrap_err(), READ_ONLY);
        assert_eq!(b.set_ready_policy("auto").unwrap_err(), READ_ONLY);
        assert_eq!(b.ready_policy(), "ask");
        assert!(b.agent_detail("a1").unwrap().shared[0].chosen.is_empty(), "the panel can still be read and its choice is untouched");
    }

    #[test]
    fn a_read_only_port_refuses_every_write_of_the_second_layer() {
        let mut b = MemBoard::demo();
        b.set_read_only(true);
        assert!(b.add(&NewRow { title: "x".into(), ..Default::default() }).unwrap_err().contains("read-only"));
        assert!(b.delete("F-APP-01").unwrap_err().contains("read-only"));
        assert!(b.edit("F-APP-01", &RowEdit::default()).unwrap_err().contains("read-only"));
        assert!(b.mark_reviewed("F-APP-01").unwrap_err().contains("read-only"));
    }

    #[test]
    fn a_port_that_knows_nothing_of_the_second_layer_refuses_in_words() {
        struct Old;
        impl BoardPort for Old {
            fn read(&mut self) -> Result<Snapshot, String> {
                Ok(Snapshot::default())
            }
            fn move_row(&mut self, _: &str, _: &str, _: &str) -> Result<String, String> {
                Ok("moved".into())
            }
            fn undo(&mut self) -> Result<String, String> {
                Err("nothing".into())
            }
        }
        let mut o = Old;
        assert_eq!(o.version(), Ok(0));
        assert_eq!(o.add(&NewRow::default()).unwrap_err(), NO_EDIT);
        assert_eq!(o.delete("x").unwrap_err(), NO_EDIT);
        assert_eq!(o.edit("x", &RowEdit::default()).unwrap_err(), NO_EDIT);
        assert_eq!(o.test_report().unwrap_err(), NO_TESTS);
        assert_eq!(o.run_tests(true).unwrap_err(), NO_TESTS);
        assert_eq!(o.assign(&["x".into()], "").unwrap_err(), NO_AGENTS);
        assert_eq!(o.hand_off(&HostAct::Close).unwrap_err(), NO_HOST);
        assert!(o.agents().unwrap().is_empty() && o.members().is_empty());
        assert_eq!(o.mark_reviewed("x"), Ok("moved".to_string()), "the default is a plain move to done");
    }

    #[test]
    fn a_row_in_review_is_done_by_the_persons_ok_and_nothing_else_is() {
        let mut b = MemBoard::demo();
        assert_eq!(b.mark_reviewed("F-APP-05").unwrap_err(), "F-APP-05 is not waiting for an OK.");
        let mut rows = b.rows();
        rows[4].status = "review".into();
        b.set_rows(rows);
        assert!(b.mark_reviewed("F-APP-05").unwrap().starts_with("F-APP-05 is done"));
        assert_eq!(b.status_of("F-APP-05").as_deref(), Some("done"));
    }

    #[test]
    fn only_a_ready_row_is_given_to_an_agent_and_the_agent_then_shows() {
        let mut b = MemBoard::demo();
        let mut rows = b.rows();
        rows[5].depends = "F-APP-05".into();
        b.set_rows(rows);
        assert_eq!(b.assign(&["F-APP-06".into()], "").unwrap_err(), "F-APP-06 is not ready: waiting on F-APP-05.");
        assert_eq!(b.assign(&[], "").unwrap_err(), "Choose at least one row.");
        assert_eq!(b.assign(&["F-APP-05".into()], "Scout").unwrap(), "Scout started on F-APP-05.");
        assert_eq!(b.row("F-APP-05").unwrap().agent, "Scout");
        assert_eq!(b.agents().unwrap()[0].rows, ["F-APP-05"]);
    }

    #[test]
    fn running_the_tests_needs_a_command_and_counts_a_run() {
        let mut b = MemBoard::demo();
        assert_eq!(b.test_report().unwrap_err(), NO_TESTS);
        assert_eq!(b.run_tests(false).unwrap(), "Ran the tests.");
        assert_eq!(b.test_report().unwrap().ran_at, 1);
        b.set_runner(false);
        assert_eq!(b.run_tests(true).unwrap_err(), NO_TESTS);
    }

    #[test]
    fn an_agent_is_stopped_paused_resumed_and_told_things_only_when_its_state_allows() {
        let mut b = MemBoard::demo();
        b.assign(&["F-APP-05".into()], "Scout").unwrap();
        assert_eq!(b.agent_command("a1", &AgentCmd::Resume).unwrap_err(), "Scout is working, not paused.");
        assert_eq!(b.agent_command("a1", &AgentCmd::Pause).unwrap(), "Scout was paused.");
        assert_eq!(b.agent_command("a1", &AgentCmd::Pause).unwrap_err(), "Scout is paused, so it cannot be paused.");
        assert_eq!(b.agent_command("a1", &AgentCmd::Message("  ".into())).unwrap_err(), "Write the message first.");
        assert_eq!(b.agent_command("a1", &AgentCmd::Message("use the old API".into())).unwrap(), "Sent to Scout.");
        assert_eq!(b.agent("a1").unwrap().state, "paused", "a message does not change the state");
        assert_eq!(b.agent_command("a1", &AgentCmd::Resume).unwrap(), "Scout goes on.");
        assert_eq!(b.agent_command("a1", &AgentCmd::Stop).unwrap(), "Scout was stopped.");
        assert_eq!(b.agent_command("a1", &AgentCmd::Stop).unwrap_err(), "Scout is already stopped.");
        assert!(b.agent_command("a1", &AgentCmd::Message("x".into())).unwrap_err().contains("cannot read"));
        assert_eq!(b.agent_command("zz", &AgentCmd::Stop).unwrap_err(), "There is no agent zz.");
        let d = b.agent_detail("a1").unwrap();
        assert_eq!(d.timeline, ["You: pause", "You: use the old API", "You: resume", "You: stop"]);
    }

    #[test]
    fn the_shared_file_choice_and_the_ready_policy_are_kept_and_refused_when_wrong() {
        let mut b = MemBoard::demo();
        b.assign(&["F-APP-05".into()], "Scout").unwrap();
        b.set_detail("a1", AgentDetail { shared: vec![SharedFile { path: "src/a.rs".into(), other: "a2".into(), chosen: String::new() }], ..AgentDetail::default() });
        assert_eq!(b.agent_choose("a1", "src/b.rs", "a1").unwrap_err(), "src/b.rs is not held by two agents.");
        assert_eq!(b.agent_choose("a1", "src/a.rs", "a9").unwrap_err(), "Choose a1 or a2.");
        assert_eq!(b.agent_choose("a1", "src/a.rs", "a2").unwrap(), "a2's change to src/a.rs goes first.");
        assert_eq!(b.agent_detail("a1").unwrap().shared[0].chosen, "a2");
        assert_eq!(b.ready_policy(), "ask");
        assert_eq!(b.set_ready_policy("auto").unwrap(), "Rows that become ready: start an agent on them.");
        assert_eq!(b.ready_policy(), "auto");
        assert!(b.set_ready_policy("never").is_err());
    }
}
