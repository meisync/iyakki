//! GIT on the UI SDK, the shell's side: the app's `GitPort` over the clones on this computer (the person's Repositories folder and the AI IDE's workspaces) and over the
//! git hosts the person connected. The app is the crate `iyakki-app-git` (moved from the native tile `iyakki-tile-git`); the tile that carries it is `sdk_apps::GitSdkTile`,
//! the person's choice under the id `git` (`display_sdk_apps_set` with app `git`); the usual screen (`git_tile.rs` over `iyakki-tile-git`) stays the default.
//!
//! Every read of a clone is the old tile's own (`iyakki_git_model::gitbrowse::LocalRepo`: `status`, `log`, `show`, `diff` with no hook, pager, external diff or text filter
//! of the repository run), and the port writes the audit line the old tile wrote when a clone is opened (`git.browse.open local <name>`). A call names a clone by the id the
//! port gave when it listed them; an id it did not give is refused, so the app can never point git at any other folder.
//!
//! The reads of the clones (list, status, log) and of the hosts (repositories, files, branches, tags, issues) run on a thread each: the port answers `Loading` until the
//! answer is there and keeps it for two seconds (a write or a job that ends forgets it), so the screen is never held (F-SDK-1184, KI-1460). The writes that stay on this
//! computer (stage, unstage, commit with an optional sign-off, amend, create and switch a branch, stage chosen parts) are planned first and run only after the person's yes,
//! with no hook of the clone (F-SDK-1520, F-SDK-1522). The jobs that need the network (fetch, pull, push, clone of a repository of a host) are the old tile's own batches
//! (`plan_update`, `plan_push`, `plan_clone` of the core's git kit: the vault's token or key, the account's network rules, the host-key question), planned as a card by
//! the same rules the old tile uses, started after the yes, ticked on every `job()` ask, and audited like the old tile (`git.fetch.start`, `git.push`, `git.clone.start`).
//! A token is read from the vault inside the core's connection and never reaches the app; a host the account may not reach is refused with the network policy's sentence.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iyakki_git_model::gitbrowse::{self as gb, BrowseErr, LocalClone, LocalRepo, RepoReader};
use iyakki_git_model::gitconn::{CertInfo, GitHttp, NetErr, Req, Resp};
use iyakki_git_model::gitjobs::{Batch, CloneSpec, ItemState, Op, Phase};
use iyakki_git_model::gitsite::RepoEntry;
use iyakki_k8s_model::wsexec::Runner;
use iyakki_tile_git::JobSetup;
use iyakki_ui_sdk::git::{self as sdk, GitPort, Load};
use iyakki_uikit::tilekit::Job;

use super::git_port::CxPort;
use super::AppCx;

/// How long a read that came back is kept and given to every ask that follows (a write or a job that ends forgets it).
const READ_TTL: Duration = Duration::from_secs(2);
/// The most lines of a text file the port keeps.
const MAX_FILE_LINES: usize = 5000;
/// F-SDK-9975a: the most bytes of a README picture the port decodes (the host's file reader already stops at 512 KB).
pub(crate) const MAX_PICTURE_BYTES: usize = 512 * 1024;

/// F-SDK-9975a: the path inside the repository of the picture a README at `readme` shows at `address`, or `None` when it is not a plain file of the same repository (a web address, a `data:` picture,
/// a path that climbs above the root, an empty or odd name). `/x.png` is from the root, `x.png` and `./x.png` are beside the README, `../x.png` is one folder up; a `?query` and a `#part` are dropped.
pub(crate) fn readme_picture_path(readme: &str, address: &str) -> Option<String> {
    let a = address.trim();
    let a = a.split(['?', '#']).next().unwrap_or("");
    if a.is_empty() || a.len() > 512 || a.contains("://") || a.starts_with("//") || a.contains(':') || a.contains('\\') || a.chars().any(char::is_control) {
        return None;
    }
    let mut parts: Vec<&str> = if a.starts_with('/') { Vec::new() } else { readme.rsplit_once('/').map(|(d, _)| d.split('/').filter(|p| !p.is_empty()).collect()).unwrap_or_default() };
    for seg in a.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            s => parts.push(s),
        }
    }
    if parts.is_empty() || parts.iter().any(|p| p.chars().all(|c| c == '.')) {
        return None;
    }
    Some(parts.join("/"))
}

/// F-SDK-9975a: the rule a README's web address must meet before anything may fetch it (F-SDK-9975b will): `https` only, no sign-in in the address, the usual port, a named public host (no IP address, no
/// name without a dot, nothing local: `localhost`, `.local`, `.lan`, `.internal`, `.home.arpa`) and no control character.
pub(crate) fn readme_web_address_ok(address: &str) -> bool {
    let a = address.trim();
    let Some(rest) = a.strip_prefix("https://") else { return false };
    if a.len() > 2048 || a.chars().any(|c| c.is_control() || c == ' ') {
        return false;
    }
    let auth = rest.split(['/', '?', '#']).next().unwrap_or("");
    if auth.is_empty() || auth.contains('@') || auth.contains('[') {
        return false;
    }
    let host = match auth.rsplit_once(':') {
        Some((h, "443")) => h,
        Some(_) => return false,
        None => auth,
    }
    .to_ascii_lowercase();
    if !host.contains('.') || host.parse::<std::net::IpAddr>().is_ok() || host.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return false;
    }
    iyakki_git_model::gitconn::placement_of(&format!("https://{host}"), false) == iyakki_git_model::gitconn::Placement::Internet && host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

/// F-SDK-9975b: the picture at a README's web address, or none. The rules: [`readme_web_address_ok`] (https, a named public host, no sign-in, the usual port) at the start and again at every redirect
/// together with the account's own host rule (`allow`), a range request for the first [`MAX_PICTURE_BYTES`] and a refusal of a body longer than that or announced longer, only status 200 or 206, and
/// the bytes judged by decoding them within the SDK's image limit (not by what the server says they are). No cookie is sent and nothing but the address goes out.
pub(crate) fn fetch_readme_picture(web: &dyn iyakki_web::Fetch, allow: &dyn Fn(&str) -> bool, address: &str) -> Option<iyakki_ui_sdk::canvas::Image> {
    if !readme_web_address_ok(address) {
        return None;
    }
    let url = iyakki_web::Url::parse(address.trim()).ok()?;
    let ok = |h: &str| allow(h) && readme_web_address_ok(&format!("https://{}/", h.trim()));
    if !ok(&url.host) {
        return None;
    }
    let mut req = iyakki_web::Request::get(&url);
    req.range = format!("bytes=0-{MAX_PICTURE_BYTES}");
    let (last, r) = iyakki_web::fetch_following(web, req, &ok, None).ok()?;
    // a redirect to a plain http address is not followed to a picture
    if !last.url.https || !matches!(r.status, 200 | 206) || r.body.is_empty() || r.body.len() > MAX_PICTURE_BYTES || r.content_length.is_some_and(|n| n > MAX_PICTURE_BYTES as u64) {
        return None;
    }
    let f = iyakki_picdecode::lesson::flat_within(&r.body, 512.0, 512).ok()?;
    let img = iyakki_ui_sdk::canvas::Image { format: iyakki_ui_sdk::canvas::ImageFormat::Rgba, width: f.width, height: f.height, seq: 1, data: std::sync::Arc::new(f.rgba) };
    img.check().ok()?;
    Some(img)
}

/// The lines of a running job's output the port hands on.
const JOB_LINES: usize = 8;

fn kind_of(k: gb::ChangeKind) -> sdk::ChangeKind {
    match k {
        gb::ChangeKind::Modified => sdk::ChangeKind::Modified,
        gb::ChangeKind::Added => sdk::ChangeKind::Added,
        gb::ChangeKind::Deleted => sdk::ChangeKind::Deleted,
        gb::ChangeKind::Renamed => sdk::ChangeKind::Renamed,
        gb::ChangeKind::Untracked => sdk::ChangeKind::Untracked,
        gb::ChangeKind::Conflicted => sdk::ChangeKind::Conflicted,
    }
}

fn line_of(k: gb::LineKind) -> sdk::LineKind {
    match k {
        gb::LineKind::Meta => sdk::LineKind::Meta,
        gb::LineKind::Hunk => sdk::LineKind::Hunk,
        gb::LineKind::Add => sdk::LineKind::Add,
        gb::LineKind::Del => sdk::LineKind::Del,
        gb::LineKind::Ctx => sdk::LineKind::Ctx,
    }
}

fn diff_of(d: gb::Diff) -> sdk::Diff {
    sdk::Diff {
        too_large: d.too_large,
        files: d
            .files
            .into_iter()
            .map(|f| sdk::DiffFile {
                name: f.name().to_string(),
                status: f.status,
                added: f.added,
                removed: f.removed,
                binary: f.binary,
                lines: f.lines.into_iter().map(|l| sdk::DiffLine { kind: line_of(l.kind), text: l.text }).collect(),
            })
            .collect(),
    }
}

fn say(e: BrowseErr) -> String {
    e.text()
}

