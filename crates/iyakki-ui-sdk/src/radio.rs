//! The radio's port: what an SDK app needs of the internet radio, and nothing else. The app never opens a stream, a sound card, a station file or
//! a directory search itself (the core rule): it is handed a [`RadioPort`], and the port is the core's. The data types are the facade's own
//! (`Station`, `CertProblem`, `Holder`, `RadioState`), so the SDK app and the older RADIO tile share one model.
//!
//! The older tile's port (`iyakki_tile_api::radio::RadioPort`) lends out channels and a shared "sound gate"; this one is plain calls an app can
//! make from `event` and `view` without threads: a search or a stop of the player in the way is *started* with one call and *asked for* with
//! another (`search_answer`, `stop_answer`), so the same port works behind a tile's single `call` door and in a browser.
//!
//! [`MemRadio`] is the in-memory port for tests and the browser preview. Clones share one state, so a test keeps a handle, hands the other to the
//! app, and changes what the "player" says while the app runs. Every call that changes something is written to its log (`calls()`).

use std::cell::RefCell;
use std::rc::Rc;

pub use iyakki_tile_api::radio::{date_text, fingerprint_groups, host_of, short_fingerprint, CertPin, CertProblem, Holder, RadioState, Station, BANDS};

/// What a search answers: the stations found as `(name, address)`, and a note when the directory was partly out of reach.
pub type SearchAnswer = (Vec<(String, String)>, Option<String>);

/// A language of the built-in lists: its name and its stations `(name, address)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lang {
    pub name: String,
    pub stations: Vec<(String, String)>,
}

impl Lang {
    pub fn new(name: &str, stations: &[(&str, &str)]) -> Lang {
        Lang { name: name.to_string(), stations: stations.iter().map(|(n, u)| (n.to_string(), u.to_string())).collect() }
    }
}

/// The keys of a keyboard or headset that act on the player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKey {
    PlayPause,
    Next,
    Prev,
    Stop,
}

