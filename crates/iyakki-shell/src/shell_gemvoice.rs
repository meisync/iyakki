//! The Gemini voice assistant on every screen (EXPERIMENTAL, off by default; docs/GEMINI-PROVIDER.md): the start key (Super+V by
//! default, `FnKey::VoiceAssist`), a microphone button, Esc to end, the cards of the tools that ask (and the speaker question), and
//! the session line. The session itself runs on its own thread (`iyakki_apps::apps::gemvoice`, `iyakki_agent::geminilive_host`).
//!
//! * The red sign is not drawn here: the open microphone is in `clientmedia::indicator()`, which the shell's one red band already shows.
//! * A card is answered only by a press on its Allow or Deny (`Event::Tab`); nothing the person says can approve anything.
//! * Nothing starts unless the assistant is switched on (Settings -> Gemini voice), the person may use voice and is signed in. The
//!   session itself still needs the person's yes and a key; when it cannot start the one line it gives is shown here and the local
//!   voice answers instead.

use crate::stale_stats::mark_stale;
use super::*;
use iyakki_shared::geminilive_host::{Board, RunState, Running};

/// Click regions.
pub const ALLOW: usize = 1_361_001;
pub const DENY: usize = 1_361_002;
pub const STOP: usize = 1_361_003;
pub const MIC: usize = 1_361_004;
pub const DONE: usize = 1_361_005;
/// The small mode badge on the microphone button: listen by tap, or by the wake phrase (experimental).
pub const MODE: usize = 1_361_006;
/// The consent card of My IYAKKI (the default voice agent, opt-in): turn on and listen now, turn on, not now.
pub const CONSENT_LISTEN: usize = 1_361_007;
pub const CONSENT_ON: usize = 1_361_008;
pub const CONSENT_NOT_NOW: usize = 1_361_009;
/// The small arrow of the microphone button that opens its menu, and the three entries of the menu (Dictate, Read aloud, My IYAKKI).
pub const MENU: usize = 1_361_010;
pub const MENU_DICTATE: usize = 1_361_011;
pub const MENU_READ: usize = 1_361_012;
pub const MENU_MY: usize = 1_361_013;

/// How long the start key is kept down, in ticks (about 30 a second), for its release to mean press-to-talk.
pub const HOLD_TICKS: u64 = 15;

pub fn is_click(n: usize) -> bool {
    (ALLOW..=MENU_MY).contains(&n)
}

/// What the top-bar microphone button shows (its colour and its accessible name).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListenState {
    Idle,
    Listening,
    WakeArmed,
}

/// The accessible name of the microphone button.
pub fn listen_label(state: ListenState, wake_mode: bool) -> String {
    match state {
        ListenState::Listening => "Voice assistant: listening. Tap to stop.".into(),
        ListenState::WakeArmed => "Voice assistant: waiting for the wake phrase (experimental). Tap to listen now.".into(),
        ListenState::Idle if wake_mode => "Voice assistant: idle, wake phrase chosen (experimental) but not listening. Tap to listen now.".into(),
        ListenState::Idle => "Voice assistant: idle, listening by tap. Tap to listen now.".into(),
    }
}

/// The accessible name of the mode badge.
pub fn mode_label(wake_mode: bool) -> String {
    if wake_mode {
        "Listening mode: by the wake phrase (experimental). Switch to tap.".into()
    } else {
        "Listening mode: by tap. Switch to the wake phrase (experimental).".into()
    }
}

/// The menu arrow: a small square in the upper right corner of the button (the mode badge is the lower right one).
pub fn menu_arrow_rect(r: R, s: f32) -> R {
    let d = (r.w * 0.34).max(12.0 * s);
    R::new(r.x + r.w - d, r.y, d, d)
}

/// The accessible name of the menu arrow.
pub fn menu_label(open: bool) -> String {
    if open {
        "Microphone menu: open. Dictate, Read aloud, My IYAKKI. Press to close.".into()
    } else {
        "Microphone menu: Dictate, Read aloud, My IYAKKI. Press to open.".into()
    }
}

/// The accessible name of one entry of the menu.
pub fn menu_entry_label(a: iyakki_shared::micmenu::MicAction) -> String {
    use iyakki_shared::micmenu::MicAction;
    match a {
        MicAction::Dictate => "Dictate: speak and the words are written".into(),
        MicAction::Read => "Read aloud: read the copied text".into(),
        MicAction::MyIyakki => "My IYAKKI: listen now".into(),
    }
}

