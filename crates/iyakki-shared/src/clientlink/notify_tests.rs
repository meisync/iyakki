use super::*;
use std::os::unix::fs::PermissionsExt;

fn dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-notify-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_device_is_not_muted_until_somebody_mutes_it_and_a_mute_is_per_device_and_reversible() {
    let d = dir("basic");
    assert!(!muted(&d, "d1"), "the default: allowed (the phone still has to opt in on its own side)");
    set_muted(&d, "d1", true).unwrap();
    assert!(muted(&d, "d1") && !muted(&d, "d2"));
    set_muted(&d, "d1", true).unwrap();
    assert_eq!(read(&d), vec!["d1".to_string()], "no duplicates");
    set_muted(&d, "d2", true).unwrap();
    set_muted(&d, "d1", false).unwrap();
    assert!(!muted(&d, "d1") && muted(&d, "d2"));
}

#[test]
fn the_file_holds_device_numbers_only_and_is_private_and_a_bad_number_is_refused() {
    let d = dir("file");
    set_muted(&d, "dev-1_x", true).unwrap();
    let path = d.join("client/notify-muted.json");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), r#"["dev-1_x"]"#);
    assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
    for bad in ["", "a b", "../x", "d\n1", &"x".repeat(65)] {
        assert!(set_muted(&d, bad, true).is_err(), "{bad:?}");
    }
    assert_eq!(read(&d).len(), 1);
}

#[test]
fn a_damaged_file_means_nobody_is_muted_and_the_list_is_bounded() {
    let d = dir("bad");
    std::fs::create_dir_all(d.join("client")).unwrap();
    std::fs::write(d.join("client/notify-muted.json"), "not json").unwrap();
    assert!(!muted(&d, "d1"));
    for i in 0..300 {
        set_muted(&d, &format!("d{i}"), true).unwrap();
    }
    assert_eq!(read(&d).len(), 256);
    assert!(muted(&d, "d299") && !muted(&d, "d0"), "the oldest falls off first");
}
