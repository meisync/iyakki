//! The chat tools of the third GIT slice (rows F-SDK-1183, F-SDK-1522, F-SDK-1181): free reads of the hosts, a connection's repositories, a repository's files, README,
//! branches, tags, issues and pull requests, the local branches, the parts of a changed file and how a job stands; asking tools for what changes a clone or leaves this
//! computer (create and switch a branch, amend, stage parts, fetch, pull, push, clone) and for the answer to a host's key. Each tool calls the function the screen's
//! control calls, so the plan, the refusal and the audit line are the screen's own; the person's yes is the host's approval of the call. The older tools of the
//! assistant (`git_clones_list`, `git_status`, `git_log`, `git_diff`, `git_stage`, `git_unstage`, `git_commit`, `git_clone_repo`) are the core's.

use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::git::{GitOp, JobState, Load, NetOp};
use iyakki_ui_sdk::toolargs::Args;

use super::hosts::{size_text, RepoTab};
use super::{GitApp, Screen};

/// The most lines one tool answer lists; the answer says how many more there are.
const MOST_ROWS: usize = 60;

/// The tools the app offers to the person's assistant.
pub fn tool_specs() -> Vec<ToolSpec> {
    let none = "{\"type\":\"object\",\"properties\":{}}";
    let repo = "{\"type\":\"object\",\"properties\":{\"repo\":{\"type\":\"string\"}},\"required\":[\"repo\"]}";
    let on_host = "{\"type\":\"object\",\"properties\":{\"host\":{\"type\":\"string\"},\"repo\":{\"type\":\"string\"},\"path\":{\"type\":\"string\"}},\"required\":[\"host\",\"repo\"]}";
    vec![
        ToolSpec::new("git_readme_pictures", "Say which pictures of the README on the page are drawn and which are not available (reads what is on the page, fetches nothing)", none, false),
        ToolSpec::new("git_readme_links", "List the links of the README on the page (the words and the address of each); reads what is on the page, opens nothing", none, false),
        ToolSpec::new("git_readme_web_pictures", "Fetch the pictures of the README on the page that are at a web address (https only, never an address on the person's own network, at most 512 KB each); the person approves first", none, true),
        ToolSpec::new("git_hosts", "List the git hosts the person connected (id, name, kind, address, how it signs in, the last test)", none, false),
        ToolSpec::new("git_host_repos", "List the repositories a connection can see (host id; optional page from 1 and a filter word)", "{\"type\":\"object\",\"properties\":{\"host\":{\"type\":\"string\"},\"page\":{\"type\":\"integer\"},\"filter\":{\"type\":\"string\"}},\"required\":[\"host\"]}", false),
        ToolSpec::new("git_repo_files", "List a directory of a repository on a host (host id, repository name such as team/website, optional path)", on_host, false),
        ToolSpec::new("git_repo_file", "Read a text file of a repository on a host (host id, repository, path); long files are cut", on_host, false),
        ToolSpec::new("git_repo_refs", "List the branches and tags of a repository on a host", on_host, false),
        ToolSpec::new("git_repo_issues", "List the issues (or, with pulls true, the pull requests) of a repository on a host, read only", "{\"type\":\"object\",\"properties\":{\"host\":{\"type\":\"string\"},\"repo\":{\"type\":\"string\"},\"pulls\":{\"type\":\"boolean\"}},\"required\":[\"host\",\"repo\"]}", false),
        ToolSpec::new("git_branches", "List the local branches of a clone on this computer (the clone's name)", repo, false),
        ToolSpec::new("git_parts", "List the parts (hunks) of a changed file that are not staged (clone name, path)", "{\"type\":\"object\",\"properties\":{\"repo\":{\"type\":\"string\"},\"path\":{\"type\":\"string\"}},\"required\":[\"repo\",\"path\"]}", false),
        ToolSpec::new("git_copilot_results", "List the pull requests the Copilot cloud agent opened on the person's private mirror (task id, number, title, lines, checks); read only", none, false),
        ToolSpec::new("git_copilot_apply", "Apply a Copilot cloud pull request onto a NEW local branch copilot/pr-N of a clone (clone name, task id); the person's branch and files are not touched and nothing is pushed", "{\"type\":\"object\",\"properties\":{\"repo\":{\"type\":\"string\"},\"task\":{\"type\":\"string\"}},\"required\":[\"repo\",\"task\"]}", true),
        ToolSpec::new("git_job", "Say how the last fetch, pull, push or clone stands (running, waiting for a host key, done or failed)", none, false),
        ToolSpec::new("git_branch_create", "Make a branch from where the clone is and switch to it (clone name, branch name); the changed files come along", "{\"type\":\"object\",\"properties\":{\"repo\":{\"type\":\"string\"},\"name\":{\"type\":\"string\"}},\"required\":[\"repo\",\"name\"]}", true),
        ToolSpec::new("git_branch_switch", "Switch a clone to a local branch (clone name, branch name)", "{\"type\":\"object\",\"properties\":{\"repo\":{\"type\":\"string\"},\"name\":{\"type\":\"string\"}},\"required\":[\"repo\",\"name\"]}", true),
        ToolSpec::new("git_amend", "Replace the last commit of a clone with one that also holds what is staged (clone name; optional new message and signoff true); never after it was pushed", "{\"type\":\"object\",\"properties\":{\"repo\":{\"type\":\"string\"},\"message\":{\"type\":\"string\"},\"signoff\":{\"type\":\"boolean\"}},\"required\":[\"repo\"]}", true),
        ToolSpec::new("git_stage_parts", "Stage chosen parts of a changed file (clone name, path, parts as numbers from 1 such as 1,3 from git_parts)", "{\"type\":\"object\",\"properties\":{\"repo\":{\"type\":\"string\"},\"path\":{\"type\":\"string\"},\"parts\":{\"type\":\"string\"}},\"required\":[\"repo\",\"path\",\"parts\"]}", true),
        ToolSpec::new("git_fetch", "Fetch what is new from the origin of a clone (clone name); nothing in the working copy changes", repo, true),
        ToolSpec::new("git_pull", "Pull the origin's new commits into the clone, fast-forward only (clone name)", repo, true),
        ToolSpec::new("git_push", "Push the checked out branch of a clone to its origin, never forced (clone name)", repo, true),
        ToolSpec::new("git_clone", "Copy a repository of a connection into the Repositories folder (host id, repository name; optional submodules true)", "{\"type\":\"object\",\"properties\":{\"host\":{\"type\":\"string\"},\"repo\":{\"type\":\"string\"},\"submodules\":{\"type\":\"boolean\"}},\"required\":[\"host\",\"repo\"]}", true),
        ToolSpec::new("git_host_trust", "Answer the question about a host's key that a fetch, pull, push or clone stopped at: trust true or false", "{\"type\":\"object\",\"properties\":{\"trust\":{\"type\":\"boolean\"}},\"required\":[\"trust\"]}", true),
        ToolSpec::new("git_repo_copy_address", "Put the clone address (or, with web true, the address of the page on the host, or, with ssh true, the SSH address the host gave) of a repository of a connection in the copy slot (host id, repository name such as team/website)", "{\"type\":\"object\",\"properties\":{\"host\":{\"type\":\"string\"},\"repo\":{\"type\":\"string\"},\"web\":{\"type\":\"boolean\"},\"ssh\":{\"type\":\"boolean\"}},\"required\":[\"host\",\"repo\"]}", true),
        ToolSpec::new("git_repo_open_web", "Open the page of a repository of a connection in the Browser (host id, repository name such as team/website); the person approves first", "{\"type\":\"object\",\"properties\":{\"host\":{\"type\":\"string\"},\"repo\":{\"type\":\"string\"}},\"required\":[\"host\",\"repo\"]}", true),
        ToolSpec::new("git_diff_view", "Choose how a diff is drawn: layout side or one (side by side or one column) and wrap true or false (long lines wrapped, or kept whole and moved sideways); only what is named changes; says how it is now", "{\"type\":\"object\",\"properties\":{\"layout\":{\"type\":\"string\"},\"wrap\":{\"type\":\"boolean\"}}}", false),
        ToolSpec::new("git_stop_waiting", "Stop waiting for the job or the read that is on its way", none, true),
    ]
}

