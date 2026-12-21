//! The assistant's git and workspace tools: a clone (with or without submodules) and an AI IDE workspace each ask every time, say plainly
//! what they do, refuse what the account may not do, and never pass a secret through the chat. The git program is a fake script or a
//! local repository; nothing here touches a network or a real cluster.

use std::collections::VecDeque;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_sec::policy::{App, Policy, Role};
use serde_json::{json, Value};

use crate::agent::{hard_ask, start_with, Risk, RunEvent, RunHandle, RunLimits, ToolDef, Tools, Verdict};
use crate::assign::tests_support::NoTools;
use crate::chat::{ChatBackend, Message, ModelTurn, ToolCall, ToolSpec};
use crate::gitjobs::Ctx;
use crate::gitkeys::{GitKeys, MemStore, Session, Who};
use crate::gitworktools::*;

const TOKEN: &str = "ghp_abcdefghijklmnopqrstuvwxyz0123456789";

struct Rig {
    base: PathBuf,
    env_dir: PathBuf,
    repos: PathBuf,
    tools: GitWorkTools,
    env: Arc<GitWorkEnv>,
    policy: Policy,
    audit: Arc<Mutex<Vec<String>>>,
    store: Arc<MemStore>,
    runner: Arc<crate::wsexec::FakeRunner>,
}

fn fake_git(dir: &Path) -> PathBuf {
    let log = dir.join("calls.log");
    let p = dir.join("fakegit");
    std::fs::write(
        &p,
        format!(
            r#"#!/bin/sh
echo "ARGV: $*" >> '{log}'
echo "ASKPASS_SET=$([ -n "$GIT_ASKPASS" ] && echo yes || echo no) SOCK=$([ -S "$IYAKKI_GIT_ASKPASS_SOCK" ] && echo yes || echo no)" >> '{log}'
case "$*" in *failme*) echo "fatal: repository not found" >&2; exit 128;; esac
case "$1" in
  clone)
    for a; do last=$a; done
    mkdir -p "$last/docs" && echo hi > "$last/README" && echo "Deploy with k3s: run the installer" > "$last/docs/DEPLOY.md"
    case "$*" in *--recurse-submodules*) printf '[submodule "a"]\n\tpath = a\n\turl = https://git.example.org/ops/a.git\n[submodule "b"]\n\tpath = b\n\turl = ../b.git\n' > "$last/.gitmodules";; esac
    echo "Receiving objects: 100% (3/3), done." >&2 ;;
esac
exit 0
"#,
            log = log.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

fn policy_for(base: &Path) -> Policy {
    let mut p = Role::Admin.template();
    p.fs_read = vec![base.to_string_lossy().into_owned()];
    p.fs_write = vec![base.to_string_lossy().into_owned()];
    p
}

fn rig_with(tag: &str, edit: impl FnOnce(&mut Policy, &Path), allow_local: bool) -> Rig {
    build(tag, edit, allow_local, false)
}

fn build(tag: &str, edit: impl FnOnce(&mut Policy, &Path), allow_local: bool, real_git: bool) -> Rig {
    build_probe(tag, edit, allow_local, real_git, Arc::new(|_, _| Err("no network in tests".into())))
}

fn build_probe(tag: &str, edit: impl FnOnce(&mut Policy, &Path), allow_local: bool, real_git: bool, probe: crate::gitjobs::Probe) -> Rig {
    let base = std::fs::canonicalize(crate::testdir::short("gw", tag)).unwrap();
    let home = base.join("home");
    let repos = home.join("Repositories");
    let env_dir = base.join("svc");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&env_dir).unwrap();
    let mut policy = policy_for(&base);
    edit(&mut policy, &base);
    let audit = Arc::new(Mutex::new(Vec::<String>::new()));
    let a2 = audit.clone();
    let audit_fn: crate::gitkeys::AuditFn = Arc::new(move |a, b| a2.lock().unwrap().push(format!("{a} {b}")));
    let jobs = Arc::new(crate::jobs::Jobs::new(&base.join("jobs")));
    let git = if real_git { crate::ssh::find_program("git", &std::env::var("PATH").unwrap()).unwrap() } else { fake_git(&base) };
    let store = Arc::new(MemStore::default());
    let (b2, p2, af2, st2) = (base.clone(), policy.clone(), audit_fn.clone(), store.clone());
    let policy_copy = policy.clone();
    let make_ctx: Arc<dyn Fn(&Path, &str) -> Result<Ctx, String> + Send + Sync> = Arc::new(move |root, name| {
        let keys = Arc::new(GitKeys::new(&b2.join("ssh"), st2.clone(), af2.clone(), Arc::new(Session::default())));
        let (pol, user) = (p2.clone(), "alice".to_string());
        Ok(Ctx {
            keys,
            tools: crate::gitjobs::Tools { git: git.clone(), ssh: Err("no ssh in tests".into()), allow_local },
            owner: "alice".into(),
            workspace: name.to_string(),
            root: std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf()),
            ws_keys: Default::default(),
            who: Who::Assistant,
            run_dir: b2.join("run"),
            probe: probe.clone(),
            scope: Arc::new(move |p: &Path| crate::scope::check_write(&pol, &user, p)),
        })
    });
    let fake = Arc::new(crate::wsexec::FakeRunner::new(&[]));
    let env = GitWorkEnv {
        user: "alice".into(),
        policy,
        audit: audit_fn,
        dir: env_dir.clone(),
        home,
        repos_root: repos.clone(),
        extra_write: None,
        make_ctx,
        tick: Arc::new(move |b| b.tick(&jobs)),
        runner: if real_git { Arc::new(crate::wsexec::System) } else { fake.clone() },
        wait: Duration::from_secs(30),
    };
    let env = Arc::new(env);
    Rig { base, env_dir, repos, tools: GitWorkTools::with_env(Arc::new(NoTools), env.clone()), env, policy: policy_copy, audit, store, runner: fake }
}

fn rig(tag: &str) -> Rig {
    rig_with(tag, |_, _| {}, false)
}

fn clone_args() -> Value {
    json!({"url": "https://git.example.org/ops/infra.git", "submodules": true})
}

fn audit_text(r: &Rig) -> String {
    r.audit.lock().unwrap().join("\n")
}

fn git_log(r: &Rig) -> String {
    std::fs::read_to_string(r.base.join("calls.log")).unwrap_or_default()
}

// ------------------------------------------------------------------------------------------------ risk and roles

#[test]
fn the_clone_and_the_workspace_add_always_ask_and_the_lists_are_free() {
    let r = rig("risk");
    let defs = r.tools.defs();
    let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n} missing")).risk;
    for t in WRITE_TOOLS {
        assert_eq!(risk(t), Risk::Ask, "{t}");
        assert!(hard_ask(t, &json!({})).is_some(), "{t} asks even in Auto mode");
        assert!(!r.tools.approved_always(t), "{t}: Allow for this session does not remember it");
        assert!(r.tools.grant_blocker(t, &json!({})).is_some(), "{t}");
        assert!(!r.tools.pre_approved(t), "{t}");
        assert_eq!(crate::toolblock::group_of(t), crate::toolblock::Group::Workspace);
    }
    for t in READ_TOOLS {
        assert_eq!(risk(t), Risk::Safe, "{t}");
        assert!(hard_ask(t, &json!({})).is_none() && r.tools.grant_blocker(t, &json!({})).is_none(), "{t}");
        assert!(r.tools.preview(t, &json!({})).is_none() && r.tools.refusal(t, &json!({})).is_none());
    }
    assert!(is_gitwork_tool("git_clone_repo") && !is_gitwork_tool("git_service_status"));
    assert_eq!(crate::runs::approval_risk("git_clone_repo"), "medium");
    // the request in the chat reaches the group that holds the tools
    assert!(crate::toolblock::intent_groups("create a workspace from this repo, clone submodules").contains(&crate::toolblock::Group::Workspace));
    // submodules are off unless asked for
    let s = defs.iter().find(|d| d.spec.name == "git_clone_repo").unwrap();
    assert_eq!(s.spec.schema["required"], json!(["url"]));
    assert!(PROMPT_RULE.contains("submodules") && PROMPT_RULE.contains("never ask for or send a token"));
}

#[test]
fn an_account_without_the_git_tile_or_the_ide_is_not_offered_the_tools_and_is_refused_if_they_are_called() {
    let r = rig_with("role", |p, _| { p.apps.remove(&App::Git); p.apps.remove(&App::Ide); }, false);
    assert!(!offered(&r.policy));
    let names: Vec<String> = r.tools.defs().iter().map(|d| d.spec.name.clone()).collect();
    assert!(!names.iter().any(|n| is_gitwork_tool(n)), "{names:?}");
    assert!(r.tools.refusal("git_clone_repo", &clone_args()).unwrap().contains("may not use Git"));
    assert!(r.tools.refusal("ide_workspace_add", &json!({"path": "x"})).unwrap().contains("may not use the AI IDE"));
    assert!(r.tools.call("git_clones_list", &json!({})).unwrap_err().contains("may not use Git"));
    assert!(r.tools.call("git_clone_repo", &clone_args()).is_err());
    assert!(!r.repos.exists(), "nothing was made");
    // Git without the IDE: the clone tools only
    let r = rig_with("role2", |p, _| { p.apps.remove(&App::Ide); }, false);
    let names: Vec<String> = r.tools.defs().iter().map(|d| d.spec.name.clone()).collect();
    assert!(names.contains(&"git_clone_repo".to_string()) && !names.contains(&"ide_workspace_add".to_string()), "{names:?}");
}

