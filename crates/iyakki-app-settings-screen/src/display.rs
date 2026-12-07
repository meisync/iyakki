//! Settings, Display: the text and button size, the theme and the wallpaper (the person's own, live: the page behind is the preview), and the
//! backlight (administrators). The old page's two cards (`settings_cards.rs`) are the first two rows here; its device rows are the backlight row
//! and the line about the screens, taken from [`DisplayPort`].

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cards::Tone;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::desktop::DeskError;
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::wallpaper;

use crate::kit::{Btn, Ev, Kit, Section, Spec};
use crate::ports::DisplayPort;
use crate::{AREA, GROUP};

const NOTE: &str = "The desktop uses the screen's best mode. Resolution, arrangement and mirroring of several displays are in Settings, Displays.";

pub struct DisplayPanel {
    port: Box<dyn DisplayPort>,
    kit: Kit,
    /// The wallpaper of this pane's screen, read from the context at the last event or frame.
    wall: Option<wallpaper::Id>,
}

pub(crate) fn desk_text(e: DeskError) -> String {
    match e {
        DeskError::NotAllowed => "This account may not change that.".into(),
        DeskError::UnknownApp => "That app is not known.".into(),
        DeskError::Refused(s) => s,
        DeskError::Unavailable => "This screen cannot do that here.".into(),
    }
}

impl DisplayPanel {
    pub fn new(port: Box<dyn DisplayPort>) -> DisplayPanel {
        let mut p = DisplayPanel { port, kit: Kit::new(), wall: None };
        p.sync();
        p
    }

    pub fn kit(&self) -> &Kit {
        &self.kit
    }

    fn sync(&mut self) {
        let levels = self.port.ui_levels();
        let themes = self.port.themes();
        let mut rows = vec![
            Spec::choices("size", "Text and button size", "Bigger or smaller text and buttons, kept for you.", levels, self.port.ui_level()),
            Spec::choices("theme", "Theme", "Dark, Light, High contrast or a theme file of yours; it applies at once, so this page is the preview.", themes.iter().map(|t| t.0.clone()).collect(), themes.iter().position(|t| t.1).unwrap_or(0)),
        ];
        let names: Vec<&str> = wallpaper::ALL.iter().map(|w| w.name()).collect();
        let at = self.wall.and_then(|w| wallpaper::ALL.iter().position(|x| *x == w)).unwrap_or(0);
        rows.push(Spec::choice("wallpaper", "Wallpaper", "The picture behind the desktop, for you.", &names, at));
        let mut sections = vec![Section::new("", rows)];
        if let Some(b) = self.port.brightness() {
            sections.push(Section::new("Screen", vec![Spec::slider("brightness", "Brightness", "The backlight (administrators); never below 1%.", 0, 100, 5, "%", b)]));
        }
        self.kit.set(sections);
        self.kit.set_buttons(vec![Btn::new("again", "Look again", false)]);
        self.kit.lead = vec![(self.port.screens_line(), Tone::Neutral)];
        self.kit.tail = vec![(NOTE.into(), Tone::Neutral)];
    }

    fn change(&mut self, key: &str, v: i64, cx: &mut UiCx) {
        let v = v.max(0) as usize;
        match key {
            "size" => {
                let r = self.port.set_ui_level(v);
                if r.is_ok() {
                    let name = self.port.ui_levels().get(v).cloned().unwrap_or_default();
                    self.port.audit("settings.display.text_size", name.split(' ').next().unwrap_or(""));
                }
                self.kit.result(r);
            }
            "theme" => {
                let r = self.port.set_theme(v);
                if r.is_ok() {
                    let name = self.port.themes().get(v).map(|t| t.0.clone()).unwrap_or_default();
                    self.port.audit("settings.display.theme", &name);
                }
                self.kit.result(r);
            }
            "wallpaper" => {
                if let Some(id) = wallpaper::ALL.get(v).copied() {
                    match cx.wallpaper.set(cx.pane.screen, id) {
                        Ok(()) => {
                            self.wall = Some(id);
                            self.port.audit("settings.display.wallpaper", id.key());
                            self.kit.say(format!("Wallpaper: {}.", id.name()), true);
                        }
                        Err(e) => self.kit.say(desk_text(e), false),
                    }
                }
            }
            "brightness" => {
                if !self.port.is_admin() {
                    self.kit.say("Only an administrator changes the brightness.", false);
                } else {
                    let r = self.port.set_brightness(v as i64);
                    if r.is_ok() {
                        self.port.audit("settings.display", &format!("brightness {v}%"));
                    }
                    self.kit.result(r);
                }
            }
            _ => {}
        }
    }

