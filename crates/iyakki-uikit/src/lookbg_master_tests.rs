//! The picture route of the Look backgrounds: cover with a focal point, softening, the contrast guarantee and the cache.
use super::*;
use crate::fx::contrast;
use crate::wallpaper::{self, Id};

fn looks() -> Vec<(String, Look)> {
    PICTURE_KEYS.iter().map(|k| (k.to_string(), crate::skins::shipped().into_iter().find(|(n, _)| n == k).unwrap().1.unwrap().look)).collect()
}

/// The worst picture there is for readability: black and white noise at full strength.
fn nasty(w: u32, h: u32) -> Master {
    let rgba: Vec<u8> = (0..w * h).flat_map(|i| if hash2(i % w, i / w, 7) & 1 == 0 { [0, 0, 0, 255] } else { [255, 255, 255, 255] }).collect();
    Master { id: 1, w, h, rgba, focal: (0.5, 0.5) }
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-lookbgm-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

struct Reset;
impl Drop for Reset {
    fn drop(&mut self) {
        set_source(None);
        set_master(None);
        set_state(State::Off);
        wallpaper::set_current(Id::Theme);
    }
}

#[test]
fn whatever_the_picture_holds_the_palettes_ink_reads_on_every_pixel_at_wide_tall_and_ultra_wide_sizes() {
    let m = nasty(160, 100);
    for (k, l) in looks() {
        let t = &l.theme;
        for (w, h) in [(320u32, 200u32), (200, 320), (480, 120)] {
            let px = render_from_master(&m, t, w, h);
            assert_eq!(px.len(), (w * h * 4) as usize, "{k} {w}x{h}");
            let mut worst = [f32::MAX; 4];
            for p in px.chunks_exact(4) {
                assert_eq!(p[3], 255);
                let c = [p[0], p[1], p[2], 255];
                for (i, ink) in [t.text, t.muted, t.dim, t.accent].iter().enumerate() {
                    worst[i] = worst[i].min(contrast(*ink, c));
                }
            }
            // a hair under the asked ratios: the check rounds each pixel to bytes and counts contrast with its own formula
            assert!(worst[0] >= 6.9, "{k} {w}x{h}: text {:.2}", worst[0]);
            assert!(worst[1] >= 4.45 && worst[2] >= 4.45, "{k} {w}x{h}: muted {:.2} dim {:.2}", worst[1], worst[2]);
            assert!(worst[3] >= 2.95, "{k} {w}x{h}: accent {:.2}", worst[3]);
        }
    }
}

#[test]
fn a_calm_picture_is_kept_close_to_itself_only_softened() {
    let (_, l) = looks().remove(0);
    let flat = Master { id: 2, w: 64, h: 40, rgba: (0..64 * 40).flat_map(|_| [226, 220, 240, 255]).collect(), focal: (0.5, 0.5) };
    let px = render_from_master(&flat, &l.theme, 64, 40);
    // the picture's own colour, moved a little towards the ground, nowhere near replaced
    for p in px.chunks_exact(4) {
        assert!((p[0] as i32 - 226).abs() < 30 && (p[2] as i32 - 240).abs() < 30, "{p:?}");
    }
}

#[test]
fn the_focal_point_decides_what_stays_when_the_screen_is_not_the_pictures_shape() {
    let (_, l) = looks().remove(0);
    // left half red, right half blue
    let rgba: Vec<u8> = (0..200 * 100).flat_map(|i| if i % 200 < 100 { [235, 120, 120, 255] } else { [120, 120, 235, 255] }).collect();
    let mut m = Master { id: 3, w: 200, h: 100, rgba, focal: (0.0, 0.5) };
    let mean = |px: &[u8]| {
        let n = (px.len() / 4) as i64;
        px.chunks_exact(4).map(|p| p[0] as i64 - p[2] as i64).sum::<i64>() / n
    };
    // a tall screen shows a narrow slice of the picture
    let left = render_from_master(&m, &l.theme, 40, 100);
    m.focal = (1.0, 0.5);
    let right = render_from_master(&m, &l.theme, 40, 100);
    assert!(mean(&left) > 10 && mean(&right) < -10, "left {} right {}", mean(&left), mean(&right));
    // a screen of the picture's own shape shows all of it whatever the focal point is
    m.focal = (0.0, 0.0);
    let a = render_from_master(&m, &l.theme, 100, 50);
    m.focal = (1.0, 1.0);
    assert_eq!(a, render_from_master(&m, &l.theme, 100, 50));
}

#[test]
fn a_big_picture_on_a_small_screen_is_shrunk_without_noise_and_the_result_is_deterministic() {
    let (_, l) = looks().remove(4);
    let m = nasty(256, 160);
    let a = render_from_master(&m, &l.theme, 32, 20);
    assert_eq!(a, render_from_master(&m, &l.theme, 32, 20));
    // box-averaged noise is grey: neighbouring pixels agree closely (no aliasing speckle)
    let d: i32 = a.chunks_exact(4).zip(a.chunks_exact(4).skip(1)).map(|(p, q)| (p[0] as i32 - q[0] as i32).abs()).max().unwrap();
    assert!(d < 40, "neighbouring pixels differ by {d}");
}

#[test]
fn each_shipped_look_has_its_picture_key_and_an_edited_copy_keeps_it_and_a_strange_look_has_none() {
    for (k, l) in looks() {
        assert_eq!(picture_key_for(&l), Some(PICTURE_KEYS.iter().find(|p| **p == k).copied().unwrap()), "{k}");
        let mut mine = l.clone();
        mine.name = "mine".into();
        assert_eq!(picture_key_for(&mine).map(|s| s.to_string()), Some(k.clone()), "an edited copy of {k}");
    }
    let mut odd = looks().remove(0).1;
    odd.name = "odd".into();
    odd.theme.bg_top = [1, 2, 3, 255];
    odd.theme.accent = [200, 10, 10, 255];
    assert_eq!(picture_key_for(&odd), None, "a Look with a palette of its own is drawn, not given a picture");
}

#[test]
fn a_picture_that_cannot_be_held_is_refused_and_the_background_is_drawn() {
    let _r = Reset;
    assert!(!set_master(Some(Master { id: 1, w: 0, h: 4, rgba: vec![], focal: (0.5, 0.5) })));
    assert!(!set_master(Some(Master { id: 1, w: 4, h: 4, rgba: vec![0; 10], focal: (0.5, 0.5) })));
    assert!(!set_master(Some(Master { id: 1, w: 20000, h: 1, rgba: vec![], focal: (0.5, 0.5) })));
    assert!(set_master(Some(nasty(8, 8))));
    assert!(!set_master(None));
}

#[test]
fn the_screen_draws_the_picture_when_one_is_held_and_the_drawn_background_otherwise_and_the_cache_knows_which() {
    let _r = Reset;
    let dir = scratch("draw");
    let (_, l) = looks().remove(0);
    let src = Source { style: Style::Layered, dir: dir.clone(), user: "amy".into() };
    set_source(Some(src.clone()));
    let drawn_only = {
        wallpaper::set_current(Id::Theme);
        let mut g = crate::gfx::Gfx::new(96, 54);
        assert!(wallpaper::draw(&mut g));
        g.rgba().to_vec()
    };
    assert_eq!(drawn_only, load_or_render(&src, crate::theme::current(), 96, 54));
    // with a picture the same screen draws it, softened, and the file in the folder is the picture's
    let m = nasty(160, 100);
    assert!(set_master(Some(nasty(160, 100))));
    let mut g = crate::gfx::Gfx::new(96, 54);
    assert!(wallpaper::draw(&mut g));
    assert_eq!(g.rgba(), &render_from_master(&m, crate::theme::current(), 96, 54)[..]);
    assert_ne!(g.rgba(), &drawn_only[..]);
    let file = cache_path(&dir, "amy", Style::Layered);
    let (_, hash) = (0, hash_with(Style::Layered, crate::theme::current(), m.id | 1));
    assert!(read_cache(&file, hash, 96, 54).is_some(), "the picture's render is what is kept");
    assert!(read_cache(&file, palette_hash(Style::Layered, crate::theme::current()), 96, 54).is_none());
    // another picture (another id) is drawn again, not read from the old file
    let other = Master { id: 99, ..nasty(160, 100) };
    let a = load_or_render_with(&src, crate::theme::current(), 96, 54, Some(&other));
    assert_eq!(a, render_from_master(&other, crate::theme::current(), 96, 54));
    let _ = l;
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_state_says_what_the_background_is_made_of() {
    let _r = Reset;
    assert_eq!(state(), State::Off);
    set_state(State::Picture("calm".into()));
    assert_eq!(state(), State::Picture("calm".into()));
    set_state(State::Fallback("not a picture".into()));
    assert!(matches!(state(), State::Fallback(r) if r == "not a picture"));
}
