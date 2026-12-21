//! RADIO on the UI SDK, the shell's side: the Radio app's `RadioPort` over the real player, the person's station files, the directory search, the audio
//! add-on test, the speaker registry and the audit log, for the person the tile was opened by. The app is the crate `iyakki-app-radio`; the tile that
//! carries it is `sdk_apps::RadioTile` (the only RADIO since F-SDK-8702: the older tile `iyakki-tile-radio` is deleted). Every call is the
//! adapter's own (`CxPort` in `radio_port.rs`), so the screen plays, keeps, trusts and searches the same way as before; what this file adds is the two things the SDK port asks for with a start and an answer (a
//! search and the stop of a player in the way) in place of the channels the old port hands out.

use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;

use iyakki_tile_api::radio::{CertProblem, Holder, RadioState, SoundGate, Station, BANDS};
use iyakki_ui_sdk::radio::{Lang, RadioPort as SdkRadioPort, SearchAnswer};

use super::radio_port::{CxPort, RadioPort as OldPort};
use super::AppCx;

/// The radio of the signed-in person. The `AppCx` is a clone of the shell's: the port reads the session's person and policy from it on every call.
pub struct CoreRadioPort {
    cx: AppCx,
    /// The player's handle, kept for the session.
    radio: Option<Arc<dyn iyakki_agent_api::RadioApi>>,
    search: Option<Receiver<SearchAnswer>>,
    stop: Option<Receiver<Result<String, String>>>,
    /// Who holds the speaker, when a test puts its own registry in place of the process's.
    gate: Option<Arc<dyn SoundGate>>,
}

impl CoreRadioPort {
    pub fn new(cx: &AppCx) -> CoreRadioPort {
        CoreRadioPort { cx: cx.clone(), radio: None, search: None, stop: None, gate: None }
    }

    /// The speaker question answered by `gate` (the registry of a test) instead of the process's own.
    pub fn with_gate(mut self, gate: Arc<dyn SoundGate>) -> CoreRadioPort {
        self.gate = Some(gate);
        self
    }

    fn gate(&self) -> Arc<dyn SoundGate> {
        self.gate.clone().unwrap_or_else(|| CxPort(&self.cx).sound())
    }
}

