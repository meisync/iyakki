//! The real implementations of the service's dependencies, over the machine's `Services`. The supervisor adds the accounts and the
//! audit log (they live in the shell crate today) through the `iyakki-core-api` traits, then calls [`assemble`].

use super::deps::{Deps, Extras, ToolSource};
use crate::agent::{Tools, UserTools, AGENT_SYSTEM_PROMPT};
use crate::chat::ChatBackend;
use crate::mcp::ServerSpec;
use crate::services::Services;
use crate::settings::ModelChoice;
use iyakki_core_api::{ApiError, ApiResult, AuditSink, Authenticator, HostApi, Principal};
use serde_json::{json, Value};
use std::sync::Arc;

/// The tenant configuration's audit trail over the service's audit sink.
struct AuditAsConfig(Arc<dyn AuditSink>);

impl crate::tenantconfig::api::ConfigAudit for AuditAsConfig {
    fn record(&self, who: &str, event: &str, detail: &str) {
        self.0.record(who, event, detail);
    }
}

pub struct ServicesTools {
    svc: Arc<Services>,
    host: Arc<dyn HostApi>,
    audit: Arc<dyn AuditSink>,
}

impl ServicesTools {
    fn audit_fn(&self, user: &str) -> Arc<dyn Fn(&str, &str) + Send + Sync> {
        let (sink, user) = (self.audit.clone(), user.to_string());
        Arc::new(move |action, detail| sink.record(&user, action, detail))
    }
}

impl ToolSource for ServicesTools {
    fn tools_for(&self, p: &Principal) -> Arc<dyn Tools> {
        // MCP servers are not passed: their tools are `mcp__*`, high risk, and not in any profile's list in this slice
        let user: Arc<dyn Tools> = Arc::new(UserTools::new(&p.user, p.policy.clone(), self.svc.clone(), self.host.clone(), Vec::<ServerSpec>::new()));
        // tiles_list (free): the cloud chat names the browser tiles too, the same as the desktop chat
        let user: Arc<dyn Tools> = Arc::new(crate::tilestools::TilesTools::new(user, crate::tilestools::TilesTools::builtin_catalog()));
        // k8s_apply_yaml (asks): the person's clusters; one bound to a team environment goes through that team's deploy rules (F-TCFG-10),
        // judged by the caller's own role in the team; one that is not bound is left to the card the person approves
        let user: Arc<dyn Tools> = {
            let be = Arc::new(crate::k8sexptools::RealBackend { svc: self.svc.clone(), role: iyakki_sec::policy::Role::ALL.into_iter().find(|r| r.name() == p.role).unwrap_or(iyakki_sec::policy::Role::Guest), user: p.user.clone(), audit: self.audit_fn(&p.user) });
            let tools = crate::k8sexptools::K8sExpTools::new(user, be);
            match crate::cloudaccess::Access::new(self.svc.dir()).roles().ok().flatten() {
                Some(roles) => Arc::new(tools.with_gate(Arc::new(crate::tenantconfig::clustergate::PerTeamGate {
                    dir: self.svc.dir().to_path_buf(),
                    vault: crate::tenantconfig::vault::for_user(self.svc.dir(), &p.user),
                    audit: Arc::new(AuditAsConfig(self.audit.clone())),
                    roles,
                    requester: p.user.clone(),
                    now: Arc::new(|| crate::clock::now_unix().max(0) as u64),
                }))),
                None => Arc::new(tools),
            }
        };
        // deploy_team_host (asks): the team's local model host as a cluster Service, through the team's deploy rules
        Arc::new(crate::hostservicetools::TeamHostTools::new(
            user,
            Arc::new(crate::hostservicetools::RealBackend { dir: self.svc.dir().to_path_buf(), user: p.user.clone(), audit: self.audit.clone(), applier: self.svc.cluster.clone() }),
        ))
    }
}

pub use super::tilescan::OsFor;

pub struct ServicesExtras {
    svc: Arc<Services>,
    /// The core's permission-checked machine for one app and one person (the scanner of the NET SCAN tile); none where the core gives none.
    os_for: Option<super::tilescan::OsFor>,
    /// Background threads started by `background_start` (the cloud scheduler); they end when the stop flag is set.
    tasks: std::sync::Mutex<Vec<std::thread::JoinHandle<()>>>,
    /// The core's files facet over the same services (one book of waiting changes for the machine).
    core: Arc<crate::corehandle::AgentCore>,
}

fn io(e: impl std::fmt::Display) -> ApiError {
    ApiError::Io(e.to_string())
}

impl ServicesExtras {
    /// The `flows` domain of one person's tile: the person's flows jobs under the person's policy, converted by the crate the shell shares (F-SDK-3010).
    pub(crate) fn flows_domain(&self, p: &Principal) -> Option<Arc<dyn super::tiledomain::TileDomain>> {
        let jobs: Arc<dyn iyakki_agent_api::FlowsJobs> = iyakki_agent_api::ServicesB7::flows_panel(&self.svc, &p.user, &p.policy)?;
        Some(Arc::new(super::tileflows::FlowsDomain::new(Box::new(iyakki_flows_sdkport::port::CoreFlowsPort::over(jobs)))))
    }
}

impl Extras for ServicesExtras {
    fn paired_program(&self, key_hex: &str) -> Option<(String, String)> {
        let dm = crate::devmode::DevMode::open(self.svc.dir());
        dm.find_key(key_hex).map(|k| (k.name, k.account))
    }

    fn program_scopes(&self, computer: &str) -> Vec<String> {
        crate::devmode::DevMode::open(self.svc.dir()).api_scopes(computer)
    }

    fn files(&self) -> Arc<dyn iyakki_core_api::Files> {
        self.core.clone()
    }

    fn browser(&self) -> Arc<dyn iyakki_core_api::BrowserSessions> {
        self.core.shared_browser()
    }

    fn assistant(&self) -> Arc<dyn iyakki_core_api::Assistant> {
        self.core.shared_assistant()
    }

    fn home_bytes(&self, user: &str, path: &str, max: usize) -> Result<Vec<u8>, String> {
        self.core.home_bytes(user, path, max)
    }

    fn cameras(&self) -> Arc<dyn iyakki_core_api::Cameras> {
        self.core.shared_cameras()
    }

    fn usage(&self, p: &Principal) -> Arc<dyn super::tileusage::UsageHost> {
        Arc::new(ServicesUsage { svc: self.svc.clone(), user: p.user.clone(), may_see_all: p.policy.manage_settings })
    }

    fn mesh(&self, p: &Principal) -> Arc<dyn super::tilemesh::MeshHost> {
        Arc::new(ServicesMesh { svc: self.svc.clone(), files: self.core.clone(), user: p.user.clone(), policy: p.policy.clone() })
    }

