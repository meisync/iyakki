//! Settings, Appearance: the person's Look with a live preview, the wallpaper as swatches, the fonts and type, the icon style, shape and size, the
//! launcher layout, the dock and its pinned apps, the top bar items and the experimental new screens of the apps. Everything here is the person's own.
//!
//! Every change goes to [`AppearancePort`] (the Look is checked, kept as the person's own file and the shell told); the wallpaper is set through the
//! context's wallpaper port, so the page behind is the preview too, and the Look keeps it. Accessibility (larger text, reduced motion, High contrast)
//! overrules a Look, and the sign-in screen is always the default Dark look.

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::cards::Tone;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::tokens::{Radius, Space};
use iyakki_ui_sdk::wallpaper;
use iyakki_ui_sdk::widgets;

use iyakki_ui_sdk::settingrows::{self, Group, Row};
use crate::kit::{Ev, Kit, Section, Spec, A_HEAD};
use crate::ports::AppearancePort;
use crate::{AREA, GROUP};

/// The words of each row: (key, label, help). The choices and their options come from the port.
const CHOICES: [(&str, &str, &str); 12] = [
    ("look", "Look", "Default, Compact, Classic and your own files; choosing one also takes its generated background, unless you chose your own."),
    ("font", "Text font", "DejaVu Sans or Liberation Sans for the interface; the size stays as you chose it."),
    ("codefont", "Code font", "DejaVu Sans Mono or Liberation Mono for code and fixed-width text."),
    ("line", "Line height", "Tight, normal or loose; apps with the new screens follow it."),
    ("tracking", "Letter spacing", "Normal, wide or wider."),
    ("iconstyle", "Icon style", "Gradient, flat, outline, glass or 3d."),
    ("iconshape", "Icon shape", "Squircle, circle, rounded or square."),
    ("iconsize", "Icon size", "S, M or L."),
    ("launcher", "Launcher", "Paged, grid or list."),
    ("columns", "Columns", "Automatic, or 3 to 8 across."),
    ("spacing", "Spacing", "Compact, comfortable or roomy."),
    ("dock", "Dock", "Bottom, left, right or off."),
];

const FLAGS: [(&str, &str, &str); 8] = [
    ("tabular", "Tabular figures", "Digits of one width, for columns of numbers."),
    ("labels", "Names under icons", "The app name and its line."),
    ("running", "Dot under running apps", "In the dock."),
    ("bar_clock", "Clock in the top bar", "The bell, what needs you, Settings, your account and power always stay."),
    ("bar_battery", "Battery in the top bar", "Show or hide it."),
    ("bar_network", "Network in the top bar", "Show or hide it."),
    ("bar_volume", "Volume in the top bar", "Show or hide it."),
    ("bar_apps", "Apps button in the top bar", "Show or hide it."),
];

/// F-SDK-2900: the choice rows and switches the chat tools of this page change (the Look's own rows; the Look itself, the fonts and the type have
/// their own tools). Same keys as the rows, so the words and audit lines match the page.
const LOOK_CHOICES: [&str; 7] = ["iconstyle", "iconshape", "iconsize", "launcher", "columns", "spacing", "dock"];
const LOOK_FLAGS: [&str; 7] = ["labels", "running", "bar_clock", "bar_battery", "bar_network", "bar_volume", "bar_apps"];

/// One case for the option values of every choice row (audit fix 14): the first letter is a capital, as in Default, Compact, Classic. Only what the
/// person reads; the port keeps its own words (the chat tools and the saved Look still take `loose`, `circle`).
fn capital(word: &str) -> String {
    let mut c = word.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

fn choice_label(key: &str) -> &'static str {
    CHOICES.iter().find(|c| c.0 == key).map(|c| c.1).unwrap_or("")
}

fn flag_label(key: &str) -> &'static str {
    FLAGS.iter().find(|f| f.0 == key).map(|f| f.1).unwrap_or("")
}

/// "on" / "off" (and true / false, yes / no) in any letter case; anything else is not a switch.
fn parse_onoff(v: &str) -> Option<bool> {
    match v.trim().to_lowercase().as_str() {
        "on" | "true" | "yes" => Some(true),
        "off" | "false" | "no" => Some(false),
        _ => None,
    }
}

