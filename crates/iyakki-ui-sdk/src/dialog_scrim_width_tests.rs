//! F-SDK-811 / 815 / 817 (KI-1470): a dialog dims the page behind it in every flavour (the scrim took the page colour, so a light page stayed as it
//! was), is never wider than the pane minus its margins nor narrower than 280 dp times the screen scale, and a form takes the wide end. Drawn
//! through the pixel canvas with the colours of the Look, as the shell hands them over; PNGs are written when `IYAKKI_SHOTS` names a folder (or ~/iyakki-work/dialog-shots exists).

use crate::canvas::Canvas;
use crate::geom::Rect;
use crate::look::Look;
use crate::modal::Dialog;
use crate::modalform::ModalForm;
use crate::size::Metrics;
use crate::skin::Skin;
use crate::skins::{self, MATERIAL_FLAVOURS};
use crate::tokens::{Space, Tokens};
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::R;

type Draw<'a> = &'a dyn Fn(&mut dyn Canvas, &Look, &Metrics, Rect);

fn flavour(key: &str) -> Look {
    skins::shipped().into_iter().find(|(k, _)| k == key).unwrap_or_else(|| panic!("{key} is shipped")).1.unwrap_or_else(|p| panic!("{key}: {p:?}")).look
}

fn metrics(look: &Look, w: f32, h: f32, touch: bool, scale: f32) -> Metrics {
    Metrics::new(w, h, 1.0, scale, touch).with_tokens(Tokens::of(look)).with_skin(Skin::of(look))
}

fn page(c: &mut dyn Canvas, look: &Look, area: Rect) {
    c.rect(area, look.theme.bg_top);
    c.rect(Rect::new(area.x, area.y, area.w / 8.0, area.h), look.theme.card_hover);
}

fn form() -> ModalForm {
    ModalForm::new(90, "Matrix account (rooms without encryption only)")
        .text("Name for this account", "Home", "for example Home")
        .text("Homeserver address", "", "https://matrix.example.org, or cluster://iyakki-matrix/matrix:8008 for the server from Store")
        .text("Room id", "", "!abcdef:server.org (Element: room settings, Advanced). The room must not be encrypted")
}

fn ask() -> Dialog {
    Dialog::ask(40, "Delete the share?", "Other computers lose it at once. Your files stay.", "Delete", true)
}

fn draw_form(c: &mut dyn Canvas, l: &Look, m: &Metrics, a: Rect) {
    form().draw(c, &l.theme, m, a)
}

fn draw_ask(c: &mut dyn Canvas, l: &Look, m: &Metrics, a: Rect) {
    ask().draw(c, &l.theme, m, a)
}

/// The page, with the dialog over it when `what` is given, on a pixel surface as the shell paints an app.
fn shot(look: &Look, w: u32, h: u32, touch: bool, scale: f32, what: Option<Draw>) -> Gfx {
    let leaked = iyakki_uikit::usertheme::leak(&iyakki_uikit::usertheme::UserTheme { name: "scrim-test".into(), theme: look.theme }).expect("a theme slot is free");
    iyakki_uikit::theme::set_custom(Some(leaked));
    let mut g = Gfx::new(w, h);
    {
        let area = Rect::new(0.0, 0.0, w as f32, h as f32);
        let m = metrics(look, w as f32, h as f32, touch, scale);
        let mut rc = crate::raster::RasterCanvas::new(&mut g, R::new(0.0, 0.0, w as f32, h as f32), 1.0);
        page(&mut rc, look, area);
        if let Some(f) = what {
            f(&mut rc, look, &m, area);
        }
    }
    iyakki_uikit::theme::set_custom(None);
    g
}

fn px(g: &Gfx, x: u32, y: u32) -> [i32; 3] {
    let i = ((y * g.width() + x) * 4) as usize;
    [i32::from(g.rgba()[i]), i32::from(g.rgba()[i + 1]), i32::from(g.rgba()[i + 2])]
}