    fn tile_domain(&self, p: &Principal, domain: &str, ctx: &super::tiledomain::DomainCtx) -> Option<Arc<dyn super::tiledomain::TileDomain>> {
        use super::{tileinbox, tilelearn, tilerag, tilesystem};
        let d: Arc<dyn super::tiledomain::TileDomain> = match domain {
            // the person's flows jobs under the person's policy, converted by the crate the shell shares (F-SDK-3010)
            "flows" => self.flows_domain(p)?,
            "learn" => Arc::new(tilelearn::LearnDomain::new(Box::new(tilelearn::ServicesLearn { svc: self.svc.clone(), user: p.user.clone(), policy: p.policy.clone(), audit: ctx.audit.clone() })).with_lessons(Box::new(tilelearn::StudyLessons::new(self.svc.study.clone(), &p.user, ctx.audit.clone()).with_writer(ctx.chat.clone(), iyakki_agent_api::ServicesHandle::lesson_host(&*self.svc), iyakki_agent_api::ServicesHandle::speech_kit(&*self.svc))))),
            // the person's story library, opened under their file rules (F-SDK-6001, 2026-12-02; remove this arm and the tile's story calls are refused in words again)
            "tales" => Arc::new(super::tiletales::TalesDomain::new(Box::new(super::tiletales::ServicesTales::new(crate::storykit::open(&p.policy, &p.user, self.svc.dir()), p.policy.clone(), ctx.audit.clone(), || crate::clock::now_unix() as u64).with_writer(ctx.chat.clone(), iyakki_agent_api::ServicesHandle::speech_kit(&*self.svc)).with_picture_models(Arc::new(super::tiletales::ServicesPictureMaker(self.svc.clone()))).with_voice(Box::new(super::tilevoice::ServicesVoice::new(self.svc.clone(), self.core.clone(), p.policy.clone(), ctx.audit.clone())))))),
            // the machine's picture models for the person: catalogue, camera question and making a picture (F-SDK-6002, 2026-12-02; remove this arm and the tile's lab calls are refused in words again)
            "lab" => Arc::new(super::tilelab::LabDomain::new(Box::new(super::tilelab::ServicesLab::over_services(self.svc.clone(), self.core.clone(), &p.user, &p.policy, ctx.audit.clone())))),
            // the Dictate chip and page (F-SDK-8301, F-SDK-6006; owner 2026-12-03: a card at every start and the red sign): the core's recorder and speech engine behind the host's guard
            // (the person's Voice right, the limits, the sign, the audit line of seconds and outcome); the page gets words only. Remove this arm and the probe says no in words again.
            "dictation" => Arc::new(super::tiledictation::DictationDomain::guarded(Box::new(super::tiledictation::MicGated::new(Box::new(super::tiledictation::ServicesDictation::new(self.svc.clone(), Arc::new(crate::voicedesk::SystemRecorders))))), super::tiledictation::Guard::system(p.policy.voice, ctx.audit.clone())).with_watchdog()),
            // the CHAT tile's Read aloud chip: the person's voice right, the reading voices, the sound output and the consent card are the host's (F-SDK-3504 part two, 2026-12-03; remove this arm and the chip is not offered)
            "voice" => Arc::new(super::tilevoice::VoiceDomain::over(Box::new(super::tilevoice::ServicesVoice::new(self.svc.clone(), self.core.clone(), p.policy.clone(), ctx.audit.clone())))),
            // the CHAT tile's Edit chip: the person's own file is checked by the core's files rules and the editor named in the answer (F-SDK-8300, 2026-12-02; remove this arm and the chip is not offered)
            "app" => Arc::new(super::tileapp::AppDomain::new(Box::new(super::tileapp::ServicesApp::new(self.core.clone(), &p.user, p.policy.clone(), ctx.audit.clone(), ctx.opens.clone())))),
            "rag" => Arc::new(tilerag::RagDomain::new(Box::new(tilerag::ServicesRag::new(self.svc.clone(), &p.user, p.policy.clone(), ctx.chat.clone(), ctx.audit.clone())))),
            "system" => Arc::new(tilesystem::SystemDomain::new(Box::new(tilesystem::ServicesSystem::new(self.core.clone(), self.svc.clone(), ctx.runs.clone(), &p.user, p.policy.clone(), ctx.audit.clone())))),
            "inbox" => Arc::new(tileinbox::InboxDomain::new(Box::new(tileinbox::ServicesInbox::new(self.svc.clone(), ctx.runs.clone(), &p.user, p.policy.clone(), ctx.audit.clone())))),
            "hostfiles" => Arc::new(super::tilehostfiles::HostFilesDomain::new(Box::new(super::tilehostfiles::ServicesHostFiles::new(self.core.clone(), &p.user)))),
            "remote" => Arc::new(super::tileremote::RemoteDomain::new(Box::new(super::tileremote::ServicesRemote::new(&self.svc, self.core.clone(), &p.user, &p.policy, ctx.audit.clone())))),
            // the firewall engine of this process, read only (F-SDK-262)
            "firewall" => Arc::new(super::tilefirewall::FirewallDomain::new(Box::new(super::tilefirewall::ServicesFirewall::new(ctx.audit.clone())))),
            // the person's calendar store in the machine's zone (F-SDK-226)
            "calendar" => Arc::new(super::tilecalendar::CalendarDomain::new(Box::new(super::tilecalendar::services_calendar(self.svc.calendar.clone(), &p.user, ctx.audit.clone())))),
            // the machine's one radio player, the person's stations, the search and the speaker question (F-SDK-232)
            "radio" => Arc::new(super::tileradio::RadioDomain::new(Box::new(super::tileradio::ServicesRadio::new(self.svc.clone(), &p.user, p.policy.clone(), ctx.audit.clone())))),
            // the core's permission-checked scanner, the host policy, the device watch and the settings write (F-SDK-2800)
            "scan" => Arc::new(super::tilescan::ScanDomain::new(Box::new(super::tilescan::ServicesScan::new(self.svc.clone(), self.os_for.as_ref(), &p.user, p.policy.clone(), ctx.audit.clone())))),
            // the files, the network checks and the clock of DEV TOOLS for the person (F-SDK-2364); a picture is saved through `home`, which asks first
            "devtools" => Arc::new(super::tiledevtools::DevToolsDomain::new(Box::new(super::tiledevtools::ServicesDevTools::new(self.core.clone(), &p.user, ctx.audit.clone())))),
            // the person's recorded runs (hash-chained) and detached jobs on this machine (F-SDK-3801, 2026-12-02; remove this arm and the tile's calls are refused in words again)
            "runlog" => Arc::new(super::tilerunlog::RunLogDomain::new(Box::new(super::tilerunlog::ServicesRunLog::new(ctx.runs.clone(), self.svc.jobs.clone(), &p.user, ctx.audit.clone())))),
            _ => return None,
        };
        Some(d)
    }

    fn terminal(&self) -> Arc<dyn iyakki_core_api::Terminal> {
        self.core.shared_terminal()
    }

    fn app_events(&self) -> Arc<dyn iyakki_core_api::AppEvents> {
        self.core.shared_app_events()
    }

    fn set_tile_status(&self, p: &Principal, tile: &str, badge: Option<u32>, line: &str) {
        self.svc.set_tile_status(&p.user, tile, badge, line);
    }

    fn ready(&self) -> Result<(), String> {
        let probe = self.svc.dir().join(".service-ready");
        std::fs::write(&probe, b"ok").map_err(|e| format!("the data directory is not writable: {e}"))?;
        let _ = std::fs::remove_file(&probe);
        Ok(())
    }

    fn models(&self, _p: &Principal) -> Vec<Value> {
        self.svc.all_models().into_iter().map(|(provider, model)| json!({"provider": provider, "model": model})).collect()
    }

    fn backend_for(&self, _p: &Principal, provider: &str, model: &str) -> ApiResult<Arc<dyn ChatBackend>> {
        if !self.svc.all_models().iter().any(|(p, m)| p == provider && m == model) {
            return Err(ApiError::InvalidInput("that provider and model are not offered (see GET /api/v1/models)".into()));
        }
        Ok(self.svc.chat_backend_for(ModelChoice { provider: provider.into(), model: model.into() }))
    }