/// The mode badge: a small circle in the lower right corner of the button.
pub fn badge_rect(r: R, s: f32) -> R {
    let d = (r.w * 0.38).max(14.0 * s);
    R::new(r.x + r.w - d, r.y + r.h - d, d, d)
}

pub struct GvUi {
    pub board: Arc<Board>,
    pub running: Option<Running>,
    /// The last state shown, so a change is said once.
    shown: Option<RunState>,
    /// The cards on the board at the last look (a change redraws).
    cards: usize,
    /// Whether the key and the button are offered (read every couple of seconds).
    pub offered: bool,
    pub(super) looked: u64,
    /// The press of the start key that began a session: the tick it went down at. Its release after a hold hands the turn over.
    held: Option<u64>,
    /// My IYAKKI is on for this person (read with `offered`): the microphone button is offered for it even without Gemini.
    pub my_on: bool,
    /// The saved listening mode: the wake phrase (experimental) chosen, not tap only.
    pub wake_mode: bool,
    /// The core serves no Gemini session to this program (the split UI program: KI-30000): the button and the key then use My IYAKKI, or say so.
    unserved: bool,
    /// The person tapped the microphone while My IYAKKI is off: the consent card is up (the default voice agent, opt-in).
    pub consent: bool,
    /// The person may use voice at all (policy), read with `offered`: the microphone button is then always offered, for the default agent.
    pub voice_allowed: bool,
    /// The name of the chat model, for the consent card (read with `offered`).
    pub model: String,
    /// The idle timeout in seconds (0 never), for the consent card.
    pub idle_s: u32,
    /// The drop-down of the microphone button is open (Dictate, Read aloud, My IYAKKI).
    pub menu: bool,
    /// Where the button was drawn at the last frame, so the menu hangs under it.
    pub menu_anchor: Option<R>,
}

/// The agent the microphone, the start key and the Voice tile's Talk use, in this order: Gemini live when the person turned it on and the core serves it,
/// else My IYAKKI (the default, which answers with the chat model of Settings -> Models).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceAgent {
    GeminiLive,
    MyIyakki,
}

impl VoiceAgent {
    /// The words of the status line and the settings page.
    pub fn label(self) -> &'static str {
        match self {
            VoiceAgent::GeminiLive => "Gemini live (experimental)",
            VoiceAgent::MyIyakki => "My IYAKKI (default)",
        }
    }
}

/// The question of the consent card, in words: what it does and what it does not.
pub fn consent_question(model: &str, idle_s: u32) -> String {
    let m = if model.trim().is_empty() { "the chat model of Settings -> Models" } else { model.trim() };
    let stop = if idle_s == 0 { "until you stop it".to_string() } else { format!("until you stop it or it has been idle for {}", iyakki_shared::voice::idle_words(idle_s)) };
    format!("Turn on My IYAKKI voice assistant? It listens only after you press Talk, then keeps listening {stop}. It answers with {m}, and nothing is recorded to disk.")
}

impl Default for GvUi {
    fn default() -> GvUi {
        GvUi { board: Board::new(), running: None, shown: None, cards: 0, offered: false, looked: 0, held: None, my_on: false, wake_mode: false, unserved: false, consent: false, voice_allowed: false, model: String::new(), idle_s: 60, menu: false, menu_anchor: None }
    }
}

impl GvUi {
    pub fn open(&self) -> bool {
        self.running.as_ref().is_some_and(|r| !r.finished())
    }
}

