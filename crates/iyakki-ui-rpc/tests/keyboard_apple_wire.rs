//! The wire rules of `CoreKeyboardApple` (KI-1097 `keyboard_apple`): the Touch Bar mode the screen names is a list of zero or one number from 0 to 3.
use iyakki_ui_rpc::served_keyboard_apple::mode_from_wire;

#[test]
fn no_mode_is_none_and_a_mode_from_0_to_3_is_kept() {
    assert_eq!(mode_from_wire(vec![]), Ok(None));
    for m in 0..=3 {
        assert_eq!(mode_from_wire(vec![m]), Ok(Some(m)));
    }
}

#[test]
fn a_mode_above_3_or_more_than_one_mode_is_refused_in_words() {
    assert!(mode_from_wire(vec![4]).unwrap_err().contains("0 to 3"));
    assert!(mode_from_wire(vec![u32::MAX]).is_err());
    assert!(mode_from_wire(vec![1, 2]).unwrap_err().contains("at most one"));
}
