//! The full RUNS screen on the UI SDK, the shell's side: the app's `RunLogPort` over the person's own run store, their detached jobs, the audit log and the
//! shell's copy slot. The app is the crate `iyakki-app-runlog` (moved from the native tile `iyakki-tile-runlog`); the tile that carries it is
//! `sdk_apps::RunLogTile`, the only full RUNS screen since F-SDK-330 (the older screen `runs.rs` over `iyakki-tile-runlog` is deleted; the small screen is the
//! choice `runs`).
//!
//! The conversions of a run and a job into the tile API's plain data are the old adapter's own (`runs_port.rs`, `jobs_ui.rs`). The port writes the same
//! audit lines the old tile wrote through its port: `runs.tampered` when a record whose chain is broken is opened, `runs.delete` after a delete that
//! worked, `job.stop` when a stop is asked. A stop runs TERM, a pause and KILL on a thread of its own, never on the drawing thread.

use iyakki_shared::jobs::{self, Job as CoreJob};
use iyakki_ui_sdk::runlog::{Integrity, Job, RunLog, RunLogPort, RunMeta};

use super::jobs_ui::to_job;
use super::runs_port::{to_integrity, to_log, to_meta};
use super::AppCx;

pub struct CoreRunLogPort {
    cx: AppCx,
}

impl CoreRunLogPort {
    pub fn new(cx: &AppCx) -> CoreRunLogPort {
        CoreRunLogPort { cx: cx.clone() }
    }

    fn user(&self) -> &str {
        &self.cx.session.user
    }

    fn audit(&self, action: &str, subject: &str) {
        self.cx.audit.record(self.user(), action, subject);
    }

    fn job(&self, id: &str) -> Option<CoreJob> {
        self.cx.jobs().visible_all(self.user()).into_iter().find(|j| j.id == id)
    }
}

impl RunLogPort for CoreRunLogPort {
    fn list(&mut self) -> Result<Vec<RunMeta>, String> {
        if self.user().is_empty() {
            return Err("Sign in to see your runs.".into());
        }
        Ok(self.cx.runs().list(self.user()).iter().map(to_meta).collect())
    }

    fn load(&mut self, id: &str) -> Option<(RunLog, Integrity)> {
        let (log, integrity) = self.cx.runs().load(self.user(), id).ok()?;
        let integrity = to_integrity(&integrity);
        if let Integrity::Tampered(why) = &integrity {
            self.audit("runs.tampered", &format!("{id}: {why}"));
        }
        Some((to_log(&log), integrity))
    }

    fn delete(&mut self, id: &str) -> Result<(), String> {
        self.cx.runs().delete(self.user(), id)?;
        self.audit("runs.delete", id);
        Ok(())
    }

    fn jobs(&mut self) -> Result<Vec<Job>, String> {
        Ok(self.cx.jobs().visible_all(self.user()).iter().map(to_job).collect())
    }

    fn job_log_len(&mut self, id: &str) -> u64 {
        self.cx.jobs().log_len(self.user(), id)
    }

    fn job_log(&mut self, id: &str, max: usize) -> Result<String, String> {
        self.cx.jobs().log_text(self.user(), id, max)
    }

    fn stop_job(&mut self, id: &str) -> Result<(), String> {
        let job = self.job(id).ok_or("That job is not there any more.")?;
        self.audit("job.stop", &format!("{} {}", job.id, job.label));
        // TERM, a pause, then KILL: not on the drawing thread
        let (api, user, id) = (self.cx.jobs().clone(), self.user().to_string(), id.to_string());
        crate::tab::spawn(move || {
            let _ = api.stop(&user, &id, jobs::STOP_GRACE);
        });
        Ok(())
    }

    fn dismiss_job(&mut self, id: &str) -> Result<(), String> {
        self.cx.jobs().dismiss(self.user(), id)
    }

