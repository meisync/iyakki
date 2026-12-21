//! Keyless models in the chooser and the chat (lane K2, docs/development/KEYLESS-MODELS.md "In the chooser and the chat"): the services host lists the
//! group "Try without a key" with its flags, a pick without consent shows the consent card and stores nothing until yes, the choice and the consent are
//! per person, the chat answers through the keyless backend, a 429 and a withdrawal are said in words. A fake transport only: no test here touches the
//! internet.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_core_api::assistant::{AssistEvent, Assistant, SessionSpec};
use iyakki_core_api::AuditSink;
use iyakki_proxy::{Upstream, UpstreamResponse};

use crate::chat::{ChatBackend, Message, ModelTurn, ToolSpec};
use crate::embedassist::{AgentAssistant, AssistantHost, ServicesHost, COST_NEEDS_YES, COST_NO_MODEL, COST_ON, KEYLESS_GROUP, KEYLESS_PREFIX};
use crate::keylessmodels::Keyless;
use crate::services::Services;

const KILO_LIST: &str = r#"{"data":[{"id":"kilo-auto/efficient"},{"id":"recursive/flint-v1.1:free"},{"id":"openai/gpt-5"},{"id":"nvidia/nemotron-3.5-lightning:free"}]}"#;
const ANSWER: &str = r#"{"choices":[{"index":0,"message":{"role":"assistant","content":"HELLO-FROM-KILO"},"finish_reason":"stop"}]}"#;

type Call = (String, String, Vec<(String, String)>);
type Reply = Box<dyn Fn(&str, &str) -> (u16, String, Vec<(String, String)>) + Send + Sync>;

/// The internet, faked: records every request and answers from a closure.
struct Net {
    calls: Mutex<Vec<Call>>,
    reply: Mutex<Reply>,
}
impl Upstream for Net {
    fn request(&self, m: &str, u: &str, h: &[(String, String)], b: &[u8]) -> Result<UpstreamResponse, String> {
        self.request_full(m, u, h, b).map(|r| r.0)
    }
    fn request_full(&self, m: &str, u: &str, h: &[(String, String)], _b: &[u8]) -> Result<(UpstreamResponse, Vec<(String, String)>), String> {
        self.calls.lock().unwrap().push((m.into(), u.into(), h.to_vec()));
        let (status, body, headers) = (self.reply.lock().unwrap())(m, u);
        Ok((UpstreamResponse { status, body: body.into_bytes() }, headers))
    }
}

/// The machine's own chat model: none is set up.
struct NoModel;
impl ChatBackend for NoModel {
    fn provider_name(&self) -> String {
        String::new()
    }
    fn complete(&self, _: &[Message]) -> Result<String, String> {
        Err("No chat model selected. Open Settings, Models.".into())
    }
    fn complete_tools(&self, _: &[Message], _: &[ToolSpec]) -> Result<ModelTurn, String> {
        Err("No chat model selected. Open Settings, Models.".into())
    }
}

#[derive(Default)]
struct Lines(Mutex<Vec<String>>);
impl AuditSink for Lines {
    fn record(&self, user: &str, event: &str, detail: &str) {
        self.0.lock().unwrap().push(format!("{user} {event} {detail}"));
    }
}

struct World {
    net: Arc<Net>,
    svc: Arc<Services>,
    kl: Keyless,
    asst: AgentAssistant,
    host: Arc<ServicesHost>,
    audit: Arc<Lines>,
}

fn world(tag: &str) -> World {
    let net = Arc::new(Net {
        calls: Mutex::new(Vec::new()),
        reply: Mutex::new(Box::new(|m, _u| match m {
            "GET" => (200, KILO_LIST.into(), vec![]),
            _ => (200, ANSWER.into(), vec![]),
        })),
    });
    let dir = crate::testdir::short("iyakki-klchat", tag);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let svc = Services::open(&dir.join("svc"), net.clone(), net.clone()).unwrap();
    let kl = Keyless::shared(svc.dir(), svc.quick_upstream());
    let policy_of: Arc<dyn Fn(&str) -> Option<iyakki_sec::policy::Policy> + Send + Sync> = Arc::new(|u: &str| (!u.is_empty()).then(|| iyakki_sec::policy::Role::Admin.template()));
    let host = Arc::new(ServicesHost { services: svc.clone(), chat: Arc::new(NoModel), policy_of });
    let audit = Arc::new(Lines::default());
    let asst = AgentAssistant::new(host.clone(), audit.clone());
    World { net, svc, kl, asst, host, audit }
}

