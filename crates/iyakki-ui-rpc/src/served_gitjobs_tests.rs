//! Unit tests for the Git jobs over the UI socket (KI-3902): the checks the core makes of the words a screen sends, the snapshot that crosses the socket,
//! the placeholder `Ctx` of the program (it holds no key), the core's batch object (owner, audit by names) over a fake batch, and the kit that refuses.
//! They run on any host; the real socket and the real git program are `iyakki-compose/tests/remote_git_real.rs` (Linux).

use super::*;
use iyakki_shared::ssh::HostKey;
use iyakki_shared::gitsite::{parse, ParseOptions};
use iyakki_shared::gitkeys::Auth;
use std::sync::Mutex as StdMutex;

fn item(url: &str, state: ItemState) -> Item {
    let u = parse(url, ParseOptions { allow_local: false }).unwrap();
    let folder = u.path.rsplit('/').next().unwrap_or("x").trim_end_matches(".git").to_string();
    Item { op: Op::Clone, spec: CloneSpec { url: url.into(), ..Default::default() }, url: u, folder, auth: Auth::None, state, job: None, last: String::new(), progress: None, tries: 0 }
}

fn host_key() -> HostKey {
    HostKey { pattern: "example.org".into(), kind: "ssh-ed25519".into(), b64: "AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl".into() }
}

/// A batch that does nothing but remember what it was asked.
struct FakeBatch {
    items: Vec<Item>,
    phase: Phase,
    prompts: Vec<HostPrompt>,
    changed: bool,
    ticks: usize,
    trusted: Arc<StdMutex<Vec<(String, u16)>>>,
}

impl FakeBatch {
    fn new(items: Vec<Item>, prompts: Vec<HostPrompt>) -> FakeBatch {
        let phase = if prompts.is_empty() { Phase::Running } else { Phase::Confirm };
        FakeBatch { items, phase, prompts, changed: true, ticks: 0, trusted: Arc::default() }
    }
}

impl GitBatch for FakeBatch {
    fn items(&self) -> Vec<Item> {
        self.items.clone()
    }
    fn phase(&self) -> Phase {
        self.phase.clone()
    }
    fn prompts(&self) -> Vec<HostPrompt> {
        self.prompts.clone()
    }
    fn done(&self) -> usize {
        self.items.iter().filter(|i| i.state == ItemState::Done).count()
    }
    fn failed(&self) -> usize {
        self.items.iter().filter(|i| matches!(i.state, ItemState::Failed(_))).count()
    }
    fn pending(&self) -> bool {
        self.items.iter().any(|i| matches!(i.state, ItemState::Queued | ItemState::Running))
    }
    fn running_count(&self) -> usize {
        self.items.iter().filter(|i| i.state == ItemState::Running).count()
    }
    fn tick(&mut self) {
        self.ticks += 1;
        for i in &mut self.items {
            if i.state == ItemState::Queued {
                i.state = ItemState::Done;
            }
        }
    }
    fn trust_host(&mut self, host: &str, port: u16) -> Result<(), String> {
        let Some(at) = self.prompts.iter().position(|p| p.host == host && p.port == port) else { return Err("that host is not waiting for a decision".into()) };
        self.prompts.remove(at);
        self.trusted.lock().unwrap().push((host.into(), port));
        self.phase = Phase::Running;
        Ok(())
    }
    fn refuse_host(&mut self, host: &str, port: u16) {
        self.prompts.retain(|p| !(p.host == host && p.port == port));
        for i in &mut self.items {
            i.state = ItemState::Failed(format!("you did not trust the host key of {host}"));
        }
        self.phase = Phase::Done;
    }
    fn retry(&mut self, item: usize) -> bool {
        match self.items.get_mut(item) {
            Some(i) if matches!(i.state, ItemState::Failed(_)) => {
                i.state = ItemState::Queued;
                true
            }
            _ => false,
        }
    }
    fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    fn agent_dir(&self) -> Option<PathBuf> {
        Some(PathBuf::from("/core/only"))
    }
    fn set_state(&mut self, item: usize, state: ItemState) {
        self.items[item].state = state;
    }
}

type Lines = Arc<StdMutex<Vec<(String, String)>>>;

fn obj(owner: &str, b: FakeBatch) -> (BatchObj, Lines) {
    (BatchObj { owner: owner.into(), batch: Mutex::new(Box::new(b)) }, Arc::default())
}

