//! Chat tools for the desktop theme, including the theme files a person wrote (F-SHELL-62): the list is free (files that cannot be read
//! are listed with the reason), changing the choice asks a card first. The choice is saved with the person's display settings and takes
//! effect when they sign in again (the open screens keep the colours they were drawn with).

pub use iyakki_shared::settingstools::{no_args, Entry};
pub use super::chat_settings::Env;
use serde_json::json;
use crate::apps::chat_port::ChatPort;


pub const TOOLS: [&str; 20] = ["display_skin", "display_skin_set", "display_screen_size", "display_wallpaper_picture_set", "display_type", "display_type_set", "display_themes", "display_theme_set", "display_wallpaper", "display_wallpaper_set", "display_fonts", "display_font_set", "display_board", "display_board_set", "display_look", "display_look_set", "display_dock", "display_dock_set", "display_sdk_apps", "display_sdk_apps_set"];

pub const PROMPT_RULE: &str = "\nDESKTOP THEMES: display_themes lists the built-in themes (dark, light, high-contrast), the theme files the person or an administrator put in the themes folder (a file that cannot be read is listed with the reason) and which one is chosen; display_theme_set chooses one and asks the person first. The choice applies the next time they sign in. DESKTOP WALLPAPER: display_wallpaper lists the wallpapers (theme, daylight, dusk, meadow, slate) and which one is chosen; display_wallpaper_set chooses one and asks the person first; it applies the next time they sign in (Settings, Display changes it at once with w). To use a picture you made or fetched, put it in the person's own folders as png or jpg and call display_wallpaper_picture_set with its path (a card names the file); display_screen_size says the screen's real size, and a drawing is made at that size (the picture tool uses it when you give no width); never tell the person to copy files by hand and never offer image models that list_models did not return. TYPE: display_type shows the line height (tight, normal, loose), the letter spacing (normal, wide, wider) and tabular figures (on or off) and display_type_set changes any of them and asks the person first; it applies at once in apps made with the UI SDK. DESKTOP FONTS: display_fonts lists the bundled fonts (DejaVu and Liberation, each with its licence) for the text and for code and which are chosen; display_font_set chooses the text font and/or the code font and asks the person first; it applies the next time they sign in (Settings, Appearance changes it at once with f and p). The text size stays as the person chose it. WIDGET BOARD (the home screen's machine page): display_board lists the widgets on it in order with their width and the ones that can be added (attention, approvals, vitals, runs, tokens, network, apps); display_board_set changes it with op add, remove, move (to position), size (half or full) or reset and asks the person first; it shows within a moment. DESKTOP LOOK: display_look lists the Looks (Default, Compact, Classic and the person's files), the one chosen and its parts (icon shape, style and size, launcher layout, dock and its pinned apps, top bar items); display_look_set chooses a Look by its key and/or changes parts of it by their Look-file keys (icon_style, icon_shape, icon_size, launcher, columns, density, dock, dock_items, topbar_items, ...) and asks the person first. The bell, the needs-you sign, Settings, the account and power always stay on the top bar. Accessibility settings overrule a Look. SKIN FILE: display_skin says whether the person keeps a skin file (the CSS-like text of a skin and a theme, one file per person) and whether it reads; display_skin_set keeps a text as that file, refusing it with every problem and its line when it is not understood, or takes the file away when the text is empty, and always asks the person first; it applies within a moment, and High contrast overrules it. DOCK: display_dock lists the apps pinned to the dock in order and the apps that can be pinned (JSON); display_dock_set pins, unpins or moves one app and asks the person first. SDK VERSIONS (experimental): EDIT, CLI, CALENDAR, RUNS (the small Runs screen; the full one has no switch), CHAT, REMOTE (Remote files) and SCAN (Net scan) each have a version written on the UI SDK next to the usual screen; display_sdk_apps says which the person chose (the usual screen is the default) and display_sdk_apps_set switches one (app edit, cli, calendar, runs, chat, remote or scan, enabled true or false) and asks the person first; it applies the next time the app is opened.";

/// F-SDK-5600: an SVG wallpaper is drawn this many pixels wide (the screen's usual width), at most this tall.
const WALLPAPER_SVG_WIDTH: u32 = 1920;
/// F-SDK-5601: the widths an SVG wallpaper may be drawn at (the screen's real width, as told by the assistant).
const WALLPAPER_WIDTH_MIN: u32 = 320;
const WALLPAPER_WIDTH_MAX: u32 = 7680;
const WALLPAPER_SVG_MAX_HEIGHT: u32 = 2160;
/// The largest picture file `display_wallpaper_picture_set` reads (the shell reads at most 12 MB of a wallpaper).
const WALLPAPER_PICTURE_MAX: usize = 12 << 20;

/// The most apps the dock holds (the shell shows at most this many).
pub const DOCK_MAX: usize = 10;

/// The person's pinned apps in order (their own list, else the Look's, else the shell's default set) and every app id that can be pinned.
pub fn dock_state(data: &std::path::Path, user: &str) -> (Vec<String>, Vec<String>) {
    use iyakki_uikit::look_registry as reg;
    let available: Vec<String> = iyakki_sec::policy::App::ALL.iter().map(|a| a.id().to_string()).collect();
    let pinned = reg::load_dock(data, user)
        .or_else(|| Some(reg::current(data, user).look.dock.items).filter(|i| !i.is_empty()))
        .unwrap_or_else(|| iyakki_uikit::look::DEFAULT_DOCK_IDS.iter().map(|s| s.to_string()).collect());
    (pinned.into_iter().filter(|p| available.contains(p)).take(DOCK_MAX).collect(), available)
}

