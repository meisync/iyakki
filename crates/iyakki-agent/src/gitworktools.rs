//! The lead assistant's tools for getting a repository to work on (see `docs/GIT-TILE.md`, `docs/AI-IDE.md`): `git_clone_repo` copies
//! a repository (optionally with its submodules) into the person's Repositories folder, `ide_workspace_add` registers a folder as an AI
//! IDE workspace, and `git_clones_list` and `ide_workspace_list` read. Together with `read_file`, `cluster_status` and `cluster_start`
//! a request such as "make a workspace from this repository, clone its submodules, read the deployment documents and start k3s" is
//! done from the chat, each risky step on a card.
//!
//! * `git_clone_repo` and `ide_workspace_add` are on the hard-ask list (`agent::hard_ask`): they ask every time, in Auto mode too, and
//!   "Allow for this session" does not remember them. The card says what, from which host, into which folder, with or without
//!   submodules, and how the clone signs in.
//! * Repository tools (F-SDK-1520, the SDK Git app's chat side): `git_status`, `git_log` and `git_diff` read a clone by its name (free);
//!   `git_stage`, `git_unstage` and `git_commit` change it (hard-ask, same as the clone: the card lists the files and the message). They run the
//!   git program through the Git tile's own `LocalRepo` (no hook of the clone runs, nothing is pushed, no network, no token passes) and write an audit
//!   line each. The rules and the words are `gitwrite.rs`, the same as the SDK app's card.
//! * `git_push_work` checks work in: the branch checked out in a clone goes to the clone's `origin`, and nowhere else. The model names only the clone and
//!   (optionally) the branch; the remote, the refspec and every flag are fixed in code ([`crate::gitjobs`]: `push --set-upstream --progress origin
//!   <branch>`, never a force, never tags, no hook of the clone). The branch must be `split/…`, `task/…`, `feat/…`, `fix/…` or `work/…` ([`push_branch_check`]);
//!   `main`, `master`, `release/*`, `HEAD`, tags and deletions are refused in words. The card names the host, the branch, how many commits go out and
//!   the key by name; it asks every time. A host key the person has not trusted (or one that changed) is refused: only the person trusts a host.
//! * One implementation: the clone is the Git tile's own job ([`crate::gitjobs::Batch`]), set up by [`crate::gitjobs::user_ctx`].
//! * No secret passes through the chat. A private repository is cloned with the person's saved Git connection for that host (the card
//!   names it); text that looks like a credential is refused without being echoed. `https://` addresses are cloned with the saved connection's token; an `ssh://` address only with a key the person bound to that host in
//!   the vault (Settings → Developer → Git and SSH keys): the clone card names the key and approving it lets the assistant use that key for
//!   the session, the key itself never passes through the chat, and a host key the person has not trusted (or one that changed) is refused
//!   here, never decided from here. A clone with submodules only follows `https` submodules ([`crate::gitjobs::submodule_protocols`]).
//! * A folder is registered only inside the person's own roots ([`crate::scope::FileRoots`] or their Repositories folder) and only
//!   where their account may write.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_sec::policy::{App, Policy};
use serde_json::{json, Value};

use crate::agent::{Risk, ToolDef, Tools};
use crate::chat::ToolSpec;
use crate::gitbrowse::{self as gb, RepoReader};
use crate::gitjobs::{Batch, CloneSpec, Ctx, ItemState};
use crate::gitwrite::{self, WriteOp};
use crate::gitkeys::AuditFn;
use crate::gitsite;
use crate::wsexec::Runner;
pub use iyakki_shared::gitworktools::{PROMPT_RULE};


pub const WRITE_TOOLS: [&str; 9] = ["git_clone_repo", "ide_workspace_add", "git_stage", "git_unstage", "git_commit", "git_push_work", "ws_clone_add", "ws_clone_remove", "ws_clone_update"];
pub const READ_TOOLS: [&str; 8] = ["git_clones_list", "ide_workspace_list", "git_status", "git_log", "git_diff", "ws_clones_list", "ws_clone_status", "ws_clone_for_path"];

pub fn is_gitwork_tool(n: &str) -> bool {
    WRITE_TOOLS.contains(&n) || READ_TOOLS.contains(&n)
}

pub use iyakki_shared::gitworktools::{default_repos_root, offered};

/// Everything the tools need from the system. The shell builds it with [`GitWorkEnv::for_services`]; tests give fakes.
pub struct GitWorkEnv {
    pub user: String,
    pub policy: Policy,
    pub audit: AuditFn,
    /// The services folder (the workspace list lives there).
    pub dir: PathBuf,
    /// The person's home folder (a root for workspaces).
    pub home: PathBuf,
    pub repos_root: PathBuf,
    /// Passed to [`Ctx`]'s write check besides the account's scope.
    pub extra_write: Option<PathBuf>,
    /// The jobs' context for a folder and its name.
    pub make_ctx: Arc<dyn Fn(&Path, &str) -> Result<Ctx, String> + Send + Sync>,
    /// One step of a running batch (`batch.tick(&jobs)`).
    pub tick: Arc<dyn Fn(&mut Batch) + Send + Sync>,
    pub runner: Arc<dyn Runner>,
    /// How long a clone call waits for the end before it says the clone goes on.
    pub wait: Duration,
}

impl GitWorkEnv {
    pub fn for_services(svc: &Arc<crate::services::Services>, user: &str, policy: &Policy, audit: AuditFn) -> GitWorkEnv {
        let (repos_root, extra_write) = default_repos_root(svc.dir(), user, policy);
        let (s1, s2, p1, u1, a1, e1) = (svc.clone(), svc.clone(), policy.clone(), user.to_string(), audit.clone(), extra_write.clone());
        GitWorkEnv {
            user: user.to_string(),
            policy: policy.clone(),
            audit,
            dir: svc.dir().to_path_buf(),
            home: crate::scope::home_root(user, svc.dir()),
            repos_root,
            extra_write,
            make_ctx: Arc::new(move |root, name| {
                crate::gitjobs::user_ctx(&s1, crate::gitjobs::CtxFor { user: &u1, policy: &p1, audit: a1.clone(), root, name, extra_write: e1.as_deref(), who: crate::gitkeys::Who::Assistant, tools: None, probe: None })
            }),
            tick: Arc::new(move |b| b.tick(&s2.jobs)),
            runner: Arc::new(crate::wsexec::System),
            wait: Duration::from_secs(25),
        }
    }
}

// ------------------------------------------------------------------ clones in progress

#[derive(Clone, Debug, PartialEq, Eq)]
enum RunState {
    Running(String),
    Done(String),
    Failed(String),
}