fn commit_of(c: gb::CommitInfo) -> sdk::Commit {
    sdk::Commit { sha: c.sha, author: c.author, when: c.when, message: c.message }
}

/// Where a clone stands, as the app wants it: the status, the names of the branches and the last commit.
fn working_of(r: &LocalRepo) -> Result<sdk::Working, String> {
    let w = r.working().map_err(say)?;
    Ok(sdk::Working {
        branch: w.status.branch.clone(),
        upstream: w.status.upstream.clone(),
        ahead: w.status.ahead,
        behind: w.status.behind,
        upstream_gone: w.status.upstream_gone,
        more: w.more,
        changes: w.changes.into_iter().map(|c| sdk::Change { path: c.path, kind: kind_of(c.kind), staged: c.staged, unstaged: c.unstaged }).collect(),
        branches: r.branch_names(),
        last: r.commits_page("HEAD", 0, 1).ok().and_then(|(v, _)| v.into_iter().next()).map(commit_of),
    })
}

/// A read that runs on a thread: started by the first ask, answered by the asks that follow, kept for [`READ_TTL`].
struct Cache<T> {
    map: HashMap<String, Entry<T>>,
}

struct Entry<T> {
    at: Instant,
    job: Option<Job<T>>,
    val: Option<T>,
}

impl<T: Clone + Send + 'static> Cache<T> {
    fn new() -> Cache<T> {
        Cache { map: HashMap::new() }
    }

    /// The answer for `key` when it is here; otherwise `f` starts on a thread and the answer is none (still on its way).
    fn get(&mut self, key: &str, f: impl FnOnce() -> T + Send + 'static) -> Option<T> {
        let mut expired = false;
        if let Some(e) = self.map.get_mut(key) {
            if let Some(j) = &e.job {
                if let Some(v) = j.take() {
                    e.val = Some(v);
                    e.job = None;
                    e.at = Instant::now();
                }
            }
            match &e.val {
                Some(v) if e.at.elapsed() < READ_TTL => return Some(v.clone()),
                Some(_) => expired = true,
                None => return None,
            }
        }
        if expired {
            self.map.remove(key);
        }
        self.map.insert(key.to_string(), Entry { at: Instant::now(), job: Some(Job::spawn(f)), val: None });
        None
    }

    /// A read for `key` has started and has not ended.
    fn busy(&mut self, key: &str) -> bool {
        match self.map.get_mut(key) {
            Some(e) => {
                if let Some(j) = &e.job {
                    if let Some(v) = j.take() {
                        e.val = Some(v);
                        e.job = None;
                        e.at = Instant::now();
                    }
                }
                e.job.is_some()
            }
            None => false,
        }
    }

    fn clear(&mut self) {
        self.map.clear();
    }
}

/// The network of a test run: nothing is reached.
struct NoHttp;

impl GitHttp for NoHttp {
    fn send(&self, _r: &Req) -> Result<Resp, NetErr> {
        Err(NetErr::Unreachable("There is no network in this run.".into()))
    }
    fn peer_cert(&self, _url: &str) -> Result<CertInfo, String> {
        Err("There is no network in this run.".into())
    }
}

/// The job that runs.
struct Run {
    batch: Box<dyn Batch>,
    op: sdk::NetOp,
    label: String,
    title: String,
    /// The folder a clone lands in (for the sentence).
    dir: PathBuf,
}

pub struct CoreGitPort {
    cx: AppCx,
    run: Arc<dyn Runner>,
    http: Arc<dyn GitHttp>,
    /// The clones of the last listing: the only folders a call may name.
    known: Vec<LocalClone>,
    /// The clone last opened (its audit line is written once, not at every read).
    audited: Option<String>,
    /// The repository of a host last opened (the same).
    audited_repo: Option<String>,
    c_clones: Cache<Result<Vec<LocalClone>, String>>,
    c_work: Cache<Result<sdk::Working, String>>,
    c_log: Cache<Result<(Vec<sdk::Commit>, bool), String>>,
    c_repos: Cache<Result<sdk::RepoPage, String>>,
    c_dir: Cache<Result<Vec<sdk::FileRow>, String>>,
    c_file: Cache<Result<sdk::FileView, String>>,
    c_refs: Cache<Result<sdk::Refs, String>>,
    c_issues: Cache<Result<Vec<sdk::IssueRow>, String>>,
    c_comments: Cache<Result<Vec<sdk::CommentRow>, String>>,
    /// F-SDK-9975b: the README pictures at a web address, each fetched on a thread of its own (the answer is none while it is on its way, and after a refusal).
    c_pics: Cache<Option<iyakki_ui_sdk::canvas::Image>>,
    /// F-SDK-9975c: the README pictures that are files of the repository, each read on a thread of its own (the key is the connection, the repository and the path).
    c_filepics: Cache<Option<iyakki_ui_sdk::canvas::Image>>,
    /// The cache key of the file picture last asked for an address (the app asks "busy" by the address as the README wrote it).
    pic_keys: HashMap<String, String>,
    /// The way to the web for README pictures (the person's own transport; a test gives its own).
    web: Arc<dyn iyakki_web::Fetch>,
    job: Option<Run>,
    /// The write on its way (F-SDK-2104): what it was asked as, and the thread's answer.
    write: Option<(String, Job<Result<String, String>>)>,
    /// The batches the person stopped waiting for: ticked on until they end, so what git had started is finished properly.
    gone: Vec<Box<dyn Batch>>,
    last: Option<sdk::JobState>,
}

/// "Clone from address…": what the address is, in words, and the folder and key it would get. No network (the host key is asked
/// only after the person's yes, by the job), nothing written. A refusal is the sentence the person reads. The check is the kit's: in the
/// UI program the core makes it with its own keys (KI-3902), the `Ctx` here holds none.
fn address_plan_of(cx: &AppCx, root: &std::path::Path, fb: Option<&std::path::Path>, ask: &sdk::AddressAsk) -> Result<sdk::AddressPlan, String> {
    let ctx = cx.job_ctx(JobSetup { root, name: "Repositories", extra_write: fb, tools: None, probe: None })?;
    let words = iyakki_shared::gitjobs::AddressWords { url: ask.url.clone(), branch: ask.branch.clone(), depth: ask.depth, folder: ask.folder.clone(), submodules: ask.submodules };
    let c = cx.git_kit().address_plan(&ctx, root, &words)?;
    Ok(sdk::AddressPlan { kind: c.kind, host: c.host, folder: c.folder, key: c.key, key_ok: c.key_ok, lines: c.lines })
}

impl CoreGitPort {
    pub fn new(cx: &AppCx) -> CoreGitPort {
        // the shell's own tests get no git program and no network (like the old tile's offline rig); a product build runs the system's
        if crate::TESTING {
            CoreGitPort::with_parts(cx, Arc::new(iyakki_k8s_model::wsexec::FakeRunner::new(&[])), Arc::new(NoHttp))
        } else {
            CoreGitPort::with_parts(cx, crate::agent().exec().system(), crate::agent().helpers_b6().git_http())
        }
    }

    /// The port over a given way to run the git program (tests script it); the network is not reached.
    pub fn with_runner(cx: &AppCx, run: Arc<dyn Runner>) -> CoreGitPort {
        CoreGitPort::with_parts(cx, run, Arc::new(NoHttp))
    }

    /// The port over a way to run the git program and a way to reach the hosts' APIs (tests script both).
    pub fn with_parts(cx: &AppCx, run: Arc<dyn Runner>, http: Arc<dyn GitHttp>) -> CoreGitPort {
        CoreGitPort {
            cx: cx.clone(),
            run,
            http,
            known: Vec::new(),
            audited: None,
            audited_repo: None,
            c_clones: Cache::new(),
            c_work: Cache::new(),
            c_log: Cache::new(),
            c_repos: Cache::new(),
            c_dir: Cache::new(),
            c_file: Cache::new(),
            c_refs: Cache::new(),
            c_issues: Cache::new(),
            c_comments: Cache::new(),
            c_pics: Cache::new(),
            c_filepics: Cache::new(),
            pic_keys: HashMap::new(),
            web: cx.web.for_user(&cx.session.user).unwrap_or_else(|| cx.web.clone()),
            job: None,
            write: None,
            gone: Vec::new(),
            last: None,
        }
    }

    /// Tests: the way to the web a README picture is fetched through.
    #[cfg(test)]
    pub fn with_web(mut self, web: Arc<dyn iyakki_web::Fetch>) -> CoreGitPort {
        self.web = web;
        self
    }

