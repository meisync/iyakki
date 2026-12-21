//! What an SDK app declares about the tools and skills it exposes to the assistant (F-ASSIST-58, `iyakki-toolreg`).
//!
//! An app already lists its tools in [`crate::app::UiApp::tool_specs`] (name, description, schema, ask). The declaration adds what the specs cannot say: the one-line
//! purpose "use when the person asks to ...", the words a person uses, the group, whether the tool is always loaded, the capability it needs, and the app's
//! skills. [`tools_from_specs`] builds the declaration from the specs, so the two cannot drift apart: a tool added to `tool_specs` is declared at once (with its
//! description as the purpose), and only the tools that answer a plain wish need an entry of their own.

use crate::assistant::ToolSpec;
pub use iyakki_toolreg::{AppDecl, Approval, Registry, SkillDecl, Source, ToolDecl, SEPARATOR};

/// The first sentence of a description, on one line, at most [`iyakki_toolreg::MAX_PURPOSE_CHARS`] characters.
pub fn one_line(description: &str) -> String {
    let flat: String = description.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut = flat.find(". ").or_else(|| flat.find("; ")).unwrap_or(flat.len());
    let first = flat[..cut].trim_end_matches('.');
    if first.chars().count() <= iyakki_toolreg::MAX_PURPOSE_CHARS {
        first.to_string()
    } else {
        let mut s: String = first.chars().take(iyakki_toolreg::MAX_PURPOSE_CHARS - 3).collect();
        s.push_str("...");
        s
    }
}

/// One declaration per spec, in the specs' order. `extra` holds the tools that say more than the spec does (matched by name): its purpose, words, group,
/// `always_load` and `requires` are kept; the schema and the approval come from the spec (`ask` means [`Approval::Asks`]; `extra` may raise it to
/// [`Approval::NeverAuto`], never lower it).
pub fn tools_from_specs(specs: &[ToolSpec], extra: &[ToolDecl]) -> Vec<ToolDecl> {
    specs
        .iter()
        .map(|s| {
            let mut d = extra.iter().find(|e| e.name == s.name).cloned().unwrap_or_else(|| ToolDecl::new(&s.name, ""));
            if d.purpose.is_empty() {
                d.purpose = one_line(&s.description);
            }
            d.schema = s.schema.clone();
            d.approval = match (s.ask, d.approval) {
                (true, Approval::NeverAuto) => Approval::NeverAuto,
                (true, _) => Approval::Asks,
                (false, _) => Approval::Free,
            };
            d
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(n: &str, d: &str, ask: bool) -> ToolSpec {
        ToolSpec::new(n, d, "{\"type\":\"object\",\"properties\":{}}", ask)
    }

    #[test]
    fn a_description_becomes_a_one_line_purpose() {
        assert_eq!(one_line("Save the story. Then do more\nthings"), "Save the story");
        assert_eq!(one_line("Save it; to save from the chat use x"), "Save it");
        assert_eq!(one_line(&"word ".repeat(80)).chars().count(), iyakki_toolreg::MAX_PURPOSE_CHARS);
        assert!(one_line(&"word ".repeat(80)).ends_with("..."));
    }

    #[test]
    fn declarations_follow_the_tool_specs_so_they_cannot_drift() {
        let specs = vec![spec("a_read", "Read a thing", false), spec("a_change", "Change a thing. More text", true), spec("a_wish", "Do the wish", true)];
        let extra = vec![ToolDecl::new("a_wish", "Use when the person asks for the wish").words(&["wish"]).always().group("files")];
        let d = tools_from_specs(&specs, &extra);
        assert_eq!(d.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), vec!["a_read", "a_change", "a_wish"]);
        assert_eq!((d[0].approval, d[1].approval, d[2].approval), (Approval::Free, Approval::Asks, Approval::Asks), "the approval is the spec's ask");
        assert_eq!((d[0].purpose.as_str(), d[1].purpose.as_str()), ("Read a thing", "Change a thing"));
        assert_eq!((d[2].purpose.as_str(), d[2].always_load, d[2].group.as_str(), d[2].words.clone()), ("Use when the person asks for the wish", true, "files", vec!["wish".to_string()]));
        assert!(d[1].schema.contains("properties"), "the schema is the spec's");
        let strict = tools_from_specs(&[spec("x", "d", false)], &[ToolDecl::new("x", "p").approval(Approval::NeverAuto)]);
        assert_eq!(strict[0].approval, Approval::Free, "a read stays a read; NeverAuto only raises an asking tool");
        let strict = tools_from_specs(&[spec("x", "d", true)], &[ToolDecl::new("x", "p").approval(Approval::NeverAuto)]);
        assert_eq!(strict[0].approval, Approval::NeverAuto);
    }
}
