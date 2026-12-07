//! Skins and themes (F-SDK-800 to 802): the two choices a person makes about how the widgets look, kept apart on purpose.
//!
//! * A **theme** is colour: the 20 colours of [`Theme`] (Dark, Light, High contrast, or a custom one read from plain data by
//!   [`parse_theme`], which refuses a palette whose text and ground pairs fall below the SDK's contrast limits and says why).
//! * A **skin** is chrome: everything that is not a colour. The numbers (corner radii, border widths, spacing density, shadow, glass,
//!   glyph size) are the Look's `surface` and reach the widgets as [`crate::tokens::Tokens`]; the rest is this [`Skin`]: the style of a
//!   button (solid, outline, ghost, pill), of a header and of a footer bar, the accent glow, the panel alpha, the weight of icons and the
//!   per-class overrides. Four skins ship: [`Skin::classic`] (what the widgets drew before skins; every golden stays), [`Skin::compact`]
//!   (denser) and [`Skin::futuristic`] (round glass panels, thin luminous edges, an accent glow); a fourth, [`Skin::material`], is the Material family
//!   (round pills, filled text boxes, raised rounded dialogs), chosen with `chrome = material` and given its colours by a flavour file.
//!
//! Any theme goes with any skin ([`compose`]); a change of either is a new `Look` given to `Host::set_look`, and the next frame draws every
//! open widget with it (nothing restarts). A widget reads the skin through `Metrics::skin` (the `UiCx` fills it), never a number of its own.
//!
//! ```text
//! let look = skin::compose(&look, &theme, Chrome::Futuristic);   // theme x skin, chosen independently
//! host.set_look(look);                                            // live: the next frame
//! let t = skin::parse_theme(text)?;                               // a custom theme from data, or the reasons it was refused
//! // an app that wants its own buttons ghost-styled: one place
//! let skin = Skin::of(cx.look()).with_class(Class::Button, ClassStyle { button: Some(ButtonStyle::Ghost), ..Default::default() });
//! ```
//!
//! **A skin is plain data**: [`Skin::to_text`] and [`Skin::from_text`] read and write it as `key = value` lines (a bundle ships one as a
//! file); `base = futuristic` starts from a preset and the lines after it change single things. The numbers of a skin travel in a Look
//! file (`[shape]`, `[spacing]`, `[effects]`, and `chrome = futuristic` in `[effects]`).

use iyakki_uikit::look::{Chrome, Edge, Elevation, Look, Shape, Spacing, Surface};
use iyakki_uikit::theme::{Theme, ThemeId};
use iyakki_uikit::usertheme::contrast;

use crate::effects::{Base, Fill, RadiusSpec, Rules, State, StateStyle, Tone, Variant, MAX_RADIUS_PX, MAX_SHADOW};
use crate::tokens::{Line, Radius};

/// How much lighter the second end of the Material accent pair is than the first (percent): a flavour has one accent, so the pair is that
/// accent and a lighter step of it, never the theme's cyan and magenta.
const MATERIAL_PAIR_SHADE: i8 = 18;

/// How a button is drawn (a skin sets one for the main button and one for the others).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonStyle {
    /// A filled face (what the widgets always drew).
    Solid,
    /// No fill, a border.
    Outline,
    /// Neither fill nor border: the label alone on the surface (the target is still full size).
    Ghost,
    /// A filled face with the ends fully round.
    Pill,
    /// The label alone in the accent colour (the Material text button); the target is still full size.
    Text,
    /// A fully round face on the button colour with the ordinary label (the Material tonal button).
    Tonal,
}

/// How a text box is drawn: the box with a border (what the widgets always drew), or the Material filled box: a fill with a rule under it that
/// thickens and takes the accent colour while the box has the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FieldStyle {
    #[default]
    Outlined,
    Filled,
}

/// How the small controls are shaped (F-SDK-813): the switch, the slider, the check and radio marks and the tab bar. `Classic` is what the widgets
/// always drew; `Material` is the family's shape (an outlined track with a small knob that grows when on and carries a mark, a slider with a
/// tonal track, a handle and a halo, tabs with a rounded accent indicator under the label, a tonal segmented bar).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ControlStyle {
    #[default]
    Classic,
    Material,
}

/// The state layers (F-SDK-814): the strength, in percent, of the veil in the content colour a control draws over its face while the pointer
/// is over it, holds it down, or the keyboard is on it. Zero for all is no layer (what the widgets always drew).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StateLayers {
    pub hover: u8,
    pub press: u8,
    pub focus: u8,
}

impl StateLayers {
    pub const MAX: u8 = 40;