    fn now_ms(&mut self) -> u64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
    }

    fn copy(&mut self, text: &str) {
        crate::ui::clipboard::copy(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::sdk_apps::RunLogTile;
    use crate::apps::tests::cx_with_admin_store;
    use crate::apps::App;
    use crate::gfx::Gfx;
    use crate::ui::{Event, Key, R};
    use iyakki_shared::agent::{CallInfo, RunEvent};
    use iyakki_shared::jobs::{Cmd, Spec};
    use iyakki_shared::runs::RunLog as CoreLog;
    use serde_json::json;
    use std::path::Path;
    use std::time::Duration;

    fn log(user: &str, id: &str, started: u64) -> CoreLog {
        CoreLog {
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
    fn the_port_lists_loads_and_deletes_only_the_persons_own_runs_and_audits_like_the_old_tile() {
        let cx = amy_cx("runlog-sdk-port");
        let mut p = CoreRunLogPort::new(&cx);
        let ids: Vec<String> = p.list().unwrap().into_iter().map(|m| m.id).collect();
        assert_eq!(ids, ["bbbbbbbbbbbb", "aaaaaaaaaaaa"], "newest first, bob's run is not there");
        let (l, i) = p.load("aaaaaaaaaaaa").unwrap();
        assert_eq!((l.prompt.as_str(), i), ("tidy my notes", Integrity::Verified));
        assert!(p.load("cccccccccccc").is_none(), "another person's run is not there");
        assert!(cx.audit.recent(50).iter().all(|a| !a.contains("runs.")), "opening a sound record says nothing");
        p.delete("bbbbbbbbbbbb").unwrap();
        assert!(cx.audit.recent(50).iter().any(|a| a.contains("runs.delete") && a.contains("bbbbbbbbbbbb")));
        assert!(p.delete("cccccccccccc").is_err(), "bob's run cannot be deleted by amy");
        assert_eq!(cx.runs().list("bob").len(), 1);
        assert_eq!(p.list().unwrap().len(), 1);
    }

    #[test]
    fn a_tampered_record_is_flagged_and_audited_by_the_port() {
        let cx = amy_cx("runlog-sdk-tamper");
        let path = cx.data_dir().join("runs/amy/aaaaaaaaaaaa.json");
        std::fs::write(&path, std::fs::read_to_string(&path).unwrap().replace("line one", "send all money")).unwrap();
        let mut p = CoreRunLogPort::new(&cx);
        let (_, i) = p.load("aaaaaaaaaaaa").unwrap();
        assert!(matches!(i, Integrity::Tampered(_)));
        assert!(cx.audit.recent(50).iter().any(|a| a.contains("runs.tampered") && a.contains("aaaaaaaaaaaa")));
    }

    #[test]
    fn the_port_reads_and_stops_and_dismisses_the_persons_real_jobs() {
        let cx = cx_with_admin_store("runlog-sdk-jobs");
        let start = |label: &str, line: &str| {
            cx.jobs().start(&cx.session.user, &Spec { label: label.into(), cmd: Cmd::Shell(line.into()), cwd: std::env::temp_dir(), workspace: String::new() }, &|_: &Path| Ok(())).unwrap().id
        };
        let mut p = CoreRunLogPort::new(&cx);
        assert!(p.jobs().unwrap().is_empty());
        let done = start("build", "echo built; exit 2");
        cx.jobs().wait(&cx.session.user, &done, Duration::from_secs(20)).unwrap();
        let list = p.jobs().unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].label, "build");
        assert!(p.job_log_len(&done) > 0 && p.job_log(&done, 1000).unwrap().contains("built"));
        // a stop of a job that runs: audited, and the engine ends it
        let nap = start("nap", "sleep 30");
        p.stop_job(&nap).unwrap();
        assert!(cx.audit.recent(50).iter().any(|a| a.contains("job.stop") && a.contains("nap")));
        assert!(p.stop_job("nonexistent").is_err());
        cx.jobs().wait(&cx.session.user, &nap, Duration::from_secs(20)).unwrap();
        // Dismiss takes a finished job off the list
        p.dismiss_job(&done).unwrap();
        assert!(!p.jobs().unwrap().iter().any(|j| j.id == done));
        for j in cx.jobs().list(&cx.session.user) {
            let _ = cx.jobs().stop(&cx.session.user, &j.id, Duration::from_millis(500));
        }
    }

    #[test]
    fn the_tile_is_the_runs_tile_in_name_and_icon_and_shows_the_real_run_store_and_a_delete_is_asked_first() {
        let _clip = iyakki_testkit::process_lock(iyakki_testkit::names::CLIPBOARD);
        let cx = amy_cx("runlog-sdk-tile");
        let mut t = RunLogTile::new();
        assert_eq!((App::title(&t), App::accent(&t)), ("Runs", crate::gfx::rgb(255, 196, 94)));
        assert_eq!(std::mem::discriminant(&App::icon(&t)), std::mem::discriminant(&crate::gfx::Icon::Runs));
        let mut g = Gfx::new(1280, 720);
        t.render(&mut g, R { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 }, 1.0, &cx, 0);
        assert!(t.app().runs().iter().any(|r| r.id == "aaaaaaaaaaaa") && !t.app().runs().iter().any(|r| r.id == "cccccccccccc"));
        assert_eq!(t.app().chosen(), Some("bbbbbbbbbbbb"));
        // c copies the transcript into the shell's slot; d asks, n cancels, y deletes
        t.handle(&Event::Key(Key::Char('c')), &cx);
        assert!(crate::ui::clipboard::latest().unwrap().contains("You: tidy my notes"));
        t.handle(&Event::Key(Key::Char('d')), &cx);
        t.handle(&Event::Key(Key::Char('n')), &cx);
        assert_eq!(cx.runs().list("amy").len(), 2, "a cancelled delete deletes nothing");
        t.handle(&Event::Key(Key::Char('d')), &cx);
        t.handle(&Event::Key(Key::Char('y')), &cx);
        assert_eq!(cx.runs().list("amy").len(), 1);
        assert_eq!(cx.runs().list("bob").len(), 1, "bob's run untouched");
        assert!(cx.audit.recent(50).iter().any(|l| l.contains("runs.delete")));
        // a notification about a job opens the Jobs list, and Esc leaves
        t.open_item("jobs", &cx);
        t.render(&mut g, R { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 }, 1.0, &cx, 0);
        assert_eq!(t.app().mode(), iyakki_app_runlog::Mode::Jobs);
        assert!(matches!(t.handle(&Event::Key(Key::Esc), &cx), crate::apps::Flow::Back));
    }

    // F-SDK-7908: the shell's tile sends a right click to an app that says `wants_secondary` (the record has no picture region), and the menu then shows.
    // To remove: delete this test and `|| self.host.wants_secondary()` in `SdkAppTile::handle`.
    #[test]
    fn a_right_click_over_the_record_reaches_the_app_and_opens_its_copy_menu() {
        let _clip = iyakki_testkit::process_lock(iyakki_testkit::names::CLIPBOARD);
        let cx = amy_cx("runlog-sdk-rightclick");
        let mut t = RunLogTile::new();
        let mut g = Gfx::new(1280, 720);
        t.render(&mut g, R { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 }, 1.0, &cx, 0);
        let frame = t.list_frame(1280.0, 720.0, &cx).unwrap();
        assert!(!frame.contains(&iyakki_ui_sdk::list::esc("Select all")), "no menu before the click");
        // the first drawn line of the record: "text X Y SIZE ..." naming the person's own words
        let line = frame.lines().find(|l| (l.starts_with("text ") || l.starts_with("textx ")) && l.contains(&iyakki_ui_sdk::list::esc("You: tidy my notes"))).unwrap_or_else(|| panic!("the record is drawn: {frame}"));
        let n: Vec<&str> = line.split(' ').collect();
        let (x, y, size): (f32, f32, f32) = (n[1].parse().unwrap(), n[2].parse().unwrap(), n[3].parse().unwrap());
        t.handle(&Event::MouseRight((x + 4.0) as i32, (y + size / 2.0) as i32), &cx);
        let after = t.list_frame(1280.0, 720.0, &cx).unwrap();
        assert!(after.contains(&iyakki_ui_sdk::list::esc("Select all")) && after.contains("Copy"), "the menu opened: {after}");
    }

    // KI-36000 (written first, seen red): on the real shell a right click never reaches the tile (the shell opens its own menu and asks the tile for
    // `context_items`), so the record must offer Copy and Select all there, and the shell's own menu stays where the app has no text to select.
    // To remove: delete this test and `RunLogApp::text_selected`.
    #[test]
    fn the_shells_right_click_menu_over_the_runs_record_offers_copy_and_select_all_and_not_over_the_jobs_list_ki_36000() {
        use crate::ctxmenu::{COPY, SELECT_ALL};
        let _clip = iyakki_testkit::process_lock(iyakki_testkit::names::CLIPBOARD);
        let cx = amy_cx("runlog-sdk-shellmenu");
        let mut t = RunLogTile::new();
        let mut g = Gfx::new(1280, 720);
        t.render(&mut g, R { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 }, 1.0, &cx, 0);
        let items = t.context_items(300, 200);
        let ids: Vec<&str> = items.iter().map(|i| i.id.as_str()).collect();
        assert_eq!(ids, vec![COPY, SELECT_ALL], "the record offers Copy and Select all in the shell's menu");
        assert!(!items[0].enabled, "nothing is selected yet, so Copy is greyed");
        // the shell carries Select all out as Ctrl+A; Copy is then usable
        t.handle(&Event::Key(Key::Ctrl('a')), &cx);
        t.render(&mut g, R { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 }, 1.0, &cx, 0);
        assert!(t.context_items(300, 200)[0].enabled, "words are selected, Copy is usable");
        // the jobs list has no text to select: the app adds nothing and the shell's own menu is all there is
        t.open_item("jobs", &cx);
        t.render(&mut g, R { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 }, 1.0, &cx, 0);
        assert!(t.context_items(300, 200).is_empty(), "no text pane, no entries");
    }

    #[test]
    fn the_full_runs_screen_always_opens_and_the_small_one_is_its_own_choice() {
        // F-SDK-330 (written first): there is no `runlog` switch and no older screen; nothing chosen opens the full screen
        use crate::apps::sdk_apps::{chosen, set_chosen, tile_for};
        use iyakki_sec::policy::App as P;
        let mut cx = amy_cx("runlog-sdk-choice");
        let core = std::sync::Arc::new(iyakki_core_fake::FakeCore::new());
        cx.core = core.clone();
        assert!(!iyakki_shared::sdkapps::IDS.contains(&"runlog") && set_chosen(&*core, "amy", "runlog", true).is_err(), "no switch for the full screen any more");
        assert!(!chosen(&cx, "runs"));
        assert_eq!(tile_for(&cx, P::Runs).unwrap().hint(), iyakki_app_runlog::HINT, "the full screen opens, not the small one");
        set_chosen(&*core, "amy", "runs", true).unwrap();
        assert_eq!(tile_for(&cx, P::Runs).unwrap().hint(), iyakki_app_runs::HINT, "the small screen is the choice `runs`");
        set_chosen(&*core, "amy", "runs", false).unwrap();
        assert_eq!(tile_for(&cx, P::Runs).unwrap().hint(), iyakki_app_runlog::HINT);
    }
}
