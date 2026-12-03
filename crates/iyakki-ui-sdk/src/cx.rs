//! The context an app gets on every call: the Look, the screen, the pane, the view, the size class, and the dock and wallpaper ports.
//! Nothing here reaches the machine: an app that needs more gets it through a port of its own that the host hands it.

use iyakki_uikit::look::Look;
use iyakki_uikit::skins::{self, Accent, SkinInfo};
use iyakki_uikit::theme::Theme;
use iyakki_uikit::wallpaper;

use crate::desktop::{Arrangement, DockPort, Pane, Screen, ViewInfo, WallpaperPort};
use crate::size::{Metrics, SizeClass};
use crate::tokens::Tokens;
use crate::typeface::TypeStyle;

/// Where the pointer is, when it is over the pane (a mouse, a pen, a trackpad): the host keeps it from the
/// `Pointer` moves it is sent (F-SDK-341). `at` is in the pane's units; `action` is the hit region of the last frame that is under it (the topmost,
/// so a button over a card is the button), which is what an app inside a [`crate::scrollarea::ScrollArea`] asks, since its own rectangles are in
/// content units. A touch screen never has a hover.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hover {
    pub at: Option<(f32, f32)>,
    pub action: Option<u32>,
    /// The hit region the mouse holds down (its press began on it), and where and when (the host clock) it began: for the press layer.
    pub pressed: Option<u32>,
    pub pressed_at: Option<(f32, f32)>,
    pub pressed_ms: u64,
    /// The host clock when the pointer came over the control it is over now (kept while it stays over the same control).
    pub since_ms: u64,
    /// The control the pointer left last and when (the host clock): the hover veil of that control fades out (F-SDK-814).
    pub left: Option<u32>,
    pub left_ms: u64,
    /// The control the keyboard walk is on (set by the host for each frame).
    pub focus: Option<u32>,
}

pub struct UiCx<'a> {
    pub look: &'a Look,
    pub arrangement: &'a Arrangement,
    pub pane: &'a Pane,
    pub view: &'a ViewInfo,
    pub touch: bool,
    pub text_scale: f32,
    /// The host's clock at the last heartbeat, in milliseconds (0 before the first): for pacing, never for the date.
    pub now_ms: u64,
    pub type_style: TypeStyle,
    /// The pointer over the pane (see [`Hover`]); empty until the host is sent a move, which only an app that says `wants_hover` is.
    pub hover: Hover,
    /// The width (pane units) of the bottom-right corner the host keeps for a button of its own (the on-screen keyboard's, which shows while a text
    /// line has the keys): keep controls out of it. 0 when the host keeps none.
    pub corner_reserve: f32,
    pub dock: &'a mut dyn DockPort,
    pub wallpaper: &'a mut dyn WallpaperPort,
}

impl UiCx<'_> {
    /// Whether the pointer is over `r` (the pane's units, as drawn; not for a rectangle inside a scroll area, use [`UiCx::hovering`]).
    pub fn hovered(&self, r: crate::geom::Rect) -> bool {
        self.hover.at.is_some_and(|(x, y)| r.contains(x, y))
    }

    /// Whether the hit region with this action (of the last frame) is the one under the pointer: the answer for a row, a button or a link,
    /// also when it is scrolled.
    pub fn hovering(&self, action: u32) -> bool {
        self.hover.action == Some(action)
    }

    /// The colours: always draw with these, never with a colour of your own (a lint test scans SDK apps for literals).
    pub fn colors(&self) -> &Theme {
        &self.look.theme
    }

    pub fn look(&self) -> &Look {
        self.look
    }

    /// The person's type choices: family, line height, letter spacing, tabular figures. Ask for a role (`FontRole`), never a file.
    pub fn fonts(&self) -> TypeStyle {
        self.type_style
    }

    /// The skin in use: its key and name, whether it is dark, glass, reduced motion, and its shape, edge and spacing words. The person
    /// can switch it at any time; the next `view` call sees the new one (nothing restarts).
    pub fn skin(&self) -> SkinInfo {
        SkinInfo::of(self.look)
    }

    /// The accent an app wants to ship, after the contrast check (WCAG AA: the label on it 4.5:1, it against the card and the page 3:1).
    /// An accent that fails is moved towards the skin's own, or replaced by it; `adjusted` says so.
    pub fn accent(&self, wanted: [u8; 4]) -> Accent {
        // a skin that owns the accent (the Material family: a flavour is one palette) is never overruled by an app's own hue
        if crate::skin::Skin::of(self.look).owns_accent() {
            let own = self.look.theme.accent;
            return Accent { colour: own, wanted, adjusted: wanted[..3] != own[..3] };
        }
        skins::fit_accent(&self.look.theme, wanted)
    }

    /// The skin's colours with the app's accent fitted (a copy): draw with it and the widgets use the app's accent wherever it reads.
    pub fn colors_with_accent(&self, wanted: [u8; 4]) -> Theme {
        Theme { accent: self.accent(wanted).colour, ..self.look.theme }
    }

    /// The screen this pane is on (the primary one when its own was unplugged).
    pub fn screen(&self) -> &Screen {
        self.arrangement.resolve(self.pane.screen)
    }

    pub fn pane(&self) -> &Pane {
        self.pane
    }

    pub fn view(&self) -> &ViewInfo {
        self.view
    }

    pub fn size_class(&self) -> SizeClass {
        SizeClass::for_width(self.pane.w)
    }

    pub fn metrics(&self) -> Metrics {
        Metrics::new(self.pane.w, self.pane.h, self.screen().scale, self.text_scale, self.touch).with_tokens(Tokens::of(self.look)).with_type(self.type_style).with_skin(crate::skin::Skin::of(self.look)).with_pointer(crate::size::PointerState {
            hover: self.hover.action,
            pressed: self.hover.pressed,
            press_at: self.hover.pressed_at,
            press_ms: self.hover.pressed_ms,
            now_ms: self.now_ms,
            hover_ms: self.hover.action.map(|_| self.hover.since_ms),
            left: self.hover.left,
            left_ms: self.hover.left_ms,
            focus: self.hover.focus,
        })
    }

    /// The skin's numbers beyond colour (radii, borders, gaps, shadow, glass, glyph size, motion): read these, never write a number.
    pub fn tokens(&self) -> Tokens {
        Tokens::of(self.look)
    }

    /// The wallpaper of this pane's screen.
    pub fn wallpaper_here(&self) -> wallpaper::Id {
        self.arrangement.wallpaper_for(self.look, self.pane.screen)
    }

    /// The colour for text drawn straight on this screen's wallpaper.
    pub fn text_on_wallpaper(&self) -> [u8; 4] {
        crate::desktop::text_over_wallpaper(self.look, self.wallpaper_here())
    }
}