    pub fn any(&self) -> bool {
        self.hover > 0 || self.press > 0 || self.focus > 0
    }
}

/// How the header or the footer bar of a panel is set apart from the body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BarStyle {
    /// Nothing: the same surface (what the dialogs always had).
    Plain,
    /// A thin rule between the bar and the body.
    Rule,
    /// A soft tinted band behind the bar, and a rule.
    Band,
}

/// The kinds of widget a skin can restyle on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Dialog,
    Button,
    Card,
    Tab,
    Row,
    Toast,
    Picker,
    Menu,
    /// A bar of a meter or a level display (no text on it).
    Bar,
}

impl Class {
    pub const ALL: [Class; 9] = [Class::Dialog, Class::Button, Class::Card, Class::Tab, Class::Row, Class::Toast, Class::Picker, Class::Menu, Class::Bar];

    pub fn key(self) -> &'static str {
        match self {
            Class::Dialog => "dialog",
            Class::Button => "button",
            Class::Card => "card",
            Class::Tab => "tab",
            Class::Row => "row",
            Class::Toast => "toast",
            Class::Picker => "picker",
            Class::Menu => "menu",
            Class::Bar => "bar",
        }
    }
}

/// What an app or a skin changes for one class of widget; `None` keeps the skin's own.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClassStyle {
    pub radius: Option<Radius>,
    pub line: Option<Line>,
    pub button: Option<ButtonStyle>,
    /// The glow width as a share of the line (0 for none).
    pub glow: Option<f32>,
}

/// The numbers of the Material-style dialog (F-SDK-811): everything a dialog needs beyond the radius, shadow and glass the surface tokens
/// already give it. Plain data with defaults, so a skin that says nothing keeps them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DialogTokens {
    /// The strength of the scrim over the page (0 to 255).
    pub scrim_alpha: u8,
    /// A `DialogSize::Full` dialog fills the whole pane when the pane is narrower than this (logical pixels).
    pub fullscreen_below: f32,
    /// The size a dialog starts its entry (and ends its exit) at, as a share of its final size.
    pub scale_from: f32,
    /// Draw a rule above and below the body while it scrolls.
    pub scroll_divider: bool,
}

impl Default for DialogTokens {
    fn default() -> DialogTokens {
        DialogTokens { scrim_alpha: 170, fullscreen_below: 480.0, scale_from: 0.9, scroll_divider: true }
    }
}

/// The chrome of the widgets (see the module text). Plain `Copy` data.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Skin {
    pub chrome: Chrome,
    /// The style of the buttons that are not the main one, and of the main one.
    pub button: ButtonStyle,
    pub primary: ButtonStyle,
    pub header: BarStyle,
    pub footer: BarStyle,
    /// The style of the text boxes (see [`FieldStyle`]).
    pub field: FieldStyle,
    /// The shape of the switch, slider, marks and tab bar (see [`ControlStyle`]).
    pub controls: ControlStyle,
    /// The hover, press and focus layers (see [`StateLayers`]).
    pub layers: StateLayers,
    /// The accent glow of raised surfaces, as a multiple of the focus width (0: none).
    pub glow: f32,
    /// The alpha of a panel fill when the surface is glass (255: the token default).
    pub panel_alpha: u8,
    /// The stroke weight of small icons and the close mark (1.0 is the regular weight).
    pub icon_weight: f32,
    /// The numbers of the Material-style dialog.
    pub dialog: DialogTokens,
    /// State-dependent effects (glow, shadow, radius, gradient fill), see [`crate::effects`].
    rules: Rules,
    /// Whether a state change eases over the Look's fast motion time (off with reduced motion and in High contrast).
    pub animate: bool,
    pair: [Tone; 2],
    classes: [ClassStyle; 9],
}

impl Default for Skin {
    fn default() -> Skin {
        Skin::classic()
    }
}

/// The least a panel's alpha may be: below it the text over a bright picture is not safe to read.
pub const MIN_PANEL_ALPHA: u8 = 200;
/// The faintest scrim a skin may ask for (below it the dialog does not stand out from the page: KI-1470) and the widest pane a full-screen dialog may take over.
pub const MIN_SCRIM_ALPHA: u8 = 60;
pub const MAX_FULLSCREEN_BELOW: f32 = 1200.0;
/// The largest glow and icon weight a skin file may ask for.
pub const MAX_GLOW: f32 = 4.0;
pub const ICON_WEIGHT: std::ops::RangeInclusive<f32> = 0.5..=2.0;