    fn background_start(&self, auth: Arc<dyn Authenticator>, audit: Arc<dyn AuditSink>, stop: Arc<std::sync::atomic::AtomicBool>) {
        if let Some(h) = crate::cloudflows::real::start(self.svc.clone(), auth, audit, stop) {
            self.tasks.lock().unwrap_or_else(|e| e.into_inner()).push(h);
        }
    }

    fn background_stop(&self) {
        let hs: Vec<_> = std::mem::take(&mut *self.tasks.lock().unwrap_or_else(|e| e.into_inner()));
        for h in hs {
            let _ = h.join();
        }
    }

    fn hook_serve(&self, auth: &dyn Authenticator, audit: &dyn AuditSink, rq: &crate::flows::webhook::HookRequest) -> Option<crate::flows::webhook::Answer> {
        let world = crate::flows::hookenv::RealWorld { svc: &self.svc, auth, audit, only: None };
        Some(crate::flows::webhook::Hooks::shared(self.svc.dir()).serve(&world, rq))
    }

    fn hook_manage(&self, p: &Principal, op: crate::flows::hookapi::HookOp<'_>) -> ApiResult<Value> {
        let env = crate::flows::FlowEnv::open(&self.svc, &p.user, &p.policy).map_err(ApiError::InvalidInput)?;
        crate::flows::hookapi::run(&env, op).map_err(ApiError::InvalidInput)
    }

    fn flows(&self, p: &Principal) -> ApiResult<Vec<Value>> {
        let env = crate::flows::FlowEnv::build(&self.svc, &p.user, &p.policy, false);
        Ok(env.summaries().into_iter().map(|f| json!({"id": f.id, "name": f.name, "description": f.description, "published": f.published, "nodes": f.nodes, "triggers": f.triggers, "production": f.production})).collect())
    }

    fn flow_export(&self, p: &Principal, id: &str) -> ApiResult<Value> {
        let env = crate::flows::FlowEnv::build(&self.svc, &p.user, &p.policy, false);
        let text = env.export_json(id).map_err(|_| ApiError::NotFound("no such flow".into()))?;
        serde_json::from_str(&text).map_err(io)
    }

    fn flow_run(&self, p: &Principal, id: &str, draft: bool, inputs: &Value) -> ApiResult<String> {
        let env = crate::flows::FlowEnv::open(&self.svc, &p.user, &p.policy).map_err(ApiError::InvalidInput)?;
        if !env.summaries().iter().any(|f| f.id == id) {
            return Err(ApiError::NotFound("no such flow".into()));
        }
        let mut req = iyakki_flow::engine::StartRequest::new(id).trigger("manual", &env.who());
        req.draft = draft || env.store.published(id).is_none();
        if !inputs.is_null() {
            req.inputs = inputs.clone();
        }
        env.engine.start_run(req).map(|o| o.run_id).map_err(ApiError::InvalidInput)
    }

    fn flow_import(&self, p: &Principal, flow: &Value) -> ApiResult<Value> {
        let env = crate::flows::FlowEnv::open(&self.svc, &p.user, &p.policy).map_err(ApiError::InvalidInput)?;
        let f = env.import_json(&flow.to_string(), &env.who()).map_err(ApiError::InvalidInput)?;
        Ok(json!({"id": f.id, "name": f.name}))
    }

    fn flow_validate(&self, p: &Principal, id: Option<&str>, flow: Option<&Value>) -> ApiResult<Vec<Value>> {
        let env = crate::flows::FlowEnv::open(&self.svc, &p.user, &p.policy).map_err(ApiError::InvalidInput)?;
        let f = match (id, flow) {
            (Some(id), _) => env.store.get_draft(id).ok_or_else(|| ApiError::NotFound("no such flow".into()))?,
            (None, Some(v)) => iyakki_flow::Flow::from_json(&v.to_string()).map_err(ApiError::InvalidInput)?,
            _ => return Err(ApiError::InvalidInput("give a flow id or a flow".into())),
        };
        Ok(iyakki_flow::validate::validate_flow(&f, &env.reg).into_iter().map(|i| json!({"node": i.node, "level": if i.level == iyakki_flow::kinds::Level::Error { "error" } else { "warning" }, "message": crate::bugs::redact(&i.msg)})).collect())
    }

    fn flow_run_decide(&self, p: &Principal, id: &str, run: &str, node: &str, approved: bool) -> ApiResult<()> {
        let env = crate::flows::FlowEnv::open(&self.svc, &p.user, &p.policy).map_err(ApiError::InvalidInput)?;
        let r = env.engine.get_run(run).filter(|r| r.flow_id == id).ok_or_else(|| ApiError::NotFound("no such run".into()))?;
        if !r.nodes.get(node).is_some_and(|s| s.state == iyakki_flow::NodeState::Waiting) {
            return Err(ApiError::NotFound("no such waiting step".into()));
        }
        env.engine.decide(run, node, approved, &env.who(), "answered through the web service").map_err(ApiError::InvalidInput)
    }

    fn flow_run_stop(&self, p: &Principal, id: &str, run: &str) -> ApiResult<()> {
        let env = crate::flows::FlowEnv::open(&self.svc, &p.user, &p.policy).map_err(ApiError::InvalidInput)?;
        env.engine.get_run(run).filter(|r| r.flow_id == id).ok_or_else(|| ApiError::NotFound("no such run".into()))?;
        env.engine.cancel(run).map_err(ApiError::InvalidInput)
    }

    fn flow_runs(&self, p: &Principal, id: &str) -> ApiResult<Vec<Value>> {
        let env = crate::flows::FlowEnv::open(&self.svc, &p.user, &p.policy).map_err(ApiError::InvalidInput)?;
        if !env.summaries().iter().any(|f| f.id == id) {
            return Err(ApiError::NotFound("no such flow".into()));
        }
        Ok(env.engine.runs_of(id).into_iter().map(|r| run_summary_json(&r)).collect())
    }

    fn flow_run_get(&self, p: &Principal, id: &str, run: &str) -> ApiResult<Value> {
        let env = crate::flows::FlowEnv::open(&self.svc, &p.user, &p.policy).map_err(ApiError::InvalidInput)?;
        let r = env.engine.get_run(run).filter(|r| r.flow_id == id).ok_or_else(|| ApiError::NotFound("no such run".into()))?;
        let nodes: Vec<Value> = r.nodes.iter().map(|(n, s)| json!({"node": n, "state": serde_json::to_value(s.state).unwrap_or(Value::Null), "error": crate::bugs::redact(&s.error)})).collect();
        Ok(json!({"id": r.id, "flow": r.flow_id, "status": r.status.label(), "trigger": r.trigger.kind, "created": r.created_ms, "started": r.started_ms, "ended": r.ended_ms,
            "error": crate::bugs::redact(&r.error), "blocked": crate::bugs::redact(&r.blocked), "nodes": nodes}))
    }