/// What the app may ask the core for. The port knows who is signed in; the app never names a person.
pub trait RadioPort {
    // ---- the player
    fn state(&mut self) -> RadioState;
    /// A station is starting or playing (not stopped, not failed).
    fn is_active(&mut self) -> bool;
    fn is_paused(&mut self) -> bool;
    /// Why the failed station's secure connection was stopped, with what the person needs to decide about trusting its certificate.
    fn cert_problem(&mut self) -> Option<CertProblem>;
    fn volume(&mut self) -> u8;
    fn set_volume(&mut self, v: u8);
    fn levels(&mut self) -> [f32; BANDS];
    /// Carry on after a pause. False when nothing was paused.
    fn resume(&mut self) -> bool;
    /// Pause. False when nothing was playing.
    fn pause(&mut self) -> bool;
    fn stop(&mut self);
    /// Start a station (the app checked the address with [`RadioPort::allows_host`] first).
    fn play(&mut self, station: &Station);
    /// What the status line adds while the radio recovers ("Reconnecting 1 of 2", "Switched to NAME"), if anything.
    fn notice(&mut self) -> Option<String> {
        None
    }
    /// May this account reach the host of a station?
    fn allows_host(&mut self, host: &str) -> bool;
    // ---- the person's own list
    fn mine(&mut self) -> Vec<Station>;
    fn add(&mut self, name: &str, url: &str) -> Result<Station, String>;
    fn remove(&mut self, name: &str) -> Result<(), String>;
    /// Keep the certificate the person approved with the station.
    fn trust(&mut self, base: &Station, problem: &CertProblem) -> Result<Station, String>;
    fn forget_trust(&mut self, name: &str) -> Result<Station, String>;
    // ---- the directory (a search takes seconds: start it, then ask for the answer)
    fn search(&mut self, words: &str);
    /// The answer of the search that was started, once, when it has come; `None` while it runs.
    fn search_answer(&mut self) -> Option<SearchAnswer>;
    /// Give the search up.
    fn search_cancel(&mut self);
    // ---- the audio add-on (AAC), which the person installs by a click
    fn addon_installed(&mut self) -> bool;
    /// Does a station of the preset list need the audio add-on (AAC or HLS)?
    fn url_needs_addon(&mut self, url: &str) -> bool;
    /// Is this failure text the one that says the audio add-on is missing?
    fn failure_needs_addon(&mut self, why: &str) -> bool;
    /// Everything the screen reads at a heartbeat, in one answer. The default asks the single calls (a fake, a port of an older core); a port over
    /// the real core makes it ONE round trip.
    fn snapshot(&mut self) -> crate::bgradio::RadioSnapshot {
        let state = self.state();
        let failure_needs_addon = match &state {
            RadioState::Failed { why, .. } => self.failure_needs_addon(why),
            _ => false,
        };
        crate::bgradio::RadioSnapshot { served: true, cert_problem: self.cert_problem(), active: self.is_active(), paused: self.is_paused(), volume: self.volume(), levels: self.levels(), notice: self.notice(), addon_installed: self.addon_installed(), failure_needs_addon, state }
    }
    /// A reader of the same snapshot that a worker thread may call (see [`crate::bgradio::BgRadio`]): `None` when the port cannot be asked from
    /// another thread (a fake, a WASM tile); the app then reads `snapshot` itself.
    fn snapshot_reader(&mut self) -> Option<crate::bgradio::SnapshotReader> {
        None
    }
    /// Where the audio add-on is installed (F-SDK-233): the route (the shell page that installs) and the item on it. The app asks the shell to open it
    /// when the person presses Install; the port names it, so the app holds no route of the machine. The default is the media tools of the Store's Setup
    /// page. To remove: delete this method, the Mem field and the app's use of it.
    fn addon_installer(&mut self) -> (String, String) {
        ("quickinstall".to_string(), "ffmpeg".to_string())
    }
    // ---- the speaker question
    /// Whatever would be locked out by, or lock out, a new radio player now (another player of IYAKKI, a program outside it, the browser's page).
    fn holder(&mut self) -> Option<Holder>;
    /// Start stopping the holder (an own player cleanly, a program outside by its owner of the open stream); `wait_secs` is how long an own player gets.
    fn stop_holder(&mut self, holder: &Holder, wait_secs: u64);
    /// The end of that stop, once: the calm sentence, or why not; `None` while it runs.
    fn stop_answer(&mut self) -> Option<Result<String, String>>;
    // ---- the lists and the audit
    /// The preset stations by language (the data stays with the core).
    fn languages(&mut self) -> Vec<Lang>;
    /// One audit line of the signed-in person.
    fn audit(&mut self, action: &str, subject: &str);
}

struct Mem {
    /// A test's stand-in for the core's snapshot call from a worker thread (None: the port is read directly, as a WASM tile is).
    reader: Option<std::sync::Arc<dyn Fn() -> crate::bgradio::RadioSnapshot + Send + Sync>>,
    /// How many times the player's levels were read (a test counts what a mouse move costs).
    level_reads: u32,
    log: Vec<String>,
    state: RadioState,
    active: bool,
    paused: bool,
    volume: u8,
    levels: [f32; BANDS],
    notice: Option<String>,
    mine: Vec<Station>,
    deny: Vec<String>,
    problem: Option<CertProblem>,
    add_error: Option<String>,
    search_running: bool,
    search_answer: Option<SearchAnswer>,
    addon: bool,
    installer: Option<(String, String)>,
    holder: Option<Holder>,
    stops: Vec<String>,
    stop_result: Result<String, String>,
    stop_pending: Option<Result<String, String>>,
    langs: Vec<Lang>,
}

/// The in-memory radio port (see the module text). The fake "speaker" has no real sound: `play` makes the state `Playing` at once.
#[derive(Clone)]
pub struct MemRadio(Rc<RefCell<Mem>>);

impl Default for MemRadio {
    fn default() -> Self {
        MemRadio::new()
    }
}

impl MemRadio {
    /// Tests: the port can be read from a worker thread, and `f` is what the core answers there.
    pub fn set_reader(&self, f: std::sync::Arc<dyn Fn() -> crate::bgradio::RadioSnapshot + Send + Sync>) {
        self.0.borrow_mut().reader = Some(f);
    }

