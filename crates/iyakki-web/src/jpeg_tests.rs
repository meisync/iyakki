use super::*;

// Hand-built files. Every quantisation value is 16 and every block has only a DC coefficient, so a block is flat:
// the DC value d gives the sample 128 + d * 16 / 8 = 128 + 2d. The DC table has the codes "0" (category 0) and "10"
// (category 3); the AC table has "0" (end of block). With DC diff +5 the sample is 138, with -5 it is 118.

fn seg(marker: u8, body: &[u8]) -> Vec<u8> {
    let mut v = vec![0xFF, marker];
    v.extend_from_slice(&((body.len() + 2) as u16).to_be_bytes());
    v.extend_from_slice(body);
    v
}

fn dqt() -> Vec<u8> {
    let mut b = vec![0u8];
    b.extend([16u8; 64]);
    seg(0xDB, &b)
}

fn one_code_counts() -> [u8; 16] {
    let mut c = [0u8; 16];
    c[0] = 1; // one code of length 1
    c
}

fn dht_dc() -> Vec<u8> {
    // "0" -> category 0 (length 1), "10" -> category 3 (length 2)
    let mut counts = [0u8; 16];
    counts[0] = 1;
    counts[1] = 1;
    let mut b = vec![0x00];
    b.extend(counts);
    b.extend([0x00, 0x03]);
    seg(0xC4, &b)
}

fn dht_ac() -> Vec<u8> {
    let mut b = vec![0x10];
    b.extend(one_code_counts());
    b.push(0x00); // "0" -> end of block
    seg(0xC4, &b)
}

fn sof_gray() -> Vec<u8> {
    seg(0xC0, &[8, 0, 8, 0, 8, 1, 1, 0x11, 0])
}

fn sos_gray() -> Vec<u8> {
    seg(0xDA, &[1, 1, 0x00, 0, 63, 0])
}

/// An 8x8 grey file whose one block is the given entropy-coded bytes.
fn gray_file(data: &[u8]) -> Vec<u8> {
    [&[0xFF, 0xD8][..], &dqt(), &sof_gray(), &dht_dc(), &dht_ac(), &sos_gray(), data, &[0xFF, 0xD9][..]].concat()
}

#[test]
fn a_flat_grey_block_decodes_to_the_dc_value() {
    // bits: "10" (category 3) "101" (diff +5) "0" (end of block) -> 1010 1000
    let bmp = decode(&gray_file(&[0xA8])).unwrap();
    assert_eq!((bmp.width, bmp.height), (8, 8));
    assert_eq!(bmp.rgba.len(), 8 * 8 * 4);
    assert!(bmp.rgba.chunks(4).all(|p| p == [138, 138, 138, 255]));
}

#[test]
fn a_negative_dc_difference_darkens_the_block() {
    // "10" "010" (extends to -5) "0" -> 1001 0000
    let bmp = decode(&gray_file(&[0x90])).unwrap();
    assert!(bmp.rgba.chunks(4).all(|p| p == [118, 118, 118, 255]));
}

#[test]
fn a_scan_cut_off_after_its_header_gives_the_rest_grey() {
    // no entropy-coded bytes at all: the decoder pads with zeros, the DC is 0, so the block is 128
    let bmp = decode(&gray_file(&[])).unwrap();
    assert_eq!((bmp.width, bmp.height), (8, 8));
    assert!(bmp.rgba.chunks(4).all(|p| p == [128, 128, 128, 255]));
}

#[test]
fn three_component_ycbcr_is_converted_to_rgb() {
    // Y: "10" "101" "0" (6 bits); Cb: "0" "0" (2 bits); Cr: "10" "101" "0" (6 bits) -> 101010 00 101010 00
    let file = [
        &[0xFF, 0xD8][..],
        &dqt(),
        &seg(0xC0, &[8, 0, 8, 0, 8, 3, 1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0]),
        &dht_dc(),
        &dht_ac(),
        &seg(0xDA, &[3, 1, 0x00, 2, 0x00, 3, 0x00, 0, 63, 0]),
        &[0xA8, 0xA8][..],
        &[0xFF, 0xD9][..],
    ]
    .concat();
    let bmp = decode(&file).unwrap();
    // Y = 138, Cb = 128, Cr = 138: R = 138 + 1.402 * 10, G = 138 - 0.714136 * 10, B = 138
    assert!(bmp.rgba.chunks(4).all(|p| p == [152, 131, 138, 255]), "{:?}", &bmp.rgba[..4]);
}

