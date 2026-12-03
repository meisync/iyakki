use super::*;

#[test]
fn test_rocm_dropped_generation_polaris() {
    assert_eq!(rocm_dropped_generation(0x67C0), Some("Polaris"));
    assert_eq!(rocm_dropped_generation(0x67FF), Some("Polaris"));
}

#[test]
fn test_rocm_dropped_generation_hawaii() {
    assert_eq!(rocm_dropped_generation(0x67A0), Some("Hawaii"));
    assert_eq!(rocm_dropped_generation(0x67BF), Some("Hawaii"));
}

#[test]
fn test_rocm_dropped_generation_tonga() {
    assert_eq!(rocm_dropped_generation(0x6920), Some("Tonga"));
    assert_eq!(rocm_dropped_generation(0x693F), Some("Tonga"));
}

#[test]
fn test_rocm_dropped_generation_fiji() {
    assert_eq!(rocm_dropped_generation(0x7300), Some("Fiji"));
}

#[test]
fn test_rocm_dropped_generation_bonaire_oland() {
    assert_eq!(rocm_dropped_generation(0x6640), Some("Bonaire and Oland"));
    assert_eq!(rocm_dropped_generation(0x663F), Some("Bonaire and Oland"));
}

#[test]
fn test_rocm_dropped_generation_tahiti_pitcairn() {
    assert_eq!(rocm_dropped_generation(0x6780), Some("Tahiti and Pitcairn"));
    assert_eq!(rocm_dropped_generation(0x679F), Some("Tahiti and Pitcairn"));
}

#[test]
fn test_rocm_dropped_generation_none() {
    assert_eq!(rocm_dropped_generation(0x1234), None);
}








#[test]
fn test_pins_is_pinned_valid() {
    assert!(Pins::is_pinned("docker.io/rocm/rocm-terminal@sha256:72b323c5d56c511ea75f7353d0fee04e637390dd4874d414020284627a658014"));
}

#[test]
fn test_pins_is_pinned_invalid_digest() {
    assert!(!Pins::is_pinned("docker.io/rocm/rocm-terminal@sha256:invalid"));
}

#[test]
fn test_pins_is_pinned_whitespace() {
    assert!(!Pins::is_pinned("docker.io/rocm/rocm-terminal@sha256:72b323c5d56c511ea75f7353d0fee04e637390dd4874d414020284627a658014 "));
}

#[test]
fn test_pins_is_pinned_quotes() {
    assert!(!Pins::is_pinned("docker.io/rocm/rocm-terminal@sha256:72b323c5d56c511ea75f7353d0fee04e637390dd4874d414020284627a658014\""));
}

#[test]
fn test_pins_check_success() {
    let pins = Pins {
        plugin: PLUGIN_IMAGE.into(),
        smoke: SMOKE_IMAGE.into(),
        ollama: OLLAMA_IMAGE.into(),
    };
    assert!(pins.check().is_ok());
}

#[test]
fn test_pins_check_missing_plugin() {
    let pins = Pins {
        plugin: "not-pinned".into(),
        smoke: SMOKE_IMAGE.into(),
        ollama: OLLAMA_IMAGE.into(),
    };
    let err = pins.check().unwrap_err();
    assert!(err.contains("AMD's device plugin"));
    assert!(err.contains("must be pinned by digest"));
}

#[test]
fn test_pins_check_missing_smoke() {
    let pins = Pins {
        plugin: PLUGIN_IMAGE.into(),
        smoke: "not-pinned".into(),
        ollama: OLLAMA_IMAGE.into(),
    };
    let err = pins.check().unwrap_err();
    assert!(err.contains("the ROCm test image"));
    assert!(err.contains("must be pinned by digest"));
}

#[test]
fn test_pins_ollama_image_none() {
    let pins = Pins {
        plugin: PLUGIN_IMAGE.into(),
        smoke: SMOKE_IMAGE.into(),
        ollama: "not-pinned".into(),
    };
    assert!(pins.ollama_image().is_none());
}