impl World {
    fn open(&self, user: &str) -> String {
        self.open_as(user, "c")
    }
    fn open_as(&self, user: &str, conversation: &str) -> String {
        self.asst.open(user, "edit", &SessionSpec { conversation: conversation.into(), title: "t".into(), ..Default::default() }).unwrap().id
    }
    fn posts(&self) -> usize {
        self.net.calls.lock().unwrap().iter().filter(|c| c.0 == "POST").count()
    }
    fn gets(&self) -> usize {
        self.net.calls.lock().unwrap().iter().filter(|c| c.0 == "GET").count()
    }
    /// The events of a session until the turn ends (or, with `until_end` false, the ones waiting now).
    fn events(&self, user: &str, session: &str, until_end: bool) -> Vec<AssistEvent> {
        let mut all = Vec::new();
        if !until_end {
            return self.asst.poll(user, session);
        }
        iyakki_testkit::wait::wait_until(Duration::from_secs(20), || {
            let got = self.asst.poll(user, session);
            let ended = got.iter().any(AssistEvent::ends_turn);
            all.extend(got);
            ended
        });
        all
    }
    /// Pick a model, say yes on the card, and read the events that followed.
    fn pick_and_agree(&self, user: &str, session: &str, id: &str) {
        self.asst.choose(user, session, Some(id), None).unwrap();
        let ev = self.events(user, session, false);
        let call = ev.iter().find_map(|e| if let AssistEvent::Approval { call, .. } = e { Some(call.clone()) } else { None }).expect("a consent card");
        self.asst.decide(user, session, &call, true).unwrap();
        let _ = self.events(user, session, false);
    }
}

fn choice<'a>(v: &'a [iyakki_core_api::assistant::Choice], id: &str) -> &'a iyakki_core_api::assistant::Choice {
    v.iter().find(|c| c.id == id).unwrap_or_else(|| panic!("no choice {id}: {:?}", v.iter().map(|c| &c.id).collect::<Vec<_>>()))
}

fn failed(ev: &[AssistEvent]) -> Option<String> {
    ev.iter().find_map(|e| if let AssistEvent::Failed { error } = e { Some(error.clone()) } else { None })
}

#[test]
fn the_chooser_lists_the_group_try_without_a_key_flagged_needs_your_yes_first_and_contacts_nobody() {
    let w = world("group");
    let models = w.asst.models("alice");
    for (id, name) in [("keyless/kilo", "Kilo AI Gateway"), ("keyless/ovh", "OVHcloud AI Endpoints")] {
        let c = choice(&models, id);
        assert_eq!(c.provider, KEYLESS_GROUP, "the group the chooser draws");
        assert_eq!(c.name, name);
        assert_eq!(c.cost, COST_NEEDS_YES, "not agreed yet: the row says so");
        assert!(!c.sign_in, "it is chosen, not a sign-in row");
    }
    assert!(KEYLESS_PREFIX == "keyless/" && KEYLESS_GROUP == "Try without a key");
    assert_eq!(w.net.calls.lock().unwrap().len(), 0, "listing the chooser sends nothing, not even the models list");
    // nothing is set up on this machine: the default row says so (the first screen's note reads it)
    assert_eq!(choice(&models, "default").cost, COST_NO_MODEL);
}