    /// How many times the levels were read so far.
    pub fn level_reads(&self) -> u32 {
        self.0.borrow().level_reads
    }

    /// Two small languages, no stations of the person's own, nothing playing, volume 50, the audio add-on in place.
    pub fn new() -> MemRadio {
        let langs = vec![
            Lang::new("Alpha", &[("Alpha One", "https://alpha.example.org/one.mp3"), ("Alpha Two", "https://alpha.example.org/two.aac")]),
            Lang::new("Beta", &[("Beta One", "https://beta.example.org/one.mp3")]),
        ];
        MemRadio::with_languages(langs)
    }

    pub fn with_languages(langs: Vec<Lang>) -> MemRadio {
        MemRadio(Rc::new(RefCell::new(Mem {
            reader: None,
            level_reads: 0,
            log: Vec::new(),
            state: RadioState::Idle,
            active: false,
            paused: false,
            volume: 50,
            levels: [0.3; BANDS],
            notice: None,
            mine: Vec::new(),
            deny: Vec::new(),
            problem: None,
            add_error: None,
            search_running: false,
            search_answer: None,
            addon: true,
            installer: None,
            holder: None,
            stops: Vec::new(),
            stop_result: Ok("Stopped.".to_string()),
            stop_pending: None,
            langs,
        })))
    }

    /// Four languages of six stations and three stations of the person's own: the data of the browser preview and of the pictures.
    pub fn demo() -> MemRadio {
        let lang = |name: &str, tag: &str| {
            let stations: Vec<(String, String)> = (1..=6).map(|i| (format!("{name} FM {i}"), format!("https://{tag}{i}.example.org/live.{}", if i % 4 == 0 { "aac" } else { "mp3" }))).collect();
            Lang { name: name.to_string(), stations }
        };
        let r = MemRadio::with_languages(vec![lang("Tamil", "ta"), lang("Telugu", "te"), lang("English", "en"), lang("Hindi", "hi")]);
        r.set_mine(vec![Station::new("Jazz FM", "https://jazz.example.org/live.mp3"), Station::new("Morning Show", "https://morning.example.org/live.mp3"), Station::new("Old Songs", "https://old.example.org/stream")]);
        r
    }

    // ---- what a test sets
    pub fn set_mine(&self, v: Vec<Station>) {
        self.0.borrow_mut().mine = v;
    }
    pub fn set_state(&self, s: RadioState) {
        self.0.borrow_mut().state = s;
    }
    pub fn set_active(&self, on: bool) {
        self.0.borrow_mut().active = on;
    }
    pub fn set_paused(&self, on: bool) {
        self.0.borrow_mut().paused = on;
    }
    pub fn set_levels(&self, v: [f32; BANDS]) {
        self.0.borrow_mut().levels = v;
    }
    pub fn set_notice(&self, n: Option<&str>) {
        self.0.borrow_mut().notice = n.map(str::to_string);
    }
    pub fn set_problem(&self, p: Option<CertProblem>) {
        self.0.borrow_mut().problem = p;
    }
    /// The next `add` is refused with this sentence (`None` clears it).
    pub fn set_add_error(&self, e: Option<&str>) {
        self.0.borrow_mut().add_error = e.map(str::to_string);
    }
    pub fn deny_host(&self, host: &str) {
        self.0.borrow_mut().deny.push(host.to_string());
    }
    pub fn set_addon(&self, on: bool) {
        self.0.borrow_mut().addon = on;
    }
    /// Name the route and item the audio installer opens (a test of the port call); unset it is the trait's default.
    pub fn set_installer(&self, route: &str, item: &str) {
        self.0.borrow_mut().installer = Some((route.to_string(), item.to_string()));
    }
    /// Somebody holds the speaker (or nobody does).
    pub fn set_holder(&self, h: Option<Holder>) {
        self.0.borrow_mut().holder = h;
    }
    /// How the next stop of the holder ends; an `Ok` also lets go of the speaker.
    pub fn set_stop_result(&self, r: Result<String, String>) {
        self.0.borrow_mut().stop_result = r;
    }
    /// The directory answers the search that was started.
    pub fn answer_search(&self, found: Vec<(&str, &str)>, note: Option<&str>) {
        self.0.borrow_mut().search_answer = Some((found.iter().map(|(n, u)| (n.to_string(), u.to_string())).collect(), note.map(str::to_string)));
    }

