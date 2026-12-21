//! Picture text as models really send it (KI-30100).
use crate::image::{decode_picture_text, sniff, Kind};

const PNG_B64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

fn ok(s: &str) -> Vec<u8> {
    decode_picture_text(s).unwrap_or_else(|e| panic!("{s:?}: {e}"))
}

#[test]
fn whitespace_missing_padding_url_safe_prefix_and_quotes_all_decode_to_the_same_bytes() {
    let want = ok(PNG_B64);
    assert_eq!(sniff(&want), Kind::Png);
    let nopad = PNG_B64.trim_end_matches('=');
    assert_eq!(ok(nopad), want, "missing padding");
    let wrapped: String = PNG_B64.as_bytes().chunks(20).map(|c| std::str::from_utf8(c).unwrap()).collect::<Vec<_>>().join("\n");
    assert_eq!(ok(&wrapped), want, "line breaks");
    assert_eq!(ok(&format!("  {wrapped}\r\n")), want);
    assert_eq!(ok(&PNG_B64.replace('+', "-").replace('/', "_")), want, "url-safe alphabet");
    assert_eq!(ok(&format!("data:image/png;base64,{PNG_B64}")), want, "data prefix");
    assert_eq!(ok(&format!("\"data:image/png;base64,{nopad}\"")), want, "quoted data address, no padding");
    assert_eq!(ok(&format!("`{PNG_B64}`")), want, "backticks");
    assert_eq!(ok(&format!("'{PNG_B64}'")), want, "single quotes");
    assert_eq!(ok(&format!("```\n{wrapped}\n```")), want, "fence");
    assert_eq!(ok(&PNG_B64.replace("AAAA", "AAAA\\n")), ok(PNG_B64.replace("AAAA", "AAAA\\n").as_str()));
}

#[test]
fn a_cut_off_string_tells_the_model_what_to_do() {
    for bad in [format!("{}...", &PNG_B64[..40]), format!("{}\u{2026}", &PNG_B64[..40]), PNG_B64[..41].to_string(), "!!!not base64!!!".to_string(), String::new(), "data:image/png;base64".to_string()] {
        let e = decode_picture_text(&bad).unwrap_err();
        assert!(e.contains("show_svg") && e.contains("path") && e.contains("base64"), "{bad:?}: {e}");
    }
    let e = decode_picture_text(&PNG_B64[..41]).unwrap_err();
    assert!(e.contains("cut off"), "{e}");
}
