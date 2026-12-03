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
    let mut signin: Vec<Node> = Vec::new();
    let mut open = None;
    for (i, ch) in choices.iter().enumerate() {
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
            signin.push(Node::leaf(&format!("signin/{i}"), &name).with_detail(&provider).with_keywords(&label));
            continue;
        }
        let leaf = Node::leaf(&i.to_string(), &name).with_detail(if i == at { "in use" } else { "" }).with_keywords(&label);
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
    let mut roots = vec![Node::leaf(DEFAULT_ROW, default_label).with_detail(if at == 0 { "in use" } else { "" })];
    for (name, kids) in order.iter().zip(by) {
        let n = kids.len().to_string();
        roots.push(Node { children: kids, ..Node::leaf(&format!("g/{name}"), name).with_detail(&n) });
    }
    if !signin.is_empty() {
        let n = signin.len().to_string();
        roots.push(Node { children: signin, ..Node::leaf("g/signin", "Sign in first").with_detail(&n) });
    }
    if settings_row {
        roots.push(Node::leaf(SETTINGS_ROW, "Add or change models: Settings, Models"));
    }
    (roots, open)
}