#[test]
fn choosing_without_consent_shows_the_consent_card_and_stores_nothing_until_yes() {
    let w = world("card");
    let s = w.open("alice");
    w.asst.choose("alice", &s, Some("keyless/kilo"), None).unwrap();
    let ev = w.events("alice", &s, false);
    let Some(AssistEvent::Approval { call, tool, summary, .. }) = ev.iter().find(|e| matches!(e, AssistEvent::Approval { .. })).cloned() else { panic!("no consent card: {ev:?}") };
    assert_eq!(tool, "keyless_enable", "the chat tool's own approval path");
    assert!(summary.contains("leave this computer") && summary.contains("Kilo AI Gateway") && summary.contains("200 requests an hour"), "{summary}");
    assert!(!w.kl.is_on("alice", "kilo") && w.kl.chosen("alice").is_none(), "nothing stored before the yes");
    assert_eq!(w.net.calls.lock().unwrap().len(), 0, "nothing sent before the yes");
    // a no stores nothing either
    w.asst.decide("alice", &s, &call, false).unwrap();
    let ev = w.events("alice", &s, false);
    assert!(ev.iter().any(|e| matches!(e, AssistEvent::Decision { approved: false, .. })), "{ev:?}");
    assert!(!w.kl.is_on("alice", "kilo") && w.kl.chosen("alice").is_none());
    assert_eq!(w.net.calls.lock().unwrap().len(), 0);
    // the yes stores the consent and the choice, and loads the list
    w.pick_and_agree("alice", &s, "keyless/kilo");
    assert!(w.kl.is_on("alice", "kilo"));
    let (svc, model) = w.kl.chosen("alice").expect("the choice is stored after the yes");
    assert_eq!(svc, "kilo");
    assert!(model.ends_with(":free"), "{model}");
    assert_eq!(w.gets(), 1, "the models list was asked once, after the yes");
    let models = w.asst.models("alice");
    let on = choice(&models, "keyless/kilo").cost.clone();
    assert!(on.starts_with(COST_ON) && on.contains("of 200 requests left this hour"), "the row says the limit too: {on}");
    assert!(models.iter().any(|c| c.id == "keyless/kilo/recursive/flint-v1.1:free" && c.provider == KEYLESS_GROUP && c.cost == COST_ON), "{:?}", models.iter().map(|c| &c.id).collect::<Vec<_>>());
    assert!(!models.iter().any(|c| c.id.starts_with("keyless/") && c.id.contains("gpt-5")), "only the free models of Kilo");
    assert!(w.audit.0.lock().unwrap().iter().any(|l| l.contains("keyless") && l.contains("kilo")), "the yes is audited: {:?}", w.audit.0.lock().unwrap());
}

#[test]
fn choice_and_consent_are_per_person_and_the_machine_chat_setting_is_untouched() {
    let w = world("persons");
    let (sa, sb) = (w.open("alice"), w.open("bob"));
    w.pick_and_agree("alice", &sa, "keyless/kilo");
    // a pick after consent stores at once, no card
    w.asst.choose("alice", &sa, Some("keyless/kilo/nvidia/nemotron-3.5-lightning:free"), None).unwrap();
    assert!(!w.events("alice", &sa, false).iter().any(|e| matches!(e, AssistEvent::Approval { .. })), "no second card for a service already agreed");
    assert_eq!(w.kl.chosen("alice"), Some(("kilo".into(), "nvidia/nemotron-3.5-lightning:free".into())));
    // bob did not agree: his rows still say so, his pick still asks, his state is empty
    let bob = w.asst.models("bob");
    assert_eq!(choice(&bob, "keyless/kilo").cost, COST_NEEDS_YES);
    assert!(!bob.iter().any(|c| c.id.starts_with("keyless/kilo/")), "alice's loaded models are not shown to bob");
    w.asst.choose("bob", &sb, Some("keyless/kilo"), None).unwrap();
    assert!(w.events("bob", &sb, false).iter().any(|e| matches!(e, AssistEvent::Approval { tool, .. } if tool == "keyless_enable")));
    assert!(w.kl.chosen("bob").is_none() && !w.kl.is_on("bob", "kilo"));
    // the machine-wide chat model setting is not changed by anyone's pick
    assert!(w.svc.settings.lock().unwrap().get().chat.is_none());
    // another person's session is refused like an unknown one
    assert!(w.asst.choose("bob", &sa, Some("keyless/kilo"), None).is_err());
}

