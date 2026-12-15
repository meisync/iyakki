//! F-SDK-811b: the Material `Dialog` of the UI SDK for the apps that are drawn with the pixel toolkit (`Gfx`) and not with the SDK's `Canvas`
//! (the chat's link card, the IDE's notes and git connect). The dialog is drawn through the SDK's pixel canvas, so it is the same card, scrim
//! and buttons as in an SDK app; its buttons register `Event::Row(action)` hits. An answered card is kept (`dismiss`) and drawn without
//! hit areas until its exit is over, then dropped, the pattern of the SDK apps. The skin is the Material flavour that matches the light or
//! dark theme now in force (a Gfx app is not handed the person's `Look`).

use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::raster::RasterCanvas;
use iyakki_ui_sdk::size::Metrics;
use iyakki_ui_sdk::skin::Skin;
use iyakki_ui_sdk::tokens::Tokens;
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::{Event, R};

/// The card on the page (`live`) and the one that was answered and is finishing its exit (`fading`).
#[derive(Default)]
pub struct GfxCards {
    live: Option<Dialog>,
    fading: Option<Dialog>,
    /// The live card has been drawn at least once: only then is there an exit to see.
    drawn: bool,
}

thread_local! {
    static TEST_CLOCK: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

/// Tests: the clock the cards run on (`None`: the wall clock).
#[cfg(any(test, feature = "testing"))]
pub fn set_test_clock(ms: Option<u64>) {
    TEST_CLOCK.with(|c| c.set(ms));
}

/// The clock of the cards: milliseconds, never 0 (0 means "no clock" to a dialog).
pub fn now_ms() -> u64 {
    TEST_CLOCK.with(|c| c.get()).unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_millis() as u64)).max(1)
}

pub(crate) fn look() -> Look {
    let key = if iyakki_uikit::theme::current_is_light() { "material-light" } else { "material-dark" };
    iyakki_uikit::skins::shipped().into_iter().find(|(k, _)| k == key).and_then(|(_, r)| r.ok()).map(|a| a.look).unwrap_or_default()
}

impl GfxCards {
    /// Put a card on the page (a card that was fading is dropped).
    pub fn show(&mut self, d: Dialog) {
        self.live = Some(d);
        self.fading = None;
        self.drawn = false;
    }

    pub fn is_live(&self) -> bool {
        self.live.is_some()
    }

    /// An answered card is still drawn (its exit is not over).
    pub fn is_fading(&self) -> bool {
        self.fading.is_some()
    }

    /// The card, to read or to change (a busy line, a field).
    pub fn live_mut(&mut self) -> Option<&mut Dialog> {
        self.live.as_mut()
    }

    /// A press on one of the card's buttons. `None`: not an event of the card (nothing is consumed); `Some(DialogEvent::None)`: the card's, no answer yet;
    /// an answer moves the card to its exit.
    pub fn event(&mut self, ev: &Event) -> Option<DialogEvent> {
        let d = self.live.as_mut()?;
        let Event::Row(n) = ev else { return None };
        if !d.owns(*n as u32) {
            return None;
        }
        let a = d.action(*n as u32);
        if a != DialogEvent::None {
            self.close();
        }
        Some(a)
    }

    /// The card is answered (or closed by a key of the app): start its exit. A card never drawn has none to see and is dropped.
    pub fn close(&mut self) {
        if let Some(d) = self.live.take() {
            if self.drawn {
                d.dismiss(now_ms());
                self.fading = Some(d);
            }
        }
    }

    /// Draw the live card over `full`, or the fading one without hit areas; a card whose exit is over is dropped. `s` is the toolkit's scale.
    pub fn draw(&mut self, g: &mut Gfx, full: R, s: f32) {
        if self.live.is_none() && self.fading.is_none() {
            return;
        }
        let look = look();
        let m = Metrics::new(full.w / s, full.h / s, 1.0, 1.0, false).with_tokens(Tokens::of(&look)).with_skin(Skin::of(&look));
        let now = now_ms();
        let area = Rect::new(0.0, 0.0, full.w / s, full.h / s);
        let mut c = RasterCanvas::new(g, full, s);
        if let Some(d) = &self.live {
            d.run(now);
            d.draw(&mut c as &mut dyn Canvas, &look.theme, &m, area);
            self.drawn = true;
        } else if let Some(d) = &self.fading {
            d.tick(now);
            d.draw_closing(&mut c as &mut dyn Canvas, &look.theme, &m, area);
        }
        c.finish_frame();
        if self.fading.as_ref().is_some_and(|d| d.is_closed(&m)) {
            self.fading = None;
        }
    }
}