// ------------------------------------------------------------------------------------------------ the cards

#[test]
fn the_clone_card_says_what_from_which_host_into_which_folder_with_or_without_submodules() {
    let r = rig("card");
    let with = r.tools.preview("git_clone_repo", &clone_args()).unwrap();
    for w in ["Clone ops/infra from git.example.org", "with submodules", "https://git.example.org/ops/infra.git", &format!("{}/infra", r.repos.display()), "ALSO cloned", ".gitmodules", "over https only", "Signs in with: nothing (no saved Git connection for this host", "nothing on the host changes"] {
        assert!(with.contains(w), "missing `{w}` in\n{with}");
    }
    let without = r.tools.preview("git_clone_repo", &json!({"url": "https://git.example.org/ops/infra.git", "branch": "dev", "depth": 1})).unwrap();
    assert!(without.contains("without submodules") && without.contains("not cloned") && !without.contains("ALSO cloned"), "{without}");
    assert!(without.contains("Branch: dev; history: only the last 1 commit(s)"), "{without}");
    assert_eq!(r.tools.describe("git_clone_repo", &clone_args()), with.lines().next().unwrap());
    assert!(r.tools.describe("git_clone_repo", &clone_args()).starts_with("Clone ops/infra from git.example.org into your Repositories folder, with submodules"));
    // nothing was started or made by looking
    assert!(!r.repos.exists() && git_log(&r).is_empty());
    // a folder name that is taken is not reused: the card shows the one that will be used
    std::fs::create_dir_all(r.repos.join("infra/x")).unwrap();
    std::fs::write(r.repos.join("infra/x/f"), "x").unwrap();
    assert!(r.tools.preview("git_clone_repo", &clone_args()).unwrap().contains(&format!("{}/infra-2", r.repos.display())));
}

#[test]
fn the_workspace_card_names_the_folder_and_the_name() {
    let r = rig("wscard");
    std::fs::create_dir_all(r.repos.join("infra")).unwrap();
    let c = r.tools.preview("ide_workspace_add", &json!({"path": "infra", "name": "Infra"})).unwrap();
    assert!(c.starts_with("Add the folder ") && c.contains(&format!("{}/infra", r.repos.display())) && c.contains("“Infra”") && c.contains("nothing in the folder changes"), "{c}");
    assert!(r.tools.describe("ide_workspace_add", &json!({"path": "infra"})).contains("“infra”"));
    assert!(crate::workspace::Registry::load(&r.env_dir, "alice").items.is_empty(), "looking changes nothing");
}

/// KI-48203: what the chat wrote with a relative path went into its session folder, not into the workspace it had just added.
struct Recorder(Mutex<Vec<(String, Value)>>);
impl Tools for Recorder {
    fn defs(&self) -> Vec<ToolDef> {
        vec![]
    }
    fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        self.0.lock().unwrap().push((name.to_string(), args.clone()));
        Ok("ok".into())
    }
    fn describe(&self, name: &str, args: &Value) -> String {
        format!("{name} {}", args["path"].as_str().unwrap_or(""))
    }
    fn refusal(&self, _name: &str, _args: &Value) -> Option<String> {
        None
    }
}

#[test]
fn after_a_workspace_is_added_a_relative_write_goes_into_that_workspace_and_everything_else_is_left_alone() {
    let r = rig("wsdefault");
    std::fs::create_dir_all(r.repos.join("infra")).unwrap();
    let real = std::fs::canonicalize(r.repos.join("infra")).unwrap();
    let rec = Arc::new(Recorder(Mutex::new(vec![])));
    let t = GitWorkTools::with_env(rec.clone(), r.env.clone());
    let sent = |i: usize| rec.0.lock().unwrap()[i].1["path"].as_str().unwrap().to_string();
    // before any workspace was added: untouched
    t.call("write_file", &json!({"path": "Dockerfile", "content": "FROM x"})).unwrap();
    assert_eq!(sent(0), "Dockerfile");
    let said = t.call("ide_workspace_add", &json!({"path": "infra"})).unwrap();
    assert!(said.contains("write_file") && said.contains("workspace"), "the model is told where relative files go now: {said}");
    t.call("write_file", &json!({"path": "Dockerfile", "content": "FROM x"})).unwrap();
    t.call("write_file", &json!({"path": "deploy/app.yaml", "content": "a: b"})).unwrap();
    assert_eq!(sent(1), format!("{}/Dockerfile", real.display()));
    assert_eq!(sent(2), format!("{}/deploy/app.yaml", real.display()));
    // the approval card and the preview name the same real path
    assert!(t.describe("write_file", &json!({"path": "Dockerfile", "content": "x"})).contains(&real.display().to_string()));
    // an absolute path, a home path and a way out with `..` are the model's own choice and stay as they are
    for p in ["/home/admin/other/x.txt", "~/notes.txt", "../escape.txt"] {
        t.call("write_file", &json!({"path": p, "content": "x"})).unwrap();
        assert_eq!(rec.0.lock().unwrap().last().unwrap().1["path"], p, "{p}");
    }
    // edit_file and delete_file follow the same folder
    t.call("edit_file", &json!({"path": "README.md", "old_text": "a", "new_text": "b"})).unwrap();
    assert_eq!(rec.0.lock().unwrap().last().unwrap().1["path"], format!("{}/README.md", real.display()));
}

/// KI-48313: with the folder already registered, `ide_workspace_add` said "already the workspace" and the run kept writing relative paths into the session folder.
#[test]
fn a_workspace_that_is_already_registered_still_becomes_the_default_for_relative_paths() {
    let r = rig("wsalready");
    std::fs::create_dir_all(r.repos.join("infra")).unwrap();
    let real = std::fs::canonicalize(r.repos.join("infra")).unwrap();
    crate::workspace::Registry::load(&r.env_dir, "alice").add("infra", &real).unwrap();
    let rec = Arc::new(Recorder(Mutex::new(vec![])));
    let t = GitWorkTools::with_env(rec.clone(), r.env.clone());
    // the model's call is answered in words (the card step refuses a no-op) and the default is set
    let said = t.refusal("ide_workspace_add", &json!({"path": "infra"})).unwrap();
    assert!(said.contains("already the workspace") && said.contains("relative path"), "{said}");
    t.call("write_file", &json!({"path": "notes/relcheck.txt", "content": "x"})).unwrap();
    assert_eq!(rec.0.lock().unwrap()[0].1["path"], format!("{}/notes/relcheck.txt", real.display()));
}

// ------------------------------------------------------------------------------------------------ refusals

#[test]
fn forbidden_addresses_and_secrets_are_refused_without_being_echoed() {
    let r = rig("refuse");
    let bad = |a: Value| r.tools.refusal("git_clone_repo", &a).unwrap_or_else(|| panic!("{a} was not refused"));
    assert!(bad(json!({"url": "http://git.example.org/a/b.git"})).contains("not encrypted"));
    assert!(bad(json!({"url": "ssh://git@git.example.org/a/b.git"})).contains("no SSH key is bound to git.example.org"));
    assert!(bad(json!({"url": "git@git.example.org:a/b.git"})).contains("no SSH key is bound to git.example.org"));
    assert!(!bad(json!({"url": "file:///etc"})).is_empty(), "file:// is not an address");
    assert!(!bad(json!({"url": "/etc"})).is_empty());
    assert!(!bad(json!({"url": "ext::sh -c touch% /tmp/x"})).is_empty());
    assert!(!bad(json!({"url": "--upload-pack=x"})).is_empty());
    assert!(bad(json!({"url": "https://u:pw@git.example.org/a/b.git"})).contains("cannot be part of an address"));
    assert!(bad(json!({"url": "https://git.example.org/a/b.git", "branch": "-x"})).contains("not a branch name"));
    assert!(bad(json!({"url": "https://git.example.org/a/b.git", "depth": 0})).contains("depth"));
    assert!(bad(json!({"url": "https://git.example.org/a/b.git", "connection": "Nope"})).contains("no Git connection called Nope"));
    // a credential in any field
    let e = bad(json!({"url": format!("https://git.example.org/a/b.git?x={TOKEN}")}));
    assert!(e.contains("no `?` or `#`") && !e.contains(TOKEN), "{e}");
    for a in [json!({"url": "https://git.example.org/a/b.git", "branch": TOKEN}), json!({"url": "https://git.example.org/a/b.git", "connection": TOKEN})] {
        let e = bad(a);
        assert!(e.contains("Never send secrets") && !e.contains(TOKEN), "{e}");
    }
    let e = r.tools.refusal("ide_workspace_add", &json!({"path": "x", "name": TOKEN})).unwrap();
    assert!(e.contains("Never send secrets") && !e.contains(TOKEN));
    assert!(r.tools.call("git_clone_repo", &json!({"url": "https://git.example.org/a/b.git", "branch": TOKEN})).is_err());
    assert!(git_log(&r).is_empty() && !audit_text(&r).contains(TOKEN));
    // a host the account may not reach
    let r = rig_with("host", |p, _| p.net_hosts = vec!["other.example.org".into()], false);
    assert!(r.tools.refusal("git_clone_repo", &clone_args()).unwrap().contains("may not reach git.example.org"));
    // a Repositories folder the account may not write in
    let r = rig_with("nowrite", |p, base| p.fs_write = vec![base.join("elsewhere").to_string_lossy().into_owned()], false);
    assert!(r.tools.refusal("git_clone_repo", &clone_args()).unwrap().contains("may not write in the Repositories folder"));
}