    fn schedules(&self, p: &Principal) -> ApiResult<Vec<Value>> {
        let env = crate::flows::FlowEnv::open(&self.svc, &p.user, &p.policy).map_err(ApiError::InvalidInput)?;
        let mut out = Vec::new();
        for s in env.summaries() {
            let Some(f) = env.store.get_draft(&s.id) else { continue };
            let live = env.store.published(&s.id);
            for t in f.triggers.iter().filter(|t| t.kind.is_timed()) {
                let mut one = f.clone();
                one.triggers = vec![t.clone()];
                let next: Vec<i64> = env.engine.next_runs(&one, 5).into_iter().map(|x| x.1).collect();
                out.push(json!({"flow": s.id, "name": s.name, "published": s.published, "active": live.as_ref().is_some_and(|l| l.triggers.iter().any(|x| x.id == t.id)),
                    "trigger": serde_json::to_value(t).unwrap_or(Value::Null), "next": next, "paused": env.engine.schedule_paused(&s.id)}));
            }
        }
        Ok(out)
    }

    fn schedule_save(&self, p: &Principal, flow: &str, trigger: &Value) -> ApiResult<Value> {
        let env = crate::flows::FlowEnv::open(&self.svc, &p.user, &p.policy).map_err(ApiError::InvalidInput)?;
        let mut f = env.store.get_draft(flow).ok_or_else(|| ApiError::NotFound("no such flow".into()))?;
        let clean = !env.store.draft_changed(flow) && env.store.published(flow).is_some();
        let mut t = crate::flows::trigger_from_value(trigger).map_err(ApiError::InvalidInput)?;
        if t.id.is_empty() {
            t.id = format!("{}-{}", trigger.get("kind").and_then(Value::as_str).unwrap_or("t"), f.triggers.len() + 1);
        }
        match f.triggers.iter_mut().find(|x| x.id == t.id) {
            Some(x) => *x = t.clone(),
            None => f.triggers.push(t.clone()),
        }
        env.save_edit(&f, &env.who(), &format!("schedule {}", t.id), "").map_err(ApiError::InvalidInput)?;
        let active = clean && env.store.publish(flow, &iyakki_flow::store::PublishReq { by: &env.who(), label: "", changelog: &format!("schedule {}", t.id), approved_by: None }).is_ok();
        let mut one = f.clone();
        one.triggers = vec![t.clone()];
        let next: Vec<i64> = env.engine.next_runs(&one, 5).into_iter().map(|x| x.1).collect();
        Ok(json!({"active": active, "trigger": serde_json::to_value(&t).unwrap_or(Value::Null), "next": next,
            "note": if active { "" } else { "saved in the draft; the flow has other unpublished changes, publish it in FLOWS to start this schedule" }}))
    }

    fn schedule_delete(&self, p: &Principal, flow: &str, trigger: &str) -> ApiResult<Value> {
        let env = crate::flows::FlowEnv::open(&self.svc, &p.user, &p.policy).map_err(ApiError::InvalidInput)?;
        let mut f = env.store.get_draft(flow).ok_or_else(|| ApiError::NotFound("no such flow".into()))?;
        let clean = !env.store.draft_changed(flow) && env.store.published(flow).is_some();
        let n = f.triggers.len();
        f.triggers.retain(|t| t.id != trigger);
        if f.triggers.len() == n {
            return Err(ApiError::NotFound("no such trigger".into()));
        }
        env.save_edit(&f, &env.who(), &format!("remove schedule {trigger}"), "").map_err(ApiError::InvalidInput)?;
        let active = clean && env.store.publish(flow, &iyakki_flow::store::PublishReq { by: &env.who(), label: "", changelog: &format!("remove schedule {trigger}"), approved_by: None }).is_ok();
        Ok(json!({"removed": trigger, "timed_left": f.triggers.iter().filter(|t| t.kind.is_timed()).count(), "active": active}))
    }

    fn schedule_pause(&self, p: &Principal, flow: &str, paused: bool) -> ApiResult<Value> {
        let env = crate::flows::FlowEnv::open(&self.svc, &p.user, &p.policy).map_err(ApiError::InvalidInput)?;
        if !env.summaries().iter().any(|f| f.id == flow) {
            return Err(ApiError::NotFound("no such flow".into()));
        }
        env.engine.pause_schedule(flow, paused);
        Ok(json!({"flow": flow, "paused": env.engine.schedule_paused(flow)}))
    }

    fn data_call(&self, p: &Principal, tool: &str, args: &Value) -> ApiResult<String> {
        let cwd = crate::scope::user_home(&p.user);
        let cwd = if cwd.is_dir() { cwd } else { std::path::PathBuf::from("/") };
        crate::datatools::call(tool, args, &p.policy, &p.user, &cwd, self.svc.dir()).map_err(ApiError::InvalidInput)
    }

    fn voice_offer(&self, _p: &Principal) -> ApiResult<(String, String)> {
        self.svc.cloud_voice_offer().map_err(ApiError::Unsupported)
    }

    fn voice_return(&self, _p: &Principal, addr: &str, offer: &str) -> ApiResult<()> {
        self.svc.cloud_voice_return(addr, offer).map_err(ApiError::Unsupported)
    }

    fn web_access(&self, _p: &Principal) -> ApiResult<Value> {
        use crate::webaccess as wa;
        let (on, port) = (self.svc.web_access_on(), self.svc.web_access_port());
        let st = wa::read_status(self.svc.dir());
        let ips: Vec<String> = crate::webaccess::local_ips();
        let shown = if st.port != 0 { st.port } else { port };
        let urls = if on || st.listening { wa::urls(&crate::devname::label(self.svc.dir()), &ips, shown) } else { vec![] };
        Ok(json!({"on": on, "port": port, "listening": st.listening, "boot": st.boot, "error": st.error, "status": st.line(on),
            "urls": urls, "fingerprint": crate::devmode::cert_fingerprint(self.svc.dir()), "exposes": wa::EXPOSES,
            // the caller is an administrator who signed in with a password, so the switch's precondition holds
            "has_admin_password": true}))
    }

    fn set_web_access(&self, _p: &Principal, on: Option<bool>, port: Option<u16>) -> ApiResult<Vec<(String, String)>> {
        use crate::webaccess as wa;
        let mut done = Vec::new();
        if let Some(p) = port {
            let p = wa::check_port(p).map_err(ApiError::InvalidInput)?;
            self.svc.set_web_access_port(p).map_err(ApiError::InvalidInput)?;
            done.push(("settings.web_access.port".to_string(), wa::effective_port(p).to_string()));
        }
        if let Some(on) = on {
            self.svc.set_web_access(on).map_err(ApiError::InvalidInput)?;
            done.push(("settings.web_access".to_string(), format!("{} (port {}, HTTPS)", if on { "on" } else { "off" }, self.svc.web_access_port())));
        }
        Ok(done)
    }
}

fn run_summary_json(r: &iyakki_flow::model::RunSummary) -> Value {
    json!({"id": r.id, "flow": r.flow_id, "version": r.version, "status": r.status.label(), "trigger": r.trigger, "created": r.created_ms, "started": r.started_ms, "ended": r.ended_ms,
        "done": r.nodes_done, "total": r.nodes_total, "error": crate::bugs::redact(&r.error), "blocked": crate::bugs::redact(&r.blocked)})
}

/// Everything the service needs, over the machine's services.
pub fn assemble(auth: Arc<dyn Authenticator>, audit: Arc<dyn AuditSink>, svc: Arc<Services>, host: Arc<dyn HostApi>) -> Arc<Deps> {
    assemble_with_os(auth, audit, svc, host, None)
}

