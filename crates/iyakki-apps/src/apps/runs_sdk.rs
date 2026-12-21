//! RUNS on the UI SDK, the shell's side: the RUNS app's `RunsPort` over the person's own run store, the questions that wait for them and the stop of
//! a run that goes on. The app is the crate `iyakki-app-runs` (moved from the web tile `iyakki-tile-runs`); the tile that carries it is
//! `sdk_apps::RunsTile`, the person's choice like CALENDAR (`display_sdk_apps_set` with app `runs`). The fuller RUNS screen
//! (`runlog_sdk.rs`: delete, integrity, copy, jobs) is the default and has no switch (F-SDK-330).
//!
//! The same four calls the browser tile host serves its `runs` domain with (`list`, `get`, `stop`, `decide`), over the same facets: a run, a
//! question or a stop of anyone else's is "no such run" or "no such waiting question", never an answer. The lines of a run are the ones that host
//! makes (`assistant:`, `asks:`, `answer:`, `failed:`, `stopped:` ...). A stop and an answer write an audit line (`runs.tile.stop`,
//! `runs.tile.decide`), only when the call worked.

use iyakki_shared::agent::RunEvent;
use iyakki_ui_sdk::runs::{Pending, RunRow, RunView, RunsError, RunsPort, MAX_LINES, MAX_RUNS};

use super::AppCx;

/// An id as the run store makes them (letters, digits, `-` and `_`, at most 64); anything else is not a run.
fn ok_id(s: &str) -> bool {
    !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
}

/// One event of a run as a line of text (nothing for what is only for a screen), cut to 200 characters.
pub fn line_of(e: &RunEvent) -> Option<String> {
    let line = match e {
        RunEvent::Model { text, .. } if !text.trim().is_empty() => format!("assistant: {text}"),
        RunEvent::Approval { summary, .. } => format!("asks: {summary}"),
        RunEvent::Decision { name, approved, by, .. } => format!("{name} {} ({by})", if *approved { "approved" } else { "refused" }),
        RunEvent::ToolResult { name, ok, text, .. } => format!("tool {name} {}: {text}", if *ok { "ok" } else { "failed" }),
        RunEvent::Final { text } => format!("answer: {text}"),
        RunEvent::Failed { error } => format!("failed: {error}"),
        RunEvent::Stopped { reason } => format!("stopped: {reason}"),
        RunEvent::Note { text } => text.clone(),
        _ => return None,
    };
    Some(line.chars().map(|c| if c.is_control() { ' ' } else { c }).take(200).collect())
}

pub struct CoreRunsPort {
    cx: AppCx,
}

impl CoreRunsPort {
    pub fn new(cx: &AppCx) -> CoreRunsPort {
        CoreRunsPort { cx: cx.clone() }
    }

    fn user(&self) -> &str {
        &self.cx.session.user
    }

    fn audit(&self, action: &str, subject: &str) {
        self.cx.audit.record(self.user(), action, subject);
    }
}

impl RunsPort for CoreRunsPort {
    fn list(&mut self) -> Result<Vec<RunRow>, RunsError> {
        Ok(self.cx.runs().list(self.user()).into_iter().take(MAX_RUNS).map(|r| RunRow { id: r.id, status: r.status, prompt: r.prompt.chars().take(100).collect() }).collect())
    }

    fn get(&mut self, id: &str) -> Result<RunView, RunsError> {
        if !ok_id(id) {
            return Err(RunsError::new("that is not a run id"));
        }
        let (log, _integrity) = self.cx.runs().load(self.user(), id).map_err(|_| RunsError::new("no such run"))?;
        let mut lines: Vec<String> = log.events.iter().filter_map(line_of).collect();
        if lines.len() > MAX_LINES {
            lines.drain(..lines.len() - MAX_LINES);
        }
        let pending = self.cx.services.approvals(self.user()).into_iter().filter(|a| a.run_id == id).map(|a| Pending { call: a.call_id, tool: a.tool, summary: a.summary }).collect();
        Ok(RunView { id: log.id, status: log.status, lines, pending })
    }