fn sum(p: [i32; 3]) -> i32 {
    p[0] + p[1] + p[2]
}

#[test]
fn a_dialog_dims_the_page_behind_it_in_every_flavour_form_and_ask() {
    for key in MATERIAL_FLAVOURS {
        let look = flavour(key);
        for (what, f) in [("form", &draw_form as Draw), ("ask", &draw_ask as Draw)] {
            let (w, h) = (1280u32, 800u32);
            let bare = shot(&look, w, h, false, 1.0, None);
            let with = shot(&look, w, h, false, 1.0, Some(f));
            for (x, y) in [(w - 20, 20), (w / 2 + 40, h - 20), (w - 20, h - 20)] {
                let (a, b) = (sum(px(&bare, x, y)), sum(px(&with, x, y)));
                assert!(b < a - 12, "{key} {what}: the page at ({x},{y}) is {:?} with the dialog and {:?} without", px(&with, x, y), px(&bare, x, y));
            }
        }
    }
}

/// The panel: the widest rounded rectangle the dialog draws.
fn panel_width(look: &Look, m: &Metrics, w: u32, h: u32, f: Draw) -> f32 {
    let mut c = crate::list::ListCanvas::new(w as f32, h as f32);
    f(&mut c, look, m, Rect::new(0.0, 0.0, w as f32, h as f32));
    c.finish().ops.iter().filter_map(|o| if let crate::list::Op::RoundRect(r, _, _) = o { Some(r.w) } else { None }).fold(0.0, f32::max)
}

#[test]
fn the_panel_stays_between_280_dp_and_the_pane_minus_its_margins_and_a_form_takes_the_wide_end() {
    let look = flavour("material-light");
    for (w, h, touch, scale) in [(2560u32, 1600u32, false, 1.0f32), (2560, 1600, true, 1.25), (800, 480, false, 1.0), (360, 740, true, 1.0)] {
        let m = metrics(&look, w as f32, h as f32, touch, scale);
        let margin = m.gap(Space::Md);
        let k = m.font(1.0);
        for (what, f) in [("form", &draw_form as Draw), ("ask", &draw_ask as Draw)] {
            let pw = panel_width(&look, &m, w, h, f);
            let room = w as f32 - 2.0 * margin;
            assert!(pw <= room + 2.0, "{what} {w}x{h}: panel {pw} is wider than the pane minus margins {room}");
            assert!(pw >= (280.0 * k).min(room) - 2.0, "{what} {w}x{h}: panel {pw} is narrower than 280 dp");
            if what == "form" {
                assert!(pw >= (560.0 * k).min(room) - 2.0, "{what} {w}x{h}: a form takes the wide end, panel {pw}");
            }
        }
    }
}

#[test]
fn pictures_of_the_dialogs_in_the_four_flavours_when_asked_for() {
    // the folder named by IYAKKI_SHOTS, else ~/iyakki-work/dialog-shots when it exists (a build host cannot be given the variable)
    let home = std::env::var("HOME").unwrap_or_default(); // home-ok: read only to see whether a pictures folder exists; nothing is written unless the person made that folder or set IYAKKI_SHOTS
    let Some(dir) = std::env::var("IYAKKI_SHOTS").ok().or_else(|| std::path::Path::new(&home).join("iyakki-work/dialog-shots").is_dir().then(|| format!("{home}/iyakki-work/dialog-shots"))) else { return };
    for key in MATERIAL_FLAVOURS {
        let look = flavour(key);
        let name = key.trim_start_matches("material-");
        for (w, h) in [(2560u32, 1600u32), (800, 480)] {
            for (what, f) in [("form", &draw_form as Draw), ("ask", &draw_ask as Draw)] {
                let g = shot(&look, w, h, false, 1.0, Some(f));
                g.save_png(&std::path::Path::new(&dir).join(format!("dialog-{name}-{what}-{w}.png"))).unwrap();
            }
        }
    }
}
