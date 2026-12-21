//! The external coding agents behind `iyakki_agent_api::ExtAgentFacet` (F-SPLIT-03): the UI hands over a plain [`ExtRunSpec`] and gets a
//! run handle; [`super::run::RunRequest`] stays here.

use std::sync::Arc;

use iyakki_agent_api::{ExtAgentFacet, ExtRunSpec};
use iyakki_shared::agent::{RunEvent, RunHandle};

use crate::services::Services;

impl Services {
    /// The external agents facet over these services (`cx.services.extagent_facet()`).
    pub fn extagent_facet(self: &Arc<Self>) -> Arc<dyn ExtAgentFacet> {
        Arc::new(RealExtAgents { svc: self.clone() })
    }
}

struct RealExtAgents {
    svc: Arc<Services>,
}

impl RealExtAgents {
    /// The Copilot cloud agent's line in the list of agents a row can be handed to (F-SDK-5950): ready only with a mirror repository and a GitHub sign-in.
    fn cloud_entry(&self) -> iyakki_extagentx::Entry {
        let (ready, fix) = match self.cloud_env().and_then(|e| crate::copilot_cloud::readiness(&e)) {
            Ok(()) => (true, String::new()),
            Err(why) => (false, why),
        };
        iyakki_extagentx::Entry { id: iyakki_extagentx::COPILOT_CLOUD.into(), provider: iyakki_extagentx::provider_of(iyakki_extagentx::COPILOT_CLOUD), model: "Copilot cloud".into(), label: "Copilot cloud agent".into(), chip: if ready { "ready".into() } else { "set up".into() }, ready, fix }
    }

    /// The route's environment: the person's GitHub connection (token from the vault, never printed), the mirror setting, the task book in the person's folder,
    /// the vault's values as the secrets that must not leave, and the personal-detail scan of the public export.
    fn cloud_env(&self) -> Result<crate::copilot_cloud::Env, String> {
        let user = self.svc.agent_user_now();
        if user.is_empty() {
            return Err("Sign in first: the Copilot cloud agent works for a person.".into());
        }
        let cfg = self.svc.agents_cfg();
        let senv = crate::ssh::Env::for_services(&self.svc, &user);
        let conns = crate::gitconn::Conns::new(&senv.dir, Arc::new(crate::gitkeys::ServicesStore::new(&self.svc, &user)), Arc::new(|_, _| {}));
        let token = Arc::new(move || -> Result<zeroize::Zeroizing<String>, String> {
            let c = conns.for_host("github.com").ok_or("There is no GitHub connection.")?;
            conns.token(&c)
        });
        let svc = self.svc.clone();
        let u2 = user.clone();
        let secrets = Arc::new(move || -> Vec<String> {
            let names = svc.user_names(&u2).unwrap_or_default();
            names.iter().filter_map(|n| svc.user_get(&u2, n).ok()).map(|v| v.to_string()).collect()
        });
        let home = crate::extagent::login::login_home(&user, self.svc.dir());
        let deny = std::env::var_os("IYAKKI_PUBLIC_DENYLIST").map(std::path::PathBuf::from).unwrap_or_else(|| home.join(".config/iyakki/public-denylist.txt"));
        let safe: String = user.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')).collect();
        Ok(crate::copilot_cloud::Env {
            http: Arc::new(crate::gitnet::NetGit::default()),
            base: std::env::var("IYAKKI_GITHUB_API").ok().filter(|b| b.starts_with("https://") || b.starts_with("http://127.0.0.1")).unwrap_or_else(|| "https://api.github.com".into()),
            mirror: cfg.mirror_repo.clone(),
            token,
            book: self.svc.dir().join("copilot-cloud").join(safe).join("cloud-tasks.json"),
            now: Arc::new(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)),
            private: crate::copilot_cloud::private_scan_from_files(Some(&deny), &home.display().to_string()),
            secrets,
        })
    }
}