fn call(o: &BatchObj, lines: &Lines, me: &str, method: &str, a: Value) -> Result<Value, String> {
    let l = lines.clone();
    o.call(me, method, a, &move |what, detail| l.lock().unwrap().push((what.into(), detail.into())))
}

fn temp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-gj-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

// ---------------------------------------------------------------------------------------------------------------- the checks of the words

#[test]
fn a_repository_folder_is_one_plain_name_and_never_a_path() {
    for ok in ["repo", "my-repo.1", "Repo_2"] {
        assert!(plain_folder(ok).is_ok(), "{ok}");
    }
    for bad in ["", ".", "..", "a/b", "../x", ".hidden", "a\\b", "a\0b", "/abs", "x\n"] {
        assert!(plain_folder(bad).is_err(), "{bad:?}");
    }
    assert!(plain_folder(&"a".repeat(MAX_FOLDER + 1)).is_err());
    // the refusal repeats at most a few characters of what was sent, never a NUL or a line break
    let why = plain_folder("a\0\nb/c").unwrap_err();
    assert!(!why.contains('\0') && !why.contains('\n'), "{why}");
}

#[test]
fn a_path_inside_a_repository_is_dot_or_relative_without_dotdot() {
    for ok in [".", "sub", "a/b/c"] {
        assert!(inner_path(ok).is_ok(), "{ok}");
    }
    for bad in ["", "/etc", "../x", "a/../b", "a//b", "a\\b", "a\0b", "a/"] {
        assert!(inner_path(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn the_clone_lines_are_checked_by_line_number_and_a_wrong_line_stops_all() {
    let good = CloneSpec { url: "https://example.org/a/b.git".into(), ..Default::default() };
    assert!(check_specs(&[good.clone()]).is_ok());
    let nul = CloneSpec { url: "https://example.org/a\0".into(), ..Default::default() };
    let empty = CloneSpec::default();
    let long = CloneSpec { url: format!("https://example.org/{}", "a".repeat(MAX_URL)), ..Default::default() };
    let branch = CloneSpec { branch: "b".repeat(MAX_BRANCH + 1), ..good.clone() };
    let folder = CloneSpec { folder: "f".repeat(MAX_FOLDER + 1), ..good.clone() };
    let errs = check_specs(&[good.clone(), nul, empty, long, branch, folder]).unwrap_err();
    assert_eq!(errs.iter().map(|e| e.0).collect::<Vec<_>>(), vec![2, 3, 4, 5, 6], "line 1 is fine, the others are named");
    let many = vec![good; MAX_ITEMS + 1];
    assert_eq!(check_specs(&many).unwrap_err()[0].0, 0);
}

#[test]
fn the_entries_of_an_update_keep_only_the_address_the_path_the_branch_and_the_depth() {
    let e = RepoEntry { url: "https://example.org/a/b.git".into(), path: ".".into(), branch: "main".into(), key: "my-key".into(), depth: 3, test: "rm -rf /".into(), run: "x".into(), ..Default::default() };
    let out = clean_entries(&[e]).unwrap();
    assert_eq!(out.len(), 1);
    assert_eq!((out[0].url.as_str(), out[0].path.as_str(), out[0].branch.as_str(), out[0].depth), ("https://example.org/a/b.git", ".", "main", 3));
    assert!(out[0].key.is_empty() && out[0].test.is_empty() && out[0].run.is_empty(), "nothing else of the screen is passed on");
    let bad = RepoEntry { url: "https://example.org/a".into(), path: "../x".into(), ..Default::default() };
    let errs = clean_entries(&[RepoEntry { url: "https://example.org/a".into(), path: ".".into(), ..Default::default() }, bad]).unwrap_err();
    assert_eq!(errs[0].0, 2);
    assert!(clean_entries(&[]).is_err());
}

#[test]
fn the_words_of_the_address_check_are_limited_and_have_no_nul() {
    let w = AddressWords { url: "https://example.org/a".into(), ..Default::default() };
    assert!(check_words(&w).is_ok());
    assert!(check_words(&AddressWords { url: "a\0".into(), ..w.clone() }).is_err());
    assert!(check_words(&AddressWords { folder: "f".repeat(MAX_FOLDER + 1), ..w.clone() }).is_err());
    assert!(check_host("example.org").is_ok() && check_host("").is_err() && check_host("a\0b").is_err());
}

#[test]
fn a_repository_is_found_again_inside_the_repositories_folder_only() {
    let base = temp("repo-dir");
    let repos = base.join("Repositories");
    std::fs::create_dir_all(repos.join("app")).unwrap();
    std::fs::create_dir_all(base.join("outside")).unwrap();
    std::fs::write(repos.join("file"), "x").unwrap();
    assert!(repo_dir(&repos, "app").is_ok());
    assert!(repo_dir(&repos, "missing").unwrap_err().contains("not in your Repositories folder"));
    assert!(repo_dir(&repos, "file").is_err(), "a file is no repository");
    assert!(repo_dir(&repos, "../outside").is_err());
    assert!(repo_dir(&repos, "..").is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(base.join("outside"), repos.join("link")).unwrap();
        assert!(repo_dir(&repos, "link").is_err(), "a link that leaves the folder is refused");
    }
    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn the_audit_words_name_the_verb_the_hosts_and_the_count_and_never_an_address() {
    let items = vec![item("git@github.com:team/secret-repo.git", ItemState::Queued), item("https://example.org/a/b.git", ItemState::Queued), item("https://example.org/c/d.git", ItemState::Queued)];
    let w = plan_words("clone", &items);
    assert_eq!(w, "clone github.com,example.org x3");
    for leak in ["git@", "secret-repo", "team", "/a/b"] {
        assert!(!w.contains(leak), "{leak} reached the audit words: {w}");
    }
}

// ---------------------------------------------------------------------------------------------------------------- what crosses the socket

#[test]
fn a_snapshot_goes_over_the_socket_and_comes_back_equal() {
    let mut it = item("git@example.org:team/app.git", ItemState::Failed("no".into()));
    it.auth = Auth::Key { id: "my-key".into(), from_workspace: false };
    it.progress = Some(0.5);
    it.last = "Receiving objects".into();
    let snap = BatchSnapshot {
        items: vec![it, item("https://example.org/a/b.git", ItemState::Running)],
        phase: Phase::Confirm,
        prompts: vec![HostPrompt { host: "example.org".into(), port: 22, keys: vec![host_key()] }],
        done: 0,
        failed: 1,
        pending: true,
        running_count: 1,
        changed: true,
    };
    let wire = serde_json::to_string(&snap).unwrap();
    let back: BatchSnapshot = serde_json::from_str(&wire).unwrap();
    assert_eq!(back, snap);
    // the answers of the plan calls and the kit data too
    let planned: Result<(u64, BatchSnapshot), LineErrors> = Ok((7, snap));
    let back: Result<(u64, BatchSnapshot), LineErrors> = serde_json::from_value(serde_json::to_value(&planned).unwrap()).unwrap();
    assert_eq!(back.unwrap().0, 7);
    let errs: Result<(u64, BatchSnapshot), LineErrors> = Err(vec![(2, "not a branch name".into())]);
    let back: Result<(u64, BatchSnapshot), LineErrors> = serde_json::from_value(serde_json::to_value(&errs).unwrap()).unwrap();
    assert_eq!(back.unwrap_err(), vec![(2, "not a branch name".to_string())]);
    for op in [Op::Clone, Op::Fetch, Op::Pull, Op::Push] {
        assert_eq!(serde_json::from_value::<Op>(serde_json::to_value(op).unwrap()).unwrap(), op);
    }
    let words = AddressWords { url: "u".into(), branch: "b".into(), depth: 1, folder: "f".into(), submodules: true };
    assert_eq!(serde_json::from_value::<AddressWords>(serde_json::to_value(&words).unwrap()).unwrap(), words);
    let card = AddressCard { kind: "https".into(), host: "h".into(), folder: "f".into(), key: "k".into(), key_ok: true, lines: vec!["l".into()] };
    assert_eq!(serde_json::from_value::<AddressCard>(serde_json::to_value(&card).unwrap()).unwrap(), card);
}

#[test]
fn a_lost_core_ends_every_unfinished_item_with_the_reason() {
    let snap = BatchSnapshot {
        items: vec![item("https://example.org/a/a.git", ItemState::Done), item("https://example.org/a/b.git", ItemState::Running), item("https://example.org/a/c.git", ItemState::Queued)],
        phase: Phase::Running,
        prompts: vec![HostPrompt { host: "h".into(), port: 22, keys: vec![] }],
        done: 1,
        failed: 0,
        pending: true,
        running_count: 1,
        changed: false,
    };
    let lost = BatchSnapshot::lost("connection closed", snap);
    assert!(!lost.pending && lost.phase == Phase::Done && lost.prompts.is_empty() && lost.running_count == 0);
    assert_eq!((lost.done, lost.failed), (1, 2));
    assert!(matches!(&lost.items[1].state, ItemState::Failed(w) if w == "connection closed"));
}

#[test]
fn the_placeholder_context_of_the_program_holds_no_key_and_starts_nothing() {
    let policy = iyakki_sec::policy::Policy::resolve(iyakki_sec::policy::Role::User, &Default::default());
    let audit: AuditFn = Arc::new(|_, _| {});
    let root = PathBuf::from("/somewhere/Repositories");
    let a = CtxFor { user: "ann", policy: &policy, audit, root: &root, name: "Repositories", extra_write: None, who: Who::Person, tools: None, probe: None };
    let ctx = placeholder_ctx(&a);
    assert_eq!((ctx.owner.as_str(), ctx.workspace.as_str(), ctx.root.as_path()), ("ann", "Repositories", root.as_path()), "the words are carried");
    assert!(ctx.tools.git.as_os_str().is_empty() && ctx.tools.ssh.is_err() && !ctx.tools.allow_local, "no program is named");
    assert!(ctx.ws_keys.is_empty() && ctx.run_dir.as_os_str().is_empty());
    assert!((ctx.scope)(Path::new("/tmp/x")).is_err(), "no write is allowed from the placeholder");
    assert!((ctx.probe)("example.org", 22).is_err(), "no ssh client is asked");
    assert!(ctx.keys.dir().starts_with("/nonexistent"), "the keys sit in a folder that does not exist");
    assert_eq!(repo_word(&ctx), "Repositories");
}

#[test]
fn a_kit_the_core_does_not_serve_refuses_every_job_in_words_and_the_address_check_too() {
    let k = RefusingGitKit("no git engine here".into());
    assert!(matches!(k.check_git(""), GitCheck::Missing { message } if message == "no git engine here"));
    assert_eq!(k.detect_tools("").unwrap_err(), "no git engine here");
    let policy = iyakki_sec::policy::Policy::resolve(iyakki_sec::policy::Role::User, &Default::default());
    let a = CtxFor { user: "ann", policy: &policy, audit: Arc::new(|_, _| {}), root: Path::new("/r"), name: "n", extra_write: None, who: Who::Person, tools: None, probe: None };
    let ctx = k.user_ctx(a).unwrap();
    assert_eq!(k.address_plan(&ctx, Path::new("/r"), &AddressWords::default()).unwrap_err(), "no git engine here");
    assert_eq!(k.plan_clone(ctx.clone(), &[]).err().unwrap(), vec![(0, "no git engine here".to_string())]);
    assert!(k.plan_update(ctx.clone(), &[], Op::Fetch).is_err());
    assert!(k.plan_push(ctx, "u", ".", "main").is_err());
}

// ---------------------------------------------------------------------------------------------------------------- the core's batch object

#[test]
fn a_batch_answers_only_the_account_that_planned_it() {
    let (o, lines) = obj("ann", FakeBatch::new(vec![item("https://example.org/a/b.git", ItemState::Queued)], vec![]));
    let e = call(&o, &lines, "bob", "snapshot", json!([])).unwrap_err();
    assert!(e.contains("another account"), "{e}");
    assert!(call(&o, &lines, "bob", "tick", json!([])).is_err());
    assert!(call(&o, &lines, "bob", "trust_host", json!(["example.org", 22])).is_err());
    assert!(call(&o, &lines, "ann", "snapshot", json!([])).is_ok());
}

#[test]
fn one_tick_answers_the_whole_picture_and_the_changed_flag_is_given_once() {
    let (o, lines) = obj("ann", FakeBatch::new(vec![item("https://example.org/a/b.git", ItemState::Queued)], vec![]));
    let first: BatchSnapshot = serde_json::from_value(call(&o, &lines, "ann", "snapshot", json!([])).unwrap()).unwrap();
    assert!(first.pending && first.changed && first.done == 0);
    let tick: BatchSnapshot = serde_json::from_value(call(&o, &lines, "ann", "tick", json!([])).unwrap()).unwrap();
    assert!(!tick.pending && tick.done == 1 && !tick.changed, "the flag was taken by the first answer");
    assert_eq!(call(&o, &lines, "ann", "take_changed", json!([])).unwrap(), json!(false));
    assert!(call(&o, &lines, "ann", "nope", json!([])).unwrap_err().contains("has no call"));
}

#[test]
fn a_host_is_trusted_only_by_the_explicit_call_and_the_audit_names_the_host_and_the_fingerprint() {
    let prompt = HostPrompt { host: "example.org".into(), port: 22, keys: vec![host_key()] };
    let fake = FakeBatch::new(vec![item("git@example.org:team/app.git", ItemState::Queued)], vec![prompt]);
    let trusted = fake.trusted.clone();
    let (o, lines) = obj("ann", fake);
    // asking for the picture, ticking and even retrying trust nothing
    let snap: BatchSnapshot = serde_json::from_value(call(&o, &lines, "ann", "snapshot", json!([])).unwrap()).unwrap();
    assert_eq!(snap.phase, Phase::Confirm);
    assert_eq!(snap.prompts[0].host, "example.org");
    call(&o, &lines, "ann", "tick", json!([])).unwrap();
    call(&o, &lines, "ann", "retry", json!([0])).unwrap();
    assert!(trusted.lock().unwrap().is_empty(), "no host was trusted without the person's call");
    assert!(lines.lock().unwrap().is_empty());
    // a host that asked nothing is not trusted, and nothing is audited
    let r: (Result<(), String>, BatchSnapshot) = serde_json::from_value(call(&o, &lines, "ann", "trust_host", json!(["other.org", 22])).unwrap()).unwrap();
    assert!(r.0.is_err());
    assert!(lines.lock().unwrap().is_empty());
    // the person's click
    let r: (Result<(), String>, BatchSnapshot) = serde_json::from_value(call(&o, &lines, "ann", "trust_host", json!(["example.org", 22])).unwrap()).unwrap();
    assert!(r.0.is_ok() && r.1.prompts.is_empty() && r.1.phase == Phase::Running);
    assert_eq!(*trusted.lock().unwrap(), vec![("example.org".to_string(), 22)]);
    let l = lines.lock().unwrap();
    assert_eq!(l.len(), 1);
    assert_eq!(l[0].0, "git.host.trust");
    assert!(l[0].1.contains("ann") && l[0].1.contains("example.org:22") && l[0].1.contains(&host_key().fingerprint()), "{}", l[0].1);
    assert!(!l[0].1.contains("AAAAC3"), "the key itself is not in the audit: {}", l[0].1);
}

#[test]
fn a_refused_host_fails_its_items_and_the_refusal_is_audited_by_name() {
    let prompt = HostPrompt { host: "example.org".into(), port: 22, keys: vec![host_key()] };
    let (o, lines) = obj("ann", FakeBatch::new(vec![item("git@example.org:team/app.git", ItemState::Queued)], vec![prompt]));
    let s: BatchSnapshot = serde_json::from_value(call(&o, &lines, "ann", "refuse_host", json!(["example.org", 22])).unwrap()).unwrap();
    assert!(!s.pending && s.failed == 1 && s.prompts.is_empty() && s.phase == Phase::Done);
    let l = lines.lock().unwrap();
    assert_eq!(l.len(), 1);
    assert_eq!(l[0].0, "git.host.refuse");
    assert!(l[0].1.contains("example.org:22"));
}

#[test]
fn a_failed_item_runs_again_on_retry_and_the_answer_says_so() {
    let (o, lines) = obj("ann", FakeBatch::new(vec![item("https://example.org/a/b.git", ItemState::Failed("x".into()))], vec![]));
    let r: (bool, BatchSnapshot) = serde_json::from_value(call(&o, &lines, "ann", "retry", json!([0])).unwrap()).unwrap();
    assert!(r.0 && r.1.pending);
    let r: (bool, BatchSnapshot) = serde_json::from_value(call(&o, &lines, "ann", "retry", json!([9])).unwrap()).unwrap();
    assert!(!r.0);
}

// ---- F-SDK-7905 (lane K4): the other calls of the kit, held to the Repositories folder ----

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-gitk-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_repository_directory_must_be_inside_the_repositories_folder_after_links_are_followed() {
    let base = scratch("inside");
    let repos = base.join("Repositories");
    std::fs::create_dir_all(repos.join("proj")).unwrap();
    std::fs::write(repos.join("a-file"), "x").unwrap();
    let elsewhere = base.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    assert_eq!(inside_repos(&repos, &repos.join("proj"), false).unwrap(), std::fs::canonicalize(repos.join("proj")).unwrap());
    // the Repositories folder itself is a root to remove in, not a repository to look into
    assert!(inside_repos(&repos, &repos, false).is_err());
    assert!(inside_repos(&repos, &repos, true).is_ok());
    // an IDE workspace outside the folder is refused in the one sentence of the Git app
    let e = inside_repos(&repos, &elsewhere, false).unwrap_err();
    assert!(e.contains("not in your Repositories folder"), "{e}");
    assert!(inside_repos(&repos, &elsewhere, true).is_err());
    // a file, a missing folder and a path that climbs out are not repositories
    assert!(inside_repos(&repos, &repos.join("a-file"), false).is_err());
    assert!(inside_repos(&repos, &repos.join("nope"), false).is_err());
    assert!(inside_repos(&repos, &repos.join("proj/../../elsewhere"), false).is_err());
    // a link inside the folder that points out of it does not lead out
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&elsewhere, repos.join("escape")).unwrap();
        assert!(inside_repos(&repos, &repos.join("escape"), false).is_err());
    }
    let _ = std::fs::remove_dir_all(base);
}

// F-SDK-7905, the owner's rule: an IDE workspace may name only folders inside the person's home that the file rules allow reading (the READ calls; a removal stays in Repositories)
#[test]
fn a_workspace_outside_repositories_is_accepted_only_inside_the_home_and_only_where_the_file_rules_allow_reading() {
    let base = scratch("workspace");
    let (home, repos) = (base.join("home"), base.join("home/Repositories"));
    for d in ["home/Repositories/proj", "home/Projects/app", "home/Projects/secret", "home/.ssh/keys", "outside/app"] {
        std::fs::create_dir_all(base.join(d)).unwrap();
    }
    std::fs::write(home.join("Projects/a-file"), "x").unwrap();
    let allow = |_: &Path| Ok(());
    let deny_secret = |p: &Path| if p.ends_with("secret") { Err("no".to_string()) } else { Ok(()) };
    let canon = |p: PathBuf| std::fs::canonicalize(p).unwrap();
    // a repository of Repositories as before, and a workspace elsewhere in the home
    assert_eq!(inside_workspace(&repos, &home, &repos.join("proj"), &allow).unwrap(), canon(repos.join("proj")));
    assert_eq!(inside_workspace(&repos, &home, &home.join("Projects/app"), &allow).unwrap(), canon(home.join("Projects/app")));
    // the file rules decide: a folder they do not let the account read is refused, in the one sentence that repeats no folder
    let e = inside_workspace(&repos, &home, &home.join("Projects/secret"), &deny_secret).unwrap_err();
    assert!(e.contains("may read") && !e.contains("secret"), "{e}");
    // outside the home, the home itself, a hidden part of the home, a file and a missing folder are refused
    for no in [base.join("outside/app"), home.clone(), home.join(".ssh/keys"), home.join("Projects/a-file"), home.join("Projects/nope"), home.join("Projects/../../outside/app")] {
        assert!(inside_workspace(&repos, &home, &no, &allow).is_err(), "{no:?}");
    }
    // a link in the home that leads out of it does not lead out
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(base.join("outside/app"), home.join("Projects/out-link")).unwrap();
        assert!(inside_workspace(&repos, &home, &home.join("Projects/out-link"), &allow).is_err());
        // and a link from outside that leads in is the folder it points to, judged there
        std::os::unix::fs::symlink(home.join("Projects/app"), base.join("outside/in-link")).unwrap();
        assert_eq!(inside_workspace(&repos, &home, &base.join("outside/in-link"), &allow).unwrap(), canon(home.join("Projects/app")));
    }
    let _ = std::fs::remove_dir_all(base);
}

#[test]
fn the_words_of_a_removal_and_of_an_instance_text_are_bounded() {
    assert!(check_removal("proj", "proj").is_ok());
    assert!(check_removal("../proj", "proj").is_err(), "a folder is a plain name");
    assert!(check_removal("proj", &"x".repeat(MAX_FOLDER + 1)).is_err());
    assert!(check_removal("proj", "pro\0j").is_err());
    assert!(check_instance_text("@gitea/owner/repo").is_ok());
    assert!(check_instance_text(&"a".repeat(MAX_URL + 1)).is_err());
    assert!(check_instance_text("@a\0b").is_err());
}

#[test]
fn a_kit_that_refuses_says_so_for_the_four_calls_too_and_never_reports_nothing_to_lose() {
    let k = RefusingGitKit("no git here".into());
    assert!(k.removal_risks(Path::new("/x"), Path::new("/x")).contains("no git here"), "an empty risk line would look like 'safe to remove'");
    assert_eq!(k.remove_repo(Path::new("/x"), "x", "x").unwrap_err(), "no git here");
    assert_eq!(k.repo_status(Path::new("/x"), Path::new("/x")).unwrap_err(), "no git here");
    assert!(k.expand_instance(Path::new("/x"), "amy", "@a/b/c").is_none());
}
