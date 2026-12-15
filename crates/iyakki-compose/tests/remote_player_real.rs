//! The MEDIA tile's player over the real UI socket (KI-1094): the real accounts (`ann` an administrator, `bob` a plain person, each on a connection of
//! their own), the real file rules and the real audit sink, with the core's player over a launcher that only records what it was asked to play. The
//! program's end is `RemoteAgentApi::b0().media().player()`, the call the MEDIA tile makes. A track the account may not read never reaches the player,
//! a call naming another account is refused on the raw wire, and a core that gives no player is told in words, never as "this core does not play media".
//! Linux only: a unix socket.
#![cfg(target_os = "linux")]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiSocketConfig};
use iyakki_agent::media::{Launcher, MediaPlayer, Running};
use iyakki_agent_api::{AgentFacets, AuditApi, MediaPlay};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::{Policy, Role};
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{RemoteAgentApi, Rpc};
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
    fn path_buf(&self) -> std::path::PathBuf {
        std::path::PathBuf::new()
    }
    fn record(&self, user: &str, event: &str, detail: &str) {
        self.0.lock().unwrap().push((user.into(), event.into(), detail.into()));
    }
    fn flush_notes(&self) {}
    fn start_new_log(&self) -> Result<std::path::PathBuf, String> {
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

/// A launcher that starts nothing: it records the targets and every run stays alive until stopped.
#[derive(Default)]
struct Recorder {
    launched: Mutex<Vec<String>>,
}
struct Alive;
impl Running for Alive {
    fn alive(&mut self) -> bool {
        true
    }
    fn stop(&mut self) {}
}
impl Launcher for Recorder {
    fn launch(&self, target: &str) -> Result<Box<dyn Running>, String> {
        self.launched.lock().unwrap().push(target.to_string());
        Ok(Box::new(Alive))
    }
}

struct Person {
    rpc: Rpc,
    api: RemoteAgentApi,
}

struct Machine {
    notes: Arc<Notes>,
    rec: Arc<Recorder>,
    ann: Person,
    bob: Person,
    sock: std::path::PathBuf,
    _on: iyakki_agent::contract_local::uiserve::UiServer,
    dir: std::path::PathBuf,
}
impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn person(path: &std::path::Path, name: &str, pw: &str) -> Person {
    let rpc = Rpc::new(Connection::unix(path, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    let api = RemoteAgentApi::new(rpc.clone());
    Person { rpc, api }
}

fn machine(tag: &str) -> Machine {
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-player", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let notes = Arc::new(Notes::default());
    let users = Arc::new(Mutex::new(iyakki_accounts::UserStore::open(&d.join("users.json")).unwrap()));
    users.lock().unwrap().create_first_admin("ann", "annpass12345").unwrap();
    users.lock().unwrap().add_local("bob", "bobpass12345", Role::User).unwrap();
    let accounts: Arc<dyn iyakki_agent_api::AccountsApi> = Arc::new(users);
    let rec = Arc::new(Recorder::default());
    let player: Arc<dyn MediaPlay> = Arc::new(MediaPlayer::new(rec.clone()));
    let roots = RpcRoots::new().with_audit(notes.clone()).with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host)).with_player(player);
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let sock = on.path().to_path_buf();
    let ann = person(&sock, "ann", "annpass12345");
    let bob = person(&sock, "bob", "bobpass12345");
    Machine { notes, rec, ann, bob, sock, _on: on, dir: d }
}

fn track(m: &Machine, name: &str) -> String {
    let p = m.dir.join("music").join(name);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, b"not really audio").unwrap();
    std::fs::canonicalize(&p).unwrap().to_string_lossy().to_string()
}

fn player(p: &Person) -> Arc<dyn MediaPlay> {
    p.api.b0().media().player()
}

fn launched(m: &Machine) -> Vec<String> {
    m.rec.launched.lock().unwrap().clone()
}

#[test]
fn the_tile_plays_a_track_through_the_core_reads_what_plays_and_stops_it_and_the_core_audits_each_step() {
    let m = machine("play");
    let t = track(&m, "beat.mp3");
    let ann = player(&m.ann);
    // before this the program's player was the quiet default and said "this core does not play media"
    ann.play("ann", "Beat", &t).expect("an administrator may play a file of the disk");
    assert_eq!(launched(&m), vec![t.clone()]);
    assert_eq!(ann.now_playing().as_deref(), Some("Beat"));
    assert_eq!(ann.now_target().as_deref(), Some(t.as_str()));
    assert!(ann.elapsed().is_some());
    let rev = ann.set_queue("ann", vec![t.clone()], 0, true);
    assert_eq!(ann.queue_state().items, vec![t.clone()]);
    assert_eq!(ann.queue_state().rev, rev);
    ann.stop();
    assert_eq!(ann.now_playing(), None);
    let log = m.notes.everything();
    for line in ["media.ui.play ann via the UI program: track \"beat.mp3\" done", "media.ui.set_queue ann via the UI program: queue of 1 track(s) done", "media.ui.stop ann via the UI program: the player done"] {
        assert!(log.contains(line), "{line}: {log}");
    }
    assert!(!log.contains(&t), "a path is never in the log: {log}");
}

