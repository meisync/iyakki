//! The two time words of the FLOWS pages (the same text as the native tile's `flows_view`, which the agent cannot use; a test in `iyakki-apps` keeps them equal).

/// `just now`, `12s ago`, `3m ago`, `2h ago`, `4d ago`.
pub fn ago_text(ms: i64) -> String {
    let s = (ms / 1000).max(0);
    match s {
        0..=1 => "just now".into(),
        2..=59 => format!("{s}s ago"),
        60..=3599 => format!("{}m ago", s / 60),
        86_400.. => format!("{}d ago", s / 86_400),
        _ => format!("{}h ago", s / 3600),
    }
}

/// `850 ms`, `1.5 s`, `2m 5s`, `1h 3m`.
pub fn dur_text(ms: i64) -> String {
    let ms = ms.max(0);
    match ms {
        0..=999 => format!("{ms} ms"),
        1000..=59_999 => format!("{:.1} s", ms as f64 / 1000.0),
        60_000..=3_599_999 => format!("{}m {}s", ms / 60_000, ms % 60_000 / 1000),
        _ => format!("{}h {}m", ms / 3_600_000, ms % 3_600_000 / 60_000),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_words_read_like_the_native_tile() {
        assert_eq!(ago_text(0), "just now");
        assert_eq!(ago_text(5_000), "5s ago");
        assert_eq!(ago_text(180_000), "3m ago");
        assert_eq!(ago_text(7_200_000), "2h ago");
        assert_eq!(ago_text(3 * 86_400_000), "3d ago");
        assert_eq!(dur_text(850), "850 ms");
        assert_eq!(dur_text(1500), "1.5 s");
        assert_eq!(dur_text(125_000), "2m 5s");
        assert_eq!(dur_text(3_780_000), "1h 3m");
    }
}
