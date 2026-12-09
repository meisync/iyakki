use super::*;

#[test]
fn test_validate_claude_invalid_model() {
    let mut cfg = AgentsCfg::default();
    cfg.claude.model = "invalid model".to_string();
    let err = cfg.validate().unwrap_err();
    assert!(err.contains("Claude Code: a model id has no spaces or shell characters"));
}

#[test]
fn test_validate_copilot_invalid_model() {
    let mut cfg = AgentsCfg::default();
    cfg.copilot.model = "invalid model".to_string();
    let err = cfg.validate().unwrap_err();
    assert!(err.contains("GitHub Copilot: a model id has no spaces or shell characters"));
}





#[test]
fn test_validate_claude_invalid_keyref() {
    let mut cfg = AgentsCfg::default();
    cfg.claude.key_ref = "not_vault".to_string();
    let err = cfg.validate().unwrap_err();
    assert!(err.contains("Claude Code: the API key must come from the vault (vault:NAME)"));
}

#[test]
fn test_validate_copilot_invalid_keyref() {
    let mut cfg = AgentsCfg::default();
    cfg.copilot.key_ref = "not_vault".to_string();
    let err = cfg.validate().unwrap_err();
    assert!(err.contains("GitHub Copilot: the API key must come from the vault (vault:NAME)"));
}

#[test]
fn test_knows_builtin_agents() {
    let cfg = AgentsCfg::default();
    assert!(cfg.knows(CLAUDE_CODE));
    assert!(cfg.knows(COPILOT));
}


#[test]
fn test_cfg_of_builtin_agents() {
    let mut cfg = AgentsCfg::default();
    cfg.claude.allow_auto = true;
    cfg.claude.key_ref = "vault:claude".to_string();
    cfg.copilot.allow_auto = false;
    cfg.copilot.key_ref = "vault:copilot".to_string();
    let (allow_auto, key_ref) = cfg.cfg_of(CLAUDE_CODE).unwrap();
    assert_eq!(allow_auto, true);
    assert_eq!(key_ref, "vault:claude");
    let (allow_auto, key_ref) = cfg.cfg_of(COPILOT).unwrap();
    assert_eq!(allow_auto, false);
    assert_eq!(key_ref, "vault:copilot");
}


#[test]
fn test_native_pdf_output_builtin() {
    let mut cfg = AgentsCfg::default();
    cfg.claude.native_pdf_output = true;
    cfg.copilot.native_pdf_output = false;
    assert!(cfg.native_pdf_output(CLAUDE_CODE));
    assert!(!cfg.native_pdf_output(COPILOT));
}


/// F-SDK-9955a (test first): the default agent of new chats may be an account id (`claude-code@work`): it builds the agent of its kind (the run itself resolves the account), a bad label or a custom
/// command with an account is no agent.
#[test]
fn an_account_id_builds_the_agent_of_its_kind_and_a_bad_one_builds_nothing() {
    let cfg = AgentsCfg::default();
    assert_eq!(cfg.agent("claude-code@work").map(|a| a.id()), Some("claude-code".to_string()));
    assert_eq!(cfg.agent("copilot@home_2").map(|a| a.id()), Some("copilot".to_string()));
    assert!(cfg.agent("claude-code@Bad Name").is_none());
    assert!(cfg.agent("claude-code@default").is_none(), "default is the plain id");
    assert!(cfg.agent("custom:x@y").is_none());
    assert!(cfg.agent("rm@work").is_none());
}
