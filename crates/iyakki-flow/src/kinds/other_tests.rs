//! Unit tests of the browser automation step, the agent step and the script step: the step spelling, the level rule for
//! page-changing steps, and the checks of the agent and script settings. Pure: nothing is run.

use super::*;
use crate::kinds::Registry;
use crate::model::{Flow, Node};
use serde_json::json;

fn msgs(kind: &str, cfg: Value) -> Vec<String> {
    let reg = Registry::builtin();
    let k = reg.get(kind).unwrap();
    k.validate(&Node::new("n", kind, cfg), &Flow::new("f", "F")).into_iter().map(|i| i.msg).collect()
}

#[test]
fn a_read_only_browser_step_needs_a_site_and_steps() {
    assert_eq!(msgs("browser", json!({"steps": [{"goto": "https://a.test"}]})), vec!["name the sites this step may open (`allow_domains`)"]);
    assert_eq!(msgs("browser", json!({"allow_domains": ["a.test"], "steps": []})), vec!["give at least one step"]);
}

#[test]
fn a_page_changing_step_needs_the_interactive_level() {
    let cfg = json!({"allow_domains": ["a.test"], "steps": [{"click": "#go"}]});
    assert_eq!(msgs("browser", cfg.clone()), vec!["step 1 interacts with the page: set level to `interactive` (you approve each site)"]);
    let mut interactive = cfg;
    interactive["level"] = json!("interactive");
    assert!(msgs("browser", interactive).is_empty());
}

#[test]
fn an_agent_step_needs_a_prompt_and_reports_every_problem_it_has() {
    let m = msgs("agent", json!({"prompt": "  ", "tools": ["search"]}));
    assert_eq!(m, vec!["write a prompt".to_string(), "tools in an agent step are planned: leave the tool list empty for now".to_string()]);
}

#[test]
fn a_script_step_needs_its_source_or_package_for_its_language() {
    assert_eq!(msgs("script", json!({})), vec!["write the script"]);
    assert_eq!(msgs("script", json!({"lang": "wasm"})), vec!["name the WASM tool package"]);
    assert_eq!(msgs("script", json!({"lang": "python", "source": "x"})), vec!["`python` is not a script language (js, wasm)"]);
    assert!(msgs("script", json!({"source": "return 1"})).is_empty());
    assert!(msgs("script", json!({"lang": "wasm", "package": "tool-a"})).is_empty());
}
