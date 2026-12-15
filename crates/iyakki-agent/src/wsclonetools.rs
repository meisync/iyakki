//! The assistant's tools for the clones of one AI IDE workspace (D-WS-CLONES-1210). A workspace holds a list of clones (`repos` in
//! `.iyakki/project.json`), each in its own folder, from one or more remotes, also the same remote twice (two branches). The rules (how the
//! list is read, which clone a path belongs to, what an add or a remove may do) are `iyakki_git_model::wsclones`; the clone, fetch and pull
//! are the Git tile's own jobs ([`crate::gitjobs::Batch`]), so a person's clone dialog and the assistant do the same thing.
//!
//! * Reading is free: `ws_clones_list`, `ws_clone_status`, `ws_clone_for_path`.
//! * Changing asks every time, even in Auto mode, and a session grant does not remember it: `ws_clone_add` (a card with the workspace, the
//!   address, the folder, the branch and how it signs in), `ws_clone_update` (fetch or pull; the card names the clones with local changes) and
//!   `ws_clone_remove` (keeps the files, or with `delete_files` deletes the folder; the card shows what would be lost).
//! * No secret passes through the chat: an address with a password, a token, a user part on https, `?` or `#` is refused without being
//!   echoed; a private repository uses the saved Git connection or the vault's SSH key, as the Git tile does. Only https and ssh addresses are
//!   cloned (a local one only where the caller allows it, for tests); a clone goes into a plain folder inside the workspace that is new or empty.
//! * Every git result is shown: a failed clone, fetch or pull comes back as an error with git's own last line.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_sec::policy::App;
use serde_json::{json, Value};

use crate::agent::{Risk, ToolDef};
use crate::chat::ToolSpec;
use crate::gitbrowse as gb;
use crate::gitjobs::{Batch, CloneSpec, Ctx, ItemState, Op};
use crate::gitsite::{self, RepoEntry};
use crate::gitworktools::GitWorkEnv;
use crate::gitwrite;
use crate::wsclones::{self as rules, AddRequest};

pub const WS_WRITE: [&str; 3] = ["ws_clone_add", "ws_clone_remove", "ws_clone_update"];
pub const WS_READ: [&str; 3] = ["ws_clones_list", "ws_clone_status", "ws_clone_for_path"];

pub fn is_ws_tool(n: &str) -> bool {
    WS_WRITE.contains(&n) || WS_READ.contains(&n)
}

fn text(args: &Value, k: &str) -> String {
    args.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string()
}

pub fn defs(env: &GitWorkEnv) -> Vec<ToolDef> {
    if !(env.policy.allows_app(App::Git) && env.policy.allows_app(App::Ide)) {
        return Vec::new();
    }
    let ws = json!({"type": "string", "description": "The workspace's name (ide_workspace_list shows them); may be left out when the person has only one."});
    let path = json!({"type": "string", "description": "A clone's folder inside the workspace, as ws_clones_list shows it."});
    let mk = |name: &str, desc: &str, props: Value, req: Value, risk: Risk| ToolDef { spec: ToolSpec { name: name.into(), description: desc.into(), schema: json!({"type": "object", "properties": props, "required": req}) }, risk, untrusted: false };
    vec![
        mk("ws_clones_list", "List the git clones of an AI IDE workspace: each folder, its remote, branch and where it stands. A workspace without a list is one clone at its root. Reads only.", json!({"workspace": ws}), json!([]), Risk::Safe),
        mk("ws_clone_status", "Where one clone of a workspace stands: branch, how far from its upstream, every changed file. Reads only.", json!({"workspace": ws, "path": path}), json!(["path"]), Risk::Safe),
        mk("ws_clone_for_path", "Which clone of a workspace a file or folder path (relative to the workspace) belongs to. Reads only.", json!({"workspace": ws, "path": {"type": "string", "description": "A path inside the workspace."}}), json!(["path"]), Risk::Safe),
        mk(
            "ws_clone_add",
            "Clone a repository into its own folder of an AI IDE workspace (several clones, from one or more remotes, also the same remote twice for two branches). The person approves a card with the workspace, address, folder, branch and how it signs in. https:// or ssh addresses only, never with a password or token; a private repository uses the person's saved Git connection or SSH key. At most 20 clones; the folder must be new or empty.",
            json!({"workspace": ws, "url": {"type": "string", "description": "The https:// or ssh address of the repository."}, "branch": {"type": "string", "description": "A branch or tag (the default branch if left out)."}, "folder": {"type": "string", "description": "A plain folder name inside the workspace (made from the address if left out)."}, "depth": {"type": "integer", "description": "Only the last N commits."}}),
            json!(["url"]),
            Risk::Ask,
        ),
        mk(
            "ws_clone_update",
            "Fetch (default) or pull (fast-forward only) one clone of a workspace, or all of them when `path` is left out. The person approves a card that names the clones with local changes. A pull that cannot fast-forward fails and changes nothing.",
            json!({"workspace": ws, "path": path, "op": {"type": "string", "description": "`fetch` (default) or `pull`."}}),
            json!([]),
            Risk::Ask,
        ),
        mk(
            "ws_clone_remove",
            "Remove a clone from an AI IDE workspace's list. By default its files stay in the folder; with delete_files true the folder is deleted too (the card shows what would be lost). The clone at the workspace root cannot be removed.",
            json!({"workspace": ws, "path": path, "delete_files": {"type": "boolean", "description": "Also delete the clone's folder (default false: the files stay)."}}),
            json!(["path"]),
            Risk::Ask,
        ),
    ]
}

