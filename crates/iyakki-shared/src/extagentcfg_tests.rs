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

