use super::*;
use crate::chat::Role;

fn m(role: Role, n: usize) -> Message {
    Message { role, content: "word ".repeat(n), ..Message::user("") }
}

#[test]
fn a_lemonade_model_is_taken_as_16k_until_an_error_teaches_more_and_others_are_not_guessed() {
    assert_eq!(window_for("lemonade-local", None), 16384);
    assert_eq!(window_for("lemonade-local", Some(52736)), 52736);
    assert_eq!(window_for("nvidia", None), 0);
    assert_eq!(window_for("nvidia", Some(8192)), 8192);
    seed_window("voicefit-test-other");
    assert_eq!(crate::contextfit::known_limit("voicefit-test-other"), None, "only a lemonade name is seeded");
    seed_window("lemonade-voicefit-test");
    assert_eq!(crate::contextfit::known_limit("lemonade-voicefit-test"), Some(16384));
    crate::contextfit::remember_limit("lemonade-voicefit-test2", 52736);
    seed_window("lemonade-voicefit-test2");
    assert_eq!(crate::contextfit::known_limit("lemonade-voicefit-test2"), Some(52736), "a learned size is kept");
}

#[test]
fn the_voice_run_uses_the_chats_lazy_groups() {
    let a = voice_assist();
    assert!(a.lazy_groups && a.cap_tokens > 0 && !a.guard);
}

#[test]
fn old_turns_are_dropped_to_the_window_but_the_system_text_and_the_newest_turn_stay() {
    let h = vec![m(Role::System, 50), m(Role::User, 400), m(Role::Assistant, 400), m(Role::User, 400), m(Role::Assistant, 400), m(Role::User, 30)];
    let out = fit_history(h.clone(), 450);
    assert_eq!(out.first().map(|x| x.role.clone()), Some(Role::System));
    assert_eq!(out.last().unwrap().content, h.last().unwrap().content);
    assert!(out.len() < h.len() && crate::agent::estimate_tokens(&out) <= 450 + 4, "{}", crate::agent::estimate_tokens(&out));
    // a newest turn alone bigger than the window is still kept (the run then says so in words)
    let big = fit_history(vec![m(Role::System, 5), m(Role::User, 5000)], 100);
    assert_eq!(big.len(), 2);
    assert!(fit_history(Vec::new(), 100).is_empty());
}

#[test]
fn the_too_small_window_words_say_what_to_do_and_hold_no_number_or_id() {
    assert!(TOO_SMALL_WORDS.contains("Settings, Models") && TOO_SMALL_WORDS.contains("bigger window"));
    assert!(!TOO_SMALL_WORDS.chars().any(|c| c.is_ascii_digit()));
    let said = iyakki_shared::providererr::plain_error("lemonade-local", "HTTP 400: request (64448 tokens) exceeds the available context size (16384 tokens), try increasing it");
    assert!(said.contains("Settings, Models") && said.contains("bigger than this model's context window"), "{said}");
    assert!(!said.contains("64448") && !said.contains("HTTP 400"), "{said}");
    // another 400 is not taken for it
    assert!(!iyakki_shared::providererr::plain_error("x", "HTTP 400: bad json").contains("context window"));
}