#[derive(Clone)]
struct CloneRun {
    user: String,
    /// The Repositories folder it goes into.
    root: PathBuf,
    label: String,
    state: Arc<Mutex<RunState>>,
}

/// The clones this program started, newest last (the list tool shows them; a clone outlives the chat run that started it).
fn runs() -> &'static Mutex<Vec<CloneRun>> {
    static R: std::sync::OnceLock<Mutex<Vec<CloneRun>>> = std::sync::OnceLock::new();
    R.get_or_init(|| Mutex::new(Vec::new()))
}

/// What a request for a clone comes to, after every check and before anything is started.
struct Plan {
    url: gitsite::RepoUrl,
    spec: CloneSpec,
    folder: String,
    root: PathBuf,
    signs_in: String,
    /// The vault key an ssh address signs in with (the person's approval of the clone card lets the assistant use it for this session).
    ssh_key: Option<String>,
}

impl Plan {
    fn dir(&self) -> PathBuf {
        self.root.join(&self.folder)
    }
}

/// What a push comes to, after every check and before anything is sent.
struct PushPlan {
    repo: String,
    dir: PathBuf,
    url: gitsite::RepoUrl,
    branch: String,
    count: u32,
    /// The vault key an ssh origin signs in with (named on the card, never shown).
    ssh_key: Option<String>,
    signs_in: String,
}

impl PushPlan {
    fn host(&self) -> String {
        if self.url.host.is_empty() { "a local path".to_string() } else { self.url.host.clone() }
    }

    /// The first line of the card (the one-line description of the call).
    fn headline(&self) -> String {
        format!("Push {} of the clone “{}” to {}, {} commit{}.", self.branch, self.repo, self.host(), self.count, if self.count == 1 { "" } else { "s" })
    }
}

const PUSH_WORDS: &str = "the branch must be named split/…, task/…, feat/…, fix/… or work/… (letters, digits, `.`, `_`, `-` and `/`, 1 to 80 characters after the prefix; no `..`, and no leading, trailing or doubled `/`)";

/// Whether the assistant may push a branch of this name: a work branch only. `main`, `master`, `release/*`, `HEAD`, tags and anything that deletes or
/// forces are refused in words. This is the only gate on what the model names; the remote and the flags are fixed in code.
pub fn push_branch_check(b: &str) -> Result<(), String> {
    if b.is_empty() {
        return Err("give the branch to push (or leave `branch` out to push the checked out one)".into());
    }
    if b.starts_with(':') {
        return Err("a leading `:` would delete a branch on the host: the assistant never deletes anything there".into());
    }
    if b.starts_with('+') {
        return Err("a leading `+` would force the push: a push by the assistant is never a force".into());
    }
    if b.starts_with("refs/tags/") || b.starts_with("tags/") {
        return Err("tags are never pushed by the assistant".into());
    }
    if b.starts_with("refs/") {
        return Err("give the branch's own name, not a ref (refs/…)".into());
    }
    if matches!(b, "main" | "master" | "HEAD") || b.starts_with("release/") {
        return Err(format!("main, master, release/* and HEAD belong to the person: the assistant pushes a work branch instead; {PUSH_WORDS}"));
    }
    let rest = ["split", "task", "feat", "fix", "work"].iter().find_map(|p| b.strip_prefix(p).and_then(|r| r.strip_prefix('/')));
    let ok = rest.is_some_and(|r| {
        (1..=80).contains(&r.len())
            && r.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/'))
            && !r.starts_with(['/', '-'])
            && !r.ends_with('/')
            && !r.contains("//")
            && !r.contains("..")
            && !r.split('/').any(|seg| seg.starts_with('.') || seg.ends_with(".lock"))
    }) && gitsite::valid_branch(b);
    if ok { Ok(()) } else { Err(format!("`{b}` is not a branch the assistant may push: {PUSH_WORDS}")) }
}

pub struct GitWorkTools {
    inner: Arc<dyn Tools>,
    env: Arc<GitWorkEnv>,
    /// KI-48203: the folder of the workspace this run added last; relative paths of the file tools go into it.
    added: std::sync::Mutex<Option<PathBuf>>,
}

impl GitWorkTools {
    pub fn new(inner: Arc<dyn Tools>, env: GitWorkEnv) -> GitWorkTools {
        GitWorkTools { inner, env: Arc::new(env), added: Default::default() }
    }

    /// The same tools over an environment that is shared (a chat builds one per message; tests wrap different inner tools).
    pub fn with_env(inner: Arc<dyn Tools>, env: Arc<GitWorkEnv>) -> GitWorkTools {
        GitWorkTools { inner, env, added: Default::default() }
    }

