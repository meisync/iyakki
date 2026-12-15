//! A test that needs a tool this machine may not have (sshd, node, python3, a disk tool) must not turn into a quiet pass: `SKIP: ...` plus a green `ok` hides a gap (found by a test lane, F-CLI-06..08).
//! [`require_or_skip`] fails the test loudly when the thing is missing, unless the person running the tests said so with `IYAKKI_ALLOW_SKIP=1` (then the skip is printed in a line the gate counts: `IYAKKI-SKIP`).

/// The name of the switch that lets a test skip when its tool is missing. Set nowhere by default; the release gate never sets it.
pub const ALLOW_SKIP_VAR: &str = "IYAKKI_ALLOW_SKIP";

/// The decision, without the environment: `Ok(true)` run the test, `Ok(false)` skip it (allowed), `Err(words)` fail it.
pub fn decide(name: &str, available: bool, allow_skip: bool) -> Result<bool, String> {
    if available {
        Ok(true)
    } else if allow_skip {
        Ok(false)
    } else {
        Err(format!("{name} is not available on this machine, so this test cannot run. It is a FAILURE, not a pass: install it, or set {ALLOW_SKIP_VAR}=1 to skip knowingly"))
    }
}

/// `if !require_or_skip("sshd", have_sshd) { return; }` at the top of a test that needs `name`. Panics (fails the test) when `available` is false and `IYAKKI_ALLOW_SKIP=1` is not set;
/// with it set, prints one `IYAKKI-SKIP: name` line and returns false.
pub fn require_or_skip(name: &str, available: bool) -> bool {
    let allow = std::env::var(ALLOW_SKIP_VAR).is_ok_and(|v| v == "1");
    match decide(name, available, allow) {
        Ok(true) => true,
        Ok(false) => {
            eprintln!("IYAKKI-SKIP: {name} is not available, test skipped on purpose ({ALLOW_SKIP_VAR}=1)");
            false
        }
        Err(e) => panic!("{e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_tool_fails_unless_skipping_is_allowed() {
        assert_eq!(decide("sshd", true, false), Ok(true));
        assert_eq!(decide("sshd", true, true), Ok(true));
        assert_eq!(decide("sshd", false, true), Ok(false));
        let e = decide("sshd", false, false).unwrap_err();
        assert!(e.contains("sshd") && e.contains("FAILURE") && e.contains("IYAKKI_ALLOW_SKIP"), "{e}");
    }

    #[test]
    #[should_panic(expected = "FAILURE")]
    fn require_or_skip_panics_when_missing_and_not_allowed() {
        let _g = crate::lock("skip-env");
        let _e = crate::EnvGuard::set(&[(ALLOW_SKIP_VAR, None)]);
        require_or_skip("sshd", false);
    }

    #[test]
    fn require_or_skip_skips_quietly_only_with_the_switch() {
        let _g = crate::lock("skip-env");
        let _e = crate::EnvGuard::set(&[(ALLOW_SKIP_VAR, Some("1"))]);
        assert!(!require_or_skip("sshd", false));
        assert!(require_or_skip("sshd", true));
    }
}
