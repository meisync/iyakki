use super::*;
use crate::filter::zlib_stored;
use crate::tests_support::*;

#[test]
fn find_returns_the_first_match_at_or_after_from() {
    assert_eq!(find(b"abcabc", b"bc", 0), Some(1));
    assert_eq!(find(b"abcabc", b"bc", 2), Some(4));
    assert_eq!(find(b"abcabc", b"bc", 5), None);
    assert_eq!(find(b"xxab", b"ab", 0), Some(2));
}

#[test]
fn find_rejects_empty_and_longer_needles() {
    assert_eq!(find(b"abc", b"", 0), None);
    assert_eq!(find(b"ab", b"abc", 0), None);
    assert_eq!(find(b"abc", b"zz", 0), None);
}

#[test]
fn rfind_returns_the_last_match() {
    assert_eq!(rfind(b"abcabc", b"bc"), Some(4));
    assert_eq!(rfind(b"abcabc", b"ab"), Some(3));
    assert_eq!(rfind(b"abc", b"zz"), None);
    assert_eq!(rfind(b"a", b"abc"), None);
}

#[test]
fn data_without_a_pdf_header_is_not_pdf() {
    assert_eq!(File::open(b"hello world".to_vec()).err(), Some(PdfError::NotPdf));
    // the header must be within the first 1100 bytes
    let mut late = vec![b' '; 1100];
    late.extend_from_slice(b"%PDF-1.4\n");
    assert_eq!(File::open(late).err(), Some(PdfError::NotPdf));
}

#[test]
fn a_header_without_structure_is_damaged_with_no_catalog() {
    assert_eq!(File::open(b"%PDF-1.4\n%%EOF\n".to_vec()).err(), Some(PdfError::Damaged("no document catalog was found".into())));
}

#[test]
fn an_encrypted_file_is_refused_with_its_own_error() {
    let objs = vec![(1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()), (2, b"<< /Type /Pages /Kids [] /Count 0 >>".to_vec())];
    assert_eq!(File::open(assemble(&objs, 1, "/Encrypt 9 0 R")).err(), Some(PdfError::Encrypted));
}

fn reference_objects() -> Vec<u8> {
    let objs = vec![
        (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
        (2, b"<< /Type /Pages /Kids [] /Count 0 >>".to_vec()),
        (3, b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec()),
        (7, b"8 0 R".to_vec()),
        (8, b"7 0 R".to_vec()),
        (9, b"3 0 R".to_vec()),
    ];
    assemble(&objs, 1, "")
}

#[test]
fn a_clean_file_is_not_repaired_and_objects_load() {
    let f = File::open(simple(&["BT ET"])).unwrap();
    assert!(!f.repaired);
    assert_eq!(f.load(1).dict().and_then(|d| d.get("Type")).and_then(|t| t.name()), Some("Catalog"));
    // number 50 is a free entry in the cross-reference table
    assert!(matches!(f.load(50), Obj::Null));
    assert!(matches!(f.load(9999), Obj::Null));
}

#[test]
fn a_reference_chain_resolves_and_a_loop_gives_null() {
    let f = File::open(reference_objects()).unwrap();
    assert!(matches!(f.resolve(&Obj::Ref(7, 0)), Obj::Null));
    let font = f.resolve(&Obj::Ref(9, 0));
    assert_eq!(font.dict().and_then(|d| d.get("BaseFont")).and_then(|b| b.name()), Some("Helvetica"));
}

#[test]
fn a_broken_startxref_falls_back_to_scanning_and_is_reported() {
    let s = String::from_utf8(simple(&["BT ET"])).unwrap();
    let at = s.rfind("startxref").unwrap();
    let broken = format!("{}startxref\n999999\n%%EOF\n", &s[..at]).into_bytes();
    let f = File::open(broken).unwrap();
    assert!(f.repaired);
    assert!(f.trailer.contains_key("Root"));
    assert_eq!(f.load(1).dict().and_then(|d| d.get("Type")).and_then(|t| t.name()), Some("Catalog"));
}

#[test]
fn an_incremental_update_wins_over_the_older_object() {
    let base = String::from_utf8(simple(&["BT ET"])).unwrap();
    let old_xref: usize = base[base.rfind("startxref\n").unwrap() + 10..].lines().next().unwrap().trim().parse().unwrap();
    let mut out = base.clone().into_bytes();
    let obj_at = out.len();
    out.extend_from_slice(b"3 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Courier >>\nendobj\n");
    let xref_at = out.len();
    out.extend_from_slice(format!("xref\n3 1\n{obj_at:010} 00000 n \ntrailer\n<< /Size 101 /Root 1 0 R /Prev {old_xref} >>\nstartxref\n{xref_at}\n%%EOF\n").as_bytes());
    let f = File::open(out).unwrap();
    assert!(!f.repaired);
    assert_eq!(f.load(3).dict().and_then(|d| d.get("BaseFont")).and_then(|b| b.name()), Some("Courier"));
    // the older trailer's entries are still there
    assert!(f.trailer.contains_key("Info"));
}

#[test]
fn an_xref_with_a_negative_subsection_count_is_repaired() {
    let mut data = b"%PDF-1.4\n".to_vec();
    data.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    data.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [] /Count 0 >>\nendobj\n");
    data.extend_from_slice(b"xref\n0 -1\ntrailer\n<< /Root 1 0 R >>\nstartxref\n9\n%%EOF\n");
    let f = File::open(data).unwrap();
    assert!(f.repaired);
    assert_eq!(f.trailer.get("Root").and_then(|r| if let Obj::Ref(n, _) = r { Some(*n) } else { None }), Some(1));
}

#[test]
fn the_budget_runs_out_and_is_given_back_by_reset() {
    let f = File::open(simple(&["BT ET"])).unwrap();
    assert!(!f.take_budget(usize::MAX));
    assert!(!f.take_budget(1));
    f.reset_budget();
    assert!(f.take_budget(1));
}

fn stream_file(dict: &str, data: &[u8]) -> (File, Obj) {
    let objs = vec![(1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()), (2, b"<< /Type /Pages /Kids [] /Count 0 >>".to_vec()), (5, stream(dict, data))];
    let f = File::open(assemble(&objs, 1, "")).unwrap();
    let o = f.load(5);
    (f, o)
}

#[test]
fn a_flate_stream_decodes_to_its_original_bytes() {
    let raw = zlib_stored(b"hello pdf");
    let (f, o) = stream_file("/Filter /FlateDecode", &raw);
    let d = f.stream_data(&o).unwrap();
    assert_eq!(d.data, b"hello pdf");
    assert!(d.image_filter.is_none());
}

#[test]
fn an_ascii_hex_stream_decodes_up_to_the_end_marker() {
    let (f, o) = stream_file("/Filter /ASCIIHexDecode", b"48656C6C6F>");
    assert_eq!(f.stream_data(&o).unwrap().data, b"Hello");
}

#[test]
fn an_unknown_filter_is_an_error_naming_it() {
    let (f, o) = stream_file("/Filter /Bogus", b"abc");
    assert_eq!(f.stream_data(&o).err(), Some(PdfError::Damaged("unknown stream filter Bogus".into())));
}

#[test]
fn a_jpeg_stream_is_left_to_the_image_decoder() {
    let raw = b"\xff\xd8junk";
    let (f, o) = stream_file("/Filter /DCTDecode", raw);
    let d = f.stream_data(&o).unwrap();
    assert_eq!(d.data, raw);
    assert_eq!(d.image_filter.map(|x| x.0), Some("DCTDecode".to_string()));
}

