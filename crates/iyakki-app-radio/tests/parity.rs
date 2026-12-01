//! Parity of the SDK app with the older tile (`iyakki-tile-radio`): both are driven with the same data and the same keys and what they ask of the player
//! (every call of the port, in order, with the audit lines), which tab and stations they show, what they tell the person and which controls they draw
//! are compared. What a test cannot compare (the pictures) is compared by eye from `tests/pictures.rs`; the list of differences is in
//! docs/development/SDK-MIGRATION-RADIO-NOTES.md. This file goes away with the older tile.

mod common;
use common::OldOverMem;

use iyakki_app_radio::{RadioApp, HELP, HINT, ID};
use iyakki_tile_api::{App as OldApp, Flow as OldFlow};
use iyakki_tile_radio::RadioApp as OldRadio;
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::radio::{CertProblem, Holder, MemRadio, RadioState, Station};
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::{Event, Key, R};

fn seeded() -> MemRadio {
    let p = MemRadio::new();
    p.set_mine(vec![Station::new("One", "https://a.example.org/1"), Station::new("Two", "https://a.example.org/2")]);
    p
}

fn problem() -> CertProblem {
    CertProblem { station: "One".into(), url: "https://a.example.org/1".into(), host: "a.example.org".into(), port: 443, changed: false, sha256: "ab".repeat(32), subject: "a.example.org".into(), issuer: "Some CA".into(), not_after: 4_000_000_000, trustable: true, message: "Not signed by an authority this computer knows.".into() }
}

