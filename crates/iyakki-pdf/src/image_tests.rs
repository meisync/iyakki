use super::*;
use crate::obj::parse_value;
use crate::tests_support::*;

fn dict(s: &str) -> Dict {
    parse_value(s.as_bytes(), 0).and_then(|o| o.dict().map(|d| (**d).clone())).expect("a dictionary")
}

/// Decode an inline image (no stream object involved) over a one-page file.
fn inline(d: &str, raw: &[u8]) -> Result<Image, Failure> {
    let f = File::open(simple(&["BT ET"])).unwrap();
    decode(&f, &dict(d), &Obj::Null, Some(raw), &Dict::new())
}

#[test]
fn an_eight_bit_gray_image_maps_each_sample_to_a_grey_pixel() {
    let img = inline("<< /Width 2 /Height 1 /BitsPerComponent 8 /ColorSpace /DeviceGray >>", &[0x00, 0xff]).ok().unwrap();
    assert_eq!((img.w, img.h, img.stencil), (2, 1, false));
    assert_eq!(img.rgba, vec![0, 0, 0, 255, 255, 255, 255, 255]);
}

#[test]
fn one_bit_samples_are_read_most_significant_bit_first() {
    // 1 0 1 0 0 0 0 0 across eight pixels
    let img = inline("<< /Width 8 /Height 1 /BitsPerComponent 1 /ColorSpace /DeviceGray >>", &[0b1010_0000]).ok().unwrap();
    let red: Vec<u8> = img.rgba.chunks(4).map(|p| p[0]).collect();
    assert_eq!(red, vec![255, 0, 255, 0, 0, 0, 0, 0]);
}

#[test]
fn an_image_mask_paints_where_the_sample_is_zero() {
    let img = inline("<< /ImageMask true /Width 8 /Height 1 >>", &[0b1010_0000]).ok().unwrap();
    assert!(img.stencil);
    let alpha: Vec<u8> = img.rgba.chunks(4).map(|p| p[3]).collect();
    assert_eq!(alpha, vec![0, 255, 0, 255, 255, 255, 255, 255]);
}

#[test]
fn a_zero_size_image_is_rejected_as_bad() {
    let r = inline("<< /Width 0 /Height 1 /BitsPerComponent 8 /ColorSpace /DeviceGray >>", &[0]);
    assert!(matches!(r, Err(Failure::Bad(ref m)) if m == "image size"));
}

#[test]
fn an_unsupported_bit_depth_is_rejected_as_bad() {
    let r = inline("<< /Width 1 /Height 1 /BitsPerComponent 3 /ColorSpace /DeviceGray >>", &[0]);
    assert!(matches!(r, Err(Failure::Bad(ref m)) if m == "bits per component"));
}

#[test]
fn a_filter_the_reader_does_not_decode_is_unsupported_and_named() {
    let r = inline("<< /Width 1 /Height 1 /Filter /JPXDecode >>", &[1]);
    assert!(matches!(r, Err(Failure::Unsupported(ref m)) if m == "JPXDecode pictures"));
}