#[test]
fn a_workspace_is_only_added_inside_the_accounts_own_folders() {
    let r = rig("scope");
    std::fs::create_dir_all(r.repos.join("infra")).unwrap();
    let outside = r.base.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::os::unix::fs::symlink(&outside, r.repos.join("link")).unwrap();
    let no = |p: &str| r.tools.refusal("ide_workspace_add", &json!({"path": p})).unwrap_or_else(|| panic!("{p} was not refused"));
    assert!(no("/etc").contains("outside the folders this account may use"));
    assert!(no(&outside.to_string_lossy()).contains("outside the folders"));
    assert!(no("link").contains("outside the folders"), "a link out of the Repositories folder is followed first");
    assert!(no("../../..").contains("outside the folders") || no("../../..").contains("there is no folder"));
    assert!(no(&r.repos.to_string_lossy()).contains("outside the folders"), "the Repositories folder itself is not one product");
    assert!(no(&r.base.join("home").to_string_lossy()).contains("outside the folders"), "nor is the home folder");
    assert!(no("missing").contains("there is no folder"));
    assert!(r.tools.refusal("ide_workspace_add", &json!({})).unwrap().contains("give the folder"));
    assert!(r.tools.call("ide_workspace_add", &json!({"path": "/etc"})).is_err());
    assert!(crate::workspace::Registry::load(&r.env_dir, "alice").items.is_empty());
    // where the account may read but not write, nothing is added
    let r = rig_with("scope2", |p, base| p.fs_write = vec![base.join("elsewhere").to_string_lossy().into_owned()], false);
    std::fs::create_dir_all(r.repos.join("infra")).unwrap();
    assert!(r.tools.refusal("ide_workspace_add", &json!({"path": "infra"})).unwrap().contains("outside the folders"));
    // inside is fine
    let r = rig("scope3");
    std::fs::create_dir_all(r.repos.join("infra")).unwrap();
    assert!(r.tools.refusal("ide_workspace_add", &json!({"path": "infra"})).is_none());
    assert!(r.tools.refusal("ide_workspace_add", &json!({"path": r.repos.join("infra").to_string_lossy()})).is_none());
}

// ------------------------------------------------------------------------------------------------ doing it

#[test]
fn a_clone_runs_the_tiles_job_with_the_submodule_flags_and_lists_what_it_found() {
    let r = rig("clone");
    let out = r.tools.call("git_clone_repo", &clone_args()).unwrap();
    assert!(out.starts_with("Cloned ops/infra with submodules into ") && out.contains("Its 2 submodule(s) from .gitmodules were cloned too") && out.contains("ide_workspace_add"), "{out}");
    let log = git_log(&r);
    assert!(log.contains("clone --progress --recurse-submodules -- https://git.example.org/ops/infra.git infra"), "{log}");
    assert!(r.repos.join("infra/docs/DEPLOY.md").is_file());
    let cfg = crate::workspace::ProjectConfig::load(&r.repos).unwrap();
    assert_eq!(cfg.repos.iter().map(|x| x.path.as_str()).collect::<Vec<_>>(), ["infra"], "recorded like the tile does");
    let a = audit_text(&r);
    assert!(a.contains("assistant.git.clone ops/infra from git.example.org into Repositories/infra with submodules"), "{a}");
    assert!(!a.contains("https://git.example.org"), "the audit names the repository, not an address with anything in it: {a}");
    // without the flag nothing about submodules is asked of git, and the result says what was left out
    let out = r.tools.call("git_clone_repo", &json!({"url": "https://git.example.org/ops/other.git"})).unwrap();
    assert!(!out.contains("submodule"), "{out}");
    let last = git_log(&r).lines().last().unwrap().to_string();
    assert!(!last.contains("recurse"), "{last}");
    // a failed clone says why, leaves nothing, and is shown in the list
    let e = r.tools.call("git_clone_repo", &json!({"url": "https://git.example.org/ops/failme.git"})).unwrap_err();
    assert!(e.contains("failed") && e.contains("repository not found"), "{e}");
    assert!(!r.repos.join("failme").exists());
    let list = r.tools.call("git_clones_list", &json!({})).unwrap();
    assert!(list.contains("failed (fatal: repository not found)") && list.contains("finished"), "{list}");
    // each clone was waiting work in the ledger until it ended, and says how it ended (F-AI-16)
    let tickets = crate::pending::Ledger::open(&r.env_dir.join("pending"), "alice").list("");
    let git: Vec<_> = tickets.iter().filter(|t| t.source == crate::pending::Source::Git).collect();
    assert_eq!(git.len(), 3, "{tickets:?}");
    assert_eq!(git.iter().filter(|t| t.state == crate::pending::State::FinishedOk).count(), 2);
    assert!(git.iter().any(|t| t.state == crate::pending::State::FinishedFailed && t.detail.contains("repository not found")), "{git:?}");
}

fn conn(r: &Rig, name: &str, url: &str, token: Option<&str>) -> crate::gitconn::Connection {
    let keys = GitKeys::new(&r.base.join("ssh"), r.store.clone(), Arc::new(|_, _| {}), Arc::new(Session::default()));
    keys.conns().add(crate::gitconn::Connection { name: name.into(), url: url.into(), ..Default::default() }, token).unwrap()
}

#[test]
fn a_private_repository_uses_the_saved_connection_by_name_and_its_token_is_in_no_card_result_audit_or_command() {
    const SECRET: &str = "tok_Zq81MnbvCxyWQERTYUIOP5566";
    let r = rig("savedconn");
    let c = conn(&r, "Work Gitea", "https://git.example.org", Some(SECRET));
    assert!(!c.token_vault.is_empty() && c.has_token());
    // the card says whose sign-in is used and how, never the token
    let named = json!({"url": "https://git.example.org/ops/private.git", "connection": "work gitea"});
    let card = r.tools.preview("git_clone_repo", &named).unwrap();
    assert!(card.contains("Signs in with: your saved connection “Work Gitea” (personal access token)"), "{card}");
    // the host's own connection is used even when the chat names none
    let unnamed = r.tools.preview("git_clone_repo", &json!({"url": "https://git.example.org/ops/private.git"})).unwrap();
    assert!(unnamed.contains("your saved connection “Work Gitea”"), "{unnamed}");
    // a name that is not the person's, or a connection for another host, is refused with the way out; nothing is started
    let e = r.tools.call("git_clone_repo", &json!({"url": "https://git.example.org/ops/private.git", "connection": "nobody"})).unwrap_err();
    assert!(e.contains("there is no Git connection called nobody") && e.contains("Work Gitea"), "{e}");
    let other = conn(&r, "Elsewhere", "https://git.other.example", Some("tok_other_0123456789abcdefgh"));
    let e = r.tools.call("git_clone_repo", &json!({"url": "https://git.example.org/ops/private.git", "connection": other.name})).unwrap_err();
    assert!(e.contains("is for git.other.example, not git.example.org") && e.contains("only used for its own host"), "{e}");
    assert!(git_log(&r).is_empty(), "nothing ran for a refused request");
    // the clone: git is handed the askpass socket (that is how the token reaches it), the result and the audit name no token
    let out = r.tools.call("git_clone_repo", &named).unwrap();
    assert!(out.starts_with("Cloned ops/private into "), "{out}");
    let log = git_log(&r);
    assert!(log.contains("ASKPASS_SET=yes SOCK=yes"), "git was not pointed at the askpass socket:\n{log}");
    assert!(log.contains("clone --progress -- https://git.example.org/ops/private.git private"), "{log}");
    let audit = audit_text(&r);
    for (what, text) in [("card", &card), ("unnamed card", &unnamed), ("result", &out), ("git command line", &log), ("audit", &audit), ("error", &e)] {
        assert!(!text.contains(SECRET) && !text.contains("tok_other"), "the token is in the {what}: {text}");
    }
    // nothing in the Repositories folder or the job folders holds it either
    fn walk(d: &Path, secret: &str, hits: &mut Vec<String>) {
        for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, secret, hits);
            } else if std::fs::read(&p).map(|b| b.windows(secret.len()).any(|w| w == secret.as_bytes())).unwrap_or(false) {
                hits.push(p.display().to_string());
            }
        }
    }
    let mut hits = Vec::new();
    walk(&r.repos, SECRET, &mut hits);
    walk(&r.base.join("jobs"), SECRET, &mut hits);
    assert!(hits.is_empty(), "the token was written to {hits:?}");
    // a connection with no token says so: only public repositories
    let r2 = rig("savedconn-none");
    let key = GitKeys::new(&r2.base.join("ssh"), r2.store.clone(), Arc::new(|_, _| {}), Arc::new(Session::default()));
    key.conns().add(crate::gitconn::Connection { name: "Bare".into(), url: "https://git.example.org".into(), method: crate::gitconn::Method::Ssh, key: "k1".into(), ..Default::default() }, None).unwrap();
    let card = r2.tools.preview("git_clone_repo", &json!({"url": "https://git.example.org/ops/private.git"})).unwrap();
    assert!(card.contains("has no token, so only public repositories can be cloned"), "{card}");
}

