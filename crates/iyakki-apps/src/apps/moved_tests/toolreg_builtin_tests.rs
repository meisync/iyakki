// F-ASSIST-58: the built-in apps declare their assistant tools once; the bridge reads them. Written before the declarations existed.
use iyakki_agent::agent::{Risk, ToolDef};
use iyakki_agent::chat::ToolSpec;
use iyakki_agent::extagent::bridge::list_entry;
use serde_json::json;

fn def(n: &str) -> ToolDef {
    ToolDef { spec: ToolSpec { name: n.into(), description: "d".into(), schema: json!({"type": "object", "properties": {}}) }, risk: Risk::Ask, untrusted: false }
}

/// KI-30300 (Lenovo 2026-12-16): Claude Code's own ToolSearch ranks the deferred tools (IYAKKI cannot change its ranking), and for "save to tales" it returned the
/// Tales helper tools and the model wrote a file instead. IYAKKI's lever is what it lists: the story-saving tool and the app opener are always in the prompt, and every
/// tool that answers a plain wish carries `anthropic/searchHint` words the person would use. Other tools stay lazy. Now driven by the apps' declarations, not by a
/// list in the bridge.
#[test]
fn the_story_save_and_app_open_tools_are_always_loaded_and_carry_search_hints() {
    assert!(iyakki_chatrun::apps::toolreg_builtin::register().is_empty(), "the registry accepts every built-in declaration");
    for n in ["tales_story_add", "app_open"] {
        let e = list_entry(&def(n));
        assert_eq!(e["_meta"]["anthropic/alwaysLoad"], true, "{n}: {e}");
    }
    let hint = |n: &str| list_entry(&def(n))["_meta"]["anthropic/searchHint"].as_str().unwrap_or("").to_lowercase();
    for w in ["save", "story", "tales", "library"] {
        assert!(hint("tales_story_add").contains(w), "{w}: {}", hint("tales_story_add"));
    }
    for w in ["open", "launch", "start", "app"] {
        assert!(hint("app_open").contains(w), "{w}: {}", hint("app_open"));
    }
    // the app's own tool is listed under the app's name and carries its words too
    assert!(hint("tales__tales_save").contains("save") && hint("tales__tales_save").contains("tales"), "{}", hint("tales__tales_save"));
    assert!(list_entry(&def("tales__tales_save"))["_meta"].get("anthropic/alwaysLoad").is_none(), "only the two wish tools are always loaded");
    for n in ["tales__tales_hints", "tales__tales_models", "board_list"] {
        let e = list_entry(&def(n));
        assert!(e.get("_meta").map_or(true, |m| m.get("anthropic/alwaysLoad").is_none()), "{n} stays lazy: {e}");
    }
    assert_eq!(list_entry(&def("board_list")).get("_meta"), None, "an undeclared tool carries nothing");
    // the purpose comes first in the description, then the tool's own
    let d = list_entry(&def("tales_story_add"))["description"].as_str().unwrap().to_string();
    assert!(d.starts_with("Use when the person asks to save"), "{d}");
}

#[test]
fn the_built_in_declarations_match_the_real_chat_tools_and_stay_inside_the_budget() {
    use iyakki_toolreg::{Registry, Source};
    let mut r = Registry::new();
    for d in iyakki_chatrun::apps::toolreg_builtin::declarations() {
        r.register(d, Source::Builtin).unwrap();
    }
    // every core tool a declaration names is a tool the chat really has under that name
    let core: Vec<&str> = iyakki_chatrun::apps::chat_tales_add::TOOLS.iter().chain(iyakki_chatrun::apps::chat_app_open::TOOLS.iter()).chain(iyakki_chatrun::apps::chat_open_site::TOOLS.iter()).copied().collect();
    let declared_core: Vec<String> = r.tools(&|_| true).into_iter().filter(|(_, t)| t.core).map(|(n, _)| n).collect();
    let mut want: Vec<String> = core.iter().map(|s| s.to_string()).collect();
    want.sort();
    let mut got = declared_core.clone();
    got.sort();
    assert_eq!(got, want, "the core tools declared are exactly the core tools that exist");
    assert!(r.always_total() <= iyakki_toolreg::MAX_ALWAYS_TOTAL - iyakki_toolreg::MAX_ALWAYS_FROM_PACKAGES, "the built-in apps leave the package budget alone");
    // the Tales skill is offered for the person's words about stories
    assert!(iyakki_chatrun::apps::toolreg_builtin::register().is_empty());
    let s = iyakki_agent::skills::app_skills("save my story to Tales", &[], &|_| true, 2);
    assert_eq!(s.iter().map(|k| k.name.as_str()).collect::<Vec<_>>(), vec!["tales-stories"]);
    assert!(s[0].body.contains("tales_story_add"));
}