impl Shell {
    /// On every heartbeat: follow the settings (is the key offered, which key), tell the board whether the person is at the screen,
    /// say what the session did, redraw when a card comes or goes.
    pub(super) fn gv_tick(&mut self) {
        // a choice of the microphone menu that the chat tool made and the person approved: run it as the tap does
        if self.session.is_some() {
            if let Some(a) = iyakki_apps::agent().wake_take_tool_mic_request().as_deref().and_then(iyakki_shared::micmenu::MicAction::parse) {
                self.mic_menu_pick(a);
            }
        }
        let Some(cx) = self.cx() else {
            self.gv.board.set_present(false);
            if self.gv.running.is_some() {
                // signed out: the session ends with the person (through its handle, which is the core's)
                if let Some(r) = &self.gv.running {
                    r.stop();
                }
            }
            return;
        };
        self.gv.board.set_present(!self.is_locked());
        if self.gv.looked == 0 || self.tick.saturating_sub(self.gv.looked) >= 60 {
            self.gv.looked = self.tick.max(1);
            let offered = iyakki_apps::apps::gemvoice::offered(&cx);
            if offered != self.gv.offered {
                self.gv.offered = offered;
                mark_stale!(self);
            }
            let v = self.env.voice_settings();
            self.gv.idle_s = v.my_idle_s;
            let (my_on, wake_mode) = (cx.session.policy.voice && v.my_on, v.my_wake);
            if cx.session.policy.voice != self.gv.voice_allowed {
                self.gv.voice_allowed = cx.session.policy.voice;
                mark_stale!(self);
            }
            if (my_on, wake_mode) != (self.gv.my_on, self.gv.wake_mode) {
                self.gv.my_on = my_on;
                self.gv.wake_mode = wake_mode;
                mark_stale!(self);
            }
            self.gv.model = self.core.app_data().get(&cx.session.user, "chat", "model").unwrap_or_default();
            let name = iyakki_apps::apps::gemvoice::key_name(&cx);
            // the chord stays the shell's while the assistant is off: the key then says it is off and is never typed into the page in focus
            iyakki_apps::input::set_voice_chord(Some(name.as_str()));
        }
        let current = self.gv.running.as_ref().map(|r| (r.state(), r.finished()));
        if let Some((st, finished)) = current {
            if self.gv.shown.as_ref() != Some(&st) {
                self.gv.shown = Some(st.clone());
                match &st {
                    RunState::Fallback(line) if line == iyakki_agent_api::facets_b6::UNAVAILABLE_B6 => {
                        // the core serves no Gemini session to this program: say what that means (never the raw sentence) and let the button open My IYAKKI
                        self.gv.unserved = true;
                        // the default agent answers: one tap lands on the My IYAKKI page (or on its consent card when it was never turned on)
                        self.voice_tap();
                        self.say_info(format!("Gemini live voice (experimental) is not served by this program; the microphone uses {}.", VoiceAgent::MyIyakki.label()));
                    }
                    RunState::Fallback(line) => self.say(line.clone()),
                    RunState::Ended(line) => self.say_info(line.clone()),
                    RunState::Open => self.say_info("Gemini voice (EXPERIMENTAL): the microphone is open. Esc ends it."),
                    RunState::Connecting => {}
                }
                mark_stale!(self);
            }
            if finished {
                self.gv.running = None;
                self.gv.board.clear();
                mark_stale!(self);
            }
        }
        let n = self.gv.board.pending().len();
        if n != self.gv.cards {
            self.gv.cards = n;
            mark_stale!(self);
        }
    }

    /// The start key went down. A tap starts (or ends) a session as it always did; the key kept down after it started one is press-to-talk:
    /// its release hands the turn over (`gv_release`).
    pub(super) fn gv_press(&mut self) {
        if self.voice_agent() == VoiceAgent::MyIyakki {
            return self.my_default_start();
        }
        let was_open = self.gv.open();
        self.gv_toggle();
        self.gv.held = (!was_open && self.gv.open()).then_some(self.tick);
    }

    /// The start key was let go. Held for at least `HOLD_TICKS` (about half a second) after it started the session: "done talking", the turn
    /// is handed over and the session ends after the answer. A tap does nothing here: the session stays open until the key, the button or
    /// Esc ends it. Hands-free end of speech is a different row (the level gate).
    pub(super) fn gv_release(&mut self) {
        let Some(at) = self.gv.held.take() else { return };
        if self.tick.saturating_sub(at) >= HOLD_TICKS && self.gv.open() {
            self.gv_done();
        }
    }

    /// Whether the top bar offers the microphone button: a voice assistant (Gemini voice or My IYAKKI) is on.
    /// The person's voice policy is read from the session here, not from the copy the heartbeat refreshes, so the sign has its place from the
    /// very first frame after sign-in and the speaker never moves under a tap (KI-35302).
    pub(super) fn voice_button_offered(&self) -> bool {
        let allowed = self.session.as_ref().is_some_and(|s| s.policy.voice);
        self.gv.offered || self.gv.my_on || self.gv.voice_allowed || allowed || self.gv.open()
    }