impl Skin {
    /// What the widgets drew before skins: solid buttons, plain bars, no glow, opaque panels.
    pub fn classic() -> Skin {
        Skin {
            chrome: Chrome::Classic,
            button: ButtonStyle::Solid,
            primary: ButtonStyle::Solid,
            header: BarStyle::Plain,
            footer: BarStyle::Plain,
            field: FieldStyle::Outlined,
            controls: ControlStyle::Classic,
            layers: StateLayers::default(),
            glow: 0.0,
            panel_alpha: 255,
            icon_weight: 1.0,
            dialog: DialogTokens::default(),
            rules: Rules::default(),
            animate: false,
            pair: [Tone::of(Base::Cyan), Tone::of(Base::Magenta)],
            classes: [ClassStyle::default(); 9],
        }
    }

    /// Denser, for small panes: tight spacing (in the Look's numbers), a rule above the footer.
    pub fn compact() -> Skin {
        Skin { chrome: Chrome::Compact, footer: BarStyle::Rule, ..Skin::classic() }
    }

    /// Round glass panels, thin luminous borders, an accent glow, a tinted header band, outline buttons and a pill main button.
    pub fn futuristic() -> Skin {
        Skin {
            chrome: Chrome::Futuristic,
            button: ButtonStyle::Outline,
            primary: ButtonStyle::Pill,
            header: BarStyle::Band,
            footer: BarStyle::Rule,
            field: FieldStyle::Outlined,
            controls: ControlStyle::Classic,
            layers: StateLayers::default(),
            glow: 1.0,
            panel_alpha: 236,
            icon_weight: 0.75,
            dialog: DialogTokens::default(),
            rules: Rules::default(),
            animate: true,
            pair: [Tone::of(Base::Cyan), Tone::of(Base::Magenta)],
            classes: [ClassStyle::default(); 9],
        }
        .with_futuristic_effects()
    }

    /// The Material family (the design language only, all code in-house): fully round main buttons, text buttons in the accent colour, filled text
    /// boxes with a rule under them, large rounded raised dialogs, soft cards and menus, a state layer on the main button, and eased state changes.
    /// Every colour is the theme's, so a flavour (`skins/material-*.look`: light, dark, green, gold) is data only.
    pub fn material() -> Skin {
        let mut s = Skin {
            chrome: Chrome::Material,
            button: ButtonStyle::Text,
            primary: ButtonStyle::Pill,
            header: BarStyle::Plain,
            footer: BarStyle::Plain,
            field: FieldStyle::Filled,
            controls: ControlStyle::Material,
            layers: StateLayers { hover: 8, press: 12, focus: 12 },
            glow: 0.0,
            panel_alpha: 255,
            icon_weight: 1.0,
            dialog: DialogTokens { scrim_alpha: 130, ..DialogTokens::default() },
            rules: Rules::default(),
            animate: true,
            pair: [Tone::of(Base::Accent), Tone::shaded(Base::Accent, MATERIAL_PAIR_SHADE)],
            classes: [ClassStyle::default(); 9],
        };
        let flat = |t: Tone| Some(Fill { top: t, bottom: t, across: false, radial: false });
        let a = |sh: i8| Tone::shaded(Base::Accent, sh);
        let rule = |shadow: Option<f32>, radius: Option<f32>, fill: Option<Fill>| StateStyle { shadow, radius: radius.map(RadiusSpec::Px), fill, ..StateStyle::default() };
        let rules: [(Class, Variant, State, StateStyle); 8] = [
            (Class::Dialog, Variant::Any, State::Rest, rule(Some(3.0), Some(28.0), None)),
            (Class::Card, Variant::Any, State::Rest, rule(Some(1.0), Some(12.0), None)),
            (Class::Menu, Variant::Any, State::Rest, rule(Some(2.0), Some(8.0), None)),
            (Class::Toast, Variant::Any, State::Rest, rule(Some(3.0), Some(8.0), None)),
            (Class::Picker, Variant::Any, State::Rest, rule(Some(3.0), Some(16.0), None)),
            // the state layer of the main button: a little lighter under the pointer, a little more pressed
            (Class::Button, Variant::Primary, State::Hover, rule(None, None, flat(a(8)))),
            (Class::Button, Variant::Primary, State::Press, rule(None, None, flat(a(12)))),
            (Class::Row, Variant::Any, State::Selected, rule(None, Some(8.0), flat(Tone::of(Base::CardSel)))),
        ];
        for (c, v, st, style) in rules {
            s.rules.merge(c, v, st, style).expect("the preset fits the rules a skin holds");
        }
        s
    }

