use super::*;

#[test]
fn test_nvidia_key_prefix() {
    assert_eq!(NVIDIA_KEY_PREFIX, "nvapi-");
}

#[test]
fn test_thinking_only_message() {
    assert_eq!(THINKING_ONLY_MESSAGE, "The model only thought and wrote no answer. Try again, lower or turn off the thinking budget in Settings -> Models, or pick another model.");
}

#[test]
fn test_valid_provider_id_valid() {
    assert!(valid_provider_id("valid-id"));
    assert!(valid_provider_id("valid_id"));
    assert!(valid_provider_id("valid123"));
    assert!(valid_provider_id("a"));
}

#[test]
fn test_valid_provider_id_invalid() {
    assert!(!valid_provider_id(""));
    assert!(!valid_provider_id("123invalid"));
    assert!(!valid_provider_id("invalid!"));
    assert!(!valid_provider_id("invalid."));
    assert!(!valid_provider_id("a".repeat(33).as_str()));
}







#[test]
fn test_provider_cfg_validate_no_key_ref() {
    let cfg = ProviderCfg {
        id: "test".into(),
        kind: Kind::Nvidia,
        base_url: None,
        key_ref: None,
        models: vec![],
        default_model: None,
        enabled: true,
        model_kinds: Default::default(),
        native_pdf_output: false,
    };
    assert!(cfg.validate().is_err());
}


#[test]
fn test_model_sees_pictures() {
    assert!(model_sees_pictures("gpt-4o"));
    assert!(model_sees_pictures("claude-3"));
    assert!(!model_sees_pictures("gpt-3.5"));
    assert!(model_sees_pictures("llava-vision"));
}

#[test]
fn test_note_vision_models() {
    note_vision_models(&["custom-vision".into()]);
    assert!(vision_models().lock().unwrap().contains("custom-vision"));
}