fn cut(mut v: Vec<String>) -> String {
    let more = v.len().saturating_sub(MOST_ROWS);
    v.truncate(MOST_ROWS);
    if more > 0 {
        v.push(format!("and {more} more"));
    }
    v.join("\n")
}

const STILL: &str = "Still reading: ask again in a moment.";

impl GitApp {
    /// Open the clone with this name (the screen's own open) so a tool acts on what the screen shows.
    fn tool_clone(&mut self, name: &str) -> Result<String, String> {
        self.reload();
        let id = self.clones.iter().find(|c| c.name == name).map(|c| c.id.clone()).ok_or_else(|| format!("There is no repository named {name} on this computer."))?;
        self.open_clone(&id);
        if self.working.is_none() {
            return Err(self.status.as_ref().map(|s| s.0.clone()).unwrap_or_else(|| STILL.to_string()));
        }
        Ok(id)
    }

    /// The text of what the screen said last, as the answer of a tool; a refusal is the `Err`.
    fn said(&self) -> Result<String, String> {
        match &self.status {
            Some((t, true)) => Ok(t.clone()),
            Some((t, false)) => Err(t.clone()),
            None => Ok("Done.".into()),
        }
    }

    /// Plan a local write and, since the person approved the call, run it by the screen's own function.
    fn tool_write(&mut self, op: GitOp) -> Result<String, String> {
        let id = self.open.as_ref().map(|c| c.id.clone()).ok_or("Open a repository first.")?;
        self.port.plan(&id, &op)?;
        self.run_op(op);
        self.said()
    }