    /// The effects of the futuristic skin, as rules: shaded panels and cards, a lit primary button that glows on hover and focus, a glowing
    /// selected row and tab, and bars with a shaded fill and a soft glow.
    fn with_futuristic_effects(mut self) -> Skin {
        let lin = |a: Tone, b: Tone| Some(Fill { top: a, bottom: b, across: false, radial: false });
        let t = |b: Base, s: i8| Tone::shaded(b, s);
        let st = |glow: Option<f32>, fill: Option<Fill>| StateStyle { glow, fill, ..StateStyle::default() };
        let rules: [(Class, Variant, State, StateStyle); 10] = [
            (Class::Dialog, Variant::Any, State::Rest, st(None, lin(t(Base::Panel, 4), t(Base::Panel, -4)))),
            (Class::Card, Variant::Any, State::Rest, st(None, lin(t(Base::Card, 4), t(Base::Card, -4)))),
            (Class::Button, Variant::Primary, State::Rest, st(None, lin(t(Base::Accent, 8), t(Base::Accent, -8)))),
            (Class::Button, Variant::Primary, State::Hover, st(Some(1.6), None)),
            (Class::Button, Variant::Primary, State::Press, st(Some(0.4), lin(t(Base::Accent, -10), t(Base::Accent, -20)))),
            (Class::Button, Variant::Any, State::Hover, st(Some(0.6), None)),
            (Class::Button, Variant::Any, State::Focus, st(Some(1.2), None)),
            (Class::Row, Variant::Any, State::Selected, st(Some(0.5), lin(t(Base::CardSel, 6), t(Base::CardSel, -4)))),
            (Class::Tab, Variant::Any, State::Selected, st(Some(0.8), None)),
            (Class::Bar, Variant::Any, State::Rest, st(None, lin(t(Base::Own, 18), t(Base::Own, -12)))),
        ];
        for (c, v, s, style) in rules {
            self.rules.merge(c, v, s, style).expect("the preset fits the rules a skin holds");
        }
        self.with_class(Class::Bar, ClassStyle { glow: Some(0.5), ..Default::default() })
    }

    /// The preset of a chrome word.
    pub fn preset(c: Chrome) -> Skin {
        match c {
            Chrome::Classic => Skin::classic(),
            Chrome::Compact => Skin::compact(),
            Chrome::Futuristic => Skin::futuristic(),
            Chrome::Material => Skin::material(),
        }
    }

    /// The skin a Look chooses.
    pub fn of(look: &Look) -> Skin {
        // a skin file the person keeps (F-SDK-3900) replaces the preset of the Look
        crate::skinfile::active_skin().unwrap_or_else(|| Skin::preset(look.surface.chrome))
    }

    /// The numbers a preset sets in a Look (`shape`, `edge`, `spacing`, `elevation`, `glass`, `blur`, `glyph`); the rest of the Surface is kept.
    pub fn surface(c: Chrome, keep: &Surface) -> Surface {
        let mut s = Surface { chrome: c, parallel_draw: keep.parallel_draw, ..Surface::default() };
        match c {
            Chrome::Classic => {}
            Chrome::Compact => {
                s.spacing = Spacing::Tight;
                s.glyph = 16;
            }
            Chrome::Futuristic => {
                s.shape = Shape::Round;
                s.edge = Edge::Thin;
                s.elevation = Elevation::Low;
                s.glass = true;
                s.blur = 16;
            }
            Chrome::Material => {
                s.shape = Shape::Round;
                s.edge = Edge::Thin;
                s.elevation = Elevation::Low;
            }
        }
        s
    }

    /// The style of a class (the override of the class, or the skin's own).
    pub fn class(&self, c: Class) -> ClassStyle {
        self.classes[c as usize]
    }

    /// Override one class (an app does this in one place; a skin file does it with `dialog.radius = md` and the like).
    pub fn with_class(mut self, c: Class, s: ClassStyle) -> Skin {
        self.classes[c as usize] = s;
        self
    }

    /// The style a button of this class and weight is drawn with.
    pub fn button_style(&self, class: Class, primary: bool) -> ButtonStyle {
        self.class(class).button.unwrap_or(if primary { self.primary } else { self.button })
    }

    /// The state rules of the skin.
    pub fn rules(&self) -> &Rules {
        &self.rules
    }

    /// The skin owns the colour of the accent: an app's own accent never replaces the theme's (the Material family, where a flavour is one
    /// palette). Other skins let an app ship its accent as long as the contrast pairs hold.
    pub fn owns_accent(&self) -> bool {
        self.chrome == Chrome::Material
    }

