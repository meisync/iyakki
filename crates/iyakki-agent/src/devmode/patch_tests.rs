//! Unit tests for the hot patch rules: digests, path reach, file modes, the manifest checks and the step vocabulary.

use super::*;

fn manifest() -> Manifest {
    Manifest {
        format: FORMAT,
        id: "fix-1".into(),
        title: "Fix".into(),
        description: String::new(),
        created: String::new(),
        base: "*".into(),
        obsolete_from: None,
        ops: vec![],
        pre: vec![],
        post: vec![],
        layer: None,
    }
}

#[test]
fn the_digest_of_nothing_is_the_known_sha256_value() {
    assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
}

#[test]
fn the_digest_of_abc_is_the_known_sha256_value() {
    assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
}

#[test]
fn a_digest_is_sixty_four_lowercase_hex_characters() {
    let d = sha256_hex(b"x");
    assert_eq!(d.len(), 64);
    assert!(is_sha(&d));
    assert_eq!(d, d.to_lowercase());
}

#[test]
fn a_sha_is_exactly_sixty_four_hex_digits() {
    assert!(is_sha(&"a".repeat(64)));
    assert!(is_sha(&"F".repeat(64)));
    assert!(!is_sha(&"a".repeat(63)));
    assert!(!is_sha(&"a".repeat(65)));
    assert!(!is_sha(&"g".repeat(64)));
}

#[test]
fn a_prefix_matches_itself_and_its_children_only() {
    assert!(under("/usr/bin", "/usr/bin"));
    assert!(under("/usr/bin/ls", "/usr/bin"));
    assert!(under("/usr/bin/ls", "/usr/bin/"));
    assert!(!under("/usr/binx", "/usr/bin"));
}

#[test]
fn a_file_without_a_mode_is_0644_and_a_symlink_is_0777() {
    assert_eq!(parse_mode(&None, Kind::File), Ok(0o644));
    assert_eq!(parse_mode(&None, Kind::Symlink), Ok(0o777));
}

#[test]
fn a_mode_is_read_as_octal_with_or_without_the_0o_prefix() {
    assert_eq!(parse_mode(&Some("755".to_string()), Kind::File), Ok(0o755));
    assert_eq!(parse_mode(&Some("0o600".to_string()), Kind::File), Ok(0o600));
}

#[test]
fn a_symlink_ignores_the_mode_it_is_given() {
    assert_eq!(parse_mode(&Some("600".to_string()), Kind::Symlink), Ok(0o777));
}

#[test]
fn a_mode_that_is_not_octal_is_refused() {
    assert_eq!(parse_mode(&Some("8".to_string()), Kind::File), Err("mode \"8\" is not octal".to_string()));
}

#[test]
fn a_mode_above_7777_is_out_of_range() {
    assert_eq!(parse_mode(&Some("10000".to_string()), Kind::File), Err("mode 10000 is out of range".to_string()));
}

#[test]
fn files_under_the_normal_system_places_are_normal_reach() {
    assert_eq!(path_reach("/usr/bin/foo-1.0"), Ok(Reach::Normal));
    assert_eq!(path_reach("/etc/asound.conf"), Ok(Reach::Normal));
    assert_eq!(path_reach("/opt/app/bin/run"), Ok(Reach::Normal));
}

#[test]
fn other_system_paths_need_the_wide_reach() {
    assert_eq!(path_reach("/etc/hosts"), Ok(Reach::Wide));
    assert_eq!(path_reach("/usr/binx/y"), Ok(Reach::Wide));
}

#[test]
fn the_init_and_module_paths_need_a_reboot() {
    assert_eq!(path_reach("/init"), Ok(Reach::Reboot));
    assert_eq!(path_reach("/lib/modules/6.1/x.ko"), Ok(Reach::Reboot));
}

#[test]
fn a_relative_path_or_one_ending_in_a_slash_is_not_a_file_path() {
    assert_eq!(path_reach("usr/bin/x"), Err("\"usr/bin/x\" is not an absolute file path".to_string()));
    assert_eq!(path_reach("/usr/bin/"), Err("\"/usr/bin/\" is not an absolute file path".to_string()));
}

#[test]
fn a_dot_dot_component_is_not_a_plain_name() {
    assert_eq!(
        path_reach("/usr/bin/.."),
        Err("\"/usr/bin/..\" has a component that is not a plain name (letters, digits, . _ - + ~ @)".to_string())
    );
}

