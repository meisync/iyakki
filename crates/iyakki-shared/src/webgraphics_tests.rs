use super::*;

#[test]
fn mode_id_automatic() {
    assert_eq!(Mode::Automatic.id(), "automatic");
}

#[test]
fn mode_id_software() {
    assert_eq!(Mode::Software.id(), "software");
}

#[test]
fn mode_id_hardware() {
    assert_eq!(Mode::Hardware.id(), "hardware");
}

#[test]
fn mode_from_id_automatic() {
    assert_eq!(Mode::from_id("automatic"), Some(Mode::Automatic));
}

#[test]
fn mode_from_id_auto() {
    assert_eq!(Mode::from_id("auto"), Some(Mode::Automatic));
}

#[test]
fn mode_from_id_software() {
    assert_eq!(Mode::from_id("software"), Some(Mode::Software));
}

#[test]
fn mode_from_id_software_safe() {
    assert_eq!(Mode::from_id("software (safe)"), Some(Mode::Software));
}

#[test]
fn mode_from_id_safe() {
    assert_eq!(Mode::from_id("safe"), Some(Mode::Software));
}

#[test]
fn mode_from_id_hardware() {
    assert_eq!(Mode::from_id("hardware"), Some(Mode::Hardware));
}

#[test]
fn mode_from_id_invalid() {
    assert_eq!(Mode::from_id("invalid"), None);
}

#[test]
fn mode_label_automatic() {
    assert_eq!(Mode::Automatic.label(), "Automatic");
}

#[test]
fn mode_label_software() {
    assert_eq!(Mode::Software.label(), "Software (safe)");
}

#[test]
fn mode_label_hardware() {
    assert_eq!(Mode::Hardware.label(), "Hardware");
}

#[test]
fn mode_next_automatic() {
    assert_eq!(Mode::Automatic.next(), Mode::Software);
}

#[test]
fn mode_next_software() {
    assert_eq!(Mode::Software.next(), Mode::Hardware);
}

#[test]
fn mode_next_hardware() {
    assert_eq!(Mode::Hardware.next(), Mode::Automatic);
}
