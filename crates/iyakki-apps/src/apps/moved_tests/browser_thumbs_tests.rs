// The names of the moved module the test used to take from it with `use super::*` (the module lives in `iyakki-chatrun` now): a glob, so the test's own imports win.
#![allow(unused_imports)]
mod moved_names {
    pub use std::path::{Path, PathBuf};
    pub use tiny_skia::Pixmap;
}
use moved_names::*;
use iyakki_chatrun::apps::browser_thumbs::*;

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("iyakki-thumbs-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn frame(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Pixmap {
        let mut p = Pixmap::new(w, h).unwrap();
        for y in 0..h {
            for x in 0..w {
                let c = f(x, y);
                let o = ((y * w + x) * 4) as usize;
                p.data_mut()[o..o + 4].copy_from_slice(&c);
            }
        }
        p
    }

    #[test]
    fn a_capture_has_the_picture_size_the_colours_of_the_top_of_the_frame_and_nothing_from_outside() {
        // red above y=100, blue below: only the top part of the frame is in the picture
        let f = frame(800, 600, |_, y| if y < 100 { [200, 0, 0, 255] } else { [0, 0, 200, 255] });
        let t = capture(&f, (0.0, 0.0, 800.0, 90.0)).unwrap();
        assert_eq!((t.width(), t.height()), (W, H));
        assert!(t.data().chunks_exact(4).all(|p| p == [200, 0, 0, 255]), "the red part only");
        // a wide view is cut to the shape of the picture and centred
        let f = frame(1000, 400, |x, _| if (300..700).contains(&x) { [0, 200, 0, 255] } else { [9, 9, 9, 255] });
        let t = capture(&f, (0.0, 0.0, 1000.0, 400.0)).unwrap();
        assert_eq!(t.data().chunks_exact(4).filter(|p| p[1] == 200).count(), (W * H * 5 / 8) as usize, "the middle 640 of the 1000 columns are cut out; 400 of them are green");
        // averaging, not picking one pixel
        let f = frame(384, 240, |x, y| if (x + y) % 2 == 0 { [0, 0, 0, 255] } else { [200, 200, 200, 255] });
        let t = capture(&f, (0.0, 0.0, 384.0, 240.0)).unwrap();
        assert!(t.data().chunks_exact(4).all(|p| (95..=105).contains(&p[0])), "grey");
        // nonsense rectangles
        assert!(capture(&f, (0.0, 0.0, 10.0, 10.0)).is_none() && capture(&f, (f32::NAN, 0.0, 300.0, 200.0)).is_none());
        let _ = capture(&f, (5000.0, 5000.0, 300.0, 200.0)); // outside the frame: no panic
        assert!(capture(&f, (0.0, 0.0, f32::INFINITY, 200.0)).is_none());
    }

    #[test]
    fn pictures_are_kept_per_site_replaced_pruned_and_forgotten() {
        let d = dir("keep");
        let t = Thumbs::new(&d);
        let pm = frame(W, H, |x, _| [x as u8, 0, 0, 255]);
        assert!(t.load("a.org").is_none() && !t.has("a.org"));
        t.save("A.org", &pm).unwrap();
        assert_eq!(t.load("www.a.org:443").unwrap().data(), pm.data(), "www, case and port are the same site");
        assert_eq!(key("a.org"), key("WWW.A.ORG:8080"));
        assert_ne!(key("a.org"), key("b.org"));
        assert_eq!(key("a.org").len(), 16);
        for i in 0..MAX_FILES + 10 {
            t.save(&format!("site{i}.org"), &pm).unwrap();
        }
        assert!(t.count() <= MAX_FILES, "{}", t.count());
        t.forget("site70.org");
        assert!(!t.has("site70.org"));
        t.clear();
        assert_eq!(t.count(), 0);
        // a damaged or wrongly sized file is not shown
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join(format!("{}.png", key("bad.org"))), b"not a png").unwrap();
        assert!(t.load("bad.org").is_none());
        let small = frame(10, 10, |_, _| [1, 1, 1, 255]);
        small.save_png(d.join(format!("{}.png", key("small.org"))).as_path()).unwrap();
        assert!(t.load("small.org").is_none());
    }

    #[test]
    fn only_a_site_visited_twice_on_https_without_a_password_field_and_with_the_switch_on_gets_one() {
        assert!(eligible(true, 2, false, true));
        assert!(!eligible(true, 1, false, true) && !eligible(false, 9, false, true) && !eligible(true, 9, true, true) && !eligible(true, 9, false, false));
    }