#[test]
fn clones_and_workspaces_are_listed_and_a_workspace_is_added_once() {
    let r = rig("list");
    assert!(r.tools.call("git_clones_list", &json!({})).unwrap().starts_with("No clones in "));
    assert_eq!(r.tools.call("ide_workspace_list", &json!({})).unwrap(), "No AI IDE workspaces yet.");
    r.tools.call("git_clone_repo", &clone_args()).unwrap();
    // the clone is a folder with .git for the list (the fake git makes none)
    std::fs::create_dir_all(r.repos.join("infra/.git")).unwrap();
    let list = r.tools.call("git_clones_list", &json!({})).unwrap();
    assert!(list.contains("infra · ") && list.contains("2 submodule(s)") && list.contains("not an AI IDE workspace yet"), "{list}");
    let out = r.tools.call("ide_workspace_add", &json!({"path": "infra", "name": "Infra"})).unwrap();
    assert!(out.starts_with("Registered ") && out.contains("“Infra”"), "{out}");
    assert!(audit_text(&r).contains("ide.workspace.add"));
    let ws = r.tools.call("ide_workspace_list", &json!({})).unwrap();
    assert!(ws.starts_with("Infra · ") && ws.contains("/infra"), "{ws}");
    assert!(r.tools.call("git_clones_list", &json!({})).unwrap().contains("AI IDE workspace “Infra”"));
    // once: the same folder again, or the same name, is refused with the reason
    let again = r.tools.refusal("ide_workspace_add", &json!({"path": "infra"})).unwrap();
    assert!(again.contains("already the workspace") && again.contains("nothing to add"), "{again}");
    std::fs::create_dir_all(r.repos.join("two")).unwrap();
    assert!(r.tools.refusal("ide_workspace_add", &json!({"path": "two", "name": "infra"})).unwrap().contains("already a workspace named"));
    assert!(r.tools.call("ide_workspace_add", &json!({"path": "infra"})).is_err());
    assert_eq!(crate::workspace::Registry::load(&r.env_dir, "alice").items.len(), 1);
}

// ------------------------------------------------------------------------------------------------ the whole request

struct Script {
    turns: Mutex<VecDeque<ModelTurn>>,
}

impl ChatBackend for Script {
    fn complete(&self, _: &[Message]) -> Result<String, String> {
        Err("plain chat unused".into())
    }
    fn complete_tools(&self, _: &[Message], _: &[ToolSpec]) -> Result<ModelTurn, String> {
        self.turns.lock().unwrap().pop_front().ok_or_else(|| "script exhausted".to_string())
    }
}

fn turn(name: &str, args: Value) -> ModelTurn {
    ModelTurn { text: String::new(), calls: vec![ToolCall { id: format!("c-{name}"), name: name.into(), args }] }
}

/// The tools of the rest of the chat: `read_file` reads a real file, and the cluster is a flag.
struct Rest {
    ran: Mutex<Vec<String>>,
    cluster_up: Mutex<bool>,
}

impl Tools for Rest {
    fn defs(&self) -> Vec<ToolDef> {
        let d = |n: &str, risk| ToolDef { spec: ToolSpec { name: n.into(), description: n.into(), schema: json!({"type": "object", "properties": {"path": {"type": "string"}}}) }, risk, untrusted: false };
        vec![d("read_file", Risk::Safe), d("cluster_status", Risk::Safe), d("cluster_start", Risk::Ask)]
    }
    fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        self.ran.lock().unwrap().push(name.to_string());
        match name {
            "read_file" => std::fs::read_to_string(args["path"].as_str().unwrap_or("")).map_err(|e| e.to_string()),
            "cluster_status" => Ok(if *self.cluster_up.lock().unwrap() { "The cluster is running." } else { "The cluster is not running." }.into()),
            "cluster_start" => {
                *self.cluster_up.lock().unwrap() = true;
                Ok("The cluster is starting.".into())
            }
            _ => Err(format!("no tool {name}")),
        }
    }
    fn describe(&self, name: &str, _: &Value) -> String {
        name.into()
    }
}

fn drive(h: &RunHandle, mut verdict: impl FnMut(&str) -> Verdict) -> Vec<RunEvent> {
    let mut out = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(60);
    while Instant::now() < deadline {
        if let Ok(e) = h.events.recv_timeout(Duration::from_millis(50)) {
            if let RunEvent::Approval { id, name, .. } = &e {
                let v = verdict(name);
                h.decide(id, v);
            }
            let done = matches!(e, RunEvent::Final { .. } | RunEvent::Failed { .. } | RunEvent::Stopped { .. });
            out.push(e);
            if done {
                break;
            }
        }
    }
    out
}

fn approvals(e: &[RunEvent]) -> Vec<String> {
    e.iter().filter_map(|x| if let RunEvent::Approval { name, .. } = x { Some(name.clone()) } else { None }).collect()
}

fn results(e: &[RunEvent]) -> Vec<(String, bool, String)> {
    e.iter().filter_map(|x| if let RunEvent::ToolResult { name, ok, text, .. } = x { Some((name.clone(), *ok, text.clone())) } else { None }).collect()
}

fn the_request(r: &Rig, rest: Arc<Rest>, script: Vec<ModelTurn>, verdict: impl FnMut(&str) -> Verdict) -> Vec<RunEvent> {
    let inner: Arc<dyn Tools> = rest;
    let tools: Arc<dyn Tools> = Arc::new(GitWorkTools::with_env(inner, r.env.clone()));
    let backend = Arc::new(Script { turns: Mutex::new(script.into()) });
    let ask = "create workspace in ai ide from this repo, clone submodules, look at the deployment documents and start k3s";
    let h = start_with(backend, tools, vec![Message::system("SYS"), Message::user(ask)], RunLimits::default(), crate::assistrun::Assist::standard(crate::toolblock::ReminderCtx { agent_on: true, browser_policy: "off".into(), engine_installed: false, screen_available: false, loaded: None }));
    drive(&h, verdict)
}

#[test]
fn the_whole_request_clone_with_submodules_workspace_documents_and_k3s_asks_in_order_and_runs_nothing_early() {
    let r = rig("e2e");
    let rest = Arc::new(Rest { ran: Mutex::new(vec![]), cluster_up: Mutex::new(false) });
    let infra = r.repos.join("infra");
    let (rest2, infra2, env_dir) = (rest.clone(), infra.clone(), r.env_dir.clone());
    let doc = infra.join("docs/DEPLOY.md").to_string_lossy().into_owned();
    let script = vec![
        turn("git_clone_repo", clone_args()),
        turn("ide_workspace_add", json!({"path": "infra", "name": "Infra"})),
        turn("read_file", json!({"path": doc})),
        turn("cluster_status", json!({})),
        turn("cluster_start", json!({})),
        ModelTurn { text: "Done: cloned, registered, the deployment document says to run the installer, and the cluster is starting.".into(), calls: vec![] },
    ];
    // at each question, nothing the question is about has happened yet
    let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(vec![]));
    let s2 = seen.clone();
    let ev = the_request(&r, rest.clone(), script, move |name| {
        let state = match name {
            "git_clone_repo" => format!("folder={}", infra2.exists()),
            "ide_workspace_add" => format!("workspaces={} ran={:?}", crate::workspace::Registry::load(&env_dir, "alice").items.len(), rest2.ran.lock().unwrap()),
            "cluster_start" => format!("up={} ran={:?}", *rest2.cluster_up.lock().unwrap(), rest2.ran.lock().unwrap()),
            other => panic!("unexpected question {other}"),
        };
        s2.lock().unwrap().push(format!("{name}: {state}"));
        Verdict::Approve
    });
    assert_eq!(approvals(&ev), ["git_clone_repo", "ide_workspace_add", "cluster_start"], "{ev:?}");
    let seen = seen.lock().unwrap().clone();
    assert_eq!(seen[0], "git_clone_repo: folder=false", "nothing cloned before the yes");
    assert_eq!(seen[1], "ide_workspace_add: workspaces=0 ran=[]", "nothing registered before the yes");
    assert_eq!(seen[2], "cluster_start: up=false ran=[\"read_file\", \"cluster_status\"]", "the cluster is not started before the yes; the free steps ran without asking");
    let res = results(&ev);
    assert_eq!(res.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["git_clone_repo", "ide_workspace_add", "read_file", "cluster_status", "cluster_start"]);
    assert!(res.iter().all(|x| x.1), "{res:?}");
    assert!(res[0].2.contains("Its 2 submodule(s)") && res[1].2.contains("“Infra”") && res[2].2.contains("Deploy with k3s") && res[3].2.contains("not running"), "{res:?}");
    assert!(*rest.cluster_up.lock().unwrap());
    assert!(infra.join("docs/DEPLOY.md").is_file());
    assert!(git_log(&r).contains("--recurse-submodules"));
    assert_eq!(crate::workspace::Registry::load(&r.env_dir, "alice").items[0].name, "Infra");
    assert!(ev.iter().any(|e| matches!(e, RunEvent::Final { text } if text.starts_with("Done:"))));
    let a = audit_text(&r);
    assert!(a.contains("assistant.git.clone") && a.contains("ide.workspace.add") && !a.contains(TOKEN));
}

#[test]
fn a_denied_clone_changes_nothing_and_the_later_steps_are_not_taken() {
    let r = rig("denied");
    let rest = Arc::new(Rest { ran: Mutex::new(vec![]), cluster_up: Mutex::new(false) });
    let script = vec![turn("git_clone_repo", clone_args()), ModelTurn { text: "You declined the clone, so I stopped.".into(), calls: vec![] }];
    let ev = the_request(&r, rest.clone(), script, |_| Verdict::Deny);
    assert_eq!(approvals(&ev), ["git_clone_repo"]);
    assert!(results(&ev)[0].2.contains("denied"), "{:?}", results(&ev));
    assert!(!r.repos.exists(), "no folder was made");
    assert!(git_log(&r).is_empty(), "git never ran");
    assert!(audit_text(&r).is_empty(), "nothing was audited as done: {}", audit_text(&r));
    assert!(crate::workspace::Registry::load(&r.env_dir, "alice").items.is_empty());
    assert!(rest.ran.lock().unwrap().is_empty() && !*rest.cluster_up.lock().unwrap());
    assert!(crate::workspace::Registry::load(&r.env_dir, "alice").items.is_empty());
}