pub fn describe(name: &str, args: &Value) -> String {
    let (w, p) = (text(args, "workspace"), text(args, "path"));
    match name {
        "ws_clones_list" => "List the clones of a workspace".into(),
        "ws_clone_status" => format!("Read where the clone {p} stands"),
        "ws_clone_for_path" => format!("Find the clone that holds {p}"),
        _ => format!("{name} ({w} {p})"),
    }
}

// ------------------------------------------------------------------ the workspace

struct Ws {
    name: String,
    root: PathBuf,
    cfg: crate::workspace::ProjectConfig,
}

fn open_ws(env: &GitWorkEnv, args: &Value) -> Result<Ws, String> {
    crate::gitworktools::reject_secrets(args)?;
    if !env.policy.allows_app(App::Git) {
        return Err("this account may not use Git".into());
    }
    if !env.policy.allows_app(App::Ide) {
        return Err("this account may not use the AI IDE".into());
    }
    let reg = crate::workspace::Registry::load(&env.dir, &env.user);
    let want = text(args, "workspace");
    let names = || reg.items.iter().map(|w| w.name.clone()).collect::<Vec<_>>().join(", ");
    let w = if want.is_empty() {
        match reg.items.as_slice() {
            [one] => one.clone(),
            [] => return Err("there is no AI IDE workspace yet (ide_workspace_add registers a folder)".into()),
            _ => return Err(format!("say which workspace; the person's are: {}", names())),
        }
    } else {
        reg.items.iter().find(|w| w.name.eq_ignore_ascii_case(&want) || w.id == want || w.root == want).cloned().ok_or_else(|| format!("there is no workspace called {want}; the person's are: {}", names()))?
    };
    let root = std::fs::canonicalize(&w.root).map_err(|_| format!("the folder of the workspace {} is gone", w.name))?;
    crate::scope::check_write(&env.policy, &env.user, &root)?;
    let cfg = crate::workspace::ProjectConfig::load(&root)?;
    Ok(Ws { name: w.name, root, cfg })
}

impl Ws {
    fn clones(&self) -> Vec<RepoEntry> {
        rules::effective(&self.cfg.repos, self.root.join(".git").exists())
    }
    fn dir(&self, path: &str) -> Result<PathBuf, String> {
        crate::workspace::resolve_in(&self.root, path)
    }
}

fn ctx_of(env: &GitWorkEnv, ws: &Ws) -> Result<Ctx, String> {
    (env.make_ctx)(&ws.root, &ws.name)
}

fn known<'a>(ws: &Ws, clones: &'a [RepoEntry], path: &str) -> Result<&'a RepoEntry, String> {
    let p = rules::normalize_rel(path).ok_or("that path is not inside the workspace")?;
    clones.iter().find(|c| rules::normalize_rel(&c.path).as_deref() == Some(p.as_str())).ok_or_else(|| {
        let names: Vec<&str> = clones.iter().map(|c| c.path.as_str()).collect();
        format!("there is no clone `{p}` in the workspace {}; the clones are: {}", ws.name, names.join(", "))
    })
}

