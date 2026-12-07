//! The instance's book of open offers: one use, expiry, cancel, the limit, and that no token is kept.
use iyakki_mobile_pair::book::*;

const T1: [u8; 32] = [1; 32];
const T2: [u8; 32] = [2; 32];

#[test]
fn a_token_pairs_once_and_only_before_it_runs_out() {
    let mut b = OfferBook::new();
    let (_, expires) = b.issue(&T1, "admin", 1_000, 300).unwrap();
    assert_eq!(expires, 1_300);
    assert_eq!(b.open(1_000), 1);
    assert_eq!(b.redeem(&T2, 1_001), Err(BookError::Unknown));
    assert_eq!(b.redeem(&T1, 1_001), Ok("admin".to_string()));
    assert_eq!(b.redeem(&T1, 1_002), Err(BookError::Used), "a second phone with a photo of the code gets nothing");
    assert_eq!(b.open(1_002), 0);
    b.issue(&T2, "admin", 2_000, 300).unwrap();
    assert_eq!(b.redeem(&T2, 2_299).is_ok(), true);
    let mut b = OfferBook::new();
    b.issue(&T1, "admin", 1_000, 300).unwrap();
    assert_eq!(b.open(1_300), 0);
    assert_eq!(b.redeem(&T1, 1_300), Err(BookError::Expired));
    assert_eq!(b.redeem(&T1, 1_301), Err(BookError::Expired), "still the true reason a little later");
    // long after, the entry is forgotten
    b.issue(&T2, "admin", 99_000, 300).unwrap();
    assert_eq!(b.redeem(&T1, 99_001), Err(BookError::Unknown));
}

#[test]
fn an_open_offer_can_be_taken_back() {
    let mut b = OfferBook::new();
    let (id1, _) = b.issue(&T1, "admin", 1_000, 300).unwrap();
    let (id2, _) = b.issue(&T2, "maya", 1_000, 300).unwrap();
    assert_ne!(id1, id2);
    assert_eq!(b.list(1_000), [(id1, "admin".to_string(), 1_300), (id2, "maya".to_string(), 1_300)]);
    assert!(b.cancel(id1, 1_010));
    assert!(!b.cancel(id1, 1_011), "already cancelled");
    assert_eq!(b.redeem(&T1, 1_012), Err(BookError::Cancelled));
    assert_eq!(b.list(1_012).len(), 1);
    assert_eq!(b.redeem(&T2, 1_013), Ok("maya".to_string()));
    assert!(!b.cancel(id2, 1_014), "a used offer cannot be taken back; the device is revoked instead");
    assert!(!b.cancel(OfferId([9; 8]), 1_014));
    // the switch goes off: every open offer is cancelled at once
    let mut b = OfferBook::new();
    for i in 0..3u8 {
        b.issue(&[i; 32], "admin", 1_000, 300).unwrap();
    }
    b.redeem(&[0; 32], 1_001).unwrap();
    assert_eq!(b.cancel_all(1_002), 2);
    assert_eq!(b.open(1_002), 0);
    assert_eq!(b.redeem(&[1; 32], 1_003), Err(BookError::Cancelled));
}

#[test]
fn the_number_of_open_offers_and_their_life_are_bounded() {
    let mut b = OfferBook::new();
    for i in 0..MAX_OPEN as u8 {
        b.issue(&[i; 32], "admin", 1_000, 300).unwrap();
    }
    assert_eq!(b.issue(&[200; 32], "admin", 1_000, 300), Err(BookError::TooManyOpen));
    assert_eq!(b.issue(&[0; 32], "admin", 1_000, 300), Err(BookError::Duplicate));
    // one is used: there is room again
    b.redeem(&[0; 32], 1_001).unwrap();
    assert!(b.issue(&[200; 32], "admin", 1_002, 300).is_ok());
    // all run out: room again without anybody cleaning up
    assert!(b.issue(&[201; 32], "admin", 5_000, 300).is_ok());
    assert_eq!(b.open(5_000), 1);
    // the life is clamped at both ends
    let mut b = OfferBook::new();
    assert_eq!(b.issue(&T1, "admin", 1_000, 0).unwrap().1, 1_000 + TTL_MIN);
    assert_eq!(b.issue(&T2, "admin", 1_000, 1_000_000).unwrap().1, 1_000 + TTL_MAX);
    // a book that is used for a long time does not grow
    let mut b = OfferBook::new();
    for i in 0..5_000u32 {
        let mut t = [0u8; 32];
        t[..4].copy_from_slice(&i.to_be_bytes());
        b.issue(&t, "admin", 1_000 + i as u64, 30).unwrap();
        b.redeem(&t, 1_000 + i as u64).unwrap();
    }
    assert!(format!("{b:?}").matches("Row").count() <= 64);
}

#[test]
fn the_book_keeps_no_token_and_cleans_the_makers_name() {
    let mut b = OfferBook::new();
    let token: [u8; 32] = core::array::from_fn(|i| 100 + i as u8);
    b.issue(&token, "ad\nmin\u{7}", 1_000, 300).unwrap();
    let shown = format!("{b:?}");
    assert!(!shown.contains("100, 101, 102, 103"), "the token is in the book: {shown}");
    assert_eq!(b.list(1_000)[0].1, "admin");
    assert_eq!(b.redeem(&token, 1_001), Ok("admin".to_string()));
}