#[test]
fn components_named_r_g_b_are_taken_as_rgb_without_conversion() {
    let file = [
        &[0xFF, 0xD8][..],
        &dqt(),
        &seg(0xC0, &[8, 0, 8, 0, 8, 3, b'R', 0x11, 0, b'G', 0x11, 0, b'B', 0x11, 0]),
        &dht_dc(),
        &dht_ac(),
        &seg(0xDA, &[3, b'R', 0x00, b'G', 0x00, b'B', 0x00, 0, 63, 0]),
        &[0xA8, 0xA8][..],
        &[0xFF, 0xD9][..],
    ]
    .concat();
    let bmp = decode(&file).unwrap();
    assert!(bmp.rgba.chunks(4).all(|p| p == [138, 128, 138, 255]));
}

#[test]
fn a_file_that_is_not_a_jpeg_is_refused() {
    assert_eq!(decode(&[]).err().unwrap(), "not a JPEG");
    assert_eq!(decode(&[0xFF, 0xD8, 0xFF]).err().unwrap(), "not a JPEG");
    assert_eq!(decode(&[0x89, 0x50, 0x4E, 0x47]).err().unwrap(), "not a JPEG");
}

#[test]
fn a_segment_longer_than_the_file_is_cut_short() {
    // an APP0 that claims 16 bytes and has none
    assert_eq!(decode(&[0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, 0x00, 0x00]).err().unwrap(), "the JPEG is cut short");
}

#[test]
fn a_file_with_no_frame_has_no_picture() {
    assert_eq!(decode(&[0xFF, 0xD8, 0xFF, 0xD9]).err().unwrap(), "no picture in the file");
}

#[test]
fn lossless_arithmetic_and_hierarchical_jpegs_are_named_and_refused() {
    let lossless = [&[0xFF, 0xD8][..], &seg(0xC3, &[])].concat();
    assert_eq!(decode(&lossless).err().unwrap(), "this kind of JPEG (lossless, arithmetic or hierarchical) is not supported");
    let arithmetic = [&[0xFF, 0xD8][..], &seg(0xC9, &[])].concat();
    assert_eq!(decode(&arithmetic).err().unwrap(), "this kind of JPEG (lossless, arithmetic or hierarchical) is not supported");
}

#[test]
fn a_scan_before_the_frame_is_refused() {
    let file = [&[0xFF, 0xD8][..], &seg(0xDA, &[])].concat();
    assert_eq!(decode(&file).err().unwrap(), "a scan before the frame");
}

#[test]
fn quantisation_and_huffman_table_numbers_above_three_are_refused() {
    let mut q = vec![0x04];
    q.extend([0u8; 64]);
    assert_eq!(decode(&[&[0xFF, 0xD8][..], &seg(0xDB, &q)].concat()).err().unwrap(), "bad quantisation table");
    let mut h = vec![0x04];
    h.extend([0u8; 16]);
    assert_eq!(decode(&[&[0xFF, 0xD8][..], &seg(0xC4, &h)].concat()).err().unwrap(), "bad Huffman table");
}

#[test]
fn only_eight_bit_samples_are_supported() {
    let twelve = seg(0xC0, &[12, 0, 8, 0, 8, 1, 1, 0x11, 0]);
    assert_eq!(decode(&[&[0xFF, 0xD8][..], &twelve].concat()).err().unwrap(), "only 8-bit JPEGs are supported");
}