    /// F-SDK-9975b: a README picture at a web address is fetched on a thread (the first ask starts it and says none; the app asks again while [`GitPort::readme_picture_busy`]); the app asks only after
    /// the person said yes. An address that fails [`readme_web_address_ok`] never starts a fetch.
    fn web_picture_start(&mut self, host: &str, address: &str) -> Option<iyakki_ui_sdk::canvas::Image> {
        let address = address.trim();
        if !readme_web_address_ok(address) {
            return None;
        }
        let first = !self.c_pics.map.contains_key(address);
        let (web, policy, a) = (self.web.clone(), self.cx.session.policy.clone(), address.to_string());
        let got = self.c_pics.get(address, move || fetch_readme_picture(web.as_ref(), &|h: &str| policy.allows_host(h), &a)).flatten();
        if first {
            // one audit line when the fetch starts: the connection and the host of the address, never the address (it may carry a token in its query) and never the bytes
            let name = iyakki_tile_git::GitPort::conns(&CxPort(&self.cx)).get(host).map(|c| c.name).unwrap_or_else(|| host.to_string());
            let site = address.trim_start_matches("https://").split(['/', '?', '#', ':']).next().unwrap_or("").to_ascii_lowercase();
            self.cx.audit.record(&self.cx.session.user, "git.readme.web_picture", &format!("{name} {site}"));
        }
        got
    }

    fn repo(&self, id: &str) -> Result<(LocalClone, LocalRepo), String> {
        let c = self.known.iter().find(|c| c.dir.to_string_lossy() == id).cloned().ok_or("That repository is not on this computer any more.")?;
        let r = LocalRepo::new(self.run.clone(), &c.dir, &std::env::temp_dir());
        Ok((c, r))
    }

    fn roots(&self) -> (PathBuf, Option<PathBuf>, Vec<PathBuf>) {
        let port = CxPort(&self.cx);
        let (root, fb) = iyakki_tile_git::GitPort::default_repos_root(&port);
        (root, fb, iyakki_tile_git::GitPort::workspace_repo_dirs(&port))
    }

    fn signed_in(&self) -> Result<(), String> {
        if self.cx.session.user.is_empty() {
            return Err("Sign in to see your repositories.".into());
        }
        Ok(())
    }

    fn open_audit(&mut self, c: &LocalClone) {
        if self.audited.as_deref() != Some(c.dir.to_string_lossy().as_ref()) {
            self.cx.audit.record(&self.cx.session.user, "git.browse.open", &format!("local {}", c.name));
            self.audited = Some(c.dir.to_string_lossy().into_owned());
        }
    }

    /// Forget what the reads of the clones kept (after a write or a job).
    fn forget_local(&mut self) {
        self.c_clones.clear();
        self.c_work.clear();
        self.c_log.clear();
    }

    fn list_of(known: &[LocalClone]) -> Vec<sdk::CloneInfo> {
        known.iter().map(|c| sdk::CloneInfo { id: c.dir.to_string_lossy().into_owned(), name: c.name.clone(), remote: c.remote.clone().unwrap_or_default(), branch: c.branch.clone() }).collect()
    }

    // ---- the hosts
    fn browser(&self, host: &str) -> Result<gb::Browser, String> {
        let port = CxPort(&self.cx);
        let conns = iyakki_tile_git::GitPort::conns(&port);
        let c = conns.get(host).ok_or("There is no such connection.")?;
        if !c.kind.has_api() {
            return Err(format!("{} has no API to list repositories: clone from its address in the usual Git screen.", c.name));
        }
        let timer: Arc<dyn iyakki_k8s_model::k8sretry::Timer> = Arc::new(iyakki_k8s_model::k8sretry::SystemTimer::new());
        iyakki_tile_git::browser_for(&conns, self.http.clone(), &c, iyakki_tile_git::GitPort::egress(&port), timer).map_err(say)
    }

    /// The answer of a read of a host as the port's `Load`: the browser is built here (the token is read from the vault in the core's own call), the read runs on a thread.
    fn host_read<T: Clone + Send + 'static>(cache: &mut Cache<Result<T, String>>, key: String, b: Result<gb::Browser, String>, f: impl FnOnce(gb::Browser) -> Result<T, String> + Send + 'static) -> Load<T> {
        let b = match b {
            Ok(b) => b,
            Err(e) => return Load::Failed(e),
        };
        match cache.get(&key, move || f(b)) {
            None => Load::Loading,
            Some(Ok(v)) => Load::Ready(v),
            Some(Err(e)) => Load::Failed(e),
        }
    }

    fn audit_repo(&mut self, host: &str, full: &str) {
        let key = format!("{host}|{full}");
        if self.audited_repo.as_deref() != Some(key.as_str()) {
            let name = iyakki_tile_git::GitPort::conns(&CxPort(&self.cx)).get(host).map(|c| c.name).unwrap_or_else(|| host.to_string());
            self.cx.audit.record(&self.cx.session.user, "git.browse.open", &format!("{name} {full}"));
            self.audited_repo = Some(key);
        }
    }

    // ---- the jobs
    fn net_clone_card(&self, host: &str, full: &str, submodules: bool) -> Result<sdk::GitPlan, String> {
        let port = CxPort(&self.cx);
        let conns = iyakki_tile_git::GitPort::conns(&port);
        let c = conns.get(host).ok_or("There is no such connection.")?;
        if !c.kind.has_api() {
            return Err(format!("{} has no API to list repositories: clone from its address in the usual Git screen.", c.name));
        }
        let (root, _, _) = self.roots();
        let name = full.rsplit('/').next().unwrap_or(full);
        let (https, ssh) = c.clone_urls(full);
        let place = match c.placement() {
            iyakki_git_model::gitconn::Placement::Lan => "on your network",
            iyakki_git_model::gitconn::Placement::Cluster => "in your cluster",
            _ => "on the internet",
        };
        let mut lines = vec![
            format!("{full} from {} ({}, {place})", c.name, c.kind.label()),
            format!("Copied into {}/{name} on this computer.", root.display()),
            format!("Address: {}", iyakki_git_model::gitconn::scrub(if c.method == iyakki_git_model::gitconn::Method::Ssh { &ssh } else { &https }, "")),
            format!("Signs in with: {}", c.auth_label()),
        ];
        if submodules {
            lines.push("Its submodules are copied too: each one is another address the clone reaches.".into());
        }
        lines.push("The files come to this computer; nothing on the host changes.".into());
        Ok(sdk::GitPlan { title: "Clone this repository?".into(), lines, confirm: "Clone".into() })
    }

    fn tick_gone(&mut self) {
        for g in &mut self.gone {
            g.tick();
        }
        self.gone.retain(|g| g.pending());
    }

    fn net_title(op: &sdk::NetOp, label: &str) -> String {
        match op {
            sdk::NetOp::Fetch => format!("Fetching {label}"),
            sdk::NetOp::Pull => format!("Pulling {label}"),
            sdk::NetOp::Push => format!("Pushing {label}"),
            sdk::NetOp::Clone { .. } | sdk::NetOp::CloneAddress(_) => format!("Cloning {label}"),
        }
    }
}

/// One write of the person's, start to end: the plan checked again against what the clone looks like now, the git program run with no hook and no push,
/// the audit line written, git's own complaint said in words. A free function so `run` (the drawing thread) and `run_load` (a thread) share it.
fn write_op(run: Arc<dyn Runner>, c: &LocalClone, user: &str, audit: &dyn iyakki_agent_api::AuditApi, op: &sdk::GitOp) -> Result<String, String> {
    let r = LocalRepo::new(run, &c.dir, &std::env::temp_dir());
    // the same rule as the card the person saw, against what the clone looks like now
    let w = working_of(&r)?;
    sdk::plan_for(&w, op)?;
    let (done, detail): (Result<String, BrowseErr>, String) = match op {
        sdk::GitOp::Stage(paths) => (r.stage(paths).map(|_| format!("Staged {}.", files(paths.len()))), format!("local {} {}", c.name, files(paths.len()))),
        sdk::GitOp::StageAll => {
            let all: Vec<String> = w.changes.iter().filter(|ch| ch.unstaged).map(|ch| ch.path.clone()).collect();
            (r.stage(&all).map(|_| format!("Staged {}.", files(all.len()))), format!("local {} {}", c.name, files(all.len())))
        }
        sdk::GitOp::Unstage(paths) => (r.unstage(paths).map(|_| format!("Unstaged {}.", files(paths.len()))), format!("local {} {}", c.name, files(paths.len()))),
        sdk::GitOp::Commit(msg) | sdk::GitOp::CommitSigned(msg) => {
            let n = w.changes.iter().filter(|ch| ch.staged).count();
            let signed = matches!(op, sdk::GitOp::CommitSigned(_));
            (r.commit_with(msg, signed).map(|sha| format!("Committed {} on {}.", if sha.is_empty() { "the files" } else { sha.as_str() }, w.branch)), format!("local {} {}{}", c.name, files(n), if signed { " signed off" } else { "" }))
        }
        sdk::GitOp::Amend { message, signoff } => {
            let n = w.changes.iter().filter(|ch| ch.staged).count();
            (r.amend(message.as_deref(), *signoff).map(|sha| format!("Amended: the last commit is now {} on {}.", if sha.is_empty() { "replaced" } else { sha.as_str() }, w.branch)), format!("local {} {}", c.name, files(n)))
        }
        sdk::GitOp::CreateBranch(name) => (r.create_branch(name).map(|_| format!("Created {name} and switched to it.")), format!("local {} {name}", c.name)),
        sdk::GitOp::SwitchBranch(name) => (r.switch_branch(name).map(|_| format!("Switched to {name}.")), format!("local {} {name}", c.name)),
        sdk::GitOp::StageHunks { path, hunks } => {
            let staged = r.diff_unstaged_text(path).and_then(|raw| sdk::hunk_patch(&raw, hunks).map_err(BrowseErr::Persistent)).and_then(|patch| r.stage_patch(&patch));
            let n = hunks.len();
            (staged.map(|_| format!("Staged {n} part{} of {path}.", if n == 1 { "" } else { "s" })), format!("local {} {path} {n} part{}", c.name, if n == 1 { "" } else { "s" }))
        }
    };
    match done {
        Ok(text) => {
            audit.record(user, &format!("git.{}", op.verb()), &detail);
            Ok(text)
        }
        Err(e) => {
            let t = say(e);
            // git's own answer about who the person is: say what to do about it
            Err(if t.contains("identity") || t.contains("tell me who you are") { format!("{t}. Set your name and e-mail for Git first (git config user.name and user.email).") } else { t })
        }
    }
}

