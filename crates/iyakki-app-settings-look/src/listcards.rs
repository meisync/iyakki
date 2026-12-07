//! A list of things as cards (Views, Home layout, Desktop widgets; the Settings look of the owner's 2026-12-06 request): one card per item with its name,
//! small badges, a state line in words and a "More" menu that holds what the old row of buttons did to the chosen item. A tap on a card chooses it (the page
//! keeps its list model for the keys); the items of a menu act on THAT card. The numbers of the actions are `A_HEAD + 8 * card + slot`: the body, the menu,
//! then up to six menu items, the main button and the switch.

use crate::cards::{self, CardSpec};
use crate::draw::{Ink, Tone};
use crate::kit::{A_HEAD, A_MODAL};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::tokens::Space;

/// How many action numbers a card has.
pub const STRIDE: u32 = 10;
const MAX_CARDS: u32 = (A_MODAL - A_HEAD) / STRIDE;

/// One item of the list.
pub struct ItemCard {
    pub name: String,
    pub badges: Vec<String>,
    pub state: String,
    pub tone: Tone,
    /// The menu: the label, the id of the page's button it presses (on this card) and whether it is dangerous.
    pub menu: Vec<(String, &'static str, bool)>,
    /// The lines shown while the details are open.
    pub details: Vec<String>,
    /// The main button (its label) when the card has one, and the switch (on or off) when it has one.
    pub main: Option<String>,
    pub switch: Option<bool>,
}

/// What a number of the list's range means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Body(usize),
    Menu(usize),
    Item(usize, usize),
    Main(usize),
    Switch(usize),
}

/// The meaning of an action number, if it is one of the cards'.
pub fn decode(a: u32) -> Option<Slot> {
    let n = a.checked_sub(A_HEAD)?;
    if n >= MAX_CARDS * STRIDE {
        return None;
    }
    let (i, k) = ((n / STRIDE) as usize, n % STRIDE);
    Some(match k {
        0 => Slot::Body(i),
        1 => Slot::Menu(i),
        8 => Slot::Main(i),
        9 => Slot::Switch(i),
        k => Slot::Item(i, k as usize - 2),
    })
}

/// Draw the cards from `y` down; returns the height used. `sel` is the chosen card, `menu` the one whose menu is open, `shown` the one whose details are open.
#[allow(clippy::too_many_arguments)]
pub fn draw(c: &mut dyn Canvas, cx: &UiCx, x: f32, y: f32, w: f32, items: &[ItemCard], sel: usize, menu: Option<usize>, shown: Option<usize>) -> f32 {
    let m = cx.metrics();
    let ink = Ink { th: cx.colors(), m: &m };
    let mut cy = y;
    for (i, it) in items.iter().enumerate().take(MAX_CARDS as usize) {
        let base = A_HEAD + i as u32 * STRIDE;
        let mut spec = CardSpec::new(&it.name, &it.state, it.tone).body(base, shown == Some(i)).focused(i == sel);
        for b in &it.badges {
            spec = spec.badge(b);
        }
        let items_menu: Vec<(String, u32, bool)> = it.menu.iter().enumerate().take(6).map(|(k, (l, _, d))| (l.clone(), base + 2 + k as u32, *d)).collect();
        spec = spec.menu(if items_menu.is_empty() { 0 } else { base + 1 }, menu == Some(i), items_menu);
        if let Some(l) = &it.main {
            spec = spec.button(l, base + 8, true);
        }
        if let Some(on) = it.switch {
            spec = spec.switch(on, base + 9);
        }
        for d in &it.details {
            spec = spec.detail(d);
        }
        cy = cards::draw(ink, c, x, cy, w, &spec);
    }
    cy - y + m.gap(Space::Sm)
}