#[test]
fn a_picture_wider_than_16384_pixels_is_refused_with_its_size() {
    let wide = seg(0xC0, &[8, 0, 8, 0x40, 0x01, 1, 1, 0x11, 0]); // width 0x4001 = 16385
    assert_eq!(decode(&[&[0xFF, 0xD8][..], &wide].concat()).err().unwrap(), "the picture is too large (16385x8)");
}

#[test]
fn a_picture_over_sixteen_million_pixels_is_refused_even_when_each_side_fits() {
    // 4000 x 4001 = 16 004 000 pixels
    let big = seg(0xC0, &[8, 0x0F, 0xA1, 0x0F, 0xA0, 1, 1, 0x11, 0]);
    assert_eq!(decode(&[&[0xFF, 0xD8][..], &big].concat()).err().unwrap(), "the picture is too large (4000x4001)");
}

#[test]
fn a_second_frame_is_refused() {
    let file = [&[0xFF, 0xD8][..], &sof_gray(), &sof_gray()].concat();
    assert_eq!(decode(&file).err().unwrap(), "more than one frame");
}

#[test]
fn two_component_pictures_are_refused() {
    let two = seg(0xC0, &[8, 0, 8, 0, 8, 2, 1, 0x11, 0, 2, 0x11, 0]);
    assert_eq!(decode(&[&[0xFF, 0xD8][..], &two].concat()).err().unwrap(), "unsupported number of colour components");
}

#[test]
fn a_sampling_factor_of_zero_is_refused() {
    let zero = seg(0xC0, &[8, 0, 8, 0, 8, 1, 1, 0x01, 0]);
    assert_eq!(decode(&[&[0xFF, 0xD8][..], &zero].concat()).err().unwrap(), "bad sampling factors");
}

#[test]
fn a_scan_naming_an_unknown_component_is_refused() {
    let file = [&[0xFF, 0xD8][..], &sof_gray(), &seg(0xDA, &[1, 9, 0x00, 0, 63, 0])].concat();
    assert_eq!(decode(&file).err().unwrap(), "a scan refers to an unknown component");
}

#[test]
fn a_scan_with_no_components_is_a_bad_header() {
    let file = [&[0xFF, 0xD8][..], &sof_gray(), &seg(0xDA, &[0, 0, 0, 0])].concat();
    assert_eq!(decode(&file).err().unwrap(), "bad scan header");
}

#[test]
fn a_block_without_its_huffman_table_is_refused() {
    // a frame and a scan but no DHT segments
    let file = [&[0xFF, 0xD8][..], &sof_gray(), &sos_gray(), &[0xA8, 0xFF, 0xD9][..]].concat();
    assert_eq!(decode(&file).err().unwrap(), "a missing DC table");
}

#[test]
fn a_progressive_scan_that_is_not_dc_first_is_refused() {
    // SOF2 with a scan whose spectral end is 5 but start is 0: only the DC may come first
    let file = [&[0xFF, 0xD8][..], &seg(0xC2, &[8, 0, 8, 0, 8, 1, 1, 0x11, 0]), &seg(0xDA, &[1, 1, 0x00, 0, 5, 0])].concat();
    assert_eq!(decode(&file).err().unwrap(), "bad progressive scan");
}

#[test]
fn an_unknown_segment_is_skipped() {
    let with_app = [&[0xFF, 0xD8][..], &seg(0xE1, b"Exif\0\0junk"), &dqt(), &sof_gray(), &dht_dc(), &dht_ac(), &sos_gray(), &[0xA8, 0xFF, 0xD9][..]].concat();
    let bmp = decode(&with_app).unwrap();
    assert!(bmp.rgba.chunks(4).all(|p| p == [138, 138, 138, 255]));
}

#[test]
fn byte_stuffing_turns_ff_00_into_one_ff_byte() {
    let mut b = Bits::new(&[0xFF, 0x00, 0x55], 0);
    assert_eq!(b.bits(8), 0xFF);
    assert_eq!(b.bits(8), 0x55);
    assert_eq!(b.pos, 3);
}