/// The index of the word a person or the assistant names: the whole word, or its name before the bracket ("Liberation Mono" for
/// "Liberation Mono (SIL OFL)").
fn word_index(options: &[String], value: &str) -> Option<usize> {
    options.iter().position(|o| o.eq_ignore_ascii_case(value) || o.split(" (").next().is_some_and(|n| n.eq_ignore_ascii_case(value)))
}

fn wallpaper_name(key: &str) -> String {
    wallpaper::ALL.iter().find(|w| w.key() == key).map(|w| w.name().to_string()).unwrap_or_else(|| key.to_string())
}

/// What the preview draws, read from the port at each sync.
#[derive(Clone, Debug, Default, PartialEq)]
struct Preview {
    shape: String,
    style: String,
    dock: String,
    layout: String,
    labels: bool,
    running: bool,
}

pub struct AppearancePanel {
    port: Box<dyn AppearancePort>,
    kit: Kit,
    prev: Preview,
    /// The Wallpaper choice shows its options.
    wp_open: bool,
}

fn audit_action(key: &str) -> &'static str {
    match key {
        "font" | "codefont" => "settings.display.font",
        "line" | "tracking" | "tabular" => "settings.display.type",
        k if k.starts_with("sdk_") => "settings.display.sdk_apps",
        _ => "settings.display.look",
    }
}

impl AppearancePanel {
    pub fn new(port: Box<dyn AppearancePort>) -> AppearancePanel {
        let mut p = AppearancePanel { port, kit: Kit::new(), prev: Preview::default(), wp_open: false };
        p.sync();
        p
    }

    pub fn kit(&self) -> &Kit {
        &self.kit
    }

    fn choice_spec(&self, key: &str) -> Option<Spec> {
        let (_, label, help) = CHOICES.iter().find(|c| c.0 == key)?;
        let (options, at) = self.port.choice(key);
        (!options.is_empty()).then(|| Spec::choices(key, label, help, options.iter().map(|o| capital(o)).collect(), at))
    }

    fn flag_spec(&self, key: &str) -> Spec {
        let (master, mlabel, mhelp) = self.port.sdk_master();
        if key == master {
            return Spec::switch(key, &mlabel, &mhelp, self.port.flag(key));
        }
        if let Some((_, label, help)) = self.port.sdk_apps().into_iter().find(|r| r.0 == key) {
            return Spec::switch(key, &label, &help, self.port.flag(key));
        }
        let (_, label, help) = FLAGS.iter().find(|f| f.0 == key).copied().unwrap_or(("", "", ""));
        Spec::switch(key, label, help, self.port.flag(key))
    }

    fn word(&self, key: &str) -> String {
        let (o, at) = self.port.choice(key);
        o.get(at).cloned().unwrap_or_default()
    }

    fn sync(&mut self) {
        let c = |k: &str| self.choice_spec(k);
        let f = |k: &str| Some(self.flag_spec(k));
        let sect = |t: &str, v: Vec<Option<Spec>>| Section::new(t, v.into_iter().flatten().collect());
        let mut sorted_apps = self.port.sdk_apps();
        sorted_apps.sort_by_key(|r| r.1.to_lowercase());
        let sorted_apps: Vec<String> = sorted_apps.into_iter().map(|r| r.0).collect();
        let sections = vec![
            sect("Look", vec![c("look")]),
            sect("Type", vec![c("font"), c("codefont"), c("line"), c("tracking"), f("tabular")]),
            sect("Icons", vec![c("iconstyle"), c("iconshape"), c("iconsize"), f("labels")]),
            sect("Launcher", vec![c("launcher"), c("columns"), c("spacing")]),
            sect("Dock", vec![c("dock"), f("running")]),
            sect("Top bar", ["bar_clock", "bar_battery", "bar_network", "bar_volume", "bar_apps"].iter().map(|k| f(k)).collect()),
            // the master switch first, then the apps A to Z: with 28 rows a person looks for a name (KI-10603 run, Appearance)
            sect("New screens (experimental)", std::iter::once(f(&self.port.sdk_master().0)).chain(sorted_apps.iter().map(|k| f(k))).collect()),
        ];
        self.prev = Preview { shape: self.word("iconshape"), style: self.word("iconstyle"), dock: self.word("dock"), layout: self.word("launcher"), labels: self.port.flag("labels"), running: self.port.flag("running") };
        let (skin, kept) = self.port.skin_file();
        let pinned = self.port.pinned();
        let mut sections = sections;
        // what were three loose buttons and two lead lines are rows of the Dock and of a Skin group
        if let Some(dock) = sections.iter_mut().find(|x| x.title == "Dock") {
            dock.specs.push(Spec::action("pin", "Pin an app", &format!("Pinned: {} in the dock{}.", pinned.len(), if pinned.is_empty() { String::new() } else { format!(" ({})", pinned.join(", ")) })));
            dock.specs.push(Spec::action("unpin", "Take the last app out", "The last pinned app leaves the dock."));
            dock.specs.push(Spec::action("dockreset", "Usual dock apps", "Put the usual apps back in the dock."));
        }
        let mut skin_rows = vec![Spec::action("skinoff", "Remove the skin file", &format!("Skin file: {skin}")).when(kept)];
        if !kept {
            skin_rows = vec![Spec::action("skinoff", "Skin file", &format!("{skin}")).when(false)];
        }
        sections.push(Section::new("Skin", skin_rows));
        self.kit.set(sections);
        self.kit.set_buttons(Vec::new());
        self.kit.lead = Vec::new();
        self.kit.tail = vec![("Larger text, reduced motion and High contrast overrule a Look, and the sign-in screen is always the default Dark look.".into(), Tone::Neutral)];
    }

