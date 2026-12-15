//! F-SDK-8900 (lane C3, 2026-12-02): the tree of the model chooser, as one piece of the SDK that every app can use: the Chat has used it since F-SDK-5700, and
//! the AI IDE's and Settings' choosers take the same nodes (one place places a model under its provider, the models that need a sign in apart, the model in
//! use marked) instead of each keeping its own flat list. The pieces were the Chat app's own; moved here unchanged, and their tests stay with the Chat
//! (`iyakki-app-chat::tests::picker_tree`) and are repeated for the SDK in `modeltree_tests`. HOW TO REMOVE: move the two functions back and delete this file.

use crate::assistant::Choice;
use crate::treeview::Node;

/// The vendor chips of the chooser and the word each puts in the filter (`All` puts none).
pub const VENDORS: [(&str, &str); 5] = [("All", ""), ("Claude", "claude"), ("GPT", "gpt"), ("Gemini", "gemini"), ("Local", "local")];
/// The id of the row for the model of Settings (the core's default) and of the row that opens Settings, Models.
pub const DEFAULT_ROW: &str = "default";
pub const SETTINGS_ROW: &str = "settings";
/// The words of the row that asks for Settings, Models (F-SDK-MP3: the picker adds the same row itself when the config asks for it).
/// MP-CLOSE: the prefix of the id of an agent's group of models that need a sign in (`g/signin/<provider>`), and the two state words on its header.
pub const SIGNIN_GROUP: &str = "g/signin/";
pub const NOT_INSTALLED: &str = "Not installed";
pub const NOT_SIGNED_IN: &str = "Not signed in";
pub const SETTINGS_WORDS: &str = "Add or change models: Settings, Models";

/// F-SDK-8900: the words of a model choice as the chooser lays them out: the label the core made, or, when the core typed the choice, the fields put in the
/// order the windows have always read (`provider · name · 200k context · cost · Sign in first`). The picking rule and the line under the tree read this.
pub fn typed_label(c: &Choice) -> String {
    if !c.is_typed() {
        return c.label.clone();
    }
    let mut s = format!("{} \u{b7} {}", c.provider, c.name);
    if c.context > 0 {
        s.push_str(&format!(" \u{b7} {}k context", c.context / 1000));
    }
    if !c.cost.is_empty() {
        s.push_str(&format!(" \u{b7} {}", c.cost));
    }
    if c.sign_in {
        s.push_str(" \u{b7} Sign in first");
    }
    s
}

/// F-SDK-MP1 (lane mp1, 2026-12-03): the words of a provider's group row, `Claude · 7 models` (one model: `GPT · 1 model`). The Chat's classic chooser
/// writes the same words (`iyakki_chatview::model_picker::group_heading`, pinned by its own test) because that crate does not depend on the SDK.
/// HOW TO REMOVE: with this file.
pub fn group_heading(name: &str, n: usize) -> String {
    format!("{name} \u{b7} {n} model{}", if n == 1 { "" } else { "s" })
}

/// F-SDK-5700: the nodes of the model chooser: the `Settings model` row (the core's default) on top, a group for each provider in the order they come, a group
/// `Sign in first` last for the models that need a sign in, and the row that opens Settings, Models. A label is `provider · model · detail · detail`; one
/// with no ` · ` is put under the vendor its first word names (Claude, GPT, Gemini, Local), else under `Other`. Also the id of the group the model in use
/// is in, to open it. To remove with the tree: delete this function and the `mtree` field.
pub fn model_nodes(choices: &[Choice], at: usize) -> (Vec<Node>, Option<String>) {
    model_nodes_named(choices, at, "Settings model", true)
}

