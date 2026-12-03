//! Settings, Appearance: the person's Look with a live preview, the wallpaper as swatches, the fonts and type, the icon style, shape and size, the
//! launcher layout, the dock and its pinned apps, the top bar items and the experimental SDK versions of the apps. Everything here is the person's own.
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
use iyakki_ui_sdk::tokens::{Radius, Space};
use iyakki_ui_sdk::wallpaper;
use iyakki_ui_sdk::widgets;

use crate::kit::{section_head, Btn, Ev, Kit, Section, Spec, A_HEAD};
use crate::ports::AppearancePort;
use crate::{AREA, GROUP};

/// The words of each row: (key, label, help). The choices and their options come from the port.
const CHOICES: [(&str, &str, &str); 12] = [
    ("look", "Look", "Default, Compact, Classic and your own files; choosing one also takes its generated background, unless you chose your own."),
    ("font", "Text font", "DejaVu Sans or Liberation Sans for the interface; the size stays as you chose it."),
    ("codefont", "Code font", "DejaVu Sans Mono or Liberation Mono for code and fixed-width text."),
    ("line", "Line height", "Tight, normal or loose; apps made with the UI SDK follow it."),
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
    ("bar_battery", "Battery in the top bar", "The bell, what needs you, Settings, your account and power always stay."),
    ("bar_network", "Network in the top bar", "The bell, what needs you, Settings, your account and power always stay."),
    ("bar_volume", "Volume in the top bar", "The bell, what needs you, Settings, your account and power always stay."),
    ("bar_apps", "Apps button in the top bar", "The bell, what needs you, Settings, your account and power always stay."),
];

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
        let mut p = AppearancePanel { port, kit: Kit::new(), prev: Preview::default() };
        p.sync();
        p
    }

    pub fn kit(&self) -> &Kit {
        &self.kit
    }

    fn choice_spec(&self, key: &str) -> Option<Spec> {
        let (_, label, help) = CHOICES.iter().find(|c| c.0 == key)?;
        let (options, at) = self.port.choice(key);
        (!options.is_empty()).then(|| Spec::choices(key, label, help, options, at))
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
        let sections = vec![
            sect("Look", vec![c("look")]),
            sect("Type", vec![c("font"), c("codefont"), c("line"), c("tracking"), f("tabular")]),
            sect("Icons", vec![c("iconstyle"), c("iconshape"), c("iconsize"), f("labels")]),
            sect("Launcher", vec![c("launcher"), c("columns"), c("spacing")]),
            sect("Dock", vec![c("dock"), f("running")]),
            sect("Top bar", ["bar_clock", "bar_battery", "bar_network", "bar_volume", "bar_apps"].iter().map(|k| f(k)).collect()),
            sect("Experimental versions on the UI SDK", std::iter::once(f(&self.port.sdk_master().0)).chain(self.port.sdk_apps().iter().map(|r| f(&r.0))).collect()),
        ];
        self.kit.set(sections);
        self.prev = Preview { shape: self.word("iconshape"), style: self.word("iconstyle"), dock: self.word("dock"), layout: self.word("launcher"), labels: self.port.flag("labels"), running: self.port.flag("running") };
        let (skin, kept) = self.port.skin_file();
        let mut buttons = vec![Btn::new("pin", "Pin an app", false), Btn::new("unpin", "Take the last app out", false), Btn::new("dockreset", "Usual dock apps", false)];
        if kept {
            buttons.push(Btn::new("skinoff", "Remove the skin file", false));
        }
        self.kit.set_buttons(buttons);
        let pinned = self.port.pinned();
        self.kit.lead = vec![
            (format!("Pinned apps: {} in the dock{}", pinned.len(), if pinned.is_empty() { String::new() } else { format!(" ({})", pinned.join(", ")) }), Tone::Neutral),
            // F-SDK-3900: a skin text kept in the person's profile (set by the assistant, which asks first) and what the screen does with it
            (format!("Skin file: {skin}"), Tone::Neutral),
        ];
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
            ToolSpec::new("display_look_set", "Change one choice of the person's Look (icon style, shape, size, launcher, dock, top bar); the person is asked.", &set("choice"), true),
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
            ToolSpec::new("display_dock_set", "Pin or unpin an app in the dock; the person is asked.", &set("app"), true),
            ToolSpec::new("display_skin", "Say what the person's skin file is (in use, none, refused with its lines).", empty, false),
            ToolSpec::new("display_skin_set", "Keep a skin text (the CSS-like text of a skin and a theme) as the person's skin file, or take it away with an empty text; always asks.", &set("text"), true),
            ToolSpec::new("display_sdk_apps", "Say which apps use their UI SDK version.", empty, false),
            ToolSpec::new("display_sdk_apps_set", "Switch an app to its UI SDK version or back; the person is asked.", &set("app"), true),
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
        "appearance look looks theme wallpaper background icons icon style shape size glass 3d flat outline launcher layout grid list columns dock pinned apps favourites top bar clock battery network volume menu personalise customise customize experimental sdk version edit cli calendar radio runs runlog chat settings widgets doctor cameras linuxwin remote scan devtools checkup system learn voice disks pdf mesh rag inbox tales k8s lab store flows git dash"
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
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        if let UiEvent::Action(a) = ev {
            if let Some(i) = a.checked_sub(A_HEAD).filter(|i| (*i as usize) < wallpaper::ALL.len()) {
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
        self.kit.draw(canvas, cx, Rect::new(0.0, 0.0, w, h), &mut |c, cx, area| {
            let th = cx.colors();
            let m = cx.metrics();
            let gap = m.gap(Space::Md);
            let used = preview(c, cx, Rect::new(area.x, area.y, area.w, 0.0), &prev);
            let at = area.y + used + gap;
            let head = section_head(c, th, &m, Rect::new(area.x, at, area.w, 0.0), "Background");
            let picked = widgets::wallpaper_picker(c, th, &m, Rect::new(area.x, at + head, area.w, 100000.0), cx.wallpaper_here(), A_HEAD);
            used + gap + head + picked.h + gap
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