    fn change(&mut self, key: &str, v: i64, cx: &mut UiCx) {
        let r = if key.starts_with("sdk_") || FLAGS.iter().any(|f| f.0 == key) {
            let on = v != 0;
            let r = self.port.set_flag(key, on);
            if r.is_ok() {
                self.port.audit(audit_action(key), &format!("{key} {}", if on { "on" } else { "off" }));
            }
            r
        } else {
            let r = self.port.set_choice(key, v.max(0) as usize);
            if r.is_ok() {
                self.port.audit(audit_action(key), &format!("{key} {}", self.word(key)));
                if key == "look" {
                    if let Some(w) = self.port.look_wallpaper().and_then(|k| wallpaper::ALL.iter().copied().find(|w| w.key() == k)) {
                        let _ = cx.wallpaper.set(cx.pane.screen, w);
                    }
                }
            }
            r
        };
        self.kit.result(r);
    }

    fn pick_wallpaper(&mut self, i: usize, cx: &mut UiCx) {
        let Some(id) = wallpaper::ALL.get(i).copied() else { return };
        if let Err(e) = cx.wallpaper.set(cx.pane.screen, id) {
            return self.kit.say(crate::desk_text(e), false);
        }
        match self.port.keep_wallpaper(id.key()) {
            Ok(()) => {
                self.port.audit("settings.display.look", &format!("wallpaper {}", id.key()));
                self.kit.say(format!("Background: {}. {}", id.name(), id.note()), true);
            }
            Err(e) => self.kit.say(e, false),
        }
    }

