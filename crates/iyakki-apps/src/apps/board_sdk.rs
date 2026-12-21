//! BOARD on the UI SDK, the shell's side: the app's `BoardPort` over the features file of the person's first AI IDE workspace (the file the IDE's Board tab edits),
//! read with the board model and written atomically with a `.bak` (one step of undo): a move, a new row, an edit, a delete and the person's OK on a row in review.
//! The app is the crate `iyakki-app-board` (moved from the native tile `iyakki-tile-board`); the tile that carries it is `sdk_apps::BoardSdkTile`. BOARD is a tab of the
//! AI IDE, not an app of its own in the policy: the person chooses it as the IDE's Board tab with the `ide-board` switch (F-SDK-3100), and then the IDE registers its workspace
//! in `board_host`; the hand-off calls (open a file, ask the assistant, run the tests, start agents, full screen, close) are queued there for the IDE and answer in words
//! that there is no IDE when nothing is registered.
//!
//! The app names no path: the port finds the file (the workspace registry of the signed-in person, the project's `features_file` setting, else `FEATURES.md`) and a
//! sentence says when there is none. A workspace opened read-only (a guest of a shared workspace) refuses every write. Test results and coverage are the files the
//! IDE records under the project's `.iyakki` folder; the agents are its assignment file. Starting the project's tests or an agent is the IDE's job and says so.

use std::path::PathBuf;

use iyakki_shared::assign;
use iyakki_shared::boarddeps;
use iyakki_shared::boardtrack::Tracker;
use iyakki_shared::coverage;
use iyakki_shared::featureboard::{self, Board, BoardFile, Feature, NewFeature, Update};
use iyakki_shared::testresults;
use iyakki_shared::workspace::{ProjectConfig, Registry};
use iyakki_ui_sdk::board::{self as sdk, BoardPort};

use super::AppCx;

const READ_ONLY: &str = "This workspace is open read-only, so nothing can be changed here.";
const IDE_RUNS_TESTS: &str = "The tests are started from the AI IDE's Board tab; this screen shows the results the IDE recorded.";
const IDE_STARTS_AGENTS: &str = "Agents are started from the AI IDE's Board tab; this screen shows the ones that are working.";

fn row_of(f: &Feature) -> sdk::Row {
    sdk::Row {
        id: f.id.clone(),
        title: f.title.clone(),
        phase: f.phase.clone(),
        status: f.status.clone(),
        priority: f.priority.clone(),
        progress: f.progress,
        notes: f.notes.clone(),
        blockers: f.blockers().join("; "),
        tests: f.tests.clone(),
        criteria: f.criteria.clone(),
        started: f.started.clone(),
        finished: f.finished.clone(),
        depends: f.depends(),
        files: f.files.clone(),
        agent: String::new(),
    }
}

/// The core's runner as the shell's board sees it (F-SDK-6201): the yes is two calls. `plan` returns the exact line the core will start and a one-time token;
/// `run` needs that token AND that line; `deny` spends the token and the core audits the refusal. The UI program makes one over `RemoteBoardRunner`
/// (`iyakki-ui-bin`, installed with [`install_board_runner`]); a test makes a fake. The workspace is the name in the person's workspace list.
pub trait BoardRunnerLink: Send + Sync {
    /// `kind` is `test` or `coverage`. Returns `(line, token)`.
    fn plan(&self, workspace: &str, kind: &str) -> Result<(String, String), String>;
    /// Returns the exit code and the bounded output.
    fn run(&self, workspace: &str, kind: &str, line: &str, token: &str) -> Result<(i32, String), String>;
    fn deny(&self, workspace: &str, kind: &str, line: &str, token: &str) -> Result<(), String>;
}

static RUNNER: std::sync::OnceLock<std::sync::Arc<dyn BoardRunnerLink>> = std::sync::OnceLock::new();

/// Put the core's runner in place for every board of this program (the UI program does it once, when it connects). Only the first call takes effect.
pub fn install_board_runner(link: std::sync::Arc<dyn BoardRunnerLink>) -> bool {
    RUNNER.set(link).is_ok()
}

/// What the board says for an open workspace that has no features file (KI-48260).
const NO_FILE: &str = "This workspace has no features file yet (FEATURES.md). Add one, or ask in chat to create it.";

struct ReadCache {
    path: PathBuf,
    stamp: Option<(std::time::SystemTime, u64)>,
    name: String,
    rows: Vec<sdk::Row>,
    lanes: Vec<String>,
    totals: String,
}

pub struct CoreBoardPort {
    cx: Option<AppCx>,
    fixed: Option<PathBuf>,
    /// The folder of the workspace the IDE has open (KI-45520): the board is that workspace's, never another one's.
    open: Option<PathBuf>,
    /// The rows of the file as last read, for the file's modification time and size: read again only when the file changed.
    cache: Option<ReadCache>,
    read_only: bool,
    /// What the person last chose for rows that become ready (`ask`, `auto` or `leave`); the IDE holds the real setting.
    policy: String,
    /// The core's runner, when this program has one: with it the run buttons show the core's card; without it the IDE runs the tests.
    runner: Option<std::sync::Arc<dyn BoardRunnerLink>>,
}

impl CoreBoardPort {
    /// The port over the signed-in person's first workspace that has a features file.
    pub fn new(cx: &AppCx) -> CoreBoardPort {
        CoreBoardPort { cx: Some(cx.clone()), fixed: None, open: None, cache: None, read_only: false, policy: "ask".into(), runner: RUNNER.get().cloned() }
    }

    /// The port over the folder `root` of the workspace the IDE has open: it reads that workspace's features file only, and says so when there is none.
    pub fn for_workspace(cx: &AppCx, root: &std::path::Path) -> CoreBoardPort {
        let mut p = CoreBoardPort::new(cx);
        p.open = Some(root.to_path_buf());
        p
    }

    /// The port over one features file (tests, and a caller that already knows the file).
    pub fn with_file(path: PathBuf, read_only: bool) -> CoreBoardPort {
        CoreBoardPort { cx: None, fixed: Some(path), open: None, cache: None, read_only, policy: "ask".into(), runner: None }
    }

    /// Read-only: the port was opened so, or the IDE that hosts the board holds the workspace read-only (another session has it), or the person cannot write
    /// the features file (F-SDK-966: a real workspace is read-only in these ways, so the refusal and its words are reachable and drawn).
    fn is_read_only(&self) -> bool {
        if self.read_only {
            return true;
        }
        let Ok((root, file)) = self.place() else { return false };
        if super::board_host::lookup(&root).is_some_and(|l| l.read_only()) {
            return true;
        }
        std::fs::metadata(&file).is_ok_and(|m| m.permissions().readonly())
    }

    /// The same port with the core's runner behind its run buttons.
    pub fn with_runner(mut self, link: std::sync::Arc<dyn BoardRunnerLink>) -> CoreBoardPort {
        self.runner = Some(link);
        self
    }

    /// The name of the workspace the board is on, as the core's runner knows it: the person's workspace list names it; a fixed file is named by its folder.
    fn workspace_name(&self) -> Result<String, String> {
        let (root, _) = self.place()?;
        if let Some(cx) = &self.cx {
            let reg = Registry::load(cx.data_dir(), &cx.session.user);
            if let Some(w) = reg.items.iter().find(|w| w.root_path() == root) {
                return Ok(w.name.clone());
            }
        }
        root.file_name().map(|n| n.to_string_lossy().to_string()).ok_or_else(|| "This workspace has no name the core knows.".to_string())
    }

    /// The project's folder and its features file.
    fn place(&self) -> Result<(PathBuf, PathBuf), String> {
        if let Some(p) = &self.fixed {
            return Ok((p.parent().map(PathBuf::from).unwrap_or_default(), p.clone()));
        }
        let cx = self.cx.as_ref().ok_or("The board is not available now.")?;
        if cx.session.user.is_empty() {
            return Err("Sign in to see your board.".into());
        }
        if let Some(root) = &self.open {
            let f = ProjectConfig::load(root).unwrap_or_default().features_path(root);
            return if f.is_file() { Ok((root.clone(), f)) } else { Err(NO_FILE.into()) };
        }
        let reg = Registry::load(cx.data_dir(), &cx.session.user);
        for w in &reg.items {
            let root = w.root_path();
            let cfg = ProjectConfig::load(&root).unwrap_or_default();
            let f = cfg.features_path(&root);
            if f.is_file() {
                return Ok((root, f));
            }
        }
        Err("No workspace has a features file yet. Open one in the AI IDE, or ask in chat.".into())
    }

    fn path(&self) -> Result<PathBuf, String> {
        Ok(self.place()?.1)
    }

    fn load(&self) -> Result<BoardFile, String> {
        BoardFile::load(&self.path()?)
    }

    fn audit(&self, what: &str, detail: &str) {
        if let Some(cx) = &self.cx {
            cx.audit.record(&cx.session.user, what, detail);
        }
    }

    /// Load, change, save: the one way every write goes, so a read-only workspace refuses all of them.
    fn write(&mut self, what: &str, detail: &str, f: impl FnOnce(&mut BoardFile) -> Result<String, String>) -> Result<String, String> {
        if self.is_read_only() {
            return Err(READ_ONLY.into());
        }
        let mut file = self.load()?;
        let said = f(&mut file)?;
        file.save().map_err(|e| format!("Could not save: {e}"))?;
        self.audit(what, detail);
        Ok(said)
    }
}

