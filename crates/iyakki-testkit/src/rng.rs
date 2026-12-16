//! Chance with a receipt (docs/development/TEST-FRAMEWORK.md, rule 5a). A test that needs "any order" or "any bytes" takes them from a
//! [`TestRng`]; the seed is in every failure message and `IYAKKI_TEST_SEED=<seed>` runs the same choices again.

/// The variable that fixes the seed of a run.
pub const SEED_VAR: &str = "IYAKKI_TEST_SEED";

/// A small deterministic generator (SplitMix64): the same seed gives the same numbers on every machine.
#[derive(Clone, Debug)]
pub struct TestRng {
    seed: u64,
    state: u64,
}

/// One step of SplitMix64 over `x` (also used to give every stress iteration a seed of its own).
pub fn mix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The seed a run starts from: `IYAKKI_TEST_SEED` (decimal or 0x hex) when set, else one made from the clock and the process id.
pub fn seed_from_env() -> (u64, bool) {
    if let Ok(s) = std::env::var(SEED_VAR) {
        let s = s.trim();
        let parsed = s.strip_prefix("0x").map(|h| u64::from_str_radix(h, 16)).unwrap_or_else(|| s.parse::<u64>());
        match parsed {
            Ok(v) => return (v, true),
            Err(_) => panic!("{SEED_VAR}={s:?} is not a number"),
        }
    }
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(0);
    (mix(t ^ ((std::process::id() as u64) << 32)), false)
}

impl TestRng {
    pub fn new(seed: u64) -> TestRng {
        TestRng { seed, state: seed }
    }
    /// The seed this generator started from (print it, or let `run` print it).
    pub fn seed(&self) -> u64 {
        self.seed
    }
    pub fn next_u64(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// A number in `lo..hi` (`lo` when the range is empty).
    pub fn range(&mut self, lo: u64, hi: u64) -> u64 {
        if hi <= lo {
            return lo;
        }
        lo + self.next_u64() % (hi - lo)
    }
    pub fn chance(&mut self, one_in: u64) -> bool {
        self.range(0, one_in.max(1)) == 0
    }
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        if items.is_empty() {
            None
        } else {
            items.get(self.range(0, items.len() as u64) as usize)
        }
    }
    /// A random order of `items` (Fisher-Yates).
    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.range(0, i as u64 + 1) as usize;
            items.swap(i, j);
        }
    }
    pub fn bytes(&mut self, n: usize) -> Vec<u8> {
        (0..n).map(|_| self.next_u64() as u8).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_seed_gives_the_same_choices_and_another_seed_gives_others() {
        let (mut a, mut b, mut c) = (TestRng::new(42), TestRng::new(42), TestRng::new(43));
        let (mut x, mut y, mut z) = ((0..20).collect::<Vec<u32>>(), (0..20).collect::<Vec<u32>>(), (0..20).collect::<Vec<u32>>());
        a.shuffle(&mut x);
        b.shuffle(&mut y);
        c.shuffle(&mut z);
        assert_eq!(x, y);
        assert_ne!(x, z);
        assert_eq!((a.bytes(8), a.seed()), (b.bytes(8), 42));
        assert!((0..100).all(|_| (5..9).contains(&a.range(5, 9))));
        assert_eq!((a.range(3, 3), a.pick::<u8>(&[])), (3, None));
        assert_ne!(mix(1), mix(2));
    }
}
