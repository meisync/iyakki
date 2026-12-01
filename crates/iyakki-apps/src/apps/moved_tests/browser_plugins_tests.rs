// The names of the moved module the test used to take from it with `use super::*` (the module lives in `iyakki-chatrun` now): a glob, so the test's own imports win.
#![allow(unused_imports)]
mod moved_names {
    pub use std::path::PathBuf;
    pub use std::sync::Mutex;
    pub use iyakki_chatrun::apps::RunCx;
}
use moved_names::*;
use iyakki_chatrun::apps::browser_plugins::*;

    #[test]
    fn the_path_is_per_person_and_apply_hands_over_only_what_is_on_and_follows_the_file() {
        use iyakki_shared::browserplugins::{active, Kind, Plugin, PluginStore};
        let d = std::env::temp_dir().join(format!("iyakki-bp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        assert_ne!(path_for(&d, "alice"), path_for(&d, "bob"));
        assert_eq!(path_for(&d, "../x"), d.join("browser-plugins-..x.json"));
        let path = path_for(&d, "alice");
        apply_at(&path);
        assert!(active().is_empty());
        let s = PluginStore::open(&path);
        let p = s.add(Plugin { id: String::new(), name: "N".into(), kind: Kind::Style, sites: vec!["example.com".into()], body: "a{}".into(), at_end: false, enabled: false }).unwrap();
        apply_at(&path);
        assert!(active().is_empty(), "off until switched on");
        s.set_enabled(&p.id, true).unwrap();
        apply_at(&path);
        assert_eq!(active().len(), 1);
        s.remove(&p.id).unwrap();
        apply_at(&path);
        assert!(active().is_empty());
    }