    // ---- what a test reads
    /// Every change the app asked for, oldest first: `play NAME URL`, `stop`, `pause`, `resume`, `volume N`, `add NAME`, `remove NAME`,
    /// `trust NAME HOST`, `forget NAME`, `search WORDS`, `search cancel`, `stop-holder SAYS`, `audit ACTION SUBJECT`.
    pub fn calls(&self) -> Vec<String> {
        self.0.borrow().log.clone()
    }
    /// What the holders were when they were asked to stop (their `says` text).
    pub fn stops(&self) -> Vec<String> {
        self.0.borrow().stops.clone()
    }
    pub fn mine_names(&self) -> Vec<String> {
        self.0.borrow().mine.iter().map(|s| s.name.clone()).collect()
    }
    pub fn search_running(&self) -> bool {
        self.0.borrow().search_running
    }
    pub fn volume_now(&self) -> u8 {
        self.0.borrow().volume
    }

    fn say(&self, s: impl Into<String>) {
        self.0.borrow_mut().log.push(s.into());
    }
}

impl RadioPort for MemRadio {
    fn snapshot_reader(&mut self) -> Option<crate::bgradio::SnapshotReader> {
        let f = self.0.borrow().reader.clone()?;
        Some(Box::new(move || f()))
    }
    fn state(&mut self) -> RadioState {
        self.0.borrow().state.clone()
    }
    fn is_active(&mut self) -> bool {
        self.0.borrow().active
    }
    fn is_paused(&mut self) -> bool {
        self.0.borrow().paused
    }
    fn cert_problem(&mut self) -> Option<CertProblem> {
        self.0.borrow().problem.clone()
    }
    fn volume(&mut self) -> u8 {
        self.0.borrow().volume
    }
    fn set_volume(&mut self, v: u8) {
        let v = v.min(100);
        self.0.borrow_mut().volume = v;
        self.say(format!("volume {v}"));
    }
    fn levels(&mut self) -> [f32; BANDS] {
        self.0.borrow_mut().level_reads += 1;
        self.0.borrow().levels
    }
    fn resume(&mut self) -> bool {
        let was = std::mem::replace(&mut self.0.borrow_mut().paused, false);
        if was {
            self.say("resume");
        }
        was
    }
    fn pause(&mut self) -> bool {
        let on = self.0.borrow().active;
        if on {
            self.0.borrow_mut().paused = true;
            self.say("pause");
        }
        on
    }
    fn stop(&mut self) {
        {
            let mut m = self.0.borrow_mut();
            m.active = false;
            m.paused = false;
            m.state = RadioState::Idle;
        }
        self.say("stop");
    }
    fn play(&mut self, station: &Station) {
        {
            let mut m = self.0.borrow_mut();
            m.active = true;
            m.paused = false;
            m.state = RadioState::Playing { station: station.name.clone(), title: String::new(), kbps: 128 };
        }
        self.say(format!("play {} {}", station.name, station.url));
    }
    fn notice(&mut self) -> Option<String> {
        self.0.borrow().notice.clone()
    }
    fn allows_host(&mut self, host: &str) -> bool {
        !self.0.borrow().deny.iter().any(|h| h == host)
    }
    fn mine(&mut self) -> Vec<Station> {
        self.0.borrow().mine.clone()
    }
    fn add(&mut self, name: &str, url: &str) -> Result<Station, String> {
        if let Some(e) = self.0.borrow().add_error.clone() {
            return Err(e);
        }
        // the rules of the real station list (found by the conformance contract): a short name (spaces collapsed), an address that starts with http:// or https:// and has a host
        let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ");
        if name.is_empty() || name.chars().count() > 40 || name.chars().any(char::is_control) {
            return Err("give the station a short name (up to 40 characters)".into());
        }
        let url = url.trim();
        let rest = url.strip_prefix("http://").or_else(|| url.strip_prefix("https://")).ok_or("the address starts with http:// or https://")?;
        let host = rest.split(['/', '?', '#', ':']).next().unwrap_or("");
        if host.is_empty() || rest.contains('@') || !host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '[' | ']')) {
            return Err("that does not look like a stream address".into());
        }
        if url.len() > 1000 || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return Err("the address is too long or has spaces in it".into());
        }
        let st = Station::new(&name, url);
        {
            // a name that is there already (without regard to case) is replaced, not listed twice
            let mut m = self.0.borrow_mut();
            match m.mine.iter().position(|s| s.name.eq_ignore_ascii_case(&name)) {
                Some(i) => m.mine[i] = st.clone(),
                None => m.mine.push(st.clone()),
            }
        }
        self.say(format!("add {}", st.name));
        Ok(st)
    }
    fn remove(&mut self, name: &str) -> Result<(), String> {
        let before = self.0.borrow().mine.len();
        self.0.borrow_mut().mine.retain(|s| s.name != name);
        if self.0.borrow().mine.len() == before {
            return Err("no such station".into());
        }
        self.say(format!("remove {name}"));
        Ok(())
    }
    fn trust(&mut self, base: &Station, problem: &CertProblem) -> Result<Station, String> {
        self.say(format!("trust {} {}", base.name, problem.host));
        let mut st = base.clone();
        st.cert_pin = Some(problem.pin());
        let mut m = self.0.borrow_mut();
        match m.mine.iter_mut().find(|s| s.name == st.name) {
            Some(s) => *s = st.clone(),
            None => m.mine.push(st.clone()),
        }
        Ok(st)
    }
    fn forget_trust(&mut self, name: &str) -> Result<Station, String> {
        self.say(format!("forget {name}"));
        let mut m = self.0.borrow_mut();
        match m.mine.iter_mut().find(|s| s.name == name) {
            Some(s) => {
                s.cert_pin = None;
                Ok(s.clone())
            }
            None => Err("That station is not in your lists.".into()),
        }
    }
    fn search(&mut self, words: &str) {
        self.say(format!("search {words}"));
        let mut m = self.0.borrow_mut();
        m.search_running = true;
        m.search_answer = None;
    }
    fn search_answer(&mut self) -> Option<SearchAnswer> {
        let mut m = self.0.borrow_mut();
        let a = m.search_answer.take();
        if a.is_some() {
            m.search_running = false;
        }
        a
    }
    fn search_cancel(&mut self) {
        {
            let mut m = self.0.borrow_mut();
            m.search_running = false;
            m.search_answer = None;
        }
        self.say("search cancel");
    }
    fn addon_installed(&mut self) -> bool {
        self.0.borrow().addon
    }
    fn addon_installer(&mut self) -> (String, String) {
        self.0.borrow().installer.clone().unwrap_or_else(|| ("quickinstall".to_string(), "ffmpeg".to_string()))
    }
    fn url_needs_addon(&mut self, url: &str) -> bool {
        url.ends_with(".aac")
    }
    fn failure_needs_addon(&mut self, why: &str) -> bool {
        why.contains("needs the audio add-on")
    }
    fn holder(&mut self) -> Option<Holder> {
        self.0.borrow().holder.clone()
    }
    fn stop_holder(&mut self, holder: &Holder, _wait_secs: u64) {
        self.say(format!("stop-holder {}", holder.says));
        let mut m = self.0.borrow_mut();
        m.stops.push(holder.says.clone());
        let answer = m.stop_result.clone();
        if answer.is_ok() {
            m.holder = None;
        }
        m.stop_pending = Some(answer);
    }
    fn stop_answer(&mut self) -> Option<Result<String, String>> {
        self.0.borrow_mut().stop_pending.take()
    }
    fn languages(&mut self) -> Vec<Lang> {
        self.0.borrow().langs.clone()
    }
    fn audit(&mut self, action: &str, subject: &str) {
        self.say(format!("audit {action} {subject}"));
    }
}
