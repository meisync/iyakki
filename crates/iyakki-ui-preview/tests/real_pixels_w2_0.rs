//! Test 70, wave 2 slice 0 (2026-12-16), F-SDK-800, F-SDK-808 and F-SDK-3903: the skins and the weight of an icon checked on REAL PIXELS. The Radio app is drawn by the
//! product's own pixel canvas (`RasterCanvas` into `Gfx`, the program that draws the screen) with each skin, the pixels are counted and compared, and one picture is written
//! as a real PNG file whose size the system's own `file` tool reads back. Not covered: a person's eye on the result (Manual), a real screen, glass over a real wallpaper.
//! To remove: delete this file.

use iyakki_app_radio::RadioApp;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::{Chrome, Look};
use iyakki_ui_sdk::radio::{MemRadio, RadioState};
use iyakki_ui_sdk::raster::RasterCanvas;
use iyakki_ui_sdk::skin;
use iyakki_uikit::gfx::{rgb, Gfx};
use iyakki_uikit::ui::R;

const W: u32 = 1280;
const H: u32 = 800;

/// The Radio player drawn into real pixels with this look.
fn radio_pixels(look: &Look) -> Gfx {
    let mem = MemRadio::demo();
    mem.set_state(RadioState::Playing { station: "Jazz FM".into(), title: "Evening raga".into(), kbps: 128 });
    mem.set_active(true);
    let mut host = Host::new(RadioApp::new(Box::new(mem)), look.clone(), Arrangement::single(W, H), Box::new(MemDock::knowing(&["radio"])), Box::new(MemWallpaper::default()));
    host.event(&UiEvent::Tick);
    let mut g = Gfx::new(W, H);
    iyakki_uikit::theme::with_raw(|| g.clear(rgb(look.theme.bg_top[0], look.theme.bg_top[1], look.theme.bg_top[2])));
    host.draw(&mut RasterCanvas::new(&mut g, R::new(0.0, 0.0, W as f32, H as f32), 1.0));
    g
}

fn differing(a: &Gfx, b: &Gfx) -> usize {
    a.rgba().chunks(4).zip(b.rgba().chunks(4)).filter(|(x, y)| x != y).count()
}

#[test]
fn the_skins_change_real_pixels_the_classic_one_is_what_was_always_drawn_and_the_bars_are_the_themes_accent() {
    let base = Look::default();
    let th = base.theme;
    let classic = radio_pixels(&skin::compose(&base, &th, Chrome::Classic));
    let before = radio_pixels(&base);
    assert_eq!(differing(&classic, &before), 0, "F-SDK-800: the classic skin is pixel-identical to the look without a skin");
    assert_eq!(differing(&classic, &radio_pixels(&skin::compose(&base, &th, Chrome::Classic))), 0, "drawn twice, the same pixels");
    // F-SDK-808: the classic bars are flat fills in exactly the theme's cyan
    let cyan = [th.cyan[0], th.cyan[1], th.cyan[2]];
    let flat = classic.rgba().chunks(4).filter(|p| p[..3] == cyan).count();
    assert!(flat > 50, "the bars of the level display and the volume are the theme's cyan: {flat} pixels");
    // F-SDK-800: the futuristic and the compact skins draw other pixels (glow, edges, shading; tighter spacing)
    let fut = radio_pixels(&skin::compose(&base, &th, Chrome::Futuristic));
    let compact = radio_pixels(&skin::compose(&base, &th, Chrome::Compact));
    let total = (W * H) as usize;
    assert!(differing(&fut, &classic) > total / 100, "the futuristic skin changed {} of {total} pixels", differing(&fut, &classic));
    assert!(differing(&compact, &classic) > total / 200, "the compact skin changed {} of {total} pixels", differing(&compact, &classic));
    // F-SDK-808: under the futuristic skin the bars are shaded and glow, so far fewer pixels are the flat cyan and more are shades near it
    let near = |g: &Gfx| g.rgba().chunks(4).filter(|p| (i32::from(p[0]) - i32::from(cyan[0])).abs() < 40 && (i32::from(p[1]) - i32::from(cyan[1])).abs() < 40 && (i32::from(p[2]) - i32::from(cyan[2])).abs() < 40).count();
    assert!(near(&fut) > 0 && fut.rgba().chunks(4).filter(|p| p[..3] == cyan).count() < flat, "the flat cyan bars are shaded under the futuristic skin");
    // a real picture file: written by the product's own PNG writer and read back by the system's `file`
    let root = iyakki_testkit::TestRoot::new("w20px");
    let png = root.join("radio-futuristic.png");
    fut.save_png(&png).unwrap();
    let out = std::process::Command::new("file").arg(&png).output().expect("`file` runs");
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(said.contains("PNG image data") && said.contains(&format!("{W} x {H}")), "{said}");
}

/// Lit pixels of one icon drawn by the pixel canvas with a stroke weight.
fn lit(weight: f32) -> usize {
    let mut g = Gfx::new(96, 96);
    iyakki_uikit::theme::with_raw(|| g.clear(rgb(0, 0, 0)));
    {
        let mut c = RasterCanvas::new(&mut g, R::new(0.0, 0.0, 96.0, 96.0), 1.0);
        c.icon_weighted("search", Rect { x: 8.0, y: 8.0, w: 80.0, h: 80.0 }, [255, 255, 255, 255], weight);
    }
    g.rgba().chunks(4).map(|p| usize::from(p[0])).sum::<usize>() / 255
}

#[test]
fn the_weight_of_a_skin_makes_the_strokes_of_a_named_icon_thinner_or_thicker_in_real_pixels() {
    let (thin, usual, heavy) = (lit(0.5), lit(1.0), lit(2.0));
    assert!(thin > 20, "the icon is drawn at all: {thin}");
    assert!(thin < usual && usual < heavy, "lit pixel mass {thin} < {usual} < {heavy}");
    assert_eq!(lit(f32::NAN), usual, "a weight that is not a number is the usual stroke");
    assert!(lit(0.01) >= thin * 8 / 10, "a weight is kept inside its limits, never a hair");
}