    /// The chat tools of the page (the names the assistant has today).
    pub fn specs() -> Vec<ToolSpec> {
        let empty = "{\"type\":\"object\",\"properties\":{}}";
        let set = |what: &str| format!("{{\"type\":\"object\",\"properties\":{{\"{what}\":{{\"type\":\"string\"}}}},\"required\":[\"{what}\"]}}");
        vec![
            ToolSpec::new("display_look", "Say which Look is in use and its choices.", empty, false),
            ToolSpec::new("display_look_set", "Change one choice of the person's Look (icon style, shape, size, launcher, columns, spacing, dock) or one top bar item or label switch, by its word or on/off; the person is asked.", r#"{"type":"object","properties":{"choice":{"type":"string"},"value":{"type":"string"}},"required":["choice","value"]}"#, true),
            ToolSpec::new("display_wallpaper", "Say which wallpaper is in use.", empty, false),
            ToolSpec::new("display_wallpaper_set", "Choose the wallpaper; the person is asked.", &set("wallpaper"), true),
            ToolSpec::new("display_fonts", "Say which text and code fonts are in use.", empty, false),
            ToolSpec::new("display_font_set", "Choose the text or code font; the person is asked.", &set("font"), true),
            ToolSpec::new("display_type", "Say the line height, letter spacing and tabular figures.", empty, false),
            ToolSpec::new("display_type_set", "Change the line height, letter spacing or tabular figures; the person is asked.", &set("setting"), true),
            ToolSpec::new("display_board", "Say what the home board shows.", empty, false),
            ToolSpec::new("display_board_set", "Change what the home board shows; the person is asked.", &set("board"), true),
            ToolSpec::new("display_themes", "List the themes this person can choose and which one is in use.", empty, false),
            ToolSpec::new("display_theme_set", "Choose the theme; the person is asked.", &set("theme"), true),
            ToolSpec::new("display_dock", "Say which apps are in the dock.", empty, false),
            ToolSpec::new("display_dock_set", "Dock: app pin adds the next app the person may use, unpin takes the last one out, usual puts the usual apps back; the person is asked.", &set("app"), true),
            ToolSpec::new("display_skin", "Say what the person's skin file is (in use, none, refused with its lines).", empty, false),
            ToolSpec::new("display_skin_set", "Keep a skin text (the CSS-like text of a skin and a theme) as the person's skin file, or take it away with an empty text; always asks.", &set("text"), true),
            ToolSpec::new("display_sdk_apps", "Say which apps use their new screens.", empty, false),
            ToolSpec::new("display_sdk_apps_set", "Switch an app to its new screens or back (or all of them with app all); the person is asked.", r#"{"type":"object","properties":{"app":{"type":"string"},"on":{"type":"boolean"}},"required":["app","on"]}"#, true),
        ]
    }
}

impl SettingsPanel for AppearancePanel {
    fn id(&self) -> &'static str {
        "appearance"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["look", "looks", "wallpaper", "dock", "icons"]
    }
    fn title(&self) -> String {
        "Appearance".into()
    }
    fn area(&self) -> &'static str {
        AREA
    }
    fn group(&self) -> &'static str {
        GROUP
    }
    fn keywords(&self) -> &'static str {
        "appearance look looks theme wallpaper background icons icon style shape size glass 3d flat outline launcher layout grid list columns dock pinned apps favourites top bar clock battery network volume menu personalise customise customize experimental sdk version edit cli calendar radio runs runlog chat settings widgets doctor cameras linuxwin board remote scan devtools checkup system learn voice disks pdf mesh rag inbox tales k8s lab store flows git dash"
    }
    fn gate(&self) -> Gate {
        Gate::EVERYONE
    }
    fn port(&self) -> &'static str {
        "AppearancePort"
    }
    fn summary(&self) -> Option<String> {
        Some(format!("Look {}, dock {}", self.word("look"), self.word("dock")))
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        AppearancePanel::specs()
    }
    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the page's readings and changes as chat tools. Same port calls, same words and audit lines as the rows and buttons. A change
    /// the page cannot make here (a skin text, the home board, the themes) is refused in words and says where it is done.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let onoff = |b: bool| if b { "on" } else { "off" };
        match tool {
            "display_look" => {
                let mut parts = vec![format!("Look: {}", self.word("look"))];
                parts.extend(LOOK_CHOICES.iter().map(|k| format!("{}: {}", choice_label(k), self.word(k))));
                parts.extend(LOOK_FLAGS.iter().map(|k| format!("{}: {}", flag_label(k), onoff(self.port.flag(k)))));
                Ok(parts.join(". ") + ".")
            }
            "display_look_set" => {
                let a = Args::parse(args_json)?;
                let key = a.str("choice").ok_or("Say the choice: icon style, shape or size, launcher, columns, spacing, dock, or a top bar item.")?.trim().to_string();
                let value = a.str("value").ok_or("Say the value to set.")?.trim().to_string();
                if key == "look" {
                    return Err("The Look is chosen on the Appearance page, since it also sets the background.".into());
                }
                if key == "font" || key == "codefont" {
                    return Err("Use display_font_set for the text and code fonts.".into());
                }
                if LOOK_FLAGS.contains(&key.as_str()) {
                    let on = parse_onoff(&value).ok_or_else(|| format!("Say on or off for {}.", flag_label(&key)))?;
                    let said = self.port.set_flag(&key, on)?;
                    self.port.audit(audit_action(&key), &format!("{key} {}", onoff(on)));
                    return Ok(said);
                }
                if LOOK_CHOICES.contains(&key.as_str()) {
                    let (options, _) = self.port.choice(&key);
                    let i = word_index(&options, &value).ok_or_else(|| format!("{} takes one of: {}.", choice_label(&key), options.join(", ")))?;
                    let said = self.port.set_choice(&key, i)?;
                    self.port.audit(audit_action(&key), &format!("{key} {}", options[i]));
                    return Ok(said);
                }
                Err(format!("There is no choice {key} here. Say one of: {}, {}.", LOOK_CHOICES.join(", "), LOOK_FLAGS.join(", ")))
            }
            "display_wallpaper" => Ok(match self.port.look_wallpaper() {
                Some(k) => format!("The Look you chose asks for the background {}.", wallpaper_name(&k)),
                None => "The Look you chose asks for no background of its own.".to_string(),
            }),
            "display_wallpaper_set" => {
                let a = Args::parse(args_json)?;
                let key = a.str("wallpaper").ok_or("Say the wallpaper by its name.")?.trim().to_string();
                let id = wallpaper::ALL.iter().copied().find(|w| w.key().eq_ignore_ascii_case(&key) || w.name().eq_ignore_ascii_case(&key)).ok_or_else(|| format!("There is no wallpaper {key}."))?;
                self.port.keep_wallpaper(id.key())?;
                self.port.audit("settings.display.look", &format!("wallpaper {}", id.key()));
                Ok(format!("Background kept as your own: {}. {}", id.name(), id.note()))
            }
            "display_fonts" => Ok(format!("Text font: {}. Code font: {}.", self.word("font"), self.word("codefont"))),
            "display_font_set" => {
                let a = Args::parse(args_json)?;
                let value = a.str("font").ok_or("Say the font by its name, from display_fonts.")?.trim().to_string();
                for key in ["font", "codefont"] {
                    let (options, _) = self.port.choice(key);
                    if let Some(i) = word_index(&options, &value) {
                        let said = self.port.set_choice(key, i)?;
                        self.port.audit(audit_action(key), &format!("{key} {}", options[i]));
                        return Ok(said);
                    }
                }
                Err(format!("There is no such font. Text fonts: {}. Code fonts: {}.", self.port.choice("font").0.join(", "), self.port.choice("codefont").0.join(", ")))
            }
            "display_type" => Ok(format!("Line height: {}. Letter spacing: {}. Tabular figures: {}.", self.word("line"), self.word("tracking"), onoff(self.port.flag("tabular")))),
            "display_type_set" => {
                let a = Args::parse(args_json)?;
                let setting = a.str("setting").ok_or("Say the setting as key=value, for example line=loose, tracking=wide or tabular=on.")?.trim().to_string();
                let (key, value) = setting.split_once('=').map(|(k, v)| (k.trim(), v.trim())).ok_or("Say the setting as key=value, for example line=loose, tracking=wide or tabular=on.")?;
                match key {
                    "line" | "tracking" => {
                        let (options, _) = self.port.choice(key);
                        let i = word_index(&options, value).ok_or_else(|| format!("{} takes one of: {}.", choice_label(key), options.join(", ")))?;
                        let said = self.port.set_choice(key, i)?;
                        self.port.audit("settings.display.type", &format!("{key} {}", options[i]));
                        Ok(said)
                    }
                    "tabular" => {
                        let on = parse_onoff(value).ok_or("Say tabular=on or tabular=off.")?;
                        let said = self.port.set_flag(key, on)?;
                        self.port.audit("settings.display.type", &format!("tabular {}", onoff(on)));
                        Ok(said)
                    }
                    _ => Err("The setting is line, tracking or tabular.".into()),
                }
            }
            "display_dock" => {
                let pinned = self.port.pinned();
                Ok(if pinned.is_empty() { "Dock apps: none.".to_string() } else { format!("Dock apps: {}.", pinned.join(", ")) })
            }
            "display_dock_set" => {
                let a = Args::parse(args_json)?;
                let app = a.str("app").ok_or("Say pin, unpin or usual.")?.trim().to_lowercase();
                // the button ids the page audits: the same line as the button
                let (said, audited) = match app.as_str() {
                    "pin" => (self.port.pin_next()?, "pin"),
                    "unpin" => (self.port.unpin_last()?, "unpin"),
                    "usual" => (self.port.reset_dock()?, "dockreset"),
                    _ => return Err("Say pin, unpin or usual: a named app is pinned with the Pin an app button on the Appearance page.".into()),
                };
                self.port.audit("settings.display.dock", audited);
                Ok(said)
            }
            "display_skin" => Ok(format!("Skin file: {}.", self.port.skin_file().0)),
            "display_skin_set" => {
                let a = Args::parse(args_json)?;
                let text = a.str("text").ok_or("Say the skin text, or an empty text to take the skin file away.")?;
                if !text.trim().is_empty() {
                    return Err("A skin text is kept in chat, where the core checks it first; this page only takes the skin file away, with an empty text.".into());
                }
                let said = self.port.remove_skin_file()?;
                self.port.audit("settings.display.skin_file", "removed");
                Ok(said)
            }
            "display_sdk_apps" => {
                let (master, label, _) = self.port.sdk_master();
                let mut parts = vec![format!("{label}: {}", onoff(self.port.flag(&master)))];
                for (k, name, _) in self.port.sdk_apps() {
                    parts.push(format!("{}: {} ({name})", k.trim_start_matches("sdk_"), onoff(self.port.flag(&k))));
                }
                Ok(parts.join("; ") + ".")
            }
            "display_sdk_apps_set" => {
                let a = Args::parse(args_json)?;
                let app = a.str("app").ok_or("Say the app by its name from display_sdk_apps, or all.")?.trim().to_lowercase();
                let on = a.bool("on").ok_or("Say on: true or false.")?;
                let key = if app == "all" {
                    self.port.sdk_master().0
                } else {
                    let k = format!("sdk_{}", app.trim_start_matches("sdk_"));
                    if !self.port.sdk_apps().iter().any(|r| r.0 == k) {
                        let names: Vec<String> = self.port.sdk_apps().iter().map(|r| r.0.trim_start_matches("sdk_").to_string()).collect();
                        return Err(format!("There is no app {app} with new screens here. The names are: {}, or all.", names.join(", ")));
                    }
                    k
                };
                let said = self.port.set_flag(&key, on)?;
                self.port.audit(audit_action(&key), &format!("{key} {}", onoff(on)));
                Ok(said)
            }
            "display_board" | "display_board_set" | "display_themes" | "display_theme_set" => {
                Err("The home board and the themes are not on this page; ask in chat for them, the core does those changes.".into())
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        if let UiEvent::Action(a) = ev {
            if *a == A_HEAD + 100 {
                self.wp_open = !self.wp_open;
                return Flow::Stay;
            }
            if let Some(i) = a.checked_sub(A_HEAD).filter(|i| (*i as usize) < wallpaper::ALL.len()) {
                self.wp_open = false;
                self.pick_wallpaper(i as usize, cx);
                return Flow::Stay;
            }
        }
        match self.kit.event(ev) {
            Ev::Back => return Flow::Back,
            Ev::Change(k, v) => self.change(&k, v, cx),
            Ev::Button(b) => {
                let r = match b.as_str() {
                    "pin" => self.port.pin_next(),
                    "unpin" => self.port.unpin_last(),
                    "skinoff" => self.port.remove_skin_file(),
                    _ => self.port.reset_dock(),
                };
                if r.is_ok() {
                    if b == "skinoff" {
                        self.port.audit("settings.display.skin_file", "removed");
                    } else {
                        self.port.audit("settings.display.dock", &b);
                    }
                }
                self.kit.result(r);
            }
            Ev::None => {}
        }
        if matches!(ev, UiEvent::Resized | UiEvent::Action(_) | UiEvent::Key(_)) {
            self.sync();
        }
        Flow::Stay
    }
    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = canvas.size();
        let prev = self.prev.clone();
        let wp_open = self.wp_open;
        self.kit.draw(canvas, cx, Rect::new(0.0, 0.0, w, h), &mut |c, cx, area| {
            let th = cx.colors();
            let m = cx.metrics();
            let gap = m.gap(Space::Md);
            let used = preview(c, cx, Rect::new(area.x, area.y, area.w, 0.0), &prev);
            let at = area.y + used + gap;
            // the Background is one row with the wallpaper now chosen; its options open under it
            let current = cx.wallpaper_here();
            let mut first = Row::pick("Wallpaper", "The picture behind the windows.", current.name(), A_HEAD + 100);
            if let Some(col) = current.swatch() {
                first = first.with_chip(col);
            }
            let mut rows = vec![first];
            if wp_open {
                for (i, id) in wallpaper::ALL.iter().enumerate() {
                    let mut o = Row::option(id.name(), *id == current, A_HEAD + i as u32).named(&format!("Wallpaper {}", id.name()));
                    if let Some(col) = id.swatch() {
                        o = o.with_chip(col);
                    }
                    rows.push(o);
                }
            }
            let picked = settingrows::group(c, th, &m, Rect::new(area.x, at, area.w, 0.0), &Group::new("Background", rows));
            let head = 0.0;
            used + gap + head + picked
        });
    }
}