    /// F-SDK-811: a full-screen dialog on a phone is drawn with the top app bar (close at the left, title, main action at the right) in the
    /// Material family; the other skins keep the header frame. The widgets read this, they do not name the family.
    pub fn dialog_top_bar(&self) -> bool {
        self.chrome == Chrome::Material
    }

    /// The two ends of the accent pair (a meter's low and high end, a dial's two hues).
    pub fn pair(&self) -> (Tone, Tone) {
        (self.pair[0], self.pair[1])
    }

    /// Add what a selector sets in a state. A glow on a class with no variant and no state is the class's own glow (the same key in a skin file).
    pub fn with_rule(mut self, class: Class, variant: Variant, state: State, style: StateStyle) -> Result<Skin, String> {
        self.add_rule(class, variant, state, style)?;
        Ok(self)
    }

    fn add_rule(&mut self, class: Class, variant: Variant, state: State, mut style: StateStyle) -> Result<(), String> {
        if variant == Variant::Any && state == State::Rest {
            if let Some(g) = style.glow.take() {
                let mut o = self.class(class);
                o.glow = Some(g);
                self.classes[class as usize] = o;
            }
            if let Some(RadiusSpec::Token(r)) = style.radius {
                style.radius = None;
                let mut o = self.class(class);
                o.radius = Some(r);
                self.classes[class as usize] = o;
            }
        }
        if style.is_empty() {
            return Ok(());
        }
        self.rules.merge(class, variant, state, style)
    }

    /// The glow of a class: the override, else the skin's.
    pub fn glow_of(&self, class: Class) -> f32 {
        self.class(class).glow.unwrap_or(self.glow)
    }

    /// The skin as `key = value` lines, every key written.
    pub fn to_text(&self) -> String {
        let mut s = String::from("# IYAKKI skin\n");
        s.push_str(&format!("base = {}\n", self.chrome.key()));
        s.push_str(&format!("button = {}\nprimary = {}\nheader = {}\nfooter = {}\n", bs(self.button), bs(self.primary), bar(self.header), bar(self.footer)));
        s.push_str(&format!("field = {}\n", if self.field == FieldStyle::Filled { "filled" } else { "outlined" }));
        if self.controls == ControlStyle::Material {
            s.push_str("controls = material\n");
        }
        if self.layers.any() {
            s.push_str(&format!("state_layer = {}, {}, {}\n", self.layers.hover, self.layers.press, self.layers.focus));
        }
        s.push_str(&format!("glow = {}\npanel_alpha = {}\nicon_weight = {}\n", self.glow, self.panel_alpha, self.icon_weight));
        s.push_str(&format!("transitions = {}\npair = {}, {}\n", if self.animate { "on" } else { "off" }, self.pair[0].text(), self.pair[1].text()));
        // the dialog numbers (F-SDK-811, lane M1): written only when they differ from what a skin that says nothing keeps
        let (d, dd) = (self.dialog, DialogTokens::default());
        if d.scrim_alpha != dd.scrim_alpha {
            s.push_str(&format!("scrim_alpha = {}\n", d.scrim_alpha));
        }
        if d.fullscreen_below != dd.fullscreen_below {
            s.push_str(&format!("fullscreen_below = {}\n", d.fullscreen_below));
        }
        if d.scale_from != dd.scale_from {
            s.push_str(&format!("scale_from = {}\n", d.scale_from));
        }
        if d.scroll_divider != dd.scroll_divider {
            s.push_str(&format!("scroll_divider = {}\n", if d.scroll_divider { "on" } else { "off" }));
        }
        for c in Class::ALL {
            let o = self.class(c);
            if let Some(r) = o.radius {
                s.push_str(&format!("{}.radius = {}\n", c.key(), radius_key(r)));
            }
            if let Some(l) = o.line {
                s.push_str(&format!("{}.line = {}\n", c.key(), line_key(l)));
            }
            if let Some(b) = o.button {
                s.push_str(&format!("{}.button = {}\n", c.key(), bs(b)));
            }
            if let Some(g) = o.glow {
                s.push_str(&format!("{}.glow = {}\n", c.key(), g));
            }
        }
        for r in self.rules.all() {
            let head = format!("{}{}{}", r.class.key(), if r.variant == Variant::Any { String::new() } else { format!(".{}", r.variant.key()) }, if r.state == State::Rest { String::new() } else { format!(":{}", r.state.key()) });
            if let Some(g) = r.style.glow {
                s.push_str(&format!("{head}.glow = {g}\n"));
            }
            if let Some(g) = r.style.shadow {
                s.push_str(&format!("{head}.shadow = {g}\n"));
            }
            match r.style.radius {
                Some(RadiusSpec::Token(t)) => s.push_str(&format!("{head}.radius = {}\n", radius_key(t))),
                Some(RadiusSpec::Px(p)) => s.push_str(&format!("{head}.radius = {p}\n")),
                None => {}
            }
            if let Some(f) = r.style.fill {
                s.push_str(&format!("{head}.fill = {}\n", f.text()));
            }
        }
        s
    }

