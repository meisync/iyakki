use super::*;
use std::time::Duration;

#[test]
fn the_generator_is_xorshift_star_from_the_seed_mixed_with_a_constant() {
    // computed by hand from the constants in Rng::new and Rng::next
    let mut r = Rng::new(1);
    assert_eq!(r.next(), 3_349_859_175_240_880_962);
    assert_eq!(r.next(), 4_307_174_814_478_321_422);
}

#[test]
fn the_same_seed_gives_the_same_sequence() {
    let mut a = Rng::new(99);
    let mut b = Rng::new(99);
    let xs: Vec<u64> = (0..8).map(|_| a.next()).collect();
    let ys: Vec<u64> = (0..8).map(|_| b.next()).collect();
    assert_eq!(xs, ys);
}

#[test]
fn different_seeds_start_differently() {
    assert_ne!(Rng::new(1).next(), Rng::new(2).next());
}

#[test]
fn below_stays_under_the_bound_and_zero_bound_gives_zero() {
    let mut r = Rng::new(5);
    assert!((0..500).all(|_| r.below(7) < 7));
    assert_eq!(r.below(0), 0);
    assert_eq!(Rng::new(1).below(7), 2, "first draw 3349859175240880962 mod 7");
}

#[test]
fn chance_of_one_in_one_is_always_true() {
    let mut r = Rng::new(3);
    assert!((0..100).all(|_| r.chance(1)));
}

#[test]
fn pick_returns_one_of_the_items() {
    let items = ["alpha", "beta", "gamma"];
    let mut r = Rng::new(11);
    for _ in 0..50 {
        assert!(items.contains(r.pick(&items)));
    }
}

#[test]
fn a_mutation_is_repeatable_for_the_same_seed_and_input() {
    let base = b"GET / HTTP/1.1\r\nHost: x\r\n\r\n";
    let a = mutate(&mut Rng::new(3), base);
    let b = mutate(&mut Rng::new(3), base);
    assert_eq!(a, b);
}

#[test]
fn mutation_changes_the_input_for_some_seeds() {
    let base = b"hello world";
    assert!((1..=20).any(|s| mutate(&mut Rng::new(s), base) != base.to_vec()));
}

#[test]
fn mutating_nothing_does_not_panic_and_is_repeatable() {
    for s in 0..50 {
        assert_eq!(mutate(&mut Rng::new(s), &[]), mutate(&mut Rng::new(s), &[]));
    }
}

#[test]
fn a_mutation_can_truncate_to_empty() {
    // the truncate arm (case 2) with a bound of zero: some seed must reach it on a short input
    assert!((0..200).any(|s| mutate(&mut Rng::new(s), b"ab").is_empty()));
}

#[test]
fn the_run_visits_every_prefix_and_every_special_byte_then_the_seeded_cases() {
    let mut seen: Vec<Vec<u8>> = Vec::new();
    let n = run("unit", 1, &[vec![1, 2, 3]], 5, Duration::from_secs(3600), i64::MAX, |i| seen.push(i.to_vec()));
    // 4 prefixes (length 0 to 3), 3 positions x 4 values, then the seeded cases
    assert_eq!(n, 4 + 12 + cases(5));
    assert_eq!(seen.len(), n);
    assert_eq!(seen[0], Vec::<u8>::new());
    assert!(seen.contains(&vec![1, 2]));
    assert!(seen.contains(&vec![0x00, 2, 3]));
    assert!(seen.contains(&vec![0xff, 2, 3]));
    assert!(seen.contains(&vec![1, 0x7f, 3]));
    assert!(seen.contains(&vec![1, 2, 0x80]));
}

#[test]
fn a_run_over_a_corpus_of_two_samples_counts_both_sets_of_cuts_and_flips() {
    let corpus = vec![vec![1u8, 2], vec![3u8, 4, 5]];
    let mut seen: Vec<Vec<u8>> = Vec::new();
    let n = run("unit2", 2, &corpus, 0, Duration::from_secs(3600), i64::MAX, |i| seen.push(i.to_vec()));
    // sample 0: 3 cuts + 2 x 4 flips; sample 1: 4 cuts + 3 x 4 flips; no seeded cases
    assert_eq!(n, (3 + 8) + (4 + 12) + cases(0));
    assert_eq!(seen.len(), n);
}

#[test]
fn the_meter_counts_bytes_allocated_on_this_thread() {
    let before = live();
    let v: Vec<u8> = Vec::with_capacity(8192);
    std::hint::black_box(&v);
    assert_eq!(live() - before, 8192);
    drop(v);
    assert_eq!(live(), before);
}

#[test]
fn the_peak_is_measured_from_the_last_reset() {
    reset_peak();
    let start = live();
    let v: Vec<u8> = Vec::with_capacity(4096);
    std::hint::black_box(&v);
    assert_eq!(peak_above_start(start), 4096);
    drop(v);
    assert_eq!(peak_above_start(start), 4096, "the peak stays after the memory is freed");
}
