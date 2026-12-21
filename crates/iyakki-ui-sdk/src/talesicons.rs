//! Lane talesui (owner, 2026-12-16): which line icon a control of the Tales toolbar wears. The words stay the control's name for the screen reader,
//! `input click "LABEL"` and the chat tools; only the drawn face gets the picture. The icons are the ones of [`crate::icons`] and [`crate::navicons`].

/// The icon for a Tales control by its label, or `None` for a label with no picture. A label may carry a value after a colon ("Voice: x") or a number
/// ("Versions (2)"); only the first word decides ("Remove" and "Add" are the favourite toggle, which is a heart both ways).
pub fn icon_for(label: &str) -> Option<&'static str> {
    if label == "Add to favourites" || label == "Remove from favourites" {
        return Some("heart");
    }
    if label == "Play saved sound" {
        return Some("speaker");
    }
    let first = label.split([':', ' ', '(']).find(|w| !w.is_empty())?;
    Some(match first {
        "Read" | "Resume" => "play",
        "Pause" => "pause",
        "Previous" => "skip-back",
        "Next" => "skip-forward",
        "Replay" => "refresh",
        "Stop" => "stop",
        "Voice" => "speaker",
        "Speed" => "gauge",
        "Save" => "save",
        "Make" if label == "Make PDF" => "pdf",
        "Make" => "picture",
        "Delete" => "trash",
        "Change" => "edit",
        "Versions" => "clock",
        "Back" => "chevron-left",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::icon_for;
    use crate::icons::shapes;

    const LABELS: [(&str, &str); 17] = [
        ("Read", "play"),
        ("Resume", "play"),
        ("Pause", "pause"),
        ("Previous sentence", "skip-back"),
        ("Next sentence", "skip-forward"),
        ("Replay", "refresh"),
        ("Stop reading", "stop"),
        ("Stop writing", "stop"),
        ("Voice: Kokoro · bm_george", "speaker"),
        ("Speed: 1.0x", "gauge"),
        ("Save story", "save"),
        ("Add to favourites", "heart"),
        ("Make PDF", "pdf"),
        ("Delete story", "trash"),
        ("Change it", "edit"),
        ("Versions (2)", "clock"),
        ("Back", "chevron-left"),
    ];

    #[test]
    fn every_tales_control_has_an_icon_that_draws() {
        for (l, want) in LABELS {
            assert_eq!(icon_for(l), Some(want), "{l}");
            assert!(shapes(want).is_some_and(|s| !s.is_empty()), "{want} has no shapes");
        }
        assert_eq!(icon_for("Make pictures"), Some("picture"));
        assert_eq!(icon_for("Play saved sound"), Some("speaker"));
        assert_eq!(icon_for("Remove from favourites"), Some("heart"));
        assert_eq!(icon_for("Something else"), None);
    }

    #[test]
    fn the_new_glyphs_stay_inside_the_unit_box_and_are_listed() {
        use crate::path::Seg;
        for n in ["skip-back", "skip-forward", "gauge", "save", "pdf"] {
            assert!(crate::navicons::NAV_NAMES.contains(&n), "{n} not listed");
            for sh in shapes(n).unwrap() {
                assert!(!sh.segs.is_empty());
                for s in &sh.segs {
                    let pts: Vec<(f32, f32)> = match *s {
                        Seg::Move(x, y) | Seg::Line(x, y) => vec![(x, y)],
                        Seg::Cubic(a, b, c, d, e, f) => vec![(a, b), (c, d), (e, f)],
                        _ => vec![],
                    };
                    for (x, y) in pts {
                        assert!((-0.001..=1.001).contains(&x) && (-0.001..=1.001).contains(&y), "{n}: ({x}, {y})");
                    }
                }
            }
        }
    }
}
