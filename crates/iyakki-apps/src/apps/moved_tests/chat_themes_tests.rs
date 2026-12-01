// The names of the moved module the test used to take from it with `use super::*` (the module lives in `iyakki-chatrun` now): a glob, so the test's own imports win.
#![allow(unused_imports)]
mod moved_names {
    pub use iyakki_shared::settingstools::{no_args, Entry};
    pub use iyakki_chatrun::apps::chat_settings::Env;
    pub use serde_json::json;
    pub use crate::apps::chat_port::ChatPort;
}
use moved_names::*;
use iyakki_chatrun::apps::chat_port::CxChat;
use crate::apps::AppCx;
use iyakki_chatrun::apps::chat_themes::*;

    use iyakki_shared::agent::{Risk, ToolDef};
    use iyakki_shared::agent::{Tools};
    use iyakki_shared::settingstools::SettingsTools;
    use serde_json::Value;
    use std::sync::{Arc, Mutex};

    struct NoTools;
    impl Tools for NoTools {
        fn defs(&self) -> Vec<ToolDef> {
            vec![]
        }
        fn call(&self, name: &str, _a: &Value) -> Result<String, String> {
            Err(format!("no tool {name}"))
        }
        fn describe(&self, name: &str, _a: &Value) -> String {
            name.to_string()
        }
    }

    #[test]
    fn the_list_is_free_the_choice_asks_a_file_that_cannot_be_read_is_refused_and_the_choice_is_saved() {
        let cx = crate::apps::tests::cx_with_admin_store("chatthemes");
        cx.services.on_login("root", "rootpass12", true);
        let audits = Arc::new(Mutex::new(Vec::new()));
        let a2 = audits.clone();
        let settings = Arc::new(Mutex::new(iyakki_shared::settings::SettingsStore::open(&cx.data_dir().join("settings.json")).unwrap()));
        let env = Env { dir: cx.data_dir().to_path_buf(), user: "root".into(), admin: true, settings: iyakki_shared::settings_ref::SettingsRef::of_store(&settings), audit: Arc::new(move |a, d| a2.lock().unwrap().push(format!("{a} {d}"))) };
        let dir = cx.data_dir().to_path_buf();
        std::fs::create_dir_all(dir.join("themes")).unwrap();
        std::fs::write(dir.join("themes/midnight-blue.theme"), "name = Midnight blue\nbase = dark\nbg_top = #0b1020\n").unwrap();
        std::fs::write(dir.join("themes/dull.theme"), "name = Dull\ntext = #111111\n").unwrap();
        let t = SettingsTools::new(Arc::new(NoTools), true, entries(&CxChat(&cx), &env));
        let d = t.defs();
        assert_eq!(d.iter().find(|x| x.spec.name == "display_themes").unwrap().risk, Risk::Safe);
        assert_eq!(d.iter().find(|x| x.spec.name == "display_theme_set").unwrap().risk, Risk::Ask);
        let l = t.call("display_themes", &json!({})).unwrap();
        assert!(l.contains("Chosen: dark") && l.contains("Theme file midnight-blue: Midnight blue") && l.contains("Theme file dull: cannot be used") && l.contains("`text` on"), "{l}");
        assert!(t.call("display_theme_set", &json!({"theme": "dull"})).unwrap_err().contains("cannot be used"));
        assert!(t.call("display_theme_set", &json!({"theme": "nope"})).unwrap_err().contains("no theme"));
        assert_eq!(iyakki_uikit::theme::load_choice(&dir, "root"), None, "nothing was saved by the refusals");
        assert!(t.call("display_theme_set", &json!({"theme": "midnight-blue"})).unwrap().contains("next time you sign in"));
        assert_eq!(iyakki_uikit::theme::load_choice(&dir, "root").as_deref(), Some("user:midnight-blue"));
        assert!(t.call("display_themes", &json!({})).unwrap().contains("Chosen: user:midnight-blue"));
        assert!(t.call("display_theme_set", &json!({"theme": "light"})).is_ok());
        assert_eq!(iyakki_uikit::theme::load(&dir, "root"), iyakki_uikit::theme::ThemeId::Light);
        assert!(audits.lock().unwrap().iter().any(|a| a == "settings.display.theme file midnight-blue"));
    }

    #[test]
    fn a_theme_a_bundle_brought_is_listed_and_chosen_like_a_theme_file_and_the_two_folder_names_are_one() {
        assert_eq!(iyakki_uikit::usertheme::BUNDLE_DIR, iyakki_shared::bundle_members::THEME_DIR);
        let cx = crate::apps::tests::cx_with_admin_store("chatbundletheme");
        cx.services.on_login("root", "rootpass12", true);
        let settings = Arc::new(Mutex::new(iyakki_shared::settings::SettingsStore::open(&cx.data_dir().join("settings.json")).unwrap()));
        let env = Env { dir: cx.data_dir().to_path_buf(), user: "root".into(), admin: true, settings: iyakki_shared::settings_ref::SettingsRef::of_store(&settings), audit: Arc::new(|_, _| {}) };
        let dir = cx.data_dir().to_path_buf();
        iyakki_shared::bundle_members::put_theme(&dir, None, "dusk", &json!({"name": "Dusk", "base": "dark", "bg_top": "#101830"})).unwrap();
        let t = SettingsTools::new(Arc::new(NoTools), true, entries(&CxChat(&cx), &env));
        assert!(t.call("display_themes", &json!({})).unwrap().contains("Theme file bundle-dusk: Dusk"));
        assert!(t.call("display_theme_set", &json!({"theme": "bundle-dusk"})).unwrap().contains("Dusk is chosen"));
        assert_eq!(iyakki_uikit::theme::load_choice(&dir, "root").as_deref(), Some("user:bundle-dusk"));
    }

    #[test]
    fn the_wallpaper_list_is_free_the_choice_asks_refuses_an_unknown_one_is_saved_and_logged() {
        let cx = crate::apps::tests::cx_with_admin_store("chatwall");
        cx.services.on_login("root", "rootpass12", true);
        let audits = Arc::new(Mutex::new(Vec::new()));
        let a2 = audits.clone();
        let settings = Arc::new(Mutex::new(iyakki_shared::settings::SettingsStore::open(&cx.data_dir().join("settings.json")).unwrap()));
        let env = Env { dir: cx.data_dir().to_path_buf(), user: "root".into(), admin: true, settings: iyakki_shared::settings_ref::SettingsRef::of_store(&settings), audit: Arc::new(move |a, d| a2.lock().unwrap().push(format!("{a} {d}"))) };
        let dir = cx.data_dir().to_path_buf();
        let t = SettingsTools::new(Arc::new(NoTools), true, entries(&CxChat(&cx), &env));
        let d = t.defs();
        assert_eq!(d.iter().find(|x| x.spec.name == "display_wallpaper").unwrap().risk, Risk::Safe);
        assert_eq!(d.iter().find(|x| x.spec.name == "display_wallpaper_set").unwrap().risk, Risk::Ask);
        let l = t.call("display_wallpaper", &json!({})).unwrap();
        assert!(l.contains("Chosen: theme") && l.contains("Wallpaper daylight: Daylight (light picture)") && l.contains("Wallpaper dusk: Dusk (dark picture)"), "{l}");
        assert!(t.call("display_wallpaper_set", &json!({"wallpaper": "nope"})).unwrap_err().contains("no wallpaper"));
        assert_eq!(iyakki_uikit::wallpaper::load(&dir, "root"), iyakki_uikit::wallpaper::Id::Theme, "the refusal saved nothing");
        assert!(t.call("display_wallpaper_set", &json!({"wallpaper": "Dusk"})).unwrap().contains("next time you sign in"));
        assert_eq!(iyakki_uikit::wallpaper::load(&dir, "root"), iyakki_uikit::wallpaper::Id::Dusk);
        assert!(t.call("display_wallpaper", &json!({})).unwrap().contains("Chosen: dusk"));
        assert!(audits.lock().unwrap().iter().any(|a| a == "settings.display.wallpaper dusk"));
        assert!(TOOLS.contains(&"display_wallpaper") && TOOLS.contains(&"display_wallpaper_set"));
        // the background choices of the generated-background feature: plain and the person's own image, each saying what it shows
        assert!(l.contains("Showing: the theme's own background") && l.contains("Wallpaper plain: Plain (no picture)") && l.contains("Wallpaper picture: Pick an image"), "{l}");
        assert!(t.call("display_wallpaper_set", &json!({"wallpaper": "plain"})).unwrap().contains("plain background"));
        assert!(t.call("display_wallpaper", &json!({})).unwrap().contains("Showing: Plain."));
        assert!(t.call("display_wallpaper_set", &json!({"wallpaper": "picture"})).unwrap().contains("wallpaper.png"));
        // Theme default with a Look chosen says which generated background shows
        iyakki_uikit::look_registry::choose(&dir, "root", "material-light").unwrap();
        t.call("display_wallpaper_set", &json!({"wallpaper": "theme"})).unwrap();
        let l = t.call("display_wallpaper", &json!({})).unwrap();
        assert!(l.contains("Showing: the background generated for the Look Material light (soft layered hills)"), "{l}");
    }

    #[test]
    fn the_font_tools_list_free_change_with_a_card_refuse_unknown_names_and_log() {
        let cx = crate::apps::tests::cx_with_admin_store("chatfont");
        cx.services.on_login("root", "rootpass12", true);
        let audits = Arc::new(Mutex::new(Vec::new()));
        let a2 = audits.clone();
        let settings = Arc::new(Mutex::new(iyakki_shared::settings::SettingsStore::open(&cx.data_dir().join("settings.json")).unwrap()));
        let env = Env { dir: cx.data_dir().to_path_buf(), user: "root".into(), admin: true, settings: iyakki_shared::settings_ref::SettingsRef::of_store(&settings), audit: Arc::new(move |a, d| a2.lock().unwrap().push(format!("{a} {d}"))) };
        let dir = cx.data_dir().to_path_buf();
        let t = SettingsTools::new(Arc::new(NoTools), true, entries(&CxChat(&cx), &env));
        let d = t.defs();
        assert_eq!(d.iter().find(|x| x.spec.name == "display_fonts").unwrap().risk, Risk::Safe);
        assert_eq!(d.iter().find(|x| x.spec.name == "display_font_set").unwrap().risk, Risk::Ask);
        let l = t.call("display_fonts", &json!({})).unwrap();
        assert!(l.contains("Chosen: text dejavu, code dejavu") && l.contains("Text font liberation: Liberation Sans (SIL Open Font License 1.1)") && l.contains("Code font dejavu: DejaVu Sans Mono"), "{l}");
        assert!(t.call("display_font_set", &json!({})).unwrap_err().contains("name a font"));
        assert!(t.call("display_font_set", &json!({"text": "comic"})).unwrap_err().contains("no text font"));
        assert!(t.call("display_font_set", &json!({"code": "comic"})).unwrap_err().contains("no code font"));
        assert_eq!(iyakki_uikit::fonts::load_choice(&dir, "root"), (iyakki_uikit::fonts::UiFont::DejaVu, iyakki_uikit::fonts::CodeFont::DejaVu), "refusals saved nothing");
        assert!(t.call("display_font_set", &json!({"text": "Liberation"})).unwrap().contains("next time you sign in"));
        assert_eq!(iyakki_uikit::fonts::load_choice(&dir, "root"), (iyakki_uikit::fonts::UiFont::Liberation, iyakki_uikit::fonts::CodeFont::DejaVu), "only the named one changed");
        assert!(t.call("display_font_set", &json!({"code": "liberation"})).is_ok());
        assert!(t.call("display_fonts", &json!({})).unwrap().contains("Chosen: text liberation, code liberation"));
        assert!(audits.lock().unwrap().iter().any(|a| a == "settings.display.font liberation liberation"));
        assert!(TOOLS.contains(&"display_fonts") && TOOLS.contains(&"display_font_set"));
    }

    #[test]
    fn the_type_tools_list_free_change_with_a_card_refuse_unknown_words_and_log() {
        use iyakki_uikit::typeset::{self, LineHeight, Prefs, Tracking};
        let cx = crate::apps::tests::cx_with_admin_store("chattype");
        cx.services.on_login("root", "rootpass12", true);
        let audits = Arc::new(Mutex::new(Vec::new()));
        let a2 = audits.clone();
        let settings = Arc::new(Mutex::new(iyakki_shared::settings::SettingsStore::open(&cx.data_dir().join("settings.json")).unwrap()));
        let env = Env { dir: cx.data_dir().to_path_buf(), user: "root".into(), admin: true, settings: iyakki_shared::settings_ref::SettingsRef::of_store(&settings), audit: Arc::new(move |a, d| a2.lock().unwrap().push(format!("{a} {d}"))) };
        let dir = cx.data_dir().to_path_buf();
        typeset::set_current(Prefs::default());
        let t = SettingsTools::new(Arc::new(NoTools), true, entries(&CxChat(&cx), &env));
        let d = t.defs();
        assert_eq!(d.iter().find(|x| x.spec.name == "display_type").unwrap().risk, Risk::Safe);
        assert_eq!(d.iter().find(|x| x.spec.name == "display_type_set").unwrap().risk, Risk::Ask);
        let l = t.call("display_type", &json!({})).unwrap();
        assert!(l.contains("Chosen: line height normal, letter spacing normal, tabular figures off") && l.contains("Line height: tight, normal, loose"), "{l}");
        assert!(t.call("display_type_set", &json!({})).unwrap_err().contains("name a choice"));
        assert!(t.call("display_type_set", &json!({"line_height": "huge"})).unwrap_err().contains("no line height"));
        assert!(t.call("display_type_set", &json!({"letter_spacing": "huge"})).unwrap_err().contains("no letter spacing"));
        assert_eq!(typeset::load(&dir, "root"), Prefs::default(), "refusals saved nothing");
        assert!(t.call("display_type_set", &json!({"line_height": "Loose", "tabular": true})).unwrap().contains("line height loose"));
        assert_eq!(typeset::load(&dir, "root"), Prefs { line: LineHeight::Loose, tracking: Tracking::Normal, tabular: true });
        assert_eq!(typeset::current().line, LineHeight::Loose, "applied at once");
        assert!(audits.lock().unwrap().iter().any(|a| a.starts_with("settings.display.type line height loose")));
        assert!(TOOLS.contains(&"display_type") && TOOLS.contains(&"display_type_set"));
        typeset::set_current(Prefs::default());
    }

    #[test]
    fn the_board_tools_list_free_change_with_a_card_refuse_what_makes_no_sense_and_log() {
        let cx = crate::apps::tests::cx_with_admin_store("chatboard");
        cx.services.on_login("root", "rootpass12", true);
        let audits = Arc::new(Mutex::new(Vec::new()));
        let a2 = audits.clone();
        let settings = Arc::new(Mutex::new(iyakki_shared::settings::SettingsStore::open(&cx.data_dir().join("settings.json")).unwrap()));
        let env = Env { dir: cx.data_dir().to_path_buf(), user: "root".into(), admin: true, settings: iyakki_shared::settings_ref::SettingsRef::of_store(&settings), audit: Arc::new(move |a, d| a2.lock().unwrap().push(format!("{a} {d}"))) };
        let dir = cx.data_dir().to_path_buf();
        let t = SettingsTools::new(Arc::new(NoTools), true, entries(&CxChat(&cx), &env));
        let d = t.defs();
        assert_eq!(d.iter().find(|x| x.spec.name == "display_board").unwrap().risk, Risk::Safe);
        assert_eq!(d.iter().find(|x| x.spec.name == "display_board_set").unwrap().risk, Risk::Ask);
        let l = t.call("display_board", &json!({})).unwrap();
        assert!(l.contains("Board: 5 widgets") && l.contains("1. NEEDS A PERSON [attention] (full width)") && l.contains("Can be added: approvals, tokens"), "{l}");
        for (args, why) in [(json!({"op": "dance"}), "unknown op"), (json!({"op": "add", "widget": "weather"}), "no widget"), (json!({"op": "add", "widget": "apps"}), "already on the board"), (json!({"op": "remove", "widget": "tokens"}), "not on the board"), (json!({"op": "move", "widget": "apps"}), "position"), (json!({"op": "size", "widget": "apps", "size": "huge"}), "half or full")] {
            let e = t.call("display_board_set", &args).unwrap_err();
            assert!(e.contains(why), "{args}: {e}");
        }
        assert_eq!(iyakki_uikit::board::load(&dir, "root"), iyakki_uikit::board::Board::default(), "the refusals saved nothing");
        assert!(t.call("display_board_set", &json!({"op": "add", "widget": "Tokens"})).unwrap().contains("Added TOKENS"));
        assert!(t.call("display_board_set", &json!({"op": "move", "widget": "tokens", "position": 1})).unwrap().contains("place 1"));
        assert!(t.call("display_board_set", &json!({"op": "size", "widget": "apps", "size": "full"})).is_ok());
        assert!(t.call("display_board_set", &json!({"op": "remove", "widget": "network"})).is_ok());
        let b = iyakki_uikit::board::load(&dir, "root");
        assert_eq!(b.to_text(), "tokens:half,attention:full,apps:full,vitals:half,runs:half");
        assert!(iyakki_uikit::look_registry::take_changed(), "the shell is told to read the board again");
        assert!(t.call("display_board", &json!({})).unwrap().contains("1. TOKENS, 24 HOURS [tokens] (half width)"));
        assert!(t.call("display_board_set", &json!({"op": "reset"})).is_ok());
        assert_eq!(iyakki_uikit::board::load(&dir, "root"), iyakki_uikit::board::Board::default());
        assert!(audits.lock().unwrap().iter().any(|a| a.starts_with("settings.display.board remove ") && a.contains("network") == false));
        assert!(TOOLS.contains(&"display_board") && TOOLS.contains(&"display_board_set"));
    }

    #[test]
    fn the_look_tools_list_free_change_with_a_card_patch_parts_check_the_file_and_put_the_essentials_back() {
        let cx = crate::apps::tests::cx_with_admin_store("chatlook");
        cx.services.on_login("root", "rootpass12", true);
        let audits = Arc::new(Mutex::new(Vec::new()));
        let a2 = audits.clone();
        let settings = Arc::new(Mutex::new(iyakki_shared::settings::SettingsStore::open(&cx.data_dir().join("settings.json")).unwrap()));
        let env = Env { dir: cx.data_dir().to_path_buf(), user: "root".into(), admin: true, settings: iyakki_shared::settings_ref::SettingsRef::of_store(&settings), audit: Arc::new(move |a, d| a2.lock().unwrap().push(format!("{a} {d}"))) };
        let dir = cx.data_dir().to_path_buf();
        let t = SettingsTools::new(Arc::new(NoTools), true, entries(&CxChat(&cx), &env));
        let d = t.defs();
        assert_eq!(d.iter().find(|x| x.spec.name == "display_look").unwrap().risk, Risk::Safe);
        assert_eq!(d.iter().find(|x| x.spec.name == "display_look_set").unwrap().risk, Risk::Ask);
        let l = t.call("display_look", &json!({})).unwrap();
        assert!(l.contains("Chosen: default") && l.contains("Look compact: Compact (built in)") && l.contains("Icons: shape squircle, style gradient") && l.contains("Dock: bottom"), "{l}");
        // nothing named: refused, nothing saved
        assert!(t.call("display_look_set", &json!({})).is_err());
        // unknown part, bad word, a value out of range: each refused with the reason, nothing saved
        assert!(t.call("display_look_set", &json!({"set": {"nope": "x"}})).unwrap_err().contains("no Look part"));
        assert!(t.call("display_look_set", &json!({"set": {"icon_style": "shiny"}})).is_err());
        assert!(t.call("display_look_set", &json!({"set": {"columns": "99"}})).is_err());
        assert_eq!(iyakki_uikit::look_registry::load_choice(&dir, "root"), None);
        // a good change keeps the person's own Look, logs it and takes effect
        assert!(t.call("display_look_set", &json!({"set": {"icon_style": "3d", "icon_shape": "circle", "dock": "left", "dock_items": ["chat", "browser"]}})).is_ok());
        let now = iyakki_uikit::look_registry::current(&dir, "root").look;
        assert_eq!((now.icons.style, now.icons.shape, now.dock.position), (iyakki_uikit::look::IconStyle::ThreeD, iyakki_uikit::look::IconShape::Circle, iyakki_uikit::look::DockPos::Left));
        assert_eq!(now.dock.items, vec!["chat".to_string(), "browser".to_string()]);
        assert!(iyakki_uikit::look_registry::take_changed(), "the shell is told");
        assert!(audits.lock().unwrap().iter().any(|a| a.starts_with("settings.display.look")));
        // a top bar without the essentials: they are put back and the result says so
        let r = t.call("display_look_set", &json!({"set": {"topbar_items": ["clock"]}})).unwrap();
        assert!(r.contains("updated"), "{r}");
        let bar = iyakki_uikit::look_registry::current(&dir, "root").look.topbar.items;
        for e in iyakki_uikit::look::ESSENTIAL_BAR {
            assert!(bar.contains(&e), "{e:?} is always there");
        }
        // choosing a built-in Look by its key
        assert!(t.call("display_look_set", &json!({"look": "compact"})).is_ok());
        assert_eq!(iyakki_uikit::look_registry::load_choice(&dir, "root").as_deref(), Some("compact"));
        assert!(t.call("display_look_set", &json!({"look": "no-such"})).is_err());
        assert!(TOOLS.contains(&"display_look") && TOOLS.contains(&"display_look_set"));
    }

    #[test]
    fn the_dock_tools_list_free_pin_unpin_and_move_with_a_card_and_keep_the_list_per_person() {
        let cx = crate::apps::tests::cx_with_admin_store("chatdock");
        cx.services.on_login("root", "rootpass12", true);
        let audits = Arc::new(Mutex::new(Vec::new()));
        let a2 = audits.clone();
        let settings = Arc::new(Mutex::new(iyakki_shared::settings::SettingsStore::open(&cx.data_dir().join("settings.json")).unwrap()));
        let env = Env { dir: cx.data_dir().to_path_buf(), user: "root".into(), admin: true, settings: iyakki_shared::settings_ref::SettingsRef::of_store(&settings), audit: Arc::new(move |a, d| a2.lock().unwrap().push(format!("{a} {d}"))) };
        let dir = cx.data_dir().to_path_buf();
        let t = SettingsTools::new(Arc::new(NoTools), true, entries(&CxChat(&cx), &env));
        let d = t.defs();
        assert_eq!(d.iter().find(|x| x.spec.name == "display_dock").unwrap().risk, Risk::Safe);
        assert_eq!(d.iter().find(|x| x.spec.name == "display_dock_set").unwrap().risk, Risk::Ask);
        let l: Value = serde_json::from_str(&t.call("display_dock", &json!({})).unwrap()).unwrap();
        assert_eq!(l["pinned"], json!(["chat", "browser", "ide", "edit", "cli", "system"]), "the shell's default set when nothing was pinned");
        assert!(l["available"].as_array().unwrap().iter().any(|x| x == "radio"));
        // refusals save nothing
        for (args, why) in [(json!({"op": "dance", "app": "chat"}), "pin, unpin or move"), (json!({"op": "pin", "app": "nope"}), "no app"), (json!({"op": "pin", "app": "chat"}), "already in the dock"), (json!({"op": "unpin", "app": "radio"}), "not in the dock"), (json!({"op": "move", "app": "chat"}), "position")] {
            let e = t.call("display_dock_set", &args).unwrap_err();
            assert!(e.contains(why), "{args}: {e}");
        }
        assert_eq!(iyakki_uikit::look_registry::load_dock(&dir, "root"), None);
        assert!(t.call("display_dock_set", &json!({"op": "pin", "app": "Radio"})).unwrap().contains("Pinned radio"));
        assert!(t.call("display_dock_set", &json!({"op": "unpin", "app": "cli"})).is_ok());
        assert!(t.call("display_dock_set", &json!({"op": "move", "app": "radio", "position": 1})).unwrap().contains("place 1"));
        assert_eq!(iyakki_uikit::look_registry::load_dock(&dir, "root").unwrap(), ["radio", "chat", "browser", "ide", "edit", "system"]);
        assert!(iyakki_uikit::look_registry::take_changed(), "the shell is told");
        assert!(audits.lock().unwrap().iter().any(|a| a == "settings.display.dock pin radio"));
        // the dock holds ten
        for id in ["calendar", "media", "store", "usage"] {
            let _ = t.call("display_dock_set", &json!({"op": "pin", "app": id}));
        }
        assert!(t.call("display_dock_set", &json!({"op": "pin", "app": "scan"})).unwrap_err().contains("at most 10"));
        assert!(TOOLS.contains(&"display_dock") && TOOLS.contains(&"display_dock_set"));
    }

    #[test]
    fn the_sdk_version_tools_say_what_is_chosen_for_free_switch_with_a_card_refuse_other_apps_and_log() {
        let cx = crate::apps::tests::cx_with_admin_store("chatsdkapps");
        cx.services.on_login("root", "rootpass12", true);
        let audits = Arc::new(Mutex::new(Vec::new()));
        let a2 = audits.clone();
        let settings = Arc::new(Mutex::new(iyakki_shared::settings::SettingsStore::open(&cx.data_dir().join("settings.json")).unwrap()));
        let env = Env { dir: cx.data_dir().to_path_buf(), user: "root".into(), admin: true, settings: iyakki_shared::settings_ref::SettingsRef::of_store(&settings), audit: Arc::new(move |a, d| a2.lock().unwrap().push(format!("{a} {d}"))) };
        let t = SettingsTools::new(Arc::new(NoTools), true, entries(&CxChat(&cx), &env));
        let d = t.defs();
        assert_eq!(d.iter().find(|x| x.spec.name == "display_sdk_apps").unwrap().risk, Risk::Safe);
        assert_eq!(d.iter().find(|x| x.spec.name == "display_sdk_apps_set").unwrap().risk, Risk::Ask);
        assert_eq!(t.call("display_sdk_apps", &json!({})).unwrap(), "EDIT: the usual screen. CLI: the usual screen. CALENDAR: the usual screen. RADIO: the usual screen. RUNS: the usual screen. RUNLOG: the usual screen. CHAT: the usual screen. SETTINGS: the usual screen. WIDGETS: the usual screen. DOCTOR: the usual screen. CAMERAS: the usual screen. LINUXWIN: the usual screen. REMOTE: the usual screen. SCAN: the usual screen. DEVTOOLS: the usual screen. CHECKUP: the usual screen. SYSTEM: the usual screen. LEARN: the usual screen. VOICE: the usual screen. DISKS: the usual screen. PDF: the usual screen. MESH: the usual screen. RAG: the usual screen. INBOX: the usual screen. TALES: the usual screen. K8S: the usual screen. LAB: the usual screen. STORE: the usual screen. FLOWS: the usual screen. GIT: the usual screen. DASH: the usual screen.");
        assert!(t.call("display_sdk_apps_set", &json!({"app": "cli"})).unwrap_err().contains("enabled"));
        assert!(t.call("display_sdk_apps_set", &json!({"app": "markdown", "enabled": true})).unwrap_err().contains("edit, cli, calendar, radio, runs, runlog, chat, settings, widgets, doctor, cameras, linuxwin, remote, scan, devtools, checkup, system, learn, voice, disks, pdf, mesh, rag, inbox, tales, k8s, lab, store, flows, git and dash"));
        assert_eq!(t.call("display_sdk_apps", &json!({})).unwrap(), "EDIT: the usual screen. CLI: the usual screen. CALENDAR: the usual screen. RADIO: the usual screen. RUNS: the usual screen. RUNLOG: the usual screen. CHAT: the usual screen. SETTINGS: the usual screen. WIDGETS: the usual screen. DOCTOR: the usual screen. CAMERAS: the usual screen. LINUXWIN: the usual screen. REMOTE: the usual screen. SCAN: the usual screen. DEVTOOLS: the usual screen. CHECKUP: the usual screen. SYSTEM: the usual screen. LEARN: the usual screen. VOICE: the usual screen. DISKS: the usual screen. PDF: the usual screen. MESH: the usual screen. RAG: the usual screen. INBOX: the usual screen. TALES: the usual screen. K8S: the usual screen. LAB: the usual screen. STORE: the usual screen. FLOWS: the usual screen. GIT: the usual screen. DASH: the usual screen.", "refusals kept nothing");
        let said = t.call("display_sdk_apps_set", &json!({"app": "cli", "enabled": true})).unwrap();
        assert!(said.contains("CLI: the SDK version") && said.contains("next time the app is opened"), "{said}");
        assert!(t.describe("display_sdk_apps_set", &json!({"app": "cli", "enabled": true})).contains("CLI: the SDK version"));
        // the same text the shell reads: the core's app data of the person
        let kept = cx.core.app_data().get("root", iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::KEY);
        assert_eq!(kept.as_deref(), Some("cli"));
        assert_eq!(cx.core.app_data().get("alice", iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::KEY), None, "another person's apps are untouched");
        t.call("display_sdk_apps_set", &json!({"app": "edit", "enabled": true})).unwrap();
        t.call("display_sdk_apps_set", &json!({"app": "cli", "enabled": false})).unwrap();
        assert_eq!(t.call("display_sdk_apps", &json!({})).unwrap(), "EDIT: the SDK version. CLI: the usual screen. CALENDAR: the usual screen. RADIO: the usual screen. RUNS: the usual screen. RUNLOG: the usual screen. CHAT: the usual screen. SETTINGS: the usual screen. WIDGETS: the usual screen. DOCTOR: the usual screen. CAMERAS: the usual screen. LINUXWIN: the usual screen. REMOTE: the usual screen. SCAN: the usual screen. DEVTOOLS: the usual screen. CHECKUP: the usual screen. SYSTEM: the usual screen. LEARN: the usual screen. VOICE: the usual screen. DISKS: the usual screen. PDF: the usual screen. MESH: the usual screen. RAG: the usual screen. INBOX: the usual screen. TALES: the usual screen. K8S: the usual screen. LAB: the usual screen. STORE: the usual screen. FLOWS: the usual screen. GIT: the usual screen. DASH: the usual screen.");
        assert!(audits.lock().unwrap().iter().any(|a| a == "settings.display.sdk_apps cli on") && audits.lock().unwrap().iter().any(|a| a == "settings.display.sdk_apps cli off"));
        assert!(TOOLS.contains(&"display_sdk_apps") && TOOLS.contains(&"display_sdk_apps_set"));
    }
