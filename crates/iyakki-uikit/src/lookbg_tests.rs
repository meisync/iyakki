use super::*;
use crate::fx::contrast;
use crate::gfx::Gfx;
use crate::wallpaper::{self, Id};

/// The eight shipped Looks as (key, look), in the order of the contact sheet.
fn looks() -> Vec<(String, Look)> {
    let order = ["material-light", "material-dark", "material-green", "material-gold", "blueprint", "calm", "glass-night", "paper"];
    let all = crate::skins::shipped();
    order.iter().map(|k| (k.to_string(), all.iter().find(|(n, _)| n == k).unwrap().1.clone().unwrap().look)).collect()
}

const SIZES: [(u32, u32); 3] = [(192, 108), (320, 240), (640, 360)];

fn fnv(px: &[u8]) -> u64 {
    px.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x0000_0100_0000_01b3))
}

/// Leaves the thread-local choices as they were found.
struct Reset;
impl Drop for Reset {
    fn drop(&mut self) {
        set_source(None);
        wallpaper::set_current(Id::Theme);
    }
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-lookbg-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn each_shipped_look_gets_the_style_its_character_asks_for() {
    let want = [Style::Layered, Style::Layered, Style::Layered, Style::Layered, Style::Grid, Style::Waves, Style::Glows, Style::Grain];
    for ((k, l), w) in looks().iter().zip(want) {
        assert_eq!(style_for(l), w, "{k}");
    }
    // a person's edited copy keeps the picture of the Look it grew from (the name is not what decides)
    let mut mine = looks()[4].1.clone();
    mine.name = "mine".into();
    assert_eq!(style_for(&mine), Style::Grid);
}

#[test]
fn the_picture_is_the_same_every_time_and_the_size_asked_for() {
    for (k, l) in looks() {
        let style = style_for(&l);
        for (w, h) in SIZES {
            let a = render(style, &l.theme, w, h);
            assert_eq!(a.len(), (w * h * 4) as usize, "{k} {w}x{h}");
            assert!(a.chunks_exact(4).all(|p| p[3] == 255), "{k}: every pixel is opaque");
            assert_eq!(a, render(style, &l.theme, w, h), "{k} {w}x{h} drawn twice");
        }
    }
}

#[test]
fn looks_and_sizes_make_different_pictures() {
    let mut seen = std::collections::BTreeSet::new();
    for (_, l) in looks() {
        for (w, h) in SIZES {
            assert!(seen.insert(fnv(&render(style_for(&l), &l.theme, w, h))), "two pictures are identical");
        }
    }
}

/// The hashes of the pictures at the three sizes, in the order of [`looks`] and [`SIZES`]. A drawing change that is meant raises
/// `GEN_VERSION` and puts the new numbers here (the failure message prints them).
const GOLDEN: [[u64; 3]; 8] = [
    [0xbe5fcd9cd45b1b19, 0x611b1fdb51d1e89b, 0xf5fac7a7fb80e61e],
    [0x608c1cc18871e10f, 0xfdbbaf4a90a2a9cf, 0x92996071e1a8dc99],
    [0xa9074d84965ebf6b, 0xec034494a47d190b, 0xa7ac4f68c0034b62],
    [0xfad179af547e0ae7, 0x6147d31a0630c0af, 0xd69ebd78cfdd37a2],
    [0xf12db12201fb0b34, 0x104dbebe07d2b5cf, 0xd2041b2671798aff],
    [0x1c36a3246bf90b68, 0x317c7b691841879a, 0xa6237e43506cd2f6],
    [0xce00708f65d9f059, 0xdc6e4a9f8d05f50b, 0x56dd469eb16fce1c],
    [0x0146df1c3345369d, 0x7fbb6be37c50f441, 0x440a6a6d2a102b4e],
];

#[test]
fn golden_hashes_of_every_look_at_three_sizes() {
    let got: Vec<[u64; 3]> = looks().iter().map(|(_, l)| SIZES.map(|(w, h)| fnv(&render(style_for(l), &l.theme, w, h)))).collect();
    assert_eq!(got, GOLDEN.to_vec(), "new goldens: {got:#018x?}");
}

#[test]
fn text_muted_and_dim_read_on_every_pixel_of_every_background() {
    for (k, l) in looks() {
        let t = &l.theme;
        let px = render(style_for(&l), t, 640, 360);
        let mut worst = [f32::MAX; 4];
        for p in px.chunks_exact(4) {
            let c = [p[0], p[1], p[2], 255];
            for (i, ink) in [t.text, t.muted, t.dim, t.accent].iter().enumerate() {
                worst[i] = worst[i].min(contrast(*ink, c));
            }
        }
        assert!(worst[0] >= 7.0, "{k}: text reads at {:.2}:1", worst[0]);
        assert!(worst[1] >= 4.5, "{k}: muted text reads at {:.2}:1", worst[1]);
        assert!(worst[2] >= 4.5, "{k}: dim text reads at {:.2}:1", worst[2]);
        assert!(worst[3] >= 3.0, "{k}: the accent (icons, controls) reads at {:.2}:1", worst[3]);
    }
}

#[test]
fn the_picture_stays_quiet_each_pixel_is_close_to_the_palettes_own_ground() {
    for (k, l) in looks() {
        let t = &l.theme;
        let px = render(style_for(&l), t, 320, 240);
        let (a, b) = (crate::fx::luminance(t.bg_top), crate::fx::luminance(t.bg_bottom));
        let (lo, hi) = (a.min(b), a.max(b));
        for p in px.chunks_exact(4) {
            let lum = crate::fx::luminance([p[0], p[1], p[2], 255]);
            assert!(lum >= lo - 0.20 && lum <= hi + 0.06, "{k}: a pixel strays from the ground ({lum:.3} outside {lo:.3}..{hi:.3})");
        }
    }
}

#[test]
fn a_screen_over_the_cap_is_drawn_smaller_and_enlarged_and_memory_is_bounded() {
    let (_, l) = looks().remove(0);
    let full = render_capped(Style::Layered, &l.theme, 400, 200, usize::MAX);
    let capped = render_capped(Style::Layered, &l.theme, 400, 200, 100 * 100);
    assert_eq!(capped.len(), full.len(), "the picture is still the size of the screen");
    assert_ne!(capped, full);
    // 4K itself is inside the cap, and one picture is at most 40 MB
    assert!(3840 * 2160 <= MAX_PIXELS);
    assert!(MAX_PIXELS * 4 <= 40 << 20);
}

#[test]
fn the_picture_is_kept_in_the_persons_folder_and_redrawn_when_the_size_or_the_palette_changes() {
    let dir = scratch("cache");
    let (_, l) = looks().remove(0);
    let src = Source { style: Style::Layered, dir: dir.clone(), user: "amy".into() };
    let file = cache_path(&dir, "amy", Style::Layered);
    assert!(!file.exists());
    let a = load_or_render(&src, &l.theme, 160, 90);
    assert!(file.exists(), "kept after the first use");
    assert_eq!(a, render(Style::Layered, &l.theme, 160, 90));
    // the second use reads the file; a changed pixel in the file is what is drawn
    assert_eq!(load_or_render(&src, &l.theme, 160, 90), a);
    let mut raw = std::fs::read(&file).unwrap();
    raw[HEAD] = raw[HEAD].wrapping_add(1);
    std::fs::write(&file, &raw).unwrap();
    assert_ne!(load_or_render(&src, &l.theme, 160, 90), a, "the cached file is what is used");
    // a new size draws again and the one file is replaced, not added to
    let b = load_or_render(&src, &l.theme, 200, 100);
    assert_eq!(b.len(), 200 * 100 * 4);
    assert_eq!(std::fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
    assert_eq!(std::fs::metadata(&file).unwrap().len() as usize, HEAD + 200 * 100 * 3);
    // another palette draws again
    let other = looks().remove(1).1;
    assert_ne!(load_or_render(&src, &other.theme, 200, 100), b);
    // a damaged file is drawn again instead of shown
    std::fs::write(&file, b"junk").unwrap();
    assert_eq!(load_or_render(&src, &other.theme, 200, 100), render(Style::Layered, &other.theme, 200, 100));
    // one person's folder is not another's, and a name cannot climb out of it
    assert_ne!(cache_path(&dir, "bea", Style::Layered), file);
    assert!(cache_path(&dir, "../x", Style::Layered).starts_with(&dir));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_folder_that_cannot_be_written_still_gets_its_picture() {
    let dir = scratch("readonly");
    // the "folder" is a file, so nothing can be kept in it
    std::fs::write(dir.join("backgrounds"), b"not a folder").unwrap();
    let (_, l) = looks().remove(0);
    let src = Source { style: Style::Layered, dir: dir.clone(), user: "amy".into() };
    assert_eq!(load_or_render(&src, &l.theme, 64, 36), render(Style::Layered, &l.theme, 64, 36));
    let _ = std::fs::remove_dir_all(&dir);
}

fn painted(id: Id, w: u32, h: u32) -> (bool, Vec<u8>) {
    wallpaper::set_current(id);
    let mut g = Gfx::new(w, h);
    let drawn = wallpaper::draw(&mut g);
    (drawn, g.rgba().to_vec())
}

#[test]
fn theme_default_draws_the_generated_background_while_a_look_is_chosen_and_the_old_one_when_not() {
    let _r = Reset;
    let dir = scratch("default");
    assert!(!painted(Id::Theme, 96, 54).0, "no Look chosen: the caller draws the theme's own background as it always did");
    let src = Source { style: Style::Layered, dir: dir.clone(), user: "amy".into() };
    set_source(Some(src.clone()));
    let (drawn, px) = painted(Id::Theme, 96, 54);
    assert!(drawn);
    assert_eq!(px, load_or_render(&src, crate::theme::current(), 96, 54));
    assert_eq!(active(), Some(Style::Layered));
    // the sign-in screen and High contrast put the source away again
    set_source(None);
    assert!(!painted(Id::Theme, 96, 54).0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_persons_own_choice_always_wins_over_the_generated_background() {
    let _r = Reset;
    let dir = scratch("override");
    set_source(Some(Source { style: Style::Grid, dir: dir.clone(), user: "amy".into() }));
    let (_, generated) = painted(Id::Theme, 96, 54);
    for id in [Id::Plain, Id::Daylight, Id::Dusk, Id::Meadow, Id::Slate] {
        let (drawn, px) = painted(id, 96, 54);
        assert!(drawn, "{}", id.name());
        assert_ne!(px, generated, "{} replaces the generated background", id.name());
    }
    // a picture of the person's own
    assert!(wallpaper::set_picture(Some((2, 2, vec![200; 16]))));
    let (drawn, px) = painted(Id::Picture, 96, 54);
    assert!(drawn && px != generated);
    wallpaper::set_picture(None);
    // "Plain" is the plain gradient: a vertical one, so the first and the last pixel of a row agree
    let (_, plain) = painted(Id::Plain, 96, 54);
    assert_eq!(plain[..4], plain[95 * 4..96 * 4]);
    // with no picture file the Pick-an-image choice falls back to the Look's own, never to a blank screen
    assert_eq!(painted(Id::Picture, 96, 54).1, generated);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_look_change_never_replaces_the_persons_own_wallpaper() {
    let _r = Reset;
    let dir = scratch("lookchange");
    // nothing chosen: the Look's own wallpaper shows (and is not saved as the person's)
    assert!(wallpaper::apply_look_choice(&dir, "amy", Id::Meadow));
    assert_eq!(wallpaper::current(), Id::Meadow);
    assert_eq!(wallpaper::load(&dir, "amy"), Id::Theme, "the Look's wallpaper is not mistaken for the person's choice");
    // the person chooses their own: a Look change leaves it
    wallpaper::save(&dir, "amy", Id::Dusk);
    wallpaper::set_current(Id::Dusk);
    assert!(!wallpaper::apply_look_choice(&dir, "amy", Id::Meadow));
    assert_eq!(wallpaper::current(), Id::Dusk);
    assert_eq!(wallpaper::load(&dir, "amy"), Id::Dusk);
    // "Plain" is a choice too
    wallpaper::save(&dir, "amy", Id::Plain);
    wallpaper::set_current(Id::Plain);
    assert!(!wallpaper::apply_look_choice(&dir, "amy", Id::Theme));
    assert_eq!(wallpaper::current(), Id::Plain);
    // going back to "Theme default" follows the Look again
    wallpaper::save(&dir, "amy", Id::Theme);
    assert!(wallpaper::apply_look_choice(&dir, "amy", Id::Slate));
    assert_eq!(wallpaper::current(), Id::Slate);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn choosing_a_source_makes_the_next_frame_draw_again() {
    let _r = Reset;
    let g0 = wallpaper::generation();
    let s = Source { style: Style::Waves, dir: PathBuf::from("x"), user: "amy".into() };
    set_source(Some(s.clone()));
    let g1 = wallpaper::generation();
    assert_ne!(g0, g1);
    set_source(Some(s));
    assert_eq!(wallpaper::generation(), g1, "the same source again redraws nothing");
}

#[test]
fn the_png_is_a_png() {
    let (_, l) = looks().remove(0);
    let px = render(Style::Layered, &l.theme, 40, 30);
    let png = to_png(40, 30, &px);
    assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
    assert_eq!(&png[12..16], b"IHDR");
    assert_eq!(u32::from_be_bytes(png[16..20].try_into().unwrap()), 40);
    assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
}

/// Writes the eight backgrounds as one contact sheet (and each at 1280x720) for people to look at: into the folder named by
/// `IYAKKI_CONTACT_SHEET_DIR`, else into the temp folder. Row one: material-light, material-dark, material-green, material-gold; row two:
/// blueprint, calm, glass-night, paper.
#[test]
fn the_contact_sheet_of_the_eight_backgrounds_is_written() {
    let dir = std::env::var_os("IYAKKI_CONTACT_SHEET_DIR").map(PathBuf::from).unwrap_or_else(|| scratch("sheet"));
    std::fs::create_dir_all(&dir).unwrap();
    let (tw, th, gap) = (480u32, 270u32, 16u32);
    let (sw, sh) = (4 * tw + 5 * gap, 2 * th + 3 * gap);
    let ground = looks().remove(0).1.theme.border;
    let mut sheet: Vec<u8> = (0..sw * sh).flat_map(|_| [ground[0], ground[1], ground[2], 255]).collect();
    for (i, (k, l)) in looks().iter().enumerate() {
        let tile = render(style_for(l), &l.theme, tw, th);
        let (ox, oy) = (gap + (i as u32 % 4) * (tw + gap), gap + (i as u32 / 4) * (th + gap));
        for y in 0..th {
            let (d, s) = (((oy + y) * sw + ox) as usize * 4, (y * tw) as usize * 4);
            sheet[d..d + tw as usize * 4].copy_from_slice(&tile[s..s + tw as usize * 4]);
        }
        let big = render(style_for(l), &l.theme, 1280, 720);
        std::fs::write(dir.join(format!("{k}.png")), to_png(1280, 720, &big)).unwrap();
    }
    let png = to_png(sw, sh, &sheet);
    std::fs::write(dir.join("contact-sheet.png"), &png).unwrap();
    assert!(png.len() > 1000);
}
