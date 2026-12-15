//! Git jobs over the UI socket (KI-3902, F-SDK-7403): the Git app's clone, fetch, pull and push and its "Clone from address" check, in the UI program.
//! The program's end is `RemoteServicesHandle::git_kit()` (a `RemoteCoreGit` over `CoreGit`); the real accounts (`ann` an administrator whose write scope is
//! narrowed to one folder, `bob` a plain person), the real audit sink, the real git engine (`GitKitReal`: vault keys, host-key store, jobs) and the real
//! git program run behind the real UI socket. Nothing runs in the program itself: the keys, the folders and the git program are the core's.
//! The only stand-ins are the ones the engine's own tests use: the kit lets a local folder be cloned (`allow_local`) and answers the host-key probe from a list
//! (no network); both are set on the CORE's kit, never sent by the screen.
//! Linux only: the socket checks the peer with SO_PEERCRED, and the tests run the `git` program.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_accounts::UserStore;
use iyakki_agent::contract_local::uiserve::{start_with, Facets, UiServer, UiSocketConfig};
use iyakki_agent_api::{AccountsApi, AuditApi, GitBatch, GitKit, ServicesB6, ServicesHandle};
use iyakki_compose::rpc::RpcRoots;
use iyakki_sec::policy::{Policy, PolicyOverride, Role};
use iyakki_shared::gitjobs::{AddressCard, AddressWords, BatchSnapshot, CloneSpec, Ctx, CtxFor, GitCheck, Probe, Tools};
use iyakki_shared::gitkeys::{GitKeys, MemStore, Session, Who};
use iyakki_shared::ssh::HostKey;
use iyakki_ui_client::client::Connection;
use iyakki_ui_rpc::{RemoteServicesHandle, Rpc};
use serde_json::{json, Value};

struct Dead;
impl iyakki_proxy::Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

/// The audit sink of the core: every record as (user, event, detail).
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
    /// One line per record: "user event detail".
    fn lines(&self) -> Vec<String> {
        self.0.lock().unwrap().iter().map(|(u, e, d)| format!("{u} {e} {d}")).collect()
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
    fn run_wasm(&self, _: &str, _: &iyakki_sec::policy::Policy, _: &[u8], _: &str) -> Result<String, String> {
        Err("no programs here".into())
    }
    fn power_off(&self) {}
    fn reboot(&self) {}
    fn can_power(&self) -> bool {
        false
    }
}

/// The core's real git engine with the two stand-ins of the engine's own tests: a local folder may be cloned and the host-key probe is answered from a list.
struct LocalKit {
    real: Arc<dyn GitKit>,
    tools: Tools,
    probe: Option<Probe>,
}

impl GitKit for LocalKit {
    fn check_git(&self, search: &str) -> GitCheck {
        self.real.check_git(search)
    }
    fn detect_tools(&self, _search: &str) -> Result<Tools, String> {
        Ok(self.tools.clone())
    }
    fn user_ctx(&self, mut a: CtxFor) -> Result<Ctx, String> {
        a.tools = Some(self.tools.clone());
        if a.probe.is_none() {
            a.probe = self.probe.clone();
        }
        self.real.user_ctx(a)
    }
    fn expand_instance(&self, dir: &Path, user: &str, text: &str) -> Option<Result<iyakki_shared::gitjobs::InstanceRef, String>> {
        self.real.expand_instance(dir, user, text)
    }
    fn removal_risks(&self, git: &Path, dir: &Path) -> String {
        self.real.removal_risks(git, dir)
    }
    fn remove_repo(&self, root: &Path, folder: &str, typed: &str) -> Result<(), String> {
        self.real.remove_repo(root, folder, typed)
    }
    fn repo_status(&self, git: &Path, dir: &Path) -> Result<iyakki_shared::gitjobs::RepoStatus, String> {
        self.real.repo_status(git, dir)
    }
    fn plan_clone(&self, ctx: Ctx, specs: &[CloneSpec]) -> Result<Box<dyn GitBatch>, Vec<(usize, String)>> {
        self.real.plan_clone(ctx, specs)
    }
    fn plan_update(&self, ctx: Ctx, repos: &[iyakki_shared::gitsite::RepoEntry], op: iyakki_shared::gitjobs::Op) -> Result<Box<dyn GitBatch>, Vec<(usize, String)>> {
        self.real.plan_update(ctx, repos, op)
    }
    fn plan_push(&self, ctx: Ctx, url: &str, folder: &str, branch: &str) -> Result<Box<dyn GitBatch>, Vec<(usize, String)>> {
        self.real.plan_push(ctx, url, folder, branch)
    }
}