impl ExtAgentFacet for RealExtAgents {
    fn entries(&self) -> Vec<iyakki_extagentx::Entry> {
        let cfg = self.svc.agents_cfg();
        // after an in-place restart nothing was looked at: the first ask starts the lookup (F-SDK-7409, KI-3905)
        if cfg.claude.enabled || cfg.copilot.enabled {
            self.svc.ext_status.ensure_looked(cfg.clone());
        }
        super::entries(&cfg, &self.svc.ext_status)
    }

    fn assign_entries(&self) -> Vec<iyakki_extagentx::Entry> {
        let mut v = self.entries();
        v.push(self.cloud_entry());
        v
    }

    fn cloud_assign(&self, rows: Vec<String>, text: String, files: Vec<(String, String)>) -> Result<iyakki_extagentx::CloudTask, String> {
        let e = self.cloud_env()?;
        let t = crate::copilot_cloud::assign(&e, &rows, &text, &files)?;
        self.svc.k3sdev.audit_line(&self.svc.agent_user_now(), "copilot.cloud", &format!("task {} handed over: issue #{} ({} row(s))", t.id, t.issue_number, rows.len()));
        Ok(t)
    }

    fn cloud_status(&self, id: &str) -> Result<iyakki_extagentx::CloudTask, String> {
        crate::copilot_cloud::status(&self.cloud_env()?, id)
    }

    fn cloud_tasks(&self) -> Vec<iyakki_extagentx::CloudTask> {
        self.cloud_env().map(|e| crate::copilot_cloud::tasks(&e)).unwrap_or_default()
    }

    fn cloud_stop(&self, id: &str) -> Result<String, String> {
        let said = crate::copilot_cloud::stop(&self.cloud_env()?, id)?;
        self.svc.k3sdev.audit_line(&self.svc.agent_user_now(), "copilot.cloud", &format!("task {id} stopped"));
        Ok(said)
    }

    fn cloud_diff(&self, id: &str) -> Result<String, String> {
        crate::copilot_cloud::diff(&self.cloud_env()?, id)
    }

    fn cloud_apply(&self, id: &str, repo: &str) -> Result<String, String> {
        let said = crate::copilot_cloud::apply(&self.cloud_env()?, id, std::path::Path::new(repo))?;
        self.svc.k3sdev.audit_line(&self.svc.agent_user_now(), "copilot.cloud", &format!("task {id} applied onto a local branch"));
        Ok(said)
    }

    /// KI-8027: a run without tools from plain data (the story case). The core builds the spec: the agent's key is read from the person's vault by the
    /// name in the agent's settings, the audit line and the usage record are the core's, and its own program is the MCP server. Nothing of this reached
    /// the UI program, and every tool request of the run is denied (`no_tools`).
    fn start_plain(&self, req: iyakki_agent_api::PlainRunReq) -> RunHandle {
        let user = self.svc.agent_user_now();
        let key_ref = self.svc.agents_cfg().cfg_of(&req.agent).map(|c| c.1).unwrap_or_default();
        let key = if key_ref.is_empty() {
            None
        } else {
            match self.svc.secrets.resolve(&key_ref, None) {
                Ok(k) => Some(k),
                Err(e) => {
                    let (tx, rx) = std::sync::mpsc::channel();
                    let (dtx, _drx) = std::sync::mpsc::channel();
                    let _ = tx.send(RunEvent::Failed { error: iyakki_shared::keyref::key_problem("API key of this agent", "Settings -> Agents", &e) });
                    return RunHandle::from_parts(rx, dtx);
                }
            }
        };
        let mut spec = req.into_spec();
        spec.key = key;
        spec.exe = std::env::current_exe().unwrap_or_default();
        let (svc, u) = (self.svc.clone(), user.clone());
        spec.audit = Arc::new(move |k, d| svc.k3sdev.audit_line(&u, k, d));
        let (svc, u) = (self.svc.clone(), user);
        spec.on_usage = Arc::new(move |l, m, i, o| svc.usage.record(&u, l, m, i, o));
        self.start(spec)
    }