// ------------------------------------------------------------------------------------------------ with the real git

fn have_git() -> bool {
    std::process::Command::new("git").arg("--version").output().is_ok()
}

fn git(dir: &Path, args: &[&str]) {
    let o = std::process::Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "init.defaultBranch=main", "-c", "protocol.file.allow=always"]).args(args).current_dir(dir).env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap();
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
}

#[test]
fn the_real_git_clones_a_repository_with_its_submodule_only_when_asked() {
    if !have_git() {
        eprintln!("skipped: no git");
        return;
    }
    let r = build("real", |_, _| {}, true, true);
    let sub = r.base.join("sub-work");
    std::fs::create_dir_all(&sub).unwrap();
    git(&sub, &["init", "-q"]);
    std::fs::write(sub.join("inner.txt"), "inner\n").unwrap();
    git(&sub, &["add", "."]);
    git(&sub, &["commit", "-q", "-m", "inner"]);
    let main = r.base.join("main-work");
    std::fs::create_dir_all(&main).unwrap();
    git(&main, &["init", "-q"]);
    std::fs::write(main.join("README.md"), "main\n").unwrap();
    git(&main, &["add", "."]);
    git(&main, &["commit", "-q", "-m", "main"]);
    git(&main, &["submodule", "add", "-q", sub.to_str().unwrap(), "deps/sub"]);
    git(&main, &["commit", "-q", "-m", "with a submodule"]);
    let url = main.to_string_lossy().into_owned();
    let plain = r.tools.call("git_clone_repo", &json!({"url": url})).unwrap();
    assert!(plain.contains("1 submodule(s) in .gitmodules that were not cloned") || plain.contains("submodule"), "{plain}");
    assert!(r.repos.join("main-work/README.md").is_file());
    assert!(!r.repos.join("main-work/deps/sub/inner.txt").exists(), "off by default: the submodule folder stays empty");
    let full = r.tools.call("git_clone_repo", &json!({"url": url, "submodules": true})).unwrap();
    assert!(full.contains("Its 1 submodule(s)"), "{full}");
    assert!(r.repos.join("main-work-2/deps/sub/inner.txt").is_file(), "{full}");
}

// ------------------------------------------------------------------------------------------------ the repository tools (F-SDK-1520)

/// A clone `alpha` with a scripted git: on main, one staged file and one not staged.
fn rig_with_clone(tag: &str) -> Rig {
    let r = rig(tag);
    std::fs::create_dir_all(r.repos.join("alpha").join(".git")).unwrap();
    let f = &r.runner;
    f.answer("symbolic-ref --short -q HEAD", "main\n");
    f.answer("remote get-url origin", "https://git.example.org/team/alpha.git\n");
    f.answer("status --porcelain=v2 --branch", "# branch.oid abc\n# branch.head main\n# branch.upstream origin/main\n# branch.ab +2 -1\n1 M. N... 100644 100644 100644 aaa bbb src/main.rs\n1 .M N... 100644 100644 100644 aaa bbb docs/a.md\n");
    f.answer("log --skip=0 -n3", "aaaaaaaa11\u{1f}Amy\u{1f}1791335444\u{1f}Fix the thing\n\nBecause.\u{1e}bbbbbbbb22\u{1f}Ben\u{1f}1791335000\u{1f}Start\u{1e}");
    f.answer("diff HEAD", "diff --git a/docs/a.md b/docs/a.md\n--- a/docs/a.md\n+++ b/docs/a.md\n@@ -1 +1,2 @@\n keep\n+added\n");
    f.answer("add -A", "");
    f.answer("restore --staged", "");
    f.answer("rev-parse --short HEAD", "abc1234\n");
    f.answer("commit", "");
    r
}

fn writes(r: &Rig) -> Vec<String> {
    r.runner.lines().into_iter().filter(|l| [" add ", " restore ", " commit "].iter().any(|w| l.contains(w))).collect()
}

#[test]
fn the_repository_tools_are_offered_with_the_git_tile_the_reads_are_free_and_the_changes_always_ask() {
    let r = rig("rt-risk");
    let defs = r.tools.defs();
    let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap_or_else(|| panic!("{n} missing")).risk;
    for t in ["git_status", "git_log", "git_diff"] {
        assert_eq!(risk(t), Risk::Safe, "{t}");
        assert_eq!(crate::toolblock::group_of(t), crate::toolblock::Group::Workspace);
    }
    for t in ["git_stage", "git_unstage", "git_commit"] {
        assert_eq!(risk(t), Risk::Ask, "{t}");
        assert!(hard_ask(t, &json!({})).is_some() && !r.tools.approved_always(t) && r.tools.grant_blocker(t, &json!({})).is_some(), "{t} asks every time");
    }
    assert!(crate::toolblock::intent_groups("commit my staged changes").contains(&crate::toolblock::Group::Workspace));
    assert!(PROMPT_RULE.contains("git_commit") && PROMPT_RULE.contains("never put a secret in a message"));
    // an account without the Git tile does not see them and is refused
    let r = rig_with("rt-role", |p, _| { p.apps.remove(&App::Git); }, false);
    let names: Vec<String> = r.tools.defs().iter().map(|d| d.spec.name.clone()).collect();
    assert!(!names.iter().any(|n| n.starts_with("git_")), "{names:?}");
    assert!(r.tools.call("git_status", &json!({"repo": "alpha"})).unwrap_err().contains("may not use Git"));
    assert!(r.tools.refusal("git_commit", &json!({"repo": "alpha", "message": "x"})).unwrap().contains("may not use Git"));
}

#[test]
fn status_log_and_diff_read_a_clone_by_name_and_write_nothing() {
    let r = rig_with_clone("rt-read");
    let s = r.tools.call("git_status", &json!({"repo": "alpha"})).unwrap();
    for w in ["alpha: on main", "tracks origin/main: 2 ahead, 1 behind", "Changed files (2):", "M  src/main.rs (changed, staged)", "M  docs/a.md (changed, not staged)"] {
        assert!(s.contains(w), "missing `{w}` in\n{s}");
    }
    let l = r.tools.call("git_log", &json!({"repo": "ALPHA", "count": 2})).unwrap();
    assert!(l.contains("aaaaaaa · 2026-10-07 01:10 · Amy · Fix the thing") && l.contains("Start"), "{l}");
    let d = r.tools.call("git_diff", &json!({"repo": "alpha", "path": "docs/a.md"})).unwrap();
    assert!(d.contains("alpha docs/a.md: 1 file · +1 -0") && d.contains("+added"), "{d}");
    assert!(r.tools.call("git_diff", &json!({"repo": "alpha"})).unwrap_err().contains("give `path`"));
    assert!(r.tools.call("git_diff", &json!({"repo": "alpha", "path": "../x"})).is_err());
    let e = r.tools.call("git_status", &json!({"repo": "nope"})).unwrap_err();
    assert!(e.contains("there is no clone called nope") && e.contains("alpha"), "{e}");
    assert!(r.tools.call("git_status", &json!({})).unwrap_err().contains("give `repo`"));
    assert!(writes(&r).is_empty(), "{:?}", r.runner.lines());
    assert!(r.tools.preview("git_status", &json!({"repo": "alpha"})).is_none() && r.tools.refusal("git_log", &json!({"repo": "alpha"})).is_none());
}

#[test]
fn stage_and_unstage_show_the_files_on_the_card_run_only_those_and_leave_an_audit_line() {
    let r = rig_with_clone("rt-stage");
    let card = r.tools.preview("git_stage", &json!({"repo": "alpha", "paths": ["docs/a.md"]})).unwrap();
    assert!(card.starts_with("Stage 1 file in the clone “alpha”.") && card.contains("• M  docs/a.md") && card.contains("nothing else changes"), "{card}");
    assert_eq!(r.tools.describe("git_stage", &json!({"repo": "alpha", "paths": ["docs/a.md"]})), "Stage 1 file in the clone “alpha”.");
    assert!(writes(&r).is_empty(), "looking at the card writes nothing");
    assert_eq!(r.tools.call("git_stage", &json!({"repo": "alpha", "paths": ["docs/a.md"]})).unwrap(), "Staged 1 file in alpha.");
    assert!(r.runner.lines().iter().any(|l| l.ends_with("add -A -- docs/a.md")));
    assert_eq!(r.tools.call("git_unstage", &json!({"repo": "alpha", "paths": ["src/main.rs"]})).unwrap(), "Unstaged 1 file in alpha.");
    assert!(r.runner.lines().iter().any(|l| l.ends_with("restore --staged -- src/main.rs")));
    let all = r.tools.preview("git_stage", &json!({"repo": "alpha", "all": true})).unwrap();
    assert!(all.starts_with("Stage 1 file in the clone") && all.contains("docs/a.md") && !all.contains("src/main.rs"), "{all}");
    let a = audit_text(&r);
    assert!(a.contains("assistant.git.stage local alpha 1 file") && a.contains("assistant.git.unstage local alpha 1 file"), "{a}");
    // what the card would refuse is refused before git is asked
    let n = writes(&r).len();
    for (args, why) in [(json!({"repo": "alpha", "paths": ["src/main.rs"]}), "already staged"), (json!({"repo": "alpha", "paths": ["nothing.txt"]}), "not a changed file"), (json!({"repo": "alpha", "paths": []}), "Choose a file first."), (json!({"repo": "alpha", "paths": ["../etc/passwd"]}), "not one that can be given to git")] {
        let e = r.tools.refusal("git_stage", &args).unwrap_or_else(|| panic!("{args} was not refused"));
        assert!(e.contains(why), "{e}");
        assert!(r.tools.call("git_stage", &args).is_err());
    }
    assert!(r.tools.refusal("git_unstage", &json!({"repo": "alpha", "paths": ["docs/a.md"]})).unwrap().contains("is not staged"));
    assert_eq!(writes(&r).len(), n, "refused calls never reached git");
}