    /// Read a skin. `base` (first) names the preset to start from; every other line changes one thing. Every problem is returned together,
    /// each with its line, and the skin only when there is none. Never panics.
    pub fn from_text(text: &str) -> Result<Skin, Vec<String>> {
        let mut bad = Vec::new();
        let mut skin = Skin::classic();
        if text.len() > 8192 {
            return Err(vec!["the skin is bigger than 8192 bytes".into()]);
        }
        for (i, raw) in text.lines().enumerate() {
            let (at, line) = (i + 1, raw.trim());
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                bad.push(format!("line {at}: expected `key = value`"));
                continue;
            };
            if let Err(m) = skin.set(k.trim(), v.trim()) {
                bad.push(format!("line {at}: `{}`: {m}", k.trim()));
            }
        }
        if bad.is_empty() { Ok(skin) } else { Err(bad) }
    }

    pub(crate) fn set(&mut self, k: &str, v: &str) -> Result<(), String> {
        let num = |v: &str| v.parse::<f32>().ok().filter(|n| n.is_finite());
        match k {
            "base" => {
                let c = Chrome::from_key(v).ok_or_else(|| format!("`{v}` is not one of: {}", Chrome::keys()))?;
                *self = Skin::preset(c);
            }
            "button" => self.button = style(v)?,
            "primary" => self.primary = style(v)?,
            "header" => self.header = bar_of(v)?,
            "footer" => self.footer = bar_of(v)?,
            "field" => {
                self.field = match v {
                    "outlined" => FieldStyle::Outlined,
                    "filled" => FieldStyle::Filled,
                    _ => return Err("write outlined or filled".into()),
                }
            }
            "controls" => {
                self.controls = match v {
                    "classic" => ControlStyle::Classic,
                    "material" => ControlStyle::Material,
                    _ => return Err("write classic or material".into()),
                }
            }
            "state_layer" => {
                let n: Vec<Option<u8>> = v.split(',').map(|p| p.trim().parse::<u8>().ok().filter(|n| *n <= StateLayers::MAX)).collect();
                match n.as_slice() {
                    [Some(h), Some(p), Some(f)] => self.layers = StateLayers { hover: *h, press: *p, focus: *f },
                    _ => return Err("write three percentages from 0 to 40: state_layer = hover, press, focus".into()),
                }
            }
            "glow" => self.glow = num(v).filter(|n| (0.0..=MAX_GLOW).contains(n)).ok_or("write a number from 0 to 4")?,
            "panel_alpha" => {
                self.panel_alpha = v.parse::<u8>().ok().filter(|a| *a >= MIN_PANEL_ALPHA).ok_or("write a number from 200 to 255 (a clearer panel is not readable)")?
            }
            "icon_weight" => self.icon_weight = num(v).filter(|n| ICON_WEIGHT.contains(n)).ok_or("write a number from 0.5 to 2")?,
            "scrim_alpha" => self.dialog.scrim_alpha = v.parse::<u8>().ok().filter(|a| *a >= MIN_SCRIM_ALPHA).ok_or("write a number from 60 to 255 (a fainter scrim cannot be seen)")?,
            "fullscreen_below" => self.dialog.fullscreen_below = num(v).filter(|n| (0.0..=MAX_FULLSCREEN_BELOW).contains(n)).ok_or("write a width from 0 to 1200")?,
            "scale_from" => self.dialog.scale_from = num(v).filter(|n| (0.5..=1.0).contains(n)).ok_or("write a number from 0.5 to 1")?,
            "scroll_divider" => self.dialog.scroll_divider = match v {
                "on" => true,
                "off" => false,
                _ => return Err("write on or off".into()),
            },
            "transitions" => self.animate = match v {
                "on" => true,
                "off" => false,
                _ => return Err("write on or off".into()),
            },
            "pair" => {
                let (a, b) = v.split_once(',').ok_or("write two colours: pair = cyan, magenta")?;
                let (a, b) = (Tone::parse(a)?, Tone::parse(b)?);
                if a.base == Base::Own || b.base == Base::Own {
                    return Err("`self` is not a colour of the pair".into());
                }
                self.pair = [a, b];
            }
            _ if k.contains(':') || is_rule_key(k) => {
                let (head, field) = k.rsplit_once('.').ok_or("not a key of a skin")?;
                let (sel, state) = match head.split_once(':') {
                    Some((a, b)) => (a, State::from_key(b).ok_or_else(|| format!("`{b}` is not a state: rest, hover, press, focus, selected"))?),
                    None => (head, State::Rest),
                };
                let (cls, variant) = match sel.split_once('.') {
                    Some((a, b)) => (a, Variant::from_key(b).ok_or_else(|| format!("`{b}` is not a variant: primary, danger"))?),
                    None => (sel, Variant::Any),
                };
                let c = Class::ALL.iter().copied().find(|c| c.key() == cls).ok_or_else(|| format!("`{cls}` is not a widget class"))?;
                if variant != Variant::Any && c != Class::Button {
                    return Err("only a button has primary and danger".into());
                }
                let mut st = StateStyle::default();
                match field {
                    "glow" => st.glow = Some(num(v).filter(|n| (0.0..=MAX_GLOW).contains(n)).ok_or("write a number from 0 to 4")?),
                    "shadow" => st.shadow = Some(num(v).filter(|n| (0.0..=MAX_SHADOW).contains(n)).ok_or("write a number from 0 to 4")?),
                    "radius" => {
                        st.radius = Some(match num(v) {
                            Some(p) if (0.0..=MAX_RADIUS_PX).contains(&p) => RadiusSpec::Px(p),
                            Some(_) => return Err(format!("write pixels from 0 to {MAX_RADIUS_PX}, or sm, md, lg")),
                            None => RadiusSpec::Token(radius_of(v)?),
                        })
                    }
                    "fill" => st.fill = Some(Fill::parse(v)?),
                    _ => return Err("a state rule has glow, shadow, radius and fill".into()),
                }
                self.add_rule(c, variant, state, st)?;
            }
            _ => {
                let (cls, field) = k.split_once('.').ok_or("not a key of a skin")?;
                let c = Class::ALL.iter().copied().find(|c| c.key() == cls).ok_or_else(|| format!("`{cls}` is not a widget class"))?;
                let mut o = self.class(c);
                match field {
                    "radius" => match num(v) {
                        Some(p) if (0.0..=MAX_RADIUS_PX).contains(&p) => return self.add_rule(c, Variant::Any, State::Rest, StateStyle { radius: Some(RadiusSpec::Px(p)), ..Default::default() }),
                        Some(_) => return Err(format!("write pixels from 0 to {MAX_RADIUS_PX}, or sm, md, lg")),
                        None => o.radius = Some(radius_of(v)?),
                    },
                    "line" => o.line = Some(line_of(v)?),
                    "button" => o.button = Some(style(v)?),
                    "glow" => o.glow = Some(num(v).filter(|n| (0.0..=MAX_GLOW).contains(n)).ok_or("write a number from 0 to 4")?),
                    _ => return Err("a class has radius, line, button, glow, shadow and fill".into()),
                }
                self.classes[c as usize] = o;
            }
        }
        Ok(())
    }
}

