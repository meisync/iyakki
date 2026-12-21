//! KI-37500 (lane bridgetools2, 2026-12-17): the REAL path of an app's chat tool to an external agent, end to end, with the real tool definitions of the apps
//! (Tales, Chat, Board, PDF: `tool_specs()` of their crates, never hand-written names):
//! the program's published list (`ProgramTool`) -> the core's broker (`ToolBroker::publish` / `listed`) -> `BrokerHost` -> `AppTools::offered` (through
//! `wrap_for`, with the person's policy) -> `Gate::new` (`bridge::offered`) -> the bridge's `tools/list`.
//! When a name is missing the failure message says which stage dropped it.
#![cfg(unix)]

use std::collections::BTreeSet;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::Duration;

use iyakki_agent::extagent::bridge::{handle, Correlator, Decisions, Gate};
use iyakki_core_api::apptools::{AppTools as _, OfferedTools, ProgramTool, ToolBroker};
use iyakki_shared::agent::{Risk, ToolDef, Tools};
use iyakki_shared::livemode::{LiveMode, Mode};
use iyakki_ui_sdk::assistant::ToolSpec;
use serde_json::{json, Value};

/// The account's own tools (bare names), a few of the real ones: they must not hide an app's tool of the same words.
struct Base;
impl Tools for Base {
    fn defs(&self) -> Vec<ToolDef> {
        ["time_now", "pdf_info", "tales_story_add", "app_open"].iter().map(|n| ToolDef { spec: iyakki_shared::chat::ToolSpec { name: (*n).into(), description: "x".into(), schema: json!({"type": "object"}) }, risk: if *n == "time_now" { Risk::Safe } else { Risk::Ask }, untrusted: false }).collect()
    }
    fn call(&self, name: &str, _a: &Value) -> Result<String, String> {
        Err(format!("unknown tool {name}"))
    }
    fn describe(&self, name: &str, _a: &Value) -> String {
        name.into()
    }
}

fn program_list() -> Vec<ProgramTool> {
    let apps: [(&str, Vec<ToolSpec>); 4] = [("tales", iyakki_app_tales::tool_specs()), ("chat", iyakki_app_chat::tool_specs()), ("board", iyakki_app_board::tool_specs()), ("pdf", iyakki_app_pdf::tool_specs())];
    apps.into_iter().flat_map(|(app, specs)| specs.into_iter().map(move |t| ProgramTool { app: app.to_string(), name: t.name, description: t.description, schema: t.schema, ask: t.ask })).collect()
}

fn names_of(defs: &[ToolDef]) -> BTreeSet<String> {
    defs.iter().map(|d| d.spec.name.clone()).collect()
}

/// Tools an external agent never gets from an app, on purpose (the person's own switches), named here so the test says so: the Chat app's approval switch is NOT among them.
fn withheld_on_purpose(bare: &str) -> bool {
    bare.contains("vault") || bare.starts_with("store_install") || bare.starts_with("store_remove")
}

#[test]
fn every_tool_of_tales_chat_board_and_pdf_the_person_may_use_reaches_the_bridge_list_in_every_approval_mode() {
    let published = program_list();
    for must in ["tales_pdf", "chat_approvals_set", "board_view_status", "board_undo"] {
        assert!(published.iter().any(|t| t.name == must), "the real app definitions have no {must}: {:?}", published.iter().map(|t| &t.name).collect::<Vec<_>>());
    }
    // the core's broker, as the UI program publishes into it
    let broker = Arc::new(ToolBroker::new());
    let taken = broker.publish("ann", &published).unwrap();
    let selection = iyakki_core_api::apptools::select(&published);
    assert_eq!(taken, published.len(), "stage 1, the broker (select): left out {:?}", selection.dropped);
    let listed: BTreeSet<String> = broker.listed("ann").into_iter().map(|t| t.name).collect();
    let expected: BTreeSet<String> = published.iter().filter(|t| !withheld_on_purpose(&t.name)).map(|t| iyakki_core_api::apptools::prefixed(&t.app, &t.name)).collect();
    // the person's policy (administrator) and the broker's names through the chain the run has
    let policy = iyakki_sec::policy::Role::Admin.template();
    let chain = iyakki_chatrun::apps::app_tools::wrap_for(Arc::new(Base), Arc::new(iyakki_chatrun::apps::app_tools::BrokerHost(broker.clone() as Arc<dyn OfferedTools>)), "ann", Arc::new(|_, _| {}), None, &policy);
    let chain_defs = chain.defs();
    let chain_names = names_of(&chain_defs);
    let lost_in_chain: Vec<&String> = expected.iter().filter(|n| !chain_names.contains(*n)).collect();
    assert!(lost_in_chain.is_empty(), "stage 2, AppTools::offered (own-name, policy_allows, valid_name, schema filters) dropped {lost_in_chain:?}; the broker listed {} names", listed.len());
    for mode in [Mode::Ask, Mode::Auto, Mode::Autopilot, Mode::HandsOff, Mode::AcceptEdits, Mode::Plan] {
        let (etx, _rx) = channel();
        let (_dtx, drx) = channel();
        let mut gate = Gate::new(chain.clone(), mode == Mode::Auto, etx, Decisions::new(drx), Arc::new(Correlator::default()), Arc::new(AtomicBool::new(false)), Duration::from_secs(5), "Claude Code", Arc::new(|_, _| {}), std::path::Path::new("."), 12_000);
        gate.live = Some(LiveMode::new(mode));
        gate.allow_auto = true;
        let list = handle(&gate, &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})).unwrap();
        let in_list: BTreeSet<String> = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
        let lost_in_bridge: Vec<&String> = expected.iter().filter(|n| !in_list.contains(*n)).collect();
        assert!(lost_in_bridge.is_empty(), "stage 3, the bridge's tools/list in {mode:?} (bridge::offered) dropped {lost_in_bridge:?}");
        for n in ["tales__tales_pdf", "chat__chat_approvals_set", "board__board_view_status", "board__board_undo"] {
            assert!(in_list.contains(n), "{n} is not in the list in {mode:?}");
        }
    }
}
