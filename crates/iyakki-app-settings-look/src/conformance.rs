//! The conformance contract of the DESKTOP WIDGETS port (owner plan "test to beta", lever 2): ONE body of test that states what a person sees on the Desktop widgets page, run
//! against `MemWidgets` here and against `RealWidgets` (the person's file and vault) in `iyakki-apps`. The harness and its rules are in `iyakki_ui_sdk::conformance`.
//! Promises: everything is off until the person turns it on; the stock bar (which sends the watch list to a third party) is refused in words until the person has said yes, and taking
//! the yes back switches it off; the watch list is cleaned (upper case, no repeats) and a bad one is refused and changes nothing; a key that is not letters and digits is refused
//! in words without repeating it; a good key goes to the vault under the one name and the page shows only that one is stored; forgetting removes it. When the person's vault is
//! locked the port says so and refuses the key; the contract returns whether the key steps ran, so the caller can say what was and was not covered.
//! HOW to remove: delete this file, its `mod` line, the `conformance` feature and the dev-dependency.

use crate::ports::{KeyState, Secret, WidgetsPort, MAX_WATCH};
use iyakki_ui_sdk::conformance::assert_sentence;

/// Run the contract. Returns `true` when the key steps (store, show, forget) ran, `false` when the person's vault was locked and the port refused in words instead.
pub fn widgets_contract(p: &mut dyn WidgetsPort) -> bool {
    // off by default; the card says who gets what
    let s = p.state();
    assert!(!s.widgets && !s.stock_bar && s.consent.is_none(), "everything is off until the person turns it on: {s:?}");
    assert!(!s.symbols.is_empty() && s.symbols.len() <= MAX_WATCH, "a watch list is there to start with, not too long");
    assert!(s.card.to_lowercase().contains("finnhub"), "the consent card names who gets the symbols: {:?}", s.card);

    // the board
    assert!(!p.set_widgets(true).expect("switch the board on").is_empty(), "the port says what it did");
    assert!(p.state().widgets, "the board is on");
    p.set_widgets(false).expect("switch the board off");
    assert!(!p.state().widgets, "the board is off again");

    // the stock bar needs the person's yes
    assert_sentence("the stock bar without a yes", &p.set_stock_bar(true).expect_err("refused without the yes"));
    assert!(!p.state().stock_bar, "a refused switch changes nothing");
    p.give_consent().expect("the person says yes");
    assert!(p.state().consent.is_some(), "the yes is kept with its day");
    p.set_stock_bar(true).expect("the bar goes on after the yes");
    assert!(p.state().stock_bar, "the bar is on");
    p.revoke_consent().expect("the person takes the yes back");
    let s = p.state();
    assert!(s.consent.is_none() && !s.stock_bar, "taking the yes back switches the bar off");
    assert_sentence("the stock bar after the yes was taken back", &p.set_stock_bar(true).expect_err("refused again"));

    // the watch list: cleaned, and a bad one changes nothing
    p.set_symbols(&["aapl".into(), " msft ".into(), "AAPL".into()]).expect("a watch list");
    assert_eq!(p.state().symbols, ["AAPL", "MSFT"], "symbols are upper case and each is there once");
    let kept = p.state().symbols;
    assert_sentence("an empty watch list", &p.set_symbols(&[]).expect_err("empty"));
    assert_sentence("a symbol that is not one", &p.set_symbols(&["AAPL".into(), "!!".into()]).expect_err("bad symbol"));
    let many: Vec<String> = (0..=MAX_WATCH).map(|i| format!("S{i}")).collect();
    assert_sentence("too many symbols", &p.set_symbols(&many).expect_err("too many"));
    assert_eq!(p.state().symbols, kept, "a refused watch list changes nothing");

    // the key: checked first, refused in words without repeating it
    let before = p.state().key;
    for bad in ["short", "has a space in it 12345", "naïve-key-with-symbols!"] {
        let e = p.set_key(&Secret::new(bad)).expect_err("a bad key is refused");
        assert_sentence("a bad key", &e);
        assert!(!e.contains(bad), "a refusal never repeats the key: {e:?}");
    }
    assert_eq!(p.state().key, before, "a refused key changes nothing");
    let good = "AbCd1234EfGh5678";
    if before == KeyState::Locked {
        let e = p.set_key(&Secret::new(good)).expect_err("a locked vault takes no key");
        assert_sentence("a key into a locked vault", &e);
        assert!(!e.contains(good), "a refusal never repeats the key: {e:?}");
        return false;
    }
    assert_eq!(before, KeyState::Missing, "no key is stored at the start");
    assert!(!p.set_key(&Secret::new(good)).expect("a good key").contains(good), "the port never says the key back");
    assert_eq!(p.state().key, KeyState::Stored, "the page shows that one is stored");
    assert!(!format!("{:?}", p.state()).contains(good), "the state never carries the key");
    assert!(!format!("{:?}", Secret::new(good)).contains(good), "a secret does not print itself");
    p.forget_key().expect("forget the key");
    assert_eq!(p.state().key, KeyState::Missing, "forgetting removes it");
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ports::MemWidgets;

    /// The contract against the in-memory port (the real run is in `iyakki-apps`: `conformance_real`).
    #[test]
    fn the_widgets_contract_holds_for_the_in_memory_port() {
        assert!(widgets_contract(&mut MemWidgets::new()), "the in-memory vault is open, so the key steps run");
    }
}
