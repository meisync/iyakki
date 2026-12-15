use super::*;



#[test]
fn assist_standard_sets_fast_reasoning_correctly() {
    let ctx = ReminderCtx::default();
    let assist = Assist::standard(ctx);
    let expected = std::env::var("IYAKKI_THINK").is_err();
    assert_eq!(assist.fast_reasoning, expected);
}

#[test]
fn assist_off_sets_think_limit_correctly() {
    let assist = Assist::off();
    assert_eq!(assist.think_limit, Duration::from_secs(60));
}

#[test]
fn assist_off_sets_silence_limit_correctly() {
    let assist = Assist::off();
    assert_eq!(assist.silence_limit, Duration::from_secs(120));
}

#[test]
fn assist_standard_sets_context_groups_to_empty() {
    let ctx = ReminderCtx::default();
    let assist = Assist::standard(ctx);
    assert_eq!(assist.context_groups, BTreeSet::new());
}

#[test]
fn assist_standard_sets_tool_timeout_cap_to_none() {
    let ctx = ReminderCtx::default();
    let assist = Assist::standard(ctx);
    assert_eq!(assist.tool_timeout_cap, None);
}

#[test]
fn assist_off_creates_empty_context_groups() {
    let assist = Assist::off();
    assert_eq!(assist.context_groups.len(), 0);
}

#[test]
fn assist_standard_creates_empty_context_groups() {
    let ctx = ReminderCtx::default();
    let assist = Assist::standard(ctx);
    assert_eq!(assist.context_groups.len(), 0);
}





#[test]
fn assist_off_has_zero_cap_tokens() {
    let assist = Assist::off();
    assert_eq!(assist.cap_tokens, 0);
}

#[test]
fn assist_standard_has_six_thousand_cap_tokens() {
    let ctx = ReminderCtx::default();
    let assist = Assist::standard(ctx);
    assert_eq!(assist.cap_tokens, 6000);
}
