//! Result bundles by digest: chunks, resume, limits.

mod common;
use common::*;
use iyakki_work_model::transfer::*;
use iyakki_work_model::*;

#[test]
fn a_bundle_arrives_in_chunks_resumes_where_it_stopped_and_is_checked_by_digest() {
    let offer = Offer { digest: digest(1), size: 100_000, chunk: 32 * 1024 };
    let mut a = Assembly::new(offer.clone(), 1 << 20).unwrap();
    assert_eq!(a.chunks(), 4);
    assert_eq!(a.next_missing(), Some(0));
    assert_eq!(a.put(0, 32 * 1024).unwrap(), Put::Stored);
    assert_eq!(a.put(0, 32 * 1024).unwrap(), Put::Duplicate, "a repeated chunk is not an error");
    assert_eq!(a.put(2, 32 * 1024).unwrap(), Put::Stored, "chunks may arrive out of order");
    assert_eq!(a.next_missing(), Some(1), "the sender resumes at the first hole");
    assert_eq!(a.put(1, 100).unwrap_err().code, ErrorCode::BadRequest, "a middle chunk has the full size");
    assert_eq!(a.put(9, 10).unwrap_err().code, ErrorCode::BadRequest);
    assert_eq!(a.finish(&digest(1)).unwrap_err().code, ErrorCode::WrongState, "not all there yet");
    a.put(1, 32 * 1024).unwrap();
    assert_eq!(a.put(3, 5).unwrap_err().code, ErrorCode::BadRequest, "the last chunk has exactly the rest");
    a.put(3, 100_000 - 3 * 32 * 1024).unwrap();
    assert_eq!(a.next_missing(), None);
    assert_eq!(a.finish(&digest(2)).unwrap_err().code, ErrorCode::Corrupt, "the bytes are not the bundle that was promised");
    a.finish(&digest(1)).unwrap();
    // the state survives a restart as plain data
    let again: Assembly = serde_json::from_str(&serde_json::to_string(&a).unwrap()).unwrap();
    assert_eq!(again, a);
}

#[test]
fn a_bundle_over_the_limit_or_with_odd_numbers_is_refused_before_a_byte_is_taken() {
    assert_eq!(Assembly::new(Offer { digest: digest(1), size: 2 << 20, chunk: 32 * 1024 }, 1 << 20).unwrap_err().code, ErrorCode::TooLarge);
    assert_eq!(Assembly::new(Offer { digest: digest(1), size: 10, chunk: 0 }, 1 << 20).unwrap_err().code, ErrorCode::BadRequest);
    assert_eq!(Assembly::new(Offer { digest: digest(1), size: 10, chunk: MAX_CHUNK + 1 }, 1 << 20).unwrap_err().code, ErrorCode::TooLarge);
    assert_eq!(Assembly::new(Offer { digest: Digest("md5:abc".into()), size: 10, chunk: 4 }, 1 << 20).unwrap_err().code, ErrorCode::BadRequest);
    // an empty result is a result
    let a = Assembly::new(Offer { digest: digest(3), size: 0, chunk: 1024 }, 1 << 20).unwrap();
    assert_eq!(a.chunks(), 0);
    a.finish(&digest(3)).unwrap();
}