/// The preview: the launcher's island with six sample icons in the chosen shape and style, and the dock where the Look puts it. Returns its height.
fn preview(c: &mut dyn Canvas, cx: &UiCx, area: Rect, p: &Preview) -> f32 {
    let th = cx.colors();
    let m = cx.metrics();
    let h = m.em(9.0);
    let w = area.w.min(m.em(32.0));
    let r = Rect::new(area.x, area.y, w, h);
    c.rrect(r, m.radius(Radius::Lg), th.card_sel);
    let pad = m.gap(Space::Md);
    let side = matches!(p.dock.as_str(), "left" | "right");
    let dock_t = m.gap(Space::Xl);
    let bottom = p.dock == "bottom";
    let (mut x0, mut x1) = (r.x + pad, r.right() - pad);
    if p.dock == "left" {
        x0 += dock_t;
    }
    if p.dock == "right" {
        x1 -= dock_t;
    }
    let isl = Rect::new(x0, r.y + pad, (x1 - x0).max(1.0), (r.h - 2.0 * pad - if bottom { dock_t } else { 0.0 }).max(1.0));
    c.rrect(isl, m.radius(Radius::Md), th.card);
    let (cols, n) = if p.layout == "list" { (1usize, 3usize) } else { (3, 6) };
    let rows = n.div_ceil(cols);
    let cell_w = isl.w / cols as f32;
    let cell_h = isl.h / rows as f32;
    let ic = (cell_h * if p.labels { 0.55 } else { 0.75 }).min(cell_w * 0.7).max(4.0);
    let rad = match p.shape.as_str() {
        "circle" => ic / 2.0,
        "rounded" => ic * 0.2,
        "square" => ic * 0.04,
        _ => ic * 0.32,
    };
    for i in 0..n {
        let (cx0, cy0) = (isl.x + (i % cols) as f32 * cell_w, isl.y + (i / cols) as f32 * cell_h);
        let sq = Rect::new(cx0 + (cell_w - ic) / 2.0, cy0 + (cell_h - ic) / 2.0 - if p.labels { ic * 0.15 } else { 0.0 }, ic, ic);
        let col = widgets::series_color(th, i);
        match p.style.as_str() {
            "outline" => c.outline(sq, rad, m.line(iyakki_ui_sdk::tokens::Line::Thick), col),
            "flat" => c.rrect(sq, rad, col),
            _ => {
                c.rrect(sq, rad, col);
                c.rrect(Rect::new(sq.x, sq.y, sq.w, sq.h * 0.45), rad, th.card_sel);
                c.rrect(Rect::new(sq.x, sq.y + sq.h * 0.2, sq.w, sq.h * 0.8), rad, col);
            }
        }
        if p.labels {
            let size = m.size(TypeRole::Caption);
            c.text(sq.x, sq.bottom() + 1.0, size, th.muted, "App", TextStyle::Regular);
        }
    }
    if p.dock != "off" {
        let d = match p.dock.as_str() {
            "left" => Rect::new(r.x + pad / 2.0, r.y + r.h * 0.2, dock_t - pad, r.h * 0.6),
            "right" => Rect::new(r.right() - dock_t + pad / 2.0, r.y + r.h * 0.2, dock_t - pad, r.h * 0.6),
            _ => Rect::new(r.x + r.w * 0.25, r.bottom() - dock_t + pad / 4.0, r.w * 0.5, dock_t - pad / 2.0),
        };
        c.rrect(d, m.radius(Radius::Sm), th.panel);
        c.outline(d, m.radius(Radius::Sm), 1.0, th.border);
        let s = if side { d.w * 0.6 } else { d.h * 0.6 };
        for i in 0..4 {
            let (px, py) = if side { (d.x + (d.w - s) / 2.0, d.y + s * 0.3 + i as f32 * s * 1.3) } else { (d.x + s * 0.5 + i as f32 * s * 1.4, d.y + (d.h - s) / 2.0) };
            c.rrect(Rect::new(px, py, s, s), s * 0.3, widgets::series_color(th, i));
            if p.running && i == 0 {
                let dot = s * 0.2;
                c.rrect(Rect::new(px + s / 2.0 - dot / 2.0, py + s + 1.0, dot, dot), dot / 2.0, th.accent);
            }
        }
    }
    c.hit(r, Hit::new(0, format!("Preview: {} icons, {} style, launcher {}, dock {}", p.shape, p.style, p.layout, p.dock), Role::Image));
    h
}
