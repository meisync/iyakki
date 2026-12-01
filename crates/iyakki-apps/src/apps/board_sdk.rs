//! BOARD on the UI SDK, the shell's side: the app's `BoardPort` over the features file of the person's first AI IDE workspace (the file the IDE's Board tab edits),
//! read with the board model and written atomically with a `.bak` (one step of undo): a move, a new row, an edit, a delete and the person's OK on a row in review.
//! The app is the crate `iyakki-app-board` (moved from the native tile `iyakki-tile-board`); the tile that carries it is `sdk_apps::BoardSdkTile`. BOARD is a tab of the
//! AI IDE, not an app of its own in the policy, so there is no person's choice under an id for it yet: the IDE keeps drawing its own Board tab (F-SDK-1220 plans the
//! move of that tab onto this app; the app's hand-off calls (open a file, ask the assistant, full screen, close) answer in words that there is no IDE here until then).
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

pub struct CoreBoardPort {
    cx: Option<AppCx>,
    fixed: Option<PathBuf>,
    read_only: bool,
}

impl CoreBoardPort {
    /// The port over the signed-in person's first workspace that has a features file.
    pub fn new(cx: &AppCx) -> CoreBoardPort {
        CoreBoardPort { cx: Some(cx.clone()), fixed: None, read_only: false }
    }

    /// The port over one features file (tests, and a caller that already knows the file).
    pub fn with_file(path: PathBuf, read_only: bool) -> CoreBoardPort {
        CoreBoardPort { cx: None, fixed: Some(path), read_only }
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
        if self.read_only {
            return Err(READ_ONLY.into());
        }
        let mut file = self.load()?;
        let said = f(&mut file)?;
        file.save().map_err(|e| format!("Could not save: {e}"))?;
        self.audit(what, detail);
        Ok(said)
    }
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
        let f = BoardFile::load(&path)?;
        let doc = assign::load(&root);
        let rows: Vec<sdk::Row> = f
            .board
            .features()
            .iter()
            .map(|x| {
                let mut r = row_of(x);
                if let Some((name, _)) = doc.assignee(&x.id) {
                    r.agent = name.to_string();
                }
                r
            })
            .collect();
        let name = f.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let totals = format!("{} rows \u{b7} {}% done", f.board.len(), f.board.percent_done());
        Ok(sdk::Snapshot { name, rows, lanes: lanes_of(&f.board), totals, read_only: self.read_only, can_undo: f.backup_path().is_file(), hosted: false })
    }

    fn move_row(&mut self, id: &str, status: &str, comment: &str) -> Result<String, String> {
        if self.read_only {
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
        if self.read_only {
            return Err(READ_ONLY.into());
        }
        let mut f = self.load()?;
        f.undo().map_err(|_| "There is nothing to undo.".to_string())?;
        self.audit("board.undo", &f.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
        Ok("Went back to the version before the last save.".into())
    }

    fn version(&mut self) -> Result<u64, String> {
        let p = self.path()?;
        Ok(featureboard::stamp_of(&p).map_or(0, |s| (s.mtime_ns as u64) ^ s.size.rotate_left(17)))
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

    fn run_tests(&mut self, _coverage: bool) -> Result<String, String> {
        Err(IDE_RUNS_TESTS.into())
    }

    fn agents(&mut self) -> Result<Vec<sdk::AgentInfo>, String> {
        let (root, _) = self.place()?;
        Ok(assign::load(&root).agents.iter().map(|a| sdk::AgentInfo { key: a.key.clone(), name: a.name.clone(), engine: a.engine.clone(), state: a.state.key().to_string(), rows: a.rows.clone(), last: a.last.clone(), progress: a.progress }).collect())
    }

    fn assign(&mut self, _rows: &[String], _agent: &str) -> Result<String, String> {
        Err(IDE_STARTS_AGENTS.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