fn label(c: &RepoEntry) -> String {
    if rules::normalize_rel(&c.path).as_deref() == Some(rules::ROOT) { ". (root)".into() } else { c.path.clone() }
}

// ------------------------------------------------------------------ reading

fn list(env: &GitWorkEnv, args: &Value) -> Result<String, String> {
    let ws = open_ws(env, args)?;
    let ctx = ctx_of(env, &ws)?;
    let clones = ws.clones();
    let mut out = vec![format!("{} clone(s) in the workspace {} ({}):", clones.len(), ws.name, ws.root.display())];
    for c in &clones {
        let dir = ws.dir(&c.path).unwrap_or_else(|_| ws.root.clone());
        let stand = if !dir.join(".git").exists() {
            if c.state == "failed" || c.state == "pending" { format!("not cloned ({})", c.state) } else { "no git repository here".to_string() }
        } else {
            match crate::gitjobs::status(&ctx.tools.git, &dir) {
                Ok(s) => s.summary(),
                Err(e) => format!("status failed: {e}"),
            }
        };
        let remote = if c.url.is_empty() { "origin as git has it".to_string() } else { gitsite::redact_url(&c.url) };
        let branch = if c.branch.is_empty() { "default branch".to_string() } else { format!("branch {}", c.branch) };
        out.push(format!("{} · {remote} · {branch} · {stand}", label(c)));
    }
    Ok(out.join("\n"))
}

fn status(env: &GitWorkEnv, args: &Value) -> Result<String, String> {
    let ws = open_ws(env, args)?;
    let clones = ws.clones();
    let c = known(&ws, &clones, &text(args, "path"))?;
    let dir = ws.dir(&c.path)?;
    if !dir.join(".git").exists() {
        return Err(format!("{} has no git repository in it ({})", label(c), if c.state.is_empty() { "not cloned" } else { &c.state }));
    }
    let repo = gb::LocalRepo::new(env.runner.clone(), &dir, &std::env::temp_dir());
    let w = repo.working().map_err(|e| format!("git status in {} failed: {}", label(c), e.text()))?;
    Ok(format!("Clone {} of the workspace {}\n{}", label(c), ws.name, gitwrite::status_text(&label(c), &w)))
}

fn for_path(env: &GitWorkEnv, args: &Value) -> Result<String, String> {
    let ws = open_ws(env, args)?;
    let clones = ws.clones();
    let p = text(args, "path");
    match rules::clone_of(&clones, &p) {
        Some(c) => Ok(format!("{p} belongs to the clone {}{}{}", label(c), if c.url.is_empty() { String::new() } else { format!(" of {}", gitsite::redact_url(&c.url)) }, if c.branch.is_empty() { String::new() } else { format!(" (branch {})", c.branch) })),
        None if rules::normalize_rel(&p).is_none() => Err("that path is not inside the workspace".into()),
        None => Ok(format!("{p} is not inside any clone of the workspace {}", ws.name)),
    }
}

// ------------------------------------------------------------------ the changing tools: cards (no write) and runs

struct AddPlan {
    ws: Ws,
    ctx: Ctx,
    plan: rules::AddPlan,
    ssh_key: Option<String>,
    signs_in: String,
}