impl SdkRadioPort for CoreRadioPort {
    fn snapshot(&mut self) -> iyakki_tile_api::radio::RadioSnapshot {
        // ONE call on a handle kept for the session (not handle, call, release for each of eight reads)
        let radio = self.radio.get_or_insert_with(|| self.cx.radio()).clone();
        let s = radio.snapshot();
        if s.served {
            return s;
        }
        // nobody answered (the core was restarted, or it is an older one): a new handle next time, and the single reads now
        self.radio = None;
        let state = self.state();
        let failure_needs_addon = match &state {
            RadioState::Failed { why, .. } => self.failure_needs_addon(why),
            _ => false,
        };
        iyakki_tile_api::radio::RadioSnapshot { served: true, cert_problem: self.cert_problem(), active: self.is_active(), paused: self.is_paused(), volume: self.volume(), levels: self.levels(), notice: self.notice(), addon_installed: self.addon_installed(), failure_needs_addon, state }
    }
    fn snapshot_reader(&mut self) -> Option<iyakki_ui_sdk::bgradio::SnapshotReader> {
        // the worker's own handle, kept for its life; an answer nobody served asks for a new one
        let services = self.cx.services.clone();
        let mut radio = services.radio();
        Some(Box::new(move || {
            let s = radio.snapshot();
            if !s.served {
                radio = services.radio();
            }
            s
        }))
    }
    fn state(&mut self) -> RadioState {
        CxPort(&self.cx).state()
    }
    fn is_active(&mut self) -> bool {
        CxPort(&self.cx).is_active()
    }
    fn is_paused(&mut self) -> bool {
        CxPort(&self.cx).is_paused()
    }
    fn cert_problem(&mut self) -> Option<CertProblem> {
        CxPort(&self.cx).cert_problem()
    }
    fn volume(&mut self) -> u8 {
        CxPort(&self.cx).volume()
    }
    fn set_volume(&mut self, v: u8) {
        CxPort(&self.cx).set_volume(v)
    }
    fn levels(&mut self) -> [f32; BANDS] {
        CxPort(&self.cx).levels()
    }
    fn resume(&mut self) -> bool {
        CxPort(&self.cx).resume()
    }
    fn pause(&mut self) -> bool {
        CxPort(&self.cx).pause()
    }
    fn stop(&mut self) {
        CxPort(&self.cx).stop()
    }
    fn play(&mut self, station: &Station) {
        CxPort(&self.cx).play(station)
    }
    fn notice(&mut self) -> Option<String> {
        CxPort(&self.cx).notice()
    }
    fn allows_host(&mut self, host: &str) -> bool {
        CxPort(&self.cx).allows_host(host)
    }
    fn mine(&mut self) -> Vec<Station> {
        CxPort(&self.cx).mine()
    }
    fn add(&mut self, name: &str, url: &str) -> Result<Station, String> {
        CxPort(&self.cx).add(name, url)
    }
    fn remove(&mut self, name: &str) -> Result<(), String> {
        CxPort(&self.cx).remove(name)
    }
    fn trust(&mut self, base: &Station, problem: &CertProblem) -> Result<Station, String> {
        CxPort(&self.cx).trust(base, problem)
    }
    fn forget_trust(&mut self, name: &str) -> Result<Station, String> {
        CxPort(&self.cx).forget_trust(name)
    }
    fn search(&mut self, words: &str) {
        self.search = Some(CxPort(&self.cx).search(words));
    }
    fn search_answer(&mut self) -> Option<SearchAnswer> {
        let rx = self.search.as_ref()?;
        match rx.try_recv() {
            Ok(a) => {
                self.search = None;
                Some(a)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.search = None;
                Some((Vec::new(), Some("The search stopped without an answer.".to_string())))
            }
        }
    }
    fn search_cancel(&mut self) {
        // the thread of the search ends on its own; its answer goes nowhere
        self.search = None;
    }
    fn addon_installed(&mut self) -> bool {
        CxPort(&self.cx).addon_installed()
    }
    fn url_needs_addon(&mut self, url: &str) -> bool {
        CxPort(&self.cx).url_needs_addon(url)
    }
    fn failure_needs_addon(&mut self, why: &str) -> bool {
        CxPort(&self.cx).failure_needs_addon(why)
    }
    fn holder(&mut self) -> Option<Holder> {
        self.gate().conflict()
    }
    fn stop_holder(&mut self, holder: &Holder, wait_secs: u64) {
        self.stop = Some(self.gate().stop(holder, wait_secs));
    }
    fn stop_answer(&mut self) -> Option<Result<String, String>> {
        let rx = self.stop.as_ref()?;
        match rx.try_recv() {
            Ok(a) => {
                self.stop = None;
                Some(a)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                self.stop = None;
                Some(Err("the stop did not finish".into()))
            }
        }
    }
    fn languages(&mut self) -> Vec<Lang> {
        CxPort(&self.cx).languages().iter().map(|l| Lang { name: l.name.to_string(), stations: l.stations.iter().map(|(n, u)| (n.to_string(), u.to_string())).collect() }).collect()
    }
    fn audit(&mut self, action: &str, subject: &str) {
        CxPort(&self.cx).audit(action, subject)
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::radio_testkit_tests::{audit_has, chain_world, cx, pin_of, wait};
    use crate::apps::sdk_apps::RadioTile;
    use crate::apps::{App, Flow};
    use crate::gfx::Gfx;
    use crate::ui::{Event, Key, R};
    use iyakki_app_radio::RadioApp;
    use iyakki_ui_sdk::app::Flow as UiFlow;
    use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
    use iyakki_ui_sdk::event::{Phase, UiEvent, UiKey};
    use iyakki_ui_sdk::host::Host;
    use iyakki_ui_sdk::list::Op;
    use iyakki_ui_sdk::look::Look;
    use iyakki_ui_sdk::radio::MediaKey;

    fn host_with(port: CoreRadioPort, w: u32, h: u32) -> Host<RadioApp> {
        Host::new(RadioApp::new(Box::new(port)), Look::default(), Arrangement::single(w, h), Box::new(MemDock::knowing(&["radio"])), Box::new(MemWallpaper::default()))
    }

    fn host(cx: &AppCx) -> Host<RadioApp> {
        host_with(CoreRadioPort::new(cx), 1280, 720)
    }

    fn key(h: &mut Host<RadioApp>, k: UiKey) -> UiFlow {
        h.event(&UiEvent::Key(k))
    }

    fn typ(h: &mut Host<RadioApp>, s: &str) {
        for c in s.chars() {
            key(h, UiKey::Char(c));
        }
    }

    fn tick(h: &mut Host<RadioApp>) {
        h.event(&UiEvent::Tick);
    }

    /// Heartbeats until the screen shows what the core's player says: the heartbeat takes the newest answer of the background reader and never
    /// waits for the core, so the state a test has just seen in the core is on the screen a few heartbeats later, not at the very next one.
    fn tick_seen(h: &mut Host<RadioApp>, cx: &AppCx) {
        iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || {
            h.event(&UiEvent::Tick);
            *h.app.shown_state() == cx.radio().state()
        });
    }

