// Fixture for dist/autotest/test_mutate.py. `doubled` has a test; `untested` has none.

pub fn doubled(x: i32) -> i32 {
    if x == 0 {
        return 0;
    }
    x * 2
}

pub fn untested(x: i32) -> i32 {
    if x == 0 {
        return 1;
    }
    x + 3
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doubled_works() {
        assert_eq!(doubled(2), 4);
        assert_eq!(doubled(5), 10);
    }
}