fn plan_add(env: &GitWorkEnv, args: &Value) -> Result<AddPlan, String> {
    let ws = open_ws(env, args)?;
    let ctx = ctx_of(env, &ws)?;
    let depth = match args.get("depth") {
        None | Some(Value::Null) => 0,
        Some(v) => v.as_u64().or_else(|| v.as_str().and_then(|s| s.trim().parse().ok())).filter(|d| (1..=1_000_000).contains(d)).ok_or("depth is a number of commits, 1 or more")? as u32,
    };
    let req = AddRequest { url: text(args, "url"), branch: text(args, "branch"), folder: text(args, "folder"), depth };
    let plan = rules::plan_add(&ws.root, &ws.cfg.repos, &req, ctx.tools.allow_local)?;
    if !plan.url.host.is_empty() && !env.policy.allows_host(&plan.url.host) {
        return Err(format!("this account may not reach {}", plan.url.host));
    }
    let ssh_key = if plan.url.is_ssh() {
        match ctx.keys.resolve(&plan.url, &Default::default()) {
            crate::gitkeys::Auth::Key { id, .. } => Some(id),
            _ => return Err(format!("no SSH key is bound to {}: the person chooses one in Settings → Developer → Git and SSH keys (Host to key), or give the https:// address", plan.url.host)),
        }
    } else {
        None
    };
    let conn = ctx.keys.conns().for_host(&plan.url.host);
    let signs_in = match (&ssh_key, conn) {
        (Some(id), _) => format!("your SSH key “{id}” from your vault, for {} (approving this lets the assistant use that key for this session; the host key must already be trusted; the key itself is never shown)", plan.url.host),
        (None, Some(c)) if c.has_token() => format!("your saved connection “{}” ({})", c.name, c.auth_label()),
        (None, Some(c)) => format!("your saved connection “{}” has no token, so only public repositories can be cloned", c.name),
        (None, None) => "nothing (no saved Git connection for this host: public repositories only)".into(),
    };
    Ok(AddPlan { ws, ctx, plan, ssh_key, signs_in })
}

fn add_card(p: &AddPlan) -> String {
    let e = &p.plan.entry;
    format!(
        "Clone {} into the workspace “{}” as the folder {}.\n• Address: {}\n• From host: {}\n• Into: {} on this computer\n• Branch: {}; history: {}\n• Signs in with: {}\n• The workspace then holds {} clone(s). The files come to this computer; nothing on the host changes.",
        p.plan.url.short(),
        p.ws.name,
        e.path,
        gitsite::redact_url(&p.plan.url.url),
        if p.plan.url.host.is_empty() { "this computer".to_string() } else { p.plan.url.host.clone() },
        p.ws.root.join(&e.path).display(),
        if e.branch.is_empty() { "the default branch".to_string() } else { e.branch.clone() },
        if e.depth > 0 { format!("only the last {} commit(s)", e.depth) } else { "all".to_string() },
        p.signs_in,
        p.ws.cfg.repos.len() + 1,
    )
}

struct UpdatePlan {
    ws: Ws,
    ctx: Ctx,
    op: Op,
    targets: Vec<RepoEntry>,
    dirty: Vec<String>,
}

fn plan_update(env: &GitWorkEnv, args: &Value) -> Result<UpdatePlan, String> {
    let ws = open_ws(env, args)?;
    let ctx = ctx_of(env, &ws)?;
    let op = match text(args, "op").as_str() {
        "" | "fetch" => Op::Fetch,
        "pull" => Op::Pull,
        other => return Err(format!("`{other}` is not an update: use fetch or pull")),
    };
    let path = text(args, "path");
    let targets: Vec<RepoEntry> = if path.is_empty() {
        ws.cfg.repos.clone()
    } else {
        let clones = ws.clones();
        let c = known(&ws, &clones, &path)?.clone();
        if c.url.is_empty() {
            return Err(format!("{} has no recorded address (it is the workspace's own repository); update it with git in the terminal", label(&c)));
        }
        vec![c]
    };
    if targets.is_empty() {
        return Err("this workspace lists no clones to update (ws_clone_add adds one)".into());
    }
    let dirty = targets
        .iter()
        .filter(|c| ws.dir(&c.path).ok().and_then(|d| crate::gitjobs::status(&ctx.tools.git, &d).ok()).is_some_and(|s| s.dirty()))
        .map(|c| c.path.clone())
        .collect();
    Ok(UpdatePlan { ws, ctx, op, targets, dirty })
}

fn update_card(p: &UpdatePlan) -> String {
    let names: Vec<&str> = p.targets.iter().map(|c| c.path.as_str()).collect();
    let verb = if p.op == Op::Pull { "Pull (fast-forward only)" } else { "Fetch" };
    let mut s = format!("{verb} {} clone(s) of the workspace “{}”: {}.\n• Contacts the remotes of these clones with their saved sign-in.", names.len(), p.ws.name, names.join(", "));
    if p.op == Op::Pull {
        s.push_str("\n• A pull that cannot fast-forward fails and changes nothing; no merge, no rebase.");
        if !p.dirty.is_empty() {
            s.push_str(&format!("\n• These have local changes (kept; a conflicting pull stops): {}.", p.dirty.join(", ")));
        }
    } else {
        s.push_str("\n• Fetch changes no file of the working folders.");
    }
    s
}

