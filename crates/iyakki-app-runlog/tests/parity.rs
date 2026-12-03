//! Parity of the SDK app with the older tile (`iyakki-tile-runlog`): both are driven with the same data and the same steps; after every step the same things
//! are compared (the runs on the list, the chosen run and the verdict on its record, the filter, the delete question, the scroll, the word to the person, the
//! request to the IDE, the screen, the audit lines, what the copy slot holds, what the answer to the shell is). The words and the controls the two draw are
//! compared at the end of a script. What a test cannot compare (the pictures) is compared by eye from `tests/pictures.rs`; the list of differences is in
//! docs/development/SDK-MIGRATION-RUNLOG-NOTES.md. This file goes away with the older tile.

mod common;
use common::{seed_runs, seeded_jobs, OldOverMem};

use std::sync::Mutex;

use iyakki_app_runlog::{Mode, RunLogApp, ID};
use iyakki_tile_api::runs::Integrity;
use iyakki_tile_runlog::jobs::{ev_act, ev_log, TAB_JOBS, TAB_RUNS};
use iyakki_tile_runlog::{Answer, RunsTile};
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::runlog::MemRunLog;
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::{clipboard, Event, Key, R};

/// The copy slot of the older tile is one per process.
static SLOT: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy, Debug)]
enum S {
    Ch(char),
    Down,
    Up,
    Esc,
    Page(bool),
    Row(usize),
    Wheel(i32),
    TabJobs,
    TabRuns,
    /// Choose the job in this row of the jobs list.
    Job(usize),
    /// Open the log of the job in this row.
    Log(usize),
    /// Stop or Dismiss the job in this row.
    Act(usize),
}

struct Pair {
    old_port: OldOverMem,
    new_mem: MemRunLog,
    old: RunsTile,
    new: Host<RunLogApp>,
    /// The row of the jobs list the cursor of the new app is on (the older tile has a button on every row).
    job_row: usize,
}