#[test]
fn the_chat_answers_through_the_keyless_backend_and_a_429_is_said_in_words() {
    let w = world("chat");
    let s = w.open("alice");
    w.pick_and_agree("alice", &s, "keyless/kilo");
    w.asst.send("alice", &s, "say hello").unwrap();
    let ev = w.events("alice", &s, true);
    assert!(ev.iter().any(|e| matches!(e, AssistEvent::Final { text } if text.contains("HELLO-FROM-KILO"))), "{ev:?}");
    let calls = w.net.calls.lock().unwrap().clone();
    let post = calls.iter().find(|c| c.0 == "POST").expect("one chat request");
    assert!(post.1.starts_with("https://ai-gateway.kilo.ai/api/v1") && post.1.ends_with("/chat/completions"), "{}", post.1);
    assert!(!post.2.iter().any(|(k, _)| k.eq_ignore_ascii_case("authorization")), "no key is sent");
    // the service says too many: the chat shows the sentence with when to retry
    *w.net.reply.lock().unwrap() = Box::new(|_, _| (429, "{}".into(), vec![("retry-after".into(), "90".into())]));
    w.asst.send("alice", &s, "again").unwrap();
    let said = failed(&w.events("alice", &s, true)).expect("a failed turn");
    assert!(said.contains("too many requests") && said.contains("try again in") && said.contains("90 seconds"), "{said}");
    assert!(said.contains("did not switch to another service"), "{said}");
}

#[test]
fn withdrawing_consent_makes_the_next_message_say_so_and_send_nothing() {
    let w = world("withdraw");
    let s = w.open("alice");
    w.pick_and_agree("alice", &s, "keyless/kilo");
    w.kl.disable("alice", "kilo").unwrap();
    let before = w.posts();
    let said = match w.asst.send("alice", &s, "hello?") {
        Err(e) => e,
        Ok(()) => failed(&w.events("alice", &s, true)).expect("a failed turn"),
    };
    assert!(said.contains("You have not agreed") && said.contains("Nothing was sent"), "{said}");
    assert_eq!(w.posts(), before, "nothing was sent after the withdrawal");
    let models = w.asst.models("alice");
    assert_eq!(choice(&models, "keyless/kilo").cost, COST_NEEDS_YES, "the row says so again");
}

#[test]
fn a_person_who_chose_a_free_model_keeps_it_as_default_only_while_the_machine_has_no_chat_model() {
    let w = world("default");
    let s = w.open("alice");
    w.pick_and_agree("alice", &s, "keyless/kilo");
    // a new session of alice with no model chosen answers through her stored free model (the machine has no chat model)
    let s2 = w.open_as("alice", "d");
    w.asst.send("alice", &s2, "hi").unwrap();
    assert!(w.events("alice", &s2, true).iter().any(|e| matches!(e, AssistEvent::Final { text } if text.contains("HELLO-FROM-KILO"))));
    // bob has nothing stored: the default is the machine's own (none: said in words), nothing goes to Kilo for him
    let before = w.posts();
    let sb = w.open_as("bob", "d");
    w.asst.send("bob", &sb, "hi").unwrap();
    assert!(failed(&w.events("bob", &sb, true)).is_some_and(|e| e.contains("No chat model")));
    assert_eq!(w.posts(), before);
    // alice's default row stays "Settings model": the stored choice never renames it
    assert!(w.host.models("alice").iter().any(|c| c.id == "default" && c.label == "Settings model"));
    let _ = w.host.limits("alice");
}

/// The words the screens pin in `the_keyless_words_of_the_screens_are_the_words_the_core_pins` (iyakki-apps): the same literals, so the two sides cannot drift.
#[test]
fn the_keyless_words_of_the_core_are_the_words_the_screens_pin() {
    use crate::embedassist::KEYLESS_ENABLE_TOOL;
    assert_eq!((KEYLESS_PREFIX, KEYLESS_GROUP, COST_NO_MODEL, KEYLESS_ENABLE_TOOL, COST_ON), ("keyless/", "Try without a key", "no model set up", "keyless_enable", "free, limited"));
}

// Lane mp2 (2026-12-03, Lenovo findings on the SDK Chat chooser): the external agents of the chooser. Claude Code is enabled and ready in
// Settings, Agents, so its models are a group of their own (it was never listed: the loop named Copilot only); an agent that is not installed
// lists no models (it listed 30 as "Sign in first"), one row says so. Written red first; see the lane's commit message for the runs.
#[test]
fn the_ready_claude_code_agent_lists_its_models_as_a_group_like_copilot() {
    let w = world("claude-group");
    let models = w.asst.models("alice");
    let claude: Vec<_> = models.iter().filter(|c| c.id.starts_with("ext/claude-code/")).collect();
    assert!(!claude.is_empty(), "the ready Claude Code agent has a group in the chooser: {:?}", models.iter().map(|c| c.id.clone()).collect::<Vec<_>>());
    assert!(claude.iter().all(|c| !c.sign_in && c.provider.contains("Claude")), "ready and named: {:?}", claude.iter().map(|c| (c.provider.clone(), c.sign_in)).collect::<Vec<_>>());
}