struct RemovePlan {
    ws: Ws,
    ctx: Ctx,
    plan: rules::RemovePlan,
    exists: bool,
}

fn plan_remove(env: &GitWorkEnv, args: &Value) -> Result<RemovePlan, String> {
    let ws = open_ws(env, args)?;
    let ctx = ctx_of(env, &ws)?;
    let del = args.get("delete_files").and_then(Value::as_bool).unwrap_or(false);
    let plan = rules::plan_remove(&ws.cfg.repos, &text(args, "path"), del)?;
    let abs = ws.root.join(&plan.path);
    let exists = std::fs::symlink_metadata(&abs).is_ok();
    if plan.delete_files && std::fs::symlink_metadata(&abs).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err(format!("the folder {} is a link; the assistant never deletes through a link (remove the link yourself)", plan.path));
    }
    Ok(RemovePlan { ws, ctx, plan, exists })
}

fn remove_card(p: &RemovePlan) -> String {
    let dir = p.ws.root.join(&p.plan.path);
    if p.plan.delete_files && p.exists {
        format!("Remove the clone {} from the workspace “{}” and DELETES the folder {} with everything in it.\n• {}\n• This cannot be undone; anything not pushed is lost.", p.plan.path, p.ws.name, dir.display(), crate::gitjobs::removal_risks(&p.ctx.tools.git, &dir))
    } else {
        format!("Remove the clone {} from the workspace “{}”'s list.\n• The files stay in {} (nothing is deleted); the workspace just stops listing it.", p.plan.path, p.ws.name, dir.display())
    }
}

pub fn card(env: &GitWorkEnv, name: &str, args: &Value) -> Result<String, String> {
    match name {
        "ws_clone_add" => plan_add(env, args).map(|p| add_card(&p)),
        "ws_clone_update" => plan_update(env, args).map(|p| update_card(&p)),
        "ws_clone_remove" => plan_remove(env, args).map(|p| remove_card(&p)),
        _ => Err("not a clone tool".into()),
    }
}

// ------------------------------------------------------------------ running a batch

