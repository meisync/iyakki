//! stereo-calib (F-STEREO-03): see [`run`].

use iyakki_stereo::calib::{BoardSpec, LensModel};
use iyakki_stereo::frame::{rotate, split_side_by_side, Rotation};
use iyakki_stereo::session::{calibrate_session_with, report_text, to_json, PairInput, SessionError};
use iyakki_stereo::Image;
use std::path::{Path, PathBuf};

const USAGE: &str = "usage: stereo-calib [--out FILE] LEFT_DIR RIGHT_DIR\n       stereo-calib [--out FILE] [--rotate 0|90|180|270] [--swap-eyes] --side-by-side DIR\n\
 The squares are 25 mm and the number of squares across and down is found by itself.\n\
 Advanced override: --cols N --rows N --square-mm MM (together) count INNER corners (where four squares meet), not squares: a board of 10 x 7 squares is --cols 9 --rows 6.\n\
 --lens auto|radial|fisheye|fisheye2: the lens model; auto (the default) picks the one that predicts views it was not fitted on best.\n\
 Default output: ./stereo-calibration.json";

struct Options {
    /// The board when the person gave it (advanced); `None`: the grid is found by itself.
    spec: Option<BoardSpec>,
    square_m: f64,
    out: PathBuf,
    dirs: Vec<PathBuf>,
    side_by_side: Option<PathBuf>,
    rotate: Rotation,
    swap: bool,
    lens: Option<LensModel>,
}

fn number(args: &[String], i: usize, flag: &str) -> Result<f64, String> {
    args.get(i + 1).and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite() && *v > 0.0).ok_or_else(|| format!("{flag} needs a number above zero\n{USAGE}"))
}

fn parse(args: &[String]) -> Result<Options, String> {
    let (mut cols, mut rows, mut sq) = (None, None, None);
    let mut o = Options { spec: None, square_m: 0.025, out: PathBuf::from("stereo-calibration.json"), dirs: Vec::new(), side_by_side: None, rotate: Rotation::R0, swap: false, lens: None };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--cols" => {
                cols = Some(number(args, i, "--cols")? as usize);
                i += 1;
            }
            "--rows" => {
                rows = Some(number(args, i, "--rows")? as usize);
                i += 1;
            }
            "--square-mm" => {
                sq = Some(number(args, i, "--square-mm")?);
                i += 1;
            }
            "--out" => {
                o.out = PathBuf::from(args.get(i + 1).ok_or_else(|| format!("--out needs a file name\n{USAGE}"))?);
                i += 1;
            }
            "--side-by-side" => {
                o.side_by_side = Some(PathBuf::from(args.get(i + 1).ok_or_else(|| format!("--side-by-side needs a folder\n{USAGE}"))?));
                i += 1;
            }
            "--rotate" => {
                let d = args.get(i + 1).and_then(|v| v.parse::<i32>().ok()).and_then(Rotation::from_degrees);
                o.rotate = d.ok_or_else(|| format!("--rotate is 0, 90, 180 or 270 (clockwise)\n{USAGE}"))?;
                i += 1;
            }
            "--swap-eyes" => o.swap = true,
            "--lens" => {
                o.lens = match args.get(i + 1).map(|v| v.as_str()) {
                    Some("auto") => None,
                    Some("radial") => Some(LensModel::Radial),
                    Some("fisheye") => Some(LensModel::Fisheye4),
                    Some("fisheye2") => Some(LensModel::Fisheye2),
                    _ => return Err(format!("--lens is auto, radial, fisheye or fisheye2\n{USAGE}")),
                };
                i += 1;
            }
            f if f.starts_with("--") => return Err(format!("unknown option {f}\n{USAGE}")),
            d => o.dirs.push(PathBuf::from(d)),
        }
        i += 1;
    }
    // the number of squares is found by itself; --cols and --rows (and --square-mm) are the advanced override
    match (cols, rows) {
        (None, None) => {
            if let Some(sq) = sq {
                o.square_m = sq / 1000.0;
            }
        }
        (Some(cols), Some(rows)) => {
            let sq = sq.ok_or_else(|| format!("--square-mm is missing\n{USAGE}"))?;
            if cols < 2 || rows < 2 {
                return Err(format!("--cols and --rows are at least 2\n{USAGE}"));
            }
            o.spec = Some(BoardSpec { cols, rows, square_m: sq / 1000.0 });
        }
        (Some(_), None) => return Err(format!("--rows is missing (give --cols and --rows together, or neither: the grid is then found by itself)\n{USAGE}")),
        (None, Some(_)) => return Err(format!("--cols is missing (give --cols and --rows together, or neither: the grid is then found by itself)\n{USAGE}")),
    }
    match (&o.side_by_side, o.dirs.len()) {
        (Some(_), 0) | (None, 2) => Ok(o),
        _ => Err(format!("give LEFT_DIR RIGHT_DIR, or --side-by-side DIR\n{USAGE}")),
    }
}