    /// What the button shows now.
    pub(super) fn listen_state(&self) -> ListenState {
        if self.gv.open() || matches!(self.screen, Screen::App(_, PApp::Voice)) && self.gv.my_on {
            ListenState::Listening
        } else if self.gv.wake_mode && self.wake.sign {
            ListenState::WakeArmed
        } else {
            ListenState::Idle
        }
    }

    /// Which agent the microphone uses now (the rule of the owner, 2026-12-17): Gemini live only when the person turned it on and the core serves it.
    pub(super) fn voice_agent(&self) -> VoiceAgent {
        // read fresh: the key can come before the next heartbeat has looked at the settings
        let offered = self.cx().map(|cx| iyakki_apps::apps::gemvoice::offered(&cx)).unwrap_or(self.gv.offered);
        if self.gv.open() || (offered && !self.gv.unserved) {
            VoiceAgent::GeminiLive
        } else {
            VoiceAgent::MyIyakki
        }
    }

    /// The button's tap (and the start key): the agent of `voice_agent`. My IYAKKI is opt-in: when it was never turned on the page opens with a consent card.
    pub(super) fn voice_tap(&mut self) {
        if self.voice_agent() == VoiceAgent::GeminiLive {
            return self.gv_toggle();
        }
        self.my_default_start();
    }

    /// One entry of the microphone menu (or the chat tool's approved request). Everything goes through the paths the plain button uses: the Voice right,
    /// the consent card of My IYAKKI, the Voice tile that opens the microphone through the core (the red sign shows then), and one audit line (names only,
    /// never what was said or read).
    pub(super) fn mic_menu_pick(&mut self, a: iyakki_shared::micmenu::MicAction) {
        use iyakki_shared::micmenu::MicAction;
        self.gv.menu = false;
        mark_stale!(self);
        let Some(s) = &self.session else { return };
        if self.is_locked() {
            return;
        }
        if !s.policy.voice {
            return self.say("Voice is not allowed for this account.");
        }
        let user = s.user.clone();
        let text = if a == MicAction::Read {
            match crate::ui::clipboard::latest().filter(|t| !t.trim().is_empty()) {
                Some(t) => t,
                None => return self.say_info("Copy the text you want read first (select it, then Ctrl+C), then choose Read aloud."),
            }
        } else {
            String::new()
        };
        self.env.audit.record(&user, "voice.mic_menu", a.name());
        match a {
            MicAction::MyIyakki => self.my_default_start(),
            MicAction::Dictate | MicAction::Read => {
                iyakki_apps::agent().wake_request_mic(a.name(), &text);
                if matches!(self.screen, Screen::App(_, PApp::Voice)) {
                    // the tile is made again so it takes the request
                    self.go_home();
                }
                self.open(PApp::Voice);
                if !matches!(self.screen, Screen::App(_, PApp::Voice)) {
                    let _ = iyakki_apps::agent().wake_take_mic_request();
                    self.say_info("The Voice tile could not open here.");
                } else {
                    self.say_info(format!("Voice: {}. The microphone sign shows while it is open.", a.label()));
                }
            }
        }
    }

    /// The default agent: straight to Talk when My IYAKKI is on, else the page and one consent card (never turned on silently).
    fn my_default_start(&mut self) {
        let Some(s) = &self.session else { return };
        if self.is_locked() {
            return;
        }
        if !s.policy.voice {
            return self.say("Voice is not allowed for this account.");
        }
        if !self.gv.my_on {
            self.gv.consent = true;
            self.open(PApp::Voice);
            self.say_info(format!("Voice: {}. It is off: the card asks you first.", VoiceAgent::MyIyakki.label()));
            mark_stale!(self);
            return;
        }
        self.my_open_talk();
    }

    /// Open the My IYAKKI page and start the Talk path (the Voice tile takes the request, as the wake phrase's does).
    fn my_open_talk(&mut self) {
        if matches!(self.screen, Screen::App(_, PApp::Voice)) {
            return;
        }
        iyakki_apps::agent().wake_request_session();
        self.open(PApp::Voice);
        if !matches!(self.screen, Screen::App(_, PApp::Voice)) {
            let _ = iyakki_apps::agent().wakelisten_take_session_request();
            self.say_info("The Voice tile could not open here.");
        } else {
            self.say_info(format!("Voice: {}. Answers with the chat model of Settings -> Models.", VoiceAgent::MyIyakki.label()));
        }
        mark_stale!(self);
    }