#[test]
fn a_commit_card_lists_the_staged_files_and_the_message_and_runs_with_no_hook_and_no_push() {
    let r = rig_with_clone("rt-commit");
    let args = json!({"repo": "alpha", "message": "Fix the thing\n\nBecause the old one was wrong."});
    let card = r.tools.preview("git_commit", &args).unwrap();
    assert!(card.starts_with("Commit 1 file on main in the clone “alpha”.") && card.contains("• M  src/main.rs") && card.contains("• Message: Fix the thing") && card.contains("Nothing is pushed"), "{card}");
    assert!(!card.contains("docs/a.md"), "only what is staged is committed: {card}");
    assert!(writes(&r).is_empty());
    let done = r.tools.call("git_commit", &args).unwrap();
    assert!(done.starts_with("Committed abc1234 in alpha (1 file). It is not pushed"), "{done}");
    let line = r.runner.lines().into_iter().find(|l| l.contains(" commit ")).unwrap();
    assert!(line.contains("core.hooksPath=/dev/null") && line.contains("--no-verify") && line.contains("Because the old one was wrong."), "{line}");
    assert!(!r.runner.lines().iter().any(|l| [" push ", " pull ", " fetch ", " checkout ", " reset "].iter().any(|w| l.contains(w))));
    assert!(audit_text(&r).contains("assistant.git.commit local alpha 1 file"));
    // nothing to say, nothing staged, a secret in the message
    assert!(r.tools.refusal("git_commit", &json!({"repo": "alpha", "message": "  "})).unwrap().contains("Write a message"));
    assert!(r.tools.refusal("git_commit", &json!({"repo": "alpha", "message": format!("use {TOKEN}")})).unwrap().contains("looks like a token"));
    assert!(!audit_text(&r).contains(TOKEN));
}

#[test]
fn a_commit_is_refused_without_staged_files_and_without_write_rights() {
    let r = rig_with_clone("rt-nostage");
    r.runner.forget();
    r.runner.answer("symbolic-ref --short -q HEAD", "main\n");
    r.runner.answer("status --porcelain=v2 --branch", "# branch.head main\n1 .M N... 100644 100644 100644 aaa bbb a.txt\n");
    let e = r.tools.refusal("git_commit", &json!({"repo": "alpha", "message": "x"})).unwrap();
    assert_eq!(e, "Nothing is staged: stage the files to commit first.");
    let r = rig_with("rt-nowrite", |p, base| { p.fs_write = vec![base.join("elsewhere").to_string_lossy().into_owned()]; }, false);
    std::fs::create_dir_all(r.repos.join("alpha").join(".git")).unwrap();
    r.runner.answer("symbolic-ref --short -q HEAD", "main\n");
    let e = r.tools.refusal("git_stage", &json!({"repo": "alpha", "paths": ["a"]})).unwrap();
    assert!(e.contains("may not write in the Repositories folder"), "{e}");
    assert!(writes(&r).is_empty());
}

#[test]
fn the_real_git_stages_unstages_and_commits_in_a_temporary_repository_and_a_hook_of_the_clone_does_not_run() {
    if !have_git() {
        eprintln!("skipped: no git");
        return;
    }
    use crate::gitbrowse::LocalRepo;
    let base = std::fs::canonicalize(crate::testdir::short("gw", "realwrite")).unwrap();
    let dir = base.join("repo");
    std::fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q"]);
    git(&dir, &["config", "user.name", "Tester"]);
    git(&dir, &["config", "user.email", "t@example.org"]);
    // a hook that would stop every commit and leave a mark: it must not run
    let hook = dir.join(".git/hooks/pre-commit");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\nexit 1\n", base.join("hook-ran").display())).unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    let repo = LocalRepo::new(Arc::new(crate::wsexec::System), &dir, &base);
    std::fs::write(dir.join("a.txt"), "one\n").unwrap();
    std::fs::write(dir.join("b.txt"), "two\n").unwrap();
    // nothing staged: git's own refusal is said, not hidden
    assert!(repo.commit("empty").is_err());
    repo.stage(&["a.txt".to_string()]).unwrap();
    let w = repo.working().unwrap();
    let a = w.changes.iter().find(|c| c.path == "a.txt").unwrap();
    let b = w.changes.iter().find(|c| c.path == "b.txt").unwrap();
    assert!(a.staged && !a.unstaged && !b.staged && b.unstaged);
    repo.unstage(&["a.txt".to_string()]).unwrap();
    assert!(!repo.working().unwrap().changes.iter().find(|c| c.path == "a.txt").unwrap().staged);
    repo.stage(&["a.txt".to_string()]).unwrap();
    let sha = repo.commit("First commit\n\nWith a body.").unwrap();
    assert!(!sha.is_empty() && !base.join("hook-ran").exists(), "the commit went through and the clone's hook did not run");
    let (log, more) = repo.commits_page("HEAD", 0, 5).unwrap();
    assert!(!more && log.len() == 1 && log[0].subject() == "First commit" && log[0].message.contains("With a body."), "{log:?}");
    // b.txt is still not staged, a deleted file is staged as deleted
    assert!(repo.working().unwrap().changes.iter().any(|c| c.path == "b.txt" && c.unstaged && !c.staged));
    std::fs::remove_file(dir.join("a.txt")).unwrap();
    repo.stage(&["a.txt".to_string()]).unwrap();
    let w = repo.working().unwrap();
    assert!(w.changes.iter().any(|c| c.path == "a.txt" && c.staged && c.kind == crate::gitbrowse::ChangeKind::Deleted), "{:?}", w.changes);
    // a path that leaves the folder is not given to git
    assert!(repo.stage(&["../x".to_string()]).is_err() && repo.unstage(&[]).is_err() && repo.commit("  ").is_err());
}

/// F-SDK-1521: the assistant's own tools through the real `git` program in a real local repository (no scripted answers): the card, the
/// stage, the commit and the reads all describe what git itself did, a hook of the clone never runs and nothing is pushed.
#[test]
fn the_tools_read_stage_and_commit_a_real_local_repository_and_a_hook_of_the_clone_does_not_run() {
    if !have_git() {
        eprintln!("skipped: no git");
        return;
    }
    let r = build("rt-realtools", |_, _| {}, true, true);
    let dir = r.repos.join("alpha");
    std::fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q"]);
    git(&dir, &["config", "user.name", "Tester"]);
    git(&dir, &["config", "user.email", "t@example.org"]);
    std::fs::write(dir.join("keep.txt"), "keep\n").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "Start"]);
    // a hook that would stop every commit and leave a mark: it must not run
    let hook = dir.join(".git/hooks/pre-commit");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\nexit 1\n", r.base.join("hook-ran").display())).unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(dir.join("keep.txt"), "keep\nmore\n").unwrap();
    std::fs::write(dir.join("new.txt"), "new\n").unwrap();
    let s = r.tools.call("git_status", &json!({"repo": "alpha"})).unwrap();
    assert!(s.contains("alpha: on main") && s.contains("Changed files (2):") && s.contains("keep.txt (changed, not staged)") && s.contains("new.txt"), "{s}");
    let d = r.tools.call("git_diff", &json!({"repo": "alpha", "path": "keep.txt"})).unwrap();
    assert!(d.contains("+more"), "{d}");
    assert_eq!(r.tools.call("git_stage", &json!({"repo": "alpha", "paths": ["keep.txt"]})).unwrap(), "Staged 1 file in alpha.");
    let staged = String::from_utf8(std::process::Command::new("git").args(["diff", "--cached", "--name-only"]).current_dir(&dir).output().unwrap().stdout).unwrap();
    assert_eq!(staged.trim(), "keep.txt", "git itself says only the one file is staged");
    let args = json!({"repo": "alpha", "message": "Add more\n\nA body line."});
    let card = r.tools.preview("git_commit", &args).unwrap();
    assert!(card.contains("keep.txt") && !card.contains("new.txt"), "{card}");
    let done = r.tools.call("git_commit", &args).unwrap();
    assert!(done.starts_with("Committed ") && done.contains("(1 file)"), "{done}");
    assert!(!r.base.join("hook-ran").exists(), "the clone's own hook did not run");
    let head = String::from_utf8(std::process::Command::new("git").args(["log", "-1", "--format=%s"]).current_dir(&dir).output().unwrap().stdout).unwrap();
    assert_eq!(head.trim(), "Add more");
    let l = r.tools.call("git_log", &json!({"repo": "alpha", "count": 2})).unwrap();
    assert!(l.contains("Add more") && l.contains("Start"), "{l}");
    let left = r.tools.call("git_status", &json!({"repo": "alpha"})).unwrap();
    assert!(left.contains("Changed files (1):") && left.contains("new.txt") && !left.contains("keep.txt"), "{left}");
    assert!(audit_text(&r).contains("assistant.git.commit local alpha 1 file"));
}