/// The picture files of a folder (png, jpg, jpeg), sorted by name.
fn picture_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let rd = std::fs::read_dir(dir).map_err(|e| format!("cannot read the folder {}: {e}", dir.display()))?;
    let mut v: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().and_then(|x| x.to_str()).is_some_and(|x| matches!(x.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg")))
        .collect();
    v.sort();
    Ok(v)
}

fn load(path: &Path) -> Result<Image, String> {
    let name = path.display();
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {name}: {e}"))?;
    let (w, h, rgba) = match iyakki_web::image::sniff(&bytes) {
        iyakki_web::image::Kind::Png => {
            let pm = tiny_skia::Pixmap::decode_png(&bytes).map_err(|e| format!("{name} is not a readable PNG ({e})"))?;
            // premultiplied back to straight; calibration pictures are opaque, a transparent pixel counts as black
            let mut v = pm.data().to_vec();
            for px in v.chunks_exact_mut(4) {
                let a = px[3] as u32;
                if a > 0 && a < 255 {
                    for c in &mut px[..3] {
                        *c = ((*c as u32 * 255 / a).min(255)) as u8;
                    }
                }
            }
            (pm.width() as usize, pm.height() as usize, v)
        }
        iyakki_web::image::Kind::Jpeg => {
            let b = iyakki_web::image::decode(&bytes).map_err(|e| format!("{name} is not a readable JPEG ({e})"))?;
            (b.width as usize, b.height as usize, b.rgba)
        }
        _ => return Err(format!("{name} is not a PNG or JPEG picture")),
    };
    let mut rgb = Vec::with_capacity(w * h * 3);
    for px in rgba.chunks_exact(4) {
        rgb.extend_from_slice(&px[..3]);
    }
    Image::from_vec(w, h, 3, rgb).ok_or_else(|| format!("{name}: the picture has no size"))
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// `stereo-calib --cols N --rows N --square-mm 25 [--out FILE] LEFT_DIR RIGHT_DIR`, or `... --side-by-side DIR [--rotate DEG] [--swap-eyes]`.
/// Returns the report text; the result is written to `--out` only when the calibration succeeded.
pub fn run(args: &[String]) -> Result<String, String> {
    let o = parse(args)?;
    if let Some(spec) = o.spec.filter(|s| s.is_ambiguous()) {
        return Err(SessionError::Ambiguous(iyakki_stereo::calib::FindError::Ambiguous.sentence(&spec)).to_string());
    }
    let mut inputs = Vec::new();
    if let Some(dir) = &o.side_by_side {
        let files = picture_files(dir)?;
        for f in files {
            let frame = load(&f)?;
            let (l, r) = split_side_by_side(&frame).map_err(|_| format!("{}: the width {} is odd, so it is not a side-by-side frame", f.display(), frame.w))?;
            let (l, r) = (rotate(&l, o.rotate), rotate(&r, o.rotate));
            let (left, right) = if o.swap { (r, l) } else { (l, r) };
            inputs.push(PairInput { name: name_of(&f), left, right });
        }
    } else {
        let (lf, rf) = (picture_files(&o.dirs[0])?, picture_files(&o.dirs[1])?);
        let names = |v: &[PathBuf]| v.iter().map(|p| name_of(p)).collect::<Vec<_>>();
        if names(&lf) != names(&rf) {
            return Err(format!(
                "the two folders do not hold the same file names ({} pictures in {}, {} in {}): save each pair under one name in both folders",
                lf.len(),
                o.dirs[0].display(),
                rf.len(),
                o.dirs[1].display()
            ));
        }
        for (l, r) in lf.iter().zip(&rf) {
            inputs.push(PairInput { name: name_of(l), left: load(l)?, right: load(r)? });
        }
    }
    let report = match &o.spec {
        Some(spec) => calibrate_session_with(&inputs, spec, o.lens),
        None => iyakki_stereo::session::calibrate_session_auto(&inputs, o.square_m, o.lens),
    }
    .map_err(|e| e.to_string())?;
    let json = to_json(&report);
    let tmp = o.out.with_extension("json.tmp");
    std::fs::write(&tmp, &json).and_then(|_| std::fs::rename(&tmp, &o.out)).map_err(|e| format!("cannot write {}: {e}", o.out.display()))?;
    Ok(format!("{}result written to {}\n", report_text(&report), o.out.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_stereo::calib::BoardSpec;
    use iyakki_stereo::synth::*;
    use iyakki_stereo::Image;
    use std::path::{Path, PathBuf};

    const W: usize = 480;
    const H: usize = 360;

    fn scratch(name: &str) -> iyakki_testkit::TestRoot {
        iyakki_testkit::TestRoot::new(name)
    }

    fn write_png(path: &Path, img: &Image) {
        let mut pm = tiny_skia::Pixmap::new(img.w as u32, img.h as u32).unwrap();
        for (i, px) in pm.data_mut().chunks_exact_mut(4).enumerate() {
            let g = img.data[i];
            px.copy_from_slice(&[g, g, g, 255]);
        }
        std::fs::write(path, pm.encode_png().unwrap()).unwrap();
    }

    fn pair_images(k: usize, spec: &BoardSpec) -> (Image, Image) {
        let pair = true_pair(W, H);
        let (r, t) = left_pose_at(k, spec, 0.78);
        let (rr, tr) = right_pose(&pair, &r, &t);
        (render_board(&pair.left, &r, &t, spec, W, H), render_board(&pair.right, &rr, &tr, spec, W, H))
    }

    fn board() -> BoardSpec {
        BoardSpec { cols: 9, rows: 6, square_m: 0.025 }
    }

    fn make_dirs(n: usize, tag: &str) -> (iyakki_testkit::TestRoot, PathBuf, PathBuf) {
        let root = scratch(tag);
        let (l, r) = (root.dir("left"), root.dir("right"));
        for k in 0..n {
            let (a, b) = pair_images(k, &board());
            write_png(&l.join(format!("p{k:02}.png")), &a);
            write_png(&r.join(format!("p{k:02}.png")), &b);
        }
        (root, l, r)
    }

    /// The baseline in mm from a report.
    fn baseline_of(text: &str) -> f64 {
        text.split("baseline: ").nth(1).and_then(|t| t.split(" mm").next()).and_then(|n| n.parse().ok()).unwrap_or_else(|| panic!("no baseline in {text}"))
    }

    fn args(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn two_folders_of_png_pairs_give_a_report_and_a_json_file() {
        let (root, l, r) = make_dirs(12, "ok");
        // one pair with a covered right eye, one with a stray file that is no picture
        write_png(&r.join("p03.png"), &Image::new(W, H, 1));
        std::fs::write(l.join("notes.txt"), "x").unwrap();
        let out = root.join("result.json");
        let text = run(&args(&["--cols", "9", "--rows", "6", "--square-mm", "25", "--out", out.to_str().unwrap(), l.to_str().unwrap(), r.to_str().unwrap()])).expect("run failed");
        eprintln!("{text}");
        assert!(text.contains("p03.png: not used"), "{text}");
        assert!(text.contains("p00.png: used"), "{text}");
        assert!(text.contains("11 of 12 used"), "{text}");
        assert!((baseline_of(&text) - 60.01).abs() < 0.6, "{text}");
        assert!(text.contains("left lens") && text.contains("right lens") && text.contains("rotation"), "{text}");
        let json = std::fs::read_to_string(&out).expect("no result file");
        assert!(json.contains("\"baseline_mm\": 59.9") || json.contains("\"baseline_mm\": 60.0"), "{json}");
        assert!( json.contains("\"square_mm\": 25"), "{json}");
        assert!(text.contains(out.to_str().unwrap()), "the path of the written file is said: {text}");
    }

    #[test]
    fn without_a_board_size_the_grid_is_found_by_itself_and_the_squares_are_25_mm() {
        let (root, l, r) = make_dirs(12, "auto");
        let out = root.join("auto.json");
        let text = run(&args(&["--out", out.to_str().unwrap(), l.to_str().unwrap(), r.to_str().unwrap()])).expect("run failed");
        assert!(text.contains("board: 9 x 6 inner corners, squares of 25 mm"), "{text}");
        assert!((baseline_of(&text) - 60.01).abs() < 0.6, "{text}");
        assert!(std::fs::read_to_string(&out).unwrap().contains("\"square_mm\": 25"));
        // --cols without --rows is a mistake, not a half-guess
        let e = run(&args(&["--cols", "9", l.to_str().unwrap(), r.to_str().unwrap()])).unwrap_err();
        assert!(e.contains("--rows"), "{e}");
    }

    #[test]
    fn a_side_by_side_folder_is_split_turned_and_calibrated() {
        let root = scratch("sbs");
        let dir = root.dir("frames");
        // the camera's frame: both eyes turned a quarter turn (we turn them 270 so that "--rotate 90" puts them upright)
        for k in 0..10 {
            let (a, b) = pair_images(k, &board());
            let (ta, tb) = (iyakki_stereo::frame::rotate(&a, iyakki_stereo::frame::Rotation::R270), iyakki_stereo::frame::rotate(&b, iyakki_stereo::frame::Rotation::R270));
            let mut data = Vec::new();
            for y in 0..ta.h {
                data.extend_from_slice(&ta.data[y * ta.w..(y + 1) * ta.w]);
                data.extend_from_slice(&tb.data[y * tb.w..(y + 1) * tb.w]);
            }
            write_png(&dir.join(format!("f{k:02}.png")), &Image::from_vec(ta.w * 2, ta.h, 1, data).unwrap());
        }
        let out = root.join("r.json");
        let text = run(&args(&["--cols", "9", "--rows", "6", "--square-mm", "25", "--rotate", "90", "--out", out.to_str().unwrap(), "--side-by-side", dir.to_str().unwrap()])).expect("run failed");
        assert!(text.contains("10 of 10 used"), "{text}");
        assert!((baseline_of(&text) - 60.01).abs() < 0.6, "{text}");
    }

    #[test]
    fn the_hand_drawn_6_by_10_board_is_refused_with_the_fix() {
        let (root, l, r) = make_dirs(3, "amb");
        let e = run(&args(&["--cols", "10", "--rows", "6", "--square-mm", "25", "--out", root.join("x.json").to_str().unwrap(), l.to_str().unwrap(), r.to_str().unwrap()])).unwrap_err();
        assert!(e.contains("cover one row"), "{e}");
        assert!(!root.join("x.json").exists(), "no file may be written on a refusal");
    }

    #[test]
    fn mistakes_in_the_command_line_and_the_folders_are_said_plainly() {
        let (root, l, r) = make_dirs(3, "bad");
        let out = root.join("r.json");
        let o = out.to_str().unwrap();
        let (ls, rs) = (l.to_str().unwrap(), r.to_str().unwrap());
        assert!(run(&args(&["--cols", "9", "--rows", "6", ls, rs])).unwrap_err().contains("--square-mm"));
        assert!(run(&args(&["--cols", "x", "--rows", "6", "--square-mm", "25", ls, rs])).unwrap_err().contains("--cols"));
        assert!(run(&args(&["--cols", "9", "--rows", "6", "--square-mm", "0", ls, rs])).unwrap_err().contains("--square-mm"));
        assert!(run(&args(&["--cols", "9", "--rows", "6", "--square-mm", "25", ls])).unwrap_err().contains("LEFT_DIR RIGHT_DIR"));
        assert!(run(&args(&["--cols", "9", "--rows", "6", "--square-mm", "25", "/nonexistent-dir-xyz", rs])).unwrap_err().contains("/nonexistent-dir-xyz"));
        // three pairs show the board, but five are the least
        let e = run(&args(&["--cols", "9", "--rows", "6", "--square-mm", "25", "--out", o, ls, rs])).unwrap_err();
        assert!(e.contains("only 3 pair"), "{e}");
        // a file that is not a picture
        std::fs::write(l.join("p01.png"), b"not a png").unwrap();
        let e = run(&args(&["--cols", "9", "--rows", "6", "--square-mm", "25", "--out", o, ls, rs])).unwrap_err();
        assert!(e.contains("p01.png"), "{e}");
        assert!(!out.exists());
    }

    #[test]
    fn the_lens_model_can_be_chosen_on_the_command_line_and_the_report_says_who_chose() {
        let (root, l, r) = make_dirs(8, "lens");
        let out = root.join("r.json");
        let (o, ls, rs) = (out.to_str().unwrap(), l.to_str().unwrap(), r.to_str().unwrap());
        let text = run(&args(&["--cols", "9", "--rows", "6", "--square-mm", "25", "--lens", "fisheye2", "--out", o, ls, rs])).expect("run failed");
        assert!(text.contains("fisheye (k1, k2) (chosen by the person"), "{text}");
        assert!(std::fs::read_to_string(&out).unwrap().contains("\"model\": \"fisheye\""));
        let auto = run(&args(&["--cols", "9", "--rows", "6", "--square-mm", "25", "--lens", "auto", "--out", o, ls, rs])).expect("run failed");
        assert!(auto.contains("lens model: radial"), "{auto}");
        let e = run(&args(&["--cols", "9", "--rows", "6", "--square-mm", "25", "--lens", "round", ls, rs])).unwrap_err();
        assert!(e.contains("--lens is auto, radial, fisheye or fisheye2"), "{e}");
    }
}