#[test]
fn an_agent_that_is_not_installed_lists_one_not_installed_row_and_no_models() {
    let w = world("copilot-missing");
    w.svc.ext_status.set(
        "copilot",
        iyakki_extagentx::Status { installed: false, version: String::new(), auth: iyakki_extagentx::Auth::Unknown, mode: iyakki_extagentx::Mode::Bridged, chip: "not installed".into(), fix: "Install GitHub Copilot CLI".into() },
    );
    let models = w.asst.models("alice");
    let copilot: Vec<_> = models.iter().filter(|c| c.id.starts_with("ext/copilot/")).collect();
    assert_eq!(copilot.len(), 1, "one row, not the models: {:?}", copilot.iter().map(|c| c.id.clone()).collect::<Vec<_>>());
    assert_eq!(copilot[0].name, "Not installed", "the row says why it is not offered");
    assert!(copilot[0].cost.contains("Settings, Agents"), "and where to fix it: {:?}", copilot[0].cost);
}

// KI-35800 (lane clisgone, Lenovo 2026-12-17): after an update and a restart the chooser said `Claude Code Not installed` (and Copilot too) although the
// program was installed and had been found at boot. A `not installed` answer found at a bad moment stayed in the status cache for good: the chooser
// listed it and never looked again, only the Settings page did. Listing the choices must look again (the cache throttles it) so the row mends itself.
#[test]
fn a_stale_not_installed_answer_is_looked_at_again_when_the_chooser_lists_the_agents() {
    use std::os::unix::fs::PermissionsExt;
    let w = world("stale-not-installed");
    iyakki_testkit::wait::wait_until(std::time::Duration::from_secs(30), || !w.svc.ext_status.busy());
    // the program IS there: a stand-in in the tools folder the agent lookups search first
    let bin = w.svc.agents_cfg().extra_bin.clone().expect("the tools folder is searched first");
    std::fs::create_dir_all(&bin).unwrap();
    let prog = bin.join("claude");
    std::fs::write(&prog, "#!/bin/sh\necho '2.1.334 (Claude Code)'\nexit 0\n").unwrap();
    std::fs::set_permissions(&prog, std::fs::Permissions::from_mode(0o755)).unwrap();
    // the answer a look at a bad moment left behind
    w.svc.ext_status.set("claude-code", iyakki_extagentx::Status { installed: false, version: String::new(), auth: iyakki_extagentx::Auth::Unknown, mode: iyakki_extagentx::Mode::Bridged, chip: "not installed".into(), fix: String::new() });
    // Copilot is known (an unknown status would start a look at every agent, which hides the fault); only Claude Code's answer is stale
    w.svc.ext_status.set("copilot", iyakki_extagentx::Status { installed: true, version: "1.0".into(), auth: iyakki_extagentx::Auth::SignedIn("alice".into()), mode: iyakki_extagentx::Mode::Bridged, chip: "signed in".into(), fix: String::new() });
    // the cache looks again at most every 5 seconds per agent, counted from the last look: the answer above was just stored, so say the look was long ago
    w.svc.ext_status.forget_last_look("claude-code");
    let first = w.asst.models("alice");
    assert!(first.iter().any(|c| c.id.starts_with("ext/claude-code/") && c.name == "Not installed"), "the stale answer is listed once: {:?}", first.iter().map(|c| c.id.clone()).collect::<Vec<_>>());
    // listing started a look on a thread of its own; the next list has its answer
    // (the chooser looked again and found the program that is there, or this waits out its budget and fails)
    iyakki_testkit::wait::wait_until(std::time::Duration::from_secs(30), || w.svc.ext_status.get("claude-code").is_some_and(|s| s.installed));
    assert!(!w.asst.models("alice").iter().any(|c| c.id.starts_with("ext/claude-code/") && c.name == "Not installed"));
}