impl GitPort for CoreGitPort {
    /// F-SDK-5950: the pull requests the Copilot cloud agent opened (the core's task book; it makes no request here).
    fn copilot_tasks(&mut self) -> Vec<sdk::CopilotItem> {
        if self.signed_in().is_err() {
            return Vec::new();
        }
        self.cx.extagent_facet().cloud_tasks().into_iter().filter_map(|t| t.pr.map(|p| sdk::CopilotItem { task: t.id, number: p.number, title: p.title, additions: p.additions, deletions: p.deletions, ci: p.ci })).collect()
    }

    fn copilot_diff(&mut self, task: &str) -> Result<sdk::Diff, String> {
        self.signed_in()?;
        let raw = self.cx.extagent_facet().cloud_diff(task)?;
        Ok(sdk::parse_unified(&raw))
    }

    fn copilot_plan(&mut self, id: &str, task: &str) -> Result<sdk::GitPlan, String> {
        let (c, _) = self.repo(id)?;
        let item = self.copilot_tasks().into_iter().find(|i| i.task == task).ok_or("That Copilot result is not there any more.")?;
        Ok(sdk::GitPlan {
            title: "Apply Copilot's change to a new branch?".into(),
            lines: vec![
                format!("{} (+{} -{}, checks: {}).", item.label(), item.additions, item.deletions, item.ci),
                format!("It goes onto a new local branch copilot/pr-{} of {}, built from where that clone is now.", item.number, c.name),
                "Your current branch, the index and your files are not touched; nothing is pushed anywhere.".into(),
            ],
            confirm: "Apply to a new branch".into(),
        })
    }

    fn copilot_apply(&mut self, id: &str, task: &str) -> Result<String, String> {
        let (c, _) = self.repo(id)?;
        let said = self.cx.extagent_facet().cloud_apply(task, &c.dir.display().to_string())?;
        self.cx.audit.record(&self.cx.session.user, "git.copilot.apply", &format!("local {} {task}", c.name));
        Ok(said)
    }

    fn clones(&mut self) -> Result<Vec<sdk::CloneInfo>, String> {
        self.signed_in()?;
        let (root, _, extra) = self.roots();
        self.known = gb::find_clones(&self.run, &root, &extra);
        Ok(Self::list_of(&self.known))
    }

    fn working(&mut self, id: &str) -> Result<sdk::Working, String> {
        let (c, r) = self.repo(id)?;
        self.open_audit(&c);
        working_of(&r)
    }

    fn log(&mut self, id: &str, skip: usize, n: usize) -> Result<(Vec<sdk::Commit>, bool), String> {
        let (_, r) = self.repo(id)?;
        let (v, more) = r.commits_page("HEAD", skip, n).map_err(say)?;
        Ok((v.into_iter().map(commit_of).collect(), more))
    }

    fn commit_diff(&mut self, id: &str, sha: &str) -> Result<sdk::Diff, String> {
        let (_, r) = self.repo(id)?;
        r.diff(sha).map(diff_of).map_err(say)
    }

    fn change_diff(&mut self, id: &str, path: &str) -> Result<sdk::Diff, String> {
        let (_, r) = self.repo(id)?;
        r.diff_head(path).map(diff_of).map_err(say)
    }

    fn copy(&mut self, text: &str) {
        crate::ui::clipboard::copy(text);
    }

    fn plan(&mut self, id: &str, op: &sdk::GitOp) -> Result<sdk::GitPlan, String> {
        let w = self.working(id)?;
        sdk::plan_for(&w, op)
    }

    fn run(&mut self, id: &str, op: &sdk::GitOp) -> Result<String, String> {
        let (c, _) = self.repo(id)?;
        self.open_audit(&c);
        let out = write_op(self.run.clone(), &c, &self.cx.session.user, &*self.cx.audit, op);
        self.forget_local();
        out
    }

    /// F-SDK-2104: the write on a thread, so a slow disk never holds the screen. The first ask starts it and answers `Loading`; the asks that follow (the
    /// app asks again on every beat with the same op) answer `Loading` until it ends, then the sentence once; the next ask of the same op is a new write.
    /// Another op while one is on its way is refused in words. `cancel_reads` stops waiting (git finishes what it started: nothing is undone).
    fn run_load(&mut self, id: &str, op: &sdk::GitOp) -> Load<String> {
        let key = format!("{id}|{op:?}");
        if let Some((k, job)) = &self.write {
            if *k != key {
                return Load::Failed("Another change is still being written; wait for it to finish.".into());
            }
            return match job.take() {
                None => Load::Loading,
                Some(r) => {
                    self.write = None;
                    self.forget_local();
                    match r {
                        Ok(t) => Load::Ready(t),
                        Err(e) => Load::Failed(e),
                    }
                }
            };
        }
        let c = match self.repo(id) {
            Ok((c, _)) => c,
            Err(e) => return Load::Failed(e),
        };
        self.open_audit(&c);
        let (run, user, audit, op) = (self.run.clone(), self.cx.session.user.clone(), self.cx.audit.clone(), op.clone());
        self.write = Some((key, Job::spawn(move || write_op(run, &c, &user, &*audit, &op))));
        Load::Loading
    }

    fn branches(&mut self, id: &str) -> Result<Vec<sdk::BranchRow>, String> {
        let (_, r) = self.repo(id)?;
        let current = r.branch().unwrap_or_default();
        let v = RepoReader::branches(&r).map_err(say)?;
        Ok(v.into_iter().map(|b| sdk::BranchRow { current: b.name == current, name: b.name, default: b.default, sha: b.sha, subject: b.subject, when: b.when }).collect())
    }

    fn unstaged_diff(&mut self, id: &str, path: &str) -> Result<sdk::Diff, String> {
        let (_, r) = self.repo(id)?;
        let raw = r.diff_unstaged_text(path).map_err(say)?;
        Ok(sdk::parse_unified(&raw))
    }

    // ---- reads that do not hold the screen
    fn clones_load(&mut self) -> Load<Vec<sdk::CloneInfo>> {
        if let Err(e) = self.signed_in() {
            return Load::Failed(e);
        }
        let (root, _, extra) = self.roots();
        let run = self.run.clone();
        match self.c_clones.get("clones", move || Ok(gb::find_clones(&run, &root, &extra))) {
            None => Load::Loading,
            Some(Ok(v)) => {
                self.known = v;
                Load::Ready(Self::list_of(&self.known))
            }
            Some(Err(e)) => Load::Failed(e),
        }
    }

    fn working_load(&mut self, id: &str) -> Load<sdk::Working> {
        let (c, r) = match self.repo(id) {
            Ok(x) => x,
            Err(e) => return Load::Failed(e),
        };
        self.open_audit(&c);
        let (run, dir, tmp) = (self.run.clone(), c.dir.clone(), std::env::temp_dir());
        drop(r);
        match self.c_work.get(id, move || working_of(&LocalRepo::new(run, &dir, &tmp))) {
            None => Load::Loading,
            Some(Ok(v)) => Load::Ready(v),
            Some(Err(e)) => Load::Failed(e),
        }
    }

    fn log_load(&mut self, id: &str, skip: usize, n: usize) -> Load<(Vec<sdk::Commit>, bool)> {
        let (c, _) = match self.repo(id) {
            Ok(x) => x,
            Err(e) => return Load::Failed(e),
        };
        let (run, dir, tmp) = (self.run.clone(), c.dir.clone(), std::env::temp_dir());
        let key = format!("{id}|{skip}|{n}");
        match self.c_log.get(&key, move || LocalRepo::new(run, &dir, &tmp).commits_page("HEAD", skip, n).map(|(v, more)| (v.into_iter().map(commit_of).collect(), more)).map_err(say)) {
            None => Load::Loading,
            Some(Ok(v)) => Load::Ready(v),
            Some(Err(e)) => Load::Failed(e),
        }
    }

    fn cancel_reads(&mut self) {
        self.write = None;
        self.forget_local();
    }