struct Machine {
    notes: Arc<Notes>,
    /// The one folder `ann` may write in (besides her Repositories folder): her write scope is narrowed to it.
    work: PathBuf,
    /// The core's own data folder: the Repositories folder of `ann` is `data/repositories/ann`.
    data: PathBuf,
    sock: PathBuf,
    svc: Arc<iyakki_agent::services::Services>,
    _on: UiServer,
    dir: PathBuf,
}
impl Drop for Machine {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
impl Machine {
    /// The Repositories folder of `ann` as the core makes it (her write scope does not allow `/home/ann`, so it is the data folder's).
    fn repos(&self) -> PathBuf {
        self.data.join("repositories").join("ann")
    }
}

fn git_program() -> Option<PathBuf> {
    let out = std::process::Command::new("sh").arg("-c").arg("command -v git").output().ok()?;
    let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if out.status.success() && !p.is_empty() {
        Some(PathBuf::from(p))
    } else {
        None
    }
}

fn machine(tag: &str, probe: Option<Probe>) -> Option<Machine> {
    let git = git_program()?;
    iyakki_compose::wire();
    std::env::set_var("IYAKKI_NO_HOST_HOME", "1"); // flaky-ok: the same constant every test sets, never removed
    let d = iyakki_agent::testdir::short("iyakki-rg", tag);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let work = d.join("work");
    std::fs::create_dir_all(&work).unwrap();
    let svc = iyakki_agent::services::Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
    let data = svc.dir().to_path_buf();
    let core = iyakki_agent::contract_local::core_for(&svc);
    let notes = Arc::new(Notes::default());
    let users = Arc::new(Mutex::new(UserStore::open(&d.join("users.json")).unwrap()));
    {
        let mut u = users.lock().unwrap();
        u.create_first_admin("ann", "annpass12345").unwrap();
        u.add_local("bob", "bobpass12345", Role::User).unwrap();
        let me = u.authenticate("ann", "annpass12345").unwrap();
        let ov = PolicyOverride { fs_write: Some(vec![work.display().to_string()]), ..Default::default() };
        u.set_overrides(&me, "ann", ov).unwrap();
    }
    let accounts: Arc<dyn AccountsApi> = Arc::new(users.clone());
    let kit: Arc<dyn GitKit> = Arc::new(LocalKit { real: ServicesB6::git_kit(&svc), tools: Tools { git, ssh: Err("no ssh client in this test".into()), allow_local: true }, probe });
    let roots = RpcRoots::new().with_audit(notes.clone()).with_accounts(accounts).with_file_scope(Arc::new(iyakki_agent::corehandle::LocalFileScope)).with_host(Arc::new(Host)).with_git_kit(kit);
    let facets = Facets { rpc: Some(roots.factory()), ..Facets::default() };
    let cfg = UiSocketConfig { enabled: true, scopes: vec!["settings:read".into(), "flows:read".into()], account: "ui".into(), admin: false, rpc: true };
    let on = start_with(&core, &cfg, "iyakki-test", &d.join("on.sock"), &facets).unwrap();
    let sock = on.path().to_path_buf();
    Some(Machine { notes, work, data, sock, svc, _on: on, dir: d })
}

/// A connection signed in as `name` (the sign-in the page does).
fn person(m: &Machine, name: &str, pw: &str) -> Rpc {
    let rpc = Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap());
    let s: Value = rpc.call("AccountsApi", 0, "authenticate", json!([name, pw])).unwrap();
    assert!(s.get("Ok").is_some(), "{s}");
    rpc
}