    /// The consent card was answered. Turning it on needs an administrator (as the page's switch does); "Not now" leaves it off.
    pub(super) fn my_consent(&mut self, id: usize) {
        self.gv.consent = false;
        let Some(s) = &self.session else { return };
        let (user, may) = (s.user.clone(), s.policy.manage_settings);
        if id == CONSENT_NOT_NOW {
            self.say_info("My IYAKKI stays off. Tap the microphone again to be asked, or turn it on in Settings -> Voice.");
        } else if !may {
            self.say("Only an administrator can turn My IYAKKI on (Settings -> Voice). It stays off.");
        } else {
            let done = self.env.settings().lock().unwrap_or_else(|e| e.into_inner()).update(|s| s.voice.my_on = true);
            match done {
                Ok(_) => {
                    self.env.audit.record(&user, "voice.assistant", "on (consent card of the microphone)");
                    self.gv.my_on = true;
                    if id == CONSENT_LISTEN {
                        // the page is already open under the card: the Voice tile is re-made so it takes the Talk request
                        self.go_home();
                        self.my_open_talk();
                    } else {
                        self.say_info("My IYAKKI is on. It listens only after you press Talk.");
                    }
                }
                Err(e) => self.say(format!("My IYAKKI could not be turned on: {e}")),
            }
        }
        mark_stale!(self);
    }

    /// The mode badge: switch between listening by tap and by the wake phrase (EXPERIMENTAL). The choice is saved in the voice settings
    /// through the core (`wake_set_opt_in`, which refuses with the reason when there is no wake model, and stays on tap).
    pub(super) fn gv_mode_toggle(&mut self) {
        let Some(s) = &self.session else { return };
        let (user, may) = (s.user.clone(), s.policy.manage_settings);
        if self.env.voice_settings().my_wake {
            let _ = self.env.services.wake_set_opt_in(false);
            self.env.audit.record(&user, "voice.assistant", "wake-off");
            self.say_info("Voice assistant: listening by tap. The wake phrase is off.");
        } else if !may {
            self.say("Only an administrator can switch the wake phrase on (Settings -> Voice). Staying on tap.");
        } else {
            match self.env.services.wake_set_opt_in(true) {
                Ok(_) => {
                    self.env.audit.record(&user, "voice.assistant", "wake-on");
                    self.say_info("Voice assistant: listening by the wake phrase \"My IYAKKI\" (EXPERIMENTAL, it may miss you or wake by mistake). A red sign shows while the microphone is open. Tap the button to listen now.");
                }
                Err(why) => self.say(format!("The wake phrase (experimental) cannot be used: {why}. Staying on tap: tap the microphone button to listen.")),
            }
        }
        self.gv.looked = 0;
        mark_stale!(self);
    }

    /// The start key or the microphone button: start a session, or end the open one.
    pub(super) fn gv_toggle(&mut self) {
        let Some(cx) = self.cx() else { return };
        if self.gv.open() {
            return self.gv_stop();
        }
        if !iyakki_apps::apps::gemvoice::offered(&cx) {
            return self.say_info("The Gemini voice assistant (EXPERIMENTAL) is off. Turn it on in Settings -> Gemini voice.");
        }
        if self.is_locked() {
            return;
        }
        if self.gv.unserved {
            return self.say_info("Gemini live voice is experimental and not available in this program yet. Use the My IYAKKI voice assistant (Settings -> Voice).");
        }
        self.gv.shown = None;
        self.gv.running = Some(iyakki_apps::apps::gemvoice::start(&cx, self.gv.board.clone()));
        self.say_info("Gemini voice (EXPERIMENTAL): connecting. Esc ends it.");
        mark_stale!(self);
    }

    /// The wake phrase was heard: when the person opted in to the hand-off (and the assistant is on), chime and open a session.
    /// Returns whether it took the wake (else the Voice tile gets it as before).
    pub(super) fn gv_wake_handoff(&mut self) -> bool {
        let Some(cx) = self.cx() else { return false };
        if self.gv.open() || !iyakki_apps::apps::gemvoice::offered(&cx) || !iyakki_apps::apps::gemvoice::wake_handoff(&cx) {
            return false;
        }
        let _ = crate::cues::start(&*self.core, &self.cloud, iyakki_core_api::soundtypes::Cue::Notify);
        self.env.audit.record(&cx.session.user, "voice.session", "opened by the wake phrase (EXPERIMENTAL hand-off)");
        self.gv_toggle();
        true
    }