fn new_host(mem: &MemRadio, w: u32, h: u32) -> Host<RadioApp> {
    Host::new(RadioApp::new(Box::new(mem.clone())), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

fn keys_of(k: &str) -> (Key, UiKey) {
    match k {
        "left" => (Key::Left, UiKey::Left),
        "right" => (Key::Right, UiKey::Right),
        "up" => (Key::Up, UiKey::Up),
        "down" => (Key::Down, UiKey::Down),
        "enter" => (Key::Enter, UiKey::Enter),
        "esc" => (Key::Esc, UiKey::Esc),
        "tab" => (Key::Tab, UiKey::Tab),
        "space" => (Key::Char(' '), UiKey::Char(' ')),
        c => {
            let ch = c.chars().next().unwrap();
            (Key::Char(ch), UiKey::Char(ch))
        }
    }
}

/// Both tiles, each over a player of its own with the same data: the older one over an adapter, the new one over the fake itself.
struct Pair {
    mem_old: MemRadio,
    mem_new: MemRadio,
    old_port: OldOverMem,
    old: OldRadio,
    new: Host<RadioApp>,
    w: u32,
    h: u32,
}

impl Pair {
    fn new(make: impl Fn() -> MemRadio, w: u32, h: u32) -> Pair {
        let (mem_old, mem_new) = (make(), make());
        let old_port = OldOverMem::new(&mem_old);
        let old = OldRadio::new(&old_port);
        let new = new_host(&mem_new, w, h);
        Pair { mem_old, mem_new, old_port, old, new, w, h }
    }

    /// The same key, as each of them is given it. Returns whether each said "back".
    fn press(&mut self, k: &str) -> (bool, bool) {
        let (ok, uk) = keys_of(k);
        let o = matches!(self.old.handle_with(&Event::Key(ok), &self.old_port), OldFlow::Back);
        let n = self.new.event(&UiEvent::Key(uk)) == Flow::Back;
        self.new.event(&UiEvent::Tick);
        (o, n)
    }

    /// What the older tile draws now, as the names of its controls.
    fn old_names(&mut self) -> Vec<String> {
        let mut g = Gfx::new(self.w, self.h);
        g.clear_hits();
        self.old.render_with(&mut g, R::new(0.0, 0.0, self.w as f32, self.h as f32), 1.0, &self.old_port, 0);
        g.hits.iter().map(|h| h.label.clone()).filter(|l| !l.is_empty()).collect()
    }

    fn new_names(&mut self) -> Vec<String> {
        self.new.resize(self.w as f32, self.h as f32);
        self.new.record().a11y().into_iter().map(|n| n.name).collect()
    }

    fn same_screen(&self, step: &str) {
        assert_eq!(self.old.tab_name(), self.new.app.tab_name(), "{step}: the tab");
        assert_eq!(self.old.station_names(), self.new.app.station_names(), "{step}: the stations");
        assert_eq!(self.old.status_text(), self.new.app.status_text(), "{step}: what the person is told");
    }
}

#[test]
fn the_header_hint_and_the_help_lines_are_the_older_tiles_with_the_filter_added() {
    let old = OldRadio::new(&OldOverMem::new(&MemRadio::new()));
    assert_eq!(old.title(), "Radio");
    let h = OldApp::hint(&old);
    assert!(HINT.starts_with(&h), "the new hint is the old one and the filter key: {h} / {HINT}");
    assert_eq!(old.accent(), iyakki_app_radio::ACCENT, "the same accent");
    // every old help line is still there, in words, but for the three that changed with the screen
    let (o, n) = (OldApp::help(&old), HELP);
    assert_eq!(o.len(), 12);
    assert_eq!(n.len(), 15);
    let changed = [
        "Up / Down · choose a station      Enter · play it",
        "+ and − (or = and -) · volume; click the bars under the dial too",
        "Left / Right · My stations, then Tamil, Telugu, Malayalam, English, Hindi, Spanish, French, Arabic, Portuguese, Russian, Chinese, Bengali",
    ];
    for line in &o {
        if !changed.contains(&line.as_str()) {
            assert!(n.contains(&line.as_str()), "the old help line `{line}` is gone");
        }
    }
}

#[test]
fn the_same_keys_make_the_same_calls_on_the_player_and_show_the_same_tab_and_words() {
    let mut p = Pair::new(seeded, 1200, 654);
    let script = ["down", "enter", "space", "space", "p", "p", "+", "+", "-", "]", "[", "right", "a", "down", "enter", "s", "left", "d", "y", "right", "right", "left", "tab", "a", "esc"];
    for (i, k) in script.iter().enumerate() {
        let (o, n) = p.press(k);
        assert_eq!(o, n, "step {i} ({k}): leaving the app");
        if *k != "esc" {
            p.same_screen(&format!("step {i} ({k})"));
        }
    }
    assert_eq!(p.mem_old.calls(), p.mem_new.calls(), "every call of the player, in order, with the audit lines");
    assert!(p.mem_new.calls().len() > 15, "the script did something: {:?}", p.mem_new.calls());
    assert_eq!(p.mem_old.mine_names(), p.mem_new.mine_names());
}

#[test]
fn the_form_keys_add_the_same_station_and_refuse_the_same_address() {
    let mut p = Pair::new(MemRadio::new, 1200, 654);
    p.press("n");
    for c in "Jazz FM".chars() {
        p.press(&c.to_string());
    }
    p.press("tab");
    for c in "https://jazz.example.org/live.mp3".chars() {
        p.press(&c.to_string());
    }
    p.mem_old.set_add_error(Some("not allowed"));
    p.mem_new.set_add_error(Some("not allowed"));
    p.press("enter");
    assert_eq!(p.old.tab_name(), p.new.app.tab_name());
    assert_eq!(p.new.app.form_error(), Some("not allowed"));
    p.mem_old.set_add_error(None);
    p.mem_new.set_add_error(None);
    p.press("enter");
    p.same_screen("after the add");
    assert_eq!(p.mem_old.calls(), p.mem_new.calls());
    assert_eq!(p.mem_new.mine_names(), ["Jazz FM"]);
}

#[test]
fn the_speaker_question_and_the_certificate_question_make_the_same_calls() {
    for answer in ["n", "y", "esc"] {
        let run = |new_tile: bool| -> (Vec<String>, String) {
            let mem = seeded();
            mem.set_holder(Some(Holder { says: "TALES is reading".into(), own_key: Some("tales".into()), outside: None }));
            let (ok, uk) = keys_of(answer);
            let text;
            if new_tile {
                let mut h = new_host(&mem, 1200, 654);
                h.event(&UiEvent::Key(UiKey::Enter));
                h.event(&UiEvent::Key(uk));
                h.event(&UiEvent::Tick);
                text = h.app.status_text().unwrap_or("").to_string();
            } else {
                let port = OldOverMem::new(&mem);
                let mut o = OldRadio::new(&port);
                o.handle_with(&Event::Key(Key::Enter), &port);
                o.handle_with(&Event::Key(ok), &port);
                o.handle_with(&Event::Tick, &port);
                text = o.status_text().unwrap_or("").to_string();
            }
            (mem.calls(), text)
        };
        assert_eq!(run(false), run(true), "answer {answer}");
    }
    // the certificate question: review, cancel, review, move to Trust, confirm
    let run = |new_tile: bool| -> Vec<String> {
        let mem = seeded();
        mem.set_state(RadioState::Failed { station: "One".into(), why: "certificate".into() });
        mem.set_problem(Some(problem()));
        let script = ["t", "esc", "t", "right", "enter"];
        if new_tile {
            let mut h = new_host(&mem, 1200, 654);
            for k in script {
                h.event(&UiEvent::Key(keys_of(k).1));
            }
        } else {
            let port = OldOverMem::new(&mem);
            let mut o = OldRadio::new(&port);
            for k in script {
                o.handle_with(&Event::Key(keys_of(k).0), &port);
            }
        }
        mem.calls()
    };
    assert_eq!(run(false), run(true));
}

#[test]
fn every_control_the_older_tile_draws_has_a_control_of_the_same_name_or_a_listed_replacement() {
    for (w, h) in [(1200u32, 654u32), (1280, 720), (800, 480)] {
        let mut p = Pair::new(seeded, w, h);
        for m in [&p.mem_old, &p.mem_new] {
            m.set_state(RadioState::Playing { station: "One".into(), title: "A song".into(), kbps: 128 });
            m.set_active(true);
        }
        p.press("x");
        let (old, new) = (p.old_names(), p.new_names());
        assert!(!old.is_empty() && !new.is_empty());
        let missing: Vec<String> = old.iter().filter(|n| !new.contains(n) && !(n.as_str() == "volume" && new.iter().any(|x| x.starts_with("Volume ")))).cloned().collect();
        eprintln!("PARITY {w}x{h}: old {} controls, new {}; names only the old tile has: {missing:?}", old.len(), new.len());
        for must in ["Previous", "Play or stop", "Next", "One"] {
            assert!(old.iter().any(|x| x == must), "{must} is drawn by the older tile at {w}x{h}: {old:?}");
            assert!(new.iter().any(|x| x == must), "{must} is drawn by the SDK app at {w}x{h}: {new:?}");
        }
        // what the older tile named differently, each with the SDK app's own name for it
        for m in &missing {
            assert!(["Search (/)", "+ Add station (n)", "Add my own (n)", "Keep (a)", "Remove (d)", "Forget trust (f)", "Two"].iter().any(|k| k == m), "{w}x{h}: the older tile draws `{m}` and the SDK app has no control of that name");
        }
    }
}
