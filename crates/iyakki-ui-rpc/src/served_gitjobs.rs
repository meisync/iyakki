//! Git jobs over the UI socket (KI-3902, F-SDK-7403, KI-1097 `git_kit`): clone, fetch, pull and push of the Git app, and its "Clone from address"
//! check, in the UI program. Before this file the program's `git_kit()` was the quiet `NoGitKit`, so every job ended with "unavailable: this core does
//! not serve this call". The objects are `CoreGit` (one per connection, root call `core_git`) and one `CoreGitBatch` for each job the person starts.
//!
//! The pattern is the one of `served_exec.rs`: the screen sends WORDS, the core binds the account of the connection, checks the policy, does the work
//! and audits by names. The rules, kept in this one file (the screen's own checks are not trusted):
//! * Who: every call acts for the account signed in on the connection; nobody signed in is refused in words. A batch answers only to the account that
//!   planned it.
//! * Keys: a `Ctx` (the vault, the host-key store, the closures) NEVER crosses the socket. The core builds its OWN `Ctx` with the real kit
//!   (`user_ctx`) for the account of the connection; the program holds only a placeholder with words in it ([`placeholder_ctx`]) and never a key.
//! * Folders: the screen never names a folder. The Repositories folder is the core's (`default_repos_root`); a root the screen sends is ignored. A
//!   repository to update or push is a plain folder NAME inside it (no `/`, no `..`), found again by the core.
//! * Host keys: trusting a host is the person's decision: only the screen's explicit `trust_host` call (from the person's click) trusts one; the core
//!   audits `git.host.trust` with the host and the fingerprint names only. Nothing here is reached by an assistant.
//! * Audit: `git.job.plan` (kind, host names, count) and `git.host.trust` / `git.host.refuse`; never a URL with a user part, a token, a path or output.
//! * Not served: the other methods of `GitKit` (instances, removal, repo status) keep their quiet default in the program, as before.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use iyakki_agent_api::{GitBatch, GitKit, ServicesHandle};
use iyakki_shared::gitjobs::{AddressCard, AddressWords, BatchSnapshot, CloneSpec, Ctx, CtxFor, GitCheck, HostPrompt, Item, ItemState, Op, Phase, Tools};
use iyakki_shared::gitkeys::{AuditFn, GitKeys, SecretStore, Session, Who};
use iyakki_shared::gitsite::RepoEntry;
use serde_json::{json, Value};
use zeroize::Zeroizing;

use crate::served::{Served, ServedParts, NOT_SERVED};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreGit";
const BATCH: &str = "CoreGitBatch";
const REPOS_NAME: &str = "Repositories";
const MAX_URL: usize = 2048;
const MAX_BRANCH: usize = 120;
const MAX_FOLDER: usize = 128;
const MAX_PATH: usize = 256;
const MAX_HOST: usize = 253;
/// The most repositories one batch holds (the core's engine has the same limit).
const MAX_ITEMS: usize = 40;
const TOO_MANY: &str = "too many jobs are open on this connection; finish one first";

/// What the core says to a line error list as the screen reads it: (line, sentence).
pub type LineErrors = Vec<(usize, String)>;

/// The core's end: the real kit as the root object `CoreGit`.
pub(crate) fn serve_git_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_git" => ServedParts::need(&root.parts.git, "git engine").and_then(|kit| {
            let svc = root.svc.clone();
            ser(&reg.add(Obj::Served(Arc::new(GitObj { kit, svc }))))
        }),
        // the older object over the core's own kit: what is not a job (`expand_instance`, `removal_risks`, `remove_repo`, `repo_status`) is asked of it
        "git_kit" => ser(&reg.add(Obj::GitKit(root.svc.git_kit()))),
        _ => return None,
    })
}

// ---------------------------------------------------------------------------------------------------------------- the pure checks

fn no_nul(s: &str) -> bool {
    !s.contains('\0')
}

/// A repository folder the screen names: a plain name, one component, never a path.
pub(crate) fn plain_folder(word: &str) -> Result<(), String> {
    let bad = word.is_empty() || word.len() > MAX_FOLDER || word.contains(['/', '\\', '\0']) || word == "." || word == ".." || word.starts_with('.') || word.chars().any(char::is_control);
    if bad {
        Err(format!("`{}` is not a folder name: a repository is a plain folder name inside the Repositories folder", word.chars().take(40).collect::<String>().replace(['\0', '\n'], "")))
    } else {
        Ok(())
    }
}

