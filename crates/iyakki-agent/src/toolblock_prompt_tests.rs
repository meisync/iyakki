//! The compact prompt of `iyakki_shared::toolblock` stays much shorter than the full system prompt (the full prompt lives in the agent).

#[test]
fn the_compact_prompt_is_much_shorter_than_the_full_one() {
    use iyakki_shared::toolblock::COMPACT_PROMPT;
    assert!(COMPACT_PROMPT.len() * 2 < crate::agent::AGENT_SYSTEM_PROMPT.len(), "{} vs {}", COMPACT_PROMPT.len(), crate::agent::AGENT_SYSTEM_PROMPT.len());
}

/// KI-48205: a claim about a certificate, an address or any feature needs a tool result that shows it; the line is in both prompts and the
/// compact one (the floor of the 16K path) grows by one short sentence only.
#[test]
fn both_prompts_say_a_claim_about_a_capability_needs_a_tool_result_and_the_compact_one_stays_small() {
    use iyakki_shared::toolblock::COMPACT_PROMPT;
    for p in [COMPACT_PROMPT, crate::agent::AGENT_SYSTEM_PROMPT] {
        assert!(p.contains("certificate") && p.contains("tool result that shows it"), "the honesty line is missing");
    }
    // measured before the line was added: 5668 bytes; one sentence of at most 200 characters may join it
    assert!(COMPACT_PROMPT.len() <= 5668 + 200, "the compact prompt grew to {} characters", COMPACT_PROMPT.len());
}