// F-SDK-9957 (tests first): another account of an enabled agent is a choice of its own (`ext/<kind>@<label>/default`), so the Chat can be opened on it
// from Settings, Agents. Only the person's own accounts are listed, and a locked vault lists none.
#[test]
fn another_account_of_an_enabled_agent_is_a_choice_of_its_own_for_that_person_only() {
    use iyakki_extagentx::agentaccounts::Accounts;
    let w = world("account-choices");
    w.svc.on_login("alice", "pw", false);
    // signing in starts a look at every agent on a thread of its own; its answer ("not installed" on a machine without the CLI) would overwrite
    // the status set below when it lands late (seen in the gate under load), so let it finish first
    iyakki_testkit::wait::wait_until(std::time::Duration::from_secs(30), || !w.svc.ext_status.busy());
    // the agent is known to be installed: an unknown status starts a real probe in the background, which on a machine without the CLI says
    // "not installed" part-way through the test and lists one `Not installed` row instead of the account choices
    w.svc.ext_status.set("claude-code", iyakki_extagentx::Status { installed: true, version: "1.0".into(), auth: iyakki_extagentx::Auth::SignedIn("alice".into()), mode: iyakki_extagentx::Mode::Bridged, chip: "signed in".into(), fix: String::new() });
    Accounts::new(Arc::new(crate::extagent::vaultcred::SvcVault { svc: w.svc.clone(), user: "alice".into() })).add("claude-code", "work").unwrap();
    let ids = |u: &str| w.asst.models(u).into_iter().map(|c| c.id).collect::<Vec<_>>();
    let mine = ids("alice");
    assert_eq!(mine.iter().filter(|i| i.as_str() == "ext/claude-code@work/default").count(), 1, "{mine:?}");
    let pick = w.asst.models("alice").into_iter().find(|c| c.id == "ext/claude-code@work/default").unwrap();
    assert!(pick.provider.contains("Claude") && pick.provider.contains("work"), "the account is named: {pick:?}");
    assert!(!ids("bob").iter().any(|i| i.contains('@')), "another person sees none of alice's accounts");
    assert!(!ids("").iter().any(|i| i.contains('@')), "nobody signed in: none");
    let id = w.asst.open("alice", "chat", &SessionSpec { conversation: "c".into(), title: "t".into(), ..Default::default() }).unwrap().id;
    w.asst.choose("alice", &id, Some("ext/claude-code@work/default"), None).expect("the account can be chosen");
    assert!(w.asst.choose("alice", &id, Some("ext/claude-code@nobody/default"), None).is_err(), "an account that is not there is not a choice");
}

// Seen on the real Mac mini (AI IDE chooser): "Try without a key" listed each service twice. The core list holds one row per service.
#[test]
fn the_core_lists_each_keyless_service_exactly_once() {
    let w = world("once");
    let models = w.asst.models("alice");
    for id in ["keyless/kilo", "keyless/ovh"] {
        assert_eq!(models.iter().filter(|c| c.id == id).count(), 1, "{id} in {:?}", models.iter().map(|c| c.id.clone()).collect::<Vec<_>>());
    }
    let host = w.host.models("alice");
    for id in ["keyless/kilo", "keyless/ovh"] {
        assert_eq!(host.iter().filter(|c| c.id == id).count(), 1, "host list: {id}");
    }
}

// ---- Lane W8 (F-SDK-9914): the CLASSIC chat run answers through the keyless backend --------------------------------------------------------------
// The classic run (iyakki-chatrun CoreRunStarter) asks `ServicesFacetB4::chat_backend_for_run` which backend answers; these tests drive that call.

/// Say hello through the backend the classic run would use; the model id is the person's explicit pick (`None`: the stored free choice).
fn classic_say(w: &World, user: &str, model: Option<&str>) -> Result<String, String> {
    let base: Arc<dyn ChatBackend> = Arc::new(NoModel);
    w.svc.b4().chat_backend_for_run(user, model, base).complete(&[Message::user("say hello")])
}