/// The place inside a repository folder an entry names: `.` (the folder itself) or a relative path without `..`.
pub(crate) fn inner_path(p: &str) -> Result<(), String> {
    if p == "." {
        return Ok(());
    }
    let bad = p.is_empty() || p.len() > MAX_PATH || p.starts_with('/') || p.contains(['\\', '\0']) || p.split('/').any(|c| c == ".." || c.is_empty());
    if bad {
        Err("a path inside the repository is `.` or a relative path without `..`".into())
    } else {
        Ok(())
    }
}

/// One clone line as the screen sent it (line numbers count from 1, as the person reads them).
pub(crate) fn check_spec(n: usize, s: &CloneSpec) -> Result<(), (usize, String)> {
    if s.url.is_empty() || s.url.len() > MAX_URL || !no_nul(&s.url) {
        return Err((n, format!("the address is empty, longer than {MAX_URL} characters or has a NUL")));
    }
    if s.branch.len() > MAX_BRANCH || !no_nul(&s.branch) {
        return Err((n, "the branch name is too long".into()));
    }
    if s.folder.len() > MAX_FOLDER || !no_nul(&s.folder) {
        return Err((n, "the folder name is too long".into()));
    }
    Ok(())
}

/// All the clone lines: every line that is wrong is named, none starts when one is.
pub(crate) fn check_specs(specs: &[CloneSpec]) -> Result<(), LineErrors> {
    if specs.len() > MAX_ITEMS {
        return Err(vec![(0, format!("at most {MAX_ITEMS} repositories at a time"))]);
    }
    let errs: LineErrors = specs.iter().enumerate().filter_map(|(i, s)| check_spec(i + 1, s).err()).collect();
    if errs.is_empty() {
        Ok(())
    } else {
        Err(errs)
    }
}

/// The entries of a fetch or a pull, rebuilt from the words the core accepts: only the address, the path, the branch and the depth are kept.
pub(crate) fn clean_entries(entries: &[RepoEntry]) -> Result<Vec<RepoEntry>, LineErrors> {
    if entries.is_empty() || entries.len() > MAX_ITEMS {
        return Err(vec![(0, format!("between 1 and {MAX_ITEMS} repositories at a time"))]);
    }
    let mut errs = LineErrors::new();
    let mut out = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        if e.url.is_empty() || e.url.len() > MAX_URL || !no_nul(&e.url) {
            errs.push((i + 1, "the address is empty or too long".into()));
        } else if e.branch.len() > MAX_BRANCH || !no_nul(&e.branch) {
            errs.push((i + 1, "the branch name is too long".into()));
        } else if let Err(why) = inner_path(&e.path) {
            errs.push((i + 1, why));
        } else {
            out.push(RepoEntry { url: e.url.clone(), path: e.path.clone(), branch: e.branch.clone(), depth: e.depth, ..Default::default() });
        }
    }
    if errs.is_empty() {
        Ok(out)
    } else {
        Err(errs)
    }
}

/// The words of the address check: lengths and NUL only; the address itself is judged by the kit.
pub(crate) fn check_words(w: &AddressWords) -> Result<(), String> {
    if w.url.len() > MAX_URL || !no_nul(&w.url) || w.branch.len() > MAX_BRANCH || !no_nul(&w.branch) || w.folder.len() > MAX_FOLDER || !no_nul(&w.folder) {
        return Err("the address, branch or folder is too long, or has a NUL".into());
    }
    Ok(())
}

/// A host name or port the screen sends in an answer to a host-key question.
pub(crate) fn check_host(host: &str) -> Result<(), String> {
    if host.is_empty() || host.len() > MAX_HOST || !no_nul(host) {
        return Err("which host? give its name".into());
    }
    Ok(())
}

/// The repository folder `word` inside `repos`: it must be a folder that is there and stay inside after links are followed.
pub(crate) fn repo_dir(repos: &Path, word: &str) -> Result<PathBuf, String> {
    plain_folder(word)?;
    let gone = || "That repository is not in your Repositories folder (a repository outside it cannot be worked on from here).".to_string();
    let inside = std::fs::canonicalize(repos.join(word)).map_err(|_| gone())?;
    let base = std::fs::canonicalize(repos).map_err(|_| gone())?;
    if inside == base || !inside.starts_with(&base) || !inside.is_dir() {
        return Err(gone());
    }
    Ok(inside)
}