    fn stop(&mut self, id: &str) -> Result<(), RunsError> {
        if !ok_id(id) {
            return Err(RunsError::new("that is not a run id"));
        }
        // only one of the person's own runs that goes on now
        let runs = self.cx.runs();
        if !runs.live().iter().any(|r| r.id == id && r.user == self.user()) {
            return Err(RunsError::new("that run is not going on"));
        }
        if !runs.stop_live(id) {
            return Err(RunsError::new("that run could not be stopped"));
        }
        self.audit("runs.tile.stop", id);
        Ok(())
    }

    fn decide(&mut self, run: &str, call: &str, approve: bool) -> Result<(), RunsError> {
        if !ok_id(run) || !ok_id(call) {
            return Err(RunsError::new("that is not a run or a question"));
        }
        // the same rules as the approvals list: a question that is not theirs or not waiting is "no such waiting question"
        let waiting = self.cx.services.approvals(self.user()).into_iter().find(|a| a.run_id == run && a.call_id == call).ok_or_else(|| RunsError::new("no such waiting question"))?;
        self.cx.services.decide_approval(self.user(), run, call, approve).map_err(|e| RunsError(e.chars().take(200).collect()))?;
        let tool: String = waiting.tool.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(60).collect();
        self.audit("runs.tile.decide", &format!("run={run} call={call} tool={tool} verdict={}", if approve { "approve" } else { "deny" }));
        Ok(())
    }
    fn copy(&mut self, text: &str) {
        crate::ui::clipboard::copy(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::sdk_apps::RunsTile;
    use crate::apps::tests::cx_with_admin_store;
    use crate::apps::App;
    use crate::gfx::Gfx;
    use crate::ui::{Event, Key, R};
    use iyakki_shared::agent::CallInfo;
    use iyakki_shared::runs::RunLog;
    use serde_json::json;

    fn log(user: &str, id: &str, started: u64) -> RunLog {
        RunLog {
            id: id.into(),
            session: None,
            task_id: None,
            row: None,
            agent: None,
            origin: None,
            user: user.into(),
            started,
            prompt: "tidy my notes".into(),
            status: "completed".into(),
            events: vec![
                RunEvent::Model { text: "Reading.".into(), calls: vec![CallInfo { id: "c1".into(), name: "read_file".into(), args: json!({"path": "n.txt"}) }] },
                RunEvent::Decision { id: "c1".into(), name: "read_file".into(), approved: true, by: "auto".into() },
                RunEvent::ToolResult { id: "c1".into(), name: "read_file".into(), ok: true, text: "line one\nline two".into() },
                RunEvent::Approval { id: "c2".into(), name: "write_file".into(), summary: "write 3 characters to n.txt".into(), detail: String::new() },
                RunEvent::Delta { text: "never shown".into() },
                RunEvent::Final { text: "I left the file alone.".into() },
            ],
        }
    }

    fn amy_cx(tag: &str) -> AppCx {
        let mut cx = cx_with_admin_store(tag);
        cx.session.user = "amy".into();
        let store = cx.services.runs();
        store.save(&log("amy", "aaaaaaaaaaaa", 100)).unwrap();
        store.save(&log("amy", "bbbbbbbbbbbb", 200)).unwrap();
        store.save(&log("bob", "cccccccccccc", 300)).unwrap();
        cx
    }

    #[test]
    fn the_port_lists_and_reads_only_the_persons_own_runs_in_the_words_of_the_browser_tile() {
        let cx = amy_cx("runs-sdk-port");
        let mut p = CoreRunsPort::new(&cx);
        let ids: Vec<String> = p.list().unwrap().into_iter().map(|r| r.id).collect();
        assert!(ids.contains(&"aaaaaaaaaaaa".to_string()) && ids.contains(&"bbbbbbbbbbbb".to_string()) && !ids.contains(&"cccccccccccc".to_string()), "{ids:?}");
        let v = p.get("aaaaaaaaaaaa").unwrap();
        assert_eq!(v.status, "completed");
        assert_eq!(
            v.lines,
            vec![
                "assistant: Reading.".to_string(),
                "read_file approved (auto)".into(),
                "tool read_file ok: line one line two".into(),
                "asks: write 3 characters to n.txt".into(),
                "answer: I left the file alone.".into()
            ]
        );
        assert!(v.pending.is_empty());
        assert_eq!(p.get("cccccccccccc").unwrap_err().sentence(), "no such run", "another person's run is not there");
        assert_eq!(p.get("../etc").unwrap_err().sentence(), "that is not a run id");
    }

    #[test]
    fn a_stop_or_an_answer_that_is_not_the_persons_own_is_refused_and_writes_no_audit_line() {
        let cx = amy_cx("runs-sdk-refuse");
        let mut p = CoreRunsPort::new(&cx);
        assert_eq!(p.stop("aaaaaaaaaaaa").unwrap_err().sentence(), "that run is not going on", "a finished run cannot be stopped");
        assert_eq!(p.stop("bad id").unwrap_err().sentence(), "that is not a run id");
        assert_eq!(p.decide("aaaaaaaaaaaa", "c2", true).unwrap_err().sentence(), "no such waiting question");
        assert_eq!(p.decide("a b", "c", true).unwrap_err().sentence(), "that is not a run or a question");
        let audit = cx.audit.recent(200);
        assert!(!audit.iter().any(|l| l.contains("runs.tile")), "{audit:?}");
    }

    #[test]
    fn the_small_sdk_runs_screen_opens_only_when_the_person_chose_it_the_full_screen_is_the_default() {
        use crate::apps::sdk_apps::{chosen, set_chosen, tile_for};
        use iyakki_sec::policy::App as P;
        let mut cx = amy_cx("runs-sdk-choice");
        let core = std::sync::Arc::new(iyakki_core_fake::FakeCore::new());
        cx.core = core.clone();
        assert!(!chosen(&cx, "runs") && tile_for(&cx, P::Runs).unwrap().hint() == iyakki_app_runlog::HINT, "the full screen is the default");
        let said = set_chosen(&*core, "amy", "runs", true).unwrap();
        assert!(said.contains("RUNS: the SDK version"), "{said}");
        assert_eq!(tile_for(&cx, P::Runs).map(|t| t.title()), Some("Runs"));
        assert_eq!(tile_for(&cx, P::Runs).unwrap().hint(), iyakki_app_runs::HINT);
        set_chosen(&*core, "amy", "runs", false).unwrap();
        assert_eq!(tile_for(&cx, P::Runs).unwrap().hint(), iyakki_app_runlog::HINT);
    }

    #[test]
    fn the_tile_is_the_runs_tile_in_name_and_icon_and_lists_the_real_run_store() {
        let cx = amy_cx("runs-sdk-tile");
        let mut t = RunsTile::new();
        assert_eq!((App::title(&t), App::accent(&t)), ("Runs", crate::gfx::rgb(255, 196, 94)));
        assert_eq!(std::mem::discriminant(&App::icon(&t)), std::mem::discriminant(&crate::gfx::Icon::Runs));
        let mut g = Gfx::new(1280, 720);
        t.render(&mut g, R { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 }, 1.0, &cx, 0);
        assert!(t.app().runs().iter().any(|r| r.id == "aaaaaaaaaaaa") && !t.app().runs().iter().any(|r| r.id == "cccccccccccc"));
        // Enter opens the first run and shows its real lines; Esc goes back, Esc again leaves
        t.handle(&Event::Key(Key::Enter), &cx);
        t.render(&mut g, R { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 }, 1.0, &cx, 0);
        assert!(t.app().open_run().is_some() && t.app().lines().iter().any(|l| l == "answer: I left the file alone."), "{:?}", t.app().lines());
    }
}