    fn start(&self, s: ExtRunSpec) -> RunHandle {
        let failed = |error: String| {
            let (tx, rx) = std::sync::mpsc::channel();
            let (dtx, _drx) = std::sync::mpsc::channel();
            let _ = tx.send(RunEvent::Failed { error });
            RunHandle::from_parts(rx, dtx)
        };
        // F-SDK-9955a: `claude-code@work` is the account `work` of Claude Code: its own home, its own login entry in the person's vault. The default account keeps today's id and path.
        let (kind, account) = match iyakki_extagentx::agentaccounts::parse_id(&s.agent) {
            Some((k, l)) if l != iyakki_extagentx::agentaccounts::DEFAULT => (k, Some(l)),
            _ => (s.agent.clone(), None),
        };
        let mut cfg = self.svc.agents_cfg();
        let mut account_home = None;
        if let Some(label) = &account {
            let user = self.svc.agent_user_now();
            if user.is_empty() {
                return failed("Sign in first: an account belongs to a person.".into());
            }
            let book = iyakki_extagentx::agentaccounts::Accounts::new(Arc::new(super::vaultcred::SvcVault { svc: self.svc.clone(), user: user.clone() }));
            match book.list(&kind) {
                Ok(list) if list.iter().any(|a| a.label == *label) => {}
                Ok(_) => return failed(format!("There is no account {label} of {kind}. Add it in Settings, Agents.")),
                Err(e) => return failed(e),
            }
            let home = iyakki_extagentx::agentaccounts::account_home(&super::login::login_home(&user, self.svc.dir()), &kind, label);
            if std::fs::create_dir_all(&home).is_err() {
                return failed("The folder of this account could not be made.".into());
            }
            cfg.env = vec![("HOME".into(), home.display().to_string()), ("CLAUDE_CONFIG_DIR".into(), home.join(".claude").display().to_string())];
            (s.audit)("extagent.account", &format!("{kind} runs as the account {label}"));
            account_home = Some((home, label.clone()));
        }
        let Some(agent) = cfg.agent(&kind) else {
            return failed("That agent is no longer configured. Pick a model again (Ctrl+P).".into());
        };
        let workspace = s.workspace.clone();
        // KI-3938: Claude Code's login lives in the person's vault: the run gets a private config folder with it, or is not started at all (a locked
        // vault is said in words; the program is never started with a half login). A run on an API key needs no login of the person's.
        let claude_folder = if kind == super::CLAUDE_CODE && s.key.is_none() && agent.cfg_key_ref().is_empty() {
            let folder = match &account_home {
                Some((home, label)) => super::vaultcred::claude_account_run_folder(&self.svc, &self.svc.agent_user_now(), home, &iyakki_extagentx::agentaccounts::vault_entry(&kind, label).unwrap_or_default()),
                None => super::vaultcred::claude_run_folder(&self.svc, &self.svc.agent_user_now()),
            };
            match folder {
                Ok(f) => f,
                Err(e) => return failed(e),
            }
        } else {
            None
        };
        super::run::start(super::run::RunRequest {
            agent: Arc::from(agent),
            workspace: s.workspace,
            prompt: s.prompt,
            system: s.system,
            model: s.model,
            resume: s.resume,
            tools: s.tools,
            limits: s.limits,
            allow_auto: s.allow_auto,
            key: s.key,
            audit: s.audit,
            exe: s.exe,
            on_session: s.on_session,
            on_usage: s.on_usage,
            no_tools: s.no_tools,
            // the workspace's Hands-off settings, only on a trusted dev computer (F-IDE-39); anything else leaves Hands-off acting as Auto
            claude_folder,
            fresh_prompt: s.fresh_prompt,
            hands_off: crate::devmode::handsoff::scope_for_run(&crate::devmode::DevMode::open(self.svc.dir()), &workspace).map(|mut sc| {
                // D-IDE-STRATEGY-1: the teardown box unticked in the Strategy picker answers no namespace card (a workspace set up before it keeps its namespace)
                if iyakki_shared::strategy_store::StrategyStore::open(crate::devmode::DevMode::open(self.svc.dir()).dir()).teardown(&workspace) == Some(false) {
                    sc.namespace.clear();
                }
                sc
            }),
            boxes: crate::devmode::toolboxmap::boxes_for_run(&crate::devmode::DevMode::open(self.svc.dir()), &workspace),
        })
    }
}