/// What the person's audit line names of a batch: the verb, the host names (no user part, no path) and the count.
pub(crate) fn plan_words(kind: &str, items: &[Item]) -> String {
    let mut hosts: Vec<String> = Vec::new();
    for it in items {
        let h = if it.url.host.is_empty() { "local".to_string() } else { it.url.host.chars().take(80).collect() };
        if !hosts.contains(&h) {
            hosts.push(h);
        }
    }
    format!("{kind} {} x{}", hosts.join(","), items.len())
}

/// Everything the screen reads of a batch, in one answer. The core's flag "entries were written into project.json" is taken here.
pub(crate) fn snapshot_of(b: &mut dyn GitBatch) -> BatchSnapshot {
    BatchSnapshot { items: b.items(), phase: b.phase(), prompts: b.prompts(), done: b.done(), failed: b.failed(), pending: b.pending(), running_count: b.running_count(), changed: b.take_changed() }
}

fn search_path() -> String {
    std::env::var("PATH").unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------------------------- the core's objects

struct GitObj {
    kit: Arc<dyn GitKit>,
    svc: Arc<dyn ServicesHandle>,
}

impl GitObj {
    fn audit(reg: &Registry<'_>, what: &str, detail: &str) {
        if let Some(f) = reg.side().audit {
            f(what, detail);
        }
    }

    /// The Repositories folder of the account and the extra folder the write check must allow, both the core's own.
    fn repos(&self, reg: &Registry<'_>, me: &str) -> Result<(PathBuf, Option<PathBuf>), String> {
        let policy = reg.policy_of(me)?;
        Ok(iyakki_shared::gitworktools::default_repos_root(&self.svc.dir(), me, &policy))
    }

    /// The core's own `Ctx` for `me` over `root`: the real keys, the real programs, the account's write rule.
    fn ctx(&self, reg: &Registry<'_>, me: &str, root: &Path, name: &str, extra: Option<&Path>) -> Result<Ctx, String> {
        let policy = reg.policy_of(me)?;
        let (side, who) = (reg.side().audit, me.to_string());
        let audit: AuditFn = Arc::new(move |a: &str, d: &str| {
            if let Some(f) = &side {
                f(a, &format!("{who} via the UI program: {d}"));
            }
        });
        self.kit.user_ctx(CtxFor { user: me, policy: &policy, audit, root, name, extra_write: extra, who: Who::Person, tools: None, probe: None })
    }

    /// The core's `Ctx` for a job inside the Repositories folder (`repo` empty) or inside one repository of it.
    fn job_ctx(&self, reg: &Registry<'_>, me: &str, repo: &str, make_root: bool) -> Result<Ctx, String> {
        let (root, fb) = self.repos(reg, me)?;
        if make_root {
            // the account's write rule decides first; then the folder and its project file are made, as the Git app did in-process
            let first = self.ctx(reg, me, &root, REPOS_NAME, fb.as_deref())?;
            (first.scope)(&root)?;
            std::fs::create_dir_all(&root).map_err(|e| format!("The Repositories folder could not be made: {e}"))?;
            iyakki_shared::workspace::ProjectConfig::ensure(&root, REPOS_NAME).map(|_| ()).map_err(|e| format!("The Repositories folder could not be set up: {e}"))?;
        }
        if repo.is_empty() {
            return self.ctx(reg, me, &root, REPOS_NAME, fb.as_deref());
        }
        let dir = repo_dir(&root, repo)?;
        self.ctx(reg, me, &dir, repo, fb.as_deref())
    }

    /// A planned batch becomes an object of this connection; the first picture goes with it.
    fn hand_out(&self, reg: &Registry<'_>, me: &str, kind: &str, r: Result<Box<dyn GitBatch>, LineErrors>) -> Result<Value, String> {
        let out: Result<(u64, BatchSnapshot), LineErrors> = match r {
            Err(lines) => Err(lines),
            Ok(mut b) => {
                let snap = snapshot_of(b.as_mut());
                Self::audit(reg, "git.job.plan", &format!("{me} via the UI program: {}", plan_words(kind, &snap.items)));
                let id = reg.add(Obj::Served(Arc::new(BatchObj { owner: me.to_string(), batch: Mutex::new(b) })));
                if id == 0 {
                    Err(vec![(0, TOO_MANY.to_string())])
                } else {
                    Ok((id, snap))
                }
            }
        };
        ser(&out)
    }
}

impl Served for GitObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let me = acting(reg)?;
        match method {
            // the programs of the core: the search path is the core's, whatever the screen has
            "check_git" => ser(&self.kit.check_git(&search_path())),
            "detect_tools" => ser(&self.kit.detect_tools(&search_path())),
            "address_plan" => {
                let (words,): (AddressWords,) = de(a)?;
                check_words(&words)?;
                let (root, _) = self.repos(reg, &me)?;
                let ctx = self.job_ctx(reg, &me, "", false)?;
                ser(&self.kit.address_plan(&ctx, &root, &words)?)
            }
            "plan_clone" => {
                let (specs,): (Vec<CloneSpec>,) = de(a)?;
                if let Err(lines) = check_specs(&specs) {
                    return ser(&Err::<(u64, BatchSnapshot), LineErrors>(lines));
                }
                let ctx = match self.job_ctx(reg, &me, "", true) {
                    Ok(c) => c,
                    Err(why) => return ser(&Err::<(u64, BatchSnapshot), LineErrors>(vec![(0, why)])),
                };
                self.hand_out(reg, &me, "clone", self.kit.plan_clone(ctx, &specs))
            }
            "plan_update" => {
                let (repo, entries, op): (String, Vec<RepoEntry>, Op) = de(a)?;
                if !matches!(op, Op::Fetch | Op::Pull) {
                    return ser(&Err::<(u64, BatchSnapshot), LineErrors>(vec![(0, "only a fetch or a pull is an update".into())]));
                }
                let entries = match clean_entries(&entries) {
                    Ok(e) => e,
                    Err(lines) => return ser(&Err::<(u64, BatchSnapshot), LineErrors>(lines)),
                };
                let ctx = match self.job_ctx(reg, &me, &repo, false) {
                    Ok(c) => c,
                    Err(why) => return ser(&Err::<(u64, BatchSnapshot), LineErrors>(vec![(0, why)])),
                };
                self.hand_out(reg, &me, op.verb(), self.kit.plan_update(ctx, &entries, op))
            }
            "plan_push" => {
                let (repo, url, folder, branch): (String, String, String, String) = de(a)?;
                let bad = if url.is_empty() || url.len() > MAX_URL || !no_nul(&url) {
                    Some("the address is empty or too long".to_string())
                } else if branch.len() > MAX_BRANCH || !no_nul(&branch) {
                    Some("the branch name is too long".to_string())
                } else {
                    inner_path(&folder).err()
                };
                if let Some(why) = bad {
                    return ser(&Err::<(u64, BatchSnapshot), LineErrors>(vec![(0, why)]));
                }
                let ctx = match self.job_ctx(reg, &me, &repo, false) {
                    Ok(c) => c,
                    Err(why) => return ser(&Err::<(u64, BatchSnapshot), LineErrors>(vec![(0, why)])),
                };
                self.hand_out(reg, &me, "push", self.kit.plan_push(ctx, &url, &folder, &branch))
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

/// One running batch of the core, held for the account that planned it.
struct BatchObj {
    owner: String,
    batch: Mutex<Box<dyn GitBatch>>,
}

impl BatchObj {
    /// The calls, for the account `me`; `audit` writes a line of the core's audit log.
    fn call(&self, me: &str, method: &str, a: Value, audit: &dyn Fn(&str, &str)) -> Result<Value, String> {
        if me != self.owner {
            return Err("that job belongs to another account".into());
        }
        let mut guard = self.batch.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let b: &mut dyn GitBatch = &mut **guard;
        match method {
            "snapshot" => ser(&snapshot_of(b)),
            "tick" => {
                b.tick();
                ser(&snapshot_of(b))
            }
            "trust_host" => {
                let (host, port): (String, u16) = de(a)?;
                check_host(&host)?;
                let names: Vec<String> = b.prompts().iter().filter(|p| p.host == host && p.port == port).flat_map(|p| p.keys.iter().map(|k| k.fingerprint())).collect();
                let r = b.trust_host(&host, port);
                if r.is_ok() {
                    audit("git.host.trust", &format!("{me} via the UI program: {host}:{port} {}", names.join(",")));
                }
                ser(&(r, snapshot_of(b)))
            }
            "refuse_host" => {
                let (host, port): (String, u16) = de(a)?;
                check_host(&host)?;
                b.refuse_host(&host, port);
                audit("git.host.refuse", &format!("{me} via the UI program: {host}:{port}"));
                ser(&snapshot_of(b))
            }
            "retry" => {
                let (item,): (usize,) = de(a)?;
                let r = b.retry(item);
                ser(&(r, snapshot_of(b)))
            }
            "take_changed" => ser(&b.take_changed()),
            other => Err(format!("{BATCH} has no call {other}")),
        }
    }
}

impl Served for BatchObj {
    fn iface(&self) -> &'static str {
        BATCH
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let me = acting(reg)?;
        let side = reg.side().audit;
        self.call(&me, method, a, &|what, detail| {
            if let Some(f) = &side {
                f(what, detail);
            }
        })
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The secret store of the program's placeholder keys: it refuses everything. The program holds no key, no passphrase and no token, so nothing
/// can be read from, written to or listed in it.
struct NoSecrets;

impl SecretStore for NoSecrets {
    fn get(&self, _name: &str) -> Result<Zeroizing<String>, String> {
        Err(format!("{NOT_SERVED}: the program holds no keys; the core makes the Git jobs"))
    }
    fn set(&self, _name: &str, _value: &str) -> Result<(), String> {
        Err(format!("{NOT_SERVED}: the program holds no keys; the core makes the Git jobs"))
    }
    fn delete(&self, _name: &str) -> Result<(), String> {
        Err(format!("{NOT_SERVED}: the program holds no keys; the core makes the Git jobs"))
    }
    fn names(&self) -> Result<Vec<String>, String> {
        Ok(Vec::new())
    }
}

/// The `Ctx` the program passes around in place of the core's: WORDS only (who, which workspace name, which folder the page means). It holds no
/// secret and no working keys (the keys sit over a store that refuses everything, in a folder that does not exist), it starts no program (the tools
/// are empty and the probe refuses) and it allows no write. The core never reads it: it builds its own from the account of the connection.
pub fn placeholder_ctx(a: &CtxFor<'_>) -> Ctx {
    let why = format!("{NOT_SERVED}: this is a placeholder; the core makes the Git jobs");
    let (w1, w2) = (why.clone(), why.clone());
    Ctx {
        keys: Arc::new(GitKeys::new(Path::new("/nonexistent/iyakki-ui-has-no-keys"), Arc::new(NoSecrets), Arc::new(|_, _| {}), Arc::new(Session { pass: Default::default(), approved: Default::default() }))),
        tools: Tools { git: PathBuf::new(), ssh: Err(why), allow_local: false },
        owner: a.user.to_string(),
        workspace: a.name.to_string(),
        root: a.root.to_path_buf(),
        ws_keys: Default::default(),
        who: a.who,
        run_dir: PathBuf::new(),
        probe: Arc::new(move |_, _| Err(w1.clone())),
        scope: Arc::new(move |_| Err(w2.clone())),
    }
}

/// The repository folder a page means: the last part of the root it put in its `Ctx` (the core checks it again, as a plain name inside Repositories).
fn repo_word(ctx: &Ctx) -> String {
    ctx.root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// The Git engine as the program has it: asks the core for everything.
pub struct RemoteCoreGit {
    rpc: Rpc,
    obj: u64,
    /// The older generated kit over the core's `GitKit` object: what is not a job (`expand_instance`, `removal_risks`, `remove_repo`, `repo_status`).
    legacy: Arc<dyn GitKit>,
}

impl RemoteCoreGit {
    /// Ask the core for its Git object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc, legacy: Arc<dyn GitKit>) -> Result<Arc<RemoteCoreGit>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_git", json!([]))?;
        Ok(Arc::new(RemoteCoreGit { rpc: rpc.clone(), obj, legacy }))
    }

    /// The call that plans a batch, as a batch the page drives or as line errors.
    fn plan(&self, method: &str, args: Value) -> Result<Box<dyn GitBatch>, LineErrors> {
        let r = self.rpc.call::<Result<(u64, BatchSnapshot), LineErrors>>(IFACE, self.obj, method, args).map_err(|why| vec![(0, why)])?;
        r.map(|(obj, snap)| Box::new(RemoteGitBatch::new(self.rpc.clone(), obj, snap)) as Box<dyn GitBatch>)
    }
}

impl Drop for RemoteCoreGit {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

impl GitKit for RemoteCoreGit {
    fn check_git(&self, _search: &str) -> GitCheck {
        self.rpc.call::<GitCheck>(IFACE, self.obj, "check_git", json!([])).unwrap_or_else(|why| GitCheck::Missing { message: why })
    }
    fn detect_tools(&self, _search: &str) -> Result<Tools, String> {
        self.rpc.call::<Result<Tools, String>>(IFACE, self.obj, "detect_tools", json!([]))?
    }
    fn user_ctx(&self, a: CtxFor) -> Result<Ctx, String> {
        Ok(placeholder_ctx(&a))
    }
    fn expand_instance(&self, dir: &Path, user: &str, text: &str) -> Option<Result<iyakki_shared::gitjobs::InstanceRef, String>> {
        self.legacy.expand_instance(dir, user, text)
    }
    fn removal_risks(&self, git: &Path, dir: &Path) -> String {
        self.legacy.removal_risks(git, dir)
    }
    fn remove_repo(&self, root: &Path, folder: &str, typed: &str) -> Result<(), String> {
        self.legacy.remove_repo(root, folder, typed)
    }
    fn repo_status(&self, git: &Path, dir: &Path) -> Result<iyakki_shared::gitjobs::RepoStatus, String> {
        self.legacy.repo_status(git, dir)
    }
    fn address_plan(&self, _ctx: &Ctx, _root: &Path, ask: &AddressWords) -> Result<AddressCard, String> {
        self.rpc.call::<AddressCard>(IFACE, self.obj, "address_plan", json!([ask]))
    }
    fn plan_clone(&self, _ctx: Ctx, specs: &[CloneSpec]) -> Result<Box<dyn GitBatch>, LineErrors> {
        self.plan("plan_clone", json!([specs]))
    }
    fn plan_update(&self, ctx: Ctx, repos: &[RepoEntry], op: Op) -> Result<Box<dyn GitBatch>, LineErrors> {
        self.plan("plan_update", json!([repo_word(&ctx), repos, op]))
    }
    fn plan_push(&self, ctx: Ctx, url: &str, folder: &str, branch: &str) -> Result<Box<dyn GitBatch>, LineErrors> {
        self.plan("plan_push", json!([repo_word(&ctx), url, folder, branch]))
    }
}

impl crate::RemoteServicesHandle {
    /// The Git engine of the program, made once: the core's `CoreGit` for the jobs (a core that serves none ends every job with its reason).
    pub(crate) fn m_git_kit(&self) -> Arc<dyn GitKit> {
        self.kept
            .git
            .get_or_init(|| {
                let legacy: Arc<dyn GitKit> = match self.rpc.call::<u64>("ServicesHandle", 0, "git_kit", json!([])) {
                    Ok(id) => Arc::new(crate::RemoteGitKit::new(self.rpc.clone(), id)),
                    Err(_) => Arc::new(crate::RemoteGitKit::new(self.rpc.clone(), u64::MAX)),
                };
                match RemoteCoreGit::connect(&self.rpc, legacy) {
                    Ok(k) => k as Arc<dyn GitKit>,
                    Err(why) => {
                        eprintln!("iyakki-ui: git jobs: the core did not give one: {why}");
                        Arc::new(RefusingGitKit(why))
                    }
                }
            })
            .clone()
    }
}

/// What the program has when the core gives no Git object: every job ends with the core's reason.
pub struct RefusingGitKit(pub String);

impl GitKit for RefusingGitKit {
    fn check_git(&self, _search: &str) -> GitCheck {
        GitCheck::Missing { message: self.0.clone() }
    }
    fn detect_tools(&self, _search: &str) -> Result<Tools, String> {
        Err(self.0.clone())
    }
    fn user_ctx(&self, a: CtxFor) -> Result<Ctx, String> {
        Ok(placeholder_ctx(&a))
    }
    fn address_plan(&self, _ctx: &Ctx, _root: &Path, _ask: &AddressWords) -> Result<AddressCard, String> {
        Err(self.0.clone())
    }
    fn plan_clone(&self, _ctx: Ctx, _specs: &[CloneSpec]) -> Result<Box<dyn GitBatch>, LineErrors> {
        Err(vec![(0, self.0.clone())])
    }
    fn plan_update(&self, _ctx: Ctx, _repos: &[RepoEntry], _op: Op) -> Result<Box<dyn GitBatch>, LineErrors> {
        Err(vec![(0, self.0.clone())])
    }
    fn plan_push(&self, _ctx: Ctx, _url: &str, _folder: &str, _branch: &str) -> Result<Box<dyn GitBatch>, LineErrors> {
        Err(vec![(0, self.0.clone())])
    }
}

/// A batch of the core as the page drives it: the picture of the last answer is what the reads give, and every call that changes something takes
/// the new picture from the answer (one call for each tick). When the core cannot be asked any more nothing keeps running: every unfinished item
/// says why and the batch is done.
pub struct RemoteGitBatch {
    rpc: Rpc,
    obj: u64,
    snap: Mutex<BatchSnapshot>,
    changed: Mutex<bool>,
}

impl RemoteGitBatch {
    pub(crate) fn new(rpc: Rpc, obj: u64, first: BatchSnapshot) -> RemoteGitBatch {
        let changed = Mutex::new(first.changed);
        RemoteGitBatch { rpc, obj, snap: Mutex::new(first), changed }
    }

    fn picture(&self) -> BatchSnapshot {
        self.snap.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    fn take(&self, s: BatchSnapshot) {
        if s.changed {
            *self.changed.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = true;
        }
        *self.snap.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = s;
    }

    fn lose(&self, why: &str) {
        let last = self.picture();
        *self.snap.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = BatchSnapshot::lost(why, last);
    }

    /// One call that answers the new picture.
    fn ask(&self, method: &str, args: Value) {
        match self.rpc.call::<BatchSnapshot>(BATCH, self.obj, method, args) {
            Ok(s) => self.take(s),
            Err(why) => self.lose(&why),
        }
    }
}

impl Drop for RemoteGitBatch {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

impl GitBatch for RemoteGitBatch {
    fn items(&self) -> Vec<Item> {
        self.picture().items
    }
    fn phase(&self) -> Phase {
        self.picture().phase
    }
    fn prompts(&self) -> Vec<HostPrompt> {
        self.picture().prompts
    }
    fn done(&self) -> usize {
        self.picture().done
    }
    fn failed(&self) -> usize {
        self.picture().failed
    }
    fn pending(&self) -> bool {
        self.picture().pending
    }
    fn running_count(&self) -> usize {
        self.picture().running_count
    }
    fn tick(&mut self) {
        if self.picture().pending {
            self.ask("tick", json!([]));
        }
    }
    fn trust_host(&mut self, host: &str, port: u16) -> Result<(), String> {
        match self.rpc.call::<(Result<(), String>, BatchSnapshot)>(BATCH, self.obj, "trust_host", json!([host, port])) {
            Ok((r, s)) => {
                self.take(s);
                r
            }
            Err(why) => {
                self.lose(&why);
                Err(why)
            }
        }
    }
    fn refuse_host(&mut self, host: &str, port: u16) {
        self.ask("refuse_host", json!([host, port]));
    }
    fn retry(&mut self, item: usize) -> bool {
        match self.rpc.call::<(bool, BatchSnapshot)>(BATCH, self.obj, "retry", json!([item])) {
            Ok((r, s)) => {
                self.take(s);
                r
            }
            Err(why) => {
                self.lose(&why);
                false
            }
        }
    }
    fn take_changed(&mut self) -> bool {
        std::mem::take(&mut *self.changed.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }
    /// The key service's folder belongs to the core: the program never has it.
    fn agent_dir(&self) -> Option<PathBuf> {
        None
    }
    /// A test hook of the in-process batch: nothing in the program changes the state of a batch of the core.
    fn set_state(&mut self, _item: usize, _state: ItemState) {}
}

#[cfg(test)]
#[path = "served_gitjobs_tests.rs"]
mod tests;