    pub(super) fn gv_stop(&mut self) {
        if let Some(r) = &self.gv.running {
            r.stop();
        }
        mark_stale!(self);
    }

    /// "I am done talking": the turn is handed over and the session ends after the answer.
    pub(super) fn gv_done(&mut self) {
        if let Some(r) = &self.gv.running {
            r.finish_turn();
        }
    }

    pub(super) fn gv_event(&mut self, id: usize) {
        match id {
            MIC => {
                self.gv.menu = false;
                self.voice_tap()
            }
            MENU => self.gv.menu = !self.gv.menu,
            MENU_DICTATE => self.mic_menu_pick(iyakki_shared::micmenu::MicAction::Dictate),
            MENU_READ => self.mic_menu_pick(iyakki_shared::micmenu::MicAction::Read),
            MENU_MY => self.mic_menu_pick(iyakki_shared::micmenu::MicAction::MyIyakki),
            MODE => self.gv_mode_toggle(),
            CONSENT_LISTEN | CONSENT_ON | CONSENT_NOT_NOW => self.my_consent(id),
            STOP => self.gv_stop(),
            DONE => self.gv_done(),
            ALLOW | DENY => {
                let Some(card) = self.gv.board.pending().into_iter().next() else { return };
                self.gv.board.press(&card.id, id == ALLOW);
                if let Some(s) = &self.session {
                    self.env.audit.record(&s.user, "voice.card", &format!("{} {}", card.name, if id == ALLOW { "allowed" } else { "denied" }));
                }
            }
            _ => {}
        }
        mark_stale!(self);
    }
}