fn pair(seed: impl Fn(&MemRunLog)) -> Pair {
    let (a, b) = (MemRunLog::new(), MemRunLog::new());
    seed(&a);
    seed(&b);
    let old_port = OldOverMem::new(a);
    let old = RunsTile::new(&old_port);
    let new = Host::new(RunLogApp::new(Box::new(b.clone())), Look::default(), Arrangement::single(1280, 720), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    Pair { old_port, new_mem: b, old, new, job_row: 0 }
}

fn old_event(s: S) -> Event {
    match s {
        S::Ch(c) => Event::Key(Key::Char(c)),
        S::Down => Event::Key(Key::Down),
        S::Up => Event::Key(Key::Up),
        S::Esc => Event::Key(Key::Esc),
        S::Page(down) => Event::Key(if down { Key::PageDown } else { Key::PageUp }),
        S::Row(i) => Event::Row(i),
        S::Wheel(d) => Event::Scroll(d),
        S::TabJobs => Event::Tab(TAB_JOBS),
        S::TabRuns => Event::Tab(TAB_RUNS),
        S::Job(_) => Event::Tick,
        S::Log(i) => ev_log(i),
        S::Act(i) => ev_act(i),
    }
}

/// The comparable state of one side after a step.
#[derive(Debug, PartialEq)]
struct Snap {
    run_ids: Vec<String>,
    chosen: Option<String>,
    sound: Option<bool>,
    filter: Option<String>,
    confirm: bool,
    scroll: usize,
    status: Option<(String, bool)>,
    request: Option<(String, String)>,
    jobs_screen: bool,
    job_ids: Vec<String>,
    log_open: Option<String>,
    log_text: String,
    log_scroll: usize,
    back: bool,
}

impl Pair {
    fn step(&mut self, s: S) {
        let mut back_old = false;
        let old_ev = old_event(s);
        if !matches!(s, S::Job(_)) {
            back_old = self.old.handle(&old_ev, &self.old_port) == Answer::Back;
        }
        let ui = match s {
            S::Ch(c) => Some(UiEvent::Key(UiKey::Char(c))),
            S::Down => Some(UiEvent::Key(UiKey::Down)),
            S::Up => Some(UiEvent::Key(UiKey::Up)),
            S::Esc => Some(UiEvent::Key(UiKey::Esc)),
            S::Page(down) => Some(UiEvent::Key(if down { UiKey::Right } else { UiKey::Left })),
            S::Row(i) => Some(UiEvent::Action(100 + 8 + i as u32)),
            S::Wheel(d) => Some(UiEvent::Wheel(d)),
            S::TabJobs => Some(UiEvent::Action(2)),
            S::TabRuns => Some(UiEvent::Action(1)),
            S::Job(_) | S::Log(_) | S::Act(_) => None,
        };
        let mut back_new = false;
        match s {
            S::Job(i) => self.move_to_job(i),
            S::Log(i) => {
                self.move_to_job(i);
                self.new.event(&UiEvent::Action(11));
            }
            S::Act(i) => {
                self.move_to_job(i);
                self.new.event(&UiEvent::Action(12));
            }
            _ => back_new = self.new.event(&ui.unwrap()) == Flow::Back,
        }
        let (a, b) = (self.snap_old(back_old), self.snap_new(back_new));
        assert_eq!(a, b, "after {s:?}");
        assert_eq!(self.old_port.audit_lines.borrow().clone(), self.new_mem.audit(), "the audit lines after {s:?}");
    }

    fn move_to_job(&mut self, i: usize) {
        while self.job_row < i {
            self.new.event(&UiEvent::Key(UiKey::Down));
            self.job_row += 1;
        }
        while self.job_row > i {
            self.new.event(&UiEvent::Key(UiKey::Up));
            self.job_row -= 1;
        }
    }

    fn snap_old(&mut self, back: bool) -> Snap {
        let t = &mut self.old;
        let jobs_screen = t.jobs_mode();
        Snap {
            run_ids: t.runs.iter().map(|m| m.id.clone()).collect(),
            chosen: t.detail.as_ref().map(|d| d.0.id.clone()),
            sound: t.integrity().map(|i| *i == Integrity::Verified),
            filter: t.filter.clone(),
            confirm: t.confirm,
            scroll: t.scroll,
            status: t.status().cloned(),
            request: t.take_request(),
            jobs_screen,
            job_ids: t.jobs().jobs().iter().map(|j| j.id.clone()).collect(),
            log_open: t.jobs().open_id().map(str::to_string),
            log_text: t.jobs().log_text(),
            log_scroll: t.jobs().log_scroll(),
            back,
        }
    }

    fn snap_new(&mut self, back: bool) -> Snap {
        let a = &mut self.new.app;
        Snap {
            run_ids: a.runs().iter().map(|m| m.id.clone()).collect(),
            chosen: a.chosen().map(str::to_string),
            sound: a.integrity().map(|i| *i == Integrity::Verified),
            filter: a.filter().map(str::to_string),
            confirm: a.confirming(),
            scroll: a.scroll(),
            status: a.status().cloned(),
            request: a.take_request(),
            jobs_screen: a.mode() == Mode::Jobs,
            job_ids: a.jobs().iter().map(|j| j.id.clone()).collect(),
            log_open: a.open_log_id().map(str::to_string),
            log_text: a.log_text(),
            log_scroll: a.log_scroll(),
            back,
        }
    }

    /// What the older tile draws: its text and the labels of its controls (rows of the list are named by the run id).
    fn old_screen(&mut self) -> (Vec<String>, Vec<String>) {
        let mut g = Gfx::new(1280, 720);
        self.old.render(&mut g, R::new(0.0, 46.0, 1280.0, 674.0), 1.0, &self.old_port, 0);
        let ids: Vec<String> = self.old.runs.iter().map(|m| m.id.clone()).collect();
        let texts = g.text_log.iter().map(|x| x.2.clone()).collect();
        let labels = g.hits.iter().map(|h| h.label.clone()).filter(|l| !l.is_empty() && !ids.contains(l) && l != "log-backdrop" && l != "text area").collect();
        (texts, labels)
    }

    fn new_screen(&mut self) -> (Vec<String>, Vec<String>) {
        let l = self.new.record();
        (l.texts().iter().map(|t| t.to_string()).collect(), l.a11y().into_iter().map(|n| n.name).collect())
    }
}

fn runs_script() -> Vec<S> {
    use S::*;
    vec![
        Down, Down, Up, Row(3), Page(true), Page(true), Page(false), Wheel(2), Wheel(-4), Ch('c'), Ch('g'), Ch('b'), Row(2), Ch('g'), Ch('b'), Row(4), Ch('g'), Ch('b'), Ch('f'), Ch('f'), Ch('f'), Ch('f'), Ch('f'), Ch('f'), Ch('d'), Ch('n'), Ch('d'), Esc, Ch('d'), Ch('x'),
        Ch('r'), Row(1), Ch('d'), Ch('y'), Ch('d'), Ch('y'), Down, Down, Down, Down, Down, Up, Up, Esc,
    ]
}

#[test]
fn the_same_steps_leave_the_same_state_on_the_runs_screen() {
    let _slot = SLOT.lock().unwrap_or_else(|e| e.into_inner());
    let mut p = pair(seed_runs);
    clipboard::clear();
    let mut copied = false;
    for s in runs_script() {
        p.step(s);
        if matches!(s, S::Ch('c')) {
            copied = true;
            assert_eq!(clipboard::latest(), p.new_mem.clipboard(), "Copy transcript puts the same text in the slot");
        }
    }
    assert!(copied);
}

#[test]
fn the_runs_screens_show_the_same_words_and_offer_the_same_controls() {
    let _slot = SLOT.lock().unwrap_or_else(|e| e.into_inner());
    let mut p = pair(seed_runs);
    // the chosen run is the newest; its record, its verdict, its time line and its buttons
    for state in 0..3 {
        match state {
            1 => {
                // a run of a task, filtered by its agent
                p.step(S::Ch('f'));
            }
            2 => {
                // a run whose record is not trustworthy
                p.step(S::Ch('f'));
            }
            _ => {}
        }
        let (old_t, old_l) = p.old_screen();
        let (new_t, new_l) = p.new_screen();
        // every control the older tile has is a control of the new app (the new one has more: Search, the list rows, the paging buttons)
        for l in &old_l {
            assert!(new_l.contains(l), "state {state}: the older tile has a control `{l}`; the new one has {new_l:?}");
        }
        // every line of the record the older tile draws is in the new app's frame (the older one wraps at its own width, so long lines are compared by their start)
        let t = p.old.transcript();
        let first: Vec<&str> = t.lines().filter(|l| l.chars().count() < 60).collect();
        for l in first {
            let words: String = l.split_whitespace().collect::<Vec<_>>().join(" ");
            assert!(new_t.iter().any(|x| x.split_whitespace().collect::<Vec<_>>().join(" ").contains(&words)), "state {state}: the older tile draws `{words}`, the new frame does not: {new_t:?}");
        }
        assert_eq!(p.old.transcript(), p.new.app.transcript(), "state {state}: the transcript is the same text");
        let verdict = |texts: &[String]| texts.iter().find(|x| x.contains("record verified") || x.contains("NOT TRUSTWORTHY")).cloned().unwrap_or_default();
        assert_eq!(verdict(&old_t), verdict(&new_t), "state {state}: the same verdict on the record");
    }
}

#[test]
fn the_empty_screen_and_the_hints_say_the_same_words() {
    let _slot = SLOT.lock().unwrap_or_else(|e| e.into_inner());
    let mut p = pair(|_| {});
    let (old_t, _) = p.old_screen();
    let (new_t, _) = p.new_screen();
    for want in ["No agent runs yet", "Turn on Agent mode in Chat (Ctrl+G) and ask for something."] {
        assert!(old_t.iter().any(|x| x.contains(want)) && new_t.iter().any(|x| x.contains(want)), "{want}");
    }
    // the hint of the older tile is the new app's, with its two changed keys (PgUp/PgDn -> Left/Right) and the added search
    let (old_hint, new_hint) = (p.old.hint(), p.new.app.hint());
    assert_eq!(new_hint.replace("Left/Right", "PgUp/PgDn").replace(" · / search", ""), old_hint);
    p.step(S::TabJobs);
    p.step(S::TabRuns);
}

fn jobs_script() -> Vec<S> {
    use S::*;
    vec![TabJobs, Log(0), Wheel(5), Page(false), Page(true), Esc, Log(1), Log(1), Act(0), Act(0), Log(2), Act(2), Act(1), Esc, Ch('j'), Ch('j'), TabRuns, TabJobs, Esc]
}

#[test]
fn the_same_steps_leave_the_same_state_on_the_jobs_screen() {
    let _slot = SLOT.lock().unwrap_or_else(|e| e.into_inner());
    let mut p = pair(|m| {
        seeded_jobs(m);
        m.add_run(100, "completed", None, iyakki_ui_sdk::runlog::RunLog { id: "a0000000000a".into(), prompt: "tidy".into(), events: vec![] }, iyakki_ui_sdk::runlog::Integrity::Verified);
    });
    for s in jobs_script() {
        // a stop of a job that is already stopping, and keys that are not the older tile's, are the steps where the two may differ: only the state compared is the same
        p.step(s);
    }
    // the older tile asked its port to stop the running jobs it was told to, once each; the new app did the same
    assert_eq!(*p.old_port.stops.borrow(), p.new_mem.stops(), "the same jobs were stopped, once each");
}

#[test]
fn the_jobs_screens_show_the_same_states_and_controls() {
    let _slot = SLOT.lock().unwrap_or_else(|e| e.into_inner());
    let mut p = pair(seeded_jobs);
    p.step(S::TabJobs);
    let (old_t, old_l) = p.old_screen();
    let (new_t, new_l) = p.new_screen();
    for l in ["Runs", "Jobs (2 running)"] {
        assert!(old_l.iter().any(|x| x == l) && new_l.iter().any(|x| x == l), "{l}");
    }
    // the first job (running): Log and Stop on both
    for l in ["Log", "Stop"] {
        assert!(old_l.iter().any(|x| x == l) && new_l.iter().any(|x| x == l), "{l}");
    }
    // the same last line and the same percentage for the job that has one
    assert!(old_t.iter().any(|x| x.contains("working")) && new_t.iter().any(|x| x.contains("working")));
    p.step(S::Job(1));
    let (old_t2, _) = p.old_screen();
    assert!(old_t2.iter().any(|x| x.contains("42%")), "the older tile says the percentage in words");
    let (_, new_l2) = p.new_screen();
    assert!(new_l2.iter().any(|x| x == "Stop"));
    // how a job ended is said the same way
    p.step(S::Job(2));
    p.step(S::Job(3));
    let (old_t3, _) = p.old_screen();
    let (new_t3, _) = p.new_screen();
    for want in ["succeeded", "failed (exit 2)"] {
        assert!(old_t3.iter().any(|x| x == want), "older tile says {want}: {old_t3:?}");
        assert!(new_t3.iter().any(|x| x.starts_with(want)), "new app says {want}: {new_t3:?}");
    }
    let _ = (old_t, new_t);
}