/// F-SDK-6201: one task per chosen row through the task manager, the way the IDE's Tasks tab starts them (title `<id> <title>`, goal `Do board row <id>: <title>`, the rows
/// named so the manager keeps one active agent per row). At most `MAX_PER_CALL` start at once and the answer says how many were left; a row that is not on the board, or already
/// has an agent, is named and skipped; a refusal of the manager after some started says both. Nothing is started for an empty choice.
pub(crate) fn start_agents_through(mgr: &dyn iyakki_agent_api::TaskMgr, feats: &[(String, String)], rows: &[String]) -> Result<String, String> {
    let cap = iyakki_shared::tasks::MAX_PER_CALL;
    let (mut started, mut skipped, mut unknown) = (Vec::new(), Vec::new(), Vec::new());
    let mut left = 0usize;
    for id in rows {
        let Some((_, title)) = feats.iter().find(|(i, _)| i == id) else {
            unknown.push(id.clone());
            continue;
        };
        if mgr.owner_of(id).is_some() {
            skipped.push(id.clone());
            continue;
        }
        if started.len() >= cap {
            left += 1;
            continue;
        }
        let n = iyakki_shared::tasks::NewTask { title: format!("{id} {title}"), goal: format!("Do board row {id}: {title}"), rows: vec![id.clone()], ..Default::default() };
        match mgr.spawn(n) {
            Ok(task) => started.push(task),
            Err(e) if started.is_empty() => return Err(e),
            Err(e) => return Ok(format!("Started {} agent(s), then the task manager said: {e}", started.len())),
        }
    }
    if started.is_empty() {
        let mut why = Vec::new();
        if !unknown.is_empty() {
            why.push(format!("not on the board: {}", unknown.join(", ")));
        }
        if !skipped.is_empty() {
            why.push(format!("already has an agent: {}", skipped.join(", ")));
        }
        return Err(format!("No agent was started ({}).", why.join("; ")));
    }
    let mut said = format!("Started {} agent{} on the ready rows.", started.len(), if started.len() == 1 { "" } else { "s" });
    if left > 0 {
        said.push_str(&format!(" {left} more row(s) wait: choose them again when these finish (at most {cap} start at once)."));
    }
    if !skipped.is_empty() {
        said.push_str(&format!(" Skipped, already has an agent: {}.", skipped.join(", ")));
    }
    if !unknown.is_empty() {
        said.push_str(&format!(" Not on the board: {}.", unknown.join(", ")));
    }
    Ok(said)
}

/// The word the core's runner takes for what to run: the screen sends one of these two, never a command.
fn kind_word(coverage: bool) -> &'static str {
    if coverage {
        "coverage"
    } else {
        "test"
    }
}

/// The progress line of the spec (KI-48261): `N rows · D done · P partial · L planned · Impl x% · Test y%`; the Impl and Test means only when the file has an
/// `Impl/Test` column, else the share done.
fn totals_line(b: &Board) -> String {
    let c = b.count_by_status();
    let n = |k: &str| c.get(k).copied().unwrap_or(0);
    let mut t = format!("{} rows \u{b7} {} done \u{b7} {} partial \u{b7} {} planned", b.len(), n("done"), n("partial"), n("planned"));
    match b.impl_test_means() {
        Some((i, x)) => t.push_str(&format!(" \u{b7} Impl {i}% \u{b7} Test {x}%")),
        None => t.push_str(&format!(" \u{b7} {}% done", b.percent_done())),
    }
    t
}

fn lanes_of(b: &Board) -> Vec<String> {
    b.statuses(true)
}

fn now() -> i64 {
    iyakki_clock::now_unix()
}