/// A connection that never signed in.
fn nobody(m: &Machine) -> Rpc {
    Rpc::new(Connection::unix(&m.sock, Duration::from_secs(10)).unwrap())
}

/// The Git engine as the program has it: the services of the program, over this connection.
fn kit_of(rpc: &Rpc) -> Arc<dyn GitKit> {
    RemoteServicesHandle::new(rpc.clone()).git_kit()
}

/// The `Ctx` the page makes. The root is a folder the SCREEN chose: the core must ignore it.
fn ctx_of(k: &Arc<dyn GitKit>, user: &str, root: &Path) -> Ctx {
    let policy = Policy::resolve(Role::User, &Default::default());
    k.user_ctx(CtxFor { user, policy: &policy, audit: Arc::new(|_, _| {}), root, name: "Repositories", extra_write: None, who: Who::Person, tools: None, probe: None }).unwrap()
}

fn words(url: &str) -> AddressWords {
    AddressWords { url: url.into(), ..Default::default() }
}

fn spec(url: &str) -> CloneSpec {
    CloneSpec { url: url.into(), ..Default::default() }
}

/// A repository with one commit, to clone from.
fn source_repo(base: &Path) -> PathBuf {
    let src = base.join("source-repo");
    std::fs::create_dir_all(&src).unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@example.org", "-c", "init.defaultBranch=main"]).args(args).current_dir(&src).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    };
    git(&["init", "-q"]);
    std::fs::write(src.join("hello.txt"), "hello").unwrap();
    git(&["add", "."]);
    git(&["commit", "-q", "-m", "first"]);
    src
}