#[test]
fn a_path_deeper_than_twelve_components_is_refused() {
    let r = path_reach("/usr/a/b/c/d/e/f/g/h/i/j/k/l");
    assert!(matches!(&r, Err(e) if e.starts_with("\"/usr/a/b/c/d/e/f/g/h/i/j/k/l\" has a component")));
}

#[test]
fn the_boot_home_and_account_files_are_never_patched() {
    assert_eq!(
        path_reach("/boot/grub/grub.cfg"),
        Err("/boot/grub/grub.cfg is never patched (boot partition, data volume, accounts, keys, user files)".to_string())
    );
    assert_eq!(
        path_reach("/home/pat/notes.txt"),
        Err("/home/pat/notes.txt is never patched (boot partition, data volume, accounts, keys, user files)".to_string())
    );
    assert_eq!(
        path_reach("/etc/passwd"),
        Err("/etc/passwd is never patched (boot partition, data volume, accounts, keys, user files)".to_string())
    );
}

#[test]
fn a_ssh_folder_or_a_pem_file_is_refused_as_a_secret() {
    assert_eq!(path_reach("/usr/share/x/.ssh/config"), Err("/usr/share/x/.ssh/config looks like a secret or a key: never patched".to_string()));
    assert_eq!(path_reach("/usr/lib/app/cert.pem"), Err("/usr/lib/app/cert.pem looks like a secret or a key: never patched".to_string()));
}

#[test]
fn a_manifest_of_another_format_is_refused() {
    let mut m = manifest();
    m.format = 2;
    assert_eq!(check_manifest(&m, false), Err("patch format 2 is not understood (this device reads format 1)".to_string()));
}

#[test]
fn a_manifest_id_with_a_space_is_refused() {
    let mut m = manifest();
    m.id = "bad id".into();
    assert_eq!(check_manifest(&m, false), Err("the patch id must be 1 to 64 letters, digits, . _ -".to_string()));
}

#[test]
fn a_manifest_without_a_title_is_refused() {
    let mut m = manifest();
    m.title = String::new();
    assert_eq!(check_manifest(&m, false), Err("the title is missing or too long".to_string()));
}

#[test]
fn a_manifest_base_must_be_star_current_or_an_id() {
    let mut m = manifest();
    m.base = "x y".into();
    assert_eq!(check_manifest(&m, false), Err("base: * (any root), current, or a root id".to_string()));
}

#[test]
fn a_manifest_with_no_files_is_refused() {
    assert_eq!(check_manifest(&manifest(), false), Err("a patch carries 1 to 200 files".to_string()));
}

#[test]
fn only_the_listed_services_can_be_restarted_by_a_patch() {
    assert_eq!(check_step(&Step::RestartService { name: "sshd".into() }, false), Ok(()));
    let e = check_step(&Step::RestartService { name: "nginx".into() }, false).unwrap_err();
    assert!(e.starts_with("service \"nginx\" cannot be restarted by a patch (allowed: sshd, wpa_supplicant"));
    assert!(e.ends_with("chronyd, pipewire)"));
}

#[test]
fn a_shell_step_needs_the_wide_reach() {
    let s = Step::Shell { cmd: "ls".into() };
    assert_eq!(check_step(&s, false), Err("a shell step (\"ls\") needs the shell scope and its approval on the device".to_string()));
    assert_eq!(check_step(&s, true), Ok(()));
}

#[test]
fn an_empty_shell_step_or_one_with_a_nul_is_refused() {
    assert_eq!(check_step(&Step::Shell { cmd: String::new() }, true), Err("the shell step is empty or too long".to_string()));
    assert_eq!(check_step(&Step::Shell { cmd: "a\0b".into() }, true), Err("the shell step is empty or too long".to_string()));
}

#[test]
fn a_remount_is_checked_by_its_path() {
    assert_eq!(check_step(&Step::Remount { path: "/usr/lib/".into(), rw: true }, false), Ok(()));
    assert_eq!(
        check_step(&Step::Remount { path: "/proc".into(), rw: false }, false),
        Err("remount: /proc/x is never patched (boot partition, data volume, accounts, keys, user files)".to_string())
    );
}

#[test]
fn drop_caches_and_sync_are_always_allowed() {
    assert_eq!(check_step(&Step::DropCaches, false), Ok(()));
    assert_eq!(check_step(&Step::Sync, false), Ok(()));
}
