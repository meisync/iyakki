//! `tools_list`: the assistant's own tools, listed for the assistant and the person (name, group, risk).

use std::sync::Arc;

use iyakki_shared::agent::{Risk, ToolDef, Tools};
use iyakki_shared::chat::ToolSpec;
use serde_json::{json, Value};

/// The name of the tool.
pub const TOOL: &str = "tools_list";

struct ToolList {
    inner: Arc<dyn Tools>,
}

/// The group of a tool as the person sees it: the tool block's group, or `app <id>` for a tool an open app offers (its description ends `(app <id>)`).
fn group_label(d: &ToolDef) -> String {
    if let Some(id) = d.spec.description.rsplit_once("(app ").and_then(|(_, r)| r.strip_suffix(')')) {
        return format!("app {id}");
    }
    iyakki_shared::toolblock::group_of(&d.spec.name).label().to_string()
}

fn own_def() -> ToolDef {
    ToolDef {
        spec: ToolSpec {
            name: TOOL.into(),
            description: "List the tools you have in this chat: one line each, `name | group | free or asks`. Without `group` you get one line per group with counts; give `group` (web, browser, files, ...) to list the names of one group. `find` looks for words in a tool's name or description. Free.".into(),
            schema: json!({"type": "object", "properties": {"group": {"type": "string", "description": "Only the tools of this group (for example web, browser, files, settings, or app <id>)."}, "find": {"type": "string", "description": "Words that must all be in the name or description."}}}),
        },
        risk: Risk::Safe,
        untrusted: false,
    }
}

impl Tools for ToolList {
    fn defs(&self) -> Vec<ToolDef> {
        let mut d = self.inner.defs();
        if !d.iter().any(|x| x.spec.name == TOOL) {
            d.push(own_def());
        }
        d
    }

    fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        if name != TOOL || self.inner.defs().iter().any(|x| x.spec.name == TOOL) {
            return self.inner.call(name, args);
        }
        let only = args.get("group").and_then(Value::as_str).map(|g| g.trim().to_lowercase()).filter(|g| !g.is_empty());
        let find: Vec<String> = args.get("find").and_then(Value::as_str).map(|f| f.to_lowercase().split_whitespace().map(str::to_string).collect()).unwrap_or_default();
        let hit = |d: &ToolDef| {
            let hay = format!("{} {}", d.spec.name.to_lowercase(), d.spec.description.to_lowercase());
            find.iter().all(|w| hay.contains(w.as_str()))
        };
        let mut lines: Vec<(String, String)> = self.defs().iter().filter(|d| hit(d)).map(|d| (group_label(d), format!("{} | {} | {}", d.spec.name, group_label(d), if d.risk == Risk::Ask { "asks" } else { "free" }))).filter(|(g, _)| only.as_ref().is_none_or(|o| g.to_lowercase() == *o)).collect();
        lines.sort();
        if lines.is_empty() && !find.is_empty() {
            return Ok(format!("No tool matches \"{}\".", find.join(" ")));
        }
        if lines.is_empty() {
            return Ok(format!("No tools in the group {}.", only.unwrap_or_default()));
        }
        if only.is_none() && find.is_empty() {
            // KI-8122: about 900 tools do not fit the chat's result cut-off, so the whole list is one line per group
            let mut groups: std::collections::BTreeMap<String, (usize, usize)> = std::collections::BTreeMap::new();
            for (g, l) in &lines {
                let e = groups.entry(g.clone()).or_default();
                e.0 += 1;
                if l.ends_with("| asks") {
                    e.1 += 1;
                }
            }
            let mut out = format!("{} tools in {} groups (group | tools | free | ask):\n", lines.len(), groups.len());
            for (g, (n, ask)) in &groups {
                out.push_str(&format!("{g} | {n} tools | {} free | {ask} ask\n", n - ask));
            }
            out.push_str("ask with group=<name> for the names");
            return Ok(out);
        }
        let mut out = format!("{} tools (name | group | free or asks):\n", lines.len());
        out.push_str(&lines.into_iter().map(|(_, l)| l).collect::<Vec<_>>().join("\n"));
        Ok(out)
    }

    fn describe(&self, name: &str, args: &Value) -> String {
        if name == TOOL {
            return "list my tools".into();
        }
        self.inner.describe(name, args)
    }

    fn inner_tools(&self) -> Option<&dyn Tools> {
        Some(&*self.inner)
    }
}

