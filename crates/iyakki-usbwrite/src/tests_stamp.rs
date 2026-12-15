//! KI-3941: the writer stamps a unique MBR disk id into the bytes it writes, and the read-back compares with the same bytes.
use super::tests::{image_file, pattern, tmp_dir, Fake};
use super::*;
use std::fs;

/// An image with an MBR: disk id 0x41465300 at 440..444, one FAT partition entry, the 55 AA mark; the rest is a pattern.
fn mbr_image(n: usize) -> Vec<u8> {
    let mut b = pattern(n);
    b[440..444].copy_from_slice(&0x4146_5300u32.to_le_bytes());
    b[446 + 4] = 0x0c;
    b[510] = 0x55;
    b[511] = 0xAA;
    b
}

fn disk_for(f: &Fake, name: &str, image_len: u64) -> Disk {
    choose(&f.env(), name, image_len, &Override::default()).unwrap()
}

fn id_of(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[440], bytes[441], bytes[442], bytes[443]])
}

#[test]
fn the_stamp_plan_stamps_an_mbr_image_and_leaves_everything_else_alone() {
    let mut n = 0;
    let mut src = || {
        n += 1;
        [0u32, 0x4146_5300, 0x1a2b_3c4d][n - 1]
    };
    // 0 and the fixed id are never chosen: the third draw is taken
    assert_eq!(stamp_plan(&mbr_image(2048)[..512], &mut src), StampPlan::Stamp(0x1a2b_3c4d));
    let mut fixed = || 7u32;
    // no 55 AA mark
    match stamp_plan(&pattern(2048)[..512], &mut fixed) {
        StampPlan::Unchanged(why) => assert!(why.contains("0x55AA") && why.contains("unchanged"), "{why}"),
        p => panic!("{p:?}"),
    }
    // a GPT protective MBR (type 0xEE)
    let mut gpt = mbr_image(2048);
    gpt[446 + 4] = 0xEE;
    match stamp_plan(&gpt[..512], &mut fixed) {
        StampPlan::Unchanged(why) => assert!(why.contains("GPT") && why.contains("unchanged"), "{why}"),
        p => panic!("{p:?}"),
    }
    // shorter than a sector
    assert!(matches!(stamp_plan(&mbr_image(2048)[..100], &mut fixed), StampPlan::Unchanged(_)));
    // a source that only ever gives the forbidden ids ends in "unchanged", not a loop
    let mut zero = || 0u32;
    assert!(matches!(stamp_plan(&mbr_image(2048)[..512], &mut zero), StampPlan::Unchanged(_)));
}

#[test]
fn the_stamp_lands_on_bytes_440_to_443_wherever_the_block_boundaries_are() {
    for block in [1usize, 3, 100, 441, 442, 443, 444, 512, 4096] {
        let src = mbr_image(5000);
        let mut out = Vec::new();
        let mut pos = 0u64;
        for c in src.chunks(block) {
            let mut c = c.to_vec();
            apply_stamp(pos, &mut c, 0xdead_beef);
            out.extend(c);
            pos += block as u64;
        }
        assert_eq!(id_of(&out), 0xdead_beef, "block {block}");
        assert_eq!(&out[..440], &src[..440]);
        assert_eq!(&out[444..], &src[444..]);
    }
}

#[test]
fn a_run_stamps_a_unique_id_and_everything_else_on_the_disk_is_the_image() {
    let f = Fake::new();
    f.stick("sdb", 64);
    let dir = tmp_dir();
    let bytes = mbr_image(20_000);
    let img = image_file(&dir, &bytes);
    let info = measure(&img).unwrap();
    let disk = disk_for(&f, "sdb", info.bytes);
    let mut lines = Vec::new();
    run_write_stamped(&img, &disk, &info, &|f: &std::fs::File| f.sync_data(), &mut |l| lines.push(l), &mut NoProgress, &mut || 0x1a2b_3c4d).unwrap();
    let on_disk = fs::read(&disk.node).unwrap();
    assert_eq!(id_of(&on_disk), 0x1a2b_3c4d, "the id on the stick");
    assert_eq!(&on_disk[..440], &bytes[..440]);
    assert_eq!(&on_disk[444..20_000], &bytes[444..], "every other byte is the image's");
    assert!(lines.iter().any(|l| l == "stamped a unique disk id 1a2b3c4d so two IYAKKI sticks can be told apart"), "{lines:?}");
    assert!(lines.last().unwrap().starts_with("verified:"), "the last line stays the verified line: {lines:?}");
}

#[test]
fn two_sticks_written_from_one_image_get_different_ids_and_the_same_everything_else() {
    let f = Fake::new();
    f.stick("sdb", 64);
    f.stick("sdc", 64);
    let dir = tmp_dir();
    let bytes = mbr_image(20_000);
    let img = image_file(&dir, &bytes);
    let info = measure(&img).unwrap();
    let mut disks = Vec::new();
    for n in ["sdb", "sdc"] {
        let d = disk_for(&f, n, info.bytes);
        run_write(&img, &d, &info, &mut |_| {}).unwrap(); // the real random source
        disks.push(fs::read(&d.node).unwrap());
    }
    assert_ne!(id_of(&disks[0]), id_of(&disks[1]), "two runs, two ids");
    for d in &disks {
        let id = id_of(d);
        assert!(id != 0 && id != 0x4146_5300, "{id:08x}");
        assert_eq!(&d[..440], &bytes[..440]);
        assert_eq!(&d[444..20_000], &bytes[444..]);
    }
}