pub fn entries(cx: &dyn ChatPort, env: &Env) -> Vec<Entry> {
    let mut v = Vec::new();
    {
        let (data, user) = (cx.data_dir().to_path_buf(), env.user.clone());
        v.push(Entry::read("Display", "display_themes", "List the desktop themes: the built-in ones, the person's own theme files and the shared ones (each with its name or, when the file cannot be read, why), and which one is chosen.", no_args(), move |_| {
            let chosen = iyakki_uikit::theme::load_choice(&data, &user).unwrap_or_else(|| "dark".into());
            let mut out = vec![format!("Chosen: {chosen}"), "Built in: dark, light, high-contrast".to_string()];
            let files = iyakki_uikit::usertheme::available(&data, &user);
            if files.is_empty() {
                out.push("Theme files: none (a file `name.theme` in the themes folder adds one).".into());
            }
            for (k, r) in files {
                out.push(match r {
                    Ok(u) => format!("Theme file {k}: {}", u.name),
                    Err(e) => format!("Theme file {k}: cannot be used: {e}"),
                });
            }
            Ok(out.join("\n"))
        }));
    }
    {
        let (data, user, e1) = (cx.data_dir().to_path_buf(), env.user.clone(), env.clone());
        let schema = json!({"type": "object", "properties": {"theme": {"type": "string", "description": "dark, light, high-contrast, or the key of a theme file from display_themes (for example midnight-blue)."}}, "required": ["theme"]});
        v.push(Entry::change("Display", "display_theme_set", "Choose the desktop theme: a built-in one or a theme file. A file that cannot be read is refused. It applies the next time the person signs in. The person approves a card first.", schema, |a| format!("Desktop theme: {}", a["theme"].as_str().unwrap_or("?")), move |a| {
            let t = a.get("theme").and_then(|x| x.as_str()).unwrap_or("").trim().to_lowercase();
            match t.as_str() {
                "dark" | "light" | "high-contrast" => {
                    iyakki_uikit::theme::save(&data, &user, iyakki_uikit::theme::ThemeId::from_key(&t));
                    e1.audit("settings.display.theme", &t);
                    Ok(format!("The theme {t} is chosen; it applies the next time you sign in."))
                }
                key => {
                    let (_, r) = iyakki_uikit::usertheme::available(&data, &user).into_iter().find(|(k, _)| k == key).ok_or_else(|| format!("there is no theme `{key}` (display_themes lists them)"))?;
                    let u = r.map_err(|e| format!("the theme file {key} cannot be used: {e}"))?;
                    iyakki_uikit::theme::save_choice(&data, &user, &format!("{}{key}", iyakki_uikit::usertheme::CHOICE_PREFIX));
                    e1.audit("settings.display.theme", &format!("file {key}"));
                    Ok(format!("The theme {} is chosen; it applies the next time you sign in.", u.name))
                }
            }
        }));
    }
    {
        let (data, user) = (cx.data_dir().to_path_buf(), env.user.clone());
        v.push(Entry::read("Display", "display_wallpaper", "Say what the desktop background is: the choices (theme default = the generated background of the Look, plain, daylight, dusk, meadow, slate, picture = the person's own image; each says whether it is a light picture), which one is chosen, and which Look-generated background shows now. Free.", no_args(), move |_| {
            use iyakki_uikit::wallpaper as wp;
            let chosen = wp::load(&data, &user);
            let mut out = vec![format!("Chosen: {}", chosen.key())];
            let look_chosen = iyakki_uikit::look_registry::load_choice(&data, &user).is_some();
            match chosen {
                wp::Id::Theme if look_chosen => {
                    let l = iyakki_uikit::look_registry::current(&data, &user).look;
                    out.push(format!("Showing: the background generated for the Look {} ({})", l.name, iyakki_uikit::lookbg::style_for(&l).describe()));
                }
                wp::Id::Theme => out.push("Showing: the theme's own background (no Look is chosen)".into()),
                _ => out.push(format!("Showing: {}. {}", chosen.name(), chosen.note())),
            }
            for w in wp::ALL {
                out.push(format!("Wallpaper {}: {} ({})", w.key(), w.name(), match w { wp::Id::Theme => "the Look's generated background, or the theme's own when no Look is chosen", wp::Id::Plain => "no picture", wp::Id::Picture => "wallpaper.png or wallpaper.jpg in the person's themes folder", _ if w.is_light() => "light picture", _ => "dark picture" }));
            }
            Ok(out.join("\n"))
        }));
    }
    {
        let (data, user, e1) = (cx.data_dir().to_path_buf(), env.user.clone(), env.clone());
        let schema = json!({"type": "object", "properties": {"wallpaper": {"type": "string", "description": "theme (the Look's generated background), plain, daylight, dusk, meadow, slate or picture (display_wallpaper lists them). A choice of the person is never replaced by a Look change."}}, "required": ["wallpaper"]});
        v.push(Entry::change("Display", "display_wallpaper_set", "Choose the desktop background. It applies the next time the person signs in. The person approves a card first.", schema, |a| format!("Desktop wallpaper: {}", a["wallpaper"].as_str().unwrap_or("?")), move |a| {
            use iyakki_uikit::wallpaper as wp;
            let k = a.get("wallpaper").and_then(|x| x.as_str()).unwrap_or("").trim().to_lowercase();
            let w = wp::ALL.into_iter().find(|w| w.key() == k).ok_or_else(|| format!("there is no wallpaper `{k}` (display_wallpaper lists them)"))?;
            wp::save(&data, &user, w);
            e1.audit("settings.display.wallpaper", w.key());
            Ok(format!("The background {} is chosen; it applies the next time you sign in. {}", w.name(), w.note()))
        }));
    }
    {
        // F-SDK-5601: the screen's real size, from the core (the display), so the assistant need not be told the number
        let core = cx.core();
        v.push(Entry::read("Display", "display_screen_size", "Say the real size of the screen in pixels as the core knows it from the display (or that it does not know it). A picture for the wallpaper is drawn at this width.", no_args(), move |_| {
            Ok(match core.desktop().screen_size() {
                Some((w, h)) => format!("The screen is {w} x {h} pixels."),
                None => format!("The core does not know the size of the screen; a picture is drawn {WALLPAPER_SVG_WIDTH} pixels wide unless you give a width."),
            })
        }));
    }
    {
        // F-SDK-5600: a picture of the person's own folders becomes the wallpaper. The core's files facet reads it (the person's home, its rules and
        // its limit), the in-house decoders prove it is a picture, and it is kept as `wallpaper.png` or `wallpaper.jpg` in the person's themes folder,
        // where the shell already looks for the Picture wallpaper. A card names the file first. An SVG is drawn at the screen width (`iyakki_web::svg`) and kept as a PNG.
        let (data, user, e1, core) = (cx.data_dir().to_path_buf(), env.user.clone(), env.clone(), cx.core());
        let schema = json!({"type": "object", "properties": {"file": {"type": "string", "description": "A png, jpg or svg picture: a path inside the person's home (for example Pictures/lake.png), or, with `chat`, a path inside that chat's work folder (for example lake.svg). Draw or fetch the picture first, then set it; never tell the person to copy files by hand."}, "chat": {"type": "string", "description": "Optional: the conversation whose work folder holds the file (then `file` is relative to that folder)."}, "width": {"type": "integer", "description": "Optional: the screen's width in pixels, 320 to 7680, for an svg to be drawn at (the core's screen width when not given, else 1920; display_screen_size says it)."}}, "required": ["file"]});
        v.push(Entry::change("Display", "display_wallpaper_picture_set", "Set a picture file (png or jpg, from the person's own folders) as the desktop wallpaper. It applies the next time the person signs in. The person approves a card naming the file first.", schema, |a| format!("Use {} as the desktop wallpaper", a["file"].as_str().unwrap_or("?")), move |a| {
            use iyakki_uikit::wallpaper as wp;
            let file = a.get("file").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
            if file.is_empty() {
                return Err("a file is needed (a path inside your home)".into());
            }
            // F-SDK-5601: the width the assistant gave (an SVG is drawn this wide); else the screen's real width as the core tells it; else 1920
            let svg_width = match a.get("width") {
                None | Some(serde_json::Value::Null) => core.desktop().screen_size().map_or(WALLPAPER_SVG_WIDTH, |(w, _)| w.clamp(WALLPAPER_WIDTH_MIN, WALLPAPER_WIDTH_MAX)),
                Some(w) => w.as_u64().filter(|w| (WALLPAPER_WIDTH_MIN..=WALLPAPER_WIDTH_MAX).contains(&u32::try_from(*w).unwrap_or(0))).map(|w| w as u32).ok_or_else(|| format!("the width must be a number of pixels from {WALLPAPER_WIDTH_MIN} to {WALLPAPER_WIDTH_MAX}"))?,
            };
            // F-SDK-5601: the picture may be in the chat's own work folder (`chat` names the conversation) instead of the person's home
            let chat = a.get("chat").and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
            let bytes = if chat.is_empty() {
                core.files().read_bytes(&e1.user, &file, WALLPAPER_PICTURE_MAX).map_err(|e| format!("the picture could not be read: {e}"))?
            } else {
                read_from_work_folder(&data, &user, &chat, &file)?
            };
            let head: &[u8] = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(&bytes);
            let is_svg = head.iter().find(|b| !b.is_ascii_whitespace()) == Some(&b'<');
            let mut bytes = bytes;
            // an SVG (the picture the assistant drew) is drawn at the screen's width with its own proportions and kept as a PNG; the shell only knows png and jpg
            let ext = if is_svg {
                let (nw, nh) = iyakki_web::svg::natural_size(&bytes).map_err(|e| format!("that file is not a picture the desktop can show: {e}"))?;
                if !(nw.is_finite() && nh.is_finite() && nw > 0.0 && nh > 0.0) {
                    return Err("that file is not a picture the desktop can show: it has no size".into());
                }
                let w = svg_width;
                let h = ((f64::from(w) * nh / nw).round() as u32).clamp(1, WALLPAPER_SVG_MAX_HEIGHT);
                let bmp = iyakki_web::svg::render(&bytes, Some((w, h))).map_err(|e| format!("that file is not a picture the desktop can show: {e}"))?;
                bytes = iyakki_frames::png::encode_rgba(bmp.width, bmp.height, &bmp.rgba);
                "svg"
            } else if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
                iyakki_web::png::decode(&bytes).map_err(|e| format!("that file is not a picture the desktop can show: {e}"))?;
                "png"
            } else if bytes.starts_with(&[0xFF, 0xD8]) {
                iyakki_web::image::decode(&bytes).map_err(|e| format!("that file is not a picture the desktop can show: {e}"))?;
                "jpg"
            } else {
                return Err("that file is not a png, jpg or svg picture".into());
            };
            // what is kept is a PNG whatever the source was
            let kept_ext = if ext == "svg" { "png" } else { ext };
            let who: String = user.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')).collect();
            let dir = data.join("themes").join(who);
            std::fs::create_dir_all(&dir).map_err(|_| "the wallpaper could not be kept on this computer".to_string())?;
            // only one picture file stays, so the shell never finds an older one of another type first
            for old in ["wallpaper.png", "wallpaper.jpg", "wallpaper.jpeg"] {
                let _ = std::fs::remove_file(dir.join(old));
            }
            std::fs::write(dir.join(format!("wallpaper.{kept_ext}")), &bytes).map_err(|_| "the wallpaper could not be kept on this computer".to_string())?;
            wp::save(&data, &user, wp::Id::Picture);
            e1.audit("settings.display.wallpaper", &format!("picture {ext}"));
            Ok("The picture is the wallpaper now; it applies the next time you sign in.".into())
        }));
    }
    {
        let (data, user) = (cx.data_dir().to_path_buf(), env.user.clone());
        v.push(Entry::read("Display", "display_type","Show the person's type choices for apps made with the UI SDK: line height (tight, normal, loose), letter spacing (normal, wide, wider) and tabular figures (on or off).", no_args(), move |_| {
            use iyakki_uikit::typeset;
            let p = typeset::load(&data, &user);
            let mut out = vec![format!("Chosen: {}", typeset::describe(p))];
            out.push(format!("Line height: {}", typeset::LINE_ALL.iter().map(|l| l.key()).collect::<Vec<_>>().join(", ")));
            out.push(format!("Letter spacing: {}", typeset::TRACKING_ALL.iter().map(|l| l.key()).collect::<Vec<_>>().join(", ")));
            Ok(out.join("\n"))
        }));
    }
    {
        let (data, user, e1) = (cx.data_dir().to_path_buf(), env.user.clone(), env.clone());
        let schema = json!({"type": "object", "properties": {"line_height": {"type": "string", "description": "tight, normal or loose."}, "letter_spacing": {"type": "string", "description": "normal, wide or wider."}, "tabular": {"type": "boolean", "description": "digits of one width."}}});
        v.push(Entry::change("Display", "display_type_set", "Change the line height, the letter spacing and/or tabular figures of the text in apps made with the UI SDK. The person approves a card first.", schema, |a| format!("Type: line height {}, letter spacing {}, tabular {}", a["line_height"].as_str().unwrap_or("unchanged"), a["letter_spacing"].as_str().unwrap_or("unchanged"), a["tabular"].as_bool().map_or("unchanged".to_string(), |b| b.to_string())), move |a| {
            use iyakki_uikit::typeset;
            let mut p = typeset::load(&data, &user);
            let (l, t, b) = (a.get("line_height").and_then(|x| x.as_str()), a.get("letter_spacing").and_then(|x| x.as_str()), a.get("tabular").and_then(|x| x.as_bool()));
            if l.is_none() && t.is_none() && b.is_none() {
                return Err("name a choice: `line_height`, `letter_spacing` and/or `tabular` (display_type lists them)".into());
            }
            if let Some(l) = l {
                p.line = typeset::LineHeight::from_key(l).ok_or_else(|| format!("there is no line height `{l}` (display_type lists them)"))?;
            }
            if let Some(t) = t {
                p.tracking = typeset::Tracking::from_key(t).ok_or_else(|| format!("there is no letter spacing `{t}` (display_type lists them)"))?;
            }
            if let Some(b) = b {
                p.tabular = b;
            }
            typeset::save(&data, &user, p);
            typeset::set_current(p);
            e1.audit("settings.display.type", &typeset::describe(p));
            Ok(format!("The type is set: {}.", typeset::describe(p)))
        }));
    }
    {
        let (data, user) = (cx.data_dir().to_path_buf(), env.user.clone());
        v.push(Entry::read("Display", "display_fonts", "List the bundled fonts (each with its licence) for the interface text (dejavu, liberation) and for code (dejavu, liberation) and which ones are chosen.", no_args(), move |_| {
            use iyakki_uikit::fonts;
            let (u, c) = fonts::load_choice(&data, &user);
            let mut out = vec![format!("Chosen: text {}, code {}", u.key(), c.key())];
            for f in fonts::UI_ALL {
                out.push(format!("Text font {}: {} ({})", f.key(), f.name(), f.licence()));
            }
            for f in fonts::CODE_ALL {
                out.push(format!("Code font {}: {} ({})", f.key(), f.name(), f.licence()));
            }
            Ok(out.join("\n"))
        }));
    }
    {
        let (data, user, e1) = (cx.data_dir().to_path_buf(), env.user.clone(), env.clone());
        let schema = json!({"type": "object", "properties": {"text": {"type": "string", "description": "dejavu or liberation: the font of the interface text (display_fonts lists them)."}, "code": {"type": "string", "description": "dejavu or liberation: the font of code and fixed-width text."}}});
        v.push(Entry::change("Display", "display_font_set", "Choose the font of the interface text and/or of code from the bundled ones. The text size stays as chosen. It applies the next time the person signs in. The person approves a card first.", schema, |a| format!("Fonts: text {}, code {}", a["text"].as_str().unwrap_or("unchanged"), a["code"].as_str().unwrap_or("unchanged")), move |a| {
            use iyakki_uikit::fonts;
            let (mut u, mut c) = fonts::load_choice(&data, &user);
            let (t, k) = (a.get("text").and_then(|x| x.as_str()), a.get("code").and_then(|x| x.as_str()));
            if t.is_none() && k.is_none() {
                return Err("name a font: `text` and/or `code` (display_fonts lists them)".into());
            }
            if let Some(t) = t {
                u = fonts::UiFont::from_key(t).ok_or_else(|| format!("there is no text font `{t}` (display_fonts lists them)"))?;
            }
            if let Some(k) = k {
                c = fonts::CodeFont::from_key(k).ok_or_else(|| format!("there is no code font `{k}` (display_fonts lists them)"))?;
            }
            fonts::save_choice(&data, &user, u, c);
            e1.audit("settings.display.font", &format!("{} {}", u.key(), c.key()));
            Ok(format!("The fonts are {} for text and {} for code; they apply the next time you sign in.", u.name(), c.name()))
        }));
    }
    {
        let (data, user) = (cx.data_dir().to_path_buf(), env.user.clone());
        v.push(Entry::read("Display", "display_board", "List the widgets on the home screen's machine page in order, each with its width (half or full), and the widgets that can still be added.", no_args(), move |_| {
            let b = iyakki_uikit::board::load(&data, &user);
            let mut out = vec![format!("Board: {} widget{}", b.slots.len(), if b.slots.len() == 1 { "" } else { "s" })];
            for (i, s) in b.slots.iter().enumerate() {
                out.push(format!("{}. {} [{}] ({} width)", i + 1, s.kind.title(), s.kind.key(), s.size.key()));
            }
            let miss: Vec<&str> = b.missing().iter().map(|k| k.key()).collect();
            out.push(format!("Can be added: {}", if miss.is_empty() { "nothing, every widget is on the board".to_string() } else { miss.join(", ") }));
            Ok(out.join("\n"))
        }));
    }
    {
        let (data, user, e1) = (cx.data_dir().to_path_buf(), env.user.clone(), env.clone());
        let schema = json!({"type": "object", "properties": {"op": {"type": "string", "description": "add, remove, move, size or reset"}, "widget": {"type": "string", "description": "attention, approvals, vitals, runs, tokens, network or apps (display_board lists them)"}, "position": {"type": "integer", "description": "for move: the new place, counted from 1"}, "size": {"type": "string", "description": "for size: half or full"}}, "required": ["op"]});
        v.push(Entry::change("Display", "display_board_set", "Change the widget board on the home screen's machine page: add or remove a widget, move it, make it half or full width, or put the usual board back. It is kept for the person and shows within a moment. The person approves a card first.", schema, |a| format!("Widget board: {} {}", a["op"].as_str().unwrap_or("?"), a["widget"].as_str().unwrap_or("")).trim().to_string(), move |a| {
            use iyakki_uikit::board::{self, Kind, Size};
            let op = a.get("op").and_then(|x| x.as_str()).unwrap_or("").trim().to_lowercase();
            let mut b = board::load(&data, &user);
            let kind = || -> Result<Kind, String> {
                let w = a.get("widget").and_then(|x| x.as_str()).unwrap_or("");
                Kind::from_key(w).ok_or_else(|| format!("there is no widget `{w}` (display_board lists them)"))
            };
            let at = |b: &board::Board, k: Kind| b.slots.iter().position(|s| s.kind == k).ok_or_else(|| format!("{} is not on the board", k.key()));
            let said = match op.as_str() {
                "add" => {
                    let k = kind()?;
                    if !b.add(k) {
                        return Err(format!("{} is already on the board", k.key()));
                    }
                    format!("Added {} at the end.", k.title())
                }
                "remove" => {
                    let k = kind()?;
                    let i = at(&b, k)?;
                    b.remove(i);
                    format!("Removed {}.", k.title())
                }
                "move" => {
                    let k = kind()?;
                    let i = at(&b, k)?;
                    let p = a.get("position").and_then(|x| x.as_u64()).filter(|p| *p >= 1).ok_or("move needs a position, counted from 1")? as usize;
                    let to = b.move_to(i, p - 1).unwrap_or(i);
                    format!("Moved {} to place {}.", k.title(), to + 1)
                }
                "size" => {
                    let k = kind()?;
                    let i = at(&b, k)?;
                    let z = a.get("size").and_then(|x| x.as_str()).and_then(Size::from_key).ok_or("size must be half or full")?;
                    b.set_size(i, z);
                    format!("{} is {} width now.", k.title(), z.key())
                }
                "reset" => {
                    b = board::Board::default();
                    "The usual board is back.".to_string()
                }
                other => return Err(format!("unknown op `{other}`: add, remove, move, size or reset")),
            };
            board::save(&data, &user, &b);
            iyakki_uikit::look_registry::notify_changed();
            e1.audit("settings.display.board", &format!("{op} {}", b.to_text()));
            Ok(said)
        }));
    }
    {
        let (data, user) = (cx.data_dir().to_path_buf(), env.user.clone());
        v.push(Entry::read("Display", "display_look", "List the desktop Looks (the built-in Default, Compact and Classic and the person's own files, each with its name or why it cannot be used), which one is chosen, and its parts: icon shape, style and size, the launcher layout and columns, the dock and its pinned apps, and the top bar items.", no_args(), move |_| {
            use iyakki_uikit::look_registry as reg;
            let chosen = reg::load_choice(&data, &user).unwrap_or_else(|| "default".into());
            let cur = reg::current(&data, &user).look;
            let mut out = vec![format!("Chosen: {chosen}")];
            for e in reg::available(&data, &user) {
                out.push(match e.result {
                    Ok(a) => format!("Look {}: {}{}", e.key, a.look.name, if e.builtin { " (built in)" } else { "" }),
                    Err(p) => format!("Look {}: cannot be used: {}", e.key, iyakki_uikit::look::problems_text(&p)),
                });
            }
            let pinned = reg::load_dock(&data, &user).unwrap_or_else(|| cur.dock.items.clone());
            out.push(format!("Icons: shape {}, style {}, size {}, names {}", cur.icons.shape.key(), cur.icons.style.key(), cur.icons.size.text(), if cur.icons.labels { "shown" } else { "hidden" }));
            out.push(format!("Launcher: {}, columns {}, spacing {}", cur.launcher.layout.key(), match cur.launcher.columns { iyakki_uikit::look::Columns::Auto => "auto".to_string(), iyakki_uikit::look::Columns::Fixed(n) => n.to_string() }, cur.launcher.density.key()));
            out.push(format!("Dock: {}, pinned apps: {}", cur.dock.position.key(), if pinned.is_empty() { "the usual ones".to_string() } else { pinned.join(", ") }));
            out.push(format!("Top bar items: {}", cur.topbar.items.iter().map(|i| i.key()).collect::<Vec<_>>().join(", ")));
            out.push(format!("Wallpaper: {}", cur.wallpaper.key()));
            Ok(out.join("\n"))
        }));
    }
    {
        let (data, user, e1) = (cx.data_dir().to_path_buf(), env.user.clone(), env.clone());
        let schema = json!({"type": "object", "properties": {
            "look": {"type": "string", "description": "the key of a Look from display_look (default, compact, classic or a file of the person's)."},
            "set": {"type": "object", "description": "parts to change, by their Look-file keys: icon_shape (squircle, circle, rounded, square), icon_style (gradient, flat, outline, glass, 3d), icon_size (S, M, L or 24 to 128), icon_labels (on, off), launcher (paged, grid, list), columns (auto or 3 to 8), density (compact, comfortable, roomy), dock (bottom, left, right, off), dock_items (a list of app ids such as [chat, browser]), dock_running (on, off), topbar_items (a list such as [clock, battery, network, volume, needs_you, bell, settings, account, power]), wallpaper (theme, daylight, dusk, meadow, slate), motion (full, reduced).", "additionalProperties": {"type": "string"}}
        }});
        v.push(Entry::change("Display", "display_look_set", "Choose a desktop Look and/or change parts of it (icons, launcher layout, dock and pinned apps, top bar items, wallpaper). The result is kept as the person's own Look and checked first: the bell, the needs-you sign, Settings, the account and power are always put back on the top bar. It applies within a moment. The person approves a card first.", schema, |a| {
            let what = a.get("look").and_then(|x| x.as_str()).map(|l| format!("Look {l}")).unwrap_or_default();
            let keys: Vec<String> = a.get("set").and_then(|x| x.as_object()).map(|o| o.keys().cloned().collect()).unwrap_or_default();
            format!("Desktop look: {}{}{}", what, if what.is_empty() || keys.is_empty() { "" } else { " and " }, if keys.is_empty() { String::new() } else { format!("change {}", keys.join(", ")) })
        }, move |a| {
            use iyakki_uikit::look_registry as reg;
            let key = a.get("look").and_then(|x| x.as_str()).map(|s| s.trim().to_lowercase()).filter(|s| !s.is_empty());
            let set = a.get("set").and_then(|x| x.as_object()).cloned().unwrap_or_default();
            if key.is_none() && set.is_empty() {
                return Err("name a `look` to choose and/or a `set` of parts to change (display_look lists them)".into());
            }
            if let Some(k) = &key {
                reg::choose(&data, &user, k).map_err(|p| iyakki_uikit::look::problems_text(&p))?;
            }
            if !set.is_empty() {
                // patch the Look's text, key by key (the text has every key), then let the parser check the whole file
                let mut text = reg::current(&data, &user).look.to_text();
                for (k, v) in &set {
                    let k = k.trim();
                    if !k.chars().all(|c| c.is_ascii_lowercase() || c == '_') || k == "name" || k == "format" {
                        return Err(format!("`{k}` is not a part of a Look that can be changed here"));
                    }
                    let v = v.as_str().map(String::from).or_else(|| v.as_array().map(|a| format!("[{}]", a.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(", ")))).unwrap_or_default();
                    if v.contains('\n') || v.contains('\r') {
                        return Err(format!("the value of `{k}` is not a single line"));
                    }
                    let mut found = false;
                    text = text.lines().map(|l| {
                        if l.trim_start().split('=').next().is_some_and(|x| x.trim() == k) && l.contains('=') {
                            found = true;
                            format!("{k} = {v}")
                        } else {
                            l.to_string()
                        }
                    }).collect::<Vec<_>>().join("\n");
                    if !found {
                        return Err(format!("there is no Look part `{k}` (display_look and the docs list them)"));
                    }
                }
                let parsed = iyakki_uikit::look::parse(&text).map_err(|p| iyakki_uikit::look::problems_text(&p))?;
                let put_back = parsed.fixes.clone();
                let mut l = parsed.look;
                l.name = "My look".into();
                if let Some(items) = set.get("dock_items") {
                    let _ = items; // the Look's own list; a pinned list the person made in the dock still wins
                    reg::clear_dock(&data, &user);
                }
                let a = reg::save_custom(&data, &user, &l).map_err(|p| iyakki_uikit::look::problems_text(&p))?;
                iyakki_uikit::wallpaper::save(&data, &user, a.look.wallpaper);
                let fixes: Vec<String> = put_back.into_iter().chain(a.fixes.clone()).collect();
                if !fixes.is_empty() {
                    e1.audit("settings.display.look", &format!("set {} (put back: {})", set.keys().cloned().collect::<Vec<_>>().join(","), fixes.join("; ")));
                    reg::notify_changed();
                    return Ok(format!("Your Look is updated. {}", fixes.join(" ")));
                }
            }
            e1.audit("settings.display.look", &format!("{}{}", key.as_deref().map(|k| format!("choose {k} ")).unwrap_or_default(), set.keys().cloned().collect::<Vec<_>>().join(",")));
            reg::notify_changed();
            Ok("The Look is chosen and kept; it applies within a moment.".to_string())
        }));
    }
    {
        // F-SDK-3900: the person's skin text. The text rules, the one file per person and the refusal in words are `iyakki_ui_sdk::skinfile`; this
        // only keeps (the card of Entry::change is the yes), audits (the size, never the text) and tells the shell.
        use iyakki_ui_sdk::skinfile::{self, Approval, DirSkinStore, SkinSet, SkinStore};
        let (data, user) = (cx.data_dir().to_path_buf(), env.user.clone());
        v.push(Entry::read("Display", "display_skin", "Say whether the person keeps a skin file (the CSS-like text of a skin and a theme) and whether it reads; a file that cannot be read is listed with every problem and its line. Free.", no_args(), move |_| {
            let store = DirSkinStore::new(&data);
            Ok(match store.read(&user) {
                None => "There is no skin file; the Look the person chose draws alone.".to_string(),
                Some(t) => match skinfile::check_text(&t) {
                    Ok(_) => format!("A skin file is kept ({} bytes) and it reads. It is in use unless High contrast is on.", t.len()),
                    Err(w) => format!("A skin file is kept ({} bytes) but it cannot be used: {w}", t.len()),
                },
            })
        }));
        let (data, user, e1) = (cx.data_dir().to_path_buf(), env.user.clone(), env.clone());
        let schema = json!({"type": "object", "properties": {"text": {"type": "string", "description": "The CSS-like skin text (a `skin` block, a `theme` block and selector blocks such as `button.primary:hover { glow: 0.6; }`; at most 8192 bytes). An empty text takes the skin file away."}}, "required": ["text"]});
        v.push(Entry::change("Display", "display_skin_set", "Keep a skin text as the person's skin file (how every app made with the UI SDK draws its buttons, panels and colours), or take the file away with an empty text. The text is checked first and refused with every problem and its line. It applies within a moment; High contrast overrules it. The person approves a card first.", schema, |a| {
            let n = a.get("text").and_then(|x| x.as_str()).map(str::len).unwrap_or(0);
            if n == 0 { "Take the skin file away".to_string() } else { format!("Keep a skin file of {n} bytes (how the apps draw)") }
        }, move |a| {
            let text = a.get("text").and_then(|x| x.as_str()).ok_or("a `text` is needed (an empty one takes the skin file away)")?;
            let mut store = DirSkinStore::new(&data);
            // the card was the yes: the SDK's rules still run in full (every problem and its line, the size, the name)
            let r = if text.trim().is_empty() { skinfile::remove(&mut store, &user, Approval::Yes) } else { skinfile::apply(&mut store, &user, text, Approval::Yes) };
            match r {
                SkinSet::Kept if text.trim().is_empty() => {
                    e1.audit("settings.display.skin_file", "removed");
                    iyakki_uikit::look_registry::notify_changed();
                    Ok("The skin file is taken away; the Look the person chose draws alone again.".into())
                }
                SkinSet::Kept => {
                    e1.audit("settings.display.skin_file", &format!("kept {} bytes", text.len()));
                    iyakki_uikit::look_registry::notify_changed();
                    Ok("The skin file is kept; it applies within a moment (High contrast overrules it).".into())
                }
                SkinSet::Refused(w) => Err(w),
                SkinSet::NeedsApproval | SkinSet::Declined => Err("the person did not approve".into()),
            }
        }));
    }
    {
        let (data, user) = (cx.data_dir().to_path_buf(), env.user.clone());
        v.push(Entry::read("Display", "display_dock", "List the apps pinned to the dock (in order) and the apps that can be pinned, as JSON: {\"pinned\": [...], \"available\": [...]}. The shell shows only the apps the person may use.", no_args(), move |_| {
            let (pinned, available) = dock_state(&data, &user);
            Ok(json!({"pinned": pinned, "available": available}).to_string())
        }));
    }
    {
        let (data, user, e1) = (cx.data_dir().to_path_buf(), env.user.clone(), env.clone());
        let schema = json!({"type": "object", "properties": {
            "op": {"type": "string", "description": "pin (add to the end), unpin (take off) or move (to `position`, 1 is first)"},
            "app": {"type": "string", "description": "an app id from display_dock, such as chat or browser"},
            "position": {"type": "integer", "description": "for move: the place in the dock, 1 is first"}
        }, "required": ["op", "app"]});
        v.push(Entry::change("Display", "display_dock_set", "Pin an app to the dock, unpin it, or move it to another place. It is kept for the person and shows within a moment. The person approves a card first.", schema, |a| format!("Dock: {} {}", a["op"].as_str().unwrap_or("?"), a["app"].as_str().unwrap_or("?")), move |a| {
            let op = a.get("op").and_then(|x| x.as_str()).unwrap_or("").trim().to_lowercase();
            let app = a.get("app").and_then(|x| x.as_str()).unwrap_or("").trim().to_lowercase();
            let (mut pinned, available) = dock_state(&data, &user);
            if !available.contains(&app) {
                return Err(format!("there is no app `{app}` to pin (display_dock lists them)"));
            }
            let at = pinned.iter().position(|p| *p == app);
            let said = match op.as_str() {
                "pin" => {
                    if at.is_some() {
                        return Err(format!("`{app}` is already in the dock"));
                    }
                    if pinned.len() >= DOCK_MAX {
                        return Err(format!("the dock holds at most {DOCK_MAX} apps; unpin one first"));
                    }
                    pinned.push(app.clone());
                    format!("Pinned {app}.")
                }
                "unpin" => {
                    let Some(i) = at else { return Err(format!("`{app}` is not in the dock")) };
                    pinned.remove(i);
                    format!("Unpinned {app}.")
                }
                "move" => {
                    let Some(i) = at else { return Err(format!("`{app}` is not in the dock")) };
                    let to = a.get("position").and_then(|x| x.as_u64()).filter(|p| *p >= 1).ok_or("say the `position` to move to (1 is first)")? as usize;
                    let x = pinned.remove(i);
                    let to = (to - 1).min(pinned.len());
                    pinned.insert(to, x);
                    format!("Moved {app} to place {}.", to + 1)
                }
                _ => return Err("`op` is pin, unpin or move".into()),
            };
            iyakki_uikit::look_registry::save_dock(&data, &user, &pinned);
            e1.audit("settings.display.dock", &format!("{op} {app}"));
            iyakki_uikit::look_registry::notify_changed();
            Ok(said)
        }));
    }
    {
        let core = cx.core().clone();
        let user = env.user.clone();
        v.push(Entry::read("Display", "display_sdk_apps", iyakki_shared::sdkapps::read_tool_description(), no_args(), move |_| {
            let kept = core.app_data().get(&user, iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::KEY);
            let ide = core.app_data().get(&user, iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::IDE_BOARD_KEY);
            let hf = core.app_data().get(&user, iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::HOSTFILES_KEY);
            Ok(format!("{} {} {}", iyakki_shared::sdkapps::describe(kept.as_deref()), iyakki_shared::sdkapps::describe_ide_board(ide.as_deref()), iyakki_shared::sdkapps::describe_hostfiles(hf.as_deref())))
        }));
    }
    {
        let (core, user, e1) = (cx.core().clone(), env.user.clone(), env.clone());
        let schema = json!({"type": "object", "properties": {"app": {"type": "string", "description": format!("One of {} (runs is the small Runs screen; widgets is the component test bench, which opens in place of SAMPLE), or all for every app at once, or `ide-board` for the Board tab of the AI IDE, or `hostfiles` for the host files entries (save to the computer, a shared folder's options).",iyakki_shared::sdkapps::ids_text())}, "enabled": {"type": "boolean", "description": "true: open the version written on the UI SDK (experimental); false: the usual screen."}}, "required": ["app", "enabled"]});
        v.push(Entry::change("Display", "display_sdk_apps_set", iyakki_shared::sdkapps::set_tool_description(), schema, |a| format!("{}: {}", a["app"].as_str().unwrap_or("?").to_uppercase(), if a["enabled"].as_bool() == Some(true) { "the SDK version" } else { "the usual screen" }), move |a| {
            let app = a.get("app").and_then(|x| x.as_str()).unwrap_or("").trim().to_lowercase();
            let on = a.get("enabled").and_then(|x| x.as_bool()).ok_or("say `enabled`: true or false")?;
            let state = core.app_data();
            if app == iyakki_shared::sdkapps::IDE_BOARD {
                state.set(&user, iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::IDE_BOARD_KEY, if on { "on" } else { "off" })?;
                e1.audit("settings.display.sdk_apps", &format!("{app} {}", if on { "on" } else { "off" }));
                return Ok(format!("{} It applies the next time a workspace is opened in the AI IDE.", iyakki_shared::sdkapps::describe_ide_board(Some(if on { "on" } else { "off" }))));
            }
            if app == iyakki_shared::sdkapps::HOSTFILES {
                state.set(&user, iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::HOSTFILES_KEY, if on { "on" } else { "off" })?;
                e1.audit("settings.display.sdk_apps", &format!("{app} {}", if on { "on" } else { "off" }));
                return Ok(format!("{} It applies the next time a file is saved to the computer or a shared folder's options are opened.", iyakki_shared::sdkapps::describe_hostfiles(Some(if on { "on" } else { "off" }))));
            }
            let now = state.get(&user, iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::KEY);
            // `all` is the master switch: every app on, or every app off, over the same kept text
            let next = if app == "all" {
                if on { iyakki_shared::sdkapps::set_all(now.as_deref()) } else { iyakki_shared::sdkapps::clear_all(now.as_deref()) }
            } else {
                iyakki_shared::sdkapps::with(now.as_deref(), &app, on)?
            };
            state.set(&user, iyakki_shared::sdkapps::APP, iyakki_shared::sdkapps::KEY, &next)?;
            e1.audit("settings.display.sdk_apps", &format!("{app} {}", if on { "on" } else { "off" }));
            Ok(format!("{} It applies the next time the app is opened.", iyakki_shared::sdkapps::describe(Some(&next))))
        }));
    }
    v
}



