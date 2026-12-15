// The names of the moved module the test used to take from it with `use super::*` (the module lives in `iyakki-chatrun` now): a glob, so the test's own imports win.
#![allow(unused_imports)]
mod moved_names {
    pub use std::path::PathBuf;
    pub use std::sync::Arc;
    pub use iyakki_shared::settingstools::{Entry};
    pub use iyakki_shared::settingstools::{no_args};
    pub use iyakki_chatrun::apps::chat_settings::Env;
    pub use serde_json::{json, Value};
}
use moved_names::*;
use iyakki_chatrun::apps::chat_hostname::*;

    use iyakki_shared::agent::Tools;
    use std::sync::Mutex;

    fn panel(tag: &str, cmdline: &'static str) -> (Panel, Arc<Mutex<Vec<String>>>, PathBuf) {
        let d = std::env::temp_dir().join(format!("iyakki-hosttool-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let applied = Arc::new(Mutex::new(Vec::new()));
        let a2 = applied.clone();
        let p = Panel { conf: d.join("system.conf"), etc: d.join("hostname"), cmdline: Arc::new(move || cmdline.to_string()), current: Arc::new(|| "old-name".to_string()), apply: Arc::new(move |n, f| {
            a2.lock().unwrap().push(n.to_string());
            std::fs::write(f, format!("{n}\n")).map_err(|e| e.to_string())
        }) };
        (p, applied, d)
    }

    fn env(d: &std::path::Path, admin: bool) -> (Env, Arc<Mutex<Vec<String>>>) {
        let log = Arc::new(Mutex::new(Vec::new()));
        let l2 = log.clone();
        let settings = Arc::new(Mutex::new(iyakki_shared::settings::SettingsStore::open(&d.join("settings.json")).unwrap()));
        (Env { dir: d.to_path_buf(), user: "admin".into(), admin, settings: iyakki_shared::settings_ref::SettingsRef::of_store(&settings), audit: Arc::new(move |a, b| l2.lock().unwrap().push(format!("{a} {b}"))) }, log)
    }

    #[test]
    fn the_status_is_free_the_change_asks_and_is_for_administrators_only() {
        let (p, _, d) = panel("defs", "quiet");
        let (e, _) = env(&d, true);
        let ents = entries_with(&e, p.clone());
        let names: Vec<&str> = ents.iter().map(|x| x.name).collect();
        assert_eq!(names, TOOLS);
        let st = ents.iter().find(|x| x.name == "host_name_status").unwrap();
        let set = ents.iter().find(|x| x.name == "host_name_set").unwrap();
        assert_eq!(st.risk, iyakki_shared::agent::Risk::Safe);
        assert_eq!(set.risk, iyakki_shared::agent::Risk::Ask);
        assert!(set.admin_only && !st.admin_only);
        let said = (st.call)(&json!({})).unwrap();
        assert!(said.contains("old-name") && said.contains("No name is kept"), "{said}");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_rename_is_checked_kept_applied_and_audited_and_a_refusal_changes_nothing() {
        let (p, applied, d) = panel("set", "quiet");
        let (e, log) = env(&d, true);
        let ents = entries_with(&e, p.clone());
        let set = ents.iter().find(|x| x.name == "host_name_set").unwrap();
        for bad in [json!({}), json!({"name": ""}), json!({"name": "Kitchen"}), json!({"name": "-x"}), json!({"name": "a b"}), json!({"name": "x".repeat(64)})] {
            assert!((set.refusal.as_ref().unwrap())(&bad).is_some(), "{bad}");
            assert!((set.call)(&bad).is_err(), "{bad}");
        }
        assert!(applied.lock().unwrap().is_empty() && !p.conf.exists(), "nothing was written by a refusal");
        assert_eq!((set.preview.as_ref().unwrap())(&json!({"name": "kitchen-mac"})), "Now: old-name\nAfter: kitchen-mac");
        let said = (set.call)(&json!({"name": "kitchen-mac"})).unwrap();
        assert!(said.contains("kitchen-mac"), "{said}");
        assert_eq!(applied.lock().unwrap().as_slice(), ["kitchen-mac"]);
        assert_eq!(std::fs::read_to_string(&p.etc).unwrap(), "kitchen-mac\n");
        assert_eq!(crate::hostname::saved(&p.conf).as_deref(), Some("kitchen-mac"));
        assert_eq!(log.lock().unwrap().as_slice(), ["hostname.apply kitchen-mac"]);
        // the status now says what is kept
        let st = ents.iter().find(|x| x.name == "host_name_status").unwrap();
        assert!((st.call)(&json!({})).unwrap().contains("Kept for the next starts: kitchen-mac"));
        // an apply that fails says the name was kept anyway
        let mut failing = p.clone();
        failing.apply = Arc::new(|_, _| Err("not allowed".into()));
        let ents = entries_with(&e, failing);
        let set = ents.iter().find(|x| x.name == "host_name_set").unwrap();
        assert!((set.call)(&json!({"name": "second-name"})).unwrap_err().contains("kept for the next starts, but not applied now"));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_name_fixed_by_the_boot_option_is_said_and_never_changed() {
        let (p, applied, d) = panel("locked", "quiet iyakki.hostname=lab-pc");
        let (e, _) = env(&d, true);
        let ents = entries_with(&e, p.clone());
        let set = ents.iter().find(|x| x.name == "host_name_set").unwrap();
        assert!((set.refusal.as_ref().unwrap())(&json!({"name": "other"})).unwrap().contains("iyakki.hostname=lab-pc"));
        assert!((set.call)(&json!({"name": "other"})).unwrap_err().contains("fixed by the boot option"));
        assert!(applied.lock().unwrap().is_empty() && !p.conf.exists());
        let st = ents.iter().find(|x| x.name == "host_name_status").unwrap();
        assert!((st.call)(&json!({})).unwrap().contains("cannot be changed here"));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn the_tools_are_in_the_prompt_and_the_frame_hides_the_change_from_an_ordinary_account() {
        for n in TOOLS {
            assert!(PROMPT_RULE.contains(n));
        }
        let (p, _, d) = panel("frame", "quiet");
        let (e, _) = env(&d, false);
        let frame = iyakki_shared::settingstools::SettingsTools::new(Arc::new(NoInner), false, entries_with(&e, p));
        let defs = frame.defs();
        assert!(defs.iter().any(|x| x.spec.name == "host_name_status") && !defs.iter().any(|x| x.spec.name == "host_name_set"), "{:?}", defs.iter().map(|x| &x.spec.name).collect::<Vec<_>>());
        let _ = std::fs::remove_dir_all(d);
    }

    struct NoInner;
    impl Tools for NoInner {
        fn defs(&self) -> Vec<iyakki_shared::agent::ToolDef> {
            vec![]
        }
        fn call(&self, n: &str, _: &Value) -> Result<String, String> {
            Err(format!("unknown {n}"))
        }
        fn describe(&self, n: &str, _: &Value) -> String {
            n.into()
        }
    }
