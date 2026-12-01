// The names of the moved module the test used to take from it with `use super::*` (the module lives in `iyakki-chatrun` now): a glob, so the test's own imports win.
#![allow(unused_imports)]
mod moved_names {
    pub use std::collections::BTreeSet;
    pub use iyakki_web::SearchEngine;
    pub use iyakki_chatrun::apps::chat_port::UserData;
}
use moved_names::*;
use iyakki_chatrun::apps::browser_config::*;

    use crate::apps::tests::cx_with_admin_store;

    #[test]
    fn the_defaults_have_everything_on_scripts_included() {
        let c = BrowserConfig::default();
        assert!(c.js_all && c.images && c.styles && c.cookies);
        assert!(c.scripts_for("a.org"));
    }

    #[test]
    fn choices_are_saved_per_user_and_read_back_and_bad_files_fall_back_to_defaults() {
        let cx = cx_with_admin_store("bcfg1");
        assert_eq!(load(&cx), BrowserConfig::default());
        let mut c = BrowserConfig { js_all: true, images: false, search: SearchEngine::DuckDuckGo, ..BrowserConfig::default() };
        c.js_sites.insert("a.org".into());
        save(&cx, &c);
        assert_eq!(load(&cx), c);
        assert!(c.scripts_for("anything.example"), "all sites");
        // another user has their own
        let mut other = cx.clone();
        other.session.user = "amy".into();
        assert_eq!(load(&other), BrowserConfig::default());
        // a damaged file does no harm
        std::fs::write(iyakki_chatrun::apps::browser_config::path(&cx), "{ not json").unwrap();
        assert_eq!(load(&cx), BrowserConfig::default());
        std::fs::write(iyakki_chatrun::apps::browser_config::path(&cx), r#"{"js_sites":["ok.org","bad host!","../x"],"images":"yes"}"#).unwrap();
        let d = load(&cx);
        assert_eq!(d.js_sites.iter().cloned().collect::<Vec<_>>(), vec!["ok.org".to_string()], "only valid host names");
        assert!(d.images, "a value of the wrong type is ignored");
    }

    #[test]
    fn the_first_versions_site_list_is_carried_over() {
        let cx = cx_with_admin_store("bcfg2");
        std::fs::write(iyakki_chatrun::apps::browser_config::old_sites_path(&cx), r#"["old.org"]"#).unwrap();
        let c = load(&cx);
        assert!(c.scripts_for("old.org"));
        assert!(c.js_sites.contains("old.org"), "the old list is carried into the allowed sites");
        assert!(c.images && c.styles);
    }
