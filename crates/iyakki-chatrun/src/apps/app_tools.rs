//! The tools the SDK apps declare (`tool_specs` and `run_tool` of the PDF, Voice, Inbox, Tales apps and the rest), offered to the person's assistant by the
//! run engine (F-SDK-1605, F-SDK-1780): the engine asks an [`AppToolHost`] which tools the person's open apps offer and routes a call to the app through it.
//! The host lives where the apps run (the program that draws the screen) and is installed once ([`install_host`]); a core with no host offers nothing extra.
//!
//! Rules the engine holds, whatever the host is: only the tools the host listed for THIS person can be called (a name the host did not list is refused, never
//! forwarded); a tool that changes something is `Risk::Ask` and so shows the approval card of the chat before it runs; a tool never shadows one of the
//! account's own tools (the account's tool wins); every call, answered or refused, leaves one audit line naming the app and the tool (never the arguments'
//! contents). The host's answer is untrusted text, like any other tool output that comes from outside.
//!
//! The host of the real core is [`BrokerHost`] (F-SDK-2480, D-APPTOOLS-01): it reads the tool lists the screen program published over the UI socket
//! (`iyakki_core_api::apptools`), whose names already carry the app's id, and sends a call back through the same broker. A person whose policy does not
//! allow an app is never offered that app's tools ([`wrap_installed_for`]); the card for an asking tool is the run engine's, never the program's.

use std::sync::{Arc, OnceLock};

use iyakki_shared::agent::{Risk, ToolDef, Tools};
use iyakki_shared::chat::ToolSpec;
use serde_json::Value;

/// One tool an app offers: the app's id, the tool's name, its description, the JSON Schema of its arguments (as text) and whether the person is asked first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppTool {
    pub app: String,
    pub name: String,
    pub description: String,
    pub schema: String,
    pub ask: bool,
}

/// Where the apps run. `tools` lists what the open apps of `user` offer now (nothing for a person with no app open, and never another person's tools); `call`
/// runs one of them in the app and gives its answer. An implementation must itself refuse a call for a person who is not the one it was asked for.
pub trait AppToolHost: Send + Sync {
    fn tools(&self, user: &str) -> Vec<AppTool>;
    fn call(&self, user: &str, app: &str, tool: &str, args: &Value) -> Result<String, String>;
}

static HOST: OnceLock<Arc<dyn AppToolHost>> = OnceLock::new();

/// Install the host of this program. Only the first call takes effect; returns whether it did.
pub fn install_host(h: Arc<dyn AppToolHost>) -> bool {
    HOST.set(h).is_ok()
}

/// The host of this program, when one was installed (the core without a screen program has none).
pub fn host() -> Option<Arc<dyn AppToolHost>> {
    HOST.get().cloned()
}

type Audit = Arc<dyn Fn(&str, &str) + Send + Sync>;

struct AppTools {
    inner: Arc<dyn Tools>,
    host: Arc<dyn AppToolHost>,
    user: String,
    audit: Audit,
    /// An app whose tools are not offered here (they reach the assistant another way).
    skip: Option<String>,
    /// The person's policy: an app it does not allow offers nothing (the run engine never gives a program's tool more rights than the person has).
    policy: Option<iyakki_sec::policy::Policy>,
}

/// Whether the policy lets the person use the app `id`; an app the policy has no word for is the shell's to open, and it was open.
fn policy_allows(p: &iyakki_sec::policy::Policy, id: &str) -> bool {
    match iyakki_sec::policy::App::from_id(id) {
        Some(a) => p.allows_app(a),
        None => true,
    }
}