/// Draws the card of the oldest tool that waits (Allow, Deny), the session line (Done talking, Stop) and the microphone button.
/// `row` is the number of signs stacked at the bottom left (the card sits above them, centred).
/// `in_bar`: the top bar carries the microphone button (the corner one is left out then).
pub(crate) fn render(ui: &GvUi, g: &mut Gfx, w: u32, h: u32, s: f32, in_bar: bool) {
    let (wf, hf) = (w as f32, h as f32);
    let size = 14.0 * s;
    if ui.menu && !ui.consent {
        if let Some(a) = ui.menu_anchor {
            use iyakki_shared::micmenu::MicAction;
            let entries = [(MicAction::Dictate, MENU_DICTATE), (MicAction::Read, MENU_READ), (MicAction::MyIyakki, MENU_MY)];
            let mw = entries.iter().map(|(m, _)| g.text_width(size, m.label(), Face::Bold)).fold(0.0, f32::max) + 36.0 * s;
            let rh = size * 2.4;
            let r = R::new((a.x + a.w - mw).max(8.0 * s), a.y + a.h + 8.0 * s, mw, rh * 3.0 + 12.0 * s);
            g.hit(r, Event::Tick, "Microphone menu");
            g.rrect(r.x, r.y, r.w, r.h, 12.0 * s, rgb(34, 30, 40));
            g.rrect_outline(r.x, r.y, r.w, r.h, 12.0 * s, 1.2 * s, rgb(90, 96, 110));
            for (i, (m, id)) in entries.iter().enumerate() {
                let er = R::new(r.x + 6.0 * s, r.y + 6.0 * s + rh * i as f32, r.w - 12.0 * s, rh);
                if g.hovered(er) {
                    g.rrect(er.x, er.y, er.w, er.h, 8.0 * s, rgb(52, 58, 76));
                }
                g.text(er.x + 12.0 * s, er.y + (er.h - g.line_height(size, Face::Bold)) / 2.0, size, TEXT, m.label(), Face::Bold);
                g.hit(er, Event::Tab(*id), &menu_entry_label(*m));
            }
        }
    }
    if ui.consent {
        let cw = (wf - 32.0 * s).min(620.0 * s);
        let q = consent_question(&ui.model, ui.idle_s);
        let lines = g.wrap(size, &q, Face::Sans, cw - 32.0 * s);
        let lh = g.line_height(size, Face::Sans);
        let ch = 26.0 * s + 22.0 * s + lh * lines.len() as f32 + 22.0 * s + 40.0 * s;
        let r = R::new((wf - cw) / 2.0, 64.0 * s, cw, ch);
        g.hit(r, Event::Tick, "My IYAKKI voice assistant: turn on?");
        g.rrect(r.x, r.y, r.w, r.h, 14.0 * s, rgb(34, 30, 40));
        g.rrect_outline(r.x, r.y, r.w, r.h, 14.0 * s, 1.6 * s, rgb(255, 190, 60));
        g.text(r.x + 16.0 * s, r.y + 12.0 * s, size, TEXT, "My IYAKKI (default voice agent)", Face::Bold);
        let mut y = r.y + 12.0 * s + lh + 10.0 * s;
        for l in &lines {
            g.text(r.x + 16.0 * s, y, size, MUTED, l, Face::Sans);
            y += lh;
        }
        let by = r.y + r.h - 16.0 * s - size * 2.1;
        let b1 = g.button(r.x + 16.0 * s, by, size, "Turn on and start listening", ACCENT_MAIN, Event::Tab(CONSENT_LISTEN));
        let b2 = g.button(r.x + 28.0 * s + b1, by, size, "Turn on", ACCENT_MAIN, Event::Tab(CONSENT_ON));
        g.button(r.x + 40.0 * s + b1 + b2, by, size, "Not now", MUTED, Event::Tab(CONSENT_NOT_NOW));
        return;
    }
    if let Some(card) = ui.board.pending().into_iter().next() {
        let cw = (wf - 32.0 * s).min(560.0 * s);
        let lines = g.wrap(size, &card.summary, Face::Sans, cw - 32.0 * s);
        let shown: Vec<&String> = lines.iter().take(4).collect();
        let lh = g.line_height(size, Face::Sans);
        let ch = 26.0 * s + 22.0 * s + lh * shown.len() as f32 + 22.0 * s + 40.0 * s;
        let r = R::new((wf - cw) / 2.0, 64.0 * s, cw, ch);
        g.hit(r, Event::Tick, "Gemini voice: a tool asks");
        g.rrect_glow(r.x, r.y, r.w, r.h, 14.0 * s, 10.0 * s, [255, 190, 60, 90]);
        g.rrect(r.x, r.y, r.w, r.h, 14.0 * s, rgb(34, 30, 40));
        g.rrect_outline(r.x, r.y, r.w, r.h, 14.0 * s, 1.6 * s, rgb(255, 190, 60));
        let head = g.fit(size, "Gemini voice (EXPERIMENTAL) asks. Only your press answers.", Face::Bold, cw - 32.0 * s);
        g.text(r.x + 16.0 * s, r.y + 12.0 * s, size, TEXT, &head, Face::Bold);
        let mut y = r.y + 12.0 * s + lh + 10.0 * s;
        for l in shown {
            g.text(r.x + 16.0 * s, y, size, MUTED, l, Face::Sans);
            y += lh;
        }
        let by = r.y + r.h - 16.0 * s - size * 2.1;
        let bw = g.button(r.x + 16.0 * s, by, size, "Allow", ACCENT_MAIN, Event::Tab(ALLOW));
        g.button(r.x + 16.0 * s + bw + 12.0 * s, by, size, "Deny", ERR, Event::Tab(DENY));
        return;
    }
    if ui.open() {
        let text = "Gemini voice (EXPERIMENTAL)";
        let tw = g.text_width(size, text, Face::Bold) + 24.0 * s;
        let bh = size * 2.1;
        let x = wf - 16.0 * s - tw - 2.0 * (g.text_width(size, "Done talking", Face::Bold) + size * 1.7) - 24.0 * s;
        let y = hf - 56.0 * s - bh;
        g.text(x.max(8.0 * s), y + (bh - g.line_height(size, Face::Bold)) / 2.0, size, TEXT, text, Face::Bold);
        let bx = x.max(8.0 * s) + tw;
        let bw = g.button(bx, y, size, "Done talking", ACCENT_MAIN, Event::Tab(DONE));
        g.button(bx + bw + 12.0 * s, y, size, "Stop (Esc)", ERR, Event::Tab(STOP));
    } else if ui.offered && !in_bar {
        let label = "Mic";
        let bw = g.text_width(size, label, Face::Bold) + size * 1.7;
        g.button(wf - 16.0 * s - bw, hf - 56.0 * s - size * 2.1, size, label, MUTED, Event::Tab(MIC));
    }
}