/// Ticks a batch until it has nothing pending (or `Confirm` asks the person), at most `secs` seconds.
fn drive(b: &mut dyn GitBatch, secs: u64, stop_on_prompt: bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        b.tick();
        if !b.pending() || (stop_on_prompt && !b.prompts().is_empty()) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn skip() {
    eprintln!("skipped: git is not on PATH");
}

fn key() -> HostKey {
    HostKey { pattern: "example.org".into(), kind: "ssh-ed25519".into(), b64: "AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl".into() }
}

// ---------------------------------------------------------------------------------------------------------------- the tests

#[test]
fn nobody_signed_in_is_refused_in_words_and_nothing_is_planned() {
    let Some(m) = machine("nobody", None) else { return skip() };
    let k = kit_of(&nobody(&m));
    let ctx = ctx_of(&k, "ann", &m.work);
    let e = k.address_plan(&ctx, &m.work, &words("https://example.org/a/b.git")).unwrap_err();
    assert!(e.contains("nobody is signed in"), "{e}");
    let e = k.plan_clone(ctx.clone(), &[spec("https://example.org/a/b.git")]).err().expect("refused");
    assert!(e[0].1.contains("nobody is signed in"), "{e:?}");
    assert!(k.plan_update(ctx.clone(), &[], iyakki_shared::gitjobs::Op::Fetch).is_err());
    assert!(k.plan_push(ctx, "https://example.org/a/b.git", ".", "main").is_err());
    assert!(matches!(k.check_git(""), GitCheck::Missing { message } if message.contains("nobody is signed in")));
    assert!(k.detect_tools("").unwrap_err().contains("nobody is signed in"));
    assert!(!m.repos().exists(), "no folder was made for nobody");
}

#[test]
fn the_context_of_the_program_holds_no_key_and_no_program() {
    let Some(m) = machine("placeholder", None) else { return skip() };
    let k = kit_of(&person(&m, "ann", "annpass12345"));
    let ctx = ctx_of(&k, "ann", &m.work);
    assert!(ctx.tools.git.as_os_str().is_empty() && ctx.tools.ssh.is_err(), "the program names no git and no ssh");
    assert!((ctx.scope)(&m.work).is_err(), "the placeholder allows no write");
    assert!((ctx.probe)("example.org", 22).is_err());
    assert!(!ctx.keys.dir().exists(), "the placeholder keys point at no folder of the core");
}

#[test]
fn the_core_makes_its_own_check_of_an_address_and_names_the_key_of_a_host_rule() {
    let Some(m) = machine("address", None) else { return skip() };
    let ann = person(&m, "ann", "annpass12345");
    let k = kit_of(&ann);
    let ctx = ctx_of(&k, "ann", &m.work);
    // an ssh address with no key: the sentence of the page, the key not ok
    let card: AddressCard = k.address_plan(&ctx, &m.work, &words("ssh://git@example.org/team/app.git")).unwrap();
    assert!(!card.key_ok, "{card:?}");
    assert!(card.key.contains("no key is set for this host"), "{}", card.key);
    assert_eq!(card.host, "example.org");
    assert_eq!(card.folder, "app");
    // the core's own table gets a host rule (a key made in the core): the same check names the key
    let dir = m.svc.git_keys("ann", Arc::new(|_, _| {}), Arc::new(Session { pass: Default::default(), approved: Default::default() })).dir().to_path_buf();
    let keys = GitKeys::new(&dir, Arc::new(MemStore::default()), Arc::new(|_, _| {}), Arc::new(Session { pass: Default::default(), approved: Default::default() }));
    keys.generate("deploy", "test").unwrap();
    keys.set_host_key("example.org", "deploy").unwrap();
    let card = k.address_plan(&ctx, &m.work, &words("ssh://git@example.org/team/app.git")).unwrap();
    assert!(card.key_ok, "{card:?}");
    assert!(card.key.contains("deploy"), "{}", card.key);
    // an https address needs no key; an unencrypted one is refused in the page's words; a folder name that is a path is refused
    assert!(k.address_plan(&ctx, &m.work, &words("https://example.org/team/app.git")).unwrap().key_ok);
    assert!(k.address_plan(&ctx, &m.work, &words("http://example.org/team/app.git")).unwrap_err().contains("not encrypted"));
    let e = k.address_plan(&ctx, &m.work, &AddressWords { folder: "../x".into(), ..words("https://example.org/a/b.git") }).unwrap_err();
    assert!(e.contains("not a folder name"), "{e}");
    // the key itself never reached the program: the placeholder holds nothing
    assert!(!card.key.contains("PRIVATE"));
}

#[test]
fn a_clone_of_a_local_repository_reaches_done_in_the_folder_the_core_chose_whatever_root_the_screen_sent() {
    let Some(m) = machine("clone", None) else { return skip() };
    let src = source_repo(&m.dir);
    let ann = person(&m, "ann", "annpass12345");
    let k = kit_of(&ann);
    // the screen names a folder it may even write in: the core ignores it
    let elsewhere = m.work.join("elsewhere");
    let ctx = ctx_of(&k, "ann", &elsewhere);
    let card = k.address_plan(&ctx, &elsewhere, &words(&src.display().to_string())).unwrap();
    assert_eq!(card.folder, "source-repo");
    let mut b = k.plan_clone(ctx, &[spec(&src.display().to_string())]).map_err(|e| format!("{e:?}")).expect("planned");
    assert_eq!(b.items().len(), 1);
    drive(b.as_mut(), 60, false);
    assert!(!b.pending(), "the clone did not finish: {:?}", b.items().iter().map(|i| (&i.state, &i.last)).collect::<Vec<_>>());
    assert_eq!((b.done(), b.failed()), (1, 0), "{:?}", b.items().iter().map(|i| &i.state).collect::<Vec<_>>());
    let cloned = m.repos().join("source-repo");
    assert!(cloned.join("hello.txt").exists(), "the files are not in the core's Repositories folder {}", cloned.display());
    assert!(!elsewhere.exists(), "the screen's folder was used");
    assert!(std::fs::read_dir(&m.work).unwrap().next().is_none(), "something was written into the folder the screen named");
    assert!(b.agent_dir().is_none(), "the key service's folder is the core's");
    // the audit names the verb, the host name (a local folder is `local`) and the count; never the path
    let lines = m.notes.lines().join("\n");
    assert!(lines.contains("git.job.plan") && lines.contains("ann") && lines.contains("clone local x1"), "{lines}");
    assert!(!lines.contains(&src.display().to_string()) && !lines.contains("source-repo/hello"), "a path reached the audit:\n{lines}");
}

#[test]
fn a_repository_to_update_is_a_plain_folder_name_inside_the_repositories_folder() {
    let Some(m) = machine("update", None) else { return skip() };
    let src = source_repo(&m.dir);
    let ann = person(&m, "ann", "annpass12345");
    let k = kit_of(&ann);
    let mut b = k.plan_clone(ctx_of(&k, "ann", &m.work), &[spec(&src.display().to_string())]).map_err(|e| format!("{e:?}")).expect("planned");
    drive(b.as_mut(), 60, false);
    assert_eq!(b.done(), 1);
    // a fetch of the clone: the page's root is the clone's folder, only its name crosses
    let clone_dir = m.repos().join("source-repo");
    let entry = iyakki_shared::gitsite::RepoEntry { url: src.display().to_string(), path: ".".into(), ..Default::default() };
    let mut f = k.plan_update(ctx_of(&k, "ann", &clone_dir), &[entry.clone()], iyakki_shared::gitjobs::Op::Fetch).map_err(|e| format!("{e:?}")).expect("planned");
    drive(f.as_mut(), 60, false);
    assert_eq!((f.done(), f.failed()), (1, 0), "{:?}", f.items().iter().map(|i| (&i.state, &i.last)).collect::<Vec<_>>());
    // a folder that is not in the Repositories folder is refused, even when the screen's root is a real repository elsewhere
    let outside = m.work.join("source-repo");
    std::fs::create_dir_all(&outside).unwrap();
    let e = k.plan_update(ctx_of(&k, "ann", &outside.join("nothere")), &[entry.clone()], iyakki_shared::gitjobs::Op::Pull).err().expect("refused");
    assert!(e[0].1.contains("not in your Repositories folder"), "{e:?}");
    // the raw words: a path is refused before anything is looked up
    let obj = ann.call::<u64>("ServicesHandle", 0, "core_git", json!([])).unwrap();
    type Planned = Result<(u64, BatchSnapshot), Vec<(usize, String)>>;
    for bad in ["../x", "a/b", "/etc", ".", "..", ".hidden"] {
        let r: Planned = ann.call("CoreGit", obj, "plan_update", json!([bad, [entry], "Fetch"])).unwrap();
        assert!(r.unwrap_err()[0].1.contains("not a folder name"), "{bad}");
        let r: Planned = ann.call("CoreGit", obj, "plan_push", json!([bad, "https://example.org/a/b.git", ".", "main"])).unwrap();
        assert!(r.unwrap_err()[0].1.contains("not a folder name"), "{bad}");
    }
    // a path inside the repository that leaves it is refused; only a fetch or a pull is an update
    let r: Planned = ann.call("CoreGit", obj, "plan_push", json!(["source-repo", "https://example.org/a/b.git", "../..", "main"])).unwrap();
    assert!(r.unwrap_err()[0].1.contains("relative path"));
    let r: Planned = ann.call("CoreGit", obj, "plan_update", json!(["source-repo", [entry], "Clone"])).unwrap();
    assert!(r.unwrap_err()[0].1.contains("fetch or a pull"));
}

#[test]
fn a_host_key_the_person_refuses_copies_nothing_and_a_trust_needs_the_explicit_call() {
    let probe: Probe = Arc::new(|_host, _port| Ok(vec![key()]));
    let Some(m) = machine("hostkey", Some(probe)) else { return skip() };
    let ann = person(&m, "ann", "annpass12345");
    let k = kit_of(&ann);
    let url = "ssh://git@example.org/team/app.git";
    let mut b = k.plan_clone(ctx_of(&k, "ann", &m.work), &[spec(url)]).map_err(|e| format!("{e:?}")).expect("planned");
    // ticking alone never trusts: the batch waits for the person with the host's fingerprint
    drive(b.as_mut(), 20, true);
    let prompts = b.prompts();
    assert_eq!(prompts.len(), 1, "the host asked nothing: {:?}", b.items().iter().map(|i| &i.state).collect::<Vec<_>>());
    assert_eq!((prompts[0].host.as_str(), prompts[0].port), ("example.org", 22));
    assert_eq!(prompts[0].keys[0].fingerprint(), key().fingerprint());
    for _ in 0..5 {
        b.tick();
    }
    assert_eq!(b.prompts().len(), 1, "a tick answered the host-key question");
    // the person refuses
    b.refuse_host("example.org", 22);
    assert!(!b.pending(), "{:?}", b.items().iter().map(|i| &i.state).collect::<Vec<_>>());
    assert_eq!((b.done(), b.failed()), (0, 1));
    assert!(matches!(&b.items()[0].state, iyakki_shared::gitjobs::ItemState::Failed(w) if w.contains("did not trust")), "{:?}", b.items()[0].state);
    // nothing was copied: the Repositories folder holds no repository
    let repos: Vec<_> = std::fs::read_dir(m.repos()).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    assert!(repos.iter().all(|n| n.starts_with('.')), "something was copied: {repos:?}");
    let lines = m.notes.lines().join("\n");
    assert!(lines.contains("git.job.plan") && lines.contains("clone example.org x1"), "{lines}");
    assert!(lines.contains("git.host.refuse") && lines.contains("example.org:22"), "{lines}");
    assert!(!lines.contains("git.host.trust"), "a host was trusted:\n{lines}");
    assert!(!lines.contains("team/app") && !lines.contains("git@"), "an address with a user part or a path reached the audit:\n{lines}");
    // a second batch, and this time the person's call trusts: the audit names the host and the fingerprint
    let mut b = k.plan_clone(ctx_of(&k, "ann", &m.work), &[spec(url)]).map_err(|e| format!("{e:?}")).expect("planned");
    drive(b.as_mut(), 20, true);
    b.trust_host("example.org", 22).expect("trusted by the person's call");
    assert!(b.prompts().is_empty());
    let lines = m.notes.lines().join("\n");
    assert!(lines.contains("git.host.trust") && lines.contains("example.org:22") && lines.contains(&key().fingerprint()), "{lines}");
    // a host that asked nothing cannot be trusted
    assert!(b.trust_host("other.org", 22).is_err());
}

#[test]
fn a_batch_is_the_property_of_the_connection_that_planned_it_and_a_plain_account_works_in_its_own_folders() {
    let Some(m) = machine("owner", None) else { return skip() };
    let src = source_repo(&m.dir);
    let ann = person(&m, "ann", "annpass12345");
    let k = kit_of(&ann);
    let b = k.plan_clone(ctx_of(&k, "ann", &m.work), &[spec(&src.display().to_string())]).map_err(|e| format!("{e:?}")).expect("planned");
    // another connection (bob's) has no such object: an object id of one connection is no handle on another
    let bob = person(&m, "bob", "bobpass12345");
    let e = bob.call::<Value>("CoreGitBatch", 1, "snapshot", json!([])).unwrap_err();
    assert!(!e.is_empty());
    drop(b);
    // bob asks the core himself: the folder is his own, never ann's
    let kb = kit_of(&bob);
    let card = kb.address_plan(&ctx_of(&kb, "bob", &m.work), &m.work, &words("https://example.org/a/b.git"));
    if let Ok(card) = card {
        assert_eq!(card.folder, "b");
    }
    assert!(!m.repos().join("b").exists());
}

// ---- F-SDK-7905 (lane K4): the other calls of the kit, held to the Repositories folder ----

#[test]
fn the_other_calls_of_the_kit_work_inside_the_repositories_folder_only() {
    let Some(m) = machine("others", None) else { return skip() };
    let src = source_repo(&m.dir);
    let ann = person(&m, "ann", "annpass12345");
    let k = kit_of(&ann);
    let mut b = k.plan_clone(ctx_of(&k, "ann", &m.work), &[spec(&src.display().to_string())]).map_err(|e| format!("{e:?}")).expect("planned");
    drive(b.as_mut(), 60, false);
    assert_eq!(b.done(), 1);
    let clone_dir = m.repos().join("source-repo");
    // the status and the risks of a repository in the folder: the program the screen names is dropped
    let st = k.repo_status(Path::new("/nonexistent/program"), &clone_dir).expect("a status");
    assert!(!st.branch.is_empty());
    let risks = k.removal_risks(Path::new("/nonexistent/program"), &clone_dir);
    assert!(!risks.is_empty() && !risks.contains("could not be checked"), "{risks}");
    // a workspace outside the Repositories folder and outside the person's home is refused in words (F-SDK-7905: the READ calls take a readable folder of the home too) and the risk line never comes back empty
    let outside = m.work.join("elsewhere-repo");
    std::fs::create_dir_all(&outside).unwrap();
    assert!(k.repo_status(Path::new("/x"), &outside).unwrap_err().contains("not a folder of your home"));
    assert!(k.removal_risks(Path::new("/x"), &outside).contains("not a folder of your home"));
    // removing: the typed name must match, the root must be the Repositories folder, the folder is a plain name, another account has no such folder
    let root = m.repos();
    assert!(k.remove_repo(&root, "source-repo", "wrong").is_err() && clone_dir.exists());
    assert!(k.remove_repo(&m.work, "elsewhere-repo", "elsewhere-repo").unwrap_err().contains("not in your Repositories folder") && outside.exists());
    assert!(k.remove_repo(&root, "../work", "../work").is_err() && m.work.exists());
    let kb = kit_of(&person(&m, "bob", "bobpass12345"));
    assert!(kb.remove_repo(&root, "source-repo", "source-repo").is_err() && clone_dir.exists(), "another account never removes ann's folder");
    assert!(kb.repo_status(Path::new("/x"), &clone_dir).is_err());
    k.remove_repo(&root, "source-repo", "source-repo").expect("removed");
    assert!(!clone_dir.exists());
    let lines = m.notes.lines().join("\n");
    assert!(lines.contains("git.remove") && lines.contains("source-repo removed"), "{lines}");
    // an instance reference: the text only; other text is not a reference
    let plain = k.expand_instance(Path::new("/nonexistent"), "bob", "https://example.org/a/b.git");
    assert!(plain.is_none(), "{plain:?}");
    assert!(matches!(k.expand_instance(Path::new("/nonexistent"), "bob", "@nothing/a/b"), Some(Err(_))));
    // the old object that took any path is not handed out any more
    assert!(ann.call::<u64>("ServicesHandle", 0, "git_kit", json!([])).is_err());
    // nobody signed in: refused in words, the risk line is never empty
    let none = kit_of(&nobody(&m));
    assert!(none.repo_status(Path::new("/x"), &clone_dir).is_err() && none.remove_repo(&root, "x", "x").is_err());
    assert!(!none.removal_risks(Path::new("/x"), &clone_dir).is_empty());
}