    // ---- the jobs that need the network
    fn address_plan(&mut self, ask: &sdk::AddressAsk) -> Result<sdk::AddressPlan, String> {
        let (root, fb, _) = self.roots();
        address_plan_of(&self.cx, &root, fb.as_deref(), ask)
    }

    fn open_as_workspace(&mut self, folder: &str) -> Result<String, String> {
        if folder.is_empty() || folder.contains(['/', '\\']) || folder.starts_with('.') {
            return Err(format!("`{folder}` is not a folder name"));
        }
        let (root, _, _) = self.roots();
        let dir = std::fs::canonicalize(root.join(folder)).map_err(|_| "That repository is not on this computer any more.".to_string())?;
        let root_real = std::fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
        if dir == root_real || !dir.starts_with(&root_real) {
            return Err("Only a repository of the Repositories folder can be opened as an AI IDE workspace from here.".into());
        }
        let port = CxPort(&self.cx);
        if iyakki_tile_git::GitPort::workspace_find(&port, &dir).is_some() {
            return Ok(format!("{folder} is already an AI IDE workspace."));
        }
        iyakki_tile_git::GitPort::workspace_add(&port, folder, &dir)?;
        self.cx.audit.record(&self.cx.session.user, "ide.workspace.add", folder);
        Ok(format!("{folder} is an AI IDE workspace now. Open the AI IDE to work in it."))
    }

    fn plan_net(&mut self, id: &str, op: &sdk::NetOp) -> Result<sdk::GitPlan, String> {
        if let sdk::NetOp::Clone { host, full, submodules } = op {
            return self.net_clone_card(host, full, *submodules);
        }
        let (c, r) = self.repo(id)?;
        let Some(remote) = r.origin() else { return Err(format!("{} has no origin to {}.", c.name, if matches!(op, sdk::NetOp::Push) { "push to" } else { "fetch from" })) };
        let w = working_of(&r)?;
        let info = sdk::CloneInfo { id: id.to_string(), name: c.name.clone(), remote, branch: c.branch.clone() };
        sdk::net_card(&info, &w, op)
    }

    fn start_net(&mut self, id: &str, op: &sdk::NetOp) -> Result<(), String> {
        self.tick_gone();
        if self.job.as_mut().is_some_and(|j| {
            j.batch.tick();
            j.batch.pending()
        }) {
            return Err("Something is still running here; wait for it to finish.".into());
        }
        self.job = None;
        self.last = None;
        let cx = self.cx.clone();
        let port = CxPort(&cx);
        let (root, fb, _) = self.roots();
        let user = cx.session.user.clone();
        let errs = |e: Vec<(usize, String)>| e.into_iter().take(3).map(|x| x.1).collect::<Vec<_>>().join("   ");
        let (batch, label, dir): (Box<dyn Batch>, String, PathBuf) = match op {
            sdk::NetOp::CloneAddress(a) => {
                let p = address_plan_of(&cx, &root, fb.as_deref(), a)?;
                if !p.key_ok {
                    return Err(p.key);
                }
                iyakki_tile_git::GitPort::ensure_repos_root(&port, &root).map_err(|e| format!("The Repositories folder {} could not be made: {e}", root.display()))?;
                let spec = CloneSpec { url: a.url.trim().to_string(), branch: a.branch.trim().to_string(), depth: a.depth, folder: a.folder.trim().to_string(), submodules: a.submodules };
                let setup = JobSetup { root: &root, name: "Repositories", extra_write: fb.as_deref(), tools: None, probe: None };
                let b = iyakki_tile_git::GitPort::plan_clone(&port, setup, &[spec]).map_err(errs)?;
                cx.audit.record(&user, "git.clone.start", &format!("1 repositories into Repositories{}", if a.submodules { " with submodules" } else { "" }));
                let name = b.items().first().map(|i| i.folder.clone()).unwrap_or_default();
                (b, p.folder.clone(), root.join(name))
            }
            sdk::NetOp::Clone { host, full, submodules } => {
                self.net_clone_card(host, full, *submodules)?;
                let conns = iyakki_tile_git::GitPort::conns(&port);
                let c = conns.get(host).ok_or("There is no such connection.")?;
                iyakki_tile_git::GitPort::ensure_repos_root(&port, &root).map_err(|e| format!("The Repositories folder {} could not be made: {e}", root.display()))?;
                let spec = CloneSpec { url: c.remote_for(full), branch: String::new(), depth: 0, folder: String::new(), submodules: *submodules };
                let setup = JobSetup { root: &root, name: "Repositories", extra_write: fb.as_deref(), tools: None, probe: None };
                let b = iyakki_tile_git::GitPort::plan_clone(&port, setup, &[spec]).map_err(errs)?;
                cx.audit.record(&user, "git.clone.start", &format!("1 repositories into Repositories{}", if *submodules { " with submodules" } else { "" }));
                let name = b.items().first().map(|i| i.folder.clone()).unwrap_or_default();
                (b, format!("{full} from {}", c.name), root.join(name))
            }
            _ => {
                // the same card rules as the person saw, against what the clone looks like now
                self.plan_net(id, op)?;
                let (c, r) = self.repo(id)?;
                let Some(remote) = r.origin() else { return Err(format!("{} has no origin.", c.name)) };
                let setup = JobSetup { root: &c.dir, name: &c.name, extra_write: fb.as_deref(), tools: None, probe: None };
                let b = match op {
                    sdk::NetOp::Fetch | sdk::NetOp::Pull => {
                        let o = if matches!(op, sdk::NetOp::Fetch) { Op::Fetch } else { Op::Pull };
                        let entry = RepoEntry { url: remote, path: ".".into(), ..Default::default() };
                        let b = iyakki_tile_git::GitPort::plan_update(&port, setup, &[entry], o).map_err(errs)?;
                        cx.audit.record(&user, &format!("git.{}.start", o.verb()), &format!("1 repositories in {}", c.name));
                        b
                    }
                    _ => {
                        let st = r.status().map_err(say)?;
                        let b = iyakki_tile_git::GitPort::plan_push(&port, setup, &remote, ".", &st.branch).map_err(errs)?;
                        cx.audit.record(&user, "git.push", &format!("{} {}", iyakki_git_model::gitconn::host_of(&remote), c.name));
                        b
                    }
                };
                (b, c.name.clone(), c.dir.clone())
            }
        };
        self.job = Some(Run { batch, op: op.clone(), title: Self::net_title(op, &label), label, dir });
        Ok(())
    }

    fn job(&mut self) -> sdk::JobState {
        self.tick_gone();
        let Some(r) = self.job.as_mut() else { return self.last.clone().unwrap_or(sdk::JobState::Idle) };
        r.batch.tick();
        if r.batch.phase() == Phase::Confirm {
            if let Some(p) = r.batch.prompts().first().cloned() {
                return sdk::JobState::HostKey(sdk::HostAsk { host: p.host, port: p.port, fingerprints: p.keys.iter().map(|k| format!("{}  {}", k.kind, k.fingerprint())).collect() });
            }
        }
        if r.batch.pending() {
            let lines: Vec<String> = r.batch.items().iter().rev().take(JOB_LINES).rev().map(|i| if i.last.is_empty() { i.title() } else { format!("{}: {}", i.title(), i.last) }).collect();
            return sdk::JobState::Running { title: r.title.clone(), lines };
        }
        let failed = r.batch.failed() > 0;
        let why = r.batch.items().iter().find_map(|i| if let ItemState::Failed(m) = &i.state { Some(m.clone()) } else { None }).unwrap_or_default();
        let (op, label, dir, title) = (r.op.clone(), r.label.clone(), r.dir.clone(), r.title.clone());
        let result = if failed {
            Err(format!("The {} of {label} failed: {}", op.verb(), if why.is_empty() { "git said nothing".to_string() } else { why }))
        } else {
            Ok(match op {
                sdk::NetOp::Clone { .. } | sdk::NetOp::CloneAddress(_) => format!("Cloned {label} into {}.", dir.display()),
                sdk::NetOp::Fetch => format!("Fetched {label}."),
                sdk::NetOp::Pull => format!("Pulled {label}."),
                sdk::NetOp::Push => format!("Pushed {label}."),
            })
        };
        self.job = None;
        self.forget_local();
        let done = sdk::JobState::Done { title, result };
        self.last = Some(done.clone());
        done
    }

    fn decide_host(&mut self, trust: bool) {
        let Some(r) = self.job.as_mut() else { return };
        let Some(p) = r.batch.prompts().first().cloned() else { return };
        if trust {
            if let Err(e) = r.batch.trust_host(&p.host, p.port) {
                self.last = Some(sdk::JobState::Done { title: r.title.clone(), result: Err(e) });
                self.job = None;
            }
        } else {
            r.batch.refuse_host(&p.host, p.port);
        }
    }

    fn cancel_job(&mut self) -> String {
        match self.job.take() {
            Some(r) => {
                self.gone.push(r.batch);
                "You stopped waiting. What git had already started may finish in the background.".into()
            }
            None => String::new(),
        }
    }

