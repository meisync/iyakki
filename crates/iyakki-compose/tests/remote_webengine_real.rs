//! The Browser tile's full web engine over the real UI socket (KI-1095, `docs/development/WEB-ENGINE-SERVED-PLAN.md`): the real accounts (`ann` an
//! administrator, `bob` a plain person, each on a connection of their own), the real audit sink and the real address rules, with an engine whose
//! sessions are scripted (the core's `WebEngineHost`). The program's end is `RemoteAgentApi` (the calls the tile makes): the data calls and
//! `host_probe().webengine_open`, which gives the tab a `View`. The program names no helper, no path and no person of its own; another account is
//! refused on the raw wire; the core starts the helper and the program only gets frames, events and answers. Linux only: a unix socket.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiSocketConfig};
use iyakki_agent_api::{AgentFacetsS6B, AgentNetwork, AgentOther, AuditApi, EngineSpec, EngineStatus, GraphicsFallback, Purpose, WebEngineHost};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::{Policy, Role};
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{RemoteAgentApi, Rpc};
use iyakki_webview::proto::{Rect, ToHelper};
use iyakki_webview::{Event, Noted, View};
use serde_json::{json, Value};

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

#[derive(Default)]
struct Notes(Mutex<Vec<(String, String, String)>>);
impl AuditApi for Notes {
    fn path_buf(&self) -> PathBuf {
        PathBuf::new()
    }
    fn record(&self, user: &str, event: &str, detail: &str) {
        self.0.lock().unwrap().push((user.into(), event.into(), detail.into()));
    }
    fn flush_notes(&self) {}
    fn start_new_log(&self) -> Result<PathBuf, String> {
        Err("none".into())
    }
    fn verify(&self) -> Result<usize, usize> {
        Ok(0)
    }
    fn recent(&self, _: usize) -> Vec<String> {
        Vec::new()
    }
}
impl Notes {
    fn everything(&self) -> String {
        self.0.lock().unwrap().iter().map(|(u, e, d)| format!("{u} {e} {d}")).collect::<Vec<_>>().join("\n")
    }
}

struct Host;
impl iyakki_core_api::HostApi for Host {
    fn detect_env(&self) -> String {
        "test machine".into()
    }
    fn net_status(&self) -> String {
        "not reported".into()
    }
    fn run_wasm(&self, _: &str, _: &Policy, _: &[u8], _: &str) -> Result<String, String> {
        Err("no programs here".into())
    }
    fn power_off(&self) {}
    fn reboot(&self) {}
    fn can_power(&self) -> bool {
        false
    }
}

// ---------------------------------------------------------------------------------------------------------------- the scripted engine

/// What the scripted helper saw and did, shared with the test.
#[derive(Default)]
struct Shared {
    sent: Vec<ToHelper>,
    closed: bool,
    exit: Option<String>,
    events: Vec<Event>,
    /// What the helper does INSTEAD of starting normally (it says these things and nothing else): a death at its start.
    first: Option<Vec<Event>>,
    /// What the core read of the speaker of this page, and how often an idle holder was ended (F-SDK-1800: the helper's process id is the core's).
    sound_calls: Vec<String>,
    holder_ended: usize,
}

/// The core's reading of the speaker of the scripted helper: an idle program (`aplay`) holds it and the engine has no running stream.
struct ScriptedSound(Arc<Mutex<Shared>>);

impl iyakki_webview::view::SoundAccess for ScriptedSound {
    fn look(&self, helper: u32, playing: bool) -> iyakki_webview::view::SoundLook {
        self.0.lock().unwrap().sound_calls.push(format!("look {helper} {playing}"));
        iyakki_webview::view::SoundLook { engine: iyakki_webview::view::SoundEngine::Idle, holder: Some(iyakki_webview::view::SoundHolder { name: "aplay".into(), running: false }) }
    }
    fn end_holder(&self, helper: u32) -> bool {
        let mut g = self.0.lock().unwrap();
        g.sound_calls.push(format!("end {helper}"));
        g.holder_ended += 1;
        true
    }
}

struct Scripted {
    sh: Arc<Mutex<Shared>>,
    size: (u32, u32),
    pixels: Vec<u8>,
    dirty: Option<Rect>,
    want: (u32, u32),
    started: bool,
}

impl View for Scripted {
    fn send(&mut self, m: ToHelper) -> bool {
        if let ToHelper::Resize { w, h } = &m {
            self.want = (*w, *h);
        }
        self.sh.lock().unwrap().sent.push(m);
        true
    }
    fn poll(&mut self) -> Vec<Event> {
        let mut out = Vec::new();
        if !self.started {
            if let Some(evs) = self.sh.lock().unwrap().first.take() {
                self.started = true;
                return evs;
            }
            self.started = true;
            // the picture: every pixel says where it is
            let (w, h) = self.size;
            self.pixels = (0..w * h).flat_map(|i| [(i % w) as u8, (i / w) as u8, 7, 255]).collect();
            self.dirty = Some(Rect::new(0, 0, w, h));
            out.push(Event::Ready { engine: "scripted".into(), version: "1".into() });
            out.push(Event::Frame);
        }
        let mut g = self.sh.lock().unwrap();
        out.append(&mut g.events);
        if let Some(why) = g.exit.take() {
            out.push(Event::Exited(why));
        }
        out
    }
    fn pixels(&self) -> &[u8] {
        &self.pixels
    }
    fn frame_size(&self) -> (u32, u32) {
        if self.started {
            self.size
        } else {
            (0, 0)
        }
    }
    fn take_dirty(&mut self) -> Option<Rect> {
        self.dirty.take()
    }
    fn size_wanted(&self) -> (u32, u32) {
        self.want
    }
    fn pid(&self) -> Option<u32> {
        Some(4_000_000)
    }
    fn shm_path(&self) -> PathBuf {
        PathBuf::from("/never/the/programs")
    }
}
impl Drop for Scripted {
    fn drop(&mut self) {
        self.sh.lock().unwrap().closed = true;
    }
}