    /// The arguments of a file tool aimed at the workspace added in this run: a relative path (no `..`, not `~`) is made a path inside it.
    /// Everything else is passed as it came, and the scope checks of the inner tools decide as before.
    fn aim<'a>(&self, name: &str, args: &'a Value) -> std::borrow::Cow<'a, Value> {
        use std::borrow::Cow;
        if !matches!(name, "write_file" | "edit_file" | "delete_file") {
            return Cow::Borrowed(args);
        }
        let Some(root) = self.added.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return Cow::Borrowed(args) };
        let Some(path) = args.get("path").and_then(Value::as_str) else { return Cow::Borrowed(args) };
        if path.is_empty() || path.starts_with('/') || path.starts_with('~') || path.split('/').any(|c| c == "..") {
            return Cow::Borrowed(args);
        }
        let mut v = args.clone();
        v["path"] = Value::String(root.join(path.trim_start_matches("./")).display().to_string());
        Cow::Owned(v)
    }

    fn may(&self, app: App, what: &str) -> Result<(), String> {
        if self.env.policy.allows_app(app) { Ok(()) } else { Err(format!("this account may not {what}")) }
    }

    /// Every check of a clone request; nothing is created and no network is used.
    fn plan(&self, args: &Value) -> Result<Plan, String> {
        reject_secrets(args)?;
        self.may(App::Git, "use Git")?;
        let e = &self.env;
        let ctx = (e.make_ctx)(&e.repos_root, "Repositories")?;
        let raw = text(args, "url");
        if raw.contains('?') || raw.contains('#') {
            return Err("a repository address has no `?` or `#` part (a secret could hide in it): give the plain https:// address".into());
        }
        let url = gitsite::parse(&raw, gitsite::ParseOptions { allow_local: ctx.tools.allow_local })?;
        match url.scheme {
            gitsite::Scheme::Https | gitsite::Scheme::Local | gitsite::Scheme::Ssh => {}
            gitsite::Scheme::Http => return Err("http:// is not encrypted; use the https:// address".into()),
        }
        if !url.host.is_empty() && !e.policy.allows_host(&url.host) {
            return Err(format!("this account may not reach {}", url.host));
        }
        if !e.policy.allows_write(&e.user, &e.repos_root.to_string_lossy()) && e.extra_write.is_none() {
            return Err(format!("this account may not write in the Repositories folder ({})", e.repos_root.display()));
        }
        let depth = match args.get("depth") {
            None | Some(Value::Null) => 0,
            Some(v) => v.as_u64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())).filter(|d| (1..=1_000_000).contains(d)).ok_or("depth is a number of commits, 1 or more")? as u32,
        };
        let spec = CloneSpec { url: url.url.clone(), branch: text(args, "branch"), depth, folder: String::new(), submodules: args.get("submodules").and_then(Value::as_bool).unwrap_or(false) };
        let conns = ctx.keys.conns();
        let conn = conns.for_host(&url.host);
        let named = text(args, "connection");
        if !named.is_empty() {
            let all = conns.list();
            let Some(c) = all.iter().find(|c| c.name.eq_ignore_ascii_case(&named) || c.id == named) else {
                let names: Vec<String> = all.iter().map(|c| c.name.clone()).collect();
                return Err(format!("there is no Git connection called {named}{}", if names.is_empty() { " (add one in the Git tile)".into() } else { format!("; the person's are: {}", names.join(", ")) }));
            };
            if !c.host().eq_ignore_ascii_case(&url.host) {
                return Err(format!("the connection {} is for {}, not {}; a connection is only used for its own host", c.name, c.host(), url.host));
            }
        }
        let batch = Batch::plan_clone(ctx.clone(), std::slice::from_ref(&spec)).map_err(|errs| errs.into_iter().map(|x| x.1).collect::<Vec<_>>().join("; "))?;
        let folder = batch.items.first().map(|i| i.folder.clone()).unwrap_or_default();
        // an ssh address: only with a key the person bound to this host in the vault (Settings → Developer → Git and SSH keys), and only
        // for a host whose key the person already trusted (the clone refuses an unknown or changed host key: it is never decided from here)
        let ssh_key = if url.is_ssh() {
            match ctx.keys.resolve(&url, &Default::default()) {
                crate::gitkeys::Auth::Key { id, .. } => Some(id),
                _ => return Err(format!("no SSH key is bound to {}: the person chooses one in Settings → Developer → Git and SSH keys (Host to key), or give the https:// address", url.host)),
            }
        } else {
            None
        };
        let signs_in = match (&ssh_key, conn) {
            (Some(id), _) => format!("your SSH key “{id}” from your vault, for {} (approving this lets the assistant use that key for this session; the host key must already be trusted, an unknown or changed one is refused; the key itself is never shown)", url.host),
            (None, Some(c)) if c.has_token() => format!("your saved connection “{}” ({})", c.name, c.auth_label()),
            (None, Some(c)) => format!("your saved connection “{}” has no token, so only public repositories can be cloned", c.name),
            (None, None) => "nothing (no saved Git connection for this host: public repositories only)".into(),
        };
        Ok(Plan { url, spec, folder, root: ctx.root.clone(), signs_in, ssh_key })
    }

    fn clone_card(&self, p: &Plan) -> String {
        let s = &p.spec;
        format!(
            "Clone {} from {} into your Repositories folder, {} submodules.\n• Address: {}\n• From host: {}\n• Into: {} on this computer\n• Branch: {}; history: {}\n• Submodules: {}\n• Signs in with: {}\n• The files come to this computer; nothing on the host changes.",
            p.url.short(),
            if p.url.host.is_empty() { "a local path".to_string() } else { p.url.host.clone() },
            if s.submodules { "with" } else { "without" },
            gitsite::redact_url(&p.url.url),
            if p.url.host.is_empty() { "this computer".to_string() } else { p.url.host.clone() },
            p.dir().display(),
            if s.branch.is_empty() { "the default branch".to_string() } else { s.branch.clone() },
            if s.depth > 0 { format!("only the last {} commit(s)", s.depth) } else { "all".to_string() },
            if s.submodules { "ALSO cloned: the repositories it links to (listed in .gitmodules), over https only; file:// and program addresses are refused; they may be large" } else { "not cloned (their folders stay empty)" },
            p.signs_in,
        )
    }

    // ---- the workspace

    /// The folder, its name and the registry, after every check of an add.
    fn wanted_workspace(&self, args: &Value) -> Result<(PathBuf, String), String> {
        reject_secrets(args)?;
        self.may(App::Ide, "use the AI IDE")?;
        let e = &self.env;
        let raw = text(args, "path");
        if raw.is_empty() {
            return Err("give the folder: its full path, or the name of a folder in the Repositories folder (git_clones_list shows them)".into());
        }
        let given = if let Some(rest) = raw.strip_prefix("~/") { e.home.join(rest) } else { PathBuf::from(&raw) };
        let given = if given.is_absolute() { given } else { e.repos_root.join(given) };
        let real = std::fs::canonicalize(&given).map_err(|_| format!("there is no folder {}", given.display()))?;
        if !real.is_dir() {
            return Err(format!("{} is not a folder", real.display()));
        }
        let repos_real = std::fs::canonicalize(&e.repos_root).unwrap_or_else(|_| e.repos_root.clone());
        let roots = crate::scope::file_roots_with_home(&e.policy, &e.user, &e.dir, e.home.clone());
        let inside = (roots.contains(&real) || real.starts_with(&repos_real)) && real != roots.home && real != repos_real;
        let fb = e.extra_write.as_ref().is_some_and(|f| real.starts_with(std::fs::canonicalize(f).unwrap_or_else(|_| f.clone())));
        if !inside || !(roots.write_ok(&e.policy, &e.user, &real) || fb) {
            return Err(format!("{} is outside the folders this account may use for a workspace (its home and Repositories folders)", real.display()));
        }
        let name = {
            let n = text(args, "name");
            if n.is_empty() { real.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default() } else { n }
        };
        // KI-48313: a folder that is already the workspace is still the folder this run writes relative paths into
        crate::workspace::Registry::load(&e.dir, &e.user).check_add(&name, &real).map_err(|m| {
            if m.contains("is already the workspace") {
                *self.added.lock().unwrap_or_else(|x| x.into_inner()) = Some(real.clone());
                format!("{m} (nothing to add). From now on write_file, edit_file and delete_file with a relative path work inside this workspace folder; give a full path to write somewhere else")
            } else {
                m
            }
        })?;
        Ok((real, name))
    }

    fn workspace_card(&self, real: &Path, name: &str) -> String {
        format!("Add the folder {} as the AI IDE workspace “{name}”.\n• Folder: {}\n• The AI IDE then lists it with its own chat and board; nothing in the folder changes.\n• It is added once; remove it from the AI IDE's list later if you do not want it.", real.display(), real.display())
    }

    // ---- running a clone

    fn start_clone(&self, args: &Value) -> Result<String, String> {
        let plan = self.plan(args)?;
        let e = &self.env;
        std::fs::create_dir_all(&e.repos_root).map_err(|er| format!("the Repositories folder {} could not be made: {er}", e.repos_root.display()))?;
        crate::workspace::ProjectConfig::ensure(&e.repos_root, "Repositories")?;
        let ctx = (e.make_ctx)(&e.repos_root, "Repositories")?;
        // the person approved this card, which named the key: that is the approval to use it (asked once per key per session)
        if let Some(id) = &plan.ssh_key {
            ctx.keys.session.approve(id);
            ctx.keys.audit("assistant.key.approved", &format!("{id} for {}", plan.url.host));
        }
        let batch = Batch::plan_clone(ctx, std::slice::from_ref(&plan.spec)).map_err(|errs| errs.into_iter().map(|x| x.1).collect::<Vec<_>>().join("; "))?;
        let label = format!("{}{}", plan.url.short(), if plan.spec.submodules { " with submodules" } else { "" });
        (e.audit)("assistant.git.clone", &format!("{} from {} into Repositories/{}{}", plan.url.short(), if plan.url.host.is_empty() { "a local path" } else { &plan.url.host }, plan.folder, if plan.spec.submodules { " with submodules" } else { "" }));
        let state = Arc::new(Mutex::new(RunState::Running("starting".into())));
        runs().lock().unwrap_or_else(|p| p.into_inner()).push(CloneRun { user: e.user.clone(), root: e.repos_root.clone(), label: label.clone(), state: state.clone() });
        let (tick, dir, submodules, watch) = (e.tick.clone(), plan.dir(), plan.spec.submodules, state.clone());
        // a clone outlives the chat run that started it: it is waiting work until it ends (F-AI-16)
        let guard = crate::pendingplus::WorkGuard::start(&crate::pending::Ledger::open(&e.dir.join("pending"), &e.user), crate::pending::Source::Git, &format!("clone:{}", plan.folder), &format!("clone of {label}"), "");
        std::thread::spawn(move || {
            let mut b = batch;
            loop {
                tick(&mut b);
                if let Some(it) = b.items.first() {
                    *state.lock().unwrap_or_else(|p| p.into_inner()) = RunState::Running(format!("{}{}", it.last, it.progress.map(|p| format!(" ({p:.0}%)")).unwrap_or_default()));
                }
                // a host key to decide about is the person's to trust, in the Git tile: never from here
                for pr in b.prompts.clone() {
                    b.refuse_host(&pr.host, pr.port);
                }
                if !b.pending() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(150));
            }
            let end = match b.items.first().map(|i| i.state.clone()) {
                Some(ItemState::Done) => RunState::Done(done_text(&dir, submodules)),
                Some(ItemState::Failed(m)) => RunState::Failed(m),
                _ => RunState::Failed("the clone did not run".into()),
            };
            match &end {
                RunState::Done(m) => guard.finish(true, m),
                RunState::Failed(m) => guard.finish(false, m),
                RunState::Running(_) => guard.finish(false, "the clone did not finish"),
            }
            *state.lock().unwrap_or_else(|p| p.into_inner()) = end;
        });
        let t = Instant::now();
        loop {
            let s = Some(watch.lock().unwrap_or_else(|p| p.into_inner()).clone());
            match s {
                Some(RunState::Done(m)) => return Ok(format!("Cloned {label} into {}. {m} Register it with ide_workspace_add (path: {}).", plan.dir().display(), plan.folder)),
                Some(RunState::Failed(m)) => return Err(format!("The clone of {label} failed: {m}")),
                _ => {}
            }
            if t.elapsed() >= e.wait {
                return Ok(format!("The clone of {label} into {} is still going on in the background. git_clones_list shows how far it is.", plan.dir().display()));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn list_clones(&self) -> Result<String, String> {
        let e = &self.env;
        let mut out: Vec<String> = vec![];
        let reg = crate::workspace::Registry::load(&e.dir, &e.user);
        for c in crate::gitbrowse::find_clones(&e.runner, &e.repos_root, &[]) {
            let real = std::fs::canonicalize(&c.dir).unwrap_or_else(|_| c.dir.clone());
            let ws = reg.items.iter().find(|w| Path::new(&w.root) == real).map(|w| format!("AI IDE workspace “{}”", w.name)).unwrap_or_else(|| "not an AI IDE workspace yet".into());
            let subs = std::fs::read_to_string(c.dir.join(".gitmodules")).map(|t| gitsite::submodule_urls(&t).len()).unwrap_or(0);
            out.push(format!("{} · {} · origin {} · branch {} · {} submodule(s) · {ws}", c.name, c.dir.display(), c.remote.as_deref().unwrap_or("none"), if c.branch.is_empty() { "none" } else { &c.branch }, subs));
        }
        let mine: Vec<String> = runs().lock().unwrap_or_else(|p| p.into_inner()).iter().filter(|r| r.user == e.user && r.root == e.repos_root).map(|r| match r.state.lock().unwrap_or_else(|p| p.into_inner()).clone() {
            RunState::Running(m) => format!("{}: cloning now ({m})", r.label),
            RunState::Done(_) => format!("{}: finished", r.label),
            RunState::Failed(m) => format!("{}: failed ({m})", r.label),
        }).collect();
        if out.is_empty() && mine.is_empty() {
            return Ok(format!("No clones in {} yet.", e.repos_root.display()));
        }
        if !mine.is_empty() {
            out.push(format!("Started from the chat: {}", mine.join("; ")));
        }
        Ok(out.join("\n"))
    }

    fn list_workspaces(&self) -> Result<String, String> {
        let reg = crate::workspace::Registry::load(&self.env.dir, &self.env.user);
        if reg.items.is_empty() {
            return Ok("No AI IDE workspaces yet.".into());
        }
        Ok(reg.ordered().iter().map(|w| format!("{} · {}{}", w.name, w.root, if w.pinned { " · pinned" } else { "" })).collect::<Vec<_>>().join("\n"))
    }

    // ---- the repository tools (F-SDK-1520)

    /// The clone the call names (`repo`: its name in the Repositories folder, as `git_clones_list` shows it) and a reader over it.
    fn clone_of(&self, args: &Value) -> Result<(gb::LocalClone, gb::LocalRepo), String> {
        self.may(App::Git, "use Git")?;
        let name = text(args, "repo");
        if name.is_empty() {
            return Err("give `repo`: the name of a clone (git_clones_list shows them)".into());
        }
        let e = &self.env;
        let found = gb::find_clones(&e.runner, &e.repos_root, &[]);
        let Some(c) = found.iter().find(|c| c.name.eq_ignore_ascii_case(&name)).cloned() else {
            let names: Vec<String> = found.iter().map(|c| c.name.clone()).collect();
            return Err(format!("there is no clone called {name}{}", if names.is_empty() { " (the Repositories folder has none yet)".to_string() } else { format!("; the clones are: {}", names.join(", ")) }));
        };
        let repo = gb::LocalRepo::new(e.runner.clone(), &c.dir, &std::env::temp_dir());
        Ok((c, repo))
    }

    fn read_tool(&self, name: &str, args: &Value) -> Result<String, String> {
        reject_secrets(args)?;
        let (c, repo) = self.clone_of(args)?;
        match name {
            "git_status" => repo.working().map(|w| gitwrite::status_text(&c.name, &w)).map_err(|e| e.text()),
            "git_log" => {
                let n = args.get("count").and_then(Value::as_u64).unwrap_or(10).clamp(1, gitwrite::LOG_MAX as u64) as usize;
                repo.commits_page("HEAD", 0, n).map(|(v, more)| gitwrite::log_text(&c.name, &v, more)).map_err(|e| e.text())
            }
            _ => {
                let (commit, path) = (text(args, "commit"), text(args, "path"));
                if !commit.is_empty() {
                    if !gb::safe_ref(&commit) {
                        return Err("that is not a commit name".into());
                    }
                    repo.diff(&commit).map(|d| gitwrite::diff_text(&format!("{} {}", c.name, commit), &d)).map_err(|e| e.text())
                } else if !path.is_empty() {
                    repo.diff_head(&path).map(|d| gitwrite::diff_text(&format!("{} {}", c.name, path), &d)).map_err(|e| e.text())
                } else {
                    Err("give `path` (a changed file) or `commit` (a commit's id from git_log)".into())
                }
            }
        }
    }

    /// The write tools may only change a clone the account may write in.
    fn write_scope(&self) -> Result<(), String> {
        let e = &self.env;
        if !e.policy.allows_write(&e.user, &e.repos_root.to_string_lossy()) && e.extra_write.is_none() {
            return Err(format!("this account may not write in the Repositories folder ({})", e.repos_root.display()));
        }
        Ok(())
    }

    /// Every check of a stage, an unstage or a commit against where the clone stands now; nothing is changed.
    fn prepared(&self, name: &str, args: &Value) -> Result<(gb::LocalClone, gb::LocalRepo, WriteOp, String, Vec<String>), String> {
        // a commit message may be several lines: only the rest of the arguments are held to the plain-setting rule
        let mut rest = args.clone();
        let message = text(args, "message");
        if let Some(o) = rest.as_object_mut() {
            o.remove("message");
        }
        reject_secrets(&rest)?;
        if crate::credguard::detect(&message).is_some() {
            return Err("the message looks like a token, a password or a key: never put secrets in a commit".into());
        }
        self.may(App::Git, "use Git")?;
        self.write_scope()?;
        let (c, repo) = self.clone_of(args)?;
        let w = repo.working().map_err(|e| e.text())?;
        let paths = || -> Result<Vec<String>, String> {
            let v: Vec<String> = args.get("paths").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.trim().to_string())).collect()).unwrap_or_default();
            if v.iter().any(|p| !gb::safe_path(p) || p.is_empty()) {
                return Err("a path is not one that can be given to git".into());
            }
            Ok(v)
        };
        let op = match name {
            "git_stage" if args.get("all").and_then(Value::as_bool) == Some(true) => WriteOp::StageAll,
            "git_stage" => WriteOp::Stage(paths()?),
            "git_unstage" => WriteOp::Unstage(paths()?),
            "git_commit" => WriteOp::Commit(message),
            _ => return Err("not a git tool".into()),
        };
        let (title, body) = gitwrite::write_plan(&w, &op)?;
        Ok((c, repo, op, title, body))
    }

    fn write_card(&self, name: &str, args: &Value) -> Result<String, String> {
        let (c, _, _, title, body) = self.prepared(name, args)?;
        Ok(format!("{title} in the clone “{}”.\n{}", c.name, body.iter().map(|l| format!("• {l}")).collect::<Vec<_>>().join("\n")))
    }

    fn write_run(&self, name: &str, args: &Value) -> Result<String, String> {
        let (c, repo, op, _, _) = self.prepared(name, args)?;
        let n = match &op {
            WriteOp::Stage(p) | WriteOp::Unstage(p) => p.len(),
            WriteOp::StageAll => repo.working().map(|w| w.changes.iter().filter(|x| x.unstaged).count()).unwrap_or(0),
            WriteOp::Commit(_) => repo.working().map(|w| w.changes.iter().filter(|x| x.staged).count()).unwrap_or(0),
        };
        let files = format!("{n} file{}", if n == 1 { "" } else { "s" });
        let done = match &op {
            WriteOp::Stage(p) => repo.stage(p).map(|_| format!("Staged {files} in {}.", c.name)),
            WriteOp::StageAll => {
                let all: Vec<String> = repo.working().map(|w| w.changes.iter().filter(|x| x.unstaged).map(|x| x.path.clone()).collect()).unwrap_or_default();
                repo.stage(&all).map(|_| format!("Staged {files} in {}.", c.name))
            }
            WriteOp::Unstage(p) => repo.unstage(p).map(|_| format!("Unstaged {files} in {}.", c.name)),
            WriteOp::Commit(m) => repo.commit(m).map(|sha| format!("Committed {} in {} ({files}). It is not pushed: that is a separate step in the Git screen.", if sha.is_empty() { "the files".to_string() } else { sha }, c.name)),
        };
        match done {
            Ok(t) => {
                let verb = match &op {
                    WriteOp::Stage(_) | WriteOp::StageAll => "stage",
                    WriteOp::Unstage(_) => "unstage",
                    WriteOp::Commit(_) => "commit",
                };
                (self.env.audit)(&format!("assistant.git.{verb}"), &format!("local {} {files}", c.name));
                Ok(t)
            }
            Err(e) => Err(e.text()),
        }
    }

    // ---- the push

    /// One run of git in a clone for a question about its settings or history (no network; the same fixed environment as the reads).
    fn git_out(&self, dir: &Path, args: &[&str]) -> crate::wsexec::Out {
        let mut argv: Vec<String> = vec!["git".into(), "--no-pager".into(), "-C".into(), dir.display().to_string()];
        argv.extend(args.iter().map(|s| s.to_string()));
        let env = vec![("GIT_TERMINAL_PROMPT".to_string(), "0".to_string()), ("LC_ALL".to_string(), "C".to_string()), ("GIT_OPTIONAL_LOCKS".to_string(), "0".to_string())];
        self.env.runner.run(dir, &argv, &env, Duration::from_secs(20), 64 * 1024, None)
    }

    /// Every check of a push against where the clone stands now; nothing is sent and nothing is changed.
    fn push_plan(&self, args: &Value) -> Result<PushPlan, String> {
        if args.as_object().is_some_and(|o| o.keys().any(|k| k != "repo" && k != "branch")) {
            return Err("git_push_work takes only `repo` and `branch`: the remote is always origin, and a push is never a force, never with tags and never a deletion".into());
        }
        reject_secrets(args)?;
        self.may(App::Git, "use Git")?;
        self.write_scope()?;
        let asked = text(args, "branch");
        if args.get("branch").is_some_and(|b| !b.is_null()) {
            push_branch_check(&asked)?;
        }
        let (c, repo) = self.clone_of(args)?;
        let Some(current) = repo.branch() else {
            return Err(format!("no branch is checked out in {} (a detached head): check out a work branch first, then push", c.name));
        };
        push_branch_check(&current).map_err(|e| format!("the branch checked out in {} is {current}: {e}", c.name))?;
        if !asked.is_empty() && asked != current {
            return Err(format!("{asked} is not the branch checked out in {} (that is {current}): only the checked out branch is pushed", c.name));
        }
        let Some(origin) = repo.origin() else {
            return Err(format!("the clone {} has no origin to push to (the person adds one in the Git tile)", c.name));
        };
        // an address the push would use that is not the one origin shows
        if !self.git_out(&c.dir, &["config", "--get-all", "remote.origin.pushurl"]).stdout.trim().is_empty() || !self.git_out(&c.dir, &["config", "--get-regexp", r"^url\..*\.pushinsteadof$"]).stdout.trim().is_empty() {
            return Err(format!("the clone {} sends pushes somewhere else than its origin shows (remote.origin.pushurl or url.….pushInsteadOf is set): the person removes that in the clone first", c.name));
        }
        let e = &self.env;
        let ctx = (e.make_ctx)(&c.dir, &c.name)?;
        let url = gitsite::parse(&origin, gitsite::ParseOptions { allow_local: ctx.tools.allow_local })?;
        if url.scheme == gitsite::Scheme::Http {
            return Err("the origin is an http:// address, which is not encrypted: the person changes it to https:// first".into());
        }
        if !url.host.is_empty() && !e.policy.allows_host(&url.host) {
            return Err(format!("this account may not reach {}", url.host));
        }
        let o = self.git_out(&c.dir, &["rev-list", "--count", "HEAD", "--not", "--remotes=origin"]);
        let count: u32 = o.ok().then(|| o.stdout.trim().parse().ok()).flatten().ok_or("could not count the commits that are not on origin yet")?;
        if count == 0 {
            return Err(format!("there is nothing to push: every commit of {current} is on origin already"));
        }
        let (ssh_key, signs_in) = match url.scheme {
            gitsite::Scheme::Ssh => match ctx.keys.resolve(&url, &Default::default()) {
                crate::gitkeys::Auth::Key { id, .. } => {
                    let t = format!("your SSH key “{id}” from your vault, for {} (approving this lets the assistant use that key for this session; the host key must already be trusted, an unknown or changed one is refused; the key itself is never shown)", url.host);
                    (Some(id), t)
                }
                _ => return Err(format!("no SSH key is bound to {}: the person chooses one in Settings → Developer → Git and SSH keys (Host to key)", url.host)),
            },
            gitsite::Scheme::Https => match ctx.keys.conns().for_host(&url.host) {
                Some(cn) if cn.has_token() => (None, format!("your saved connection “{}” ({})", cn.name, cn.auth_label())),
                _ => return Err(format!("no saved Git connection with a token for {}: the person adds one in the Git tile", url.host)),
            },
            _ => (None, "nothing (a path on this computer)".to_string()),
        };
        Ok(PushPlan { repo: c.name.clone(), dir: c.dir.clone(), url, branch: current, count, ssh_key, signs_in })
    }

    fn push_card(&self, p: &PushPlan) -> String {
        format!(
            "{}\n• Remote: origin at {} ({})\n• Branch: {}\n• Commits going out: {}\n• Signs in with: {}\n• It is never a force, goes with no tags, and deletes nothing; no hook of the clone runs. If the host key is not trusted yet (or changed) it is refused: only you trust a host, in the Git tile.\n• The commits appear on the host; they cannot be taken back from here.",
            p.headline(),
            p.host(),
            p.url.short(),
            p.branch,
            p.count,
            p.signs_in,
        )
    }

    fn start_push(&self, args: &Value) -> Result<String, String> {
        let plan = self.push_plan(args)?;
        let e = &self.env;
        let ctx = (e.make_ctx)(&plan.dir, &plan.repo)?;
        // the person approved this card, which named the key: that is the approval to use it (asked once per key per session)
        if let Some(id) = &plan.ssh_key {
            ctx.keys.session.approve(id);
            ctx.keys.audit("assistant.key.approved", &format!("{id} for {}", plan.url.host));
        }
        let batch = Batch::plan_push(ctx, &plan.url.url, ".", &plan.branch).map_err(|errs| errs.into_iter().map(|x| x.1).collect::<Vec<_>>().join("; "))?;
        let n = format!("{} commit{}", plan.count, if plan.count == 1 { "" } else { "s" });
        (e.audit)("assistant.git.push", &format!("{} {} {n} to {}", plan.repo, plan.branch, plan.host()));
        let label = format!("{} of {} to {}", plan.branch, plan.repo, plan.host());
        let state = Arc::new(Mutex::new(RunState::Running("starting".into())));
        let (tick, watch) = (e.tick.clone(), state.clone());
        // a push outlives the chat run that started it: it is waiting work until it ends (F-AI-16)
        let guard = crate::pendingplus::WorkGuard::start(&crate::pending::Ledger::open(&e.dir.join("pending"), &e.user), crate::pending::Source::Git, &format!("push:{}", plan.repo), &format!("push of {label}"), "");
        std::thread::spawn(move || {
            let mut b = batch;
            loop {
                tick(&mut b);
                if let Some(it) = b.items.first() {
                    *state.lock().unwrap_or_else(|p| p.into_inner()) = RunState::Running(format!("{}{}", it.last, it.progress.map(|p| format!(" ({p:.0}%)")).unwrap_or_default()));
                }
                // a host key to decide about is the person's to trust, in the Git tile: never from here
                for pr in b.prompts.clone() {
                    b.refuse_host(&pr.host, pr.port);
                }
                if !b.pending() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(150));
            }
            let end = match b.items.first().map(|i| i.state.clone()) {
                Some(ItemState::Done) => RunState::Done(String::new()),
                Some(ItemState::Failed(m)) if m.contains("host key") || m.contains("CHANGED") => RunState::Failed(format!("{m} Only the person trusts a host, in the Git tile; the assistant never does.")),
                Some(ItemState::Failed(m)) => RunState::Failed(m),
                _ => RunState::Failed("the push did not run".into()),
            };
            match &end {
                RunState::Done(_) => guard.finish(true, "pushed"),
                RunState::Failed(m) => guard.finish(false, m),
                RunState::Running(_) => guard.finish(false, "the push did not finish"),
            }
            *state.lock().unwrap_or_else(|p| p.into_inner()) = end;
        });
        let t = Instant::now();
        loop {
            let s = Some(watch.lock().unwrap_or_else(|p| p.into_inner()).clone());
            match s {
                Some(RunState::Done(_)) => return Ok(format!("Pushed {} of {} to {} ({n}). Opening a pull request or merging is the person's.", plan.branch, plan.repo, plan.host())),
                Some(RunState::Failed(m)) => return Err(format!("The push of {label} failed: {m}")),
                _ => {}
            }
            if t.elapsed() >= e.wait {
                return Ok(format!("The push of {label} is still going on in the background; git_status shows how far the clone is from origin when it ends."));
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn card(&self, name: &str, args: &Value) -> Result<String, String> {
        match name {
            "git_stage" | "git_unstage" | "git_commit" => self.write_card(name, args),
            "git_push_work" => self.push_plan(args).map(|p| self.push_card(&p)),
            "git_clone_repo" => self.plan(args).map(|p| self.clone_card(&p)),
            "ide_workspace_add" => self.wanted_workspace(args).map(|(r, n)| self.workspace_card(&r, &n)),
            n if crate::wsclonetools::is_ws_tool(n) => crate::wsclonetools::card(&self.env, n, args),
            _ => Err("not a git tool".into()),
        }
    }
}

/// What the end of a good clone says about the submodules.
fn done_text(dir: &Path, asked: bool) -> String {
    let urls = std::fs::read_to_string(dir.join(".gitmodules")).map(|t| gitsite::submodule_urls(&t)).unwrap_or_default();
    match (asked, urls.len()) {
        (true, 0) => "It has no submodules (.gitmodules is empty or missing).".into(),
        (true, n) => format!("Its {n} submodule(s) from .gitmodules were cloned too."),
        (false, 0) => String::new(),
        (false, n) => format!("It lists {n} submodule(s) in .gitmodules that were not cloned (clone again with submodules: true to get them)."),
    }
}

pub(crate) fn text(args: &Value, k: &str) -> String {
    args.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string()
}

/// Text that looks like a token, a password or a key is refused, and never repeated; so is anything that is not a plain short setting.
pub(crate) fn reject_secrets(args: &Value) -> Result<(), String> {
    fn walk(v: &Value) -> bool {
        match v {
            Value::String(s) => s.len() > 600 || s.contains('\n') || crate::credguard::detect(s).is_some(),
            Value::Array(a) => a.iter().any(walk),
            Value::Object(o) => o.values().any(walk),
            _ => false,
        }
    }
    if walk(args) {
        return Err("a value looks like a token, a password or a key, or is not a plain short setting. Never send secrets in the chat: a private repository uses the person's saved Git connection for its host (the person adds it in the Git tile).".into());
    }
    Ok(())
}

impl Tools for GitWorkTools {

    fn inner_tools(&self) -> Option<&dyn Tools> {

        Some(&*self.inner)

    }
    fn defs(&self) -> Vec<ToolDef> {
        let mut v = self.inner.defs();
        v.retain(|d| !is_gitwork_tool(&d.spec.name));
        let ask = |name: &str, desc: &str, schema: Value| ToolDef { spec: ToolSpec { name: name.into(), description: desc.into(), schema }, risk: Risk::Ask, untrusted: false };
        let safe = |name: &str, desc: &str| ToolDef { spec: ToolSpec { name: name.into(), description: desc.into(), schema: json!({"type": "object", "properties": {}}) }, risk: Risk::Safe, untrusted: false };
        let p = &self.env.policy;
        if p.allows_app(App::Git) {
            v.push(ask(
                "git_clone_repo",
                "Clone a git repository into the person's Repositories folder. The person approves a card that says which repository, from which host, into which folder, with or without submodules. https:// addresses only. A private repository uses the person's saved Git connection for that host: never ask for or send a token. Add submodules: true only when asked for them.",
                json!({"type": "object", "properties": {
                    "url": {"type": "string", "description": "The https:// address of the repository."},
                    "branch": {"type": "string", "description": "A branch or tag to check out (the default branch if left out)."},
                    "depth": {"type": "integer", "description": "Only the last N commits (a shallow clone; faster)."},
                    "submodules": {"type": "boolean", "description": "Also clone its submodules (default false)."},
                    "connection": {"type": "string", "description": "The NAME of a saved Git connection to check it is the one for this host (optional; the host's own connection is used anyway)."}
                }, "required": ["url"]}),
            ));
            v.push(safe("git_clones_list", "List the git clones on this computer (Repositories folder) with their origin, branch, submodules and whether each is an AI IDE workspace, and the clones started from the chat."));
            let repo = json!({"type": "string", "description": "The name of a clone in the Repositories folder, as git_clones_list shows it."});
            let ro = |name: &str, desc: &str, props: Value, req: Value| ToolDef { spec: ToolSpec { name: name.into(), description: desc.into(), schema: json!({"type": "object", "properties": props, "required": req}) }, risk: Risk::Safe, untrusted: false };
            v.push(ro("git_status", "Where one clone on this computer stands: its branch, how far it is from its upstream, and every changed file with whether it is staged. Reads only.", json!({"repo": repo}), json!(["repo"])));
            v.push(ro("git_log", "The latest commits of a clone's branch (short id, date, author, subject), newest first. Reads only.", json!({"repo": repo, "count": {"type": "integer", "description": "How many commits, 1 to 50 (default 10)."}}), json!(["repo"])));
            v.push(ro("git_diff", "What a changed file differs by against the last commit, or what one commit changed (give `path` or `commit`). Long diffs are cut. Reads only.", json!({"repo": repo, "path": {"type": "string", "description": "A changed file's path inside the clone (as git_status shows it)."}, "commit": {"type": "string", "description": "A commit's id from git_log."}}), json!(["repo"])));
            v.push(ask(
                "git_stage",
                "Stage changed files of a clone for the next commit (paths from git_status, or all: true for every changed file). The person approves a card that lists the files. Nothing is committed or pushed.",
                json!({"type": "object", "properties": {"repo": repo, "paths": {"type": "array", "items": {"type": "string"}, "description": "The files to stage."}, "all": {"type": "boolean", "description": "Stage every changed file instead of a list."}}, "required": ["repo"]}),
            ));
            v.push(ask(
                "git_unstage",
                "Take staged files of a clone out of the next commit again (the files keep their changes). The person approves a card that lists the files.",
                json!({"type": "object", "properties": {"repo": repo, "paths": {"type": "array", "items": {"type": "string"}, "description": "The staged files to unstage."}}, "required": ["repo", "paths"]}),
            ));
            v.push(ask(
                "git_push_work",
                "Push the checked out branch of a clone to its origin so the work is checked in. Only a branch named split/…, task/…, feat/…, fix/… or work/… is pushed; never main, master or release/*, never a force, never tags, never a deletion, and never any other remote: you name only the clone (and the branch, which must be the checked out one). The person approves a card that names the host, the branch, how many commits go out and the key. A host key the person has not trusted is refused; only the person trusts a host (in the Git tile).",
                json!({"type": "object", "properties": {"repo": repo, "branch": {"type": "string", "description": "The checked out branch (split/…, task/…, feat/…, fix/… or work/…); left out, the checked out branch is pushed."}}, "required": ["repo"]}),
            ));
            v.push(ask(
                "git_commit",
                "Commit what is staged in a clone, with a message. The person approves a card that lists the staged files and the message. It is not pushed; no hook of the clone runs. Never put a secret in the message.",
                json!({"type": "object", "properties": {"repo": repo, "message": {"type": "string", "description": "The commit message: a short summary line, optionally a blank line and more."}}, "required": ["repo", "message"]}),
            ));
        }
        if p.allows_app(App::Ide) {
            v.push(ask(
                "ide_workspace_add",
                "Register an existing folder as an AI IDE workspace (once). The folder must be in the person's home or Repositories folder. Returns the workspace name.",
                json!({"type": "object", "properties": {
                    "path": {"type": "string", "description": "The folder's full path, or the name of a folder in the Repositories folder."},
                    "name": {"type": "string", "description": "The workspace's name (1 to 40 characters); the folder's name if left out."}
                }, "required": ["path"]}),
            ));
            v.push(safe("ide_workspace_list", "List the person's AI IDE workspaces (name and folder)."));
        }
        v.extend(crate::wsclonetools::defs(&self.env));
        v
    }

    fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        match name {
            "git_clone_repo" => self.start_clone(args),
            "git_clones_list" => self.may(App::Git, "use Git").and_then(|_| self.list_clones()),
            "git_status" | "git_log" | "git_diff" => self.read_tool(name, args),
            "git_stage" | "git_unstage" | "git_commit" => self.write_run(name, args),
            "git_push_work" => self.start_push(args),
            "ide_workspace_add" => {
                let (real, wname) = self.wanted_workspace(args)?;
                let ws = crate::workspace::Registry::load(&self.env.dir, &self.env.user).add(&wname, &real)?;
                (self.env.audit)("ide.workspace.add", &ws.root);
                *self.added.lock().unwrap_or_else(|e| e.into_inner()) = Some(real);
                Ok(format!("Registered {} as the AI IDE workspace “{}”. Open it from the AI IDE tile. From now on write_file, edit_file and delete_file with a relative path work inside this workspace folder; give a full path to write somewhere else.", ws.root, ws.name))
            }
            "ide_workspace_list" => self.may(App::Ide, "use the AI IDE").and_then(|_| self.list_workspaces()),
            n if crate::wsclonetools::is_ws_tool(n) => crate::wsclonetools::call(&self.env, n, args),
            _ => self.inner.call(name, &self.aim(name, args)),
        }
    }

    fn describe(&self, name: &str, args: &Value) -> String {
        if WRITE_TOOLS.contains(&name) {
            return match self.card(name, args) {
                Ok(c) => c.lines().next().unwrap_or("").to_string(),
                Err(e) => format!("{name} (invalid: {e})"),
            };
        }
        match name {
            "git_clones_list" => "List the git clones on this computer".into(),
            "git_status" => format!("Read where the clone {} stands", text(args, "repo")),
            "git_log" => format!("Read the latest commits of the clone {}", text(args, "repo")),
            "git_diff" => format!("Read a diff of the clone {}", text(args, "repo")),
            "ide_workspace_list" => "List the AI IDE workspaces".into(),
            n if crate::wsclonetools::is_ws_tool(n) => crate::wsclonetools::describe(n, args),
            _ => self.inner.describe(name, &self.aim(name, args)),
        }
    }

    fn preview(&self, name: &str, args: &Value) -> Option<String> {
        if WRITE_TOOLS.contains(&name) {
            return self.card(name, args).ok();
        }
        if READ_TOOLS.contains(&name) { None } else { self.inner.preview(name, &self.aim(name, args)) }
    }

    fn unchanged(&self, name: &str, args: &Value) -> Option<String> {
        if WRITE_TOOLS.contains(&name) || READ_TOOLS.contains(&name) { None } else { self.inner.unchanged(name, &self.aim(name, args)) }
    }

    fn refusal(&self, name: &str, args: &Value) -> Option<String> {
        if WRITE_TOOLS.contains(&name) {
            return self.card(name, args).err();
        }
        if READ_TOOLS.contains(&name) { None } else { self.inner.refusal(name, &self.aim(name, args)) }
    }

    fn pre_approved(&self, name: &str) -> bool {
        !is_gitwork_tool(name) && self.inner.pre_approved(name)
    }

    fn approved_always(&self, name: &str) -> bool {
        !WRITE_TOOLS.contains(&name) && self.inner.approved_always(name)
    }

    fn grant_blocker(&self, name: &str, args: &Value) -> Option<String> {
        if WRITE_TOOLS.contains(&name) { Some("cloning repositories, adding workspaces, staging or committing changes and pushing them asks every time".into()) } else { self.inner.grant_blocker(name, args) }
    }

    fn grant_scope(&self, name: &str, args: &Value) -> String {
        self.inner.grant_scope(name, args)
    }

    fn unresolved_work(&self) -> Vec<String> {
        self.inner.unresolved_work()
    }

    fn begin_step(&self) {
        self.inner.begin_step()
    }

    fn should_end_run(&self) -> Option<String> {
        self.inner.should_end_run()
    }

    fn take_diagnosis(&self) -> Option<(String, String)> {
        self.inner.take_diagnosis()
    }

    fn note_external(&self, name: &str, args: &Value, ok: bool) {
        self.inner.note_external(name, args, ok)
    }

    fn take_notes(&self) -> Vec<String> {
        self.inner.take_notes()
    }

    fn jobs_running(&self) -> Vec<String> {
        self.inner.jobs_running()
    }
}
