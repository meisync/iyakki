// The names of the moved module the test used to take from it with `use super::*` (the module lives in `iyakki-chatrun` now): a glob, so the test's own imports win.
#![allow(unused_imports)]
mod moved_names {
    pub use std::path::{Path, PathBuf};
}
use moved_names::*;
use iyakki_chatrun::apps::browser_report::*;

    #[test]
    fn a_report_keeps_the_host_and_the_notes_but_not_paths_queries_or_tokens() {
        let notes = vec!["script error in https://cdn.example.org/app.js?token=SECRET#x: x is not defined".to_string(), "blocked https://ads.example.net/t.js?id=7".to_string()];
        let l = line(1700000000, "shop.example.org", 200, true, "reader", &notes);
        assert!(l.contains("shop.example.org") && l.contains("x is not defined") && l.contains("https://cdn.example.org/app.js x is not defined"), "{l}");
        assert!(!l.contains("SECRET") && !l.contains("token") && !l.contains("id=7"), "{l}");
        let v: serde_json::Value = serde_json::from_str(&l).unwrap();
        assert_eq!(v["host"], "shop.example.org");
        assert_eq!(v["notes"].as_array().unwrap().len(), 2);
        // many notes are cut
        let many: Vec<String> = (0..50).map(|i| format!("note {i}")).collect();
        let l = line(1, "a.org", 404, false, "reader", &many);
        assert_eq!(serde_json::from_str::<serde_json::Value>(&l).unwrap()["notes"].as_array().unwrap().len(), MAX_NOTES);
    }

    #[test]
    fn the_file_keeps_the_last_hundred_lines_and_a_name_cannot_leave_the_folder() {
        let d = std::env::temp_dir().join(format!("iyakki-brreport-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let p = file_for(&d, "../evil/amy");
        assert_eq!(p.parent().unwrap(), d.as_path());
        for i in 0..130 {
            append(&p, &line(i, "a.org", 200, true, "reader", &[])).unwrap();
        }
        let text = std::fs::read_to_string(&p).unwrap();
        assert_eq!(text.lines().count(), KEEP);
        assert!(text.lines().next().unwrap().contains("\"at\":30"), "the oldest 30 were dropped");
    }