/// F-SDK-8304: the same tree with the words of the first row chosen by the caller (`Default` for an agent's own choice, not `Settings model`) and the row that
/// opens Settings, Models left out where the chooser is already in Settings.
pub fn model_nodes_named(choices: &[Choice], at: usize, default_label: &str, settings_row: bool) -> (Vec<Node>, Option<String>) {
    let mut order: Vec<String> = Vec::new();
    let mut by: Vec<Vec<Node>> = Vec::new();
    // MP-CLOSE: the models that need a sign in sit under a group of their own for each provider (an agent), with the state as a chip on the header
    let mut signin: Vec<(String, Vec<Node>, bool)> = Vec::new();
    let mut open = None;
    for (i, ch) in choices.iter().enumerate() {
        // lane mp2 (2026-12-03, Lenovo): the core's first choice is the default, already listed as the default row on top; listed again here it
        // showed as a second `Settings model` under `Other`. Only the default's own label is skipped, so a caller without one keeps every model.
        if i == 0 && ch.label == default_label {
            continue;
        }
        // F-SDK-8900: a choice the core typed is placed by its fields; one it did not is read from the label as before
        let label = typed_label(ch);
        let parts: Vec<&str> = label.split(" \u{b7} ").map(str::trim).collect();
        let (provider, name) = if ch.is_typed() {
            (ch.provider.clone(), ch.name.clone())
        } else if parts.len() > 1 {
            (parts[0].to_string(), parts[1].to_string())
        } else {
            let first = label.split_whitespace().next().unwrap_or("");
            let vendor = VENDORS.iter().skip(1).find(|(w, _)| w.eq_ignore_ascii_case(first)).map(|(w, _)| w.to_string());
            (vendor.unwrap_or_else(|| "Other".to_string()), label.clone())
        };
        let needs_sign_in = ch.sign_in || parts.iter().skip(2).any(|p| p.eq_ignore_ascii_case("sign in first"));
        if needs_sign_in {
            let gi = match signin.iter().position(|g| g.0 == provider) {
                Some(g) => g,
                None => {
                    signin.push((provider.clone(), Vec::new(), false));
                    signin.len() - 1
                }
            };
            // "Not installed" is a state of the agent, not a model: it is the chip on the header
            if name.eq_ignore_ascii_case(NOT_INSTALLED) {
                signin[gi].2 = true;
                continue;
            }
            let (short, tag) = short_name(&provider, &name);
            let leaf = Node::leaf(&format!("signin/{i}"), &short).with_detail(&provider).with_keywords(&format!("{label} {tag}")).with_access(&name);
            signin[gi].1.push(leaf);
            continue;
        }
        let (short, tag) = short_name(&provider, &name);
        let leaf = Node::leaf(&i.to_string(), &short).with_detail(if i == at { "in use" } else { &tag }).with_keywords(&label).with_access(&name);
        let gi = match order.iter().position(|g| *g == provider) {
            Some(g) => g,
            None => {
                order.push(provider.clone());
                by.push(Vec::new());
                order.len() - 1
            }
        };
        if i == at {
            open = Some(format!("g/{provider}"));
        }
        by[gi].push(leaf);
    }
    // Lane CT1: with no choice there is no default row to choose (only the Settings, Models row below)
    let mut roots = Vec::new();
    if !choices.is_empty() {
        roots.push(Node::leaf(DEFAULT_ROW, default_label).with_detail(if at == 0 { "in use" } else { "" }));
    }
    for (name, kids) in order.iter().zip(by) {
        let heading = group_heading(name, kids.len());
        roots.push(Node { children: kids, ..Node::leaf(&format!("g/{name}"), &heading) });
    }
    for (provider, kids, not_installed) in signin {
        let state = if not_installed { NOT_INSTALLED } else { NOT_SIGNED_IN };
        let heading = if kids.is_empty() { format!("{provider} \u{b7} {state}") } else { format!("{} \u{b7} {state}", group_heading(&provider, kids.len())) };
        roots.push(Node { children: kids, ..Node::leaf(&format!("{SIGNIN_GROUP}{provider}"), &heading) });
    }
    if settings_row {
        roots.push(Node::leaf(SETTINGS_ROW, SETTINGS_WORDS));
    }
    (roots, open)
}

/// MP-CLOSE: a readable name for a model row and the small tag it carries: the provider's own prefix (`Kilo AI Gateway: `), the vendor path (`nvidia/`) and
/// the `:free` style suffix are taken off the name (the suffix becomes the tag); the full name stays as the row's accessible name and under the cursor.
pub fn short_name(provider: &str, name: &str) -> (String, String) {
    let mut rest = name.trim();
    if let Some(r) = rest.strip_prefix(provider).and_then(|r| r.strip_prefix(':')) {
        rest = r.trim();
    }
    if let Some(i) = rest.rfind('/') {
        rest = &rest[i + 1..];
    }
    let mut tag = String::new();
    if let Some(i) = rest.rfind(':') {
        tag = rest[i + 1..].to_string();
        rest = &rest[..i];
    }
    if rest.trim().is_empty() {
        return (name.trim().to_string(), String::new());
    }
    (rest.trim().to_string(), tag)
}
