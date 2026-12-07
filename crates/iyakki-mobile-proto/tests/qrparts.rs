//! Data cut into QR-sized parts and put together again: any order, repeats, strangers' codes, other transfers, damage.
use iyakki_mobile_proto::qrparts::*;

fn data(n: usize) -> Vec<u8> {
    (0..n).map(|i| (i * 31 % 251) as u8).collect()
}

fn done(p: Result<Progress, PartsError>) -> (Kind, Vec<u8>) {
    match p {
        Ok(Progress::Done { kind, data }) => (kind, data),
        other => panic!("not done: {other:?}"),
    }
}

#[test]
fn a_short_text_is_one_part_with_the_documented_layout() {
    let parts = split(0x0a0b_0c0d, Kind::Text, b"hello").unwrap();
    assert_eq!(parts.len(), 1);
    let p = &parts[0];
    assert_eq!(&p[..4], b"IYQ1");
    assert_eq!(p[4], 1);
    assert_eq!(&p[5..9], &[0x0a, 0x0b, 0x0c, 0x0d]);
    assert_eq!(&p[9..13], &[0, 0, 0, 1], "part 0 of 1");
    assert_eq!(&p[13..17], &[0, 0, 0, 5]);
    assert_eq!(&p[17..21], &0x3610_a686u32.to_be_bytes(), "CRC-32 of hello");
    assert_eq!(&p[21..], b"hello");
    assert_eq!(HEAD, 21);
    assert_eq!(done(Assembler::new().push(p)), (Kind::Text, b"hello".to_vec()));
}

#[test]
fn every_size_around_the_part_boundaries_round_trips_and_no_part_is_over_the_scanner_limit() {
    for n in [1, 2, PART_DATA - 1, PART_DATA, PART_DATA + 1, 2 * PART_DATA, 2 * PART_DATA + 1, 5 * PART_DATA + 17, MAX_BYTES] {
        let d = data(n);
        let parts = split(n as u32, Kind::Bytes, &d).unwrap();
        assert_eq!(parts.len(), n.div_ceil(PART_DATA));
        assert!(parts.iter().all(|p| p.len() <= PART_MAX && p.len() > HEAD), "size {n}");
        let mut a = Assembler::new();
        for (i, p) in parts.iter().enumerate() {
            let got = a.push(p).unwrap();
            if i + 1 < parts.len() {
                assert_eq!(got, Progress::Need { have: i + 1, total: parts.len() });
            } else {
                assert_eq!(got, Progress::Done { kind: Kind::Bytes, data: d.clone() });
            }
        }
    }
    assert_eq!(split(1, Kind::Text, b""), Err(PartsError::Empty));
    assert_eq!(split(1, Kind::Text, &data(MAX_BYTES + 1)), Err(PartsError::TooBig(MAX_BYTES + 1)));
}

#[test]
fn parts_in_any_order_and_seen_many_times_give_the_content_once() {
    let d = data(4 * PART_DATA + 9);
    let parts = split(77, Kind::Url, &d).unwrap();
    assert_eq!(parts.len(), 5);
    let mut a = Assembler::new();
    assert!(a.missing().is_empty());
    // a camera sees what it sees: 3, 3, 0, 4, 0, 3, 1, 1, then 2
    for i in [3, 3, 0, 4, 0, 3, 1, 1] {
        assert!(matches!(a.push(&parts[i]), Ok(Progress::Need { .. })));
    }
    assert_eq!(a.missing(), [2]);
    assert_eq!(done(a.push(&parts[2])), (Kind::Url, d.clone()));
    // the assembler is empty again and takes the next transfer
    assert!(a.missing().is_empty());
    assert_eq!(done(a.push(&split(78, Kind::Text, b"next").unwrap()[0])), (Kind::Text, b"next".to_vec()));
}

#[test]
fn another_qr_code_in_view_is_ignored_and_another_transfer_does_not_mix_in() {
    let d = data(2 * PART_DATA);
    let parts = split(5, Kind::Bytes, &d).unwrap();
    let other = split(6, Kind::Bytes, &data(2 * PART_DATA)).unwrap();
    let mut a = Assembler::new();
    assert_eq!(a.push(b"WIFI:T:WPA;S:somewhere;P:else;;"), Err(PartsError::NotAPart));
    assert_eq!(a.push(b""), Err(PartsError::NotAPart));
    a.push(&parts[0]).unwrap();
    assert_eq!(a.push(b"https://iyakki.test/"), Err(PartsError::NotAPart));
    assert_eq!(a.push(&other[1]), Err(PartsError::OtherTransfer));
    // the same id with other content is another transfer too (the head carries length and checksum)
    let same_id = split(5, Kind::Bytes, &data(2 * PART_DATA - 1)).unwrap();
    assert_eq!(a.push(&same_id[1]), Err(PartsError::OtherTransfer));
    // what was collected is kept
    assert_eq!(done(a.push(&parts[1])), (Kind::Bytes, d));
    // reset drops a transfer that will never finish
    a.push(&other[0]).unwrap();
    a.reset();
    assert_eq!(a.push(&parts[0]), Ok(Progress::Need { have: 1, total: 2 }));
}

#[test]
fn impossible_and_damaged_parts_are_refused_and_never_panic() {
    let d = data(2 * PART_DATA + 5);
    let parts = split(9, Kind::Text, &d).unwrap();
    let mut a = Assembler::new();
    // index past the count
    let mut p = parts[0].clone();
    p[9..11].copy_from_slice(&3u16.to_be_bytes());
    assert_eq!(a.push(&p), Err(PartsError::BadPart));
    // unknown kind
    let mut p = parts[0].clone();
    p[4] = 99;
    assert_eq!(a.push(&p), Err(PartsError::BadPart));
    // a count that does not go with the length
    let mut p = parts[0].clone();
    p[11..13].copy_from_slice(&200u16.to_be_bytes());
    assert_eq!(a.push(&p), Err(PartsError::BadPart));
    // a length over the limit, and zero
    for len in [u32::MAX, 0] {
        let mut p = parts[0].clone();
        p[13..17].copy_from_slice(&len.to_be_bytes());
        assert_eq!(a.push(&p), Err(PartsError::BadPart));
    }
    // a middle part that is short, a last part that is long, a part over the scanner limit
    assert_eq!(a.push(&parts[0][..parts[0].len() - 1]), Err(PartsError::BadPart));
    let mut p = parts[2].clone();
    p.push(0);
    assert_eq!(a.push(&p), Err(PartsError::BadPart));
    let mut p = parts[0].clone();
    p.extend_from_slice(&[0; 40]);
    assert_eq!(a.push(&p), Err(PartsError::BadPart));
    assert!(a.missing().is_empty(), "nothing was collected from refused parts");
    // a flipped content byte is found by the checksum when the last part arrives, and the assembler starts clean
    let mut bad = parts[1].clone();
    bad[HEAD + 3] ^= 0x40;
    a.push(&parts[0]).unwrap();
    a.push(&bad).unwrap();
    assert_eq!(a.push(&parts[2]), Err(PartsError::Corrupt));
    assert!(a.missing().is_empty());
    // every cut and single-byte change of a part gives progress or an error
    for i in 0..parts[2].len() {
        let mut fresh = Assembler::new();
        let _ = fresh.push(&parts[2][..i]);
        for v in [0u8, 0x7f, 0xff] {
            let mut p = parts[2].clone();
            p[i] = v;
            let _ = fresh.push(&p);
        }
    }
}