    /// Plan a job that needs the network and start it (the call was approved); the answer says it started.
    fn tool_net(&mut self, op: NetOp) -> Result<String, String> {
        let id = if matches!(op, NetOp::Clone { .. }) { String::new() } else { self.open.as_ref().map(|c| c.id.clone()).ok_or("Open a repository first.")? };
        self.port.plan_net(&id, &op)?;
        self.start_job_now(&id, &op)?;
        Ok(format!("The {} started. Ask git_job to see how it goes.", op.verb()))
    }

    /// Run one of the app's tools (what the person's assistant asked); every change goes through the function the screen's control uses.
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        let s = |k: &str| args.str(k).unwrap_or("").trim().to_string();
        self.status = None;
        match tool {
            "git_hosts" => {
                self.open_hosts();
                if self.hosts.rows.is_empty() {
                    return Ok("No git host is connected.".into());
                }
                Ok(cut(self.hosts.rows.iter().map(|h| format!("{}: {} ({}, {}) signs in with {}; test: {}", h.id, h.name, h.kind, h.host, h.auth, match h.tested { Some(true) => "worked", Some(false) => "did not work", None => "not tested" })).collect()))
            }
            "git_host_repos" => {
                self.open_hosts();
                self.open_host(&s("host"));
                if self.hosts.host.as_ref().map(|h| h.id.as_str()) != Some(s("host").as_str()) {
                    return match self.said() {
                        Ok(_) => Err("There is no such connection.".into()),
                        e => e,
                    };
                }
                let page = args.uint("page").unwrap_or(1).max(1) as usize;
                if page > 1 {
                    for _ in 1..page {
                        self.more_repos();
                    }
                }
                self.set_repo_filter(&s("filter"));
                match &self.hosts.repos_load {
                    Load::Loading => return Err(STILL.into()),
                    Load::Failed(e) => return Err(e.clone()),
                    _ => {}
                }
                let shown = self.shown_repos();
                if shown.is_empty() {
                    return Ok("No repository.".into());
                }
                let mut v: Vec<String> = shown.iter().filter_map(|n| self.hosts.repos.iter().find(|r| r.full_name == *n)).map(|r| format!("{}{}: {}", r.full_name, if r.private { " (private)" } else { "" }, r.description)).collect();
                if self.hosts.more {
                    v.push("the host has more: ask for the next page".into());
                }
                Ok(cut(v))
            }
            "git_repo_files" => {
                self.tool_repo(&s("host"), &s("repo"))?;
                let path = s("path");
                if !path.is_empty() {
                    self.hosts.path = path;
                    self.hosts.dir = Load::Idle;
                    self.choose_repo_tab(RepoTab::Files);
                }
                match &self.hosts.dir {
                    Load::Ready(rows) if rows.is_empty() => Ok("This directory is empty.".into()),
                    Load::Ready(rows) => Ok(cut(rows.iter().map(|f| if f.dir { format!("{}/", f.path) } else { format!("{} ({})", f.path, size_text(f.size)) }).collect())),
                    Load::Failed(e) => Err(e.clone()),
                    _ => Err(STILL.into()),
                }
            }
            "git_repo_file" => {
                self.tool_repo(&s("host"), &s("repo"))?;
                self.open_entry_path(&s("path"))?;
                match &self.hosts.text.as_ref().map(|t| &t.body) {
                    Some(Load::Loading) | None => Err(STILL.into()),
                    Some(Load::Failed(e)) => Err((*e).clone()),
                    _ => Ok(cut(self.text_lines())),
                }
            }
            "git_repo_refs" => {
                self.tool_repo(&s("host"), &s("repo"))?;
                self.choose_repo_tab(RepoTab::Branches);
                match &self.hosts.refs {
                    Load::Ready(r) => {
                        let mut v: Vec<String> = r.branches.iter().map(|b| format!("branch {}{}: {}", b.name, if b.default { " (default)" } else { "" }, b.subject)).collect();
                        v.extend(r.tags.iter().map(|t| format!("tag {}: {}", t.name, t.subject)));
                        if v.is_empty() {
                            Ok("No branches or tags.".into())
                        } else {
                            Ok(cut(v))
                        }
                    }
                    Load::Failed(e) => Err(e.clone()),
                    _ => Err(STILL.into()),
                }
            }
            "git_repo_issues" => {
                self.tool_repo(&s("host"), &s("repo"))?;
                let pulls = args.bool("pulls").unwrap_or(false);
                self.choose_repo_tab(if pulls { RepoTab::Pulls } else { RepoTab::Issues });
                let load = if pulls { &self.hosts.pulls } else { &self.hosts.issues };
                match load {
                    Load::Ready(rows) if rows.is_empty() => Ok(if pulls { "No pull requests." } else { "No issues." }.into()),
                    Load::Ready(rows) => Ok(cut(rows.iter().map(|i| format!("#{} {} ({}, {}, {} comments)", i.number, i.title, i.state, i.author, i.comments)).collect())),
                    Load::Failed(e) => Err(e.clone()),
                    _ => Err(STILL.into()),
                }
            }
            "git_branches" => {
                self.tool_clone(&s("repo"))?;
                self.open_branches();
                if self.screen != Screen::Branches {
                    return self.said();
                }
                Ok(cut(self.branches.iter().map(|b| format!("{}{}{}", b.name, if b.current { " (current)" } else { "" }, if b.default { " (default)" } else { "" })).collect()))
            }
            "git_parts" => {
                self.tool_clone(&s("repo"))?;
                self.open_parts(&s("path"));
                if self.screen != Screen::Parts {
                    return self.said();
                }
                Ok(format!("{} parts: choose them by number (from 1) in git_stage_parts.", self.part_count()))
            }
            "git_job" => Ok(match self.port.job() {
                JobState::Idle => {
                    self.job.active = false;
                    "No job runs.".to_string()
                }
                JobState::Running { title, lines } => format!("{title}\n{}", lines.iter().rev().take(5).rev().cloned().collect::<Vec<_>>().join("\n")),
                JobState::HostKey(a) => format!("Waiting for the person to decide about the key of {}: {}", a.host, a.fingerprints.join("; ")),
                JobState::Done { title, result } => {
                    self.job.active = false;
                    self.reload();
                    match result {
                        Ok(m) => format!("{title}: {m}"),
                        Err(e) => format!("{title} failed: {e}"),
                    }
                }
            }),
            "git_branch_create" => {
                self.tool_clone(&s("repo"))?;
                self.tool_write(GitOp::CreateBranch(s("name")))
            }
            "git_branch_switch" => {
                self.tool_clone(&s("repo"))?;
                self.tool_write(GitOp::SwitchBranch(s("name")))
            }
            "git_copilot_results" => {
                let items = self.port.copilot_tasks();
                if items.is_empty() {
                    return Ok("No Copilot cloud pull request is waiting for review.".into());
                }
                Ok(cut(items.iter().map(|i| format!("{} (task {}): +{} -{}, checks {}", i.label(), i.task, i.additions, i.deletions, i.ci)).collect()))
            }
            "git_copilot_apply" => {
                self.tool_clone(&s("repo"))?;
                let id = self.open.as_ref().map(|c| c.id.clone()).ok_or("Open a repository first.")?;
                self.port.copilot_plan(&id, &s("task"))?;
                self.port.copilot_apply(&id, &s("task"))
            }
            "git_amend" => {
                self.tool_clone(&s("repo"))?;
                let m = Some(s("message")).filter(|m| !m.is_empty());
                self.tool_write(GitOp::Amend { message: m, signoff: args.bool("signoff").unwrap_or(false) })
            }
            "git_stage_parts" => {
                self.tool_clone(&s("repo"))?;
                let hunks: Vec<usize> = s("parts").split(',').filter_map(|p| p.trim().parse::<usize>().ok()).filter(|n| *n >= 1).map(|n| n - 1).collect();
                self.tool_write(GitOp::StageHunks { path: s("path"), hunks })
            }
            "git_fetch" | "git_pull" | "git_push" => {
                self.tool_clone(&s("repo"))?;
                self.tool_net(match tool {
                    "git_fetch" => NetOp::Fetch,
                    "git_pull" => NetOp::Pull,
                    _ => NetOp::Push,
                })
            }
            "git_clone" => self.tool_net(NetOp::Clone { host: s("host"), full: s("repo"), submodules: args.bool("submodules").unwrap_or(false) }),
            "git_host_trust" => {
                let trust = args.bool("trust").ok_or("Say trust true or false.")?;
                if !matches!(self.port.job(), JobState::HostKey(_)) {
                    return Err("No job waits for a host key.".into());
                }
                self.port.decide_host(trust);
                self.job.last_poll = 0;
                Ok(if trust { "The host is trusted; the job goes on." } else { "The host is not trusted; the job stops." }.into())
            }
            "git_readme_web_pictures" => {
                let t = self.hosts.text.as_ref().filter(|t| t.md.is_some()).ok_or("No README is open.")?;
                if t.web_waiting == 0 {
                    return Ok("No picture of this README is waiting at a web address.".into());
                }
                // the approval of the tool is the person's yes; no second card
                self.web_pictures_yes();
                self.said()
            }
            "git_readme_links" => {
                let md = self.hosts.text.as_ref().and_then(|t| t.md.as_ref()).ok_or("No README is open.")?;
                let pics = md.images();
                let rows: Vec<String> = md.links().iter().enumerate().filter(|(i, _)| !pics.contains(i)).map(|(_, l)| format!("{} ({})", l.text, l.url)).collect();
                if rows.is_empty() {
                    return Ok("The README has no links.".into());
                }
                Ok(format!("{} link{}: {}.", rows.len(), if rows.len() == 1 { "" } else { "s" }, rows.join("; ")))
            }
            "git_readme_pictures" => {
                let md = self.hosts.text.as_ref().and_then(|t| t.md.as_ref()).ok_or("No README is open.")?;
                let all = md.images();
                if all.is_empty() {
                    return Ok("The README has no pictures.".into());
                }
                let rows: Vec<String> = all
                    .iter()
                    .map(|k| {
                        let l = &md.links()[*k];
                        if md.has_picture(*k) {
                            format!("{} ({}) is drawn", l.text, l.url)
                        } else {
                            format!("{} ({}) is not available, its words are shown", l.text, l.url)
                        }
                    })
                    .collect();
                Ok(format!("{} picture{}: {}.", all.len(), if all.len() == 1 { "" } else { "s" }, rows.join("; ")))
            }
            "git_repo_copy_address" => {
                self.tool_repo(&s("host"), &s("repo"))?;
                if self.hosts.host.as_ref().map(|h| h.id.as_str()) != Some(s("host").as_str()) {
                    return Err("There is no such connection.".into());
                }
                if args.bool("ssh").unwrap_or(false) {
                    self.copy_ssh_address();
                } else {
                    self.copy_address(args.bool("web").unwrap_or(false));
                }
                self.said()
            }
            "git_repo_open_web" => {
                self.tool_repo(&s("host"), &s("repo"))?;
                if self.hosts.host.as_ref().map(|h| h.id.as_str()) != Some(s("host").as_str()) {
                    return Err("There is no such connection.".into());
                }
                // the approval of the tool is the person's yes; no second card
                let Some((_, page)) = self.repo_addresses() else { return Err("Open a repository of a connection first.".into()) };
                self.hand_to_browser(&page);
                self.said()
            }
            "git_diff_view" => {
                let side = match s("layout").as_str() {
                    "" => None,
                    "side" => Some(true),
                    "one" => Some(false),
                    _ => return Err("The layout is side or one.".into()),
                };
                self.set_diff_view(side, args.bool("wrap"));
                Ok(format!(
                    "The diff is drawn {} and long lines are {}.",
                    if self.diff.layout() == iyakki_ui_sdk::diffview::DiffLayout::Side { "side by side" } else { "in one column" },
                    if self.diff_wrapped() { "wrapped" } else { "kept whole and moved sideways" }
                ))
            }
            "git_stop_waiting" => {
                self.stop_waiting();
                self.said()
            }
            other => Err(format!("{other} is not a tool of this app.")),
        }
    }

    /// Open a connection and one of its repositories on the screen (the screen's own opens).
    fn tool_repo(&mut self, host: &str, full: &str) -> Result<(), String> {
        if host.is_empty() || full.is_empty() {
            return Err("Name the host (git_hosts) and the repository.".into());
        }
        self.open_hosts();
        self.open_host(host);
        match &self.hosts.repos_load {
            Load::Failed(e) => return Err(e.clone()),
            Load::Loading => return Err(STILL.into()),
            _ => {}
        }
        // a repository beyond the first page is found by paging until the host has no more
        while !self.hosts.repos.iter().any(|r| r.full_name == full) && self.hosts.more {
            self.more_repos();
            if matches!(self.hosts.repos_load, Load::Loading) {
                return Err(STILL.into());
            }
        }
        if !self.hosts.repos.iter().any(|r| r.full_name == full) {
            return Err(format!("{full} is not among the repositories of this connection."));
        }
        self.open_repo(full);
        Ok(())
    }

    /// Open the file at this path of the open directory tree (a path of any depth: its directories are entered first).
    fn open_entry_path(&mut self, path: &str) -> Result<(), String> {
        if path.is_empty() {
            return Err("Give the path of the file.".into());
        }
        let dir = path.rsplit_once('/').map(|x| x.0).unwrap_or("").to_string();
        self.hosts.path = dir;
        self.hosts.dir = Load::Idle;
        self.choose_repo_tab(RepoTab::Files);
        match &self.hosts.dir {
            Load::Ready(_) => {}
            Load::Failed(e) => return Err(e.clone()),
            _ => return Err(STILL.into()),
        }
        if !matches!(&self.hosts.dir, Load::Ready(rows) if rows.iter().any(|f| f.path == path && !f.dir)) {
            return Err(format!("{path} is not a file of this repository."));
        }
        self.open_entry(path);
        Ok(())
    }
}