/// F-SDK-5601: read a picture from one chat's work folder (`data/work/<person>/<chat>`, the folder the core's `session_workdir` makes) for the wallpaper. Only plain names are
/// taken, `file` must be a relative path without `..`, and the file found must still be inside the folder after links are followed. The folder is never created here.
fn read_from_work_folder(data: &std::path::Path, user: &str, chat: &str, file: &str) -> Result<Vec<u8>, String> {
    let bad = || "the picture must be a path inside the chat's work folder".to_string();
    let plain = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if !plain(chat) || !plain(user) {
        return Err(bad());
    }
    let rel = std::path::Path::new(file);
    if rel.is_absolute() || !rel.components().all(|c| matches!(c, std::path::Component::Normal(_))) {
        return Err(bad());
    }
    let root = std::fs::canonicalize(data.join("work").join(user).join(chat)).map_err(|_| "the picture could not be read: this chat has no work folder".to_string())?;
    let full = std::fs::canonicalize(root.join(rel)).map_err(|_| "the picture could not be read: there is no such file in the chat's work folder".to_string())?;
    if !full.starts_with(&root) {
        return Err(bad());
    }
    let len = std::fs::metadata(&full).map_err(|_| bad())?.len();
    if len > WALLPAPER_PICTURE_MAX as u64 {
        return Err("the picture could not be read: the file is too large".into());
    }
    std::fs::read(&full).map_err(|_| "the picture could not be read".to_string())
}
