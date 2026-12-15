//! Radio in the four Material flavours (F-SDK-817, KI-1294): a golden display list per flavour (read the difference, then `IYAKKI_BLESS=1`), every text
//! at WCAG AA on the ground it is drawn on, the colours reaching the pixel canvas unchanged.

use iyakki_app_radio::{RadioApp, ID};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::UiEvent;
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::radio::{MemRadio, RadioState};
use iyakki_ui_sdk::raster::RasterCanvas;
use iyakki_ui_sdk::skins::{self, MATERIAL_FLAVOURS};
use iyakki_uikit::gfx::Gfx;
use iyakki_uikit::ui::R;

fn flavour(key: &str) -> Look {
    skins::shipped().into_iter().find(|(k, _)| k == key).unwrap_or_else(|| panic!("{key} is shipped")).1.unwrap_or_else(|p| panic!("{key}: {p:?}")).look
}

fn host(look: Look, w: u32, h: u32, playing: bool) -> Host<RadioApp> {
    let mem = MemRadio::demo();
    if playing {
        mem.set_state(RadioState::Playing { station: "Jazz FM".into(), title: "Evening raga".into(), kbps: 128 });
        mem.set_active(true);
    }
    let mut host = Host::new(RadioApp::new(Box::new(mem)), look, Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    host.event(&UiEvent::Tick);
    host
}

fn golden(name: &str, text: &str) {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/material").join(name);
    match std::fs::read_to_string(&path) {
        Ok(old) if std::env::var("IYAKKI_BLESS").is_err() => assert_eq!(old, text, "{name} changed: read the difference, then IYAKKI_BLESS=1 to keep it"),
        _ => {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, text).expect("the golden file is written");
            eprintln!("golden written: {name}");
        }
    }
}

#[test]
fn golden_display_lists_of_radio_in_the_four_material_flavours() {
    for key in MATERIAL_FLAVOURS {
        for (state, playing) in [("playing", true), ("idle", false)] {
            let mut h = host(flavour(key), 1280, 720, playing);
            golden(&format!("radio-{key}-{state}-1280x720.txt"), &h.record().to_text());
        }
        let mut h = host(flavour(key), 360, 740, true);
        golden(&format!("radio-{key}-playing-360x740.txt"), &h.record().to_text());
    }
}

#[test]
fn every_text_of_radio_reads_at_aa_on_the_ground_it_is_drawn_on_in_every_flavour() {
    for key in MATERIAL_FLAVOURS {
        let look = flavour(key);
        for (w, hh) in [(1280, 720), (800, 480), (360, 740)] {
            for playing in [true, false] {
                let d = host(look.clone(), w, hh, playing).record();
                let bad = d.text_contrast_problems(look.theme.bg_top);
                assert!(bad.is_empty(), "{key} {w}x{hh} playing={playing}: {bad:#?}");
            }
        }
    }
}

/// Neutral surfaces: the big fills of the picture (rail, card, rows) are tints of the surface, and only small marks (the main button, the bars, the focus
/// ring) carry the flavour colour at full strength.
#[test]
fn the_big_fills_of_radio_are_neutral_surfaces_and_the_primary_is_only_an_accent() {
    for key in MATERIAL_FLAVOURS {
        let look = flavour(key);
        let t = look.theme;
        let d = host(look.clone(), 1280, 720, true).record();
        let mut accent_area = 0.0f32;
        let mut total = 0.0f32;
        for o in &d.ops {
            if let Op::Rect(r, c) | Op::RoundRect(r, _, c) = o {
                if c[3] == 255 && r.w * r.h > 4000.0 {
                    total += r.w * r.h;
                    if c[..3] == t.accent[..3] {
                        accent_area += r.w * r.h;
                    }
                }
            }
        }
        assert!(accent_area <= total * 0.05, "{key}: {accent_area} of {total} square units are filled with the primary");
    }
}

/// What reaches the screen: the pixels of the card and the rail are the Look's own colours (they were run through the Dark-palette mapping a second time).
#[test]
fn radio_on_the_pixel_canvas_shows_the_flavours_surfaces_not_a_mapped_colour() {
    for key in MATERIAL_FLAVOURS {
        let look = flavour(key);
        let leaked = iyakki_uikit::usertheme::leak(&iyakki_uikit::usertheme::UserTheme { name: key.to_string(), theme: look.theme }).expect("a slot");
        iyakki_uikit::theme::set_custom(Some(leaked));
        let (w, h) = (1280u32, 720u32);
        let mut hst = host(look.clone(), w, h, true);
        let mut g = Gfx::new(w, h);
        hst.draw(&mut RasterCanvas::new(&mut g, R::new(0.0, 0.0, w as f32, h as f32), 1.0));
        let d: DisplayList = hst.record();
        iyakki_uikit::theme::set_custom(None);
        let px = |x: f32, y: f32| {
            let i = (((y as u32) * w + x as u32) * 4) as usize;
            [g.rgba()[i], g.rgba()[i + 1], g.rgba()[i + 2]]
        };
        // the biggest opaque fills, and the pixel at the middle of each, when nothing is drawn over that point afterwards
        let mut fills: Vec<(f32, usize)> = d.ops.iter().enumerate().filter_map(|(i, o)| if let Op::Rect(r, c) | Op::RoundRect(r, _, c) = o { (c[3] == 255).then_some((r.w * r.h, i)) } else { None }).collect();
        fills.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut checked = 0;
        for (_, i) in fills.into_iter().take(6) {
            let (r, c) = match &d.ops[i] {
                Op::Rect(r, c) | Op::RoundRect(r, _, c) => (*r, *c),
                _ => unreachable!(),
            };
            let (cx, cy) = (r.x + 3.0, r.y + r.h / 2.0);
            let covered = d.ops[i + 1..].iter().any(|o| matches!(o, Op::Rect(q, qc) | Op::RoundRect(q, _, qc) if qc[3] > 0 && q.contains(cx, cy)) || matches!(o, Op::Gradient(q, ..) if q.contains(cx, cy)) || matches!(o, Op::Shadow(q, ..) if q.contains(cx, cy)));
            if covered || r.w < 8.0 {
                continue;
            }
            let p = px(cx, cy);
            assert!((0..3).all(|k| (i32::from(p[k]) - i32::from(c[k])).abs() <= 6), "{key}: a fill of {c:?} shows as {p:?} on the screen");
            checked += 1;
        }
        assert!(checked >= 1, "{key}: nothing to compare");
    }
}