#[test]
fn a_track_the_account_may_not_read_an_address_or_a_dotdot_never_reaches_the_player_and_the_refusal_is_in_words() {
    let m = machine("refuse");
    let outside = track(&m, "private.mp3");
    let bob = player(&m.bob);
    let e = bob.play("bob", "Secret", &outside).unwrap_err();
    assert!(e.contains("outside the folders your account may read"), "{e}");
    assert!(bob.play("bob", "Net", "http://example.com/a.mp3").unwrap_err().contains("only a file of this computer"));
    assert!(bob.play("bob", "Up", &format!("{}/../music/private.mp3", m.dir.display())).unwrap_err().contains("not allowed"));
    assert!(bob.play("bob", "Gone", "/definitely/not/here.mp3").unwrap_err().contains("not found"));
    // a queue with one such item is refused whole and the queue the core holds stays
    let before = bob.queue_state().rev;
    assert_eq!(bob.set_queue("bob", vec![outside.clone()], 0, true), before);
    assert!(bob.queue_state().items.is_empty());
    assert!(launched(&m).is_empty(), "nothing reached the player: {:?}", launched(&m));
    let log = m.notes.everything();
    assert!(log.contains("media.ui.play bob via the UI program: track \"private.mp3\" refused: outside the folders your account may read"), "{log}");
    assert!(log.contains("media.ui.set_queue bob via the UI program: queue of 1 track(s) refused"), "{log}");
}

#[test]
fn the_samples_and_the_persons_own_playlist_folder_play_for_everybody_whatever_the_read_scope_says() {
    let m = machine("allowed");
    let samples = m.dir.join("samples");
    std::fs::create_dir_all(samples.join("Music")).unwrap();
    std::fs::write(samples.join("Music/IYAKKI Sample Beats.mp3"), b"x").unwrap();
    std::env::set_var(iyakki_shared::media::SAMPLES_ENV, &samples); // flaky-ok: only this test reads a sample folder and it is never unset
    let lists = m.dir.join("svc").join("media-bob");
    std::fs::create_dir_all(&lists).unwrap();
    std::fs::write(lists.join("mix.m3u"), b"#EXTM3U\n").unwrap();
    let bob = player(&m.bob);
    let sample = std::fs::canonicalize(samples.join("Music/IYAKKI Sample Beats.mp3")).unwrap().to_string_lossy().to_string();
    bob.play("bob", "Beats", &sample).expect("the built-in samples are for everybody");
    let list = std::fs::canonicalize(lists.join("mix.m3u")).unwrap().to_string_lossy().to_string();
    bob.play("bob", "Playlist mix", &list).expect("a person's own playlist");
    assert_eq!(launched(&m), vec![sample, list]);
    // another person's playlist folder is not bob's to play from
    let anns = m.dir.join("svc").join("media-ann");
    std::fs::create_dir_all(&anns).unwrap();
    std::fs::write(anns.join("x.m3u"), b"#EXTM3U\n").unwrap();
    let e = bob.play("bob", "Not mine", &anns.join("x.m3u").to_string_lossy()).unwrap_err();
    assert!(e.contains("outside the folders your account may read"), "{e}");
}

#[test]
fn on_the_raw_wire_a_call_naming_another_account_or_nobody_signed_in_is_refused_and_never_reaches_the_player() {
    let m = machine("raw");
    let t = track(&m, "raw.mp3");
    let id = m.bob.rpc.call::<u64>("ServicesHandle", 0, "core_player", json!([])).unwrap();
    for (method, args) in [("play", json!(["ann", "x", t])), ("set_queue", json!(["ann", [t], 0, true]))] {
        let e = m.bob.rpc.call::<Value>("CorePlayer", id, method, args).unwrap_err();
        assert!(e.contains("may not act as ann"), "{method}: {e}");
    }
    assert!(launched(&m).is_empty());
    // a connection nobody signed in on gets the object (it is only a handle) and nothing from it
    let anon = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let aid = anon.call::<u64>("ServicesHandle", 0, "core_player", json!([])).unwrap();
    for (method, args) in [("play", json!(["ann", "x", t])), ("set_queue", json!(["ann", [t], 0, true])), ("stop", json!([])), ("skip", json!([1])), ("check", json!([])), ("queue_state", json!([])), ("now_playing", json!([]))] {
        let e = anon.call::<Value>("CorePlayer", aid, method, args).unwrap_err();
        assert!(e.contains("nobody is signed in"), "{method}: {e}");
    }
    assert!(m.bob.rpc.call::<Value>("CorePlayer", id, "create_package_drop", json!([])).unwrap_err().contains("no call"));
    assert!(launched(&m).is_empty());
}

#[test]
fn a_core_that_gives_no_player_is_told_in_words_and_never_as_a_player_that_plays_nothing() {
    // a program whose connection is gone: the player it gets refuses with the reason of the failed call
    let lost = RemoteAgentApi::new(Rpc::new(Connection::new(Box::new(std::io::Cursor::new(Vec::new())), Box::new(std::io::sink()))));
    let e = lost.b0().media().player().play("ann", "x", "/a.mp3").unwrap_err();
    assert!(e.contains("the core did not give the media player"), "{e}");
    assert!(!e.contains("does not play media"), "{e}");
}
