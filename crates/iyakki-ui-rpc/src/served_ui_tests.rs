use super::*;

#[test]
fn the_served_and_the_quiet_lists_do_not_overlap_and_every_quiet_one_has_a_reason() {
    for (name, why) in QUIET {
        assert!(!SERVED.contains(name), "{name} is both served and quiet");
        assert!(why.len() > 30, "{name}: a reason is a sentence");
    }
    let mut all: Vec<&str> = SERVED.iter().copied().chain(QUIET.iter().map(|q| q.0)).collect();
    all.sort_unstable();
    let n = all.len();
    all.dedup();
    assert_eq!(n, all.len(), "a facet is listed twice");
}
