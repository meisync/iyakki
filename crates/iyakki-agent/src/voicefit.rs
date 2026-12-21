//! KI-48266: the My IYAKKI voice session fits the model's context window. The voice run offered every tool of the account with the whole
//! history: a 4B model on Lemonade with a 16K window answered `HTTP 400: request (N tokens) exceeds the available context size`.
//! The voice session keeps the SAME tools, approvals and groups as the chat (one registry); it differs only in how the request is fitted. The
//! fitting itself is [`crate::contextfit`] and the run loop (groups chosen by what was said, optional groups dropped, system text trimmed,
//! `prompt_room`); this module gives the voice run the three things the chat run has and it lacked: the lazy groups, a window known from the
//! start, and a history cut to the window.

use std::collections::BTreeSet;

use crate::agent::ToolDef;
use crate::assistrun::Assist;
use crate::chat::{Message, ToolSpec};
use crate::contextfit::{drop_core_groups, drop_groups, prompt_room, SMALL_CONTEXT};
use crate::toolblock::{group_of, initial_groups, more_tools_spec, select_specs, Group};

/// The window of a local Lemonade model when nothing else is known (its server default).
pub const LEMONADE_WINDOW: u64 = 16384;

/// The window of a model: what an earlier error of this session taught (`known`), else 16384 for a local Lemonade model, else 0 (not known).
pub fn window_for(provider: &str, known: Option<u64>) -> u64 {
    known.filter(|w| *w > 0).unwrap_or(if provider.to_ascii_lowercase().contains("lemonade") { LEMONADE_WINDOW } else { 0 })
}

/// Tells the run loop the window of this model before the first request (never replaces a size an error already taught).
pub fn seed_window(provider: &str) {
    if crate::contextfit::known_limit(provider).is_none() {
        let w = window_for(provider, None);
        if w > 0 {
            crate::contextfit::remember_limit(provider, w);
        }
    }
}

/// The assist of a voice run: the chat's lazy tool groups (what was said picks the groups; `more_tools` asks for the rest) and the cap on old
/// tool results. Nothing else of the chat's assist changes the tools or the approvals.
pub fn voice_assist() -> Assist {
    let mut a = Assist::off();
    a.lazy_groups = true;
    a.cap_tokens = 3000;
    a
}

/// What the first request of a voice run offers in a window: the groups the words pick, then what the run loop drops when the request is over
/// the room (optional groups by size, then the web and vault groups of a small window).
pub fn first_offer(defs: &[ToolDef], history: &[Message], window: u64) -> Vec<ToolSpec> {
    let mut loaded: BTreeSet<Group> = initial_groups(history, &BTreeSet::new());
    let prompt = crate::agent::estimate_tokens(history);
    let size = |loaded: &BTreeSet<Group>| {
        let mut v = select_specs(defs, loaded);
        if defs.iter().any(|d| !loaded.contains(&group_of(&d.spec.name))) {
            v.push(more_tools_spec());
        }
        v
    };
    let mut offered = size(&loaded);
    if window > 0 {
        let room = prompt_room(window);
        let est = |o: &[ToolSpec]| crate::contextfit::request_tokens(prompt, o);
        if est(&offered) > room {
            drop_groups(defs, &mut loaded, &BTreeSet::new(), est(&offered) - room);
            offered = size(&loaded);
        }
        if window <= SMALL_CONTEXT && est(&offered) > room {
            drop_core_groups(defs, &mut loaded, est(&offered) - room);
            offered = size(&loaded);
        }
    }
    offered
}

/// The earlier turns kept for the next request: the system message and the newest messages that fit `max_tokens` (the newest turn is always kept).
pub fn fit_history(history: Vec<Message>, max_tokens: u64) -> Vec<Message> {
    let mut it = history.into_iter();
    let Some(first) = it.next() else { return Vec::new() };
    let (sys, rest): (Vec<Message>, Vec<Message>) = if first.role == crate::chat::Role::System { (vec![first.clone()], it.collect()) } else { (Vec::new(), std::iter::once(first).chain(it).collect()) };
    let mut left = max_tokens.saturating_sub(crate::agent::estimate_tokens(&sys));
    let mut kept: Vec<Message> = Vec::new();
    for m in rest.into_iter().rev() {
        let t = crate::agent::estimate_tokens(std::slice::from_ref(&m));
        if !kept.is_empty() && t > left {
            break;
        }
        left = left.saturating_sub(t);
        kept.push(m);
    }
    kept.reverse();
    sys.into_iter().chain(kept).collect()
}

/// What the person reads when the request cannot fit however it is cut (plain words, no ids or numbers of the provider).
pub const TOO_SMALL_WORDS: &str = "This model's context window is too small for the request. In Settings, Models, pick a model with a bigger window (or raise the context size of this one on its server), then ask again.";

#[cfg(test)]
#[path = "voicefit_tests.rs"]
mod tests;
