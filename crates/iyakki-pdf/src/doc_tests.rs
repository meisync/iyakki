use super::*;
use crate::render::BoxGlyphs;
use crate::tests_support::*;

const PAGES: &str = "<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 200 100] >>";

/// A one-page document: the catalog, the page tree (`pages`), one page (`page` entries) and extra objects.
fn build(pages: &str, page: &str, catalog: &str, objs: &[(u32, &str)], trailer: &str) -> Vec<u8> {
    let mut v: Vec<(u32, Vec<u8>)> = vec![
        (1, format!("<< /Type /Catalog /Pages 2 0 R {catalog} >>").into_bytes()),
        (2, pages.as_bytes().to_vec()),
        (3, format!("<< /Type /Page /Parent 2 0 R {page} >>").into_bytes()),
    ];
    for (n, body) in objs {
        v.push((*n, body.as_bytes().to_vec()));
    }
    assemble(&v, 1, trailer)
}

fn one_page(page: &str) -> Document {
    Document::open(build(PAGES, page, "", &[], "")).unwrap()
}

#[test]
fn text_strings_decode_utf16_utf8_and_latin1() {
    assert_eq!(text_string(b"\xfe\xff\x00H\x00i"), "Hi");
    assert_eq!(text_string(b"\xef\xbb\xbfcaf\xc3\xa9"), "caf\u{e9}");
    assert_eq!(text_string(b"caf\xe9"), "caf\u{e9}");
}

#[test]
fn a_document_with_no_pages_is_refused() {
    let objs = vec![(1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()), (2, b"<< /Type /Pages /Kids [] /Count 0 >>".to_vec())];
    assert_eq!(Document::open(assemble(&objs, 1, "")).err(), Some(PdfError::NoPages));
}

#[test]
fn a_quarter_turn_swaps_the_page_size() {
    assert_eq!(one_page("/Rotate 90").page_size(0).unwrap(), (100.0, 200.0));
    assert_eq!(one_page("/Rotate -90").page_size(0).unwrap(), (100.0, 200.0));
    assert_eq!(one_page("/Rotate 180").page_size(0).unwrap(), (200.0, 100.0));
}

#[test]
fn a_crop_box_narrows_the_visible_area() {
    let d = one_page("/CropBox [10 10 150 90]");
    assert_eq!(d.page(0).unwrap().bbox, [10.0, 10.0, 150.0, 90.0]);
    assert_eq!(d.page_size(0).unwrap(), (140.0, 80.0));
}

#[test]
fn a_crop_box_is_clipped_to_the_media_box() {
    assert_eq!(one_page("/CropBox [-50 -50 500 500]").page(0).unwrap().bbox, [0.0, 0.0, 200.0, 100.0]);
}

#[test]
fn a_crop_box_outside_the_media_box_is_ignored() {
    assert_eq!(one_page("/CropBox [300 300 400 400]").page(0).unwrap().bbox, [0.0, 0.0, 200.0, 100.0]);
}

#[test]
fn a_degenerate_media_box_falls_back_to_letter() {
    assert_eq!(one_page("/MediaBox [0 0 0.5 10]").page_size(0).unwrap(), (612.0, 792.0));
}

#[test]
fn page_matrix_maps_user_space_to_pixels_with_y_down() {
    let d = one_page("");
    let m = d.page_matrix(0, 1.0).unwrap();
    assert_eq!(m.apply(0.0, 100.0), (0.0, 0.0));
    assert_eq!(m.apply(200.0, 0.0), (200.0, 100.0));
    let m2 = d.page_matrix(0, 2.0).unwrap();
    assert_eq!(m2.apply(0.0, 0.0), (0.0, 200.0));
}

#[test]
fn page_matrix_for_a_quarter_turn_swaps_the_axes() {
    let m = one_page("/Rotate 90").page_matrix(0, 1.0).unwrap();
    // the user point (0, 100) lands at the top-right of the rotated page: x = 100, y = 0
    assert_eq!(m.apply(0.0, 100.0), (100.0, 0.0));
}