#[test]
fn an_ssh_address_is_cloned_only_with_a_vault_key_bound_to_its_host_and_the_card_names_the_key_never_its_content() {
    let r = rig("sshkey");
    let keys = GitKeys::new(&r.base.join("ssh"), r.store.clone(), Arc::new(|_, _| {}), Arc::new(Session::default()));
    let k = keys.generate("gitea", "test").unwrap();
    // a key alone is not enough: the host must be bound to it
    let args = json!({"url": "ssh://git@git.example.org:30022/ops/infra.git"});
    assert!(r.tools.refusal("git_clone_repo", &args).unwrap().contains("no SSH key is bound to git.example.org"));
    keys.set_host_key("git.example.org", "gitea").unwrap();
    assert_eq!(r.tools.refusal("git_clone_repo", &args), None, "a bound host is cloned from");
    let card = r.tools.preview("git_clone_repo", &args).unwrap();
    assert!(card.contains("your SSH key “gitea” from your vault, for git.example.org"), "{card}");
    assert!(card.contains("host key must already be trusted"), "{card}");
    assert!(!card.contains(&k.public.to_string()) && !card.contains("PRIVATE KEY"), "the card names the key, never its content: {card}");
    // another host stays refused
    assert!(r.tools.refusal("git_clone_repo", &json!({"url": "ssh://git@other.example.org/a/b.git"})).unwrap().contains("no SSH key is bound to other.example.org"));
}

// ------------------------------------------------------------------------------------------------ git_push_work

fn hostkey(host: &str, seed: u8) -> crate::ssh::HostKey {
    let mut blob = Vec::new();
    crate::sshkey::put_str(&mut blob, b"ssh-ed25519");
    crate::sshkey::put_str(&mut blob, &[seed; 32]);
    crate::ssh::HostKey { pattern: host.into(), kind: "ssh-ed25519".into(), b64: crate::sshkey::b64(&blob) }
}

/// A clone `alpha` on the branch `work/topic` with two commits not on origin, whose origin is `origin`.
fn push_setup(r: &Rig, origin: &str) {
    std::fs::create_dir_all(r.repos.join("alpha").join(".git")).unwrap();
    let f = &r.runner;
    f.answer("symbolic-ref --short -q HEAD", "work/topic\n");
    f.answer("remote get-url origin", &format!("{origin}\n"));
    f.answer("rev-list --count HEAD --not --remotes=origin", "2\n");
}

fn push_rig(tag: &str, origin: &str) -> Rig {
    let r = rig_with(tag, |_, _| {}, true);
    push_setup(&r, origin);
    r
}

fn pushed(r: &Rig) -> Vec<String> {
    r.runner.lines().into_iter().filter(|l| l.contains(" push ")).collect()
}

#[test]
fn the_push_branch_rules_allow_only_work_branches_and_refuse_everything_else_in_words() {
    for ok in ["work/x", "split/ide-split", "task/a.b_c-d", "feat/a/b/c", "fix/1", "work/v1.2.3", &format!("work/{}", "a".repeat(80))] {
        assert_eq!(push_branch_check(ok), Ok(()), "{ok}");
    }
    let person = "belong to the person";
    for (bad, why) in [
        ("main", person), ("master", person), ("release/alpha.12", person), ("HEAD", person), ("release/x", person),
        ("refs/tags/v1", "tag"), ("tags/v1", "tag"), ("refs/heads/work/x", "refs/"),
        (":work/x", "delete"), ("+work/x", "force"), ("", "give"),
        ("work/", "must be named"), ("work", "must be named"), ("/work/x", "must be named"), ("work/x/", "must be named"), ("work//x", "must be named"),
        ("work/../x", "must be named"), ("work/a..b", "must be named"), ("work/x.lock", "must be named"), ("work/x.", "must be named"), ("work/.hidden", "must be named"),
        ("Work/x", "must be named"), ("workx/y", "must be named"), ("other/x", "must be named"), ("feature/x", "must be named"),
        ("work/a b", "must be named"), ("work/a~b", "must be named"), ("work/a^b", "must be named"), ("work/a:b", "must be named"), ("work/a*", "must be named"), ("work/a@{1}", "must be named"), ("work/-x", "must be named"),
        (&format!("work/{}", "a".repeat(81)), "must be named"),
    ] {
        let e = push_branch_check(bad).expect_err(bad);
        assert!(e.contains(why), "{bad}: {e}");
    }
}

#[test]
fn git_push_is_offered_with_the_git_tile_only_names_a_repo_and_a_branch_and_always_asks() {
    let r = rig("push-risk");
    let defs = r.tools.defs();
    let d = defs.iter().find(|d| d.spec.name == "git_push_work").expect("git_push_work is offered");
    assert_eq!(d.risk, Risk::Ask);
    assert_eq!(d.spec.schema["required"], json!(["repo"]));
    let mut props: Vec<&String> = d.spec.schema["properties"].as_object().unwrap().keys().collect();
    props.sort();
    assert_eq!(props, ["branch", "repo"], "no remote, no url, no force, no tags: the model cannot name them");
    assert!(WRITE_TOOLS.contains(&"git_push_work") && hard_ask("git_push_work", &json!({})).is_some());
    assert!(!r.tools.approved_always("git_push_work") && r.tools.grant_blocker("git_push_work", &json!({})).unwrap().contains("pushing"));
    assert_eq!(crate::toolblock::group_of("git_push_work"), crate::toolblock::Group::Workspace);
    assert!(PROMPT_RULE.contains("git_push_work"));
    let r = rig_with("push-role", |p, _| { p.apps.remove(&App::Git); }, false);
    assert!(!r.tools.defs().iter().any(|d| d.spec.name == "git_push_work"));
    assert!(r.tools.refusal("git_push_work", &json!({"repo": "alpha"})).unwrap().contains("may not use Git"));
}

#[test]
fn a_push_names_nothing_but_the_repo_and_the_branch_and_refuses_everything_else() {
    let r = push_rig("push-args", "https://git.example.org/team/alpha.git");
    for extra in ["remote", "url", "force", "tags", "refspec", "mirror"] {
        let e = r.tools.refusal("git_push_work", &json!({"repo": "alpha", extra: "x"})).unwrap();
        assert!(e.contains("only `repo` and `branch`") && e.contains("origin") && e.contains("never a force"), "{extra}: {e}");
    }
    for b in ["main", "release/alpha.12", "HEAD", ":work/topic", "+work/topic", "refs/tags/v1"] {
        assert!(r.tools.refusal("git_push_work", &json!({"repo": "alpha", "branch": b})).is_some(), "{b}");
        assert!(r.tools.call("git_push_work", &json!({"repo": "alpha", "branch": b})).is_err(), "{b}");
    }
    // a work branch that is not the one checked out is not pushed (the count on the card would be a guess)
    let e = r.tools.refusal("git_push_work", &json!({"repo": "alpha", "branch": "work/other"})).unwrap();
    assert!(e.contains("work/topic") && e.contains("checked out"), "{e}");
    assert!(r.tools.refusal("git_push_work", &json!({"repo": "alpha", "branch": TOKEN})).unwrap().contains("looks like a token"));
    assert!(r.tools.refusal("git_push_work", &json!({})).unwrap().contains("give `repo`"));
    assert!(r.tools.refusal("git_push_work", &json!({"repo": "nope"})).unwrap().contains("there is no clone called nope"));
    assert!(pushed(&r).is_empty(), "{:?}", r.runner.lines());
}

