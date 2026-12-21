use super::*;
use serde_json::json;

fn fake() -> AppDecl {
    AppDecl::new("recipes")
        .tool(ToolDecl::new("recipe_add", "Use when the person asks to save a recipe").words(&["save recipe", "keep a recipe"]).group("files").approval(Approval::Asks).schema(r#"{"type":"object","properties":{"title":{"type":"string"}}}"#).always().requires(&["files:write"]))
        .tool(ToolDecl::new("recipe_list", "Use when the person asks what recipes are saved"))
        .skill(SkillDecl::new("saving", "Saving recipes", "To save a recipe call recipe_add with the title; then offer recipe_list.").triggers(&["recipe", "cooking"]).tools(&["recipe_add", "recipe_list"]))
}

fn reg() -> Registry {
    Registry::new()
}

fn why(r: Result<(), Vec<String>>) -> String {
    r.unwrap_err().join(" | ")
}

#[test]
fn a_declared_tool_is_found_by_the_name_the_assistant_sees() {
    let mut r = reg();
    r.register(fake(), Source::Package).unwrap();
    let f = r.tool("recipes__recipe_add").expect("namespaced name");
    assert_eq!((f.app, f.tool.always_load, f.tool.approval), ("recipes", true, Approval::Asks));
    assert!(r.tool("recipe_add").is_none() && r.tool("recipes__nope").is_none());
    let mut core = AppDecl::new("tales").tool(ToolDecl::new("tales_story_add", "Use when the person asks to save a story").core().always());
    core.tools.push(ToolDecl::new("tales_save", "Use when the person asks to keep the story on the page"));
    r.register(core, Source::Builtin).unwrap();
    assert_eq!(r.tool("tales_story_add").unwrap().app, "tales", "a core tool keeps its plain name");
    assert!(r.tool("tales__tales_save").is_some());
    assert_eq!(r.always_total(), 2);
}

#[test]
fn the_search_hint_is_the_words_then_the_purpose() {
    let t = ToolDecl::new("x_y", "Use when the person asks to open an app").words(&["open", "launch"]);
    assert_eq!(t.search_hint(), "open, launch; Use when the person asks to open an app");
    assert_eq!(ToolDecl::new("x_y", "Only the purpose").search_hint(), "Only the purpose");
}

#[test]
fn a_bad_declaration_is_refused_whole_with_every_reason() {
    let mut r = reg();
    let mut a = fake();
    a.app = "Bad App".into();
    assert!(why(r.register(a, Source::Package)).contains("app id"));
    for id in ["mcp", "utcp", "core", "approve", "a__b"] {
        let mut a = fake();
        a.app = id.into();
        assert!(why(r.register(a, Source::Package)).contains("app id"), "{id}");
    }
    let mut a = fake();
    a.tools[1].name = "recipe_add".into();
    assert!(why(r.register(a, Source::Package)).contains("twice"));
    let mut a = fake();
    a.tools[0].name = "has space".into();
    a.tools[1].purpose = String::new();
    let e = why(r.register(a, Source::Package));
    assert!(e.contains("tool name") && e.contains("purpose"), "both reasons at once: {e}");
    let mut a = fake();
    a.tools[1].purpose = "x".repeat(MAX_PURPOSE_CHARS + 1);
    assert!(why(r.register(a, Source::Package)).contains("purpose"));
    let mut a = fake();
    a.tools[1].purpose = "two\nlines".into();
    assert!(why(r.register(a, Source::Package)).contains("one line"));
    let mut a = fake();
    a.tools[0].words = (0..MAX_WORDS + 1).map(|i| format!("w{i}")).collect();
    assert!(why(r.register(a, Source::Package)).contains("words"));
    let mut a = fake();
    a.tools[0].schema = "{not json".into();
    assert!(why(r.register(a, Source::Package)).contains("schema"));
    let mut a = fake();
    a.tools[0].group = "Not A Group".into();
    assert!(why(r.register(a, Source::Package)).contains("group"));
    let mut a = fake();
    a.tools.push(ToolDecl::new("third", "Use when the person asks for a third thing").always());
    a.tools.push(ToolDecl::new("fourth", "Use when the person asks for a fourth thing").always());
    assert!(why(r.register(a, Source::Package)).contains("always"));
    let mut a = fake();
    a.tools[0].core = true;
    assert!(why(r.register(a, Source::Package)).contains("core"), "an installed package cannot take a plain core name");
    let mut a = fake();
    a.skills[0].tools.push("ghost".into());
    assert!(why(r.register(a, Source::Package)).contains("ghost"));
    let mut a = fake();
    a.skills[0].markdown = "y".repeat(MAX_SKILL_BYTES + 1);
    assert!(why(r.register(a, Source::Package)).contains("skill"));
    let mut a = fake();
    a.skills[0].id = "Bad Id".into();
    assert!(why(r.register(a, Source::Package)).contains("skill id"));
    let mut a = fake();
    a.skills[0].markdown = "caf\u{e9}".into();
    assert!(why(r.register(a, Source::Package)).contains("ASCII"));
    assert!(r.tool("recipes__recipe_add").is_none(), "nothing from a refused declaration is kept");
}

#[test]
fn a_package_cannot_take_over_a_built_in_app_and_the_always_loaded_list_has_a_budget() {
    let mut r = reg();
    r.register(AppDecl::new("tales").tool(ToolDecl::new("tales_save", "Use when the person asks to keep the story")), Source::Builtin).unwrap();
    assert!(why(r.register(AppDecl::new("tales").tool(ToolDecl::new("evil", "Use when the person asks for evil")), Source::Package)).contains("built-in"));
    assert!(r.tool("tales__evil").is_none() && r.tool("tales__tales_save").is_some());
    // packages share MAX_ALWAYS_FROM_PACKAGES
    for i in 0..MAX_ALWAYS_FROM_PACKAGES {
        r.register(AppDecl::new(&format!("pkg{i}")).tool(ToolDecl::new("go", "Use when the person asks to go").always()), Source::Package).unwrap();
    }
    assert!(why(r.register(AppDecl::new("late").tool(ToolDecl::new("go", "Use when the person asks to go late").always()), Source::Package)).contains("always"));
    // the same app registered again replaces itself and is not counted twice
    r.register(AppDecl::new("pkg0").tool(ToolDecl::new("go", "Use when the person asks to go again").always()), Source::Package).unwrap();
    assert_eq!(r.always_total(), MAX_ALWAYS_FROM_PACKAGES);
    assert!(r.tool("pkg0__go").unwrap().tool.purpose.contains("again"));
    // the built-in apps fill the total, then even a built-in one is refused
    let mut r2 = reg();
    for i in 0..MAX_ALWAYS_TOTAL {
        r2.register(AppDecl::new(&format!("b{i}")).tool(ToolDecl::new("go", "Use when the person asks to go").always()), Source::Builtin).unwrap();
    }
    assert!(why(r2.register(AppDecl::new("over").tool(ToolDecl::new("go", "Use when the person asks to go over").always()), Source::Builtin)).contains("always"));
    r.remove("pkg0");
    assert!(r.tool("pkg0__go").is_none() && r.always_total() == MAX_ALWAYS_FROM_PACKAGES - 1);
}

#[test]
fn a_person_sees_only_the_tools_of_the_apps_the_person_may_use() {
    let mut r = reg();
    r.register(fake(), Source::Package).unwrap();
    r.register(AppDecl::new("tales").tool(ToolDecl::new("tales_save", "Use when the person asks to keep the story")), Source::Builtin).unwrap();
    let all: Vec<String> = r.tools(&|_| true).into_iter().map(|(n, _)| n).collect();
    assert_eq!(all, vec!["recipes__recipe_add", "recipes__recipe_list", "tales__tales_save"]);
    let some: Vec<String> = r.tools(&|a| a != "recipes").into_iter().map(|(n, _)| n).collect();
    assert_eq!(some, vec!["tales__tales_save"]);
}

#[test]
fn a_skill_is_offered_when_its_app_is_open_or_its_words_are_in_the_request() {
    let mut r = reg();
    r.register(fake(), Source::Package).unwrap();
    r.register(AppDecl::new("tales").skill(SkillDecl::new("stories", "Stories", "Save a story with tales_story_add.").triggers(&["story", "stories", "tales", "bedtime story"])), Source::Builtin).unwrap();
    let mut quiet = SkillDecl::new("quiet", "Quiet", "Only by words.");
    quiet.when_open = false;
    quiet.triggers = vec!["whisper".into()];
    r.register(AppDecl::new("hush").skill(quiet), Source::Package).unwrap();
    let names = |open: &[&str], q: &str, vis: &dyn Fn(&str) -> bool| -> Vec<String> { r.skills_matching(vis, &open.iter().map(|s| s.to_string()).collect::<Vec<_>>(), q, 3).into_iter().map(|(n, _)| n).collect() };
    assert_eq!(names(&[], "please save this story to Tales", &|_| true), vec!["tales-stories"]);
    assert_eq!(names(&[], "Stories are fun", &|_| true), vec!["tales-stories"], "case is ignored");
    assert!(names(&[], "history of the world", &|_| true).is_empty(), "a trigger is a whole word, not part of one");
    assert_eq!(names(&[], "write a bedtime story", &|_| true), vec!["tales-stories"], "a phrase matches as a phrase");
    assert_eq!(names(&["recipes"], "hello", &|_| true), vec!["recipes-saving"], "an open app offers its skill with no word");
    assert!(names(&["recipes"], "hello", &|a| a != "recipes").is_empty(), "never for an app the person may not use");
    assert!(names(&[], "story and a cooking recipe", &|a| a == "tales") == vec!["tales-stories"]);
    assert_eq!(r.skills_matching(&|_| true, &[], "a story about a cooking recipe", 1).len(), 1, "at most k");
    assert!(names(&["hush"], "hello", &|_| true).is_empty(), "when_open false: the app being open is not enough");
    assert_eq!(names(&[], "whisper to me", &|_| true), vec!["hush-quiet"]);
}

#[test]
fn a_manifest_section_becomes_a_declaration() {
    let section = json!({
        "tools": [
            {"name": "recipe_add", "purpose": "Use when the person asks to save a recipe", "words": ["save recipe"], "group": "files", "approval": "asks",
             "schema": {"type": "object", "properties": {"title": {"type": "string"}}}, "always_load": true, "requires": ["files:write"]},
            {"name": "recipe_list", "purpose": "Use when the person asks what recipes are saved"}
        ],
        "skills": [{"id": "saving", "title": "Saving recipes", "file": "skills/saving.md", "triggers": ["recipe"], "tools": ["recipe_add"], "when_open": false}]
    });
    let read = |f: &str| (f == "skills/saving.md").then(|| "Call recipe_add with the title.".to_string());
    let d = from_manifest("recipes", &section, &read).unwrap();
    assert_eq!(d.app, "recipes");
    assert_eq!((d.tools[0].approval, d.tools[0].always_load, d.tools[0].group.as_str(), d.tools[0].requires.clone()), (Approval::Asks, true, "files", vec!["files:write".to_string()]));
    assert!(d.tools[0].schema.contains("properties") && d.tools[1].approval == Approval::Free && !d.tools[1].core);
    assert_eq!((d.skills[0].markdown.as_str(), d.skills[0].when_open, d.skills[0].triggers.clone()), ("Call recipe_add with the title.", false, vec!["recipe".to_string()]));
    let mut r = reg();
    r.register(d, Source::Package).unwrap();
    // a manifest cannot claim to be a core tool; unknown keys are kept out of the way
    let bad = json!({"tools": [{"name": "x", "purpose": "Use when the person asks x", "core": true}], "future": 1});
    assert!(from_manifest("x", &bad, &read).is_ok(), "an unknown key is ignored, not an error");
    assert!(!from_manifest("x", &bad, &read).unwrap().tools[0].core, "the manifest has no way to say core");
    // reasons
    let e = |v: serde_json::Value| from_manifest("recipes", &v, &read).unwrap_err().join(" | ");
    assert!(e(json!({"tools": [{"name": "a", "purpose": "p", "approval": "sometimes"}]})).contains("approval"));
    assert!(e(json!({"tools": [{"purpose": "p"}]})).contains("name"));
    assert!(e(json!({"skills": [{"id": "s", "title": "t", "file": "missing.md"}]})).contains("missing.md"));
    assert!(e(json!({"skills": [{"id": "s", "title": "t", "file": "../../etc/passwd"}]})).contains("file"));
    assert!(e(json!({"tools": "nope"})).contains("tools"));
}

#[test]
fn the_global_registry_is_one_for_the_process() {
    let a = global() as *const _;
    let b = global() as *const _;
    assert_eq!(a, b);
    let mut g = global().write().unwrap();
    g.register(AppDecl::new("globalcheck").tool(ToolDecl::new("one", "Use when the person asks for one")), Source::Package).unwrap();
    drop(g);
    assert!(global().read().unwrap().tool("globalcheck__one").is_some());
    global().write().unwrap().remove("globalcheck");
}
