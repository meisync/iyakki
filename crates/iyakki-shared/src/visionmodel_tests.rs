use super::*;

#[test]
fn place_describe_local() {
    assert_eq!(Place::Local.describe("localhost"), "on this computer");
}

#[test]
fn place_describe_network() {
    assert_eq!(Place::Network.describe("192.0.2.1"), "on another computer on your network (192.0.2.1)");
}

#[test]
fn place_describe_cloud() {
    assert_eq!(Place::Cloud.describe("api.example.com"), "a CLOUD service (api.example.com)");
}

#[test]
fn pick_choice() {
    let pick = Pick {
        provider: "llama".into(),
        model: "llama3.2-vision".into(),
        place: Place::Local,
        host: "localhost".into(),
        how: How::Own,
    };
    let choice = pick.choice();
    assert_eq!(choice.provider, "llama");
    assert_eq!(choice.model, "llama3.2-vision");
}

#[test]
fn pick_line_own() {
    let pick = Pick {
        provider: "qwen".into(),
        model: "qwen2.5-vl-7b".into(),
        place: Place::Local,
        host: "localhost".into(),
        how: How::Own,
    };
    assert_eq!(pick.line(), "Using qwen2.5-vl-7b on qwen: on this computer.");
}

#[test]
fn pick_line_setting() {
    let pick = Pick {
        provider: "qwen".into(),
        model: "qwen2.5-vl-7b".into(),
        place: Place::Network,
        host: "192.0.2.1".into(),
        how: How::Setting,
    };
    assert_eq!(pick.line(), "Using qwen2.5-vl-7b on qwen: on another computer on your network (192.0.2.1) (your Vision model setting).");
}

#[test]
fn pick_line_chat() {
    let pick = Pick {
        provider: "gemma".into(),
        model: "gemma-2-2b-it".into(),
        place: Place::Cloud,
        host: "api.gemma.com".into(),
        how: How::Chat,
    };
    assert_eq!(pick.line(), "Using gemma-2-2b-it on gemma: a CLOUD service (api.gemma.com) (the chat model).");
}

#[test]
fn pick_line_auto() {
    let pick = Pick {
        provider: "llama".into(),
        model: "llama3.2-vision".into(),
        place: Place::Network,
        host: "192.0.2.1".into(),
        how: How::Auto,
    };
    assert_eq!(pick.line(), "Using llama3.2-vision on llama: on another computer on your network (192.0.2.1) (picked automatically).");
}

#[test]
fn vision_error_message_none_found() {
    let err = VisionError::NoneFound("No models found".into());
    assert_eq!(err.message(), "No models found");
}

#[test]
fn vision_error_message_cloud_only() {
    let err = VisionError::CloudOnly("Only cloud models available".into());
    assert_eq!(err.message(), "Only cloud models available");
}

#[test]
fn cand_group_labelled_qwen() {
    let cand = Cand {
        provider: "qwen".into(),
        model: "Qwen3.5-4B-MTP-GGUF".into(),
        place: Place::Local,
        host: "localhost".into(),
        labelled: true,
        size_gb: Some(4.0),
        loaded: false,
    };
    assert_eq!(cand.group(), 0);
}

#[test]
fn cand_group_labelled_other() {
    let cand = Cand {
        provider: "gemma".into(),
        model: "gemma-2-2b-it".into(),
        place: Place::Network,
        host: "192.0.2.1".into(),
        labelled: true,
        size_gb: Some(2.0),
        loaded: false,
    };
    assert_eq!(cand.group(), 1);
}

#[test]
fn cand_group_unlabelled_qwen() {
    let cand = Cand {
        provider: "qwen".into(),
        model: "Qwen3.5-4B-MTP-GGUF".into(),
        place: Place::Cloud,
        host: "api.qwen.com".into(),
        labelled: false,
        size_gb: Some(4.0),
        loaded: false,
    };
    assert_eq!(cand.group(), 2);
}

#[test]
fn cand_group_unlabelled_other() {
    let cand = Cand {
        provider: "llama".into(),
        model: "llama3.2-vision".into(),
        place: Place::Local,
        host: "localhost".into(),
        labelled: false,
        size_gb: Some(1.0),
        loaded: false,
    };
    assert_eq!(cand.group(), 3);
}

#[test]
fn cand_label() {
    let cand = Cand {
        provider: "qwen".into(),
        model: "qwen2.5-vl-7b".into(),
        place: Place::Network,
        host: "192.0.2.1".into(),
        labelled: true,
        size_gb: Some(7.0),
        loaded: true,
    };
    assert_eq!(cand.label(), "qwen/qwen2.5-vl-7b  (on another computer on your network (192.0.2.1))");
}