    /// The chat tools: read the themes, set one (it asks).
    pub fn specs() -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("display_themes", "List the themes this person can choose and which one is in use.", "{\"type\":\"object\",\"properties\":{}}", false),
            ToolSpec::new("display_theme_set", "Choose the theme for the person who is signed in.", "{\"type\":\"object\",\"properties\":{\"theme\":{\"type\":\"string\"}},\"required\":[\"theme\"]}", true),
        ]
    }
}

impl SettingsPanel for DisplayPanel {
    fn id(&self) -> &'static str {
        "display"
    }
    fn title(&self) -> String {
        "Display".into()
    }
    fn area(&self) -> &'static str {
        AREA
    }
    fn group(&self) -> &'static str {
        GROUP
    }
    fn keywords(&self) -> &'static str {
        "screen monitor brightness resolution backlight output hdmi text size font bigger smaller larger readable"
    }
    fn gate(&self) -> Gate {
        Gate::HARDWARE
    }
    fn port(&self) -> &'static str {
        "DisplayPort"
    }
    fn summary(&self) -> Option<String> {
        let t = self.port.themes().into_iter().find(|t| t.1).map(|t| t.0)?;
        Some(format!("Theme {t}, text {}", self.port.ui_levels().get(self.port.ui_level()).cloned().unwrap_or_default()))
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        DisplayPanel::specs()
    }
    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the two tools of the page. The theme is chosen by its name and saved and audited as the row does; the one in use changes nothing.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let themes = self.port.themes();
        let names = themes.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", ");
        match tool {
            "display_themes" => Ok(format!("Themes: {}.", themes.iter().map(|(n, on)| if *on { format!("{n} (in use)") } else { n.clone() }).collect::<Vec<_>>().join(", "))),
            "display_theme_set" => {
                let asked = iyakki_ui_sdk::toolargs::Args::parse(args_json)?.str("theme").map(|s| s.trim().to_lowercase()).ok_or_else(|| format!("Say the theme: {names}."))?;
                let Some(i) = themes.iter().position(|(n, _)| n.to_lowercase() == asked) else { return Err(format!("There is no theme called {asked}. The themes are {names}.")) };
                if themes[i].1 {
                    return Ok(format!("{} is already the theme.", themes[i].0));
                }
                let r = self.port.set_theme(i);
                if r.is_ok() {
                    self.port.audit("settings.display.theme", &themes[i].0);
                }
                r
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.wall = Some(cx.wallpaper_here());
        match self.kit.event(ev) {
            Ev::Back => return Flow::Back,
            Ev::Change(k, v) => self.change(&k, v, cx),
            Ev::Button(b) if b == "again" => {
                let m = self.port.look_again();
                self.kit.say(m, true);
            }
            _ => {}
        }
        if matches!(ev, UiEvent::Resized | UiEvent::Action(_) | UiEvent::Key(_)) {
            self.sync();
        }
        Flow::Stay
    }
    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let here = cx.wallpaper_here();
        if self.wall != Some(here) {
            self.wall = Some(here);
            self.sync();
        }
        let (w, h) = canvas.size();
        self.kit.draw(canvas, cx, Rect::new(0.0, 0.0, w, h), &mut |_, _, _| 0.0);
    }
}