/// `button.primary.glow`, `card.fill`, `button.radius = 8`: a key that is a rule and not one of the four class fields.
fn is_rule_key(k: &str) -> bool {
    let mut parts = k.split('.');
    let (Some(_), Some(second)) = (parts.next(), parts.next()) else { return false };
    let third = parts.next();
    third.is_some() || matches!(second, "shadow" | "fill") || Variant::from_key(second).is_some()
}

fn bs(b: ButtonStyle) -> &'static str {
    match b {
        ButtonStyle::Solid => "solid",
        ButtonStyle::Outline => "outline",
        ButtonStyle::Ghost => "ghost",
        ButtonStyle::Pill => "pill",
        ButtonStyle::Text => "text",
        ButtonStyle::Tonal => "tonal",
    }
}

fn style(v: &str) -> Result<ButtonStyle, String> {
    Ok(match v {
        "solid" => ButtonStyle::Solid,
        "outline" => ButtonStyle::Outline,
        "ghost" => ButtonStyle::Ghost,
        "pill" => ButtonStyle::Pill,
        "text" => ButtonStyle::Text,
        "tonal" => ButtonStyle::Tonal,
        _ => return Err(format!("`{v}` is not one of: solid, outline, ghost, pill, text, tonal")),
    })
}

fn bar(b: BarStyle) -> &'static str {
    match b {
        BarStyle::Plain => "plain",
        BarStyle::Rule => "rule",
        BarStyle::Band => "band",
    }
}