#[test]
fn info_reads_the_metadata_and_the_header_version() {
    let info = "<< /Title <FEFF00480069> /Author (Ann) /Subject (Sub) /Creator (Cr) /Producer (Prod) >>";
    let mut bytes = build(PAGES, "", "", &[(100, info)], "/Info 100 0 R");
    bytes[5..8].copy_from_slice(b"1.7");
    let i = Document::open(bytes).unwrap().info();
    assert_eq!(i.title, "Hi");
    assert_eq!(i.author, "Ann");
    assert_eq!(i.subject, "Sub");
    assert_eq!(i.creator, "Cr");
    assert_eq!(i.producer, "Prod");
    assert_eq!(i.version, "1.7");
    assert_eq!(i.pages, 1);
    assert_eq!(i.form_fields, 0);
    assert!(!i.repaired);
}

#[test]
fn form_fields_give_dotted_names_kinds_and_values() {
    let objs = [
        (5, "<< /T (name) /FT /Tx /V (Ann) >>"),
        (6, "<< /T (addr) /Kids [7 0 R] >>"),
        (7, "<< /T (city) /FT /Ch /V [(Oslo) (Bergen)] >>"),
        (8, "<< /T (agree) /FT /Btn /V /Yes >>"),
    ];
    let d = Document::open(build(PAGES, "", "/AcroForm << /Fields [5 0 R 6 0 R 8 0 R] >>", &objs, "")).unwrap();
    assert_eq!(
        d.form_fields(),
        vec![
            FormField { name: "name".into(), kind: "text".into(), value: "Ann".into() },
            FormField { name: "addr.city".into(), kind: "choice".into(), value: "Oslo, Bergen".into() },
            FormField { name: "agree".into(), kind: "button".into(), value: "Yes".into() },
        ]
    );
    assert_eq!(d.info().form_fields, 3);
}

#[test]
fn a_document_without_a_form_has_no_fields() {
    assert!(one_page("").form_fields().is_empty());
}

#[test]
fn search_reports_the_page_of_each_hit() {
    let d = Document::open(simple(&["BT /F1 12 Tf 20 70 Td (Hello World) Tj ET", "BT /F1 12 Tf 20 70 Td [(Page) -500 (two)] TJ ET"])).unwrap();
    let hits = d.search("two", false);
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].0, 1);
    let first = d.search_page(0, "hello", false).unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].context, "Hello World");
}

#[test]
fn text_is_capped_and_pages_are_separated_by_form_feeds() {
    let d = Document::open(simple(&["BT /F1 12 Tf 20 70 Td (Hello World) Tj ET", "BT /F1 12 Tf 20 70 Td (Second) Tj ET"])).unwrap();
    assert_eq!(d.text(5), "Hello");
    assert_eq!(d.text(1000).matches('\u{c}').count(), 1);
}

#[test]
fn render_gives_pixels_at_the_scale_asked_for() {
    let d = one_page("");
    let r = d.render(0, 2.5, &BoxGlyphs).unwrap();
    assert_eq!((r.width, r.height), (500, 250));
    assert_eq!(r.rgba.len(), 500 * 250 * 4);
}

#[test]
fn render_clamps_the_scale_and_treats_nan_as_one() {
    let d = one_page("");
    let tiny = d.render(0, 0.001, &BoxGlyphs).unwrap();
    assert_eq!((tiny.width, tiny.height), (10, 5));
    let nan = d.render(0, f64::NAN, &BoxGlyphs).unwrap();
    assert_eq!((nan.width, nan.height), (200, 100));
}

#[test]
fn render_refuses_a_page_with_too_many_pixels() {
    let d = Document::open(build("<< /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 2000 2000] >>", "", "", &[], "")).unwrap();
    assert_eq!(d.render(0, 16.0, &BoxGlyphs).err(), Some(PdfError::TooLarge));
}

#[test]
fn render_paints_the_page_content_in_device_space() {
    let content = stream("", b"0 0 1 rg 10 10 50 20 re f");
    let bytes = build(PAGES, "/Contents 4 0 R", "", &[(4, std::str::from_utf8(&content).unwrap())], "");
    let d = Document::open(bytes).unwrap();
    let r = d.render(0, 1.0, &BoxGlyphs).unwrap();
    // user (30, 30) is device (30, 70): inside the blue rectangle, which covers y 60..80 on the device
    let i = (70 * 200 + 30) * 4;
    assert_eq!(&r.rgba[i..i + 4], &[0, 0, 255, 255]);
    let outside = (5 * 200 + 5) * 4;
    assert_eq!(&r.rgba[outside..outside + 4], &[255, 255, 255, 255]);
    assert!(r.unsupported.is_empty());
}

