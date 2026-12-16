// The names of the moved module the test used to take from it with `use super::*` (the module lives in `iyakki-chatrun` now): a glob, so the test's own imports win.
#![allow(unused_imports)]
mod moved_names {
    pub use iyakki_shared::settingstools::{Entry};
    pub use crate::apps::chat_port::ChatPort;
    pub use iyakki_shared::settingstools::{arg_str, no_args};
    pub use iyakki_chatrun::apps::chat_settings::Env;
    pub use serde_json::json;
    pub use iyakki_chatrun::apps::browser_data as bd;
    pub use iyakki_chatrun::apps::browser_forms as bf;
}
use moved_names::*;
use iyakki_chatrun::apps::chat_port::CxChat;
use iyakki_agent::facets_h::RealServices as _;
use crate::apps::AppCx;
use iyakki_chatrun::apps::chat_browser_data::*;

    use crate::apps::tests::cx_with_admin_store;
    use iyakki_shared::agent::{Risk};
    use iyakki_shared::agent::{Tools};
    use iyakki_shared::settingstools::SettingsTools;
    use std::sync::{Arc, Mutex};

    struct NoTools;
    impl Tools for NoTools {
        fn defs(&self) -> Vec<iyakki_shared::agent::ToolDef> {
            vec![]
        }
        fn call(&self, name: &str, _a: &serde_json::Value) -> Result<String, String> {
            Err(format!("no tool {name}"))
        }
        fn describe(&self, name: &str, _a: &serde_json::Value) -> String {
            name.to_string()
        }
    }

    /// The rig of the older tests: this account chose plain files before its first sign-in (a new account is protected by default, F-VAULT-21).
    fn rig(tag: &str) -> (AppCx, SettingsTools, Arc<Mutex<Vec<String>>>) {
        rig_with(tag, true)
    }

    fn rig_with(tag: &str, plain: bool) -> (AppCx, SettingsTools, Arc<Mutex<Vec<String>>>) {
        let cx = cx_with_admin_store(tag);
        if plain {
            iyakki_shared::profilestore::set_choice(cx.data_dir(), "root", iyakki_shared::profilestore::Choice::Plain);
        }
        cx.services.on_login("root", "rootpass12", true);
        let audits = Arc::new(Mutex::new(Vec::new()));
        let a2 = audits.clone();
        let settings = Arc::new(Mutex::new(iyakki_shared::settings::SettingsStore::open(&cx.data_dir().join("settings.json")).unwrap()));
        let env = Env { dir: cx.data_dir().to_path_buf(), user: "root".into(), admin: true, settings: iyakki_shared::settings_ref::SettingsRef::of_store(&settings), audit: Arc::new(move |a, d| a2.lock().unwrap().push(format!("{a} {d}"))) };
        let t = SettingsTools::new(Arc::new(NoTools), true, entries(&CxChat(&cx), &env));
        (cx, t, audits)
    }

    #[test]
    fn reads_are_free_changes_ask_and_the_tools_do_what_the_browser_does() {
        let (cx, t, audits) = rig("chatbrowserdata");
        let defs = t.defs();
        for n in ["browser_bookmarks", "browser_history_search", "browser_zoom_status", "browser_profile_status"] {
            assert_eq!(defs.iter().find(|d| d.spec.name == n).unwrap().risk, Risk::Safe, "{n}");
        }
        for n in ["browser_bookmark_folder", "browser_zoom_set", "browser_profile_clear"] {
            assert_eq!(defs.iter().find(|d| d.spec.name == n).unwrap().risk, Risk::Ask, "{n}");
        }
        let mut d = bd::Data::default();
        d.toggle_bookmark("https://a.org/x", "Alpha");
        d.visit("https://b.org/page", "Bravo news", 5);
        bd::save(&cx, &d);
        // folders: made, filled by site, listed, renamed, deleted
        assert!(t.call("browser_bookmark_folder", &json!({"action": "new", "name": "Work"})).unwrap().contains("Work"));
        assert!(t.call("browser_bookmark_folder", &json!({"action": "move", "name": "Work", "site": "a.org"})).unwrap().contains("Moved 1"));
        assert_eq!(t.call("browser_bookmarks", &json!({})).unwrap(), "(top level): 0\nWork: 1");
        assert!(t.call("browser_bookmarks", &json!({"folder": "Work"})).unwrap().contains("Alpha (a.org)"));
        assert!(t.call("browser_bookmark_folder", &json!({"action": "move", "name": "Work", "site": "none.org"})).is_err());
        t.call("browser_bookmark_folder", &json!({"action": "rename", "name": "Work", "to": "Jobs"})).unwrap();
        assert!(t.call("browser_bookmark_folder", &json!({"action": "delete", "name": "Jobs"})).unwrap().contains("1 bookmarks"));
        assert_eq!(bd::load(&cx).bookmarks.len(), 1, "deleting a folder keeps the bookmark");
        // history: titles and sites, never the address path
        let r = t.call("browser_history_search", &json!({"query": "bravo"})).unwrap();
        assert!(r.contains("Bravo news (b.org)") && !r.contains("/page"), "{r}");
        assert!(t.call("browser_history_search", &json!({"query": "zzz"})).unwrap().contains("Nothing"));
        // zoom
        assert_eq!(t.call("browser_zoom_status", &json!({})).unwrap(), "Every site is at 100%.");
        t.call("browser_zoom_set", &json!({"site": "A.org", "percent": 150, "text_only": true})).unwrap();
        assert_eq!(t.call("browser_zoom_status", &json!({})).unwrap(), "a.org: 150% (text only)");
        assert_eq!(bd::load(&cx).zoom_for("a.org"), 1.5);
        t.call("browser_zoom_set", &json!({"site": "a.org", "percent": 100})).unwrap();
        assert!(bd::load(&cx).zoom.is_empty());
        assert!(t.refusal("browser_zoom_set", &json!({"site": "a b", "percent": 150})).is_some() && t.refusal("browser_zoom_set", &json!({"site": "a.org", "percent": 900})).is_some());
        // the saved name and address: field names only
        assert_eq!(t.call("browser_profile_status", &json!({})).unwrap(), "Nothing is kept.");
        let mut p = bf::Profile::default();
        p.set(bf::Field::Email, "ada@example.org").unwrap();
        p.set(bf::Field::Street, "12 Analytical Way").unwrap();
        bf::save(&cx, &p).unwrap();
        let r = t.call("browser_profile_status", &json!({})).unwrap();
        assert_eq!(r, "Kept: email, street.");
        assert!(!r.contains("ada") && !r.contains("Analytical"));
        t.call("browser_profile_clear", &json!({})).unwrap();
        assert!(bf::load(&cx).unwrap().is_empty());
        // page pictures
        let th = crate::apps::browser_thumbs::Thumbs::new(&thumbs_dir(&CxChat(&cx)));
        th.save("a.org", &tiny_skia::Pixmap::new(crate::apps::browser_thumbs::W, crate::apps::browser_thumbs::H).unwrap()).unwrap();
        assert_eq!(t.call("browser_thumbnails_status", &json!({})).unwrap(), "Pictures of often-visited pages are on; 1 kept.");
        t.call("browser_thumbnails_set", &json!({"mode": "off"})).unwrap();
        assert_eq!(t.call("browser_thumbnails_status", &json!({})).unwrap(), "Pictures of often-visited pages are off; 0 kept.");
        assert!(bd::load(&cx).thumbs_off);
        assert!(t.call("browser_thumbnails_set", &json!({"mode": "maybe"})).is_err());
        t.call("browser_thumbnails_set", &json!({"mode": "on"})).unwrap();
        assert!(!bd::load(&cx).thumbs_off);
        let log = audits.lock().unwrap().join("|");
        assert!(log.contains("settings.browser") && !log.contains("ada@example") && !log.contains("Analytical"), "{log}");
    }

    #[test]
    fn the_media_policy_is_read_free_and_changed_only_after_a_card_with_values_checked() {
        let (cx, t, audits) = rig("chatbrowsermediapol");
        let defs = t.defs();
        assert_eq!(defs.iter().find(|d| d.spec.name == "browser_media_policy_status").unwrap().risk, Risk::Safe);
        assert_eq!(defs.iter().find(|d| d.spec.name == "browser_media_policy_set").unwrap().risk, Risk::Ask);
        assert_eq!(t.call("browser_media_policy_status", &json!({})).unwrap(), "Video quality: Automatic (no limit). Add-on decoders: allowed.");
        assert!(t.call("browser_media_policy_set", &json!({"max_height": 999})).is_err(), "only the listed heights");
        assert!(t.call("browser_media_policy_set", &json!({})).is_err(), "something must be said");
        let r = t.call("browser_media_policy_set", &json!({"max_height": 720, "codecs": false})).unwrap();
        assert!(r.contains("up to 720 pixels tall") && r.contains("off"), "{r}");
        let b = crate::apps::browser_config::load(&cx);
        assert_eq!((b.video_max_height, b.codecs), (720, false));
        assert!(audits.lock().unwrap().iter().any(|l| l.contains("Video quality")), "audited");
    }

    #[test]
    fn hardware_video_decoding_is_read_free_and_changed_only_after_a_card_by_an_administrator_and_audited() {
        let (cx, t, _audits) = rig("chatbrowserhwdec");
        let defs = t.defs();
        assert_eq!(defs.iter().find(|d| d.spec.name == "browser_hw_decode_status").unwrap().risk, Risk::Safe);
        assert_eq!(defs.iter().find(|d| d.spec.name == "browser_hw_decode_set").unwrap().risk, Risk::Ask);
        assert!(t.call("browser_hw_decode_status", &json!({})).unwrap().starts_with("Hardware video decoding: off."));
        assert!(t.call("browser_hw_decode_set", &json!({})).is_err(), "say on");
        let r = t.call("browser_hw_decode_set", &json!({"on": true})).unwrap();
        assert!(r.contains("Hardware video decoding: on."), "{r}");
        assert!(crate::apps::browser_tuning::load(&cx));
        assert!(t.call("browser_hw_decode_status", &json!({})).unwrap().starts_with("Hardware video decoding: on."));
        assert!(cx.audit.recent(40).join("\n").contains("Hardware video decoding: on."), "audited");
        t.call("browser_hw_decode_set", &json!({"on": false})).unwrap();
        assert!(!crate::apps::browser_tuning::load(&cx));
    }

    #[test]
    fn the_av_addon_status_is_free_and_says_where_to_install() {
        let (_cx, t, _audits) = rig("chatbrowseraddon");
        assert_eq!(t.defs().iter().find(|d| d.spec.name == "browser_av_addon_status").unwrap().risk, Risk::Safe);
        let r = t.call("browser_av_addon_status", &json!({})).unwrap();
        assert!(r.starts_with("Audio and video add-on"), "{r}");
    }

    #[test]
    fn remembered_media_sites_are_listed_free_and_forgotten_only_when_asked_and_never_allowed_by_chat() {
        use iyakki_webview::proto::media_kind::CAMERA;
        let (cx, t, audits) = rig("chatbrowsermedia");
        let defs = t.defs();
        assert_eq!(defs.iter().find(|d| d.spec.name == "browser_media_sites").unwrap().risk, Risk::Safe);
        assert_eq!(defs.iter().find(|d| d.spec.name == "browser_media_site_forget").unwrap().risk, Risk::Ask);
        assert!(t.call("browser_media_sites", &json!({})).unwrap().contains("every request asks"));
        let mut m = crate::apps::browser_media::MediaPerms::default();
        m.apply("https://meet.example/r", CAMERA, crate::apps::browser_media::Answer::Always);
        crate::apps::browser_media::save(&cx, &m);
        assert_eq!(t.call("browser_media_sites", &json!({})).unwrap(), "meet.example: camera allowed");
        let mut m2 = crate::apps::browser_media::load(&cx);
        m2.set_site_device("meet.example", CAMERA, "USB Cam: x");
        crate::apps::browser_media::save(&cx, &m2);
        assert_eq!(t.call("browser_media_sites", &json!({})).unwrap(), "meet.example: camera allowed (camera: USB Cam: x)", "the camera chosen for the site is named");
        assert!(t.call("browser_media_site_forget", &json!({"site": "other.example"})).is_err());
        assert!(t.refusal("browser_media_site_forget", &json!({"site": "a b"})).is_some() || t.call("browser_media_site_forget", &json!({"site": "a b"})).is_err());
        t.call("browser_media_site_forget", &json!({"site": "Meet.example"})).unwrap();
        assert!(crate::apps::browser_media::load(&cx).list().is_empty());
        assert!(audits.lock().unwrap().join("|").contains("meet.example forgotten"));
    }

    #[test]
    fn the_chat_reports_the_default_and_the_offer_and_sets_protection_only_after_approval() {
        let (cx, t, audits) = rig_with("chatbrowserdef", false);
        let defs = t.defs();
        assert_eq!(defs.iter().find(|d| d.spec.name == "browser_protection_set").expect("the tool exists").risk, Risk::Ask);
        // "root" signed in first in this rig, a new account: protected by default
        let r = t.call("browser_protection_choices", &json!({})).unwrap();
        assert!(r.contains("protected") && r.contains("New accounts start protected") && r.contains("forget your password"), "{r}");
        assert!(t.describe("browser_protection_set", &json!({"on": false})).contains("plain files"));
        let said = t.call("browser_protection_set", &json!({"on": false})).unwrap();
        assert!(said.contains("plain"), "{said}");
        assert!(iyakki_agent::profilestore::status_of(cx.services.real(), "root") == iyakki_shared::profilestore::Status::Off);
        assert!(audits.lock().unwrap().iter().any(|l| l.contains("settings.browser") && l.contains("off")), "{:?}", audits.lock().unwrap());
        let r = t.call("browser_protection_choices", &json!({})).unwrap();
        assert!(r.contains("off") && !r.contains("Offer"), "{r}");
        let said = t.call("browser_protection_set", &json!({"on": true})).unwrap();
        assert!(said.contains("protected"), "{said}");
        assert!(iyakki_agent::profilestore::status_of(cx.services.real(), "root") == iyakki_shared::profilestore::Status::Open);
        assert!(t.call("browser_protection_set", &json!({})).is_err(), "on is required");
    }

    #[test]
    fn the_protection_choices_are_read_free_changed_after_approval_and_bad_sites_are_refused() {
        let (cx, t, audits) = rig("chatprotectchoices");
        let defs = t.defs();
        assert_eq!(defs.iter().find(|d| d.spec.name == "browser_protection_choices").unwrap().risk, Risk::Safe);
        assert_eq!(defs.iter().find(|d| d.spec.name == "browser_protection_choices_set").unwrap().risk, Risk::Ask);
        let r = t.call("browser_protection_choices", &json!({})).unwrap();
        assert!(r.contains("Timed checkpoint: every 10 min") && r.contains("Seal when the screen locks: no"), "{r}");
        let a = json!({"checkpoint_minutes": 5, "lock_seal": true, "never_persist": ["Shop.Example.com", "https://bank.example.org/"], "clear_cookies_on_exit": true});
        assert!(t.describe("browser_protection_choices_set", &a).contains("lock_seal"));
        let said = t.call("browser_protection_choices_set", &a).unwrap();
        assert!(said.contains("every 5 min") && said.contains("bank.example.org, shop.example.com") && said.contains("is off"), "{said}");
        let p = iyakki_shared::profilepolicy::Policy::load(cx.data_dir(), "root");
        assert!(p.lock_seal && p.clear_cookies_on_exit && p.checkpoint_minutes == 5);
        // only the fields given change
        t.call("browser_protection_choices_set", &json!({"lock_seal": false})).unwrap();
        let p = iyakki_shared::profilepolicy::Policy::load(cx.data_dir(), "root");
        assert!(!p.lock_seal && p.checkpoint_minutes == 5 && p.never_persist.len() == 2);
        for bad in [json!({"never_persist": ["not a site"]}), json!({"checkpoint_minutes": 5000}), json!({"lock_seal": "yes"}), json!({"clear_sites_on_exit": "a.com"})] {
            assert!(t.call("browser_protection_choices_set", &bad).is_err(), "{bad}");
        }
        assert!(audits.lock().unwrap().iter().any(|a| a.contains("settings.browser.protection")));
    }

    #[test]
    fn the_sealed_browser_data_is_exported_and_imported_only_after_approval_with_the_vault_key_and_never_open() {
        use iyakki_shared::profilestore::{Status};
        use iyakki_agent::profilestore::{ProfileKey, ProfileStore};
        let (cx, t, audits) = rig("chatdatamove");
        let defs = t.defs();
        for n in ["browser_data_export", "browser_data_import"] {
            assert_eq!(defs.iter().find(|d| d.spec.name == n).unwrap().risk, Risk::Ask, "{n}");
        }
        let dir = cx.data_dir().to_path_buf();
        let out = dir.join("moved.iykbp");
        let a = json!({"path": out.display().to_string()});
        // nothing protected yet
        assert!(t.call("browser_data_export", &a).unwrap_err().contains("not protected"));
        // a protected, sealed profile whose key is in the person's vault
        let st = ProfileStore::new(&dir, "root");
        std::fs::create_dir_all(st.profile_path().join("data")).unwrap();
        std::fs::create_dir_all(st.profile_path().join("config")).unwrap();
        std::fs::write(st.profile_path().join("data/cookies.sqlite"), b"cookie rows").unwrap();
        let key = ProfileKey::generate().unwrap();
        st.protect(&key).unwrap();
        cx.vault().user_set("root", iyakki_shared::profilestore::VAULT_SECRET, &key.to_hex()).unwrap();
        for bad in [json!({"path": "relative.iykbp"}), json!({"path": "/tmp/../etc/x"})] {
            assert!(t.call("browser_data_export", &bad).is_err(), "{bad}");
        }
        let said = t.call("browser_data_export", &a).unwrap();
        assert!(said.contains("not in the file") && out.exists(), "{said}");
        assert!(audits.lock().unwrap().iter().any(|l| l.starts_with("settings.browser.data.export")));
        assert!(t.call("browser_data_export", &a).is_err(), "never over a file");
        // take it in again: the same key opens it; a wrong or missing key and an open profile refuse
        assert!(t.call("browser_data_import", &a).unwrap().contains("taken in"));
        assert_eq!(st.status(), Status::Sealed);
        let other = ProfileKey::generate().unwrap();
        cx.vault().user_set("root", iyakki_shared::profilestore::VAULT_SECRET, &other.to_hex()).unwrap();
        assert!(t.call("browser_data_import", &a).unwrap_err().contains("wrong key"));
        cx.vault().user_set("root", iyakki_shared::profilestore::VAULT_SECRET, &key.to_hex()).unwrap();
        st.open(&key).unwrap();
        assert!(t.call("browser_data_import", &a).unwrap_err().contains("open"));
        assert!(t.call("browser_data_export", &json!({"path": dir.join("again.iykbp").display().to_string()})).unwrap_err().contains("open"));
    }

    #[test]
    fn the_sealed_browser_data_goes_to_a_signed_in_tenant_and_back_only_after_approval_with_the_vault_key() {
        use iyakki_agent::profilestore::{ProfileKey, ProfileStore};
        use iyakki_shared::profilestore::Status;
        struct Slot(std::sync::Mutex<Option<Vec<u8>>>);
        impl iyakki_agent_api::ProfileCarrier for Slot {
            fn put(&self, b: &[u8]) -> Result<(), String> {
                *self.0.lock().unwrap() = Some(b.to_vec());
                Ok(())
            }
            fn get(&self) -> Result<Option<Vec<u8>>, String> {
                Ok(self.0.lock().unwrap().clone())
            }
        }
        let (cx, t, audits) = rig("chatdatatenant");
        let defs = t.defs();
        for n in ["browser_data_to_tenant", "browser_data_from_tenant"] {
            assert_eq!(defs.iter().find(|d| d.spec.name == n).unwrap().risk, Risk::Ask, "{n}");
        }
        let dir = cx.data_dir().to_path_buf();
        let a = json!({"tenant": "chat-move-tenant"});
        // a tenant that is not signed in is named in words
        assert!(t.call("browser_data_to_tenant", &a).unwrap_err().contains("not signed in"));
        let st = ProfileStore::new(&dir, "root");
        std::fs::create_dir_all(st.profile_path().join("data")).unwrap();
        std::fs::write(st.profile_path().join("data/cookies.sqlite"), b"cookie rows").unwrap();
        let key = ProfileKey::generate().unwrap();
        st.protect(&key).unwrap();
        cx.vault().user_set("root", iyakki_shared::profilestore::VAULT_SECRET, &key.to_hex()).unwrap();
        let slot = std::sync::Arc::new(Slot(Default::default()));
        cx.agent.profile_store().set_tenant_carrier("chat-move-tenant", Some(slot.clone()));
        assert!(cx.agent.profile_store().tenant_carriers().contains(&"chat-move-tenant".to_string()));
        let said = t.call("browser_data_to_tenant", &a).unwrap();
        assert!(said.contains("cannot") || said.contains("opens only with the browser key"), "{said}");
        assert!(slot.0.lock().unwrap().is_some());
        assert!(audits.lock().unwrap().iter().any(|l| l.starts_with("settings.browser.data.to_tenant")));
        // back: the same key takes it in; another key refuses
        assert!(t.call("browser_data_from_tenant", &a).unwrap().contains("taken in"));
        assert_eq!(st.status(), Status::Sealed);
        let other = ProfileKey::generate().unwrap();
        cx.vault().user_set("root", iyakki_shared::profilestore::VAULT_SECRET, &other.to_hex()).unwrap();
        assert!(t.call("browser_data_from_tenant", &a).unwrap_err().contains("wrong key"));
        cx.agent.profile_store().set_tenant_carrier("chat-move-tenant", None);
        assert!(t.call("browser_data_from_tenant", &a).unwrap_err().contains("not signed in"));
    }

    #[test]
    fn the_session_tools_say_counts_only_ask_for_changes_and_clear_what_is_kept() {
        use iyakki_chatrun::apps::browser_config as bc;
        use iyakki_shared::browsersession as bs;
        let (cx, t, audits) = rig("chatbrowsersession");
        let defs = t.defs();
        assert_eq!(defs.iter().find(|d| d.spec.name == "browser_session_status").unwrap().risk, Risk::Safe);
        for n in ["browser_session_set", "browser_clear_data"] {
            assert_eq!(defs.iter().find(|d| d.spec.name == n).unwrap().risk, Risk::Ask, "{n}");
        }
        let r = t.call("browser_session_status", &json!({})).unwrap();
        assert!(r.contains("Keep me signed in on websites: on") && r.contains("Reopen my browser where I left off: on") && r.contains("0 tabs") && r.contains("0 cookies"), "{r}");
        // the two switches: only the fields given change, a wrong kind is refused, the change is audited
        t.call("browser_session_set", &json!({"reopen_session": false})).unwrap();
        let c = bc::load(&cx);
        assert!(!c.reopen_session && c.keep_signed_in);
        assert!(t.call("browser_session_set", &json!({})).is_err() && t.call("browser_session_set", &json!({"keep_signed_in": "yes"})).is_err());
        assert!(audits.lock().unwrap().iter().any(|l| l.starts_with("settings.browser") && l.contains("Reopen")));
        t.call("browser_session_set", &json!({"reopen_session": true, "keep_signed_in": true})).unwrap();
        // something is kept: tabs (one with a secret in its address), a cookie count, vault cookies, a visited page
        let dir = cx.data_dir().to_path_buf();
        bs::save(&dir, "root", &bs::Snapshot { active: 0, tabs: vec![bs::TabEntry { url: "https://a.example/cb?code=TOPSECRET".into(), title: "A".into(), site: None }] }).unwrap();
        let dd = bs::profile_dir(&dir, "root").join("data");
        std::fs::create_dir_all(&dd).unwrap();
        std::fs::write(dd.join("cookies.count"), "5\n").unwrap();
        std::fs::write(dd.join("cookies.sqlite"), b"rows").unwrap();
        cx.vault().user_set("root", "wsd.cookies", "[]").unwrap();
        cx.vault().user_set("root", "wsd.ls.a.example", "{}").unwrap();
        cx.vault().user_set("root", "web.keepme", "pw").unwrap();
        let mut d = bd::Data::default();
        d.visit("https://b.org/page", "Bravo", 5);
        bd::save(&cx, &d);
        let r = t.call("browser_session_status", &json!({})).unwrap();
        assert!(r.contains("1 tab") && r.contains("5 cookies"), "{r}");
        assert!(!r.contains("TOPSECRET") && !r.contains("a.example"), "counts only: {r}");
        assert!(!std::fs::read_to_string(bs::snapshot_path(&dir, "root")).unwrap().contains("TOPSECRET"));
        // clear: tabs, engine data, vault cookies and storage, history; saved sign-in passwords stay (they are not browsing data)
        let r = t.call("browser_clear_data", &json!({})).unwrap();
        assert!(r.contains("Cleared"), "{r}");
        assert!(bs::load(&dir, "root").is_none() && std::fs::read_dir(&dd).unwrap().count() == 0);
        let names = cx.vault().user_names("root").unwrap();
        assert!(!names.iter().any(|n| n.starts_with("wsd.")) && names.contains(&"web.keepme".to_string()), "{names:?}");
        assert!(bd::load(&cx).history.is_empty());
        assert!(audits.lock().unwrap().iter().any(|l| l.starts_with("settings.browser.clear")));
        assert!(!audits.lock().unwrap().iter().any(|l| l.contains("TOPSECRET")), "no address in the audit");
    }
