//! Unit tests for the boot counter: the environment block format, the states, and the guard added to the boot menu.

use super::*;

fn menu() -> String {
    format!("set timeout=3\nmenuentry \"IYAKKI\" {{\n\tlinux /boot/bzImage\n}}\nmenuentry \"{PREV_TITLE}\" {{\n\tlinux /boot/prev/bzImage\n}}\n")
}

#[test]
fn an_environment_block_is_read_as_name_value_lines_and_comments_are_skipped() {
    let bytes = b"# GRUB Environment Block\niyakki_trial=1\n# note=ignored\nodd=a=b\n####";
    assert_eq!(parse_env(bytes), vec![("iyakki_trial".to_string(), "1".to_string()), ("odd".to_string(), "a=b".to_string())]);
}

#[test]
fn an_environment_block_is_written_as_exactly_one_kilobyte_with_hash_padding() {
    let b = format_env(&[("iyakki_trial".to_string(), "2".to_string())]).unwrap();
    assert_eq!(b.len(), 1024);
    assert!(b.starts_with(b"# GRUB Environment Block\niyakki_trial=2\n"));
    assert_eq!(*b.last().unwrap(), b'#');
}

#[test]
fn an_environment_block_that_does_not_fit_is_not_written() {
    let big = vec![("x".to_string(), "y".repeat(1100))];
    assert!(format_env(&big).is_none());
}

#[test]
fn the_variables_survive_a_write_and_a_read() {
    let vars = vec![("iyakki_trial".to_string(), "1".to_string()), ("saved_entry".to_string(), "IYAKKI".to_string())];
    let b = format_env(&vars).unwrap();
    assert_eq!(parse_env(&b), vars);
}

#[test]
fn only_one_and_two_mean_a_trial_and_anything_else_is_idle() {
    assert_eq!(state_of(Some("1")), State::Armed);
    assert_eq!(state_of(Some("2")), State::Trying);
    assert_eq!(state_of(Some("0")), State::Idle);
    assert_eq!(state_of(None), State::Idle);
    assert_eq!(state_of(Some("7")), State::Idle);
}

#[test]
fn a_menu_gets_a_guard_that_names_the_previous_version_entry_by_its_position() {
    let guarded = with_guard(&menu()).unwrap();
    assert!(has_guard(&guarded));
    assert!(guarded.contains("set default=1\n"), "{guarded}");
    let guard_at = guarded.find(BEGIN).unwrap();
    assert!(guard_at < guarded.find("menuentry \"IYAKKI\"").unwrap(), "the guard goes before the first entry");
}

#[test]
fn a_menu_without_a_previous_version_entry_gets_no_guard() {
    let plain = "menuentry \"IYAKKI\" {\n}\n";
    assert_eq!(with_guard(plain).unwrap_err(), "the boot menu has no previous-version entry to fall back to, so no boot counter is added");
}

#[test]
fn removing_the_guard_gives_back_the_menu_it_was_added_to() {
    let original = menu();
    let guarded = with_guard(&original).unwrap();
    assert_eq!(without_guard(&guarded), original);
    assert!(!has_guard(&without_guard(&guarded)));
}

#[test]
fn adding_the_guard_again_replaces_it_rather_than_stacking_a_second_one() {
    let once = with_guard(&menu()).unwrap();
    let twice = with_guard(&once).unwrap();
    assert_eq!(once, twice);
    assert_eq!(twice.matches(BEGIN).count(), 1);
}

#[test]
fn the_guard_runs_only_when_grub_has_the_module_so_a_grub_without_it_skips_the_counter_and_still_shows_the_menu() {
    // found 2026-12-02: a stick that had been updated stopped at a `grub>` prompt on a MacBook Pro ("invalid command"): load_env was called
    // without its module, and an unknown command ends the whole menu file. The counter must never be able to do that.
    let g = guard(1);
    let start = g.find("if insmod loadenv; then\n").unwrap_or_else(|| panic!("the guard asks for the module in a condition: {g}"));
    let first_use = g.find("load_env ").unwrap();
    assert!(start < first_use, "the module is asked for before load_env is used: {g}");
    assert!(g.trim_end().ends_with(&format!("fi\n{END}")), "the condition is closed before the end marker: {g}");
    // and it still comes out cleanly
    let original = menu();
    assert_eq!(without_guard(&with_guard(&original).unwrap()), original);
}