struct Engine {
    offered: bool,
    picture: (u32, u32),
    /// What the core's start says about the page (the filter, the drawing mode).
    notes: Vec<String>,
    starts: Mutex<Vec<(PathBuf, String, EngineSpec, Vec<String>)>>,
    views: Mutex<Vec<Arc<Mutex<Shared>>>>,
    /// The fall backs the core was asked to make: (person, reason).
    fall_backs: Mutex<Vec<(String, String)>>,
    /// The next started page dies at its start on the graphics card (the log says hardware drawing, then the helper is killed before it drew).
    die_at_start: std::sync::atomic::AtomicBool,
}

impl Engine {
    fn new(offered: bool, picture: (u32, u32)) -> Arc<Engine> {
        Engine::with_notes(offered, picture, Vec::new())
    }
    fn with_notes(offered: bool, picture: (u32, u32), notes: Vec<String>) -> Arc<Engine> {
        Arc::new(Engine { offered, picture, notes, starts: Mutex::new(Vec::new()), views: Mutex::new(Vec::new()), fall_backs: Mutex::new(Vec::new()), die_at_start: Default::default() })
    }
}

impl WebEngineHost for Engine {
    fn offered(&self) -> bool {
        self.offered
    }
    fn platform_note(&self) -> Option<String> {
        None
    }
    fn allowed(&self, policy: &Policy, url: &str) -> Result<String, String> {
        iyakki_agent::webengine::allowed(policy, url)
    }
    fn full_by_default(&self, host: &str) -> bool {
        iyakki_agent::webengine::full_by_default(host)
    }
    fn missing_engine_banner(&self, host: &str, gave_up: bool, offered: bool) -> Option<(String, String)> {
        iyakki_agent::webengine::missing_engine_banner(host, gave_up, offered)
    }
    fn start(&self, data: &Path, user: &str, spec: &EngineSpec, allow_hosts: Vec<String>) -> Result<Box<dyn View>, String> {
        self.starts.lock().unwrap().push((data.to_path_buf(), user.into(), spec.clone(), allow_hosts));
        let sh = Arc::new(Mutex::new(Shared::default()));
        if self.die_at_start.swap(false, std::sync::atomic::Ordering::SeqCst) {
            sh.lock().unwrap().first = Some(vec![Event::Log("graphics: hardware (card test)".into()), Event::Exited("the helper program stopped (killed by signal 11)".into())]);
        }
        self.views.lock().unwrap().push(sh.clone());
        let sound = Arc::new(ScriptedSound(sh.clone()));
        Ok(Box::new(Noted::new(Box::new(Scripted { sh, size: self.picture, pixels: Vec::new(), dirty: None, want: spec.size, started: false }), self.notes.clone()).with_sound(sound)))
    }
    fn died_at_start(&self, log: &[String], why: &str, ready: bool) -> bool {
        iyakki_agent::webgraphics::died_at_start(log, why, ready)
    }
    fn fall_back_to_software(&self, _data: &Path, user: &str, reason: &str) -> Result<Vec<GraphicsFallback>, String> {
        self.fall_backs.lock().unwrap().push((user.into(), reason.into()));
        Ok(vec![GraphicsFallback { status: Some("The web engine stopped on the graphics card; the browser now draws in software and loads the page again.".into()), toast: Some("software drawing".into()), audit: Some("Browser graphics: software from now on for card test".into()) }])
    }
    fn status(&self, user: &str) -> EngineStatus {
        let pages = self.starts.lock().unwrap().iter().filter(|s| s.1 == user).count();
        EngineStatus { offered: self.offered, why_not: None, pages, engine: Some(("scripted".into(), "1".into())) }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the machine

struct Person {
    rpc: Rpc,
    api: RemoteAgentApi,
}

struct Machine {
    notes: Arc<Notes>,
    engine: Arc<Engine>,
    ann: Person,
    bob: Person,
    sock: PathBuf,
    _on: iyakki_agent::contract_local::uiserve::UiServer,
    dir: PathBuf,
}
impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn person(path: &Path, name: &str, pw: &str) -> Person {
    let rpc = Rpc::new(Connection::unix(path, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    let api = RemoteAgentApi::new(rpc.clone());
    Person { rpc, api }
}

fn machine_with(tag: &str, engine: Arc<Engine>) -> Machine {
    machine_full(tag, engine, true)
}

/// `fast`: the core also serves blocks over `bulk.get` (the fast picture path); without it the program falls back to the slow path, loudly.
fn machine_full(tag: &str, engine: Arc<Engine>, fast: bool) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-webeng", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let notes = Arc::new(Notes::default());
    let users = Arc::new(Mutex::new(iyakki_accounts::UserStore::open(&d.join("users.json")).unwrap()));
    users.lock().unwrap().create_first_admin("ann", "annpass12345").unwrap();
    users.lock().unwrap().add_local("bob", "bobpass12345", Role::User).unwrap();
    let accounts: Arc<dyn iyakki_agent_api::AccountsApi> = Arc::new(users);
    let roots = RpcRoots::new().with_audit(notes.clone()).with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host)).with_webengine(engine.clone());
    let bulk: Option<Arc<dyn iyakki_ui_client::server::BulkSource>> = if fast { Some(Arc::new(iyakki_compose::frames::FrameBulk::new())) } else { None };
    let facets = Facets { rpc: Some(roots.factory()), bulk, ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let sock = on.path().to_path_buf();
    let ann = person(&sock, "ann", "annpass12345");
    let bob = person(&sock, "bob", "bobpass12345");
    Machine { notes, engine, ann, bob, sock, _on: on, dir: d }
}

fn machine(tag: &str) -> Machine {
    machine_with(tag, Engine::new(true, (96, 64)))
}

fn spec(host: &str) -> EngineSpec {
    EngineSpec::new((320, 200), host)
}

fn open(p: &Person, user: &str, host: &str) -> Result<Box<dyn View>, String> {
    p.api.host_probe().webengine_open(Path::new("/the/programs/own/data"), user, &spec(host), &Policy::resolve(Role::User, &Default::default()))
}

fn nav(url: &str) -> ToHelper {
    ToHelper::Navigate(url.into())
}

/// Poll until `want` is true of the events so far (or time runs out).
fn until(v: &mut dyn View, mut want: impl FnMut(&[Event]) -> bool) -> Vec<Event> {
    let mut all = Vec::new();
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        all.extend(v.poll());
        if want(&all) {
            return all;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("the events never came: {all:?}");
}

fn seen(m: &Machine, i: usize) -> Arc<Mutex<Shared>> {
    m.engine.views.lock().unwrap()[i].clone()
}

// ---------------------------------------------------------------------------------------------------------------- the tests

#[test]
fn the_program_asks_the_core_and_the_data_calls_answer_truthfully_without_naming_a_helper_or_a_folder() {
    let m = machine("data");
    let api = &m.ann.api;
    // before this the facade answered the quiet default `false` and the tile drew the built-in reader (KI-1095)
    assert!(api.webengine_offered() && api.host_probe().webengine_offered() && api.host_probe().webengine_session_served());
    assert_eq!(api.webengine_allowed(&Policy::resolve(Role::User, &Default::default()), "https://a.example/page").unwrap(), "https://a.example/page");
    assert!(api.webengine_allowed(&Policy::resolve(Role::User, &Default::default()), "ftp://a.example/").unwrap_err().contains("http"), "the core's own sentence");
    assert!(api.webengine_full_by_default("www.youtube.com") && !api.webengine_full_by_default("docs.rs"));
    assert!(api.webengine_missing_engine_banner("www.youtube.com", false, false).is_some() && api.webengine_missing_engine_banner("www.youtube.com", false, true).is_none());
    // the calls that name a program or a folder stay quiet in the program ON PURPOSE: it must not know them and must not start one
    assert_eq!(api.webengine_embedded_helper(), None);
    assert!(api.webengine_prepare_profile(Path::new("/x"), "ann").is_err() && api.webengine_helper_env(Path::new("/x")).is_none());
    // a machine with no engine says so, truthfully
    let none = machine_with("none", Engine::new(false, (8, 8)));
    assert!(!none.ann.api.webengine_offered() && !none.ann.api.host_probe().webengine_session_served());
    let e = open(&none.ann, "ann", "a.example").err().expect("no engine");
    assert!(e.contains(iyakki_shared::webengine::NOT_INSTALLED), "{e}");
    assert!(m.engine.starts.lock().unwrap().is_empty() && none.engine.starts.lock().unwrap().is_empty());
}

#[test]
fn a_session_starts_in_the_core_for_the_signed_in_person_and_its_frame_input_script_and_events_cross() {
    let m = machine("session");
    let mut v = open(&m.ann, "ann", "a.example").expect("the core starts the engine");
    // the core chose everything: the person, the folder of its own data, the hosts of the account; the program's own data folder is never used
    {
        let starts = m.engine.starts.lock().unwrap();
        let (data, user, spec, hosts) = &starts[0];
        assert_eq!((user.as_str(), spec.size, spec.host.as_str()), ("ann", (320, 200), "a.example"));
        assert_ne!(data, Path::new("/the/programs/own/data"));
        assert!(hosts.iter().any(|h| h == "*"), "{hosts:?}");
        assert!(spec.filter_env.is_empty());
    }
    assert_eq!(v.pid(), None, "the helper is the core's: the program holds no process id");
    assert_eq!(v.shm_path(), PathBuf::new());
    let events = until(&mut *v, |e| e.contains(&Event::Frame));
    assert!(events.iter().any(|e| matches!(e, Event::Ready { engine, .. } if engine == "scripted")));
    // the picture reached the program, pixel for pixel
    assert_eq!(v.frame_size(), (96, 64));
    assert!(v.take_dirty().is_some_and(|r| r == Rect::new(0, 0, 96, 64)));
    let px = |x: usize, y: usize| v.pixels()[(y * 96 + x) * 4..(y * 96 + x) * 4 + 4].to_vec();
    assert_eq!((px(0, 0), px(10, 5), px(95, 63)), (vec![0, 0, 7, 255], vec![10, 5, 7, 255], vec![95, 63, 7, 255]));
    // input, an address and a script go to the helper by the core's hand
    assert!(v.send(nav("https://a.example/next")));
    assert!(v.send(ToHelper::Mouse { kind: iyakki_webview::MouseKind::Down, x: 3, y: 4, button: 1, buttons: 1, mods: 0, clicks: 1 }));
    assert!(v.send(ToHelper::Script { id: 9, js: "document.title".into(), timeout_ms: 5000 }));
    assert!(v.send(ToHelper::Resize { w: 640, h: 480 }));
    v.poll();
    {
        let sh = seen(&m, 0);
        let sent = sh.lock().unwrap().sent.clone();
        assert!(sent.contains(&nav("https://a.example/next")) && sent.iter().any(|s| matches!(s, ToHelper::Mouse { x: 3, y: 4, .. })), "{sent:?}");
        assert!(sent.contains(&ToHelper::Script { id: 9, js: "document.title".into(), timeout_ms: 5000 }));
        // events of the helper come back in order, a script's answer among them
        sh.lock().unwrap().events.extend([Event::Title("a page".into()), Event::ScriptResult { id: 9, ok: true, json: "\"a page\"".into() }, Event::Loading { loading: false, progress: 100 }]);
    }
    let got = until(&mut *v, |e| e.iter().any(|x| matches!(x, Event::Loading { loading: false, .. })));
    let pos = |f: &dyn Fn(&Event) -> bool| got.iter().position(f).unwrap();
    assert!(pos(&|e| matches!(e, Event::Title(t) if t == "a page")) < pos(&|e| matches!(e, Event::ScriptResult { id: 9, ok: true, .. })));
    assert_eq!(v.size_wanted(), (640, 480));
    // the log names kinds and sizes, never an address or a script
    let log = m.notes.everything();
    for line in ["webengine.open ann via the UI program: a page opened in the full engine: done", "webengine.script ann via the UI program: a script of 14 bytes", "webengine.address ann via the UI program: the address was allowed"] {
        assert!(log.contains(line), "{line}: {log}");
    }
    assert!(!log.contains("a.example") && !log.contains("document.title") && !log.contains("a page\""), "never an address, a script or a page in the log: {log}");
    // the person closes the page: the core ends the session
    drop(v);
    assert!(seen(&m, 0).lock().unwrap().closed);
    assert!(m.notes.everything().contains("webengine.end ann via the UI program: closed by the program"), "{}", m.notes.everything());
}

#[test]
fn the_program_asks_the_core_for_the_speaker_of_its_page_and_hears_words_and_the_core_ends_the_holder_it_found_itself() {
    let m = machine("sound");
    let mut v = open(&m.ann, "ann", "example.org").unwrap();
    until(&mut *v, |e| e.iter().any(|x| matches!(x, Event::Ready { .. })));
    // the program has no process id for the helper; the core reads the streams of its own helper and says what it saw
    assert!(v.pid().is_none());
    let look = v.sound_look(true).expect("the core answers");
    assert_eq!(look.engine, iyakki_webview::view::SoundEngine::Idle);
    assert_eq!(look.holder.as_ref().map(|h| (h.name.as_str(), h.running)), Some(("aplay", false)), "a name and whether it plays, no process id");
    // ending the holder names nothing: the core found it
    assert!(v.sound_end_holder());
    let sh = seen(&m, 0);
    let g = sh.lock().unwrap();
    assert_eq!(g.sound_calls, vec!["look 4000000 true".to_string(), "end 4000000".to_string()], "the helper is the core's own process id, never the program's");
    assert_eq!(g.holder_ended, 1);
    drop(g);
    let a = m.notes.everything();
    assert!(a.contains("webengine.sound ann via the UI program: an idle program that held the speaker"), "{a}");
    assert!(!a.contains("4000000") && !a.contains("aplay"), "no process id and no program name in the audit: {a}");
    // a closed page says nothing
    drop(v);
}

#[test]
fn the_core_judges_every_address_and_refuses_the_messages_that_are_its_own() {
    let m = machine("rules");
    let mut v = open(&m.bob, "bob", "a.example").unwrap();
    until(&mut *v, |e| e.contains(&Event::Frame));
    for bad in ["ftp://a.example/", "javascript:alert(1)", "file:///etc/passwd", "https://a.example/with space"] {
        assert!(v.send(nav(bad)));
    }
    // the core's own messages and a file the engine would read for the program
    assert!(v.send(ToHelper::Hello(Default::default())) && v.send(ToHelper::Quit) && v.send(ToHelper::Ack(0)) && v.send(ToHelper::ScreenSource("/etc/shadow".into())));
    assert!(v.send(ToHelper::Script { id: 1, js: "x".repeat(70_000), timeout_ms: 10 }));
    assert!(v.send(nav("https://fine.example/")));
    let got = until(&mut *v, |e| e.iter().filter(|x| matches!(x, Event::Log(l) if l.contains("the core refused"))).count() >= 3);
    let refusals: Vec<String> = got.iter().filter_map(|e| if let Event::Log(l) = e { Some(l.clone()) } else { None }).collect();
    assert!(!refusals.is_empty(), "{got:?}");
    let sent = seen(&m, 0).lock().unwrap().sent.clone();
    assert_eq!(sent, vec![nav("https://fine.example/")], "only the allowed address reached the helper: {sent:?}");
    let log = m.notes.everything();
    assert!(log.contains("webengine.refused bob via the UI program: a message was refused: that message is the core's own"), "{log}");
    assert!(log.contains("the address was refused"), "{log}");
    assert!(!log.contains("shadow") && !log.contains("passwd") && !log.contains("fine.example"), "{log}");
}

#[test]
fn another_account_or_nobody_is_refused_also_on_the_raw_wire_and_cannot_use_a_page_it_did_not_open() {
    let m = machine("raw");
    // bob gets the engine object (it is only a handle)
    let id = m.bob.rpc.call::<u64>("ServicesHandle", 0, "core_webengine", json!([])).unwrap();
    // naming another account is refused and nothing starts
    let e = m.bob.rpc.call::<Value>("CoreWebEngine", id, "open", json!(["ann", spec("a.example")])).unwrap_err();
    assert!(e.contains("may not act as ann"), "{e}");
    assert!(m.engine.starts.lock().unwrap().is_empty());
    // ann's page: bob cannot name it from his connection (objects are per connection), and a guessed id is refused in words
    let mut v = open(&m.ann, "ann", "a.example").unwrap();
    until(&mut *v, |e| e.contains(&Event::Frame));
    for guess in 1..40u64 {
        for method in ["poll", "send", "close"] {
            let args = if method == "poll" { json!([true]) } else if method == "send" { json!([[]]) } else { json!([]) };
            if let Ok(r) = m.bob.rpc.call::<Value>("CoreWebSession", guess, method, args) {
                panic!("bob reached a page of ann: {guess} {method} {r}");
            }
        }
    }
    assert!(!seen(&m, 0).lock().unwrap().closed);
    // a connection nobody signed in on
    let anon = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let aid = anon.call::<u64>("ServicesHandle", 0, "core_webengine", json!([])).unwrap();
    for (method, args) in [("offered", json!([])), ("allowed", json!(["https://a.example/"])), ("sessions", json!([])), ("full_by_default", json!(["x"]))] {
        let e = anon.call::<Value>("CoreWebEngine", aid, method, args).unwrap_err();
        assert!(e.contains("nobody is signed in"), "{method}: {e}");
    }
    let e = anon.call::<Value>("CoreWebEngine", aid, "open", json!(["ann", spec("a.example")])).unwrap_err();
    assert!(e.contains("not signed in") || e.contains("nobody is signed in") || e.contains("may not act"), "{e}");
    assert!(m.engine.starts.lock().unwrap().len() == 1);
    assert!(m.bob.rpc.call::<Value>("CoreWebEngine", id, "spawn", json!(["/bin/sh"])).unwrap_err().contains("no call"));
}

#[test]
fn a_page_does_not_pass_to_another_account_that_signs_in_on_the_same_connection() {
    let m = machine("switch");
    let mut v = open(&m.ann, "ann", "a.example").unwrap();
    until(&mut *v, |e| e.contains(&Event::Frame));
    // the same connection, another account signs in: the open page is not handed over, it is closed
    let s: Value = m.ann.rpc.call("AccountsApi", 0, "authenticate", json!(["bob", "bobpass12345"])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    assert!(v.send(nav("https://a.example/two")));
    until(&mut *v, |e| e.iter().any(|x| matches!(x, Event::Exited(_))));
    assert!(seen(&m, 0).lock().unwrap().closed, "the page was closed");
    assert!(!seen(&m, 0).lock().unwrap().sent.contains(&nav("https://a.example/two")), "nothing of bob's reached ann's page");
    let log = m.notes.everything();
    assert!(log.contains("closed: another account is signed in on the connection"), "{log}");
}

#[test]
fn a_person_holds_eight_pages_the_machine_sixteen_and_a_closed_page_gives_its_place_back() {
    let m = machine("limits");
    let mut ann: Vec<Box<dyn View>> = (0..8).map(|_| open(&m.ann, "ann", "a.example").expect("within the limit")).collect();
    let e = open(&m.ann, "ann", "a.example").err().expect("a ninth");
    assert!(e.contains("8 pages open"), "{e}");
    // bob is not held back by ann's pages
    let bob: Vec<Box<dyn View>> = (0..8).map(|_| open(&m.bob, "bob", "b.example").expect("bob's own eight")).collect();
    let e = open(&m.bob, "bob", "b.example").err().expect("a ninth");
    assert!(e.contains("8 pages open"), "{e}");
    assert_eq!(m.engine.starts.lock().unwrap().len(), 16);
    // free one of ann's places and it is ann's again
    drop(ann.pop());
    let again = open(&m.ann, "ann", "a.example").expect("the place was given back");
    ann.push(again);
    drop((ann, bob));
}

#[test]
fn the_pages_end_when_the_connection_ends_and_a_helper_that_ends_is_told_once() {
    let m = machine("ends");
    // an engine that ends: the program is told once, the reason is the core's; later sends are refused in the open
    let mut v = open(&m.ann, "ann", "a.example").unwrap();
    until(&mut *v, |e| e.contains(&Event::Frame));
    seen(&m, 0).lock().unwrap().exit = Some("the helper program stopped (killed by signal 9)".into());
    let got = until(&mut *v, |e| e.iter().any(|x| matches!(x, Event::Exited(_))));
    assert_eq!(got.iter().filter(|e| matches!(e, Event::Exited(w) if w.contains("killed by signal 9"))).count(), 1, "{got:?}");
    assert!(v.poll().is_empty());
    assert!(!v.send(nav("https://a.example/")), "a gone engine is told as false");
    drop(v);
    // a connection that goes away takes its pages with it
    let c = person(&m.sock, "bob", "bobpass12345");
    let engine = c.rpc.call::<u64>("ServicesHandle", 0, "core_webengine", json!([])).unwrap();
    c.rpc.call::<u64>("CoreWebEngine", engine, "open", json!(["bob", spec("b.example")])).unwrap();
    let before = m.engine.views.lock().unwrap().len();
    drop(c); // the program crashed: no orderly close of the page
    let sh = seen(&m, before - 1);
    let end = Instant::now() + Duration::from_secs(10);
    while !sh.lock().unwrap().closed && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(sh.lock().unwrap().closed, "the core closed the page when the program's connection ended");
    let log = m.notes.everything();
    assert!(log.contains("the helper ended") && log.contains("the connection ended"), "{log}");
    assert!(!log.contains("signal 9"), "the reason goes to the program, not into the log: {log}");
}

#[test]
fn a_big_picture_arrives_in_parts_whole_and_a_slow_program_never_gets_a_torn_one() {
    // the slow path: the core serves no blocks, so the program falls back (and says so)
    let m = machine_full("parts", Engine::new(true, (1000, 700)), false);
    let mut v = open(&m.ann, "ann", "a.example").unwrap();
    let mut polls = 0;
    let mut frames = 0;
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end {
        polls += 1;
        frames += v.poll().iter().filter(|e| matches!(e, Event::Frame)).count();
        if frames >= 3 && v.frame_size() == (1000, 700) {
            break;
        }
    }
    assert!(frames >= 3, "2.8 MB does not go in one poll (the part is at most 1 MiB): {frames} in {polls} polls");
    let px = |x: usize, y: usize| v.pixels()[(y * 1000 + x) * 4..(y * 1000 + x) * 4 + 4].to_vec();
    assert_eq!((px(0, 0), px(500, 0)), (vec![0, 0, 7, 255], vec![(500 % 256) as u8, 0, 7, 255]));
    assert_eq!(px(999, 699), vec![(999 % 256) as u8, (699 % 256) as u8, 7, 255], "the last rows are the same picture");
    assert_eq!(px(5, 350), vec![5, (350 % 256) as u8, 7, 255]);
}

#[test]
fn a_core_that_gives_no_engine_is_told_in_words_and_never_as_an_engine_that_is_not_installed() {
    // a program whose connection is gone: the facade says the core did not give the engine
    let lost = RemoteAgentApi::new(Rpc::new(Connection::new(Box::new(std::io::Cursor::new(Vec::new())), Box::new(std::io::sink()))));
    assert!(!lost.webengine_offered() && !lost.host_probe().webengine_session_served());
    let e = lost.webengine_allowed(&Policy::resolve(Role::User, &Default::default()), "https://a.example/").unwrap_err();
    assert!(e.contains("the core did not give the web engine") && !e.contains(iyakki_shared::webengine::NOT_INSTALLED), "{e}");
    let e = lost.host_probe().webengine_open(Path::new("/x"), "ann", &spec("a.example"), &Policy::resolve(Role::User, &Default::default())).err().expect("refused");
    assert!(e.contains("the core did not give the web engine"), "{e}");
}

// ---------------------------------------------------------------------------------------------------------------- rows F-SDK-1410 to 1414

fn big_rules(n: usize) -> String {
    let rules: Vec<Value> = (0..n).map(|i| json!({"trigger": {"url-filter": format!("ads{i}\\.example")}, "action": {"type": "block"}})).collect();
    serde_json::to_string(&rules).unwrap()
}

fn open_with(p: &Person, user: &str, s: &EngineSpec) -> Result<Box<dyn View>, String> {
    p.api.host_probe().webengine_open(Path::new("/the/programs/own/data"), user, s, &Policy::resolve(Role::User, &Default::default()))
}

#[test]
fn a_rule_list_is_handed_to_the_core_as_data_which_checks_it_and_tells_what_it_did() {
    let m = machine_with("filter", Engine::with_notes(true, (32, 32), vec!["Ad blocking is on: 3 rules were handed to the engine.".into()]));
    // a list bigger than one line travels through the upload objects and arrives whole, as data, never as an environment of the program
    let rules = big_rules(1500);
    assert!(rules.len() > 70_000, "bigger than one line: {}", rules.len());
    let mut s = spec("a.example");
    s.filter_json = Some(rules.clone());
    s.filter_env = vec![("IYAKKI_WEBVIEW_FILTER".into(), "/etc/shadow".into())];
    let v = open_with(&m.ann, "ann", &s).expect("opens");
    {
        let starts = m.engine.starts.lock().unwrap();
        assert_eq!(starts[0].2.filter_json.as_deref(), Some(rules.as_str()), "the core got the list whole");
        assert!(starts[0].2.filter_env.is_empty(), "the program names no environment of the engine");
    }
    assert_eq!(v.notes(), vec!["Ad blocking is on: 3 rules were handed to the engine.".to_string()], "the core's own words reach the tile");
    // not a list, empty, not JSON: refused in words, the page still opens without the filter, and nothing of the list is in the audit log
    for (bad, why) in [("{\"a\": 1}", "not a list of rules"), ("[]", "empty"), ("not json at all", "not valid")] {
        let mut s = spec("a.example");
        s.filter_json = Some(bad.to_string());
        let v = open_with(&m.ann, "ann", &s).expect("the page opens without the filter");
        let said = v.notes().join(" ");
        assert!(said.contains("Ad blocking is not applied in this page") && said.contains(why), "{bad}: {said}");
        let starts = m.engine.starts.lock().unwrap();
        assert_eq!(starts.last().unwrap().2.filter_json, None, "a refused list never reaches the engine start");
    }
    let log = m.notes.everything();
    assert!(log.contains("webengine.filter ann via the UI program: a rule list of 1500 rules"), "{log}");
    assert!(log.contains("a rule list was refused: the rule list is empty"), "{log}");
    assert!(!log.contains("ads1\\.example") && !log.contains("not json at all"), "never a rule in the log: {log}");
    // no list wanted: nothing is handed over
    let none = open_with(&m.ann, "ann", &spec("a.example")).unwrap();
    assert_eq!(m.engine.starts.lock().unwrap().last().unwrap().2.filter_json, None);
    drop((v, none));
}

#[test]
fn a_media_page_reaches_this_machine_only_and_the_core_decides_the_hosts_and_judges_every_address() {
    let m = machine("purpose");
    let mut s = spec("127.0.0.1");
    s.purpose = Purpose::Media;
    let mut v = open_with(&m.ann, "ann", &s).expect("a media page opens");
    until(&mut *v, |e| e.contains(&Event::Frame));
    assert_eq!(m.engine.starts.lock().unwrap()[0].3, vec!["127.0.0.1".to_string()], "the hosts are the core's: this machine only");
    for bad in ["https://a.example/", "http://127.0.0.2/", "http://127.0.0.1.evil.example/", "file:///etc/passwd", "http://127.0.0.1:8080/with space"] {
        assert!(v.send(nav(bad)));
    }
    assert!(v.send(nav("http://127.0.0.1:41001/play.html")));
    // the core names the first three refusals of a poll in the answer; all five are in the audit log
    until(&mut *v, |e| e.iter().filter(|x| matches!(x, Event::Log(l) if l.contains("the core refused"))).count() >= 3);
    let sent = seen(&m, 0).lock().unwrap().sent.clone();
    assert_eq!(sent, vec![nav("http://127.0.0.1:41001/play.html")], "only this machine's own address reached the helper: {sent:?}");
    assert!(m.notes.everything().contains("the address was refused: a video page may open only this computer's own address"), "{}", m.notes.everything());
    // the chat assistant's page and the Browser tile's page get the hosts of the account, never what the program names
    let mut a = spec("");
    a.purpose = Purpose::Agent;
    let _agent = open_with(&m.bob, "bob", &a).unwrap();
    let _tab = open(&m.bob, "bob", "a.example").unwrap();
    let starts = m.engine.starts.lock().unwrap();
    assert!(starts[1].3.iter().any(|h| h == "*") && starts[2].3.iter().any(|h| h == "*"), "{:?}", starts.iter().map(|s| s.3.clone()).collect::<Vec<_>>());
    assert_eq!(starts[1].2.purpose, Purpose::Agent);
}

#[test]
fn the_graphics_fall_back_is_asked_of_the_core_only_after_the_page_died_at_its_start_on_the_card_and_only_once() {
    let m = machine("graphics");
    let probe_fall_back = |p: &Person, why: &str| p.api.host_probe().webengine_fall_back(Path::new("/x"), "ann", why);
    // nothing died: the core changes nothing, in words
    let e = probe_fall_back(&m.ann, "x").unwrap_err();
    assert!(e.contains("no page of yours stopped right after it started"), "{e}");
    assert!(m.engine.fall_backs.lock().unwrap().is_empty());
    // the pure rule is the core's: the program asks
    let api = &m.ann.api;
    assert!(api.webgraphics_died_at_start(&["graphics: hardware (card x)".into()], "killed by signal 11", false));
    assert!(!api.webgraphics_died_at_start(&["graphics: hardware (card x)".into()], "killed by signal 11", true), "a page that had drawn did not die at its start");
    assert!(!api.webgraphics_died_at_start(&[], "killed by signal 11", false), "not on the card");
    // a page that is fine and ends later does not allow it either
    let mut ok = open(&m.ann, "ann", "a.example").unwrap();
    until(&mut *ok, |e| e.contains(&Event::Frame));
    seen(&m, 0).lock().unwrap().exit = Some("the helper program stopped (killed by signal 9)".into());
    until(&mut *ok, |e| e.iter().any(|x| matches!(x, Event::Exited(_))));
    assert!(probe_fall_back(&m.ann, "late").is_err(), "a page that had drawn is not a fault of the card");
    // a page that dies at its start on the card
    m.engine.die_at_start.store(true, std::sync::atomic::Ordering::SeqCst);
    let mut dying = open(&m.ann, "ann", "a.example").unwrap();
    let got = until(&mut *dying, |e| e.iter().any(|x| matches!(x, Event::Exited(_))));
    assert!(got.iter().any(|e| matches!(e, Event::Log(l) if l.starts_with("graphics: hardware"))));
    // bob cannot use ann's early death
    assert!(probe_fall_back(&m.bob, "bob tries").unwrap_err().contains("no page of yours"));
    assert!(m.engine.fall_backs.lock().unwrap().is_empty());
    // ann can, once, and the core's words come back
    let said = probe_fall_back(&m.ann, "the helper program stopped (killed by signal 11)\nwith a second line").unwrap();
    assert_eq!(said.len(), 1);
    assert!(said[0].status.as_deref().unwrap().contains("draws in software") && said[0].audit.is_some());
    assert_eq!(m.engine.fall_backs.lock().unwrap().clone(), vec![("ann".to_string(), "the helper program stopped (killed by signal 11)with a second line".to_string())], "one person, a reason without control characters");
    assert!(probe_fall_back(&m.ann, "again").is_err(), "once per early death: a loop is not possible");
    let log = m.notes.everything();
    assert!(log.contains("webengine.graphics ann via the UI program: software drawing from now on: Browser graphics: software from now on for card test"), "{log}");
    assert!(log.contains("webengine.graphics ann via the UI program: the fall back to software drawing was refused: no page of yours"), "{log}");
}

#[test]
fn the_picture_travels_as_a_block_of_the_connection_and_a_name_is_of_no_use_to_another_connection_or_account() {
    let m = machine("fast");
    let mut v = open(&m.ann, "ann", "a.example").unwrap();
    assert_eq!(v.frame_path(), "fast", "the fast path is tried first");
    until(&mut *v, |e| e.contains(&Event::Frame));
    assert_eq!(v.frame_path(), "fast", "and it worked: no fall back");
    assert_eq!(v.frame_size(), (96, 64));
    let px = v.pixels()[(10 * 96 + 20) * 4..(10 * 96 + 20) * 4 + 4].to_vec();
    assert_eq!(px, vec![20, 10, 7, 255], "pixel for pixel the same picture as the slow path");
    // the raw wire: ann's own session id, a block, then the others
    let id = m.ann.rpc.call::<u64>("ServicesHandle", 0, "core_webengine", json!([])).unwrap();
    let sid = m.ann.rpc.call::<u64>("CoreWebEngine", id, "open", json!(["ann", spec("a.example")])).unwrap();
    let b = iyakki_testkit::wait_for_state(Duration::from_secs(20), || {
        let p: iyakki_ui_rpc::PolledFast = m.ann.rpc.call("CoreWebSession", sid, "poll_fast", json!([true])).unwrap();
        p.block.ok_or_else(|| "no block named yet".to_string())
    });
    assert!(b.name.starts_with("web.") && b.name.len() > 4 + 32, "a secret name: {}", b.name);
    assert_eq!((b.w, b.h, b.x, b.y, b.rw, b.rh), (96, 64, 0, 0, 96, 64));
    let bytes = m.ann.rpc.bulk_get(&b.name).expect("the owner gets its block");
    assert!(iyakki_ui_rpc::block_is_open(&b.name));
    assert_eq!(bytes.len(), 96 * 64 * 4);
    assert_eq!(&bytes[(5 * 96 + 7) * 4..(5 * 96 + 7) * 4 + 4], &[7, 5, 7, 255]);
    // a part of it
    let part = b.name.rsplitn(5, '.').last().unwrap().to_string();
    let sub = m.ann.rpc.bulk_get(&format!("{part}.10.20.4.2")).expect("a rectangle");
    assert_eq!(sub.len(), 4 * 2 * 4);
    assert_eq!(&sub[0..4], &[10, 20, 7, 255]);
    // another connection of the same account, another account and a guess are all "no such block"
    let same_acc = person(&m.sock, "ann", "annpass12345");
    for (who, rpc) in [("the same account on another connection", &same_acc.rpc), ("bob", &m.bob.rpc)] {
        let e = rpc.bulk_get(&b.name).unwrap_err();
        assert!(e.contains("no block of that name"), "{who}: {e}");
    }
    for bad in [format!("{part}.0.0.97.64"), format!("{part}.0.0.0.0"), format!("{part}.x.0.1.1"), "web.00000000000000000000000000000000.0.0.1.1".to_string(), "web.".to_string(), format!("{part}.0.0.1")] {
        assert!(m.ann.rpc.bulk_get(&bad).is_err(), "{bad}");
    }
    // the sign-in of the connection changes: the name is revoked, even for the same account signing in again
    let s: Value = m.ann.rpc.call("AccountsApi", 0, "authenticate", json!(["ann", "annpass12345"])).unwrap();
    assert!(s.get("Ok").is_some());
    assert!(m.ann.rpc.bulk_get(&b.name).unwrap_err().contains("no block of that name"));
    assert!(!iyakki_ui_rpc::block_is_open(&b.name), "revoked, not only refused");
    // the program's own page asks again and gets a fresh name
    assert!(v.send(nav("https://a.example/next")));
    v.poll();
    // the page closes: its names go
    drop(v);
    m.ann.rpc.call::<bool>("CoreWebSession", sid, "close", json!([])).unwrap();
    m.ann.rpc.release(sid);
    let end = Instant::now() + Duration::from_secs(5);
    while iyakki_ui_rpc::block_is_open(&b.name) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!iyakki_ui_rpc::block_is_open(&b.name), "the page ended: its name went");
    assert!(m.ann.rpc.bulk_get(&b.name).is_err());
}

#[test]
fn when_the_fast_path_is_not_there_the_slow_path_carries_the_picture_and_the_program_says_so_once() {
    // the core serves no blocks (or the connection cannot carry them): never a silent switch
    let m = machine_full("slow", Engine::new(true, (96, 64)), false);
    let mut v = open(&m.ann, "ann", "a.example").unwrap();
    assert_eq!(v.frame_path(), "fast");
    let got = until(&mut *v, |e| e.contains(&Event::Frame));
    assert_eq!(v.frame_path(), "slow");
    let said: Vec<&Event> = got.iter().filter(|e| matches!(e, Event::Log(l) if l.contains("The fast picture path is not available"))).collect();
    assert_eq!(said.len(), 1, "told once, in words: {got:?}");
    assert_eq!(v.pixels()[(10 * 96 + 20) * 4..(10 * 96 + 20) * 4 + 4].to_vec(), vec![20, 10, 7, 255], "the same picture by the slow path");
    let later = until(&mut *v, |_| true);
    assert!(!later.iter().any(|e| matches!(e, Event::Log(l) if l.contains("fast picture"))), "not repeated");
}

#[test]
fn the_status_of_the_engine_is_the_cores_and_names_only_counts_and_the_engine() {
    let m = machine("status");
    let id = m.ann.rpc.call::<u64>("ServicesHandle", 0, "core_webengine", json!([])).unwrap();
    let st: EngineStatus = m.ann.rpc.call("CoreWebEngine", id, "status", json!([])).unwrap();
    assert_eq!((st.offered, st.pages), (true, 0));
    let _a = open(&m.ann, "ann", "a.example").unwrap();
    let _b = open(&m.ann, "ann", "a.example").unwrap();
    let _c = open(&m.bob, "bob", "a.example").unwrap();
    let st: EngineStatus = m.ann.rpc.call("CoreWebEngine", id, "status", json!([])).unwrap();
    assert_eq!(st.pages, 2, "only the asking person's pages");
    assert_eq!(st.engine, Some(("scripted".into(), "1".into())));
    let bid = m.bob.rpc.call::<u64>("ServicesHandle", 0, "core_webengine", json!([])).unwrap();
    assert_eq!(m.bob.rpc.call::<EngineStatus>("CoreWebEngine", bid, "status", json!([])).unwrap().pages, 1);
    // nobody signed in: refused
    let anon = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let aid = anon.call::<u64>("ServicesHandle", 0, "core_webengine", json!([])).unwrap();
    for (method, args) in [("status", json!([])), ("fall_back_to_software", json!(["x"])), ("died_at_start", json!([[], "x", false]))] {
        assert!(anon.call::<Value>("CoreWebEngine", aid, method, args).unwrap_err().contains("nobody is signed in"), "{method}");
    }
}
