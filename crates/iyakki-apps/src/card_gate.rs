//! R-2 (D-BETA-R2, D-SECR-2): who may answer ALLOW on an in-app approval card (the chat tool card, the Agents-pane card, the WASM tile card).
//!
//! ALLOW (and "allow for this session", "remember") is the person's own press at this machine's screen. A key or tap that another route
//! sent is refused with a plain sentence and one audit line (names and numbers only): `dev input` / `dev click`, a resume-ticket session
//! and a fleet master's screen input. The shell runs those three inside `iyakki_core_api::broker::synthetic_input`, the same marker the core's
//! own `denied (no_card)` gate reads, so this adds no second mechanism: the card asks [`allow_refusal`] where it decides. DENY, pause and stop
//! are never asked here: they are accepted from anywhere.
//!
//! The one exception is the person's own "Trusted dev computer" switch (OS development level, turned on at the screen, shown by the DEV
//! badge, audited): while a paired computer at that level sends the press, the shell wraps it in [`with_os_trust`] and the card is answered
//! as before. The signed-in person's own web session (8443) calls `Shell::handle` like the screen and is not changed (R-16, KI-7500).
use std::cell::{Cell, RefCell};

/// The sentence a refused ALLOW shows.
pub const NEEDS_SCREEN: &str = "This needs your answer on the screen.";

thread_local! {
    static OS_TRUST: Cell<bool> = const { Cell::new(false) };
    static REFUSED: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Run `handle` (the key or tap a paired computer sent) with the computer's trust level known: `true` means the person turned "Trusted dev
/// computer" on for it, so it may answer cards.
pub fn with_os_trust<R>(os_level: bool, handle: impl FnOnce() -> R) -> R {
    let before = OS_TRUST.with(|c| c.replace(os_level));
    let r = handle();
    OS_TRUST.with(|c| c.set(before));
    r
}

/// For an ALLOW of `card` (a short name: `chat`, `agents`, `tile`): `None` when it may go ahead, otherwise the sentence to show. A refusal is
/// kept for the shell's audit line ([`take_refusals`]); it is never silent.
pub fn allow_refusal(card: &str) -> Option<&'static str> {
    if !iyakki_core_api::broker::is_paired_computer_input() || OS_TRUST.with(|c| c.get()) {
        return None;
    }
    let by = iyakki_core_api::guarded::press_in_dispatch().flatten().unwrap_or_else(|| "a remote session".to_string());
    REFUSED.with(|r| r.borrow_mut().push(format!("{card} card: allow refused, sent by {by}; it needs a press at the screen")));
    Some(NEEDS_SCREEN)
}

/// The audit lines of the refusals since the last call (the shell writes them after the event).
pub fn take_refusals() -> Vec<String> {
    REFUSED.with(|r| std::mem::take(&mut *r.borrow_mut()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_core_api::{broker::synthetic_input, guarded::GestureCard};

    #[test]
    fn a_screen_press_is_allowed_and_a_synthetic_one_is_refused_unless_the_switch_is_on() {
        assert_eq!(allow_refusal("chat"), None, "no marker: the person's own press or the signed-in web session");
        assert_eq!(synthetic_input(|| allow_refusal("chat")), Some(NEEDS_SCREEN));
        assert_eq!(synthetic_input(|| with_os_trust(true, || allow_refusal("chat"))), None, "the switch is on");
        assert_eq!(synthetic_input(|| with_os_trust(false, || allow_refusal("chat"))), Some(NEEDS_SCREEN));
        let lines = take_refusals();
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].contains("a remote session") && take_refusals().is_empty());
        let card = GestureCard::new(std::time::Duration::from_secs(1));
        assert_eq!(card.dispatch(|| allow_refusal("tile")), None, "a press inside the screen's own dispatch");
        assert_eq!(synthetic_input(|| card.dispatch_trusted("laptop", || allow_refusal("tile"))), Some(NEEDS_SCREEN));
        assert!(take_refusals()[0].contains("sent by laptop"));
    }
}
