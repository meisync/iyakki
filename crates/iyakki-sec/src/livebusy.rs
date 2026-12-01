//! The one counter a live restart of the core waits for (F-SDK-762, docs/development/LIVE-RESTART.md). Anything that is half done when the program is
//! replaced would be lost or left inconsistent: a sign-in (the password check and the vault opening), the creation or deletion of an account, a password
//! change and the re-wrapping of the keys that goes with it, the reset of a vault. Each of those holds a [`Guard`] while it runs; the live restart is
//! refused ([`now`]) while any guard is held. It lives here, in the lowest crate both the accounts and the agent already use, so neither has to know the
//! other.

use std::sync::atomic::{AtomicUsize, Ordering};

static BUSY: AtomicUsize = AtomicUsize::new(0);
static TAKEN: AtomicUsize = AtomicUsize::new(0);

/// Held while a sign-in, account change or vault operation is half done.
#[must_use = "the live restart waits only while the guard is held"]
pub struct Guard(());

/// Start an operation a live restart must wait for.
pub fn hold() -> Guard {
    BUSY.fetch_add(1, Ordering::SeqCst);
    TAKEN.fetch_add(1, Ordering::SeqCst);
    Guard(())
}

impl Drop for Guard {
    fn drop(&mut self) {
        BUSY.fetch_sub(1, Ordering::SeqCst);
    }
}

/// How many such operations are running now.
pub fn count() -> usize {
    BUSY.load(Ordering::SeqCst)
}

/// How many guards were ever taken in this program (a test reads it before and after a call to see that the call held one).
pub fn taken() -> usize {
    TAKEN.load(Ordering::SeqCst)
}

/// The sentence for a refused live restart, when something is half done.
pub fn now() -> Option<String> {
    (count() > 0).then(|| "a sign-in, an account change or a vault operation is half done: try again in a moment".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The counter is one static: one test walks it in order.
    #[test]
    fn a_held_guard_is_seen_until_it_drops_and_guards_nest() {
        let base = count();
        assert_eq!(now().is_some(), base > 0);
        let a = hold();
        let b = hold();
        assert_eq!(count(), base + 2);
        assert!(now().unwrap().contains("half done"));
        drop(a);
        assert_eq!(count(), base + 1);
        drop(b);
        assert_eq!(count(), base);
    }
}