/// A name the model may call: the same shape the account's own tools have (letters, digits, `_`, `-`, at most 64).
fn valid_name(n: &str) -> bool {
    !n.is_empty() && n.len() <= 64 && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

impl AppTools {
    /// What the host offers right now that is fit to hand to the model and does not shadow an account tool.
    fn offered(&self) -> Vec<AppTool> {
        let own: Vec<String> = self.inner.defs().into_iter().map(|d| d.spec.name).collect();
        let mut seen: Vec<String> = Vec::new();
        let mut out = Vec::new();
        for t in self.host.tools(&self.user) {
            if self.skip.as_deref() == Some(t.app.as_str()) || self.policy.as_ref().is_some_and(|p| !policy_allows(p, &t.app)) || !valid_name(&t.name) || own.contains(&t.name) || seen.contains(&t.name) || serde_json::from_str::<Value>(&t.schema).is_err() {
                continue;
            }
            seen.push(t.name.clone());
            out.push(t);
        }
        out
    }

    fn find(&self, name: &str) -> Option<AppTool> {
        self.offered().into_iter().find(|t| t.name == name)
    }
}

/// `inner` plus the tools the apps of `user` offer through `host`. The wrapper asks the host on every listing, so a tool of an app opened later is there on the
/// next step of the same run.
pub fn wrap(inner: Arc<dyn Tools>, host: Arc<dyn AppToolHost>, user: &str, audit: Audit) -> Arc<dyn Tools> {
    Arc::new(AppTools { inner, host, user: user.to_string(), audit, skip: None, policy: None })
}

/// [`wrap`] with the host this program installed; `inner` unchanged when there is none.
pub fn wrap_installed(inner: Arc<dyn Tools>, user: &str, audit: Audit) -> Arc<dyn Tools> {
    wrap_installed_except(inner, user, audit, None)
}

/// [`wrap_installed`] without the tools of the app `skip` (the Chat app's own tools reach its assistant through the app's session).
pub fn wrap_installed_except(inner: Arc<dyn Tools>, user: &str, audit: Audit, skip: Option<&str>) -> Arc<dyn Tools> {
    match host() {
        Some(h) => wrap_except(inner, h, user, audit, skip),
        None => inner,
    }
}

/// [`wrap`] without the tools of the app `skip`.
pub fn wrap_except(inner: Arc<dyn Tools>, host: Arc<dyn AppToolHost>, user: &str, audit: Audit, skip: Option<&str>) -> Arc<dyn Tools> {
    Arc::new(AppTools { inner, host, user: user.to_string(), audit, skip: skip.map(str::to_string), policy: None })
}

/// [`wrap_installed_except`] for a person with this policy: the tools of an app the policy does not allow are not offered and cannot be called by name.
pub fn wrap_installed_for(inner: Arc<dyn Tools>, user: &str, audit: Audit, skip: Option<&str>, policy: &iyakki_sec::policy::Policy) -> Arc<dyn Tools> {
    match host() {
        Some(h) => wrap_for(inner, h, user, audit, skip, policy),
        None => inner,
    }
}

/// [`wrap_except`] for a person with this policy.
pub fn wrap_for(inner: Arc<dyn Tools>, host: Arc<dyn AppToolHost>, user: &str, audit: Audit, skip: Option<&str>, policy: &iyakki_sec::policy::Policy) -> Arc<dyn Tools> {
    Arc::new(AppTools { inner, host, user: user.to_string(), audit, skip: skip.map(str::to_string), policy: Some(policy.clone()) })
}

/// The host of the real core: the tools the screen program published, read from the broker of this process, and the calls sent back through it
/// (`iyakki_core_api::apptools`, F-SDK-2480). It adds nothing of its own to the rules: the names are the broker's (`app__tool`), a call goes only to a name the
/// broker lists for this person, and a program that is not connected offers nothing.
pub struct BrokerHost(pub Arc<dyn iyakki_core_api::OfferedTools>);

impl AppToolHost for BrokerHost {
    fn tools(&self, user: &str) -> Vec<AppTool> {
        self.0.listed(user).into_iter().map(|t| AppTool { app: t.app, name: t.name, description: t.description, schema: t.schema, ask: t.ask }).collect()
    }
    fn call(&self, user: &str, _app: &str, tool: &str, args: &Value) -> Result<String, String> {
        self.0.call(user, tool, &args.to_string())
    }
}

/// Install the host over the broker of this process, once (the core's start-up does it; a second call changes nothing). Returns whether this call did.
pub fn install_broker_host() -> bool {
    install_host(Arc::new(BrokerHost(iyakki_core_api::apptools::shared())))
}

impl Tools for AppTools {
    fn defs(&self) -> Vec<ToolDef> {
        let mut d = self.inner.defs();
        for t in self.offered() {
            let schema = serde_json::from_str(&t.schema).unwrap_or(Value::Null);
            d.push(ToolDef { spec: ToolSpec { name: t.name.clone(), description: format!("{} (app {})", t.description, t.app), schema }, risk: if t.ask { Risk::Ask } else { Risk::Safe }, untrusted: true });
        }
        d
    }

    fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        let Some(t) = self.find(name) else { return self.inner.call(name, args) };
        let r = self.host.call(&self.user, &t.app, &t.name, args);
        (self.audit)("app.tool", &format!("{}:{} {}", t.app, t.name, if r.is_ok() { "done" } else { "failed" }));
        r
    }

    fn describe(&self, name: &str, args: &Value) -> String {
        match self.find(name) {
            Some(t) => {
                let text = args.to_string();
                let short: String = text.chars().take(200).collect();
                format!("{}: {} {}", t.app, t.name, short)
            }
            None => self.inner.describe(name, args),
        }
    }

    fn inner_tools(&self) -> Option<&dyn Tools> {
        Some(&*self.inner)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Base;
    impl Tools for Base {
        fn defs(&self) -> Vec<ToolDef> {
            vec![ToolDef { spec: ToolSpec { name: "time_now".into(), description: "x".into(), schema: serde_json::json!({"type": "object"}) }, risk: Risk::Safe, untrusted: false }]
        }
        fn call(&self, name: &str, _a: &Value) -> Result<String, String> {
            if name == "time_now" { Ok("noon".into()) } else { Err(format!("unknown tool {name}")) }
        }
        fn describe(&self, name: &str, _a: &Value) -> String {
            format!("base {name}")
        }
    }

    #[derive(Default)]
    struct Fake {
        calls: Mutex<Vec<(String, String, String, String)>>,
    }

    fn t(app: &str, name: &str, ask: bool) -> AppTool {
        AppTool { app: app.into(), name: name.into(), description: format!("{name} does a thing"), schema: r#"{"type":"object"}"#.into(), ask }
    }

    impl AppToolHost for Fake {
        fn tools(&self, user: &str) -> Vec<AppTool> {
            if user != "ann" {
                return Vec::new();
            }
            vec![t("pdf", "pdf_view_status", false), t("pdf", "pdf_view_open", true), t("voice", "time_now", false), t("pdf", "bad name!", false), AppTool { schema: "{not json".into(), ..t("tales", "tales_broken", false) }, t("inbox", "pdf_view_status", false)]
        }
        fn call(&self, user: &str, app: &str, tool: &str, args: &Value) -> Result<String, String> {
            self.calls.lock().unwrap().push((user.into(), app.into(), tool.into(), args.to_string()));
            if tool == "pdf_view_open" && args.get("path").is_none() {
                return Err("say `path`".into());
            }
            Ok(format!("{app} answered {tool}"))
        }
    }

    fn audits() -> (Audit, Arc<Mutex<Vec<(String, String)>>>) {
        let log: Arc<Mutex<Vec<(String, String)>>> = Arc::default();
        let l2 = log.clone();
        (Arc::new(move |a, d| l2.lock().unwrap().push((a.into(), d.into()))), log)
    }

    #[test]
    fn the_apps_tools_are_listed_with_their_risk_and_never_shadow_an_account_tool_a_bad_name_or_a_bad_schema() {
        let (a, _) = audits();
        let tools = wrap(Arc::new(Base), Arc::new(Fake::default()), "ann", a);
        let defs = tools.defs();
        let names: Vec<&str> = defs.iter().map(|d| d.spec.name.as_str()).collect();
        assert_eq!(names, ["time_now", "pdf_view_status", "pdf_view_open"], "the account's tool wins, one entry for a name two apps offer, a bad name and a bad schema are left out");
        let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).unwrap().risk;
        assert_eq!(risk("pdf_view_status"), Risk::Safe);
        assert_eq!(risk("pdf_view_open"), Risk::Ask, "a tool that changes something shows the approval card");
        assert!(defs.iter().filter(|d| d.spec.name != "time_now").all(|d| d.untrusted), "what an app answers comes from outside");
    }

    #[test]
    fn a_call_reaches_the_app_for_this_person_and_leaves_one_audit_line_whether_it_worked_or_not() {
        let (a, log) = audits();
        let host = Arc::new(Fake::default());
        let tools = wrap(Arc::new(Base), host.clone(), "ann", a);
        assert_eq!(tools.call("pdf_view_status", &serde_json::json!({})).unwrap(), "pdf answered pdf_view_status");
        assert!(tools.call("pdf_view_open", &serde_json::json!({})).is_err());
        assert_eq!(tools.call("time_now", &serde_json::json!({})).unwrap(), "noon", "an account tool is answered by the account's own tools");
        let calls = host.calls.lock().unwrap().clone();
        assert_eq!(calls.len(), 2, "the account's tool never went to the host");
        assert!(calls.iter().all(|c| c.0 == "ann"));
        let log = log.lock().unwrap().clone();
        assert_eq!(log, [("app.tool".to_string(), "pdf:pdf_view_status done".to_string()), ("app.tool".to_string(), "pdf:pdf_view_open failed".to_string())], "one line per call, naming the app and the tool and no argument");
    }

    #[test]
    fn a_name_the_host_did_not_list_for_this_person_is_never_forwarded() {
        let (a, log) = audits();
        let host = Arc::new(Fake::default());
        // another account: the host lists nothing for her, so nothing is offered and nothing is forwarded
        let tools = wrap(Arc::new(Base), host.clone(), "bob", a.clone());
        assert_eq!(tools.defs().len(), 1);
        assert!(tools.call("pdf_view_open", &serde_json::json!({"path": "/x"})).is_err(), "bob may not reach an app tool that only ann was offered");
        let ann = wrap(Arc::new(Base), host.clone(), "ann", a);
        assert!(ann.call("tales_broken", &serde_json::json!({})).is_err(), "a tool left out of the listing cannot be called by name");
        assert!(ann.call("not_a_tool", &serde_json::json!({})).is_err());
        assert!(host.calls.lock().unwrap().is_empty(), "nothing reached the host");
        assert!(log.lock().unwrap().is_empty());
    }

    #[test]
    fn the_approval_text_names_the_app_the_tool_and_the_arguments_and_the_wrapper_forwards_what_it_does_not_decide() {
        let (a, _) = audits();
        let tools = wrap(Arc::new(Base), Arc::new(Fake::default()), "ann", a);
        let text = tools.describe("pdf_view_open", &serde_json::json!({"path": "/home/ann/a.pdf"}));
        assert!(text.contains("pdf") && text.contains("pdf_view_open") && text.contains("/home/ann/a.pdf"), "{text}");
        assert_eq!(tools.describe("time_now", &serde_json::json!({})), "base time_now");
        assert!(tools.inner_tools().is_some(), "a wrapper forwards what the tools underneath decide");
        let long = serde_json::json!({"path": "x".repeat(5000)});
        assert!(tools.describe("pdf_view_open", &long).chars().count() < 300, "a card never carries a whole document");
    }

    /// A bottom that keeps a short grant of its own, like the screen and camera tools do: "always" for `shot` makes the grant and does not last for the run.
    #[derive(Default)]
    struct Granting(std::sync::atomic::AtomicBool);
    impl Tools for Granting {
        fn defs(&self) -> Vec<ToolDef> {
            vec![]
        }
        fn call(&self, name: &str, _a: &Value) -> Result<String, String> {
            Err(format!("unknown tool {name}"))
        }
        fn describe(&self, name: &str, _a: &Value) -> String {
            name.into()
        }
        fn pre_approved(&self, name: &str) -> bool {
            name == "shot" && self.0.load(std::sync::atomic::Ordering::SeqCst)
        }
        fn approved_always(&self, name: &str) -> bool {
            if name == "shot" {
                self.0.store(true, std::sync::atomic::Ordering::SeqCst);
                return false;
            }
            true
        }
    }

    #[test]
    fn the_approval_hooks_of_the_tools_underneath_are_not_swallowed_by_the_app_tools_wrapper() {
        let (a, _) = audits();
        let bottom = Arc::new(Granting::default());
        let tools = wrap(bottom.clone(), Arc::new(Fake::default()), "ann", a);
        assert!(!tools.pre_approved("shot"));
        assert!(!tools.approved_always("shot"), "the bottom's answer: the grant is short, not for the run");
        assert!(bottom.0.load(std::sync::atomic::Ordering::SeqCst), "the grant was made at the bottom");
        assert!(tools.pre_approved("shot"), "and the wrapper reports it");
        assert!(!tools.pre_approved("other") && tools.approved_always("other"));
    }

    #[test]
    fn without_a_host_the_chain_is_unchanged() {
        let (a, _) = audits();
        let base: Arc<dyn Tools> = Arc::new(Base);
        if host().is_none() {
            let same = wrap_installed(base.clone(), "ann", a);
            assert_eq!(same.defs().len(), 1);
        }
    }

    #[test]
    fn the_tools_of_a_skipped_app_are_not_offered_and_not_reachable_by_name() {
        let (a, _) = audits();
        let host = Arc::new(Fake::default());
        let tools = wrap_except(Arc::new(Base), host.clone(), "ann", a, Some("pdf"));
        let names: Vec<String> = tools.defs().into_iter().map(|d| d.spec.name).collect();
        assert_eq!(names, ["time_now", "pdf_view_status"], "only the other app's tool (inbox) is left: {names:?}");
        assert!(tools.call("pdf_view_open", &serde_json::json!({"path": "/x"})).is_err(), "a skipped app's tool cannot be called by name");
        assert!(host.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn a_person_whose_policy_does_not_allow_an_app_is_never_offered_its_tools_and_cannot_call_them_by_name() {
        use iyakki_sec::policy::{App, Role};
        struct Mesh;
        impl AppToolHost for Mesh {
            fn tools(&self, _user: &str) -> Vec<AppTool> {
                vec![t("mesh", "mesh_status", false), t("pdf", "pdf_view_status", false)]
            }
            fn call(&self, _user: &str, app: &str, tool: &str, _args: &Value) -> Result<String, String> {
                Ok(format!("{app} ran {tool}"))
            }
        }
        let (a, log) = audits();
        let mut policy = Role::Admin.template();
        assert!(policy.allows_app(App::Mesh));
        policy.apps.remove(&App::Mesh);
        let tools = wrap_for(Arc::new(Base), Arc::new(Mesh), "ann", a.clone(), None, &policy);
        let names: Vec<String> = tools.defs().into_iter().map(|d| d.spec.name).collect();
        assert_eq!(names, ["time_now", "pdf_view_status"], "an app the policy does not allow offers nothing; an app the policy has no word for is the shell's to open");
        assert!(tools.call("mesh_status", &serde_json::json!({})).is_err());
        assert_eq!(tools.call("pdf_view_status", &serde_json::json!({})).unwrap(), "pdf ran pdf_view_status");
        assert_eq!(log.lock().unwrap().len(), 1, "the refused name never reached the host or the audit");
        let all = wrap_for(Arc::new(Base), Arc::new(Mesh), "ann", a, None, &Role::Admin.template());
        assert_eq!(all.defs().len(), 3);
    }

    #[test]
    fn the_broker_host_offers_what_the_program_published_with_the_apps_prefix_and_sends_a_call_back_through_the_broker() {
        use iyakki_core_api::apptools::{AppTools as _, ProgramTool, ToolBroker};
        let broker = Arc::new(ToolBroker::new());
        let spec = |name: &str, ask: bool| ProgramTool { app: "pdf".into(), name: name.into(), description: "d".into(), schema: r#"{"type":"object"}"#.into(), ask };
        broker.publish("ann", &[spec("pdf_view_status", false), spec("pdf_view_open", true)]).unwrap();
        let (a, log) = audits();
        let tools = wrap(Arc::new(Base), Arc::new(BrokerHost(broker.clone())), "ann", a);
        let defs = tools.defs();
        let names: Vec<&str> = defs.iter().map(|d| d.spec.name.as_str()).collect();
        assert_eq!(names, ["time_now", "pdf__pdf_view_status", "pdf__pdf_view_open"]);
        assert_eq!(defs[2].risk, Risk::Ask, "the program's own word about asking becomes the core's card");
        let program = broker.clone();
        let p = std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            loop {
                if let Some(c) = program.next_call("ann") {
                    program.answer("ann", &c.id, Ok(format!("{} ran {}", c.app, c.tool))).unwrap();
                    return c;
                }
                assert!(std::time::Instant::now() < deadline, "no call came");
                std::thread::yield_now();
            }
        });
        assert_eq!(tools.call("pdf__pdf_view_status", &serde_json::json!({})).unwrap(), "pdf ran pdf_view_status");
        assert_eq!(p.join().unwrap().tool, "pdf_view_status", "the app is called by its own name");
        assert_eq!(log.lock().unwrap().as_slice(), [("app.tool".to_string(), "pdf:pdf__pdf_view_status done".to_string())]);
        // another person has none of it, and a name the program never published is nothing
        let (b, _) = audits();
        let bob = wrap(Arc::new(Base), Arc::new(BrokerHost(broker)), "bob", b);
        assert_eq!(bob.defs().len(), 1);
        assert!(bob.call("pdf__pdf_view_status", &serde_json::json!({})).is_err());
    }
}