/// Every audit line of the keyless core from now on (person, line).
fn capture_audit(w: &World) -> Arc<Mutex<Vec<String>>> {
    let lines = Arc::new(Mutex::new(Vec::new()));
    let l2 = lines.clone();
    w.kl.set_audit(Arc::new(move |p, l| l2.lock().unwrap().push(format!("{p} {l}"))));
    lines
}

const FREE_ID: &str = "keyless/kilo/nvidia/nemotron-3.5-lightning:free";

#[test]
fn a_classic_run_with_a_keyless_model_and_consent_is_answered_through_the_keyless_backend() {
    let w = world("classic");
    let s = w.open("alice");
    w.pick_and_agree("alice", &s, "keyless/kilo");
    let lines = capture_audit(&w);
    assert_eq!(classic_say(&w, "alice", Some(FREE_ID)).unwrap(), "HELLO-FROM-KILO");
    let calls = w.net.calls.lock().unwrap().clone();
    let posts: Vec<_> = calls.iter().filter(|c| c.0 == "POST").collect();
    assert_eq!(posts.len(), 1, "one request");
    assert!(posts[0].1.starts_with("https://ai-gateway.kilo.ai/api/v1") && posts[0].1.ends_with("/chat/completions"), "{}", posts[0].1);
    assert!(!posts[0].2.iter().any(|(k, _)| k.eq_ignore_ascii_case("authorization")), "no key is sent");
    let l = lines.lock().unwrap().clone();
    assert!(l.iter().any(|x| x == "alice keyless.use kilo nvidia/nemotron-3.5-lightning:free"), "{l:?}");
    assert!(!l.iter().any(|x| x.contains("say hello") || x.contains("HELLO")), "the audit holds no content: {l:?}");
    // the stored choice answers too when no id is named, and the machine setting is untouched
    w.kl.choose("alice", "kilo", "nvidia/nemotron-3.5-lightning:free").unwrap();
    assert_eq!(classic_say(&w, "alice", None).unwrap(), "HELLO-FROM-KILO");
    assert!(w.svc.settings.lock().unwrap().get().chat.is_none());
    // another person without a choice still gets the machine model
    assert!(classic_say(&w, "bob", None).unwrap_err().contains("No chat model selected"));
}

#[test]
fn a_classic_run_without_the_yes_gets_the_guards_sentence_and_nothing_is_sent() {
    let w = world("classic-no");
    let said = classic_say(&w, "bob", Some(FREE_ID)).unwrap_err();
    assert!(said.contains("You have not agreed") && said.contains("Nothing was sent"), "{said}");
    assert_eq!(w.posts() + w.gets(), 0, "nothing was sent, not even the list");
}

#[test]
fn a_classic_run_after_a_withdrawal_sends_nothing() {
    let w = world("classic-withdraw");
    let s = w.open("alice");
    w.pick_and_agree("alice", &s, "keyless/kilo");
    assert!(classic_say(&w, "alice", Some(FREE_ID)).is_ok());
    w.kl.disable("alice", "kilo").unwrap();
    let before = w.posts();
    let said = classic_say(&w, "alice", Some(FREE_ID)).unwrap_err();
    assert!(said.contains("You have not agreed") && said.contains("Nothing was sent"), "{said}");
    assert_eq!(w.posts(), before);
    // the stored choice is gone with the consent: the machine model answers again (and nothing goes to the service)
    assert!(classic_say(&w, "alice", None).unwrap_err().contains("No chat model selected"));
    assert_eq!(w.posts(), before);
}

#[test]
fn a_429_reaches_the_classic_run_as_the_guards_sentence() {
    let w = world("classic-429");
    let s = w.open("alice");
    w.pick_and_agree("alice", &s, "keyless/kilo");
    *w.net.reply.lock().unwrap() = Box::new(|_, _| (429, "{}".into(), vec![("retry-after".into(), "90".into())]));
    let said = classic_say(&w, "alice", Some(FREE_ID)).unwrap_err();
    assert!(said.contains("too many requests") && said.contains("try again in") && said.contains("90 seconds"), "{said}");
    assert!(said.contains("did not switch to another service"), "{said}");
}