    // ---- the hosts
    fn hosts(&mut self) -> Vec<sdk::HostRow> {
        let conns = iyakki_tile_git::GitPort::conns(&CxPort(&self.cx));
        conns
            .list()
            .into_iter()
            .map(|c| sdk::HostRow {
                id: c.id.clone(),
                name: c.name.clone(),
                kind: c.kind.label().to_string(),
                host: c.host(),
                auth: if c.has_token() { format!("{}, token in the vault", c.auth_label()) } else { c.auth_label() },
                tested: c.last_test.as_ref().map(|t| t.ok),
                test_note: c.last_test.as_ref().map(|t| t.text.clone()).unwrap_or_default(),
                browsable: c.kind.has_api(),
            })
            .collect()
    }

    fn host_repos(&mut self, host: &str, page: usize) -> Load<sdk::RepoPage> {
        let b = self.browser(host);
        let key = format!("{host}|{page}");
        Self::host_read(&mut self.c_repos, key, b, move |b| {
            let p = b.repos(page).map_err(say)?;
            Ok(sdk::RepoPage {
                more: p.more,
                rows: p
                    .items
                    .into_iter()
                    .map(|r| sdk::RepoRow { full_name: r.full_name, description: r.description, default_branch: r.default_branch, private: r.private, updated: r.updated, stars: r.stars, license: r.license, archived: r.archived, fork: r.fork, size_kb: r.size_kb, ssh_url: r.ssh_url, clone_url: r.https_url, web_url: r.web_url })
                    .collect(),
            })
        })
    }

    fn repo_dir(&mut self, host: &str, full: &str, rf: &str, path: &str) -> Load<Vec<sdk::FileRow>> {
        self.audit_repo(host, full);
        let b = self.browser(host);
        let (full, rf, path2) = (full.to_string(), rf.to_string(), path.to_string());
        let key = format!("{host}|{full}|{rf}|{path}");
        Self::host_read(&mut self.c_dir, key, b, move |b| {
            let d = b.repo(&full).dir(&rf, &path2).map_err(say)?;
            Ok(d.entries.into_iter().map(|e| sdk::FileRow { dir: e.kind == gb::EntryKind::Dir, name: e.name, path: e.path, size: e.size }).collect())
        })
    }

    fn repo_file(&mut self, host: &str, full: &str, rf: &str, path: &str, size: u64) -> Load<sdk::FileView> {
        let b = self.browser(host);
        let (full, rf, path2) = (full.to_string(), rf.to_string(), path.to_string());
        let key = format!("{host}|{full}|{rf}|{path}");
        Self::host_read(&mut self.c_file, key, b, move |b| {
            let d = b.repo(&full).file(&rf, &path2, size).map_err(say)?;
            if d.too_big {
                return Ok(sdk::FileView::TooBig(d.size));
            }
            let name = path2.rsplit('/').next().unwrap_or(&path2).to_string();
            Ok(match gb::classify(&name, &d.bytes) {
                gb::Content::Text(t) => sdk::FileView::Text(t.lines().take(MAX_FILE_LINES).map(String::from).collect()),
                // F-SDK-7484: a picture is decoded here (the app holds no decoder) to pixels no larger than the SDK's image limit; bytes it cannot read stay "a picture" with its size
                gb::Content::Image => match iyakki_picdecode::lesson::flat_within(&d.bytes, 512.0, 512) {
                    Ok(f) => {
                        let img = iyakki_ui_sdk::canvas::Image { format: iyakki_ui_sdk::canvas::ImageFormat::Rgba, width: f.width, height: f.height, seq: 1, data: std::sync::Arc::new(f.rgba) };
                        match img.check() {
                            Ok(()) => sdk::FileView::Picture { pic: sdk::Pic(img), size: d.size.max(d.bytes.len() as u64), original: f.original },
                            Err(_) => sdk::FileView::Binary { what: "a picture".into(), size: d.size.max(d.bytes.len() as u64) },
                        }
                    }
                    Err(_) => sdk::FileView::Binary { what: "a picture".into(), size: d.size.max(d.bytes.len() as u64) },
                },
                gb::Content::Binary(what) => sdk::FileView::Binary { what, size: d.size.max(d.bytes.len() as u64) },
            })
        })
    }

    /// F-SDK-9975a: the picture a README shows, when it is a file of the same repository: the path is worked out inside the repository ([`readme_picture_path`]: never above its root), the file is read
    /// through the host's API with the connection's own token (the network policy is asked first, as for every read of a host) and decoded here to pixels within the SDK's image limit. A web address is
    /// NOT fetched: the host's reader answers text only and no binary-safe, https-only, public-host-only fetch exists yet ([`readme_web_address_ok`] is its rule; F-SDK-9975b), so it stays "the picture's
    /// words". It reads at most [`MAX_PICTURE_BYTES`] and says nothing it did not read. One audit line names the host connection, the repository and the path, never the bytes.
    fn readme_picture(&mut self, host: &str, full: &str, readme: &str, address: &str) -> Option<iyakki_ui_sdk::canvas::Image> {
        if address.trim().to_ascii_lowercase().starts_with("https://") {
            return self.web_picture_start(host, address);
        }
        let path = readme_picture_path(readme, address)?;
        // F-SDK-9975c: the read of the file runs on a thread: the first ask starts it and says none (the app asks again while `readme_picture_busy`), so a slow host never holds the open call
        let b = self.browser(host).ok()?;
        let key = format!("{host}|{full}|{path}");
        self.pic_keys.insert(address.trim().to_string(), key.clone());
        let first = !self.c_filepics.map.contains_key(&key);
        let full2 = full.to_string();
        let got = self
            .c_filepics
            .get(&key, move || {
                let d = b.repo(&full2).file("", &path, 0).ok()?;
                if d.too_big || d.bytes.is_empty() || d.bytes.len() > MAX_PICTURE_BYTES {
                    return None;
                }
                let f = iyakki_picdecode::lesson::flat_within(&d.bytes, 512.0, 512).ok()?;
                let img = iyakki_ui_sdk::canvas::Image { format: iyakki_ui_sdk::canvas::ImageFormat::Rgba, width: f.width, height: f.height, seq: 1, data: std::sync::Arc::new(f.rgba) };
                img.check().ok()?;
                Some(img)
            })
            .flatten();
        if first {
            // one audit line when the read starts: the connection, the repository and the path, never the bytes
            let name = iyakki_tile_git::GitPort::conns(&CxPort(&self.cx)).get(host).map(|c| c.name).unwrap_or_else(|| host.to_string());
            let path = readme_picture_path(readme, address).unwrap_or_default();
            self.cx.audit.record(&self.cx.session.user, "git.readme.picture", &format!("{name} {full} {path}"));
        }
        got
    }

    fn readme_picture_busy(&mut self, address: &str) -> bool {
        let a = address.trim();
        if let Some(k) = self.pic_keys.get(a).cloned() {
            if self.c_filepics.busy(&k) {
                return true;
            }
        }
        self.c_pics.busy(a)
    }

    fn repo_refs(&mut self, host: &str, full: &str) -> Load<sdk::Refs> {
        let b = self.browser(host);
        let full2 = full.to_string();
        let key = format!("{host}|{full}");
        Self::host_read(&mut self.c_refs, key, b, move |b| {
            let r = b.repo(&full2);
            let to = |x: gb::RefInfo| sdk::RefRow { name: x.name, sha: x.sha, subject: x.subject, default: x.default, when: x.when };
            let branches = r.branches().map_err(say)?.into_iter().map(to).collect();
            let tags = r.tags().map_err(say)?.into_iter().map(to).collect();
            Ok(sdk::Refs { branches, tags })
        })
    }

    fn repo_issues(&mut self, host: &str, full: &str, pulls: bool) -> Load<Vec<sdk::IssueRow>> {
        let b = self.browser(host);
        let full2 = full.to_string();
        let key = format!("{host}|{full}|{pulls}");
        Self::host_read(&mut self.c_issues, key, b, move |b| {
            let v = b.repo(&full2).issues(pulls).map_err(say)?;
            Ok(v.into_iter().map(|i| sdk::IssueRow { number: i.number, title: i.title, state: i.state, author: i.author, when: i.when, labels: i.labels, body: i.body, pr: i.pr, comments: i.comments }).collect())
        })
    }

    /// A later page of the issues or the pull requests (F-SDK-7484), read the same way as the first (the connection's token stays in the core).
    fn repo_issues_more(&mut self, host: &str, full: &str, pulls: bool, page: usize) -> Load<Vec<sdk::IssueRow>> {
        let b = self.browser(host);
        let full2 = full.to_string();
        let key = format!("{host}|{full}|{pulls}|{page}");
        Self::host_read(&mut self.c_issues, key, b, move |b| {
            let v = b.repo(&full2).issues_page(pulls, page).map_err(say)?;
            Ok(v.into_iter().map(|i| sdk::IssueRow { number: i.number, title: i.title, state: i.state, author: i.author, when: i.when, labels: i.labels, body: i.body, pr: i.pr, comments: i.comments }).collect())
        })
    }