impl BoardPort for CoreBoardPort {
    fn read(&mut self) -> Result<sdk::Snapshot, String> {
        let (root, path) = self.place()?;
        let doc = assign::load(&root);
        // a file that has not changed since the last read is not parsed again: the app looks at the file every few seconds on its frame loop, and a
        // 3400-row features file takes a while to turn into rows (KI-45520)
        let stamp = std::fs::metadata(&path).ok().and_then(|m| Some((m.modified().ok()?, m.len())));
        let cached = self.cache.as_ref().filter(|c| c.path == path && stamp.is_some() && c.stamp == stamp);
        let (name, mut rows, lanes, totals) = match cached {
            Some(c) => (c.name.clone(), c.rows.clone(), c.lanes.clone(), c.totals.clone()),
            None => {
                let f = BoardFile::load(&path)?;
                let feats = f.board.features();
                let rows: Vec<sdk::Row> = feats.iter().map(row_of).collect();
                let name = f.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let (lanes, totals) = (Board::statuses_in(&feats, true), totals_line(&f.board));
                self.cache = Some(ReadCache { path: path.clone(), stamp, name: name.clone(), rows: rows.clone(), lanes: lanes.clone(), totals: totals.clone() });
                (name, rows, lanes, totals)
            }
        };
        for r in rows.iter_mut() {
            if let Some((who, _)) = doc.assignee(&r.id) {
                r.agent = who.to_string();
            }
        }
        let bak = path.with_file_name(format!("{}.bak", path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
        Ok(sdk::Snapshot { name, rows, lanes, totals, read_only: self.is_read_only(), can_undo: bak.is_file(), hosted: super::board_host::lookup(&root).is_some() })
    }

    fn move_row(&mut self, id: &str, status: &str, comment: &str) -> Result<String, String> {
        if self.is_read_only() {
            return Err(READ_ONLY.into());
        }
        let mut f = self.load()?;
        let Some(cur) = f.board.get(id) else { return Err(format!("There is no row {id}.")) };
        if cur.status == status {
            return Ok(format!("{id} is already {status}."));
        }
        if sdk::Row::needs_comment(&row_of(&cur), status) && comment.trim().is_empty() {
            return Err(sdk::NEEDS_COMMENT.into());
        }
        let times = f.board.cols().is_some_and(|c| c.started.is_some() || c.finished.is_some());
        let at = times.then(now);
        let note = comment.trim();
        let u = Update { status: Some(status.into()), comment: (!note.is_empty()).then(|| note.to_string()), at, ..Default::default() };
        f.board.update(id, &u)?;
        f.save().map_err(|e| format!("Could not save: {e}"))?;
        self.audit("board.move", &format!("{id} {status}"));
        Ok(format!("{id} moved to {status}."))
    }

    fn undo(&mut self) -> Result<String, String> {
        if self.is_read_only() {
            return Err(READ_ONLY.into());
        }
        let mut f = self.load()?;
        f.undo().map_err(|_| "There is nothing to undo.".to_string())?;
        self.audit("board.undo", &f.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        Ok("Went back to the version before the last save.".into())
    }

    fn take_said(&mut self) -> Option<(String, bool)> {
        let (root, _) = self.place().ok()?;
        super::board_host::lookup(&root)?.take_said()
    }

    fn version(&mut self) -> Result<u64, String> {
        let p = self.path()?;
        // the read-only state is part of the version, so a screen that holds the board reads it again when the IDE takes or gives the workspace (F-SDK-966)
        let ro = u64::from(self.is_read_only()) << 63;
        Ok(featureboard::stamp_of(&p).map_or(0, |s| (s.mtime_ns as u64) ^ s.size.rotate_left(17)) ^ ro)
    }

    fn add(&mut self, new: &sdk::NewRow) -> Result<String, String> {
        let title = new.title.trim().to_string();
        if title.is_empty() {
            return Err("A row needs a title.".into());
        }
        let (area, phase, priority) = (new.area.clone(), new.phase.clone(), new.priority.clone());
        self.write("board.add", &title, |f| {
            let area = if area.trim().is_empty() { f.board.areas().first().cloned().unwrap_or_else(|| "NEW".into()) } else { area };
            let id = f.board.next_id(&area);
            f.board.add(&NewFeature { id: id.clone(), title: title.clone(), phase, status: "planned".into(), priority, notes: String::new() })?;
            Ok(format!("Added {id}."))
        })
    }

    fn delete(&mut self, id: &str) -> Result<String, String> {
        self.write("board.delete", id, |f| {
            f.board.delete(id).map_err(|_| format!("There is no row {id}."))?;
            Ok(format!("Deleted {id}."))
        })
    }

    fn edit(&mut self, id: &str, e: &sdk::RowEdit) -> Result<String, String> {
        if e.progress.is_some_and(|p| p > 100) {
            return Err("Progress is a number from 0 to 100.".into());
        }
        if e.title.as_ref().is_some_and(|t| t.trim().is_empty()) {
            return Err("A row needs a title.".into());
        }
        self.write("board.edit", id, |f| {
            if f.board.get(id).is_none() {
                return Err(format!("There is no row {id}."));
            }
            if let Some(d) = &e.depends {
                boarddeps::validate(&f.board.features(), id, d)?;
            }
            let u = Update {
                title: e.title.clone(),
                phase: e.phase.clone(),
                priority: e.priority.clone(),
                progress: e.progress,
                comment: e.comment.clone(),
                blocker: e.blocker.clone().filter(|b| !b.trim().is_empty()),
                tests: e.tests.clone(),
                files: e.files.clone(),
                acceptance: e.acceptance.clone(),
                depends: e.depends.clone(),
                ..Default::default()
            };
            f.board.update(id, &u)?;
            Ok(format!("Changed {id}."))
        })
    }

    fn mark_reviewed(&mut self, id: &str) -> Result<String, String> {
        let (root, path) = self.place()?;
        let r = self.write("board.review_ok", id, |f| {
            let Some(cur) = f.board.get(id) else { return Err(format!("There is no row {id}.")) };
            if cur.status != "review" {
                return Err(format!("{id} is not waiting for an OK."));
            }
            let times = f.board.cols().is_some_and(|c| c.started.is_some() || c.finished.is_some());
            let u = Update { status: Some("done".into()), at: times.then(now), ..Default::default() };
            f.board.update(id, &u)?;
            Ok(format!("{id} is done, and the OK is recorded as yours."))
        });
        if r.is_ok() {
            Tracker::new(&root, &path).mark_verified(&[id.to_string()]);
        }
        r
    }

    fn test_report(&mut self) -> Result<sdk::TestReport, String> {
        let (root, path) = self.place()?;
        let Some(res) = testresults::load(&root) else { return Err(sdk::NO_TESTS.into()) };
        let board = BoardFile::load(&path)?.board;
        let cov = coverage::load(&root);
        let feats = board.features();
        let mut rep = sdk::TestReport { ran_at: res.ran_at, ..Default::default() };
        let mut all: Vec<String> = Vec::new();
        for f in &feats {
            if !f.tests.is_empty() {
                let m = testresults::match_row(&f.tests, &res);
                rep.rows.push((f.id.clone(), sdk::TestSummary { listed: m.listed, passed: m.passed, failed: m.failed, skipped: m.skipped, not_run: m.not_run }));
                all.extend(f.tests.iter().cloned());
            }
            if let Some((c, t)) = cov.as_ref().and_then(|c| c.for_globs(&f.files)) {
                rep.row_coverage.push((f.id.clone(), (c * 100 / t.max(1)) as u32));
            }
        }
        rep.unlinked = testresults::unlinked(&all, &res);
        rep.coverage = cov.as_ref().and_then(|c| c.overall()).map(|p| p.round() as u32);
        Ok(rep)
    }

    /// The IDE that hosts the board runs the project's test or coverage command (it asks for the permission it asks for its own Board tab, and records the results
    /// the Tests view reads); with no IDE the sentence says where to start them.
    fn run_tests(&mut self, coverage: bool) -> Result<String, String> {
        self.hosted_only(if coverage { sdk::HostAct::RunCoverage } else { sdk::HostAct::RunTests }, IDE_RUNS_TESTS)
    }

    /// With the core's runner: its card (the exact line and the token). Nothing starts here. A read-only workspace is not even asked.
    fn plan_run(&mut self, coverage: bool) -> Result<Option<sdk::RunPlan>, String> {
        let Some(link) = self.runner.clone() else { return Ok(None) };
        if self.is_read_only() {
            return Err(READ_ONLY.into());
        }
        let (line, token) = link.plan(&self.workspace_name()?, kind_word(coverage))?;
        Ok(Some(sdk::RunPlan { line, token }))
    }

    /// The yes: the core starts the line the card showed, with the token, and the person is told how it ended (the core audits by name only).
    fn run_planned(&mut self, coverage: bool, plan: &sdk::RunPlan) -> Result<String, String> {
        let link = self.runner.clone().ok_or(IDE_RUNS_TESTS)?;
        let (code, text) = link.run(&self.workspace_name()?, kind_word(coverage), &plan.line, &plan.token)?;
        let what = if coverage { "The coverage command" } else { "The tests" };
        let last = text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").chars().take(200).collect::<String>();
        let head = if code == 0 { format!("{what} passed.") } else { format!("{what} failed (exit {code}).") };
        // KI-42400: what the run printed becomes the stored results (or the stored coverage) the Tests view reads, as the IDE's own run does
        let stored = match self.place() {
            Ok((root, _)) if coverage => match iyakki_shared::coverage::parse_any(&text, Some(&root)) {
                Some(mut c) => {
                    c.ran_at = now();
                    iyakki_shared::coverage::save(&root, &c);
                    "Coverage stored."
                }
                None => "The command printed no coverage report, so no coverage was stored.",
            },
            Ok((root, _)) => match iyakki_shared::testresults::record_run(&root, &text, "", now()) {
                Some(_) => "Results stored.",
                None => "The run printed no test results, so no test results were stored.",
            },
            Err(_) => "",
        };
        let head = if stored.is_empty() { head } else { format!("{head} {stored}") };
        Ok(if last.is_empty() { head } else { format!("{head} {last}") })
    }

    /// The no: the core is told, nothing starts.
    fn deny_run(&mut self, coverage: bool, plan: &sdk::RunPlan) -> Result<String, String> {
        let link = self.runner.clone().ok_or(IDE_RUNS_TESTS)?;
        link.deny(&self.workspace_name()?, kind_word(coverage), &plan.line, &plan.token)?;
        Ok("Nothing was run: you said no.".into())
    }

    fn agents(&mut self) -> Result<Vec<sdk::AgentInfo>, String> {
        let (root, _) = self.place()?;
        if let Some(cx) = &self.cx {
            sync_cloud(&*cx.extagent_facet(), &root, now());
        }
        Ok(assign::load(&root).agents.iter().map(|a| sdk::AgentInfo { key: a.key.clone(), name: a.name.clone(), engine: a.engine.clone(), state: a.state.key().to_string(), rows: a.rows.clone(), last: a.last.clone(), progress: a.progress }).collect())
    }

    /// The IDE that hosts the board starts the agents on the ready rows (its task manager, its permissions); with no IDE the sentence says where to start them.
    /// F-SDK-5950: a named agent (an id of [`CoreBoardPort::assign_targets`]) must be one that is installed and ready, and is handed the rows with their text,
    /// tests and files as the task; the IDE asks for nothing more here because the Board already asked the person.
    fn assign(&mut self, rows: &[String], agent: &str) -> Result<String, String> {
        if rows.is_empty() {
            return Err("Choose at least one row.".into());
        }
        // no agent named: the F-SDK-6201 path
        if agent.is_empty() {
        // F-SDK-6201: with no IDE hosting this board the agents start through the core's task manager (the same one the IDE's Tasks tab uses; its approvals, limits and audit apply)
        if self.is_read_only() {
            return Err(READ_ONLY.into());
        }
        let (root, file) = self.place()?;
        if super::board_host::lookup(&root).is_none() && self.cx.is_some() {
            let cx = self.cx.clone().ok_or(IDE_STARTS_AGENTS)?;
            if cx.session.policy.cli != iyakki_sec::policy::CliLevel::Full {
                return Err("Agents run commands in their own folder: your account needs the full command-line permission.".into());
            }
            let feats: Vec<(String, String)> = BoardFile::load(&file)?.board.features().iter().map(|f| (f.id.clone(), f.title.clone())).collect();
            let mgr = super::ide_tasks_run::shared_manager(&super::ide_port::CxIde(&cx), &root, &file, &self.workspace_name()?);
            let said = start_agents_through(mgr.as_ref(), &feats, rows)?;
            self.audit("board agents", &format!("started through the task manager on {} row(s)", rows.len().min(iyakki_shared::tasks::MAX_PER_CALL)));
            return Ok(said);
        }
        return self.hosted_only(sdk::HostAct::AssignReady(rows.to_vec()), IDE_STARTS_AGENTS);
        }
        match self.assign_targets().into_iter().find(|t| t.id == agent) {
            None => return Err(format!("There is no coding agent `{agent}` installed here.")),
            Some(t) if !t.ready => return Err(t.why),
            Some(_) => {}
        }
        // F-SDK-5950: the Copilot CLOUD agent needs no IDE: the core makes the issue on the person's private mirror
        if agent == iyakki_extagentx::COPILOT_CLOUD {
            if self.is_read_only() {
                return Err(READ_ONLY.into());
            }
            let (root, file) = self.place()?;
            let cx = self.cx.clone().ok_or("The board is not available now.")?;
            let said = cloud_assign_with(&*cx.extagent_facet(), &root, &file, rows, now())?;
            self.audit("board cloud agent", &format!("{} row(s) handed to the Copilot cloud agent", rows.len()));
            return Ok(said);
        }
        self.hosted_only(sdk::HostAct::AssignTo(rows.to_vec(), agent.to_string()), IDE_STARTS_AGENTS)
    }

    /// F-SDK-5950: the installed coding agents (the core's own list: Claude Code, GitHub Copilot, custom ones) and whether each can start. None without a core.
    fn assign_targets(&mut self) -> Vec<sdk::AssignTarget> {
        let Some(cx) = &self.cx else { return Vec::new() };
        cx.extagent_facet().assign_entries().into_iter().map(|e| sdk::AssignTarget { label: e.label.trim_end_matches(" (agent)").to_string(), ready: e.ready, why: if e.ready { String::new() } else { e.fix.clone() }, id: e.id }).collect()
    }

    /// The fleet's computers as chips (the same source the IDE's own Board tab reads); none without a core.
    fn members(&mut self) -> Vec<sdk::Member> {
        let Some(cx) = &self.cx else { return Vec::new() };
        (cx.fleet_members_src())().into_iter().map(|(label, up)| sdk::Member { label, up }).collect()
    }

    /// The IDE that hosts this project's board does the act (open a file, ask the assistant, ...); with no IDE the answer says so in words.
    fn hand_off(&mut self, act: &sdk::HostAct) -> Result<String, String> {
        self.hosted_only(act.clone(), sdk::NO_HOST)
    }

    /// One agent's panel, read from the assignment file the IDE and the agents write.
    fn agent_detail(&mut self, key: &str) -> Result<sdk::AgentDetail, String> {
        let (root, _) = self.place()?;
        let doc = assign::load(&root);
        let Some(a) = doc.get(key) else { return Err(format!("There is no agent {key}.")) };
        let shared = doc
            .conflicts
            .iter()
            .filter(|c| c.holder == a.key || c.other == a.key)
            .map(|c| {
                let other = if c.holder == a.key { c.other.clone() } else { c.holder.clone() };
                let chosen = match c.choice {
                    assign::Choice::Queue => c.holder.clone(),
                    assign::Choice::Continue => c.other.clone(),
                    assign::Choice::Pending => String::new(),
                };
                sdk::SharedFile { path: c.path.clone(), other, chosen }
            })
            .collect();
        Ok(sdk::AgentDetail {
            timeline: a.steps.iter().map(|s| format!("{} {}", s.kind.key(), s.text)).collect(),
            files: a.files.iter().map(|f| f.path.clone()).collect(),
            notes: a.notes.clone(),
            shared,
        })
    }

    /// Stop, pause, resume or message an agent. The one thing done alone: stopping an Autopilot (it leaves the request the run reads at the end of its step, as the
    /// IDE does); the rest is the IDE's task manager.
    fn agent_command(&mut self, key: &str, cmd: &sdk::AgentCmd) -> Result<String, String> {
        let (root, _) = self.place()?;
        if self.is_read_only() {
            return Err(READ_ONLY.into());
        }
        if key.starts_with(CLOUD_KEY) && assign::load(&root).get(key).is_some_and(|a| a.kind == "cloud") {
            let cx = self.cx.clone().ok_or("The board is not available now.")?;
            let said = cloud_command_with(&*cx.extagent_facet(), &root, key, cmd, now())?;
            self.audit("board cloud agent stop", key);
            return Ok(said);
        }
        if matches!(cmd, sdk::AgentCmd::Stop) && super::board_host::lookup(&root).is_none() && assign::load(&root).get(key).is_some_and(|a| a.kind == "autopilot") {
            assign::update(&root, |d| d.request_stop(key))?;
            self.audit("board agent stop", key);
            return Ok("Stopping the Autopilot at the end of its step. Resume it in the chat.".into());
        }
        // F-SDK-6202: a typed message to a RUNNING Autopilot without the IDE: it goes into the run's own queue file, which the run reads at the start of its next step
        if let sdk::AgentCmd::Message(t) = cmd {
            if super::board_host::lookup(&root).is_none() {
                let doc = assign::load(&root);
                let a = doc.get(key).ok_or_else(|| format!("There is no agent {key}."))?;
                if a.kind != "autopilot" || !a.state.active() {
                    return Err("Only an Autopilot that is running reads a message from here; a task agent takes it in the AI IDE's Tasks tab.".into());
                }
                iyakki_shared::runmsg::send(&root, key, t, now())?;
                self.audit("board agent message", &format!("{key} ({} characters)", t.chars().count()));
                return Ok("Sent. The Autopilot reads it at the start of its next step.".into());
            }
        }
        let act = match cmd {
            sdk::AgentCmd::Stop => sdk::HostAct::AgentCmd(key.into(), 's'),
            sdk::AgentCmd::Pause => sdk::HostAct::AgentCmd(key.into(), 'p'),
            sdk::AgentCmd::Resume => sdk::HostAct::AgentCmd(key.into(), 'r'),
            sdk::AgentCmd::Message(t) => sdk::HostAct::AgentMessage(key.into(), t.clone()),
        };
        self.hosted_only(act, sdk::NO_HOST)
    }

    /// The person's choice of whose change goes first in a file two agents touched; the file the agents read is changed, and the choice is logged.
    fn agent_choose(&mut self, key: &str, path: &str, first: &str) -> Result<String, String> {
        if self.is_read_only() {
            return Err(READ_ONLY.into());
        }
        let (root, _) = self.place()?;
        let doc = assign::load(&root);
        let Some(c) = doc.conflicts.iter().find(|c| c.path == path && (c.holder == key || c.other == key)).cloned() else { return Err(format!("No two agents touched {path}.")) };
        let choice = if first == c.holder {
            assign::Choice::Queue
        } else if first == c.other {
            assign::Choice::Continue
        } else {
            return Err(format!("Choose {} or {}.", c.holder, c.other));
        };
        assign::update(&root, |d| d.resolve_conflict(path, &c.other, choice));
        self.audit("board conflict", &format!("{path} {first}"));
        Ok(format!("{}'s change to {path} goes first.", first))
    }

    fn ready_policy(&mut self) -> String {
        // with an IDE hosting the board its own setting is the truth (it can change from its Tasks tab too); otherwise what this session last chose
        if let Some(word) = self.place().ok().and_then(|(root, _)| super::board_host::lookup(&root)).and_then(|l| l.policy()) {
            return word;
        }
        self.policy.clone()
    }

    /// What happens to rows that become ready is the IDE's task manager's setting; the port hands the choice to it.
    fn set_ready_policy(&mut self, policy: &str) -> Result<String, String> {
        let how = match policy {
            "ask" => "ask",
            "auto" => "on",
            "leave" => "off",
            _ => return Err("The policy is ask, auto or leave.".into()),
        };
        let said = self.hosted_only(sdk::HostAct::AutoAssign(how.into()), sdk::NO_HOST)?;
        self.policy = policy.to_string();
        Ok(said)
    }
}

impl CoreBoardPort {
    /// Queue `act` for the IDE that hosts this project's board; `none` is the sentence when there is no IDE. A read-only workspace runs and starts nothing.
    fn hosted_only(&mut self, act: sdk::HostAct, none: &str) -> Result<String, String> {
        let (root, _) = self.place()?;
        let Some(link) = super::board_host::lookup(&root) else { return Err(none.into()) };
        let runs_or_starts = matches!(act, sdk::HostAct::RunTests | sdk::HostAct::RunCoverage | sdk::HostAct::AssignReady(_) | sdk::HostAct::AssignTo(..) | sdk::HostAct::AutoAssign(_) | sdk::HostAct::AgentMessage(..))
            || matches!(act, sdk::HostAct::AgentCmd(_, c) if c != 'o');
        if self.is_read_only() && runs_or_starts {
            return Err(READ_ONLY.into());
        }
        link.push(act.clone());
        // opening a row is not an act worth a line of the audit log each time
        if !matches!(act, sdk::HostAct::Select(_)) {
            self.audit("board hand-off", &act.say());
        }
        Ok(act.say())
    }
}

/// The key prefix of the Copilot cloud agent's entries in the assignment file (the task book's ids).
const CLOUD_KEY: &str = "cc-";

fn cloud_astate(s: iyakki_extagentx::CloudState) -> assign::AState {
    use iyakki_extagentx::CloudState as C;
    match s {
        C::Queued | C::Working => assign::AState::Working,
        // a pull request waits for the person's review
        C::PrOpened => assign::AState::WaitingApproval,
        C::Done => assign::AState::Done,
        C::Failed => assign::AState::Failed,
        C::Stopped => assign::AState::Idle,
    }
}

/// F-SDK-5950: hand rows to the Copilot cloud agent through the core and show it as an agent of the board (key = the task's id, kind `cloud`).
/// The task text is the rows' own words (`Feature::task_text`); no file contents are sent from here.
fn cloud_assign_with(f: &dyn iyakki_agent_api::ExtAgentFacet, root: &std::path::Path, file: &std::path::Path, rows: &[String], now: i64) -> Result<String, String> {
    let board = BoardFile::load(file)?.board;
    let mut texts = Vec::new();
    let feats = board.features();
    for id in rows {
        let Some(feat) = feats.iter().find(|x| &x.id == id) else { return Err(format!("There is no row {id}.")) };
        texts.push(feat.task_text());
    }
    let t = f.cloud_assign(rows.to_vec(), texts.join("\n\n"), Vec::new())?;
    assign::update(root, |d| {
        d.register(&t.id, "cloud", iyakki_extagentx::COPILOT_CLOUD, rows, &t.issue_url, now);
        d.set_state(&t.id, cloud_astate(t.state), &t.line(now), now);
    });
    Ok(format!("Sent to the Copilot cloud agent: issue #{} on your private mirror. It works there and opens a pull request; nothing is merged for you. Follow it in the Agents view.", t.issue_number))
}

/// Bring the cloud tasks' state into the assignment file (the core looks at GitHub at most every 30 seconds per task).
fn sync_cloud(f: &dyn iyakki_agent_api::ExtAgentFacet, root: &std::path::Path, now: i64) {
    let known: Vec<String> = assign::load(root).agents.iter().filter(|a| a.kind == "cloud").map(|a| a.key.clone()).collect();
    for id in known {
        let Ok(t) = f.cloud_status(&id) else { continue };
        assign::update(root, |d| d.set_state(&id, cloud_astate(t.state), &t.line(now), now));
    }
}

fn cloud_command_with(f: &dyn iyakki_agent_api::ExtAgentFacet, root: &std::path::Path, key: &str, cmd: &sdk::AgentCmd, now: i64) -> Result<String, String> {
    match cmd {
        sdk::AgentCmd::Stop => {
            let said = f.cloud_stop(key)?;
            if let Ok(t) = f.cloud_status(key) {
                assign::update(root, |d| d.set_state(key, cloud_astate(t.state), &t.line(now), now));
            }
            Ok(said)
        }
        _ => Err("The Copilot cloud agent can only be stopped from here: pausing and messages go through the issue on GitHub.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F-SDK-5950: the two task texts (the SDK's row and the model's feature) are the same words, so every agent is told the same thing.
    #[test]
    fn the_task_text_of_a_row_and_of_a_feature_are_the_same_words() {
        let mut r = sdk::Row::new("F-X-1", "Print the receipt", "P1", "planned", "P2");
        r.notes = "see the till".into();
        r.tests = vec!["a::b".into(), "c::d".into()];
        r.files = vec!["src/x.rs".into()];
        r.criteria = vec!["It prints".into(), "It beeps".into()];
        let f = iyakki_shared::featureboard::Feature { id: r.id.clone(), title: r.title.clone(), phase: r.phase.clone(), status: r.status.clone(), priority: r.priority.clone(), progress: None, tests: r.tests.clone(), files: r.files.clone(), criteria: r.criteria.clone(), severity: String::new(), repro: String::new(), logs: vec![], found: String::new(), fix: String::new(), notes: r.notes.clone(), blockers_cell: String::new(), started: String::new(), finished: String::new(), depends_cell: String::new(), cells: vec![] };
        assert_eq!(r.task_text(), f.task_text());
        assert!(r.task_text().contains("Tests: a::b, c::d") && r.task_text().contains("Acceptance: It prints, It beeps"));
        // a row with nothing but a title is just the title
        let bare = sdk::Row::new("F-X-2", "Only a title", "P1", "planned", "P2");
        assert_eq!(bare.task_text(), "Row F-X-2: Only a title");
    }

    /// F-SDK-5950: handing a row to a named agent goes to the IDE as `AssignTo` only when that agent is one of the installed targets; with no core there are no
    /// targets, so a named agent is refused in words and nothing is pushed to the IDE.
    #[test]
    fn a_named_agent_that_is_not_installed_is_refused_and_nothing_reaches_the_ide() {
        let d = file("assign-named");
        let root = d.parent().unwrap().to_path_buf();
        let host = super::super::board_host::register(&root);
        let mut p = CoreBoardPort::with_file(d, false);
        assert!(p.assign_targets().is_empty(), "no core, no installed agents");
        let e = p.assign(&["F-A-01".to_string()], "copilot").unwrap_err();
        assert_eq!(e, "There is no coding agent `copilot` installed here.");
        assert!(host.link().take().is_empty());
        // an unnamed hand-off is unchanged
        p.assign(&["F-A-01".to_string()], "").unwrap();
        assert_eq!(host.link().take(), vec![sdk::HostAct::AssignReady(vec!["F-A-01".to_string()])]);
    }

    /// F-SDK-5950: a hand-written core for the cloud route: it records what it was asked and answers from a script.
    #[derive(Default)]
    struct CloudCore {
        seen: std::sync::Mutex<Vec<String>>,
        state: std::sync::Mutex<iyakki_extagentx::CloudState>,
    }

    impl iyakki_agent_api::ExtAgentFacet for CloudCore {
        fn cloud_assign(&self, rows: Vec<String>, text: String, files: Vec<(String, String)>) -> Result<iyakki_extagentx::CloudTask, String> {
            self.seen.lock().unwrap().push(format!("assign {} | {} | files {}", rows.join(","), text, files.len()));
            Ok(iyakki_extagentx::CloudTask { id: "cc-5".into(), rows, mirror: "o/r".into(), issue_number: 5, issue_url: "https://github.com/o/r/issues/5".into(), ..Default::default() })
        }
        fn cloud_status(&self, id: &str) -> Result<iyakki_extagentx::CloudTask, String> {
            let st = *self.state.lock().unwrap();
            let pr = (st == iyakki_extagentx::CloudState::PrOpened).then(|| iyakki_extagentx::CloudPr { number: 7, title: "T".into(), branch: "copilot/x".into(), ci: "passing".into(), additions: 4, deletions: 1, ..Default::default() });
            Ok(iyakki_extagentx::CloudTask { id: id.into(), issue_number: 5, state: st, pr, ..Default::default() })
        }
        fn cloud_stop(&self, id: &str) -> Result<String, String> {
            self.seen.lock().unwrap().push(format!("stop {id}"));
            *self.state.lock().unwrap() = iyakki_extagentx::CloudState::Stopped;
            Ok("Asked Copilot to stop.".into())
        }
    }

    #[test]
    fn handing_a_row_to_the_cloud_agent_sends_its_own_words_no_files_and_lists_it_as_an_agent() {
        let path = file("cloud-assign");
        let root = path.parent().unwrap().to_path_buf();
        let core = CloudCore::default();
        let said = cloud_assign_with(&core, &root, &path, &["F-A-01".to_string()], 100).unwrap();
        assert!(said.contains("issue #5") && said.contains("nothing is merged for you"), "{said}");
        let seen = core.seen.lock().unwrap().clone();
        assert_eq!(seen, vec!["assign F-A-01 | Row F-A-01: First | files 0".to_string()]);
        let mut p = CoreBoardPort::with_file(path.clone(), false);
        let a = p.agents().unwrap();
        assert_eq!((a.len(), a[0].key.as_str(), a[0].engine.as_str(), a[0].state.as_str()), (1, "cc-5", "copilot-cloud", "working"));
        assert_eq!(a[0].rows, vec!["F-A-01".to_string()]);
        // a row that is not on the board is refused before the core hears of it
        assert_eq!(cloud_assign_with(&core, &root, &path, &["F-NOPE-9".to_string()], 100).unwrap_err(), "There is no row F-NOPE-9.");
        assert_eq!(core.seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn the_cloud_tasks_state_comes_into_the_agents_list_and_a_pull_request_waits_for_review() {
        let path = file("cloud-sync");
        let root = path.parent().unwrap().to_path_buf();
        let core = CloudCore::default();
        cloud_assign_with(&core, &root, &path, &["F-A-01".to_string()], 100).unwrap();
        *core.state.lock().unwrap() = iyakki_extagentx::CloudState::PrOpened;
        sync_cloud(&core, &root, 200);
        let doc = assign::load(&root);
        let a = doc.get("cc-5").unwrap();
        assert_eq!(a.state, assign::AState::WaitingApproval);
        assert!(a.last.contains("PR opened") && a.last.contains("+4 -1"), "{}", a.last);
    }

    #[test]
    fn stop_goes_to_the_core_and_pause_is_said_in_words() {
        let path = file("cloud-stop");
        let root = path.parent().unwrap().to_path_buf();
        let core = CloudCore::default();
        cloud_assign_with(&core, &root, &path, &["F-A-01".to_string()], 100).unwrap();
        assert!(cloud_command_with(&core, &root, "cc-5", &sdk::AgentCmd::Pause, 110).unwrap_err().contains("can only be stopped"));
        assert_eq!(cloud_command_with(&core, &root, "cc-5", &sdk::AgentCmd::Stop, 120).unwrap(), "Asked Copilot to stop.");
        assert_eq!(assign::load(&root).get("cc-5").unwrap().state, assign::AState::Idle);
        assert!(core.seen.lock().unwrap().iter().any(|l| l == "stop cc-5"));
    }

    const FILE: &str = "# Board\n\n| ID | Feature | Phase | Status | Priority | Notes |\n|---|---|---|---|---|---|\n| F-A-01 | First | P1 | planned | P1 | |\n| F-A-02 | Second | P1 | done | P2 | shipped |\n";

    fn file(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("iyakki-board-sdk-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("FEATURES.md");
        std::fs::write(&p, FILE).unwrap();
        p
    }

    #[test]
    fn the_port_reads_the_rows_and_the_lanes_of_the_file() {
        let mut p = CoreBoardPort::with_file(file("read"), false);
        let s = p.read().unwrap();
        assert_eq!((s.name.as_str(), s.rows.len(), s.can_undo, s.read_only), ("FEATURES.md", 2, false, false));
        assert_eq!(s.rows[0].id, "F-A-01");
        assert_eq!(s.lanes[..3], ["planned", "partial", "done"]);
        assert!(s.totals.starts_with("2 rows"), "{}", s.totals);
    }

    #[test]
    fn a_move_writes_only_that_cell_keeps_a_backup_and_undo_brings_the_old_file_back() {
        let path = file("move");
        let mut p = CoreBoardPort::with_file(path.clone(), false);
        assert_eq!(p.move_row("F-A-01", "done", "").unwrap(), "F-A-01 moved to done.");
        let after = std::fs::read_to_string(&path).unwrap();
        assert!(after.contains("| F-A-01 | First | P1 | done | P1 |"), "{after}");
        assert!(p.read().unwrap().can_undo);
        p.undo().unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), FILE);
    }

    #[test]
    fn a_move_to_partial_needs_a_comment_and_writes_it_as_the_note() {
        let path = file("comment");
        let mut p = CoreBoardPort::with_file(path.clone(), false);
        assert_eq!(p.move_row("F-A-01", "partial", " ").unwrap_err(), sdk::NEEDS_COMMENT);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), FILE, "nothing is written for a refused move");
        p.move_row("F-A-01", "partial", "the page is drawn").unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().contains("| partial | P1 | the page is drawn |"));
    }

    #[test]
    fn a_read_only_workspace_refuses_every_write_and_says_so_on_the_snapshot() {
        let path = file("ro");
        let mut p = CoreBoardPort::with_file(path.clone(), true);
        assert!(p.read().unwrap().read_only);
        assert!(p.move_row("F-A-01", "done", "").unwrap_err().contains("read-only"));
        assert!(p.undo().unwrap_err().contains("read-only"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), FILE);
    }

    #[test]
    #[cfg(unix)]
    fn a_features_file_the_person_cannot_write_is_a_read_only_board_that_refuses_and_says_why() {
        // F-SDK-966: the shell port set read-only nowhere, so "read-only refused" could not be reached on a real workspace.
        use std::os::unix::fs::PermissionsExt;
        let path = file("ro-file");
        let mut p = CoreBoardPort::with_file(path.clone(), false);
        assert!(!p.read().unwrap().read_only);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o444)).unwrap();
        assert!(p.read().unwrap().read_only, "the snapshot says so, so the screen draws it");
        assert_eq!(p.move_row("F-A-01", "done", "").unwrap_err(), READ_ONLY);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), FILE);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(!p.read().unwrap().read_only, "writable again: the board is too");
    }

    #[test]
    fn an_ide_that_holds_the_workspace_read_only_makes_its_board_read_only() {
        let path = file("ro-ide");
        let root = path.parent().unwrap().to_path_buf();
        let host = super::super::board_host::register(&root);
        let mut p = CoreBoardPort::with_file(path.clone(), false);
        assert!(!p.read().unwrap().read_only);
        let v = p.version().unwrap();
        host.link().set_read_only(true);
        assert_ne!(p.version().unwrap(), v, "the version moves, so the open screen reads the board again");
        assert!(p.read().unwrap().read_only);
        assert_eq!(p.move_row("F-A-01", "done", "").unwrap_err(), READ_ONLY);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), FILE);
        host.link().set_read_only(false);
        assert!(p.move_row("F-A-01", "done", "").is_ok());
    }

    #[test]
    fn what_the_ide_says_about_an_agent_start_reaches_the_app_once_and_in_order() {
        let path = file("said");
        let root = path.parent().unwrap().to_path_buf();
        let mut p = CoreBoardPort::with_file(path, false);
        assert!(p.take_said().is_none(), "no IDE, nothing said");
        let host = super::super::board_host::register(&root);
        host.link().say("No agent was started: the limit is two.", false);
        host.link().say("Started 1 agent on the ready rows.", true);
        assert_eq!(p.take_said(), Some(("No agent was started: the limit is two.".to_string(), false)));
        assert_eq!(p.take_said(), Some(("Started 1 agent on the ready rows.".to_string(), true)));
        assert!(p.take_said().is_none());
    }

    #[test]
    fn an_unknown_row_a_missing_file_and_nothing_to_undo_are_said_in_words() {
        let path = file("words");
        let mut p = CoreBoardPort::with_file(path.clone(), false);
        assert_eq!(p.move_row("F-NOPE-01", "done", "").unwrap_err(), "There is no row F-NOPE-01.");
        assert_eq!(p.undo().unwrap_err(), "There is nothing to undo.");
        std::fs::remove_file(&path).unwrap();
        assert!(p.read().is_err());
    }

    #[test]
    fn the_signed_in_person_without_a_workspace_is_told_what_to_do() {
        let mut cx = crate::apps::tests::cx_with_admin_store("board-sdk-none");
        cx.session.user = "amy".into();
        let mut p = CoreBoardPort::new(&cx);
        assert!(p.read().unwrap_err().contains("features file"));
        cx.session.user = String::new();
        assert_eq!(CoreBoardPort::new(&cx).read().unwrap_err(), "Sign in to see your board.");
    }


    /// KI-45520: the Board of the AI IDE draws the rows of the workspace that is open, not those of the first workspace in the list that has a file; a workspace with
    /// no features file says so. The real port, a real registry of three workspaces and the real IDE seam (`IdePortMore::board_sdk_tile`).
    #[test]
    fn the_board_shows_the_open_workspace_and_says_so_when_it_has_no_features_file() {
        use crate::apps::sdk_apps::BoardSdkTile;
        use crate::apps::App;
        let mut cx = crate::apps::tests::cx_with_admin_store("board-sdk-two-ws");
        cx.session.user = "amy".into();
        let base = crate::apps::tests::temp_dir("board-sdk-ws");
        let (a, b, c) = (base.join("alpha"), base.join("beta"), base.join("empty"));
        for d in [&a, &b, &c] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(a.join("FEATURES.md"), FILE).unwrap();
        let one = "# Board\n\n| ID | Feature | Phase | Status | Priority | Notes |\n|---|---|---|---|---|---|\n| F-B-01 | Only here | P1 | partial | P1 | |\n";
        std::fs::write(b.join("FEATURES.md"), one).unwrap();
        let mut reg = Registry::load(cx.data_dir(), "amy");
        for (n, r) in [("alpha", &a), ("beta", &b), ("empty", &c)] {
            reg.add(n, r).unwrap();
        }
        let ids = |root: &std::path::Path| CoreBoardPort::for_workspace(&cx, root).read().map(|s| s.rows.iter().map(|r| r.id.clone()).collect::<Vec<_>>());
        assert_eq!(ids(&a).unwrap(), ["F-A-01", "F-A-02"]);
        assert_eq!(ids(&b).unwrap(), ["F-B-01"], "the second workspace is not drawn with the first one's rows");
        assert_eq!(ids(&b).unwrap(), ["F-B-01"], "and again after the switch back");
        assert_eq!(ids(&a).unwrap(), ["F-A-01", "F-A-02"]);
        let none = ids(&c).unwrap_err();
        assert!(none.contains("no features file"), "{none}");
        // the actions go to the open workspace's file too (the name the core's runner knows)
        assert_eq!(CoreBoardPort::for_workspace(&cx, &b).workspace_name().unwrap(), "beta");
        // the IDE seam hands the tile of the open workspace (with the person's choice on); the tile reads that workspace's file
        assert!(crate::apps::ide_port_more::IdePortMore::board_sdk_tile(&cx, &a).is_none(), "the usual Board tab until the person chooses");
        cx.core.app_data().set("amy", iyakki_shared::sdkapps::APP, crate::apps::board_host::CHOICE_KEY, "on");
        assert!(crate::apps::ide_port_more::IdePortMore::board_sdk_tile(&cx, &b).is_some());
        let shown = |root: &std::path::Path| -> (Vec<String>, Option<String>) {
            let mut s = BoardSdkTile::for_workspace(root);
            App::open_item(&mut s, "", &cx);
            (s.app().row_ids(), s.app().status().map(|(m, _)| m.clone()))
        };
        assert_eq!(shown(&a).0, ["F-A-01", "F-A-02"]);
        assert_eq!(shown(&b).0, ["F-B-01"]);
        let (rows, said) = shown(&c);
        assert!(rows.is_empty() && said.unwrap().contains("no features file"));
    }

    /// KI-48261: the header line carries the counts and the Impl and Test means of a file with an `Impl/Test` column.
    #[test]
    fn the_header_line_has_the_counts_and_the_impl_and_test_means() {
        let d = crate::apps::tests::temp_dir("board-sdk-totals");
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("FEATURES.md");
        std::fs::write(&p, "# B\n\n| ID | Feature | Phase | Status | Pri | Impl/Test | Manual | Tests | Notes |\n|---|---|---|---|---|---|---|---|---|\n| F-A-01 | A | P1 | done | P1 | 100/100 | none | | |\n| F-A-02 | B | P1 | partial | P1 | 60/20 | none | | |\n| F-A-03 | C | P1 | planned | P1 | 0/0 | none | | |\n| F-A-04 | D | P1 | deprecated | P1 | 0/0 | none | | |\n").unwrap();
        let s = CoreBoardPort::with_file(p, false).read().unwrap();
        assert_eq!(s.totals, "4 rows \u{b7} 1 done \u{b7} 1 partial \u{b7} 1 planned \u{b7} Impl 53% \u{b7} Test 40%");
        // a plain table keeps the share done
        let t = CoreBoardPort::with_file(file("totals-plain"), false).read().unwrap().totals;
        assert_eq!(t, "2 rows \u{b7} 1 done \u{b7} 0 partial \u{b7} 1 planned \u{b7} 50% done");
    }

    #[test]
    fn the_tile_is_named_board_and_shows_the_file_it_is_given() {
        use crate::apps::sdk_apps::BoardSdkTile;
        use crate::apps::App;
        let t = BoardSdkTile::new();
        assert_eq!(App::title(&t), "BOARD");
        assert_eq!(App::hint(&t), iyakki_app_board::HINT);
    }

    const DEPS_FILE: &str = "# Board\n\n| ID | Feature | Phase | Status | Priority | Progress | Tests | Files | Depends | Notes |\n|---|---|---|---|---|---|---|---|---|---|\n| F-A-01 | First | P1 | planned | P1 | 0% | one_test | src/a.rs | | |\n| F-A-02 | Second | P1 | review | P2 | 80% | | | F-A-01 | shipped |\n";

    fn deps_file(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("iyakki-board-sdk2-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("FEATURES.md");
        std::fs::write(&p, DEPS_FILE).unwrap();
        p
    }

    #[test]
    fn a_new_row_an_edit_and_a_delete_are_written_to_the_file_and_undo_brings_each_back() {
        let path = deps_file("write");
        let mut p = CoreBoardPort::with_file(path.clone(), false);
        assert_eq!(p.add(&sdk::NewRow { title: "Third".into(), area: "F-A".into(), phase: "P2".into(), priority: "P1".into() }).unwrap(), "Added F-A-03.");
        let after = std::fs::read_to_string(&path).unwrap();
        assert!(after.contains("| F-A-03 | Third | P2 | planned | P1 |"), "{after}");
        assert_eq!(p.add(&sdk::NewRow::default()).unwrap_err(), "A row needs a title.");
        let e = sdk::RowEdit { title: Some("Third one".into()), progress: Some(40), comment: Some("half".into()), ..Default::default() };
        assert_eq!(p.edit("F-A-03", &e).unwrap(), "Changed F-A-03.");
        let rows = p.read().unwrap().rows;
        let r = rows.iter().find(|r| r.id == "F-A-03").unwrap();
        assert_eq!((r.title.as_str(), r.progress, r.notes.as_str()), ("Third one", Some(40), "half"));
        assert_eq!(p.delete("F-A-03").unwrap(), "Deleted F-A-03.");
        assert!(!std::fs::read_to_string(&path).unwrap().contains("F-A-03"));
        p.undo().unwrap();
        assert!(std::fs::read_to_string(&path).unwrap().contains("F-A-03"), "the row is back");
        assert_eq!(p.delete("F-NOPE-01").unwrap_err(), "There is no row F-NOPE-01.");
    }

    #[test]
    fn an_edit_refuses_a_loop_an_unknown_row_and_a_progress_over_100_and_writes_nothing() {
        let path = deps_file("refuse");
        let mut p = CoreBoardPort::with_file(path.clone(), false);
        let e = sdk::RowEdit { depends: Some("F-A-02".into()), ..Default::default() };
        assert!(p.edit("F-A-01", &e).unwrap_err().contains("cycle"));
        let e = sdk::RowEdit { depends: Some("F-Z-09".into()), ..Default::default() };
        assert!(p.edit("F-A-01", &e).unwrap_err().contains("not a row"));
        let e = sdk::RowEdit { progress: Some(101), ..Default::default() };
        assert_eq!(p.edit("F-A-01", &e).unwrap_err(), "Progress is a number from 0 to 100.");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), DEPS_FILE);
    }

    #[test]
    fn the_persons_ok_on_a_row_in_review_makes_it_done_and_records_it_as_verified() {
        let path = deps_file("review");
        let root = path.parent().unwrap().to_path_buf();
        let mut p = CoreBoardPort::with_file(path.clone(), false);
        assert_eq!(p.mark_reviewed("F-A-01").unwrap_err(), "F-A-01 is not waiting for an OK.");
        assert!(p.mark_reviewed("F-A-02").unwrap().starts_with("F-A-02 is done"));
        assert!(std::fs::read_to_string(&path).unwrap().contains("| done |"));
        assert!(iyakki_shared::boardtrack::Tracker::new(&root, &path).is_verified("F-A-02"));
        let mut ro = CoreBoardPort::with_file(deps_file("review-ro"), true);
        assert!(ro.mark_reviewed("F-A-02").unwrap_err().contains("read-only"));
        assert!(ro.add(&sdk::NewRow { title: "x".into(), ..Default::default() }).unwrap_err().contains("read-only"));
    }

    #[test]
    fn a_file_written_by_another_program_changes_the_version_and_is_read_again() {
        let path = deps_file("version");
        let mut p = CoreBoardPort::with_file(path.clone(), false);
        let v0 = p.version().unwrap();
        assert_eq!(p.version().unwrap(), v0, "nothing changed, the same number");
        let text = std::fs::read_to_string(&path).unwrap().replace("| F-A-01 | First | P1 | planned |", "| F-A-01 | First | P1 | done |");
        std::fs::write(&path, format!("{text}| F-A-09 | Written elsewhere | P1 | planned | P2 | 0% | | | | |\n")).unwrap();
        assert_ne!(p.version().unwrap(), v0);
        let s = p.read().unwrap();
        assert_eq!(s.rows.len(), 3);
        assert_eq!(s.rows.iter().find(|r| r.id == "F-A-01").unwrap().status, "done");
        assert_eq!(s.rows.iter().find(|r| r.id == "F-A-02").unwrap().depends, "F-A-01");
    }

    #[test]
    fn the_test_report_maps_the_recorded_results_and_coverage_onto_the_rows() {
        use iyakki_shared::testresults::{Outcome, Results};
        let path = deps_file("report");
        let root = path.parent().unwrap().to_path_buf();
        let mut p = CoreBoardPort::with_file(path, false);
        assert_eq!(p.test_report().unwrap_err(), sdk::NO_TESTS);
        let mut res = Results { ran_at: 1_700_000_000, ..Default::default() };
        res.tests.insert("a::one_test".into(), Outcome::Pass);
        res.tests.insert("a::stray_test".into(), Outcome::Pass);
        iyakki_shared::testresults::save(&root, &res);
        let mut cov = iyakki_shared::coverage::Coverage { ran_at: 1_700_000_000, ..Default::default() };
        cov.files.insert("src/a.rs".into(), (30, 40));
        iyakki_shared::coverage::save(&root, &cov);
        let rep = p.test_report().unwrap();
        assert_eq!(rep.ran_at, 1_700_000_000);
        assert_eq!(rep.for_row("F-A-01").unwrap().passed, 1);
        assert_eq!(rep.coverage_of("F-A-01"), Some(75));
        assert_eq!(rep.coverage, Some(75));
        assert_eq!(rep.unlinked, ["a::stray_test"]);
    }

    #[test]
    fn the_agents_are_read_from_the_assignment_file_and_starting_one_or_a_test_run_is_the_ides_job() {
        let path = deps_file("agents");
        let root = path.parent().unwrap().to_path_buf();
        let mut p = CoreBoardPort::with_file(path, false);
        assert!(p.agents().unwrap().is_empty());
        iyakki_shared::assign::update(&root, |d| {
            d.register("k1", "task", "built-in (qwen)", &["F-A-01".to_string()], "", 1_700_000_000);
        });
        let a = p.agents().unwrap();
        assert_eq!((a.len(), a[0].rows.clone()), (1, vec!["F-A-01".to_string()]));
        assert_eq!(p.read().unwrap().rows.iter().find(|r| r.id == "F-A-01").unwrap().agent, a[0].name);
        assert!(p.run_tests(false).unwrap_err().contains("AI IDE"));
        assert!(p.assign(&["F-A-01".to_string()], "").unwrap_err().contains("AI IDE"));
        assert!(p.hand_off(&sdk::HostAct::Close).unwrap_err().contains("not inside the AI IDE"));
    }

    #[test]
    fn with_an_ide_hosting_the_board_a_hand_off_the_tests_and_the_agents_are_queued_for_it_and_without_one_each_says_where_to_go() {
        let path = deps_file("host");
        let root = path.parent().unwrap().to_path_buf();
        let mut p = CoreBoardPort::with_file(path.clone(), false);
        assert!(!p.read().unwrap().hosted, "no IDE hosts this board");
        for r in [p.hand_off(&sdk::HostAct::FullScreen), p.run_tests(true), p.assign(&["F-A-01".to_string()], "")] {
            assert!(r.unwrap_err().contains("AI IDE"));
        }
        let host = super::super::board_host::register(&root);
        assert!(p.read().unwrap().hosted);
        assert_eq!(p.hand_off(&sdk::HostAct::OpenFile("src/a.rs".into(), 7)).unwrap(), "Opened src/a.rs at line 7.");
        p.run_tests(false).unwrap();
        p.run_tests(true).unwrap();
        p.assign(&["F-A-01".to_string()], "").unwrap();
        assert!(p.assign(&[], "").unwrap_err().contains("at least one"));
        assert_eq!(host.link().take(), vec![sdk::HostAct::OpenFile("src/a.rs".into(), 7), sdk::HostAct::RunTests, sdk::HostAct::RunCoverage, sdk::HostAct::AssignReady(vec!["F-A-01".to_string()])]);
        // a read-only workspace runs and starts nothing, but it may still open a file
        let mut ro = CoreBoardPort::with_file(path, true);
        assert_eq!(ro.run_tests(false).unwrap_err(), READ_ONLY);
        assert_eq!(ro.assign(&["F-A-01".to_string()], "").unwrap_err(), READ_ONLY);
        assert!(ro.hand_off(&sdk::HostAct::Close).is_ok());
        drop(host);
        assert!(!p.read().unwrap().hosted, "the IDE went away");
    }

    fn two_agents(root: &std::path::Path) {
        use iyakki_shared::assign::StepKind;
        iyakki_shared::assign::update(root, |d| {
            d.register("k1", "autopilot", "built-in (qwen)", &["F-A-01".to_string()], "", 1_700_000_000);
            d.register("k2", "task", "built-in (qwen)", &["F-A-02".to_string()], "", 1_700_000_001);
            d.step("k1", StepKind::Tool, "ran the tests", 1_700_000_010);
            d.touch_file("k1", "src/a.rs", 3, 1, 1_700_000_020);
            d.touch_file("k2", "src/a.rs", 1, 0, 1_700_000_030);
        });
    }

    // F-SDK-6202: with an IDE hosting the board the policy the button shows is the IDE's current setting, not what this session last chose.
    // To remove: delete this test, `HostLink::policy`/`set_policy` and the line in `ready_policy`.
    #[test]
    fn the_policy_button_reads_the_ides_current_auto_assign_setting_and_falls_back_to_the_sessions_own_choice_without_one() {
        let path = file("policy");
        let root = path.parent().unwrap().to_path_buf();
        let mut p = CoreBoardPort::with_file(path, false);
        assert_eq!(p.ready_policy(), "ask", "no IDE, nothing chosen");
        let host = super::super::board_host::register(&root);
        assert_eq!(p.ready_policy(), "ask", "an IDE that has not said yet");
        host.link().set_policy("auto");
        assert_eq!(p.ready_policy(), "auto", "what the IDE says now");
        host.link().set_policy("leave");
        assert_eq!(p.ready_policy(), "leave");
    }

    #[test]
    fn an_agents_panel_is_read_from_the_assignment_file_with_its_timeline_files_and_shared_files() {
        let path = deps_file("panel");
        let root = path.parent().unwrap().to_path_buf();
        let mut p = CoreBoardPort::with_file(path, false);
        assert!(p.agent_detail("k1").unwrap_err().contains("no agent"));
        two_agents(&root);
        let d = p.agent_detail("k1").unwrap();
        assert_eq!(d.files, vec!["src/a.rs".to_string()]);
        assert!(d.timeline.iter().any(|s| s.contains("ran the tests")), "{:?}", d.timeline);
        assert_eq!(d.shared, vec![sdk::SharedFile { path: "src/a.rs".into(), other: "k2".into(), chosen: String::new() }]);
        let d2 = p.agent_detail("k2").unwrap();
        assert_eq!(d2.shared[0].other, "k1", "both agents of the pair show it, each with the other");
    }

    #[test]
    fn the_persons_choice_for_a_shared_file_is_written_and_a_bad_one_or_a_read_only_workspace_is_refused() {
        let path = deps_file("conflict");
        let root = path.parent().unwrap().to_path_buf();
        two_agents(&root);
        let mut p = CoreBoardPort::with_file(path.clone(), false);
        assert!(p.agent_choose("k1", "src/a.rs", "k9").unwrap_err().contains("k1 or k2"));
        assert!(p.agent_choose("k1", "src/none.rs", "k1").unwrap_err().contains("No two agents"));
        assert!(p.agent_choose("k1", "src/a.rs", "k1").unwrap().contains("goes first"));
        assert_eq!(p.agent_detail("k1").unwrap().shared[0].chosen, "k1");
        assert_eq!(p.agent_detail("k2").unwrap().shared[0].chosen, "k1");
        assert!(p.agent_choose("k2", "src/a.rs", "k2").unwrap().contains("goes first"));
        assert_eq!(p.agent_detail("k1").unwrap().shared[0].chosen, "k2");
        let mut ro = CoreBoardPort::with_file(path, true);
        assert_eq!(ro.agent_choose("k1", "src/a.rs", "k1").unwrap_err(), READ_ONLY);
    }

    #[test]
    fn stopping_an_autopilot_works_without_an_ide_and_the_other_controls_and_the_ready_policy_need_one() {
        use iyakki_ui_sdk::board::AgentCmd;
        let path = deps_file("stop");
        let root = path.parent().unwrap().to_path_buf();
        two_agents(&root);
        let mut p = CoreBoardPort::with_file(path.clone(), false);
        assert!(p.agent_command("k1", &AgentCmd::Stop).unwrap().contains("Stopping the Autopilot"));
        assert!(iyakki_shared::assign::load(&root).stop_asked("k1"), "the request the run reads at its next step");
        assert!(p.agent_command("k2", &AgentCmd::Stop).unwrap_err().contains("AI IDE"), "a task is the IDE's to stop");
        assert!(p.agent_command("k1", &AgentCmd::Pause).unwrap_err().contains("AI IDE"));
        assert!(p.set_ready_policy("auto").unwrap_err().contains("AI IDE"));
        assert_eq!(p.ready_policy(), "ask");
        let host = super::super::board_host::register(&root);
        p.agent_command("k2", &AgentCmd::Pause).unwrap();
        p.agent_command("k2", &AgentCmd::Resume).unwrap();
        p.agent_command("k2", &AgentCmd::Message("use the old API".into())).unwrap();
        p.set_ready_policy("auto").unwrap();
        assert_eq!(p.ready_policy(), "auto");
        p.set_ready_policy("leave").unwrap();
        assert!(p.set_ready_policy("never").unwrap_err().contains("ask, auto or leave"));
        assert_eq!(
            host.link().take(),
            vec![
                sdk::HostAct::AgentCmd("k2".into(), 'p'),
                sdk::HostAct::AgentCmd("k2".into(), 'r'),
                sdk::HostAct::AgentMessage("k2".into(), "use the old API".into()),
                sdk::HostAct::AutoAssign("on".into()),
                sdk::HostAct::AutoAssign("off".into()),
            ]
        );
        let mut ro = CoreBoardPort::with_file(path, true);
        assert_eq!(ro.agent_command("k1", &AgentCmd::Stop).unwrap_err(), READ_ONLY);
        assert_eq!(ro.set_ready_policy("auto").unwrap_err(), READ_ONLY);
    }

    #[test]
    fn in_a_writable_workspace_the_ide_gets_stop_and_resume_and_only_a_read_only_one_refuses_them() {
        use iyakki_ui_sdk::board::AgentCmd;
        let path = deps_file("stop-rw");
        let root = path.parent().unwrap().to_path_buf();
        two_agents(&root);
        let host = super::super::board_host::register(&root);
        let mut p = CoreBoardPort::with_file(path.clone(), false);
        assert_eq!(p.agent_command("k2", &AgentCmd::Stop).unwrap(), "Asked the IDE to stop the agent k2.", "a writable workspace is not refused as read-only");
        assert_eq!(p.hand_off(&sdk::HostAct::AgentCmd("k2".into(), 'r')).unwrap(), "Asked the IDE to resume the agent k2.");
        assert_eq!(host.link().take(), vec![sdk::HostAct::AgentCmd("k2".into(), 's'), sdk::HostAct::AgentCmd("k2".into(), 'r')]);
        let mut ro = CoreBoardPort::with_file(path, true);
        assert_eq!(ro.hand_off(&sdk::HostAct::AgentCmd("k2".into(), 's')).unwrap_err(), READ_ONLY);
        assert!(ro.hand_off(&sdk::HostAct::AgentCmd("k2".into(), 'o')).is_ok(), "opening the run of an agent only shows it");
        drop(host);
    }

    #[test]
    fn a_port_without_a_core_has_no_fleet_chips() {
        let mut p = CoreBoardPort::with_file(deps_file("members"), false);
        assert!(p.members().is_empty());
    }

    /// The repository's own FEATURES.md (3400+ rows): the repeat reads the app makes on its frame loop do not stall a frame, and the numbers are the file's (KI-45520).
    #[test]
    fn the_repos_own_features_file_loads_with_its_numbers_in_time() {
        let text = include_str!("../../../../FEATURES.md");
        let d = crate::apps::tests::temp_dir("board-real");
        std::fs::write(d.join("FEATURES.md"), text).unwrap();
        let mut p = CoreBoardPort::with_file(d.join("FEATURES.md"), false);
        let t = std::time::Instant::now();
        let s = p.read().unwrap();
        let cold = t.elapsed();
        let t = std::time::Instant::now();
        let again = p.read().unwrap();
        let took = t.elapsed();
        assert_eq!(again, s, "an unchanged file gives the same snapshot");
        let want = text.lines().filter(|l| l.starts_with("| F-")).count();
        assert_eq!(s.rows.len(), want);
        assert!(want > 2500);
        assert!(s.totals.starts_with(&format!("{want} rows \u{b7} ")) && s.totals.contains(" done \u{b7} ") && s.totals.contains("Impl ") && s.totals.contains("Test "), "{}", s.totals);
        // the first read parses the file (a debug build here, about a tenth of that in the release image); the polls after it must not stall a frame
        assert!(cold < std::time::Duration::from_millis(2000), "the first read took {cold:?}");
        assert!(took < std::time::Duration::from_millis(100), "a read of the unchanged file took {took:?}");
        // a changed file is read again
        std::fs::write(d.join("FEATURES.md"), text.replacen("\n| F-", "\n| F-ZZ-9999 | Added | P1 | planned | P1 | 0/0 | none | | |\n| F-", 1)).unwrap();
        assert_eq!(p.read().unwrap().rows.len(), want + 1);
    }
}
