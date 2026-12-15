// The names of the moved module the test used to take from it with `use super::*` (the module lives in `iyakki-chatrun` now): a glob, so the test's own imports win.
#![allow(unused_imports)]
mod moved_names {
    pub use std::collections::BTreeMap;
    pub use serde::{Deserialize, Serialize};
    pub use iyakki_chatrun::apps::chat_port::UserData;
}
use moved_names::*;
use iyakki_chatrun::apps::browser_data::*;

    #[test]
    fn visits_count_and_the_most_visited_and_most_recent_come_out_right() {
        let mut d = Data::default();
        d.visit("https://a.example/", "A", 100);
        d.visit("https://b.example/", "B", 200);
        d.visit("https://a.example/", "A page", 300);
        d.visit("", "nothing", 400);
        assert_eq!(d.history.len(), 2);
        assert_eq!(d.top_sites(5)[0].url, "https://a.example/");
        assert_eq!((d.top_sites(5)[0].visits, d.top_sites(5)[0].title.as_str()), (2, "A page"));
        assert_eq!(d.recent(1)[0].url, "https://a.example/");
        assert_eq!(d.search_history("page", 5).len(), 1);
        assert_eq!(d.search_history("example b", 5).len(), 1, "every word must appear, in the title or the address");
        d.forget("https://a.example/");
        assert_eq!(d.history.len(), 1);
        d.clear_history();
        assert!(d.history.is_empty());
    }

    #[test]
    fn the_history_is_capped_and_forgets_the_oldest() {
        let mut d = Data::default();
        for i in 0..HISTORY_MAX + 50 {
            d.visit(&format!("https://x.example/{i}"), "", i as i64);
        }
        assert_eq!(d.history.len(), HISTORY_MAX);
        assert!(!d.history.iter().any(|v| v.url.ends_with("/0")) && d.history.iter().any(|v| v.url.ends_with(&format!("/{}", HISTORY_MAX + 49))));
    }

    #[test]
    fn bookmarks_toggle_group_into_folders_and_round_trip_through_html() {
        let mut d = Data::default();
        assert!(d.toggle_bookmark("https://rust-lang.org/", "Rust & more"));
        assert!(d.toggle_bookmark("https://docs.rs/", ""));
        d.set_folder("https://rust-lang.org/", "Dev <tools>");
        assert!(d.is_bookmarked("https://docs.rs/"));
        assert_eq!(d.bookmarks[1].title, "docs.rs", "no title falls back to the site");
        let folders = d.bookmark_folders();
        assert_eq!(folders.iter().map(|(f, v)| (f.as_str(), v.len())).collect::<Vec<_>>(), vec![("", 1), ("Dev <tools>", 1)]);
        let html = d.export_html();
        assert!(html.contains("Rust &amp; more") && html.contains("Dev &lt;tools&gt;"));
        let mut e = Data::default();
        assert_eq!(e.import_html(&html), 2);
        let find = |url: &str| e.bookmarks.iter().find(|b| b.url == url).cloned().expect("imported");
        assert_eq!((find("https://rust-lang.org/").title, find("https://rust-lang.org/").folder), ("Rust & more".to_string(), "Dev <tools>".to_string()));
        assert_eq!((find("https://docs.rs/").title, find("https://docs.rs/").folder), ("docs.rs".to_string(), String::new()));
        assert_eq!(e.import_html(&html), 0, "the same file again adds nothing");
        assert!(!d.toggle_bookmark("https://docs.rs/", ""), "toggling again removes it");
        let mut f = Data::default();
        assert_eq!(f.import_html("<a href=\"javascript:alert(1)\">x</a><a href=\"file:///etc/passwd\">y</a><a href=\"https://ok.example/\">ok</a>"), 1, "only web addresses are imported");
    }

    #[test]
    fn suggestions_put_bookmarks_first_and_addresses_that_start_with_the_text_before_the_rest() {
        let mut d = Data::default();
        d.visit("https://www.rust-lang.org/", "Rust Programming Language", 10);
        d.visit("https://docs.rs/", "Docs.rs: Rust packages", 20);
        d.visit("https://docs.rs/", "Docs.rs: Rust packages", 21);
        d.visit("https://example.org/rust-story", "A story", 30);
        d.toggle_bookmark("https://blog.example/rusty", "Rusty blog");
        let s = d.suggestions("rust", 10);
        assert_eq!(s[0], Suggestion { title: "Rusty blog".into(), url: "https://blog.example/rusty".into(), bookmark: true });
        assert_eq!(s[1].url, "https://www.rust-lang.org/", "the address that starts with the text comes before the others");
        assert_eq!(s.len(), 4);
        assert!(d.suggestions("r", 10).is_empty(), "one letter is too little to guess from");
        assert_eq!(d.suggestions("rust", 2).len(), 2, "capped");
        assert_eq!(d.suggestions("docs rust", 10).len(), 1, "all words must match");
    }

    #[test]
    fn folders_are_made_filled_renamed_merged_and_deleted_without_losing_bookmarks() {
        let mut d = Data::default();
        d.toggle_bookmark("https://a.org/", "A");
        d.toggle_bookmark("https://b.org/", "B");
        assert_eq!(d.new_folder("Work").unwrap(), "Work");
        assert!(d.new_folder("Work").unwrap_err().contains("already"));
        assert!(d.new_folder("  ").is_err());
        assert_eq!(d.bookmark_folders().iter().map(|(f, v)| (f.as_str(), v.len())).collect::<Vec<_>>(), vec![("", 2), ("Work", 0)], "an empty folder is listed");
        assert_eq!(d.move_bookmark("https://a.org/", "Work"), Ok(true));
        assert_eq!(d.move_bookmark("https://b.org/", "Reading"), Ok(true), "a new name makes the folder");
        assert_eq!(d.move_bookmark("https://nowhere/", "Work"), Ok(false));
        assert_eq!(d.folder_names(), vec!["Reading".to_string(), "Work".to_string()]);
        assert_eq!(d.rename_folder("Reading", "Work").unwrap(), 1, "renaming onto a folder merges");
        assert_eq!(d.bookmark_folders().len(), 1);
        assert!(d.rename_folder("Nope", "X").is_err() && d.rename_folder("Work", "").is_err());
        assert_eq!(d.delete_folder("Work").unwrap(), 2);
        assert!(d.bookmarks.iter().all(|b| b.folder.is_empty()) && d.folders.is_empty(), "the bookmarks are still there, at the top");
        assert_eq!(d.move_bookmark("https://a.org/", "-"), Ok(true));
        for i in 0..FOLDERS_MAX {
            let _ = d.new_folder(&format!("f{i}"));
        }
        assert!(d.new_folder("one more").unwrap_err().contains("at most"));
        assert_eq!(d.new_folder(&format!("long{}", "x".repeat(200))).map(|n| n.len()).unwrap_or(0), 0);
    }

    #[test]
    fn typed_commands_split_into_words_and_quotes_keep_spaces() {
        assert_eq!(command_words("folder move Work"), vec!["folder", "move", "Work"]);
        assert_eq!(command_words("folder rename \"Old name\" \"New one\""), vec!["folder", "rename", "Old name", "New one"]);
        assert_eq!(command_words("  a   b  "), vec!["a", "b"]);
        assert_eq!(command_words("x \"\""), vec!["x", ""]);
        assert!(command_words("").is_empty());
    }

    #[test]
    fn zoom_is_remembered_per_site_and_steps_like_other_browsers() {
        let mut d = Data::default();
        assert_eq!(d.zoom_for("a.example"), 1.0);
        d.set_zoom("a.example", 1.5);
        assert_eq!(d.zoom_for("a.example"), 1.5);
        assert_eq!(d.zoom_for("b.example"), 1.0);
        d.set_zoom("a.example", 1.0);
        assert!(d.zoom.is_empty(), "back to normal is not kept");
        assert_eq!(zoom_step(1.0, true), 1.1);
        assert_eq!(zoom_step(1.0, false), 0.9);
        assert_eq!(zoom_step(3.0, true), 3.0);
        assert_eq!(zoom_step(0.5, false), 0.5);
        let mut z = 1.0;
        for _ in 0..20 {
            z = zoom_step(z, true);
        }
        assert_eq!(z, ZOOM_MAX);
        assert_eq!(host_of("https://user@Example.com:8080/a?b#c"), "Example.com:8080");
    }

    #[test]
    fn downloads_are_listed_newest_first_and_capped() {
        let mut d = Data::default();
        for i in 0..DOWNLOADS_MAX + 5 {
            d.add_download(Download { url: format!("https://x/{i}"), name: format!("f{i}"), bytes: 1, at: i as i64, status: "saved".into() });
        }
        assert_eq!(d.downloads.len(), DOWNLOADS_MAX);
        assert_eq!(d.downloads[0].name, format!("f{}", DOWNLOADS_MAX + 4));
    }
