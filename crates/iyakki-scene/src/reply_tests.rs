//! Picture replies: the first bytes decide what a file is, the header decides its size, the metadata is stripped, and a
//! reply that holds nothing usable says why.

use super::*;

const PNG_SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

/// One PNG chunk: length, type, data and a (never checked here) CRC.
fn chunk(ty: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut v = (data.len() as u32).to_be_bytes().to_vec();
    v.extend_from_slice(ty);
    v.extend_from_slice(data);
    v.extend_from_slice(&[0, 0, 0, 0]);
    v
}

fn ihdr(w: u32, h: u32) -> Vec<u8> {
    let mut d = w.to_be_bytes().to_vec();
    d.extend_from_slice(&h.to_be_bytes());
    d.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(b"IHDR", &d)
}

/// A whole small PNG: signature, header, end marker.
fn png(w: u32, h: u32) -> Vec<u8> {
    let mut v = PNG_SIG.to_vec();
    v.extend(ihdr(w, h));
    v.extend(chunk(b"IEND", &[]));
    v
}

/// Standard base64 with padding, for the data-address cases.
fn b64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[test]
fn sniff_recognises_png_jpeg_gif_webp_and_svg_by_their_first_bytes() {
    assert_eq!(sniff(&PNG_SIG), Some((PicKind::Raster, "png")));
    assert_eq!(sniff(&[0xFF, 0xD8, 0xFF, 0xE0]), Some((PicKind::Raster, "jpg")));
    assert_eq!(sniff(b"GIF89a\x01\x00\x01\x00"), Some((PicKind::Raster, "gif")));
    assert_eq!(sniff(b"RIFF\0\0\0\0WEBPVP8 "), Some((PicKind::Raster, "webp")));
    assert_eq!(sniff(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>"), Some((PicKind::Svg, "svg")));
}

#[test]
fn sniff_tells_mp4_and_webm_clips_apart_and_refuses_text() {
    assert_eq!(sniff(b"\0\0\0\x18ftypmp42\0\0\0\0"), Some((PicKind::Video, "mp4")));
    assert_eq!(sniff(&[0x1A, 0x45, 0xDF, 0xA3, 0, 0, 0, 0]), Some((PicKind::Video, "webm")));
    assert_eq!(sniff(b"hello world, not a picture"), None);
    assert_eq!(sniff(b""), None);
}

#[test]
fn dimensions_read_the_png_header_size_without_decoding() {
    assert_eq!(dimensions(&png(640, 480), "png"), Some((640, 480)));
    assert_eq!(dimensions(&png(1, 4000), "png"), Some((1, 4000)));
}

#[test]
fn dimensions_refuse_a_png_whose_first_chunk_is_not_the_header() {
    let mut b = PNG_SIG.to_vec();
    b.extend(chunk(b"tEXt", b"x"));
    b.extend(chunk(b"IEND", &[]));
    assert_eq!(dimensions(&b, "png"), None);
}

#[test]
fn dimensions_read_gif_logical_screen_size_little_endian() {
    let b = [b'G', b'I', b'F', b'8', b'9', b'a', 0x40, 0x01, 0xF0, 0x00];
    assert_eq!(dimensions(&b, "gif"), Some((320, 240)));
}

#[test]
fn dimensions_read_webp_vp8x_canvas_as_one_more_than_the_stored_value() {
    let mut b = b"RIFF\0\0\0\0WEBPVP8X".to_vec();
    b.extend_from_slice(&[10, 0, 0, 0, 0x00, 0, 0, 0]);
    // width 400 is stored as 399, height 300 as 299, both 3 bytes little endian
    b.extend_from_slice(&[0x8F, 0x01, 0x00, 0x2B, 0x01, 0x00]);
    assert_eq!(dimensions(&b, "webp"), Some((400, 300)));
}

#[test]
fn dimensions_read_webp_vp8l_canvas_from_its_packed_word() {
    // width 64 (stored 63) in the low 14 bits, height 32 (stored 31) in the next 14 bits
    let v: u32 = 63 | (31 << 14);
    let mut b = b"RIFF\0\0\0\0WEBPVP8L".to_vec();
    b.extend_from_slice(&[0, 0, 0, 0, 0x2F]);
    b.extend_from_slice(&v.to_le_bytes());
    assert_eq!(dimensions(&b, "webp"), Some((64, 32)));
}

#[test]
fn validate_keeps_a_whole_png_exactly_as_it_was() {
    let src = png(16, 8);
    let f = validate(src.clone(), false, "test").unwrap();
    assert_eq!(f.kind, PicKind::Raster);
    assert_eq!(f.ext, "png");
    assert_eq!(f.origin, "test");
    assert_eq!(f.bytes, src);
}

#[test]
fn validate_strips_text_and_time_chunks_from_a_png_and_keeps_the_rest() {
    let mut src = PNG_SIG.to_vec();
    src.extend(ihdr(16, 8));
    src.extend(chunk(b"tEXt", b"Comment\0hidden place"));
    src.extend(chunk(b"tIME", &[7, 0xE6, 1, 1, 0, 0, 0]));
    src.extend(chunk(b"IEND", &[]));
    let mut want = PNG_SIG.to_vec();
    want.extend(ihdr(16, 8));
    want.extend(chunk(b"IEND", &[]));
    assert_eq!(validate(src, false, "test").unwrap().bytes, want);
}

#[test]
fn validate_refuses_a_png_that_is_cut_off_before_its_end_marker() {
    let mut src = PNG_SIG.to_vec();
    src.extend(ihdr(16, 8));
    assert_eq!(validate(src, false, "test").unwrap_err(), "the PNG is cut off or damaged");
}

#[test]
fn validate_refuses_a_picture_claiming_more_pixels_than_allowed() {
    let err = validate(png(10_000, 10_000), false, "test").unwrap_err();
    assert_eq!(err, "the picture claims 10000x10000 pixels, more than the 36000000 allowed");
}

#[test]
fn validate_refuses_a_picture_over_the_byte_cap_before_reading_its_header() {
    let mut big = vec![0u8; MAX_IMAGE_BYTES + 1];
    big[..8].copy_from_slice(&PNG_SIG);
    assert_eq!(validate(big, false, "test").unwrap_err(), "the picture is too large (8388609 bytes, at most 8388608)");
}

#[test]
fn validate_refuses_bytes_that_are_no_picture_or_video_format() {
    assert_eq!(
        validate(b"plain text".to_vec(), true, "test").unwrap_err(),
        "it is not a picture or video format this program reads (png, jpeg, webp, gif, svg, mp4, webm)"
    );
}

#[test]
fn validate_refuses_a_video_clip_while_clips_are_switched_off() {
    let clip = b"\0\0\0\x18ftypmp42\0\0\0\0".to_vec();
    assert_eq!(validate(clip, false, "test").unwrap_err(), "it is a video clip, and short video clips are switched off (Options)");
}

#[test]
fn validate_keeps_a_video_clip_unchanged_when_clips_are_allowed() {
    let clip = b"\0\0\0\x18ftypmp42\0\0\0\0".to_vec();
    let f = validate(clip.clone(), true, "test").unwrap();
    assert_eq!((f.kind, f.ext), (PicKind::Video, "mp4"));
    assert_eq!(f.bytes, clip);
}

#[test]
fn validate_refuses_a_video_clip_over_the_video_cap() {
    let mut clip = vec![0u8; MAX_VIDEO_BYTES + 1];
    clip[..12].copy_from_slice(b"\0\0\0\x18ftypmp42");
    assert_eq!(validate(clip, true, "test").unwrap_err(), "the video is too large (52428801 bytes, at most 52428800)");
}

#[test]
fn accept_takes_an_svg_block_and_names_where_it_came_from() {
    let reply = "Here is the drawing: <svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 240\"><rect width=\"400\" height=\"240\" fill=\"#ffcc00\"/><circle cx=\"200\" cy=\"120\" r=\"40\" fill=\"#2255aa\"/></svg> enjoy";
    let f = accept(reply, None, false).unwrap();
    assert_eq!((f.kind, f.ext, f.origin), (PicKind::Svg, "svg", "an svg block"));
    assert!(String::from_utf8(f.bytes).unwrap().starts_with("<svg"));
}

#[test]
fn accept_takes_a_base64_data_address_and_keeps_its_bytes() {
    let src = png(16, 8);
    let reply = format!("Picture: data:image/png;base64,{}", b64(&src));
    let f = accept(&reply, None, false).unwrap();
    assert_eq!((f.kind, f.ext, f.origin), (PicKind::Raster, "png", "a data address"));
    assert_eq!(f.bytes, src);
}

#[test]
fn accept_moves_on_from_a_broken_candidate_to_the_next_good_one() {
    let mut broken = PNG_SIG.to_vec();
    broken.extend(ihdr(4, 4));
    let reply = format!(
        "data:image/png;base64,{} and then <svg xmlns=\"http://www.w3.org/2000/svg\"><circle r=\"5\"/><rect width=\"4\" height=\"4\"/></svg>",
        b64(&broken)
    );
    let f = accept(&reply, None, false).unwrap();
    assert_eq!((f.kind, f.origin), (PicKind::Svg, "an svg block"));
}

#[test]
fn accept_names_the_web_host_of_a_linked_picture_without_fetching_it() {
    let reply = "![cat](https://pictures.example.com/cat.png)";
    assert_eq!(
        accept(reply, None, false).unwrap_err(),
        "the reply links to pictures.example.com (https://pictures.example.com/cat.png), which is not fetched without your approval"
    );
}

#[test]
fn accept_says_when_the_reply_holds_no_picture_at_all() {
    assert_eq!(accept("just words, no drawing", None, false).unwrap_err(), "the reply holds no picture (no image, no data address, no file in the working folder, no svg)");
}

#[test]
fn accept_reports_each_failed_candidate_with_its_reason() {
    let mut cut = PNG_SIG.to_vec();
    cut.extend(ihdr(4, 4));
    let reply = format!("data:image/png;base64,{}", b64(&cut));
    assert_eq!(accept(&reply, None, false).unwrap_err(), "a data address: the PNG is cut off or damaged");
}

#[test]
fn accept_ignores_an_svg_that_is_only_mentioned_inside_thinking() {
    let reply = "<think>maybe an <svg> here</think> I cannot draw it.";
    assert_eq!(accept(reply, None, false).unwrap_err(), "the reply holds no picture (no image, no data address, no file in the working folder, no svg)");
}

#[test]
fn strip_metadata_drops_app_and_comment_segments_from_a_jpeg() {
    let src: Vec<u8> = vec![
        0xFF, 0xD8, // start of image
        0xFF, 0xE1, 0x00, 0x04, 0xAA, 0xBB, // APP1 (exif), dropped
        0xFF, 0xFE, 0x00, 0x03, 0xCC, // comment, dropped
        0xFF, 0xDB, 0x00, 0x03, 0xDD, // quantisation table, kept
        0xFF, 0xDA, 0x00, 0x02, 0x11, 0x22, // scan start: everything from here is kept
    ];
    let want: Vec<u8> = vec![0xFF, 0xD8, 0xFF, 0xDB, 0x00, 0x03, 0xDD, 0xFF, 0xDA, 0x00, 0x02, 0x11, 0x22];
    assert_eq!(strip_metadata(&src, "jpg"), want);
}

#[test]
fn strip_metadata_drops_exif_and_xmp_from_webp_and_fixes_the_riff_size() {
    let mut src = b"RIFF\0\0\0\0WEBP".to_vec();
    src.extend_from_slice(b"VP8X");
    src.extend_from_slice(&10u32.to_le_bytes());
    // flags 0x3C: ICC, alpha, EXIF and XMP bits; the EXIF and XMP bits go
    src.extend_from_slice(&[0x3C, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    src.extend_from_slice(b"EXIF");
    src.extend_from_slice(&4u32.to_le_bytes());
    src.extend_from_slice(&[1, 2, 3, 4]);
    src.extend_from_slice(b"XMP ");
    src.extend_from_slice(&3u32.to_le_bytes());
    src.extend_from_slice(&[b'a', b'b', b'c', 0]);

    let mut want = b"RIFF".to_vec();
    want.extend_from_slice(&22u32.to_le_bytes());
    want.extend_from_slice(b"WEBPVP8X");
    want.extend_from_slice(&10u32.to_le_bytes());
    want.extend_from_slice(&[0x30, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(strip_metadata(&src, "webp"), want);
}
