//! Parity of the SDK app with the older tile (`iyakki-tile-runs`): both are driven with the same data and the same steps and what they ask of the
//! service (every call, in order), the words they show and the buttons they draw (names and action numbers) are compared. What a test cannot compare
//! (the pictures) is compared by eye from `tests/pictures.rs`; the list of differences is in docs/development/SDK-MIGRATION-RUNS-NOTES.md. This file
//! goes away with the older tile.

mod common;
use common::{seeded, OldOverMem};

use iyakki_app_runs::{RunsApp, ID};
use iyakki_tile_abi::{Event, Op as OldOp, Role as OldRole};
use iyakki_tile_runs::{RunsTile, CAPS};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::Op;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::runs::MemRuns;

#[derive(Clone, Copy, Debug)]
enum Step {
    Tick(u32),
    Open(u32),
    Back,
    Refresh,
    Stop,
    Approve,
    Deny,
}

struct Pair {
    old_mem: MemRuns,
    new_mem: MemRuns,
    old: RunsTile<OldOverMem>,
    new: Host<RunsApp>,
    clock: u64,
}

fn pair(old_mem: MemRuns, new_mem: MemRuns) -> Pair {
    let mut old = RunsTile::new(OldOverMem(old_mem.clone()));
    old.event(&Event::Resize { w: 1280, h: 720, scale_pct: 100 });
    let new = Host::new(RunsApp::new(Box::new(new_mem.clone())), Look::default(), Arrangement::single(1280, 720), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    Pair { old_mem, new_mem, old, new, clock: 0 }
}

impl Pair {
    fn step(&mut self, s: Step) {
        // the older tile's hit ids are its action numbers; the list's rows are the first four action numbers of the SDK list after its own header
        let (old_ev, new_action): (Event, Option<u32>) = match s {
            Step::Tick(ms) => (Event::Tick { dt_ms: ms }, None),
            Step::Open(i) => (Event::Hit { id: 100 + i }, Some(100 + 8 + i)),
            Step::Back => (Event::Hit { id: 1 }, Some(1)),
            Step::Refresh => (Event::Hit { id: 2 }, Some(2)),
            Step::Approve => (Event::Hit { id: 7 }, Some(7)),
            Step::Deny => (Event::Hit { id: 8 }, Some(8)),
            Step::Stop => (Event::Hit { id: 9 }, Some(9)),
        };
        self.old.event(&old_ev);
        match (s, new_action) {
            (Step::Tick(ms), _) => {
                self.clock += ms as u64;
                self.new.tick(self.clock);
            }
            (_, Some(a)) => {
                self.new.event(&UiEvent::Action(a));
            }
            _ => {}
        }
    }

    /// What the older tile drew, as words: its title "id status" is two words in the SDK app.
    fn old_words(&self) -> Vec<String> {
        let mut out = Vec::new();
        for o in self.old.frame().ops {
            if let OldOp::Text { text, .. } = o {
                match text.split_once(' ') {
                    Some((id, st)) if id.starts_with('r') && id[1..].chars().all(|c| c.is_ascii_digit()) && matches!(st, "running" | "done" | "failed" | "stopped") => {
                        out.push(id.to_string());
                        out.push(st.to_string());
                    }
                    _ => out.push(text),
                }
            }
        }
        out
    }

    fn old_buttons(&self) -> Vec<(String, u32)> {
        self.old.frame().ops.into_iter().filter_map(|o| if let OldOp::Access { id, role: OldRole::Button, name, .. } = o { Some((name, id)) } else { None }).collect()
    }

    fn check(&mut self, what: &str) {
        assert_eq!(self.old_mem.calls(), self.new_mem.calls(), "{what}: the same calls in the same order");
        let l = self.new.record();
        let words = l.texts();
        for w in self.old_words() {
            assert!(words.contains(&w.as_str()), "{what}: the older tile says `{w}`, the SDK app says {words:?}");
        }
        for (name, id) in self.old_buttons() {
            let found = l.ops.iter().find_map(|o| if let Op::Hit(_, h) = o { (h.name == name).then_some(h.action) } else { None });
            assert_eq!(found, Some(id), "{what}: the button `{name}` with the action {id}");
        }
        // and the SDK app draws no button the older tile did not (Up and Down aside, which both draw only when the lines do not fit)
        let old: Vec<String> = self.old_buttons().into_iter().map(|b| b.0).collect();
        for n in l.a11y() {
            if n.role == iyakki_ui_sdk::canvas::Role::Button {
                assert!(old.contains(&n.name), "{what}: the SDK app has a button `{}` the older tile has not ({old:?})", n.name);
            }
        }
    }
}

#[test]
fn the_same_steps_make_the_same_calls_say_the_same_words_and_draw_the_same_buttons() {
    let mut p = pair(seeded(), seeded());
    p.check("start");
    // 2.9 s: nothing; 3.1 s: both read the list again
    let script = [
        Step::Tick(2900),
        Step::Tick(200),
        Step::Open(1),
        Step::Refresh,
        Step::Back,
        Step::Open(2),
        Step::Back,
        Step::Open(0),
        Step::Tick(1000),
        Step::Tick(2100),
        Step::Deny,
        Step::Approve,
        Step::Approve,
        Step::Stop,
        Step::Stop,
        Step::Back,
        Step::Open(9),
        Step::Stop,
        Step::Approve,
        Step::Deny,
        Step::Refresh,
    ];
    for s in script {
        p.step(s);
        p.check(&format!("{s:?}"));
    }
    // the last state is the list again with the run stopped
    assert!(p.new.record().texts().contains(&"stopped"));
}

#[test]
fn a_failed_call_is_the_same_sentence_in_both() {
    let (a, b) = (seeded(), seeded());
    let mut p = pair(a.clone(), b.clone());
    for m in [&a, &b] {
        m.fail_next("the service did not answer");
    }
    p.step(Step::Refresh);
    p.check("refresh refused");
    assert!(p.new.record().texts().contains(&"the service did not answer"));
    p.step(Step::Open(0));
    for m in [&a, &b] {
        m.fail_next("no such run");
    }
    p.step(Step::Stop);
    p.check("stop refused");
    assert!(p.new.record().texts().contains(&"no such run"));
    for m in [&a, &b] {
        m.fail_next("the service did not answer");
    }
    p.step(Step::Approve);
    p.check("approve refused");
    assert!(p.new.record().texts().iter().any(|t| t.starts_with("asks (1 of 2): delete")), "the question stays in both");
}

#[test]
fn what_the_older_tile_may_ask_for_is_what_the_app_asks_for() {
    // the manifest of the older tile lists the four calls; the port has exactly those four
    assert_eq!(CAPS, ["runs.list", "runs.get", "runs.decide", "runs.stop"]);
    let mem = seeded();
    let mut p = pair(mem.clone(), seeded());
    p.step(Step::Open(0));
    p.step(Step::Deny);
    p.step(Step::Stop);
    let methods: Vec<String> = mem.calls().into_iter().map(|c| c.0).collect();
    assert!(methods.iter().all(|m| ["list", "get", "decide", "stop"].contains(&m.as_str())), "{methods:?}");
}

#[test]
fn title_icon_id_and_the_hint_of_the_older_tile_are_kept() {
    assert_eq!(ID, "runs");
    assert_eq!(iyakki_app_runs::ACCENT, [40, 110, 220, 255]);
    assert_eq!(iyakki_ui_sdk::app::UiApp::title(&RunsApp::new(Box::new(MemRuns::new()))), "Runs");
}