    fn tap(h: &mut Host<RadioApp>, name: &str) {
        let l = h.record();
        let r = l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some(*r) } else { None }).unwrap_or_else(|| panic!("no control named {name}"));
        let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
        h.mouse(x, y, Phase::Down, 0);
        h.mouse(x, y, Phase::Up, 60);
    }

    fn texts(h: &mut Host<RadioApp>) -> String {
        h.record().texts().join(" ")
    }

    fn has_button(h: &mut Host<RadioApp>, name: &str) -> bool {
        h.record().a11y().iter().any(|n| n.name == name)
    }

    /// Does the list row of the station say `what` in its detail (a badge such as "trusted certificate")?
    fn row_says(h: &mut Host<RadioApp>, name: &str, what: &str) -> bool {
        h.record().ops.iter().any(|o| matches!(o, Op::Hit(_, hit) if hit.name == name && hit.value.contains(what)))
    }

    #[test]
    fn the_port_is_the_old_adapters_own_player_and_the_stations_the_languages_and_the_search_answer_by_asking() {
        let (cx, _f) = cx("radio-sdk-port");
        let mut p = CoreRadioPort::new(&cx);
        assert!(p.mine().is_empty());
        let langs = p.languages();
        assert!(langs.len() >= 10, "the built-in lists: {}", langs.len());
        assert!(langs.iter().all(|l| !l.name.is_empty() && !l.stations.is_empty()));
        assert_eq!(p.state(), RadioState::Idle);
        assert!(!p.is_active() && !p.is_paused() && !p.pause() && !p.resume());
        // the person's own list through the port: added, listed, refused when it is not an address, removed
        let st = p.add("Jazz FM", "https://jazz.example.org/live.mp3").unwrap();
        assert_eq!(st.name, "Jazz FM");
        assert_eq!(p.mine().len(), 1);
        assert!(p.add("Bad", "not an address").is_err());
        p.remove("Jazz FM").unwrap();
        assert!(p.mine().is_empty());
        // the audit line is the person's
        p.audit("radio.add", "jazz.example.org");
        assert!(audit_has(&cx, "radio.add jazz.example.org"));
        // nothing is searched, nothing is being stopped: no answer
        assert!(p.search_answer().is_none() && p.stop_answer().is_none());
        // a search is started and answered (the built-in lists answer with no internet, with a note), once
        p.search("jazz");
        let answer = iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || p.search_answer().ok_or_else(|| "the search is not answered yet".to_string()));
        let _ = answer;
        assert!(p.search_answer().is_none(), "the answer comes once");
        // a search given up is not answered
        p.search("blues");
        p.search_cancel();
        assert!(p.search_answer().is_none());
    }

    #[test]
    fn the_tile_keeps_the_radio_name_and_words() {
        let t = RadioTile::new();
        assert_eq!(App::title(&t), "Radio");
        assert!(App::hint(&t).starts_with(iyakki_app_radio::HINT));
    }

    #[test]
    fn radio_always_opens_the_sdk_tile_there_is_no_switch_and_no_older_screen() {
        // F-SDK-8702 (written first): the default settings, no choice kept, still give the SDK Radio
        let (cx, _f) = cx("radio-only-sdk");
        assert!(crate::apps::sdk_apps::tile_for(&cx, iyakki_sec::policy::App::Radio).is_some());
        assert!(!iyakki_shared::sdkapps::IDS.contains(&"radio"), "no per-app switch for the radio any more");
        assert!(iyakki_shared::sdkapps::row("radio").is_none());
    }

    #[test]
    fn a_radio_tile_bound_to_the_core_lists_the_languages_and_adds_a_station_with_the_form() {
        let (cx, _f) = cx("radio-sdk-tile");
        let mut t = RadioTile::new();
        let mut g = Gfx::new(1280, 720);
        t.render(&mut g, R { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 }, 1.0, &cx, 0);
        let frame = t.list_frame(1280.0, 720.0, &cx).expect("a display list");
        assert!(frame.contains("Tamil"), "the languages of the core's lists are there");
        t.handle(&Event::Key(Key::Char('n')), &cx);
        for c in "Jazz FM".chars() {
            t.handle(&Event::Key(Key::Char(c)), &cx);
        }
        t.handle(&Event::Key(Key::Tab), &cx);
        for c in "https://jazz.example.org/live.mp3".chars() {
            t.handle(&Event::Key(Key::Char(c)), &cx);
        }
        t.handle(&Event::Key(Key::Enter), &cx);
        // the station is in the person's own file, the same one the old tile and the chat read
        let mut p = CoreRadioPort::new(&cx);
        assert_eq!(p.mine().iter().map(|s| s.name.clone()).collect::<Vec<_>>(), ["Jazz FM"]);
        assert!(matches!(t.handle(&Event::Key(Key::Esc), &cx), Flow::Back));
    }

    #[test]
    fn a_station_is_added_played_in_the_background_and_stopped() {
        let (cx, fake) = cx("radio-sdk-1");
        let mut a = host(&cx);
        assert_eq!(a.app.tab_name(), "Tamil", "with no stations of your own it opens on a language");
        key(&mut a, UiKey::Char('n'));
        typ(&mut a, "Jazz FM");
        key(&mut a, UiKey::Tab);
        typ(&mut a, "not a url");
        key(&mut a, UiKey::Enter);
        assert_eq!(a.app.mode_name(), "add");
        assert!(a.app.form_error().is_some(), "a bad address keeps the form open");
        key(&mut a, UiKey::Esc);
        key(&mut a, UiKey::Char('n'));
        typ(&mut a, "Jazz FM");
        key(&mut a, UiKey::Tab);
        typ(&mut a, "https://jazz.example.org/live.mp3");
        key(&mut a, UiKey::Enter);
        assert_eq!(a.app.station_names(), vec!["Jazz FM"]);
        key(&mut a, UiKey::Enter);
        wait(&cx, |s| matches!(s, RadioState::Playing { .. }));
        assert_eq!(fake.0.lock().unwrap()[0], "https://jazz.example.org/live.mp3");
        // leave the app: the music goes on
        assert_eq!(key(&mut a, UiKey::Esc), UiFlow::Back);
        assert!(cx.radio().is_active());
        // volume (keys and the bars) and stop from a fresh visit
        let mut b = host(&cx);
        assert_eq!(b.app.station_names(), vec!["Jazz FM"], "stations are kept");
        let v = cx.radio().volume();
        key(&mut b, UiKey::Char('-'));
        assert_eq!(cx.radio().volume(), v - 5);
        tap(&mut b, "Volume 50%");
        assert_eq!(cx.radio().volume(), 50, "the tenth bar of twenty");
        tap(&mut b, "Play or stop");
        assert_eq!(cx.radio().state(), RadioState::Idle, "the big button stops what plays");
        key(&mut b, UiKey::Char(' '));
        wait(&cx, |s| matches!(s, RadioState::Playing { .. }));
        key(&mut b, UiKey::Char('s'));
        assert_eq!(cx.radio().state(), RadioState::Idle);
        let log = std::fs::read_to_string(cx.audit.path_buf()).unwrap();
        assert!(log.contains("radio.add") && log.contains("radio.play"), "{log}");
    }

    #[test]
    fn a_station_waits_for_the_answer_when_another_player_holds_the_speaker_and_starts_after_stop_it() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let (cx, fake) = cx("radio-sdk-hold");
        let reg = Arc::new(iyakki_agent::soundhold::Registry::default());
        let gate: Arc<dyn SoundGate> = Arc::new(crate::apps::radio_port::RegistrySound::new(reg.clone(), || false));
        let mut a = host_with(CoreRadioPort::new(&cx).with_gate(gate), 1280, 720);
        let on = Arc::new(AtomicBool::new(true));
        let (hd, st) = (on.clone(), on.clone());
        reg.announce("tales", Arc::new(move || hd.load(Ordering::SeqCst).then(|| "TALES is reading".to_string())), Arc::new(move || st.store(false, Ordering::SeqCst)));
        key(&mut a, UiKey::Enter);
        assert_eq!(a.app.hold_question().as_deref(), Some("TALES is reading. Stop it so the radio can play?"));
        assert_eq!(cx.radio().state(), RadioState::Idle, "nothing starts before the answer");
        for l in ["Stop it", "Keep it", "Cancel"] {
            assert!(has_button(&mut a, l), "{l}");
        }
        // Keep it: nothing starts, the other player goes on
        key(&mut a, UiKey::Char('n'));
        assert!(a.app.mode_name() == "browse" && on.load(Ordering::SeqCst));
        assert!(a.app.status_text().unwrap().contains("TALES is reading") && cx.radio().state() == RadioState::Idle);
        // Cancel
        key(&mut a, UiKey::Enter);
        key(&mut a, UiKey::Esc);
        assert!(a.app.mode_name() == "browse" && on.load(Ordering::SeqCst));
        // Stop it: the other player is stopped cleanly, then the station starts
        key(&mut a, UiKey::Enter);
        key(&mut a, UiKey::Char('y'));
        iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || {
            tick(&mut a);
            a.app.mode_name() != "hold"
        });
        assert!(!on.load(Ordering::SeqCst), "TALES was stopped");
        wait(&cx, |s| matches!(s, RadioState::Playing { .. }));
        assert!(!fake.0.lock().unwrap().is_empty());
        cx.radio().stop();
        // with the mixer on, a player that goes through it is no conflict
        on.store(true, Ordering::SeqCst);
        let gate: Arc<dyn SoundGate> = Arc::new(crate::apps::radio_port::RegistrySound::new(reg.clone(), || true));
        let mut b = host_with(CoreRadioPort::new(&cx).with_gate(gate), 1280, 720);
        key(&mut b, UiKey::Enter);
        assert_eq!(b.app.mode_name(), "browse");
        wait(&cx, |s| matches!(s, RadioState::Playing { .. }));
        cx.radio().stop();
        reg.forget("tales");
    }

    #[test]
    fn media_keys_pause_resume_step_through_the_stations_and_stop() {
        let (cx, fake) = cx("radio-sdk-mediakeys");
        let mut a = host(&cx);
        // nothing plays and the key starts the chosen station
        assert!(a.app.media_key(MediaKey::PlayPause));
        wait(&cx, |s| matches!(s, RadioState::Playing { .. }));
        let first = match cx.radio().state() {
            RadioState::Playing { station, .. } => station,
            _ => unreachable!(),
        };
        assert_eq!(fake.0.lock().unwrap().len(), 1);
        // playing: pause, then resume with the same key (no second stream is opened)
        assert!(a.app.media_key(MediaKey::PlayPause));
        assert!(cx.radio().is_paused());
        assert!(a.app.media_key(MediaKey::PlayPause));
        assert!(!cx.radio().is_paused() && cx.radio().is_active());
        assert_eq!(fake.0.lock().unwrap().len(), 1, "pausing and resuming keeps the stream");
        // next and previous move through the list and start that station
        assert!(a.app.media_key(MediaKey::Next));
        wait(&cx, |s| matches!(s, RadioState::Playing { station, .. } if *station != first));
        assert_eq!(fake.0.lock().unwrap().len(), 2, "a second station was opened");
        assert!(a.app.media_key(MediaKey::Prev));
        wait(&cx, |s| matches!(s, RadioState::Playing { station, .. } if *station == first));
        assert_eq!(fake.0.lock().unwrap().len(), 3, "and the first one again");
        // stop; a form in front takes no media key
        assert!(a.app.media_key(MediaKey::Stop));
        assert_eq!(cx.radio().state(), RadioState::Idle);
        key(&mut a, UiKey::Char('n'));
        assert!(!a.app.media_key(MediaKey::PlayPause) && cx.radio().state() == RadioState::Idle);
    }

    /// F-SDK-233: the shell's media keys reach the open Radio app through the tile (`App::media_key` of `SdkAppTile` -> `UiApp::media_key`), so the
    /// open list answers them and not the shell's global handler. A key the SDK has no meaning for (volume) is left to the shell.
    #[test]
    fn a_media_key_reaches_the_open_radio_app_through_the_tile_and_a_volume_key_is_left_to_the_shell() {
        use crate::fnkeys::FnKey;
        let (cx, fake) = cx("radio-sdk-tile-mediakey");
        let mut t = RadioTile::new();
        let mut g = Gfx::new(1280, 720);
        t.render(&mut g, R { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 }, 1.0, &cx, 0);
        assert!(App::media_key(&mut t, FnKey::PlayPause, &cx), "the open app starts the chosen station");
        wait(&cx, |s| matches!(s, RadioState::Playing { .. }));
        assert_eq!(fake.0.lock().unwrap().len(), 1);
        assert!(App::media_key(&mut t, FnKey::PlayPause, &cx) && cx.radio().is_paused());
        assert!(!App::media_key(&mut t, FnKey::VolumeUp, &cx), "volume is the shell's");
        assert!(App::media_key(&mut t, FnKey::Stop, &cx));
        assert_eq!(cx.radio().state(), RadioState::Idle);
    }

    #[test]
    fn the_chat_radio_tools_use_the_same_player_and_station_list_as_the_app() {
        use iyakki_agent::agent::UserTools;
        use iyakki_shared::agent::Tools;
        let (cx, fake) = cx("radio-sdk-chat");
        let tools = UserTools::new(&cx.session.user, cx.session.policy.clone(), iyakki_agent::services::Services::from_handle(&cx.services.clone()), cx.host.clone(), vec![]);
        let said = tools.call("radio_play", &serde_json::json!({"query": "play a tamil online fm"})).unwrap();
        assert!(said.starts_with("Playing "), "{said}");
        wait(&cx, |s| matches!(s, RadioState::Playing { .. }));
        assert!(fake.0.lock().unwrap()[0].starts_with("https://"), "the stream the chat chose was opened by the shared player");
        // the app, opened afterwards, finds the station playing; its stop key stops what the chat started
        let mut a = host(&cx);
        tick(&mut a);
        let shown = texts(&mut a);
        assert!(shown.contains("ON AIR"), "{shown}");
        // a station the chat keeps appears in the app's My stations
        tools.call("radio_save", &serde_json::json!({})).unwrap();
        let b = host(&cx);
        assert_eq!(b.app.tab_name(), "My stations");
        assert_eq!(b.app.station_names().len(), 1);
        key(&mut a, UiKey::Char('s'));
        assert_eq!(cx.radio().state(), RadioState::Idle);
        assert_eq!(tools.call("radio_stop", &serde_json::json!({})).unwrap(), "The radio was not playing.");
    }

    #[test]
    fn the_search_box_finds_stations_shows_them_as_the_last_entry_plays_one_and_keeps_one() {
        let (cx, fake) = cx("radio-sdk-find");
        let mut a = host(&cx);
        let wait_search = |a: &mut Host<RadioApp>| {
            iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || {
                tick(a);
                a.app.mode_name() != "search"
            });
        };
        // the key opens the box; an empty search says what to type and finds nothing
        key(&mut a, UiKey::Char('/'));
        assert_eq!(a.app.mode_name(), "find");
        key(&mut a, UiKey::Enter);
        assert_eq!(a.app.mode_name(), "browse", "an empty search closes the box");
        assert!(a.app.status_text().unwrap_or("").contains("Type a name"), "{:?}", a.app.status_text());
        // the button opens it too
        tap(&mut a, "Search (/)");
        assert_eq!(a.app.mode_name(), "find");
        typ(&mut a, "tamil");
        key(&mut a, UiKey::Enter);
        assert_eq!(a.app.mode_name(), "search", "the search runs on its own thread");
        wait_search(&mut a);
        assert!(!a.app.station_names().is_empty(), "the built-in Tamil list matches even with no internet");
        assert_eq!(a.app.tab(), a.app.base_tabs(), "the results are the entry after the languages and are shown");
        assert_eq!(a.app.tab_name(), "Search results");
        assert!(a.app.status_text().unwrap_or("").contains("tamil"), "{:?}", a.app.status_text());
        assert!(a.app.status_text().unwrap_or("").contains("No internet"), "the missing directory is said: {:?}", a.app.status_text());
        // the left and right keys walk onto and off the results; Enter plays the chosen one
        key(&mut a, UiKey::Right);
        assert_eq!(a.app.tab(), 0);
        key(&mut a, UiKey::Left);
        assert_eq!(a.app.tab(), a.app.base_tabs());
        key(&mut a, UiKey::Enter);
        wait(&cx, |s| matches!(s, RadioState::Playing { .. }));
        assert_eq!(fake.0.lock().unwrap().len(), 1);
        // a keeps it in My stations
        key(&mut a, UiKey::Char('a'));
        assert_eq!(CoreRadioPort::new(&cx).mine().len(), 1);
        assert!(cx.audit.recent(30).iter().any(|l| l.contains("radio.search")), "the search is audited");
        // a second search replaces the results
        key(&mut a, UiKey::Char('/'));
        typ(&mut a, "zzzzqqqq");
        key(&mut a, UiKey::Enter);
        wait_search(&mut a);
        assert!(a.app.station_names().is_empty());
        assert!(a.app.status_text().unwrap_or("").starts_with("No station matches"), "{:?}", a.app.status_text());
        cx.radio().stop();
    }

    #[test]
    fn a_certificate_is_trusted_only_after_the_person_confirms_and_can_be_forgotten() {
        let (cx, net, fp) = chain_world("radio-sdk-trust", None);
        let mut t = host_with(CoreRadioPort::new(&cx), 1280, 800);
        key(&mut t, UiKey::Enter);
        wait(&cx, |s| matches!(s, RadioState::Failed { .. }));
        tick_seen(&mut t, &cx);
        let shown = texts(&mut t);
        assert!(shown.contains("did not send its full certificate chain"), "{shown}");
        assert!(has_button(&mut t, "Review certificate…"));
        assert!(pin_of(&cx).is_none() && !row_says(&mut t, "Hello FM", "trusted certificate"));
        // the question: what the server showed, a plain warning, Cancel is where it starts
        tap(&mut t, "Review certificate…");
        assert_eq!((t.app.mode_name(), t.app.trust_focus()), ("trust", Some(0)));
        let shown = texts(&mut t);
        for needle in ["radios.example.org:8002", "Hello FM", "someone on your network could pretend to be it", &iyakki_tile_api::radio::fingerprint_groups(&fp)[..8]] {
            assert!(shown.contains(needle), "{needle}: {shown}");
        }
        assert!(has_button(&mut t, "Cancel") && has_button(&mut t, "Trust this certificate"));
        // letters do not answer it; Enter on the first button, Esc and Cancel store nothing
        key(&mut t, UiKey::Char('y'));
        key(&mut t, UiKey::Char('t'));
        assert!(t.app.mode_name() == "trust" && pin_of(&cx).is_none());
        key(&mut t, UiKey::Enter);
        assert!(t.app.mode_name() == "browse" && pin_of(&cx).is_none(), "Enter on the default Cancel");
        key(&mut t, UiKey::Char('t'));
        key(&mut t, UiKey::Esc);
        assert!(t.app.mode_name() == "browse" && pin_of(&cx).is_none());
        key(&mut t, UiKey::Char('t'));
        tap(&mut t, "Cancel");
        assert!(pin_of(&cx).is_none() && !audit_has(&cx, "radio.trust"), "cancelling stores and audits nothing");
        assert!(!matches!(cx.radio().state(), RadioState::Playing { .. }));
        assert!(!net.1.lock().unwrap().iter().any(|l| l.starts_with("tls ")), "no unchecked connection was made");
        // confirming: the exact certificate is kept with the station, audited in short form, and the station plays
        key(&mut t, UiKey::Char('t'));
        key(&mut t, UiKey::Right);
        assert_eq!(t.app.trust_focus(), Some(1));
        key(&mut t, UiKey::Enter);
        let pin = pin_of(&cx).expect("kept after the confirmation");
        assert_eq!((pin.host.as_str(), pin.port, pin.sha256.as_str()), ("radios.example.org", 8002, fp.as_str()));
        assert!(audit_has(&cx, "radio.trust") && audit_has(&cx, &iyakki_tile_api::radio::short_fingerprint(&fp)) && !cx.audit.recent(50).iter().any(|l| l.contains(&fp)));
        wait(&cx, |s| matches!(s, RadioState::Playing { .. }));
        tick_seen(&mut t, &cx);
        assert!(row_says(&mut t, "Hello FM", "trusted certificate"));
        assert!(has_button(&mut t, "Forget trust (f)"));
        // forgetting
        tap(&mut t, "Forget trust (f)");
        assert!(pin_of(&cx).is_none() && audit_has(&cx, "radio.trust.revoked"));
        cx.radio().stop();
        // and the other button of the question also works
        key(&mut t, UiKey::Enter);
        wait(&cx, |s| matches!(s, RadioState::Failed { .. }));
        tick_seen(&mut t, &cx);
        tap(&mut t, "Review certificate…");
        tap(&mut t, "Trust this certificate");
        assert!(pin_of(&cx).is_some());
        cx.radio().stop();
    }

    #[test]
    fn a_certificate_that_cannot_work_is_shown_but_cannot_be_trusted() {
        let (cx, _net, _) = chain_world("radio-sdk-trust-old", Some((2019, 2020)));
        let mut t = host_with(CoreRadioPort::new(&cx), 1280, 800);
        key(&mut t, UiKey::Enter);
        wait(&cx, |s| matches!(s, RadioState::Failed { .. }));
        tick_seen(&mut t, &cx);
        let shown = texts(&mut t);
        assert!(shown.contains("expired") && !has_button(&mut t, "Review certificate…") && shown.contains("cannot be trusted"), "{shown}");
        key(&mut t, UiKey::Char('t'));
        assert!(t.app.mode_name() == "browse" && pin_of(&cx).is_none());
    }
}