/// [`assemble`] with the core's permission-checked machine for an app and a person (`os_for(app, person)`), which the NET SCAN tile scans through (F-SDK-2800).
pub fn assemble_with_os(auth: Arc<dyn Authenticator>, audit: Arc<dyn AuditSink>, svc: Arc<Services>, host: Arc<dyn HostApi>, os_for: Option<super::tilescan::OsFor>) -> Arc<Deps> {
    // the embedded assistant a tile may use: the machine's model, the person's own policy (agent switch and budget) and the audit log
    let who = auth.clone();
    let policy_of: Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync> = Arc::new(move |u: &str| who.lookup(u).map(|p| p.policy));
    let core = crate::corehandle::AgentCore::new(svc.clone()).with_embedded_assistant(svc.chat_backend(), policy_of.clone(), audit.clone()).with_embedded_cameras(policy_of);
    Arc::new(Deps {
        auth,
        audit: audit.clone(),
        store: svc.runs.clone(),
        chat: svc.chat_backend(),
        tools: Arc::new(ServicesTools { svc: svc.clone(), host, audit: audit.clone() }),
        extras: Arc::new(ServicesExtras { core: Arc::new(core), svc, os_for, tasks: Default::default() }),
        system_prompt: AGENT_SYSTEM_PROMPT.to_string(),
    })
}

#[cfg(test)]
mod real_extras_tests {
    //! The cloud profile's flow-run and schedule routes call these methods; the route tests use a fake `Extras`. Here the REAL
    //! implementation runs over a real `Services` and a real flow engine in a temporary folder (no network, no cluster).
    use super::*;
    use iyakki_sec::policy::Role;