#[test]
fn a_push_is_refused_without_an_origin_a_branch_a_plain_push_address_something_to_send_or_a_way_to_sign_in() {
    // https without a saved connection: nothing could sign in
    let r = push_rig("push-noconn", "https://git.example.org/team/alpha.git");
    let e = r.tools.refusal("git_push_work", &json!({"repo": "alpha"})).unwrap();
    assert!(e.contains("no saved Git connection with a token for git.example.org"), "{e}");
    // http is not encrypted
    let r = push_rig("push-http", "http://git.example.org/team/alpha.git");
    assert!(r.tools.refusal("git_push_work", &json!({"repo": "alpha"})).unwrap().contains("not encrypted"));
    // no origin
    let r = rig_with("push-noorigin", |_, _| {}, true);
    std::fs::create_dir_all(r.repos.join("alpha").join(".git")).unwrap();
    r.runner.answer("symbolic-ref --short -q HEAD", "work/topic\n");
    assert!(r.tools.refusal("git_push_work", &json!({"repo": "alpha"})).unwrap().contains("has no origin"));
    // detached head
    let r = rig_with("push-detached", |_, _| {}, true);
    std::fs::create_dir_all(r.repos.join("alpha").join(".git")).unwrap();
    r.runner.answer("remote get-url origin", "/srv/git/alpha.git\n");
    assert!(r.tools.refusal("git_push_work", &json!({"repo": "alpha"})).unwrap().contains("no branch is checked out"));
    // the clone sends pushes somewhere else than origin shows
    let r = push_rig("push-pushurl", "/srv/git/alpha.git");
    r.runner.answer("config --get-all remote.origin.pushurl", "ssh://git@other.example.net/x.git\n");
    let e = r.tools.refusal("git_push_work", &json!({"repo": "alpha"})).unwrap();
    assert!(e.contains("pushurl") && e.contains("somewhere else"), "{e}");
    let r = push_rig("push-insteadof", "/srv/git/alpha.git");
    r.runner.answer("config --get-regexp", "url.ssh://other.example.net/.pushinsteadof /srv/\n");
    assert!(r.tools.refusal("git_push_work", &json!({"repo": "alpha"})).unwrap().contains("somewhere else"));
    // nothing to send
    let r = rig_with("push-zero", |_, _| {}, true);
    push_setup(&r, "/srv/git/alpha.git");
    r.runner.forget();
    r.runner.answer("symbolic-ref --short -q HEAD", "work/topic\n");
    r.runner.answer("remote get-url origin", "/srv/git/alpha.git\n");
    r.runner.answer("rev-list --count", "0\n");
    assert!(r.tools.refusal("git_push_work", &json!({"repo": "alpha"})).unwrap().contains("nothing to push"));
    // a host the account may not reach
    let r = rig_with("push-host", |p, _| { p.net_hosts = vec!["other.example.org".into()]; }, true);
    push_setup(&r, "https://git.example.org/team/alpha.git");
    assert!(r.tools.refusal("git_push_work", &json!({"repo": "alpha"})).unwrap().contains("may not reach git.example.org"));
    // no write rights in the Repositories folder
    let r = rig_with("push-nowrite", |p, base| { p.fs_write = vec![base.join("elsewhere").to_string_lossy().into_owned()]; }, true);
    push_setup(&r, "/srv/git/alpha.git");
    assert!(r.tools.refusal("git_push_work", &json!({"repo": "alpha"})).unwrap().contains("may not write in the Repositories folder"));
    assert!(pushed(&r).is_empty());
}

#[test]
fn an_ssh_push_card_names_the_remote_host_the_branch_the_count_and_the_key_never_its_content() {
    let r = push_rig("push-card", "ssh://git@git.example.org:30022/team/alpha.git");
    let args = json!({"repo": "alpha"});
    assert!(r.tools.refusal("git_push_work", &args).unwrap().contains("no SSH key is bound to git.example.org"));
    let keys = GitKeys::new(&r.base.join("ssh"), r.store.clone(), Arc::new(|_, _| {}), Arc::new(Session::default()));
    let k = keys.generate("gitea", "test").unwrap();
    keys.set_host_key("git.example.org", "gitea").unwrap();
    assert_eq!(r.tools.refusal("git_push_work", &args), None);
    let card = r.tools.preview("git_push_work", &args).unwrap();
    for w in ["Push work/topic of the clone “alpha” to git.example.org", "Remote: origin at git.example.org", "Branch: work/topic", "Commits going out: 2", "your SSH key “gitea” from your vault", "never a force", "no tags", "only you trust a host", "Git tile"] {
        assert!(card.contains(w), "missing `{w}` in\n{card}");
    }
    assert!(!card.contains(&k.public.to_string()) && !card.contains("PRIVATE KEY") && !card.contains("git@"), "the key by name, never its content; no user part of the address: {card}");
    assert_eq!(r.tools.describe("git_push_work", &args), "Push work/topic of the clone “alpha” to git.example.org, 2 commits.");
    assert!(r.tools.describe("git_push_work", &json!({"repo": "alpha", "branch": "main"})).contains("invalid"));
    assert!(pushed(&r).is_empty(), "looking at the card sends nothing");
}

#[test]
fn a_push_to_a_host_whose_key_is_unknown_or_changed_is_refused_and_nothing_is_sent() {
    for (tag, trusted) in [("push-hk-new", None), ("push-hk-changed", Some(1u8))] {
        let probe: crate::gitjobs::Probe = Arc::new(|h, _| Ok(vec![hostkey(h, 9)]));
        let r = build_probe(tag, |_, _| {}, true, false, probe);
        push_setup(&r, "ssh://git@git.example.org/team/alpha.git");
        let keys = GitKeys::new(&r.base.join("ssh"), r.store.clone(), Arc::new(|_, _| {}), Arc::new(Session::default()));
        keys.generate("gitea", "test").unwrap();
        keys.set_host_key("git.example.org", "gitea").unwrap();
        if let Some(seed) = trusted {
            keys.known_hosts().trust("git.example.org", 22, &[hostkey("git.example.org", seed)]).unwrap();
        }
        let e = r.tools.call("git_push_work", &json!({"repo": "alpha"})).unwrap_err();
        assert!(e.contains("Only the person trusts a host") && e.contains("Git tile"), "{tag}: {e}");
        if trusted.is_some() {
            assert!(e.contains("CHANGED"), "{e}");
        }
        assert!(!git_log(&r).contains("push"), "git never ran a push: {}", git_log(&r));
    }
}

#[test]
fn an_approved_push_runs_the_fixed_argv_for_origin_only_and_audits_names() {
    let r = push_rig("push-run", "/srv/git/alpha.git");
    let args = json!({"repo": "alpha", "branch": "work/topic"});
    let card = r.tools.preview("git_push_work", &args).unwrap();
    assert!(card.contains("Push work/topic of the clone “alpha” to a local path") && card.contains("Commits going out: 2") && card.contains("Signs in with: nothing"), "{card}");
    let done = r.tools.call("git_push_work", &args).unwrap();
    assert!(done.starts_with("Pushed work/topic of alpha to a local path (2 commits)."), "{done}");
    let log = git_log(&r);
    let argv = log.lines().find(|l| l.starts_with("ARGV: push")).unwrap_or_else(|| panic!("no push in\n{log}"));
    assert_eq!(argv, "ARGV: push --set-upstream --progress origin work/topic");
    for bad in ["--force", "-f ", "--tags", "--mirror", "--delete", "+"] {
        assert!(!log.contains(bad), "{bad} in {log}");
    }
    let a = audit_text(&r);
    assert!(a.contains("assistant.git.push") && a.contains("alpha work/topic 2 commits"), "{a}");
    assert!(!a.contains("/srv/git"), "names only: {a}");
    // the default branch is the one checked out
    assert!(r.tools.call("git_push_work", &json!({"repo": "alpha"})).is_ok());
}

/// F-SDK-7414 (Test 70, 2026-12-16): the real `git` program pushes a work branch of a real clone to a real bare repository on disk (the clone's `origin`), a branch named
/// `main` and a clone whose `origin` has a different `pushurl` are refused and the bare repository is untouched, and the audit line names no path.
#[test]
fn the_real_git_pushes_a_work_branch_to_a_real_bare_origin_and_never_main() {
    if !have_git() {
        eprintln!("skipped: no git");
        return;
    }
    let r = build("rt-realpush", |_, _| {}, true, true);
    let bare = r.base.join("origin.git");
    std::fs::create_dir_all(&bare).unwrap();
    git(&bare, &["init", "-q", "--bare"]);
    let dir = r.repos.join("alpha");
    std::fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q"]);
    std::fs::write(dir.join("a.txt"), "one\n").unwrap();
    git(&dir, &["add", "."]);
    git(&dir, &["commit", "-q", "-m", "Start"]);
    git(&dir, &["remote", "add", "origin", bare.to_str().unwrap()]);
    git(&dir, &["checkout", "-q", "-b", "work/topic"]);
    std::fs::write(dir.join("a.txt"), "one\ntwo\n").unwrap();
    git(&dir, &["commit", "-q", "-am", "Second"]);
    let heads = |b: &Path| String::from_utf8(std::process::Command::new("git").args(["for-each-ref", "--format=%(refname)"]).current_dir(b).output().unwrap().stdout).unwrap();
    assert_eq!(heads(&bare).trim(), "", "the origin starts empty");
    // main is refused in words and nothing arrives
    let e = r.tools.call("git_push_work", &json!({"repo": "alpha", "branch": "main"})).unwrap_err();
    assert!(e.contains("belong to the person"), "{e}");
    assert_eq!(heads(&bare).trim(), "", "a refused push sent nothing");
    // the work branch goes out through the real program
    let card = r.tools.preview("git_push_work", &json!({"repo": "alpha"})).unwrap();
    assert!(card.contains("work/topic") && card.contains("a local path"), "{card}");
    let done = r.tools.call("git_push_work", &json!({"repo": "alpha"})).unwrap();
    assert!(done.starts_with("Pushed work/topic of alpha to a local path (2 commits)."), "{done}");
    assert_eq!(heads(&bare).trim(), "refs/heads/work/topic", "only the work branch is there: {}", heads(&bare));
    let tip = |d: &Path, rev: &str| String::from_utf8(std::process::Command::new("git").args(["rev-parse", rev]).current_dir(d).output().unwrap().stdout).unwrap();
    assert_eq!(tip(&bare, "work/topic"), tip(&dir, "HEAD"), "the origin holds the clone's own commit");
    // a push redirected by a pushurl is refused before git runs it
    git(&dir, &["config", "remote.origin.pushurl", "ssh://git@other.example.net/x.git"]);
    std::fs::write(dir.join("a.txt"), "one\ntwo\nthree\n").unwrap();
    git(&dir, &["commit", "-q", "-am", "Third"]);
    let e = r.tools.call("git_push_work", &json!({"repo": "alpha"})).unwrap_err();
    assert!(e.contains("pushurl"), "{e}");
    let a = audit_text(&r);
    assert!(a.contains("assistant.git.push") && !a.contains(bare.to_str().unwrap()), "names only: {a}");
}
