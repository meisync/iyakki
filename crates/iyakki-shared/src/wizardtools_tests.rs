use super::*;

#[test]
fn test_prompt_rule() {
    assert_eq!(PROMPT_RULE, "\nWIZARDS: after an app is installed or updated it may bring a setup wizard. wizard_pending lists them; wizard_start opens one and shows the first step; ask the person each question in the step, then call wizard_answer with their values (never invent an answer, never ask for a secret in plain chat: tell the person to enter it in the app). wizard_continue runs the checks and data migrations and asks the person first. Say what the wizard reported; do not claim it finished until wizard_continue shows the summary.");
}













