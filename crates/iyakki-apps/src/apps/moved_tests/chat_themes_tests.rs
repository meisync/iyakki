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

    /// F-SDK-5600 (red first: the tool was not there). A picture of the person's own folders becomes the wallpaper through the core's files; the tool asks, refuses
    /// a file that is not a picture (an SVG that cannot be drawn included), a missing file and a path outside the home, keeps one picture file only and logs the choice by name.
    #[test]
    fn a_picture_of_the_persons_folders_becomes_the_wallpaper_after_a_card_and_bad_files_are_refused() {
        let mut cx = crate::apps::tests::cx_with_admin_store("chatwallpic");
        let core = Arc::new(iyakki_core_fake::FakeCore::new());
        cx.core = core.clone();
        cx.services.on_login("root", "rootpass12", true);
        let audits = Arc::new(Mutex::new(Vec::new()));
        let a2 = audits.clone();
        let settings = Arc::new(Mutex::new(iyakki_shared::settings::SettingsStore::open(&cx.data_dir().join("settings.json")).unwrap()));
        let env = Env { dir: cx.data_dir().to_path_buf(), user: "root".into(), admin: true, settings: iyakki_shared::settings_ref::SettingsRef::of_store(&settings), audit: Arc::new(move |a, d| a2.lock().unwrap().push(format!("{a} {d}"))) };
        let dir = cx.data_dir().to_path_buf();
        let t = SettingsTools::new(Arc::new(NoTools), true, entries(&CxChat(&cx), &env));
        assert_eq!(t.defs().iter().find(|x| x.spec.name == "display_wallpaper_picture_set").unwrap().risk, Risk::Ask, "a card first");
        let png: [u8; 73] = [137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 2, 8, 2, 0, 0, 0, 253, 212, 154, 115, 0, 0, 0, 16, 73, 68, 65, 84, 120, 156, 99, 56, 33, 39, 7, 68, 12, 16, 10, 0, 31, 38, 4, 17, 162, 143, 34, 175, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130];
        let tree = core.file_tree_fake();
        tree.put_bytes("root", "Pictures/lake.png", &png);
        tree.put_file("root", "Pictures/note.txt", "not a picture");
        tree.put_file("root", "Pictures/broken.svg", "<html><body>not a drawing</body></html>");
        for (file, want) in [("Pictures/broken.svg", "not a picture"), ("Pictures/note.txt", "not a png, jpg or svg"), ("Pictures/none.png", "could not be read"), ("../etc/passwd", "could not be read"), ("", "a file is needed")] {
            let e = t.call("display_wallpaper_picture_set", &json!({"file": file})).unwrap_err();
            assert!(e.contains(want), "{file}: {e}");
        }
        assert_eq!(iyakki_uikit::wallpaper::load(&dir, "root"), iyakki_uikit::wallpaper::Id::Theme, "the refusals saved nothing");
        assert!(t.call("display_wallpaper_picture_set", &json!({"file": "Pictures/lake.png"})).unwrap().contains("next time you sign in"));
        assert_eq!(iyakki_uikit::wallpaper::load(&dir, "root"), iyakki_uikit::wallpaper::Id::Picture);
        assert_eq!(std::fs::read(dir.join("themes/root/wallpaper.png")).unwrap(), png.to_vec());
        assert!(audits.lock().unwrap().iter().any(|a| a == "settings.display.wallpaper picture png"));
        assert!(TOOLS.contains(&"display_wallpaper_picture_set"));
        // an SVG the assistant drew is drawn at the screen's size and kept as a PNG (F-SDK-5600: no more "make a png instead")
        tree.put_file("root", "Pictures/sky.svg", "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"20\"><rect width=\"40\" height=\"20\" fill=\"#ff0000\"/></svg>");
        assert!(t.call("display_wallpaper_picture_set", &json!({"file": "Pictures/sky.svg"})).unwrap().contains("next time you sign in"));
        let kept = std::fs::read(dir.join("themes/root/wallpaper.png")).unwrap();
        let bmp = iyakki_web::png::decode(&kept).expect("the kept file is a PNG");
        assert_eq!((bmp.width, bmp.height), (1920, 960), "drawn to the screen's width, the picture's own proportions");
        let mid = ((bmp.height / 2) * bmp.width + bmp.width / 2) as usize * 4;
        assert_eq!(&bmp.rgba[mid..mid + 3], &[255, 0, 0], "the rectangle of the SVG is on the picture");
        assert!(audits.lock().unwrap().iter().any(|a| a == "settings.display.wallpaper picture svg"));
    }

    /// F-SDK-5601 (red first: the core told the tool nothing about the screen). The core says the screen's real size: `display_screen_size` (read, no card) reports it
    /// (or that the core does not know it), and `display_wallpaper_picture_set` draws an SVG at that width when the assistant gave none; a `width` given still wins.
    #[test]
    fn the_core_tells_the_screen_size_and_an_svg_wallpaper_is_drawn_at_it_unless_a_width_is_given() {
        let mut cx = crate::apps::tests::cx_with_admin_store("chatwallsize");
        let core = Arc::new(iyakki_core_fake::FakeCore::new());
        cx.core = core.clone();
        cx.services.on_login("root", "rootpass12", true);
        let settings = Arc::new(Mutex::new(iyakki_shared::settings::SettingsStore::open(&cx.data_dir().join("settings.json")).unwrap()));
        let env = Env { dir: cx.data_dir().to_path_buf(), user: "root".into(), admin: true, settings: iyakki_shared::settings_ref::SettingsRef::of_store(&settings), audit: Arc::new(|_, _| {}) };
        let dir = cx.data_dir().to_path_buf();
        let t = SettingsTools::new(Arc::new(NoTools), true, entries(&CxChat(&cx), &env));
        assert_eq!(t.defs().iter().find(|x| x.spec.name == "display_screen_size").unwrap().risk, Risk::Safe, "a read: no card");
        assert!(TOOLS.contains(&"display_screen_size"));
        core.file_tree_fake().put_file("root", "Pictures/sky.svg", "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"20\"><rect width=\"40\" height=\"20\" fill=\"#ff0000\"/></svg>");
        let width_kept = || iyakki_web::png::decode(&std::fs::read(dir.join("themes/root/wallpaper.png")).unwrap()).unwrap().width;
        // the core does not know the screen: say so, and keep 1920
        assert!(t.call("display_screen_size", &json!({})).unwrap().contains("does not know"));
        t.call("display_wallpaper_picture_set", &json!({"file": "Pictures/sky.svg"})).unwrap();
        assert_eq!(width_kept(), 1920);
        // the core knows it
        core.ui_state_fake().set_screen_size(Some((1600, 900)));
        assert!(t.call("display_screen_size", &json!({})).unwrap().contains("1600 x 900"));
        t.call("display_wallpaper_picture_set", &json!({"file": "Pictures/sky.svg"})).unwrap();
        assert_eq!(width_kept(), 1600, "the core's width, not 1920");
        t.call("display_wallpaper_picture_set", &json!({"file": "Pictures/sky.svg", "width": 1280})).unwrap();
        assert_eq!(width_kept(), 1280, "a given width wins");
    }

    /// F-SDK-5600 / F-SDK-5601 (red first: the tool had no `chat` and no `width`). The picture the assistant drew sits in the chat's own work folder: `chat` names the
    /// conversation, `file` is then a path inside that folder (nothing above it, no link out of it, no other person's folder), and `width` draws an SVG at the screen's
    /// real width (the assistant reads it from the screen; 320 to 7680; 1920 when not given).
    #[test]
    fn a_picture_in_the_chat_work_folder_becomes_the_wallpaper_at_the_asked_width_and_nothing_outside_the_folder_is_reached() {
        let mut cx = crate::apps::tests::cx_with_admin_store("chatwallwork");
        let core = Arc::new(iyakki_core_fake::FakeCore::new());
        cx.core = core.clone();
        cx.services.on_login("root", "rootpass12", true);
        let audits = Arc::new(Mutex::new(Vec::new()));
        let a2 = audits.clone();
        let settings = Arc::new(Mutex::new(iyakki_shared::settings::SettingsStore::open(&cx.data_dir().join("settings.json")).unwrap()));
        let env = Env { dir: cx.data_dir().to_path_buf(), user: "root".into(), admin: true, settings: iyakki_shared::settings_ref::SettingsRef::of_store(&settings), audit: Arc::new(move |a, d| a2.lock().unwrap().push(format!("{a} {d}"))) };
        let dir = cx.data_dir().to_path_buf();
        let t = SettingsTools::new(Arc::new(NoTools), true, entries(&CxChat(&cx), &env));
        let wd = CxChat(&cx).session_workdir("chat1").unwrap();
        std::fs::write(wd.join("sky.svg"), "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"20\"><rect width=\"40\" height=\"20\" fill=\"#00ff00\"/></svg>").unwrap();
        std::fs::create_dir_all(wd.join("art")).unwrap();
        std::fs::copy(wd.join("sky.svg"), wd.join("art/inner.svg")).unwrap();
        // a file of the person's home is not reachable by the work folder name, and the other way round
        core.file_tree_fake().put_file("root", "Pictures/home.svg", "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4\" height=\"4\"/>");
        // a file outside the work folder, and a link that leads out of it
        std::fs::write(dir.join("outside.svg"), "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4\" height=\"4\"/>").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.join("outside.svg"), wd.join("link.svg")).unwrap();
        for (a, want) in [
            (json!({"chat": "chat1", "file": "../../../outside.svg"}), "work folder"),
            (json!({"chat": "chat1", "file": "/etc/passwd"}), "work folder"),
            (json!({"chat": "chat1", "file": "none.svg"}), "could not be read"),
            (json!({"chat": "chat1", "file": "link.svg"}), "work folder"),
            (json!({"chat": "../chat1", "file": "sky.svg"}), "work folder"),
            (json!({"chat": "other-chat", "file": "sky.svg"}), "could not be read"),
            (json!({"file": "sky.svg", "width": 100}), "width"),
            (json!({"file": "Pictures/home.svg", "width": 99999}), "width"),
        ] {
            let e = t.call("display_wallpaper_picture_set", &a).unwrap_err();
            assert!(e.contains(want), "{a}: {e}");
        }
        assert_eq!(iyakki_uikit::wallpaper::load(&dir, "root"), iyakki_uikit::wallpaper::Id::Theme, "the refusals saved nothing");
        assert!(t.call("display_wallpaper_picture_set", &json!({"chat": "chat1", "file": "art/inner.svg", "width": 1280})).unwrap().contains("next time you sign in"));
        let bmp = iyakki_web::png::decode(&std::fs::read(dir.join("themes/root/wallpaper.png")).unwrap()).expect("a PNG");
        assert_eq!((bmp.width, bmp.height), (1280, 640), "drawn at the width asked for");
        assert!(t.call("display_wallpaper_picture_set", &json!({"chat": "chat1", "file": "sky.svg"})).unwrap().contains("next time you sign in"));
        let bmp = iyakki_web::png::decode(&std::fs::read(dir.join("themes/root/wallpaper.png")).unwrap()).unwrap();
        assert_eq!((bmp.width, bmp.height), (1920, 960), "1920 when no width is given");
        assert!(audits.lock().unwrap().iter().any(|a| a == "settings.display.wallpaper picture svg"));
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
        assert_eq!(t.call("display_sdk_apps", &json!({})).unwrap(), "EDIT: the usual screen. CLI: the usual screen. CALENDAR: the SDK version. RUNS: the usual screen. CHAT: the SDK version. SETTINGS: the SDK version. WIDGETS: the usual screen. DOCTOR: the usual screen. CAMERAS: the usual screen. LINUXWIN: the usual screen. REMOTE: the usual screen. SCAN: the usual screen. DEVTOOLS: the usual screen. CHECKUP: the usual screen. SYSTEM: the usual screen. DISKS: the usual screen. PDF: the usual screen. MESH: the usual screen. RAG: the usual screen. INBOX: the usual screen. TALES: the usual screen. K8S: the usual screen. LAB: the usual screen. STORE: the SDK version. FLOWS: the usual screen. GIT: the usual screen. DASH: the usual screen. The AI IDE's Board tab (ide-board): the usual screen. The host files entries (save to the computer, the options of a shared folder; hostfiles): the SDK app.");
        assert!(t.call("display_sdk_apps_set", &json!({"app": "cli"})).unwrap_err().contains("enabled"));
        assert!(t.call("display_sdk_apps_set", &json!({"app": "markdown", "enabled": true})).unwrap_err().contains("edit, cli, calendar, runs, chat, settings, widgets, doctor, cameras, linuxwin, remote, scan, devtools, checkup, system, disks, pdf, mesh, rag, inbox, tales, k8s, lab, store, flows, git and dash"));
        assert_eq!(t.call("display_sdk_apps", &json!({})).unwrap(), "EDIT: the usual screen. CLI: the usual screen. CALENDAR: the SDK version. RUNS: the usual screen. CHAT: the SDK version. SETTINGS: the SDK version. WIDGETS: the usual screen. DOCTOR: the usual screen. CAMERAS: the usual screen. LINUXWIN: the usual screen. REMOTE: the usual screen. SCAN: the usual screen. DEVTOOLS: the usual screen. CHECKUP: the usual screen. SYSTEM: the usual screen. DISKS: the usual screen. PDF: the usual screen. MESH: the usual screen. RAG: the usual screen. INBOX: the usual screen. TALES: the usual screen. K8S: the usual screen. LAB: the usual screen. STORE: the SDK version. FLOWS: the usual screen. GIT: the usual screen. DASH: the usual screen. The AI IDE's Board tab (ide-board): the usual screen. The host files entries (save to the computer, the options of a shared folder; hostfiles): the SDK app.", "refusals kept nothing");
        let said = t.call("display_sdk_apps_set", &json!({"app": "cli", "enabled": true})).unwrap();
        assert!(said.contains("CLI: the SDK version") && said.contains("next time the app is opened"), "{said}");
        assert!(t.describe("display_sdk_apps_set", &json!({"app": "cli", "enabled": true})).contains("CLI: the SDK version"));
        // the same text the shell reads: the core's app data of the person
        let kept = cx.core.app_data().get("root", iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::KEY);
        assert_eq!(kept.as_deref(), Some("cli"));
        assert_eq!(cx.core.app_data().get("alice", iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::KEY), None, "another person's apps are untouched");
        t.call("display_sdk_apps_set", &json!({"app": "edit", "enabled": true})).unwrap();
        t.call("display_sdk_apps_set", &json!({"app": "cli", "enabled": false})).unwrap();
        assert_eq!(t.call("display_sdk_apps", &json!({})).unwrap(), "EDIT: the SDK version. CLI: the usual screen. CALENDAR: the SDK version. RUNS: the usual screen. CHAT: the SDK version. SETTINGS: the SDK version. WIDGETS: the usual screen. DOCTOR: the usual screen. CAMERAS: the usual screen. LINUXWIN: the usual screen. REMOTE: the usual screen. SCAN: the usual screen. DEVTOOLS: the usual screen. CHECKUP: the usual screen. SYSTEM: the usual screen. DISKS: the usual screen. PDF: the usual screen. MESH: the usual screen. RAG: the usual screen. INBOX: the usual screen. TALES: the usual screen. K8S: the usual screen. LAB: the usual screen. STORE: the SDK version. FLOWS: the usual screen. GIT: the usual screen. DASH: the usual screen. The AI IDE's Board tab (ide-board): the usual screen. The host files entries (save to the computer, the options of a shared folder; hostfiles): the SDK app.");
        assert!(audits.lock().unwrap().iter().any(|a| a == "settings.display.sdk_apps cli on") && audits.lock().unwrap().iter().any(|a| a == "settings.display.sdk_apps cli off"));
        assert!(TOOLS.contains(&"display_sdk_apps") && TOOLS.contains(&"display_sdk_apps_set"));
    }

    #[test]
    fn the_ide_board_choice_is_made_with_the_same_tools_kept_apart_from_the_apps_and_the_ide_reads_it() {
        let cx = crate::apps::tests::cx_with_admin_store("chatidebrd");
        cx.services.on_login("root", "rootpass12", true);
        let audits = Arc::new(Mutex::new(Vec::new()));
        let a2 = audits.clone();
        let settings = Arc::new(Mutex::new(iyakki_shared::settings::SettingsStore::open(&cx.data_dir().join("settings.json")).unwrap()));
        let env = Env { dir: cx.data_dir().to_path_buf(), user: "root".into(), admin: true, settings: iyakki_shared::settings_ref::SettingsRef::of_store(&settings), audit: Arc::new(move |a, d| a2.lock().unwrap().push(format!("{a} {d}"))) };
        let t = SettingsTools::new(Arc::new(NoTools), true, entries(&CxChat(&cx), &env));
        assert!(!crate::apps::board_host::chosen(&*cx.core, "root"), "the usual Board tab is the default");
        assert!(t.call("display_sdk_apps", &json!({})).unwrap().ends_with("The AI IDE's Board tab (ide-board): the usual screen. The host files entries (save to the computer, the options of a shared folder; hostfiles): the SDK app."));
        let said = t.call("display_sdk_apps_set", &json!({"app": "ide-board", "enabled": true})).unwrap();
        assert!(said.contains("the SDK version") && said.contains("opened in the AI IDE"), "{said}");
        assert!(crate::apps::board_host::chosen(&*cx.core, "root"));
        assert_eq!(cx.core.app_data().get("root", iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::KEY), None, "the apps' own choice is untouched");
        assert!(!crate::apps::board_host::chosen(&*cx.core, "alice"), "another person keeps the usual tab");
        assert!(t.call("display_sdk_apps", &json!({})).unwrap().ends_with("The AI IDE's Board tab (ide-board): the SDK version. The host files entries (save to the computer, the options of a shared folder; hostfiles): the SDK app."));
        t.call("display_sdk_apps_set", &json!({"app": "ide-board", "enabled": false})).unwrap();
        assert!(!crate::apps::board_host::chosen(&*cx.core, "root"));
        assert!(audits.lock().unwrap().iter().any(|a| a == "settings.display.sdk_apps ide-board on") && audits.lock().unwrap().iter().any(|a| a == "settings.display.sdk_apps ide-board off"));
        assert!(t.describe("display_sdk_apps_set", &json!({"app": "ide-board", "enabled": true})).contains("IDE-BOARD") || t.describe("display_sdk_apps_set", &json!({"app": "ide-board", "enabled": true})).contains("SDK version"));
    }

    /// F-SDK-3900 (lane M1): the skin text tools. Written before the tools (red: the tool names were not there).
    #[test]
    fn the_skin_tools_read_free_ask_before_keeping_refuse_a_bad_text_with_its_lines_and_take_the_file_away() {
        let cx = crate::apps::tests::cx_with_admin_store("chatskin");
        cx.services.on_login("root", "rootpass12", true);
        let audits = Arc::new(Mutex::new(Vec::new()));
        let a2 = audits.clone();
        let settings = Arc::new(Mutex::new(iyakki_shared::settings::SettingsStore::open(&cx.data_dir().join("settings.json")).unwrap()));
        let env = Env { dir: cx.data_dir().to_path_buf(), user: "root".into(), admin: true, settings: iyakki_shared::settings_ref::SettingsRef::of_store(&settings), audit: Arc::new(move |a, d| a2.lock().unwrap().push(format!("{a} {d}"))) };
        let dir = cx.data_dir().to_path_buf();
        let file = dir.join("themes/root/skin-root.css");
        let t = SettingsTools::new(Arc::new(NoTools), true, entries(&CxChat(&cx), &env));
        let d = t.defs();
        assert_eq!(d.iter().find(|x| x.spec.name == "display_skin").unwrap().risk, Risk::Safe);
        assert_eq!(d.iter().find(|x| x.spec.name == "display_skin_set").unwrap().risk, Risk::Ask, "it changes how the whole screen looks: it always asks");
        assert!(t.call("display_skin", &json!({})).unwrap().contains("no skin file"));
        // a bad text: refused with every line, nothing kept
        let e = t.call("display_skin_set", &json!({"text": "skin { base: nowhere; }\nbutton.huge { glow: 1; }\n"})).unwrap_err();
        assert!(e.contains("line 1") && e.contains("line 2"), "{e}");
        assert!(!file.exists());
        assert!(t.call("display_skin_set", &json!({})).is_err(), "a text is needed (an empty one takes the file away)");
        // a good text: kept in the person's own file, the shell is told, the audit line names the size and not the text
        iyakki_uikit::look_registry::take_changed();
        let ok = t.call("display_skin_set", &json!({"text": iyakki_ui_sdk::stylesheet::SAMPLE_SHEET})).unwrap();
        assert!(ok.contains("kept"), "{ok}");
        assert!(file.is_file());
        assert!(iyakki_uikit::look_registry::take_changed());
        assert!(audits.lock().unwrap().iter().any(|a| a.starts_with("settings.display.skin_file kept") && !a.contains("theme {")));
        assert!(t.call("display_skin", &json!({})).unwrap().contains("A skin file is kept"));
        assert!(t.describe("display_skin_set", &json!({"text": iyakki_ui_sdk::stylesheet::SAMPLE_SHEET})).to_lowercase().contains("skin"));
        // an empty text takes it away
        let gone = t.call("display_skin_set", &json!({"text": ""})).unwrap();
        assert!(gone.contains("taken away"), "{gone}");
        assert!(!file.exists());
        assert!(audits.lock().unwrap().iter().any(|a| a == "settings.display.skin_file removed"));
        assert!(TOOLS.contains(&"display_skin") && TOOLS.contains(&"display_skin_set"));
    }

    /// Neon HUD (lane hud-theme): the chat tools list the shipped Neon HUD skin free, choosing it asks a card (Risk::Ask), the choice is the person's own, audited, and the
    /// shell is told; a wrong key is refused and keeps the one before. No new tool: a skin is a Look, so `display_look` / `display_look_set` are the tools.
    #[test]
    fn neon_hud_is_listed_by_display_look_and_chosen_by_display_look_set_with_a_card_and_an_audit_line() {
        let cx = crate::apps::tests::cx_with_admin_store("chatneonhud");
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
        assert!(t.call("display_look", &json!({})).unwrap().contains("Look neon-hud: Neon HUD (built in)"));
        assert!(t.call("display_look_set", &json!({"look": "neon-hud-typo"})).is_err());
        assert_eq!(iyakki_uikit::look_registry::load_choice(&dir, "root"), None, "a refusal saves nothing");
        assert!(t.describe("display_look_set", &json!({"look": "neon-hud"})).contains("Look neon-hud"), "the card names the Look");
        assert!(t.call("display_look_set", &json!({"look": "neon-hud"})).is_ok());
        assert_eq!(iyakki_uikit::look_registry::load_choice(&dir, "root").as_deref(), Some("neon-hud"));
        let now = iyakki_uikit::look_registry::current(&dir, "root").look;
        assert_eq!(now.name, "Neon HUD");
        assert!(iyakki_uikit::look_registry::take_changed(), "the shell is told");
        assert!(audits.lock().unwrap().iter().any(|a| a.starts_with("settings.display.look")));
        assert!(t.call("display_look", &json!({})).unwrap().contains("Chosen: neon-hud"));
    }