    /// The comments of one issue, read from the host through the connection's token (the token never leaves the core), oldest first (F-SDK-7484).
    fn repo_issue_comments(&mut self, host: &str, full: &str, number: u64) -> Load<Vec<sdk::CommentRow>> {
        let b = self.browser(host);
        let full2 = full.to_string();
        let key = format!("{host}|{full}|{number}");
        Self::host_read(&mut self.c_comments, key, b, move |b| {
            let v = b.repo(&full2).issue_comments(number).map_err(say)?;
            Ok(v.into_iter().map(|c| sdk::CommentRow { author: c.author, when: c.when, body: c.body }).collect())
        })
    }
}

fn files(n: usize) -> String {
    format!("{n} file{}", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::tests::cx_with_admin_store;
    use iyakki_k8s_model::wsexec::FakeRunner;

    fn cx_with_clones(tag: &str) -> (AppCx, PathBuf) {
        let mut cx = cx_with_admin_store(tag);
        cx.session.user = "amy".into();
        let (root, _) = iyakki_tile_git::GitPort::default_repos_root(&CxPort(&cx));
        for name in ["zeta", "alpha"] {
            std::fs::create_dir_all(root.join(name).join(".git")).unwrap();
        }
        (cx, root)
    }

    fn runner() -> Arc<FakeRunner> {
        let r = FakeRunner::new(&["git"]);
        r.answer("symbolic-ref --short -q HEAD", "main\n");
        r.answer("remote get-url origin", "https://user:secret@git.example.org/team/alpha.git\n");
        r.answer("status --porcelain=v2 --branch", "# branch.oid abc\n# branch.head main\n# branch.upstream origin/main\n# branch.ab +2 -1\n1 .M N... 100644 100644 100644 aaa bbb src/main.rs\n? notes.txt\n");
        r.answer("log --skip=0 -n4", "aaaaaaaa\u{1f}Amy\u{1f}1791335444\u{1f}Fix the thing\n\nBecause.\u{1e}bbbbbbbb\u{1f}Ben\u{1f}1791335000\u{1f}Start\u{1e}cccccccc\u{1f}Ben\u{1f}1791334000\u{1f}Older\u{1e}dddddddd\u{1f}Ben\u{1f}1791333000\u{1f}Oldest\u{1e}");
        r.answer("diff HEAD", "diff --git a/src/main.rs b/src/main.rs\n--- a/src/main.rs\n+++ b/src/main.rs\n@@ -1 +1,2 @@\n keep\n+added\n");
        Arc::new(r)
    }

    #[test]
    fn the_port_lists_the_clones_with_no_credential_in_the_address_and_reads_status_log_and_diff() {
        let (cx, _) = cx_with_clones("git-sdk-port");
        let fake = runner();
        let mut p = CoreGitPort::with_runner(&cx, fake.clone());
        let list = p.clones().unwrap();
        assert_eq!(list.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["alpha", "zeta"]);
        assert_eq!(list[0].branch, "main");
        assert!(!list[0].remote.contains("secret") && list[0].remote.contains("git.example.org"), "{}", list[0].remote);
        let id = list[0].id.clone();
        let w = p.working(&id).unwrap();
        assert_eq!((w.branch.as_str(), w.upstream.as_str(), w.ahead, w.behind, w.changes.len()), ("main", "origin/main", 2, 1, 2));
        assert!(w.changes.iter().any(|c| c.path == "src/main.rs" && c.kind == sdk::ChangeKind::Modified && c.unstaged && !c.staged));
        assert!(w.changes.iter().any(|c| c.path == "notes.txt" && c.kind == sdk::ChangeKind::Untracked));
        let (commits, more) = p.log(&id, 0, 3).unwrap();
        assert_eq!((commits.len(), more), (3, true));
        assert_eq!((commits[0].author.as_str(), commits[0].subject().as_str()), ("Amy", "Fix the thing"));
        let d = p.change_diff(&id, "src/main.rs").unwrap();
        assert_eq!((d.files.len(), d.files[0].added, d.files[0].name.as_str()), (1, 1, "src/main.rs"));
        // every git call was a read
        for l in fake.lines() {
            let verb = ["status", "log", "diff", "symbolic-ref", "remote get-url", "show", "rev-parse", "cat-file", "for-each-ref"].iter().any(|v| l.contains(v));
            assert!(verb, "{l}");
            assert!(!["commit", "push", "pull", "fetch", "checkout", "reset", "add ", "clean"].iter().any(|w| l.contains(&format!(" {w}"))), "{l}");
        }
    }

    #[test]
    fn an_id_the_port_did_not_give_is_refused_and_opening_is_audited_once_by_name() {
        let (cx, _) = cx_with_clones("git-sdk-ids");
        let mut p = CoreGitPort::with_runner(&cx, runner());
        assert!(p.working("/etc").is_err() && p.log("/", 0, 5).is_err() && p.change_diff("../..", "x").is_err(), "before any listing nothing is known");
        let id = p.clones().unwrap()[0].id.clone();
        for bad in ["/etc", "/", &format!("{id}/..")] {
            assert_eq!(p.working(bad).unwrap_err(), "That repository is not on this computer any more.");
        }
        p.working(&id).unwrap();
        p.working(&id).unwrap();
        let opened = cx.audit.recent(50).iter().filter(|a| a.contains("git.browse.open") && a.contains("local alpha")).count();
        assert_eq!(opened, 1, "a second read of the same clone is not a second open");
    }

    fn staged_runner() -> Arc<FakeRunner> {
        let r = FakeRunner::new(&["git"]);
        r.answer("symbolic-ref --short -q HEAD", "main\n");
        r.answer("remote get-url origin", "https://git.example.org/team/alpha.git\n");
        r.answer("status --porcelain=v2 --branch", "# branch.oid abc\n# branch.head main\n# branch.upstream origin/main\n# branch.ab +0 -0\n1 M. N... 100644 100644 100644 aaa bbb src/main.rs\n1 .M N... 100644 100644 100644 aaa bbb docs/a.md\n");
        r.answer("add -A", "");
        r.answer("restore --staged", "");
        r.answer("rev-parse --short HEAD", "abc1234\n");
        r.answer("commit", "");
        Arc::new(r)
    }

    #[test]
    fn stage_unstage_and_commit_run_what_the_card_said_with_no_hook_no_push_and_an_audit_line_each() {
        use sdk::GitOp;
        let (cx, _) = cx_with_clones("git-sdk-writes");
        let fake = staged_runner();
        let mut p = CoreGitPort::with_runner(&cx, fake.clone());
        let id = p.clones().unwrap()[0].id.clone();
        // a plan runs nothing that writes
        let card = p.plan(&id, &GitOp::Commit("Fix it".into())).unwrap();
        assert!(card.text().contains("Commit 1 file on main") && card.text().contains("M  src/main.rs"), "{}", card.text());
        assert!(fake.lines().iter().all(|l| !l.contains(" add ") && !l.contains(" commit ")), "planning writes nothing");
        assert_eq!(p.run(&id, &GitOp::Stage(vec!["docs/a.md".into()])).unwrap(), "Staged 1 file.");
        assert_eq!(p.run(&id, &GitOp::Unstage(vec!["src/main.rs".into()])).unwrap(), "Unstaged 1 file.");
        assert_eq!(p.run(&id, &GitOp::Commit("Fix it".into())).unwrap(), "Committed abc1234 on main.");
        let lines = fake.lines();
        assert!(lines.iter().any(|l| l.ends_with("add -A -- docs/a.md")) && lines.iter().any(|l| l.ends_with("restore --staged -- src/main.rs")));
        let c = lines.iter().find(|l| l.contains(" commit ")).unwrap();
        assert!(c.contains("core.hooksPath=/dev/null") && c.contains("--no-verify") && c.ends_with("-m Fix it"), "{c}");
        assert!(!lines.iter().any(|l| ["push", "pull", "fetch", "checkout", "reset", "clean"].iter().any(|w| l.contains(&format!(" {w} ")))), "{lines:?}");
        let audit = cx.audit.recent(50);
        for want in ["git.stage local alpha 1 file", "git.unstage local alpha 1 file", "git.commit local alpha 1 file"] {
            assert!(audit.iter().any(|a| a.contains(want)), "{want} in {audit:?}");
        }
    }

    // F-SDK-2104: the shell port runs a write on a thread (`run_load`), so a slow disk never holds the screen. To remove: delete this test,
    // `run_load`/`write_op` in the port and the `write` field (the port then keeps the trait's default, which runs on the drawing thread).
    #[test]
    fn the_shell_port_writes_on_a_thread_says_loading_then_the_sentence_audits_once_and_never_answers_a_second_write_with_the_first_ones_answer() {
        use sdk::GitOp;
        let (cx, _) = cx_with_clones("git-sdk-run-load");
        let fake = staged_runner();
        let mut p = CoreGitPort::with_runner(&cx, fake.clone());
        let id = p.clones().unwrap()[0].id.clone();
        let stage = GitOp::Stage(vec!["docs/a.md".into()]);
        let settle = |p: &mut CoreGitPort, op: &GitOp| -> Load<String> {
            let mut last = Load::Loading;
            iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || {
                last = p.run_load(&id, op);
                !matches!(last, Load::Loading)
            });
            last
        };
        assert!(matches!(p.run_load(&id, &stage), Load::Loading), "the first ask only starts the write");
        let mut got = Load::Loading;
        iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || {
            got = p.run_load(&id, &stage);
            !matches!(got, Load::Loading)
        });
        assert!(matches!(&got, Load::Ready(t) if t == "Staged 1 file."), "{got:?}");
        assert_eq!(cx.audit.recent(50).iter().filter(|a| a.contains("git.stage local alpha 1 file")).count(), 1, "one audit line for one write");
        // the same op asked again is a NEW write, not the old answer
        assert!(matches!(p.run_load(&id, &stage), Load::Loading));
        assert!(matches!(settle(&mut p, &stage), Load::Ready(_)));
        assert_eq!(fake.lines().iter().filter(|l| l.ends_with("add -A -- docs/a.md")).count(), 2);
        // a refusal is said in words, not left loading
        let gone = p.run_load("/not/a/clone", &stage);
        assert!(matches!(gone, Load::Failed(ref e) if e.contains("not on this computer")), "{gone:?}");
    }

    #[test]
    fn a_write_that_the_card_would_refuse_never_reaches_the_git_program_and_git_s_own_complaint_is_said() {
        use sdk::GitOp;
        let (cx, _) = cx_with_clones("git-sdk-refuse");
        let fake = staged_runner();
        let mut p = CoreGitPort::with_runner(&cx, fake.clone());
        let id = p.clones().unwrap()[0].id.clone();
        assert!(p.run(&id, &GitOp::Stage(vec!["../etc/passwd".into()])).is_err());
        assert!(p.run(&id, &GitOp::Stage(vec!["src/main.rs".into()])).unwrap_err().contains("already staged"));
        assert!(p.run("/etc", &GitOp::StageAll).is_err());
        assert!(p.run(&id, &GitOp::Commit("  ".into())).is_err());
        assert!(fake.lines().iter().all(|l| !l.contains(" add ") && !l.contains(" commit ") && !l.contains(" restore ")), "{:?}", fake.lines());
        // identity not set up: git's answer with what to do
        let r = FakeRunner::new(&["git"]);
        r.answer("symbolic-ref --short -q HEAD", "main\n");
        r.answer("status --porcelain=v2 --branch", "# branch.head main\n1 M. N... 100644 100644 100644 aaa bbb a.txt\n");
        r.fail("commit", 128, "Author identity unknown\n*** Please tell me who you are.");
        let mut p = CoreGitPort::with_runner(&cx, Arc::new(r));
        let id = p.clones().unwrap()[0].id.clone();
        let e = p.run(&id, &GitOp::Commit("x".into())).unwrap_err();
        assert!(e.contains("Author identity unknown") && e.contains("user.name"), "{e}");
    }

    #[test]
    fn the_app_and_the_assistant_put_the_same_card_in_front_of_the_person_for_the_same_clone() {
        use iyakki_agent::gitwrite::{write_plan, WriteOp};
        use sdk::GitOp;
        let kinds = [gb::ChangeKind::Modified, gb::ChangeKind::Untracked, gb::ChangeKind::Deleted, gb::ChangeKind::Conflicted, gb::ChangeKind::Added];
        let mk = |branch: &str, rows: &[(usize, bool, bool)], more: usize| {
            let ch = |i: usize, st: bool, un: bool| (format!("dir/file{i}.rs"), kinds[i % kinds.len()], st, un);
            let model = gb::Working {
                status: iyakki_git_model::gitjobs::RepoStatus { branch: branch.into(), ..Default::default() },
                changes: rows.iter().map(|&(i, st, un)| { let (path, kind, staged, unstaged) = ch(i, st, un); gb::Change { path, from: String::new(), kind, staged, unstaged } }).collect(),
                more,
            };
            let app = sdk::Working { branch: branch.into(), changes: rows.iter().map(|&(i, st, un)| { let (path, kind, staged, unstaged) = ch(i, st, un); sdk::Change { path, kind: kind_of(kind), staged, unstaged } }).collect(), more, ..sdk::Working::default() };
            (model, app)
        };
        let scenes = [
            mk("main", &[(0, true, false), (1, false, true), (2, true, true)], 0),
            mk("main", &(0..20).map(|i| (i % 3, true, false)).enumerate().map(|(n, (_, a, b))| (n * 5 + 1, a, b)).collect::<Vec<_>>(), 0),
            mk("main", &[(0, false, true), (3, false, true)], 0),
            mk("", &[(0, true, false)], 0),
            mk("main", &[(0, false, true)], 4),
        ];
        let mut cards = 0;
        for (model, app) in &scenes {
            let paths: Vec<String> = app.changes.iter().map(|c| c.path.clone()).collect();
            let ops = [(WriteOp::StageAll, GitOp::StageAll), (WriteOp::Stage(paths.iter().take(2).cloned().collect()), GitOp::Stage(paths.iter().take(2).cloned().collect())), (WriteOp::Unstage(paths.iter().take(1).cloned().collect()), GitOp::Unstage(paths.iter().take(1).cloned().collect())), (WriteOp::Commit("Fix it\n\nmore".into()), GitOp::Commit("Fix it\n\nmore".into())), (WriteOp::Commit("  ".into()), GitOp::Commit("  ".into()))];
            for (a, s) in ops {
                match (write_plan(model, &a), sdk::plan_for(app, &s)) {
                    (Ok((title, body)), Ok(plan)) => {
                        assert_eq!(title, plan.title, "{a:?}");
                        assert_eq!(body, plan.lines[1..], "{a:?}");
                        cards += 1;
                    }
                    (Err(x), Err(y)) => assert_eq!(x, y, "{a:?}"),
                    (x, y) => panic!("{a:?}: the assistant says {x:?}, the app says {y:?}"),
                }
            }
        }
        assert!(cards >= 6, "the comparison must have compared real cards, not only refusals");
    }

    #[test]
    fn no_git_program_is_said_in_words_not_as_an_empty_list() {
        let (cx, _) = cx_with_clones("git-sdk-nogit");
        let mut p = CoreGitPort::with_runner(&cx, Arc::new(FakeRunner::new(&[])));
        let id = p.clones().unwrap()[0].id.clone();
        let e = p.working(&id).unwrap_err();
        assert!(!e.is_empty(), "{e}");
    }

    #[test]
    fn the_tile_is_the_git_tile_in_name_and_icon_and_lists_the_real_clones_folder() {
        use crate::apps::sdk_apps::GitSdkTile;
        use crate::apps::App;
        use crate::gfx::Gfx;
        use crate::ui::R;
        let (cx, _) = cx_with_clones("git-sdk-tile");
        let mut t = GitSdkTile::new();
        assert_eq!((App::title(&t), App::accent(&t)), ("GIT", iyakki_tile_git::ACCENT));
        assert_eq!(std::mem::discriminant(&App::icon(&t)), std::mem::discriminant(&crate::gfx::Icon::Git));
        let mut g = Gfx::new(1280, 720);
        // the clones are read on a thread: the first frame says so, a few heartbeats bring them
        let t0 = std::time::Instant::now();
        let mut i = 0;
        while t.app().clone_names().is_empty() && t0.elapsed() < std::time::Duration::from_secs(30) {
            t.render(&mut g, R { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 }, 1.0, &cx, i);
            t.handle(&crate::ui::Event::Tick, &cx);
            i += 1;
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        t.render(&mut g, R { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 }, 1.0, &cx, i);
        assert_eq!(t.app().clone_names(), ["alpha", "zeta"]);
    }

    #[test]
    fn the_git_screen_on_the_sdk_opens_by_default_and_the_usual_one_when_the_person_went_back() {
        use crate::apps::sdk_apps::{chosen, set_chosen, tile_for};
        use iyakki_sec::policy::App as P;
        let mut cx = cx_with_admin_store("git-sdk-choice");
        cx.session.user = "amy".into();
        let core = std::sync::Arc::new(iyakki_core_fake::FakeCore::new());
        cx.core = core.clone();
        // owner 2026-12-16: the new screens are the default (before: the usual screen was, and the person chose the new ones)
        assert!(chosen(&cx, "git"), "the new screens are the default");
        assert_eq!(tile_for(&cx, P::Git).map(|t| t.title()), Some("GIT"));
        assert_eq!(tile_for(&cx, P::Git).unwrap().hint(), iyakki_app_git::HINT);
        set_chosen(&*core, "amy", "git", false).unwrap();
        assert!(!chosen(&cx, "git") && tile_for(&cx, P::Git).is_none(), "going back opens the usual screen");
        set_chosen(&*core, "amy", "git", true).unwrap();
        assert_eq!(tile_for(&cx, P::Git).map(|t| t.title()), Some("GIT"));
    }
}

#[cfg(test)]
#[path = "git_sdk_more_tests.rs"]
mod more_tests;