// KI-37300 (lane modelpick, HP 2026-12-17): the chooser listed no Lemonade model although `model.chat` was lemonade/qwen3-coder-30b. The core listed only the
// models a provider had announced on its last fetch (`models`); a provider whose list was never saved (or lost the model) gave no row, so the chat model
// itself, and the provider's default model, could not be picked again after an agent. Written red first.
fn lemonade_without_a_list(w: &World) {
    use iyakki_shared::providers::{Kind, ProviderCfg};
    use iyakki_shared::settings::ModelChoice;
    let mut st = w.svc.settings.lock().unwrap();
    st.upsert_provider(ProviderCfg { base_url: Some("http://127.0.0.1:13305/api/v1".into()), ..ProviderCfg::new("lemonade", Kind::Lemonade) }).unwrap();
    st.set_chat(Some(ModelChoice { provider: "lemonade".into(), model: "qwen3-coder-30b".into() })).unwrap();
}

#[test]
fn the_chat_model_of_settings_is_a_row_of_the_chooser_even_when_its_provider_has_no_saved_list() {
    let w = world("modelpick-chat");
    lemonade_without_a_list(&w);
    let models = w.asst.models("alice");
    let row = choice(&models, "lemonade/qwen3-coder-30b");
    assert_eq!((row.provider.as_str(), row.name.as_str()), ("lemonade", "qwen3-coder-30b"));
}

#[test]
fn a_provider_default_model_and_a_saved_list_are_rows_once_each() {
    let w = world("modelpick-default");
    {
        use iyakki_shared::providers::{Kind, ProviderCfg};
        let mut st = w.svc.settings.lock().unwrap();
        st.upsert_provider(ProviderCfg { models: vec!["qwen3-8b".into()], default_model: Some("qwen3-8b".into()), ..ProviderCfg::new("lemonade", Kind::Lemonade) }).unwrap();
        st.upsert_provider(ProviderCfg { base_url: Some("http://127.0.0.1:9/v1".into()), default_model: Some("big".into()), ..ProviderCfg::new("mine", Kind::Compat) }).unwrap();
    }
    let ids: Vec<String> = w.asst.models("alice").into_iter().map(|c| c.id).collect();
    assert_eq!(ids.iter().filter(|i| *i == "lemonade/qwen3-8b").count(), 1, "{ids:?}");
    assert!(ids.contains(&"mine/big".to_string()), "{ids:?}");
}

#[test]
fn a_chat_can_be_started_on_the_listed_chat_model_after_an_agent_and_back_to_the_settings_model() {
    let w = world("modelpick-back");
    lemonade_without_a_list(&w);
    let s = w.open("alice");
    w.asst.choose("alice", &s, Some("lemonade/qwen3-coder-30b"), None).expect("the chat model is one of the choices");
    w.asst.choose("alice", &s, Some("default"), None).expect("and back to the settings model");
}

// KI-45503: the AI IDE chat with a lemonade-local model chosen answered from the stored keyless choice (kilo) because the run named no free model.
#[test]
fn a_chosen_machine_model_is_not_replaced_by_a_stored_free_choice() {
    use iyakki_shared::providers::{Kind, ProviderCfg};
    use iyakki_shared::settings::ModelChoice;
    let w = world("classic-machine-model");
    let s = w.open("alice");
    w.pick_and_agree("alice", &s, "keyless/kilo");
    w.kl.choose("alice", "kilo", "nvidia/nemotron-3.5-lightning:free").unwrap();
    // without a chat model the stored choice answers (the machine has none)
    assert_eq!(classic_say(&w, "alice", None).unwrap(), "HELLO-FROM-KILO");
    // the person picks a lemonade-local model in the chooser: that model answers, nothing goes to the keyless service
    w.svc.settings.lock().unwrap().update(|st| {
        st.providers.push(ProviderCfg::new("lemonade-local", Kind::Lemonade));
        st.chat = Some(ModelChoice { provider: "lemonade-local".into(), model: "Qwen3-VL-4B".into() });
    }).unwrap();
    let before = w.posts();
    let said = classic_say(&w, "alice", None).unwrap_err();
    assert!(said.contains("No chat model selected"), "the machine backend answered, not kilo: {said}");
    assert_eq!(w.posts(), before, "nothing was sent to the keyless service");
    // an explicit free pick still goes to the service
    assert_eq!(classic_say(&w, "alice", Some(FREE_ID)).unwrap(), "HELLO-FROM-KILO");
}