#[test]
fn a_gpt_or_non_mbr_image_is_written_unchanged_and_the_run_says_so() {
    let f = Fake::new();
    f.stick("sdb", 64);
    let dir = tmp_dir();
    for (what, bytes) in [("no mark", pattern(20_000)), ("gpt", { let mut g = mbr_image(20_000); g[446 + 4] = 0xEE; g })] {
        let img = image_file(&dir, &bytes);
        let info = measure(&img).unwrap();
        let disk = disk_for(&f, "sdb", info.bytes);
        let mut lines = Vec::new();
        run_write_stamped(&img, &disk, &info, &|f: &std::fs::File| f.sync_data(), &mut |l| lines.push(l), &mut NoProgress, &mut || 0x1a2b_3c4d).unwrap();
        assert_eq!(&fs::read(&disk.node).unwrap()[..20_000], &bytes[..], "{what}: byte for byte");
        assert!(lines.iter().any(|l| l.contains("no disk id stamped") && l.contains("unchanged")), "{what}: {lines:?}");
        assert!(!lines.iter().any(|l| l.starts_with("stamped")), "{lines:?}");
    }
}

#[test]
fn the_read_back_compares_with_the_stamped_bytes_and_a_corrupted_write_still_fails() {
    let dir = tmp_dir();
    let bytes = mbr_image(30_000);
    let img = image_file(&dir, &bytes);
    let info = measure(&img).unwrap();
    let mut raw = bytes.clone();
    raw[440..444].copy_from_slice(&0x0102_0304u32.to_le_bytes());
    raw.extend(vec![0u8; 500]);
    let disk = dir.join("disk");
    fs::write(&disk, &raw).unwrap();
    let mut lines = Vec::new();
    verify_stamped(&img, &disk, &info, 4096, Some(0x0102_0304), &mut |l| lines.push(l), &mut NoProgress).unwrap();
    assert!(lines.last().unwrap().starts_with("verified:") && lines.last().unwrap().contains("disk id"), "{lines:?}");
    // the unstamped image on the disk no longer matches a stamped read-back (the id is the bytes at 440)
    fs::write(&disk, &bytes).unwrap();
    let e = verify_stamped(&img, &disk, &info, 4096, Some(0x0102_0304), &mut |_| {}, &mut NoProgress).unwrap_err();
    assert!(e.contains("440"), "{e}");
    // one flipped byte elsewhere is named by its offset
    raw[12_345] ^= 0xFF;
    fs::write(&disk, &raw).unwrap();
    let e = verify_stamped(&img, &disk, &info, 4096, Some(0x0102_0304), &mut |_| {}, &mut NoProgress).unwrap_err();
    assert!(e.contains("12345"), "{e}");
    // a shorter disk fails
    fs::write(&disk, &raw[..6000]).unwrap();
    assert!(verify_stamped(&img, &disk, &info, 4096, Some(0x0102_0304), &mut |_| {}, &mut NoProgress).unwrap_err().contains("6000"));
}

#[test]
fn a_write_that_corrupts_a_byte_of_a_stamped_stream_is_caught() {
    struct Flip<'a>(&'a mut Vec<u8>);
    impl Write for Flip<'_> {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            let at = self.0.len();
            self.0.extend_from_slice(b);
            if at <= 5000 && at + b.len() > 5000 {
                self.0[5000] ^= 0x10;
            }
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let dir = tmp_dir();
    let img = image_file(&dir, &mbr_image(9_000));
    let info = measure(&img).unwrap();
    let mut written = Vec::new();
    write_stream_stamped(&mut open_image(&img).unwrap().0, &mut Flip(&mut written), info.bytes, 1024, &mut |_| {}, &mut NoProgress, Some(0x0a0b_0c0d)).unwrap();
    assert_eq!(id_of(&written), 0x0a0b_0c0d);
    let disk = dir.join("disk");
    fs::write(&disk, &written).unwrap();
    let e = verify_stamped(&img, &disk, &info, 1024, Some(0x0a0b_0c0d), &mut |_| {}, &mut NoProgress).unwrap_err();
    assert!(e.contains("5000"), "{e}");
}

#[test]
fn a_changed_image_is_still_noticed_when_the_id_is_stamped() {
    let dir = tmp_dir();
    let bytes = mbr_image(10_000);
    let img = image_file(&dir, &bytes);
    let info = measure(&img).unwrap();
    let mut other = bytes.clone();
    other[9_999] ^= 1;
    fs::write(&img, &other).unwrap(); // replaced behind our back, disk holds the stamped OLD bytes
    let mut disk_bytes = bytes.clone();
    disk_bytes[440..444].copy_from_slice(&0x0102_0304u32.to_le_bytes());
    let disk = dir.join("disk");
    fs::write(&disk, &disk_bytes).unwrap();
    let e = verify_stamped(&img, &disk, &info, 4096, Some(0x0102_0304), &mut |_| {}, &mut NoProgress).unwrap_err();
    assert!(e.contains("changed") || e.contains("SHA-256"), "{e}");
}

#[test]
fn the_progress_lines_are_the_same_with_a_stamp() {
    let f = Fake::new();
    f.stick("sdb", 64);
    let dir = tmp_dir();
    let img = image_file(&dir, &mbr_image(20_000));
    let info = measure(&img).unwrap();
    let disk = disk_for(&f, "sdb", info.bytes);
    let mut sink = LineProgress::new(Vec::new());
    run_write_progress(&img, &disk, &info, &|f: &std::fs::File| f.sync_data(), &mut |_| {}, &mut sink).unwrap();
    let text = String::from_utf8(sink.into_inner()).unwrap();
    assert!(text.lines().all(|l| l.starts_with("PROGRESS ")), "{text}");
    assert!(text.lines().next().unwrap().starts_with("PROGRESS write 0 "), "{text}");
    assert_eq!(text.lines().last().unwrap(), "PROGRESS verified 100 20000 20000", "{text}");
}