/// Drives a batch on a thread of its own (it outlives the chat run that started it) and waits for the end up to the environment's wait.
/// Returns one line per item, or an error that carries git's own words for every failed one.
fn drive(env: &GitWorkEnv, batch: Batch, what: &str, key: &str) -> Result<String, String> {
    let guard = crate::pendingplus::WorkGuard::start(&crate::pending::Ledger::open(&env.dir.join("pending"), &env.user), crate::pending::Source::Git, key, what, "");
    let done: Arc<Mutex<Option<Vec<(String, Result<String, String>)>>>> = Arc::new(Mutex::new(None));
    let (d2, tick, what2) = (done.clone(), env.tick.clone(), what.to_string());
    std::thread::spawn(move || {
        let mut b = batch;
        loop {
            tick(&mut b);
            // a host key to decide about is the person's to trust, in the Git tile: never from here
            for pr in b.prompts.clone() {
                b.refuse_host(&pr.host, pr.port);
            }
            if !b.pending() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let res: Vec<(String, Result<String, String>)> = b
            .items
            .iter()
            .map(|i| {
                let r = match &i.state {
                    ItemState::Done => Ok(i.last.clone()),
                    ItemState::Failed(m) => Err(m.clone()),
                    _ => Err("it did not run".to_string()),
                };
                (i.folder.clone(), r)
            })
            .collect();
        let ok = res.iter().all(|(_, r)| r.is_ok());
        guard.finish(ok, &if ok { format!("{what2} finished") } else { res.iter().filter_map(|(f, r)| r.as_ref().err().map(|m| format!("{f}: {m}"))).collect::<Vec<_>>().join("; ") });
        *d2.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(res);
    });
    let t = Instant::now();
    loop {
        let r = done.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        if let Some(res) = r {
            let bad: Vec<String> = res.iter().filter_map(|(f, r)| r.as_ref().err().map(|m| format!("{f}: {m}"))).collect();
            if !bad.is_empty() {
                return Err(format!("{what} failed: {}", bad.join("; ")));
            }
            return Ok(res.into_iter().map(|(f, r)| format!("{f}: {}", r.unwrap_or_default())).collect::<Vec<_>>().join("\n"));
        }
        if t.elapsed() >= env.wait {
            return Ok(format!("{what} is still going on in the background; ws_clones_list shows how far it is."));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn run_add(env: &GitWorkEnv, args: &Value) -> Result<String, String> {
    let p = plan_add(env, args)?;
    let e = &p.plan.entry;
    let spec = CloneSpec { url: p.plan.url.url.clone(), branch: e.branch.clone(), depth: e.depth, folder: e.path.clone(), submodules: false };
    // the person approved this card, which named the key: that is the approval to use it (asked once per key per session)
    if let Some(id) = &p.ssh_key {
        p.ctx.keys.session.approve(id);
        p.ctx.keys.audit("assistant.key.approved", &format!("{id} for {}", p.plan.url.host));
    }
    let batch = Batch::plan_clone(p.ctx.clone(), std::slice::from_ref(&spec)).map_err(|errs| errs.into_iter().map(|x| x.1).collect::<Vec<_>>().join("; "))?;
    (env.audit)("assistant.ws.clone.add", &format!("{} into {}/{}{}", p.plan.url.short(), p.ws.name, e.path, if e.branch.is_empty() { String::new() } else { format!(" ({})", e.branch) }));
    let what = format!("the clone of {} into {}", p.plan.url.short(), e.path);
    drive(env, batch, &what, &format!("wsclone:{}:{}", p.ws.name, e.path)).map(|m| format!("Cloned {} into {}/{} of the workspace {}. {}", p.plan.url.short(), p.ws.root.display(), e.path, p.ws.name, m).trim().to_string())
}

fn run_update(env: &GitWorkEnv, args: &Value) -> Result<String, String> {
    let p = plan_update(env, args)?;
    let names: Vec<&str> = p.targets.iter().map(|c| c.path.as_str()).collect();
    let batch = Batch::plan_update(p.ctx.clone(), &p.targets, p.op).map_err(|errs| errs.into_iter().map(|x| x.1).collect::<Vec<_>>().join("; "))?;
    (env.audit)("assistant.ws.clone.update", &format!("{} {} in {}", if p.op == Op::Pull { "pull" } else { "fetch" }, names.join(","), p.ws.name));
    let what = format!("the {} of {}", if p.op == Op::Pull { "pull" } else { "fetch" }, names.join(", "));
    drive(env, batch, &what, &format!("wsupdate:{}", p.ws.name))
}

fn run_remove(env: &GitWorkEnv, args: &Value) -> Result<String, String> {
    let p = plan_remove(env, args)?;
    let path = &p.plan.path;
    (env.audit)("assistant.ws.clone.remove", &format!("{path} from {}{}", p.ws.name, if p.plan.delete_files { " with its files" } else { "" }));
    if p.plan.delete_files && p.exists {
        crate::gitjobs::remove_repo(&p.ws.root, path, path)?;
        return Ok(format!("Removed the clone {path} from the workspace {} and deleted its folder.", p.ws.name));
    }
    let mut cfg = p.ws.cfg.clone();
    cfg.repos.retain(|r| rules::normalize_rel(&r.path).as_deref() != Some(path.as_str()));
    cfg.save(&p.ws.root)?;
    Ok(format!("Removed the clone {path} from the workspace {}'s list; its files were kept in {}{}.", p.ws.name, p.ws.root.join(path).display(), if p.exists { "" } else { " (the folder was already gone)" }))
}

pub fn call(env: &GitWorkEnv, name: &str, args: &Value) -> Result<String, String> {
    match name {
        "ws_clones_list" => list(env, args),
        "ws_clone_status" => status(env, args),
        "ws_clone_for_path" => for_path(env, args),
        "ws_clone_add" => run_add(env, args),
        "ws_clone_update" => run_update(env, args),
        "ws_clone_remove" => run_remove(env, args),
        _ => Err("not a clone tool".into()),
    }
}