    struct Off;
    impl iyakki_proxy::Upstream for Off {
        fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
            Err("offline".into())
        }
    }

    fn rig(tag: &str) -> (ServicesExtras, Principal, std::path::PathBuf) {
        let dir = std::fs::canonicalize({
            let d = std::env::temp_dir().join(format!("iyakki-realextras-{}-{tag}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(&d).unwrap();
            d
        })
        .unwrap();
        let svc = Services::open(&dir.join("svc"), Arc::new(Off), Arc::new(Off)).unwrap();
        let p = Principal { user: "ann".into(), role: "admin".into(), admin: true, policy: Role::Admin.template() };
        (ServicesExtras { core: Arc::new(crate::corehandle::AgentCore::new(svc.clone())), svc, os_for: None, tasks: Default::default() }, p, dir)
    }

    /// F-SDK-3504 part two: the `voice` domain of a REAL `Services` (not a made-up port). The probe says yes, the lists are the real voice desk's (none are set up in a fresh
    /// folder), a person whose role may not use the voice is refused in a sentence and the refusal is an audit line, and a start with no voice set up reads nothing and says so.
    /// Not run here: a real speech engine and a real sound card (Manual needed).
    #[test]
    fn the_voice_domain_over_the_real_services_judges_the_right_and_reads_nothing_without_a_voice() {
        let (x, p, dir) = rig("voice");
        struct Mute;
        impl crate::chat::ChatBackend for Mute {
            fn complete(&self, _h: &[crate::chat::Message]) -> Result<String, String> {
                Err("no model".into())
            }
        }
        let lines = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let l2 = lines.clone();
        let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(move |a: &str, s: &str| l2.lock().unwrap().push(format!("{a} {s}")));
        let ctx = super::super::tiledomain::DomainCtx { chat: Arc::new(Mute), runs: Arc::new(crate::runs::RunStore::new(&dir.join("runs"))), audit: audit.clone(), opens: Default::default() };
        let call = |who: &Principal, m: &str, j: &str| -> Value {
            let d = x.tile_domain(who, "voice", &ctx).expect("a real machine serves the voice domain");
            serde_json::from_str(&d.call(m, j, &*audit).unwrap()).unwrap()
        };
        assert_eq!(call(&p, "available", "{}")["ok"], true);
        assert_eq!(call(&p, "allowed", "{}")["ok"], true, "an administrator may use the voice");
        assert_eq!(call(&p, "voices", "{}")["voices"].as_array().map(Vec::len), Some(0), "a fresh folder has no reading voice set up");
        let none = call(&p, "read_start", r#"{"text":"Hello there.","voice":"nobody"}"#);
        assert_eq!(none["ok"], false, "{none}");
        assert!(none["error"].as_str().is_some_and(|e| !e.is_empty()), "{none}");
        // a person whose policy has no voice right
        let mut q = p.clone();
        q.policy.voice = false;
        assert_eq!(call(&q, "allowed", "{}")["ok"], false);
        assert_eq!(call(&q, "read_start", r#"{"text":"Hello there.","voice":"v1"}"#)["error"], "Your account may not use the voice.");
        let said = lines.lock().unwrap().join("|");
        assert!(said.contains("voice.denied read") && said.contains("voice.refused"), "{said}");
        assert!(!said.contains("Hello there"), "{said}");
        let _ = std::fs::remove_dir_all(dir);
    }

    fn make_flow(x: &ServicesExtras, p: &Principal, id: &str) {
        let env = crate::flows::FlowEnv::open(&x.svc, &p.user, &p.policy).unwrap();
        let mut f = iyakki_flow::model::Flow::new(id, "Daily");
        f.nodes.push(iyakki_flow::model::Node::new("start", "start", json!({})));
        f.nodes.push(iyakki_flow::model::Node::new("end", "end", json!({})));
        f.edges.push(iyakki_flow::model::Edge::new("start", "end"));
        env.create_draft(f, &env.who()).unwrap();
    }

    #[test]
    fn the_real_flow_run_routes_start_list_and_read_a_run_of_the_callers_own_flow_only() {
        let (x, p, dir) = rig("runs");
        make_flow(&x, &p, "f1");
        assert!(x.flows(&p).unwrap().iter().any(|f| f["id"] == "f1"));
        // a flow that is not there, in all three calls
        assert!(matches!(x.flow_run(&p, "nope", false, &Value::Null), Err(ApiError::NotFound(_))));
        assert!(matches!(x.flow_runs(&p, "nope"), Err(ApiError::NotFound(_))));
        assert!(matches!(x.flow_run_get(&p, "f1", "r-nope"), Err(ApiError::NotFound(_))));
        // a run of the draft (the flow is not published)
        let run = match x.flow_run(&p, "f1", false, &json!({"who": "ann"})) {
            Ok(r) => r,
            Err(e) => panic!("the real engine refused to start a run: {e}"),
        };
        assert!(!run.is_empty());
        let t0 = std::time::Instant::now();
        let listed = loop {
            let l = x.flow_runs(&p, "f1").unwrap();
            if !l.is_empty() || t0.elapsed() > std::time::Duration::from_secs(5) {
                break l;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        assert_eq!(listed.len(), 1, "{listed:?}");
        assert_eq!((listed[0]["id"].as_str(), listed[0]["flow"].as_str()), (Some(run.as_str()), Some("f1")));
        let one = x.flow_run_get(&p, "f1", &run).unwrap();
        assert_eq!((one["id"].as_str(), one["flow"].as_str(), one["trigger"].as_str()), (Some(run.as_str()), Some("f1"), Some("manual")));
        assert!(one["status"].is_string() && one["nodes"].is_array());
        // another person has their own environment: they neither see the flow nor the run
        let other = Principal { user: "bob".into(), role: "admin".into(), admin: true, policy: Role::Admin.template() };
        assert!(matches!(x.flow_run(&other, "f1", false, &Value::Null), Err(ApiError::NotFound(_))));
        assert!(matches!(x.flow_run_get(&other, "f1", &run), Err(ApiError::NotFound(_))));
        // the run belongs to f1: asking for it under another flow id is a not-found
        make_flow(&x, &p, "f2");
        assert!(matches!(x.flow_run_get(&p, "f2", &run), Err(ApiError::NotFound(_))));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_flows_domain_serves_the_callers_own_flows_and_a_start_and_a_refusal_come_back_in_the_tiles_wire() {
        let (x, p, dir) = rig("flowsdomain");
        make_flow(&x, &p, "f1");
        let d = x.flows_domain(&p).expect("the machine serves the flows domain");
        let audit = |_: &str, _: &str| {};
        let listed: Value = serde_json::from_str(&d.call("flows", "{}", &audit).unwrap()).unwrap();
        let rows = listed["flows"].as_array().unwrap();
        assert_eq!((rows.len(), rows[0]["id"].as_str(), rows[0]["name"].as_str()), (1, Some("f1"), Some("Daily")));
        let started: Value = serde_json::from_str(&d.call("start", &json!({"flow": "f1", "draft": true}).to_string(), &audit).unwrap()).unwrap();
        let id = started["id"].as_str().expect("a run id").to_string();
        let t0 = std::time::Instant::now();
        loop {
            let runs: Value = serde_json::from_str(&d.call("runs", &json!({"flow": "f1"}).to_string(), &audit).unwrap()).unwrap();
            if runs["runs"].as_array().is_some_and(|l| l.iter().any(|r| r["id"] == id.as_str())) || t0.elapsed() > std::time::Duration::from_secs(5) {
                assert!(runs["runs"].as_array().unwrap().iter().any(|r| r["id"] == id.as_str()), "{runs}");
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let page: Value = serde_json::from_str(&d.call("run", &json!({"id": id}).to_string(), &audit).unwrap()).unwrap();
        assert_eq!(page["flow_name"], "Daily");
        // a run that is not there is a sentence, a method that is not known is an error of the call
        let gone: Value = serde_json::from_str(&d.call("run", r#"{"id":"nope"}"#, &audit).unwrap()).unwrap();
        assert_eq!(gone["error"], "no such run");
        assert!(d.call("nonsense", "{}", &audit).is_err());
        // another person has their own flows
        let other = Principal { user: "bob".into(), role: "admin".into(), admin: true, policy: Role::Admin.template() };
        let theirs: Value = serde_json::from_str(&x.flows_domain(&other).unwrap().call("flows", "{}", &audit).unwrap()).unwrap();
        assert!(theirs["flows"].as_array().unwrap().is_empty(), "{theirs}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_scan_port_scans_through_the_cores_guarded_machine_hands_the_answers_over_once_keeps_the_device_watch_and_adds_a_model_server_for_an_administrator_only() {
        use iyakki_ui_sdk::scan::{Kind, ScanPort, Service};
        let (mut x, p, dir) = rig("scan");
        let fake = Arc::new(iyakki_core_fake::FakeOs::new());
        let nf = fake.netscan_fake();
        nf.set_subnets(vec![iyakki_core_api::netscan::net::Subnet { iface: "eth0".into(), addr: std::net::Ipv4Addr::new(192, 168, 1, 7), prefix: 24 }]);
        let mut found = iyakki_core_api::netscan::HostInfo::new(std::net::Ipv4Addr::new(192, 168, 1, 20));
        found.add(iyakki_core_api::netscan::Service::new(11434, iyakki_core_api::netscan::Kind::Ollama, "Ollama"));
        nf.set_hosts(vec![found]);
        let guard = Arc::new(iyakki_core_local::osguard::OsGuard::over(fake.clone(), &dir));
        let card = guard.card();
        x.os_for = Some(Arc::new(move |app: &str, person: &str| guard.os_for(app, person)));
        let lines = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let sink = lines.clone();
        let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(move |a: &str, s: &str| sink.lock().unwrap().push(format!("{a} {s}")));
        let mut port = super::super::tilescan::ServicesScan::new(x.svc.clone(), x.os_for.as_ref(), &p.user, p.policy.clone(), audit.clone());
        // the networks come from the core's scanner; the addresses of one and a typed target are the scanner's own rules
        let subnets = port.subnets();
        assert_eq!((subnets.len(), subnets[0].iface.as_str(), subnets[0].prefix), (1, "eth0", 24));
        assert!(port.hosts_of(&subnets[0]).len() > 100);
        assert_eq!(port.parse_targets("192.168.1.20").unwrap(), vec![std::net::Ipv4Addr::new(192, 168, 1, 20)]);
        // a scan: the answers are handed over as they come and the end only once
        // a scan is a hard ask: the person's press (a click in the page) is the answer, so the start runs inside that press
        card.dispatch(|| port.scan_start(vec![std::net::Ipv4Addr::new(192, 168, 1, 20)], None)).expect("the core lets the scan app scan");
        let mut events = Vec::new();
        let t0 = std::time::Instant::now();
        while !events.iter().any(|e| matches!(e, iyakki_ui_sdk::scan::Event::Finished { .. })) && t0.elapsed() < std::time::Duration::from_secs(5) {
            events.extend(port.scan_poll());
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(events.iter().any(|e| matches!(e, iyakki_ui_sdk::scan::Event::Finished { .. })), "{events:?}");
        assert!(port.scan_poll().is_empty(), "nothing is handed over twice");
        assert!(nf.calls().iter().any(|c| c.starts_with("start")), "the guarded machine reached the scanner: {:?}", nf.calls());
        // the policy of the account and the device watch
        assert!(port.admin());
        let _ = port.allows_host("192.168.1.20");
        port.set_watching(true);
        assert!(port.watching());
        port.observe_scan(&[iyakki_ui_sdk::scan::Neighbor { ip: "192.168.1.20".into(), mac: "aa:bb:cc:dd:ee:01".into(), iface: "eth0".into() }], 100);
        assert_eq!(port.devices().len(), 1);
        assert!(port.rename_device("aa:bb:cc:dd:ee:01", "Printer") && port.devices()[0].name == "Printer");
        assert!(port.forget_device("aa:bb:cc:dd:ee:01") && port.devices().is_empty());
        // a model server found by the scan is added to Models by an administrator, with its key in the vault and no key in any audit line
        let mut svc = Service { port: 11434, proto: "tcp", kind: Kind::Ollama, name: "Ollama".into(), detail: String::new(), confidence: iyakki_ui_sdk::scan::Confidence::High, risk: None, models: vec![], url: None };
        svc.models = vec!["llama3".into()];
        let ip = std::net::Ipv4Addr::new(192, 168, 1, 20);
        let admin = port.add_model_server(ip, &svc, "ollama-192-168-1-20", "http://192.168.1.20:11434", "llama3", "");
        assert!(admin.is_ok(), "{admin:?}");
        assert!(x.svc.settings.lock().unwrap().get().provider("ollama-192-168-1-20").is_some());
        let user = Principal { user: "kim".into(), role: "user".into(), admin: false, policy: Role::User.template() };
        let mut other = super::super::tilescan::ServicesScan::new(x.svc.clone(), x.os_for.as_ref(), &user.user, user.policy.clone(), audit);
        assert_eq!(other.add_model_server(ip, &svc, "ollama-x", "http://192.168.1.20:11434", "llama3", "secret-key").unwrap_err(), "Only an administrator can add models.");
        assert!(x.svc.settings.lock().unwrap().get().provider("ollama-x").is_none());
        assert!(!lines.lock().unwrap().iter().any(|l| l.contains("secret-key")), "{:?}", lines.lock().unwrap());
        // a machine that gives the web service no scanner refuses a scan in words and still lists the devices
        let mut none = super::super::tilescan::ServicesScan::new(x.svc.clone(), None, &p.user, p.policy.clone(), Arc::new(|_: &str, _: &str| {}));
        assert_eq!(none.scan_start(vec![ip], None).unwrap_err(), super::super::tilescan::NO_SCANNER);
        assert!(none.subnets().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_system_port_reads_the_disks_the_about_line_and_the_cluster_and_refuses_the_log_and_a_pod_without_the_right_or_a_cluster() {
        use iyakki_ui_sdk::system::SystemPort;
        let (x, p, dir) = rig("system");
        let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(|_: &str, _: &str| {});
        // a made-up machine: the real process list of a build host holds other programs and the claims other tests leave in the same process
        let mut port = super::super::tilesystem::ServicesSystem::new(x.core.clone(), x.svc.clone(), x.svc.runs.clone(), &p.user, p.policy.clone(), audit.clone()).with_roots(iyakki_core_local::sysinfo::tests::machine("real-extras-system"));
        let s = port.snapshot();
        assert!(s.admin && s.cpus >= 1);
        let labels: Vec<&str> = s.disks.iter().map(|d| d.label.as_str()).collect();
        assert!(labels.contains(&"Data disk") && labels.contains(&"System disk"), "{labels:?}");
        assert!(s.disks.iter().all(|d| d.total >= d.free && d.total > 0), "{:?}", s.disks);
        assert!(!s.about.is_empty() && !s.zram.is_empty(), "the about line and the compressed-memory line: {s:?}");
        assert_eq!((s.cluster.installed, s.cluster.line.as_str()), (false, "not installed"));
        assert!(s.mine.is_empty() && s.hardware.is_empty(), "nobody claimed a program here: mine {:?}, hardware {:?}", s.mine, s.hardware);
        assert_eq!(port.cluster_log(10).unwrap_err(), "no dev cluster is installed");
        assert!(port.take_pod_busy().is_none(), "nothing was asked");
        // a person without the administrator right reads neither the log nor a pod nor the hardware, and gets no process list
        let user = Principal { user: "kim".into(), role: "user".into(), admin: false, policy: Role::User.template() };
        let mut plain = super::super::tilesystem::ServicesSystem::new(x.core.clone(), x.svc.clone(), x.svc.runs.clone(), &user.user, user.policy.clone(), audit);
        assert!(plain.cluster_log(10).unwrap_err().contains("only an administrator"));
        assert!(plain.ask_pod_busy("default", "web").unwrap_err().contains("only an administrator"));
        assert!(plain.read_hardware().is_empty());
        assert!(plain.snapshot().procs.is_empty());
        // Mine: a program that is not yours is not stopped from that page, and nothing protected is stopped at all
        assert!(plain.signal(1, false, true).unwrap_err().contains("system itself"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_inbox_port_lists_the_persons_own_browser_questions_and_an_answer_ends_the_wait_of_the_tool_that_asked_and_is_audited_without_the_page() {
        use iyakki_shared::browserconsent::{willingness_text, Answer as Shared, ConsentKind};
        use iyakki_ui_sdk::inbox::{Answer, InboxPort};
        let (x, p, dir) = rig("inboxq");
        let lines = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let sink = lines.clone();
        let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(move |a: &str, s: &str| sink.lock().unwrap().push(format!("{a} {s}")));
        let mut port = super::super::tileinbox::ServicesInbox::new(x.svc.clone(), x.svc.runs.clone(), &p.user, p.policy.clone(), audit);
        let book = x.svc.browser.consent.clone();
        let id = book.create(&p.user, ConsentKind::Look, "a.test", &willingness_text("a.test", None), "click the secret button", 1).unwrap();
        let other = book.create("bob", ConsentKind::Look, "b.test", &willingness_text("b.test", None), "", 1).unwrap();
        let q = port.browser_questions();
        assert_eq!((q.len(), q[0].id.as_str(), q[0].domain.as_str()), (1, id.as_str(), "a.test"), "only the person's own question");
        assert_eq!(port.answer_browser(&other, Answer::Allow).unwrap_err(), "That question is not waiting any more.", "another person's question is not answerable here");
        port.answer_browser(&id, Answer::AllowSession).unwrap();
        assert_eq!(book.wait(&id, std::time::Duration::from_millis(10)), Some(Shared::AllowSession), "the tool that asked is released");
        let text = lines.lock().unwrap().join("\n");
        assert!(text.contains("browser.agent.answer a.test look allowed for the session") && !text.contains("secret button"), "{text}");
        assert!(port.browser_questions().is_empty());
        assert!(port.answer_browser(&id, Answer::Deny).is_err(), "only once");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_real_schedule_methods_save_list_pause_and_delete_a_timed_trigger_on_the_flows_draft() {
        let (x, p, dir) = rig("sched");
        make_flow(&x, &p, "f1");
        assert!(matches!(x.schedule_save(&p, "nope", &json!({"kind": "cron", "expr": "0 9 * * *"})), Err(ApiError::NotFound(_))));
        // a flow that was never published: the trigger is saved in the draft and the note says to publish
        let saved = x.schedule_save(&p, "f1", &json!({"id": "t1", "kind": "cron", "expr": "0 9 * * *"})).unwrap();
        assert_eq!(saved["active"], json!(false), "{saved}");
        assert!(saved["note"].as_str().unwrap().contains("publish"), "{saved}");
        assert_eq!(saved["next"].as_array().unwrap().len(), 5, "five coming times are shown");
        let list = x.schedules(&p).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!((list[0]["flow"].as_str(), list[0]["trigger"]["id"].as_str(), list[0]["active"].clone(), list[0]["paused"].clone()), (Some("f1"), Some("t1"), json!(false), json!(false)));
        // (a cron expression is checked by the route before this method is called, see schedules.rs; here a trigger of an unknown kind is refused)
        assert!(matches!(x.schedule_save(&p, "f1", &json!({"id": "t3", "kind": "sometimes"})), Err(ApiError::InvalidInput(_))));
        // a published flow with no other unpublished change: the schedule goes live at once, and deleting it publishes the removal
        make_flow(&x, &p, "f3");
        {
            let env = crate::flows::FlowEnv::open(&x.svc, &p.user, &p.policy).unwrap();
            env.store.publish("f3", &iyakki_flow::store::PublishReq { by: &env.who(), label: "", changelog: "first", approved_by: None }).unwrap();
        }
        let live = x.schedule_save(&p, "f3", &json!({"id": "t1", "kind": "interval", "every_s": 3600})).unwrap();
        assert_eq!(live["active"], json!(true), "{live}");
        assert!(x.schedules(&p).unwrap().iter().any(|s| s["flow"] == "f3" && s["active"] == json!(true)));
        let off = x.schedule_delete(&p, "f3", "t1").unwrap();
        assert_eq!((off["timed_left"].clone(), off["active"].clone()), (json!(0), json!(true)), "{off}");
        // pause and resume
        assert_eq!(x.schedule_pause(&p, "f1", true).unwrap()["paused"], json!(true));
        assert_eq!(x.schedules(&p).unwrap()[0]["paused"], json!(true));
        assert_eq!(x.schedule_pause(&p, "f1", false).unwrap()["paused"], json!(false));
        assert!(matches!(x.schedule_pause(&p, "nope", true), Err(ApiError::NotFound(_))));
        // delete: an unknown trigger is a not-found, the real one goes
        assert!(matches!(x.schedule_delete(&p, "f1", "t-missing"), Err(ApiError::NotFound(_))));
        let gone = x.schedule_delete(&p, "f1", "t1").unwrap();
        assert_eq!(gone["removed"], json!("t1"));
        assert!(x.schedules(&p).unwrap().iter().all(|s| s["trigger"]["id"] != "t1"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// F-SDK-8300, Test 70 (2026-12-19, AMD host): the `app` domain (a tile asks the editor to open a file) over the REAL machine of a person: the real core's files
    /// (`AgentCore` as `Files`: a real home folder on disk, real symbolic links, a real big file) and the real account policy, not a table of names. The editor is
    /// named only for an account that has it, the request is kept once for the Edit tile and a refusal says why in a sentence. Not run: the browser page that follows
    /// the answer (a real Chrome) and the screen.
    #[test]
    fn the_app_domain_over_the_real_machine_opens_a_real_file_of_the_home_once_and_refuses_what_leaves_it() {
        let (x, p, dir) = rig("appask");
        let home = crate::scope::home_root_for_writes("ann", x.svc.dir());
        std::fs::create_dir_all(home.join("notes")).unwrap();
        std::fs::write(home.join("notes/a.txt"), "hello").unwrap();
        std::fs::write(home.join("notes/big.txt"), vec![b'x'; 300 * 1024]).unwrap();
        let outside = dir.join("outside.txt");
        std::fs::write(&outside, "secret").unwrap();
        std::os::unix::fs::symlink(&outside, home.join("notes/link.txt")).unwrap();
        let lines = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let l2 = lines.clone();
        let audit: Arc<dyn Fn(&str, &str) + Send + Sync> = Arc::new(move |a: &str, s: &str| l2.lock().unwrap().push(format!("{a} {s}")));
        struct Mute;
        impl crate::chat::ChatBackend for Mute {
            fn complete(&self, _h: &[crate::chat::Message]) -> Result<String, String> {
                Err("no model".into())
            }
        }
        let ctx = super::super::tiledomain::DomainCtx { chat: Arc::new(Mute), runs: Arc::new(crate::runs::RunStore::new(&dir.join("runs"))), audit: audit.clone(), opens: Default::default() };
        let call = |who: &Principal, m: &str, j: &str| -> Value {
            let d = x.tile_domain(who, "app", &ctx).expect("a real machine serves the app domain");
            serde_json::from_str(&d.call(m, j, &*audit).unwrap()).unwrap()
        };
        assert_eq!(call(&p, "available", "{}")["apps"], json!(["edit"]));
        let ok = call(&p, "ask", r#"{"app":"edit","item":"open:notes/a.txt"}"#);
        assert_eq!(ok["ok"], true, "{ok}");
        assert_eq!(call(&p, "take_open", "{}")["item"], "open:notes/a.txt");
        assert_eq!(call(&p, "take_open", "{}")["item"], Value::Null, "the request is given once");
        for (item, why) in [
            ("open:notes/missing.txt", "cannot open that"),
            ("open:../outside.txt", "cannot open that"),
            ("open:/etc/hostname", "cannot open that"),
            ("open:notes/link.txt", "cannot open that"),
            ("open:notes/big.txt", "cannot open that"),
        ] {
            let r = call(&p, "ask", &json!({"app": "edit", "item": item}).to_string());
            assert_eq!(r["ok"], false, "{item}: {r}");
            assert!(r["error"].as_str().is_some_and(|e| e.contains(why)), "{item}: {r}");
        }
        assert_eq!(call(&p, "take_open", "{}")["item"], Value::Null, "a refusal leaves nothing to follow");
        assert_eq!(call(&p, "ask", r#"{"app":"terminal","item":"open:notes/a.txt"}"#)["error"], "This page can only ask the editor.");
        // an account without the editor is not offered it
        let mut q = p.clone();
        q.policy.apps.retain(|a| *a != iyakki_sec::policy::App::Edit);
        assert_eq!(call(&q, "available", "{}")["apps"], json!([]));
        assert_eq!(call(&q, "ask", r#"{"app":"edit","item":"open:notes/a.txt"}"#)["error"], "Your account may not use the editor.");
        let said = lines.lock().unwrap().join("|");
        assert!(said.contains("edit.open-from-chat notes/a.txt") && said.contains("edit.open-from-chat refused"), "{said}");
        assert!(!said.contains("hello"), "the audit names the file, never the words: {said}");
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The Mesh tile's Consul connection over the machine's services: the address is the core's `mesh` config, the token lives in the system vault under
/// the name the usual MESH screen uses, the requests go through the core's quick upstream, and the person's host policy decides what may be reached.
struct ServicesMesh {
    svc: Arc<Services>,
    files: Arc<crate::corehandle::AgentCore>,
    user: String,
    policy: iyakki_sec::policy::Policy,
}

impl super::tilemesh::MeshHost for ServicesMesh {
    fn address(&self) -> String {
        use iyakki_core_api::Core;
        self.files.port_files().config_get(&self.user, "mesh").ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v["address"].as_str().map(str::to_string)).unwrap_or_default()
    }
    fn can_configure(&self) -> bool {
        self.policy.manage_settings
    }
    fn allows_host(&self, host: &str) -> bool {
        self.policy.allows_host(host)
    }
    fn has_token(&self) -> bool {
        self.svc.system_names().map(|n| n.iter().any(|x| x == super::tilemesh::TOKEN_NAME)).unwrap_or(false)
    }
    fn store_token(&self, token: &str) -> Result<(), String> {
        self.svc.system_set(super::tilemesh::TOKEN_NAME, token).map_err(|e| e.to_string())
    }
    fn save_address(&self, address: &str) -> Result<(), String> {
        use iyakki_core_api::Core;
        self.files.port_files().config_set(&self.user, "mesh", &json!({ "address": address }).to_string())
    }
    fn client(&self, address: &str) -> Result<iyakki_shared::consul::Consul, String> {
        let token = self.svc.secrets.resolve(&format!("vault:{}", super::tilemesh::TOKEN_NAME), None).ok().map(|t| t.to_string());
        iyakki_shared::consul::Consul::new(address, token, self.svc.quick_upstream())
    }
}

/// The Usage tile's log over the machine's services: the person's own numbers, everyone's for the settings permission (the rule the usual screen applies),
/// in the machine's time zone.
struct ServicesUsage {
    svc: Arc<Services>,
    user: String,
    may_see_all: bool,
}

impl super::tileusage::UsageHost for ServicesUsage {
    fn can_see_everyone(&self) -> bool {
        self.may_see_all
    }
    fn series(&self, range: iyakki_tile_api::usage::Range, everyone: bool) -> Result<iyakki_tile_api::usage::Series, String> {
        use iyakki_tile_api::usage::UsageSource;
        let src = crate::facets_b4::UsageHandle(self.svc.clone());
        let now = src.now_unix();
        Ok(src.series(range, now, if everyone { None } else { Some(&self.user) }))
    }
}
