//! What the Private store card shows (data only). Reading the install and the store config stays in `iyakki_agent::store::privatestore`.

/// What the Private store card shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct StatusInfo {
    /// The deployed instance, if any (`id`, catalog address, state word).
    pub instance: Option<(String, String)>,
    /// The catalog source already added for it (source id, name).
    pub added: Option<(String, String)>,
    /// The source `publish` goes to by default.
    pub default_target: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Q-UX1 (owner 2026-12-03): with no private store the line says what to do on the screen, in plain words and without the chat tool's name.
    #[test]
    fn with_no_store_the_line_says_what_to_do_in_plain_words() {
        assert_eq!(status_text(&StatusInfo::default()), "No private store is set up on this computer. Choose Deploy a private store to k3s below, or ask the assistant.");
    }
}

pub fn status_text(info: &StatusInfo) -> String {
    let mut t = match &info.instance {
        // Q-UX1 (owner 2026-12-03): plain words, and no chat tool name (the screen is the one the person is already on)
        None => "No private store is set up on this computer. Choose Deploy a private store to k3s below, or ask the assistant.".to_string(),
        Some((id, url)) => format!("Private store {id} is deployed; catalog {url}."),
    };
    match &info.added {
        Some((id, name)) => t.push_str(&format!(" It is added as the catalog {name} ({id}), key pinned.")),
        None if info.instance.is_some() => t.push_str(" It is not added to this device's STORE yet (Settings, Private store, Add this store)."),
        None => {}
    }
    if let Some(d) = &info.default_target {
        t.push_str(&format!(" Publishing goes to {d} by default."));
    }
    t
}

// Mutation-check kills (2026-12-03, dist/autotest/mutate.py): kept after status_text so the mutant ids of the code above stay the same.
#[cfg(test)]
mod survivor_kills {
    use super::*;

    /// Each state of the status line is pinned in full: deployed, added, not yet added, and the publish target (a changed word in any of them fails).
    #[test]
    fn the_status_line_reads_in_full_for_each_state() {
        let deployed = StatusInfo { instance: Some(("i1".into(), "https://x".into())), ..Default::default() };
        assert!(status_text(&deployed).starts_with("Private store i1 is deployed; catalog https://x."), "{}", status_text(&deployed));
        let added = StatusInfo { added: Some(("s1".into(), "Mine".into())), instance: Some(("i1".into(), "u".into())), ..Default::default() };
        assert!(status_text(&added).ends_with(" It is added as the catalog Mine (s1), key pinned."), "{}", status_text(&added));
        let not_added = StatusInfo { instance: Some(("i1".into(), "u".into())), ..Default::default() };
        assert!(status_text(&not_added).ends_with(" It is not added to this device's STORE yet (Settings, Private store, Add this store)."));
        let target = StatusInfo { default_target: Some("s1".into()), ..Default::default() };
        assert_eq!(status_text(&target), "No private store is set up on this computer. Choose Deploy a private store to k3s below, or ask the assistant. Publishing goes to s1 by default.");
    }
}