fn bar_of(v: &str) -> Result<BarStyle, String> {
    Ok(match v {
        "plain" => BarStyle::Plain,
        "rule" => BarStyle::Rule,
        "band" => BarStyle::Band,
        _ => return Err(format!("`{v}` is not one of: plain, rule, band")),
    })
}

fn radius_key(r: Radius) -> &'static str {
    match r {
        Radius::Sm => "sm",
        Radius::Md => "md",
        Radius::Lg => "lg",
    }
}

fn radius_of(v: &str) -> Result<Radius, String> {
    Ok(match v {
        "sm" => Radius::Sm,
        "md" => Radius::Md,
        "lg" => Radius::Lg,
        _ => return Err(format!("`{v}` is not one of: sm, md, lg")),
    })
}

fn line_key(l: Line) -> &'static str {
    match l {
        Line::Hair => "hair",
        Line::Normal => "normal",
        Line::Thick => "thick",
    }
}

fn line_of(v: &str) -> Result<Line, String> {
    Ok(match v {
        "hair" => Line::Hair,
        "normal" => Line::Normal,
        "thick" => Line::Thick,
        _ => return Err(format!("`{v}` is not one of: hair, normal, thick")),
    })
}

// ------------------------------------------------------------------------------------------------------------ themes

/// The built-in themes, `(key, name, theme)`.
pub fn builtin_themes() -> Vec<(&'static str, &'static str, Theme)> {
    iyakki_uikit::theme::ALL.iter().map(|id| (id.key(), id.name(), *id.theme())).collect()
}

/// A custom theme as plain data: a dusky violet palette, as the sample of the docs and the bench. Only the colours that differ from Dark are written
/// (`base = dark` supplies the rest); a theme file may write all 20.
pub const SAMPLE_THEME: &str = "name = Dusk\nbase = dark\nbg_top = #17112b\nbg_bottom = #100b22\ncard = #231a42\ncard_hover = #2d2254\ncard_sel = #382b68\n\
border = #54469a\naccent = #b79cff\npanel = #1e1738\nfield = #1a1433\nwell = #150f2b\nbutton = #281e4b\nbutton_hot = #382b68\n";

/// Read a custom theme. The text is a theme file of the Look format (`name`, `base`, `ring` and colour keys `#rrggbb`); it is refused, with every
/// reason, when it is not valid or when a text or ground pair falls below the SDK's limits (text and muted 4.5:1, dim, accent and the state colours
/// 3:1 on every ground, the border 1.3:1 against the card, the accent against the card and the page 3:1, and a label that reads 4.5:1 on it).
pub fn parse_theme(text: &str) -> Result<Theme, Vec<String>> {
    iyakki_uikit::skins::validate(text).map(|a| a.look.theme).map_err(|p| p.iter().map(|x| x.to_string()).collect())
}

/// The same check for a theme made in code.
pub fn check_theme(t: &Theme) -> Result<(), String> {
    iyakki_uikit::usertheme::check(t)
}

/// The Look with this theme and this skin and nothing else changed: the person's launcher, dock, wallpaper and the rest stay. Theme and skin are
/// independent: any theme goes with any skin. The High contrast theme keeps its thick rings with every skin.
pub fn compose(look: &Look, theme: &Theme, chrome: Chrome) -> Look {
    let mut l = look.clone();
    l.theme = *theme;
    l.surface = Skin::surface(chrome, &look.surface);
    l
}

/// The theme of a Look is the High contrast one.
pub fn is_high_contrast(look: &Look) -> bool {
    look.theme.id == ThemeId::HighContrast
}

/// The colour of a panel as it shows once its alpha is over what lies behind it (a glass panel over the page ground): the text contrast helper
/// reads the colour that is really there.
pub fn composite(top: [u8; 4], under: [u8; 4]) -> [u8; 4] {
    let a = u32::from(top[3]);
    let mix = |t: u8, u: u8| ((u32::from(t) * a + u32::from(u) * (255 - a)) / 255) as u8;
    [mix(top[0], under[0]), mix(top[1], under[1]), mix(top[2], under[2]), 255]
}

/// Contrast of the ink of a theme on the panel of a skin (the panel alpha over the page ground): the number the tests hold at 4.5.
pub fn text_on_panel(t: &Theme, skin: &Skin, glass: bool) -> f64 {
    let panel = if glass { composite([t.panel[0], t.panel[1], t.panel[2], skin.panel_alpha], t.bg_top) } else { t.panel };
    contrast(t.text, panel)
}
