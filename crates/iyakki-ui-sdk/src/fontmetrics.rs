//! The advance of each letter of the built-in fonts, as a table the core can lay text out with (KI-9982). The pixel canvas draws with the
//! real font; a layout made elsewhere (the core's page layout, a client with no font file) must use the same widths or gaps are uneven,
//! words run together and a Find box covers part of a word. The table is data (`fontmetrics_data.rs`, in 1/1000 of the size per letter),
//! written by the ignored test `fontmetrics_tests::write_the_table` from the fonts themselves, and a test compares it with the canvas.
//! It holds the default families; a person's chosen family changes the drawn width by a few percent, which only moves a gap, never a word.

use crate::canvas::TextStyle;

include!("fontmetrics_data.rs");

fn table(style: TextStyle) -> &'static [(char, u16)] {
    match style {
        TextStyle::Regular | TextStyle::Italic => REGULAR,
        TextStyle::Bold => BOLD,
        TextStyle::Mono => MONO,
    }
}

/// A letter's width in units of the text size (1.0 is one size). Letters the table lacks: a combining mark is 0, a wide script and an
/// emoji are one size, anything else the fixed estimate of [`crate::list::approx_measure`].
pub fn advance_em(c: char, style: TextStyle) -> f32 {
    let t = table(style);
    if let Ok(i) = t.binary_search_by_key(&c, |(k, _)| *k) {
        return f32::from(t[i].1) / 1000.0;
    }
    match c as u32 {
        0x300..=0x36F | 0x200B..=0x200F | 0xFE00..=0xFE0F => 0.0,
        0x1100..=0x11FF | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFF00..=0xFF60 | 0x1F300..=0x1FAFF => 1.0,
        _ => crate::list::approx_measure(1.0, "x", style),
    }
}

/// The width of `s` set at `size` in the built-in font of `style`: the measure to lay a page out with so it is drawn as it was laid out.
pub fn font_measure(size: f32, s: &str, style: TextStyle) -> f32 {
    s.chars().map(|c| advance_em(c, style)).sum::<f32>() * size
}