#[test]
fn a_marker_stops_the_entropy_data_and_supplies_zeros() {
    let mut b = Bits::new(&[0xFF, 0xD9], 0);
    assert_eq!(b.bits(8), 0);
    assert_eq!(b.marker, Some(0xD9));
    assert!(b.padded);
}

#[test]
fn fill_bytes_before_a_marker_are_skipped() {
    // two fill bytes (FF FF) are skipped, then FF 00 is one data byte FF
    let mut b = Bits::new(&[0xFF, 0xFF, 0xFF, 0x00, 0x12], 0);
    assert_eq!(b.bits(8), 0xFF);
    assert_eq!(b.bits(8), 0x12);
}

#[test]
fn restart_consumes_an_rst_marker_and_moves_past_it() {
    let mut b = Bits::new(&[0xFF, 0xD0, 0x12], 0);
    assert!(b.restart());
    assert_eq!(b.pos, 2);
    assert_eq!(b.marker, None);
    assert_eq!(b.bits(8), 0x12);
}

#[test]
fn a_restart_without_an_rst_marker_reports_no_restart() {
    // the marker found is EOI, not RSTn
    let mut b = Bits::new(&[0x12, 0xFF, 0xD9], 0);
    assert!(!b.restart());
    assert_eq!(b.marker, Some(0xD9));
}

#[test]
fn bits_reads_most_significant_first_and_zero_bits_read_nothing() {
    let mut b = Bits::new(&[0b1010_0000], 0);
    assert_eq!(b.bits(0), 0);
    assert_eq!(b.bit(), 1);
    assert_eq!(b.bits(3), 0b010);
    assert_eq!(b.bits(4), 0);
}

#[test]
fn huffman_table_codes_are_assigned_in_canonical_order() {
    let mut counts = [0u8; 16];
    counts[0] = 1; // one code of length 1
    counts[1] = 2; // two codes of length 2
    let h = Huff::new(&counts, vec![0x10, 0x20, 0x30]);
    assert_eq!((h.mincode[1], h.maxcode[1], h.valptr[1]), (0, 0, 0));
    assert_eq!((h.mincode[2], h.maxcode[2], h.valptr[2]), (2, 3, 1));
    assert_eq!(h.maxcode[3], -1, "no codes of length 3");
}

#[test]
fn decode_walks_the_table_to_the_value() {
    let mut counts = [0u8; 16];
    counts[0] = 1;
    counts[1] = 2;
    let h = Huff::new(&counts, vec![0x10, 0x20, 0x30]);
    // bits 1 1 -> code 3 of length 2 -> valptr 1 + (3 - 2) = index 2
    assert_eq!(Bits::new(&[0b1100_0000], 0).decode(&h), 0x30);
    // bits 1 0 -> code 2 of length 2 -> index 1
    assert_eq!(Bits::new(&[0b1000_0000], 0).decode(&h), 0x20);
    // bit 0 -> code 0 of length 1 -> index 0
    assert_eq!(Bits::new(&[0b0000_0000], 0).decode(&h), 0x10);
}

#[test]
fn extend_turns_magnitude_bits_into_signed_values() {
    assert_eq!(extend(5, 3), 5);
    assert_eq!(extend(7, 3), 7);
    assert_eq!(extend(2, 3), -5);
    assert_eq!(extend(0, 3), -7);
    assert_eq!(extend(3, 2), 3);
    assert_eq!(extend(1, 2), -2);
    assert_eq!(extend(1, 1), 1);
    assert_eq!(extend(0, 1), -1);
    assert_eq!(extend(0, 0), 0);
}

#[test]
fn zigzag_is_a_permutation_of_the_64_coefficients() {
    let mut s = ZIGZAG;
    s.sort();
    assert_eq!(s.to_vec(), (0..64).collect::<Vec<usize>>());
    assert_eq!(&ZIGZAG[..4], &[0, 1, 8, 16]);
    assert_eq!(ZIGZAG[63], 63);
}