/// `inner` plus `tools_list`, which lists what `inner` (and so the whole chain below it) offers.
pub fn with_tool_list(inner: Arc<dyn Tools>) -> Arc<dyn Tools> {
    Arc::new(ToolList { inner })
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_shared::agent::{Risk, ToolDef};
    use iyakki_shared::chat::ToolSpec;
    use serde_json::{json, Value};

    struct Base;
    fn def(n: &str, risk: Risk) -> ToolDef {
        ToolDef { spec: ToolSpec { name: n.into(), description: format!("{n} does a thing"), schema: json!({"type": "object"}) }, risk, untrusted: false }
    }
    impl Tools for Base {
        fn defs(&self) -> Vec<ToolDef> {
            vec![def("web_search", Risk::Safe), def("stock_quote", Risk::Safe), def("write_file", Risk::Ask)]
        }
        fn call(&self, n: &str, _a: &Value) -> Result<String, String> {
            Ok(format!("base {n}"))
        }
        fn describe(&self, n: &str, _a: &Value) -> String {
            format!("base {n}")
        }
    }

    #[test]
    fn the_list_names_every_tool_with_its_group_and_whether_it_asks_and_includes_itself() {
        let t = with_tool_list(Arc::new(Base));
        assert!(t.defs().iter().any(|d| d.spec.name == TOOL && d.risk == Risk::Safe), "the tool exists and is free");
        let out = t.call(TOOL, &json!({"group": "web"})).unwrap();
        assert!(out.contains("web_search | web | free"), "{out}");
        assert!(out.contains("stock_quote | web | free"), "{out}");
        let files = t.call(TOOL, &json!({"group": "files"})).unwrap();
        assert!(files.contains("write_file | files | asks"), "{files}");
        let settings = t.call(TOOL, &json!({"group": "settings"})).unwrap();
        assert!(settings.contains("tools_list | settings | free"), "it lists itself in its group: {settings}");
        let only = t.call(TOOL, &json!({"group": "web"})).unwrap();
        assert!(only.contains("web_search") && !only.contains("write_file"), "{only}");
    }

    #[test]
    fn find_looks_for_a_tool_by_its_name_or_by_a_word_of_its_description() {
        let t = with_tool_list(Arc::new(Base));
        let by_name = t.call(TOOL, &json!({"find": "stock_quote"})).unwrap();
        assert!(by_name.contains("stock_quote | web | free") && !by_name.contains("write_file"), "{by_name}");
        let by_part = t.call(TOOL, &json!({"find": "STOCK"})).unwrap();
        assert!(by_part.contains("stock_quote"), "{by_part}");
        let by_words = t.call(TOOL, &json!({"find": "write does"})).unwrap();
        assert!(by_words.contains("write_file | files | asks"), "every word must match: {by_words}");
        assert!(t.call(TOOL, &json!({"find": "nothing_like_this"})).unwrap().contains("No tool matches"), "an empty find says so");
        assert!(t.defs().iter().find(|d| d.spec.name == TOOL).unwrap().spec.schema.to_string().contains("find"), "the schema offers find");
    }

    #[test]
    fn a_tool_the_base_does_not_have_is_not_listed_and_other_calls_pass_through() {
        let t = with_tool_list(Arc::new(Base));
        assert!(!t.call(TOOL, &json!({})).unwrap().contains("browser_open"), "what policy removed is not listed");
        assert_eq!(t.call("web_search", &json!({})).unwrap(), "base web_search");
        assert_eq!(t.describe("web_search", &json!({})), "base web_search");
        assert!(t.inner_tools().is_some());
    }

    #[test]
    fn app_tools_are_listed_once_and_never_shadow_an_account_tool_and_an_asking_app_tool_still_asks() {
        use crate::apps::app_tools::{wrap_for, AppTool, AppToolHost};
        struct Host;
        impl AppToolHost for Host {
            fn tools(&self, _u: &str) -> Vec<AppTool> {
                let t = |app: &str, name: &str, ask: bool| AppTool { app: app.into(), name: name.into(), description: "x".into(), schema: r#"{"type":"object"}"#.into(), ask };
                vec![t("pdf", "pdf_view_open", true), t("inbox", "pdf_view_open", true), t("pdf", "web_search", false)]
            }
            fn call(&self, _u: &str, app: &str, tool: &str, _a: &Value) -> Result<String, String> {
                Ok(format!("{app} {tool}"))
            }
        }
        let policy = iyakki_sec::policy::Role::Admin.template();
        let chain = wrap_for(Arc::new(Base), Arc::new(Host), "ann", Arc::new(|_, _| {}), None, &policy);
        let t = with_tool_list(chain);
        let defs = t.defs();
        assert_eq!(defs.iter().filter(|d| d.spec.name == "pdf_view_open").count(), 1, "an app tool once");
        assert_eq!(defs.iter().filter(|d| d.spec.name == "web_search").count(), 1, "the account's tool is not shadowed");
        assert_eq!(defs.iter().find(|d| d.spec.name == "pdf_view_open").unwrap().risk, Risk::Ask, "the card still shows");
        assert_eq!(t.call("web_search", &json!({})).unwrap(), "base web_search", "the account's own tool answers");
        let out = t.call(TOOL, &json!({"group": "app pdf"})).unwrap();
        assert!(out.contains("pdf_view_open | app pdf | asks"), "{out}");
    }

    /// KI-8122: about 910 tools in a dozen groups.
    struct Big;
    impl Tools for Big {
        fn defs(&self) -> Vec<ToolDef> {
            let mut v = vec![def("web_search", Risk::Safe), def("stock_quote", Risk::Safe), def("write_file", Risk::Ask), def("read_file", Risk::Safe)];
            for i in 0..900 {
                v.push(def(&format!("media_play_{i}"), if i % 3 == 0 { Risk::Ask } else { Risk::Safe }));
            }
            v
        }
        fn call(&self, n: &str, _a: &Value) -> Result<String, String> {
            Ok(n.into())
        }
        fn describe(&self, n: &str, _a: &Value) -> String {
            n.into()
        }
    }

    #[test]
    fn with_no_group_the_answer_is_one_line_per_group_with_counts_and_fits_under_the_chat_cut_off() {
        let t = with_tool_list(Arc::new(Big));
        let out = t.call(TOOL, &json!({})).unwrap();
        assert!(out.len() < 3000, "well under the 6000-character cut-off: {} chars", out.len());
        for g in ["web", "files", "media"] {
            assert!(out.lines().any(|l| l.starts_with(&format!("{g} | "))), "group {g} is named: {out}");
        }
        assert!(out.contains("media | 900 tools"), "count of the big group: {out}");
        assert!(out.contains("600 free") && out.contains("300 ask"), "free/ask split of media: {out}");
        assert!(out.contains("ask with group=<name> for the names"), "{out}");
        assert!(!out.contains("media_play_5"), "no tool names without a group: {out}");
        let one = t.call(TOOL, &json!({"group": "web"})).unwrap();
        assert!(one.contains("stock_quote | web | free"), "{one}");
    }
}
