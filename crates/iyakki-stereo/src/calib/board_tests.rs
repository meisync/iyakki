//! Test-only: checkerboards drawn straight into a picture the way a phone camera or a laptop camera sees a printed or hand-drawn board:
//! turned in the plane, barrel distortion, uneven squares, no white margin, light wood behind. The true corner positions are known.
use super::*;

pub struct Look {
    pub w: usize,
    pub h: usize,
    /// side of a square in pixels at the picture centre
    pub square: f64,
    pub angle_deg: f64,
    /// barrel distortion: r_seen = r (1 + k r^2) with r in units of half the picture height
    pub barrel: f64,
    /// uneven squares: each drawn line is off by up to this fraction of a square
    pub jitter: f64,
    /// white paper margin round the squares in squares (0 = none, squares touch the wood)
    pub margin: f64,
    pub seed: u32,
    /// squares across and down
    pub nx: usize,
    pub ny: usize,
    /// centre of the board in the picture (fractions of w, h)
    pub at: (f64, f64),
    /// the white squares of the last row are only grey (paper missing: the wood shows through), as on the real Lenovo picture
    pub grey_last_row: bool,
    /// marker texture on the dark squares and sensor noise, in grey levels
    pub noise: f64,
    /// ragged hand-drawn edges: the border between squares wanders by up to this fraction of a square
    pub ragged: f64,
    /// one side washed out: dark squares get lighter by up to this many grey levels towards the right, white ones grey towards the bottom
    pub washed: f64,
}

impl Look {
    pub fn new(w: usize, h: usize, nx: usize, ny: usize, square: f64) -> Look {
        Look { w, h, square, angle_deg: 0.0, barrel: 0.0, jitter: 0.0, margin: 0.0, seed: 7, nx, ny, at: (0.5, 0.5), grey_last_row: false, noise: 0.0, ragged: 0.0, washed: 0.0 }
    }
}

fn offsets(n: usize, amp: f64, seed: u32) -> Vec<f64> {
    let mut s = seed;
    (0..=n)
        .map(|k| {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            if k == 0 || k == n {
                0.0
            } else {
                ((s >> 8) as f64 / (1u64 << 24) as f64 * 2.0 - 1.0) * amp
            }
        })
        .collect()
}

fn hash2(i: i64, j: i64) -> f64 {
    let mut h = (i.wrapping_mul(374761393) ^ j.wrapping_mul(668265263)) as u64;
    h = (h ^ (h >> 13)).wrapping_mul(1274126177);
    ((h ^ (h >> 16)) & 0xffff) as f64 / 65535.0
}

/// board coordinate (in squares) -> index of the square after undoing the drawn offsets
fn cell(off: &[f64], b: f64) -> Option<usize> {
    let n = off.len() - 1;
    (0..n).find(|&k| b >= k as f64 + off[k] && b < (k + 1) as f64 + off[k + 1])
}

fn seen_to_board(l: &Look, x: f64, y: f64) -> [f64; 2] {
    let (cx, cy) = (l.w as f64 * 0.5, l.h as f64 * 0.5);
    let half = l.h as f64 / 2.0;
    // undo the barrel by fixed point
    let (dx, dy) = ((x - cx) / half, (y - cy) / half);
    let (mut ux, mut uy) = (dx, dy);
    for _ in 0..8 {
        let r2 = ux * ux + uy * uy;
        let f = 1.0 + l.barrel * r2;
        ux = dx / f;
        uy = dy / f;
    }
    let (px, py) = (ux * half + cx - l.at.0 * l.w as f64, uy * half + cy - l.at.1 * l.h as f64);
    let a = l.angle_deg.to_radians();
    let (c, s) = (a.cos(), a.sin());
    let (bx, by) = (c * px + s * py, -s * px + c * py);
    [bx / l.square + l.nx as f64 / 2.0, by / l.square + l.ny as f64 / 2.0]
}

fn board_to_seen(l: &Look, bx: f64, by: f64) -> Pt {
    let (px, py) = ((bx - l.nx as f64 / 2.0) * l.square, (by - l.ny as f64 / 2.0) * l.square);
    let a = l.angle_deg.to_radians();
    let (c, s) = (a.cos(), a.sin());
    let (ux, uy) = (c * px - s * py + l.at.0 * l.w as f64, s * px + c * py + l.at.1 * l.h as f64);
    let half = l.h as f64 / 2.0;
    let (cx, cy) = (l.w as f64 * 0.5, l.h as f64 * 0.5);
    let (vx, vy) = ((ux - cx) / half, (uy - cy) / half);
    let f = 1.0 + l.barrel * (vx * vx + vy * vy);
    [vx * f * half + cx, vy * f * half + cy]
}

/// The picture and the true inner corners (cols = nx - 1 along the long side first, row by row) in the order the finder promises
/// only when the board is not turned: the tests compare as sets.
pub fn draw(l: &Look) -> (Image, Vec<Pt>) {
    let ox = offsets(l.nx, l.jitter, l.seed);
    let oy = offsets(l.ny, l.jitter, l.seed ^ 0x5555);
    let ss = 3;
    let img = Image::gray_from_fn(l.w, l.h, |px, py| {
        let mut acc = 0.0;
        for sy in 0..ss {
            for sx in 0..ss {
                let (x, y) = (px as f64 + (sx as f64 + 0.5) / ss as f64, py as f64 + (sy as f64 + 0.5) / ss as f64);
                let [mut bx, mut by] = seen_to_board(l, x, y);
                if l.ragged > 0.0 {
                    // wander of the border, constant over about 5 pixels and different for the two directions
                    bx += l.ragged * (hash2((x / 5.0) as i64, (y / 5.0) as i64 + 91) - 0.5) * 2.0;
                    by += l.ragged * (hash2((x / 5.0) as i64 + 57, (y / 5.0) as i64) - 0.5) * 2.0;
                }
                let wood = 176.0 + 14.0 * ((x * 0.043 + y * 0.011).sin() + (x * 0.007 - y * 0.05).sin());
                let v = match (cell(&ox, bx), cell(&oy, by)) {
                    (Some(i), Some(j)) => {
                        let grain = l.noise * (hash2((x * 1.7) as i64, (y * 1.7) as i64) - 0.5) * 2.0;
                        if (i + j) % 2 == 0 {
                            28.0 + grain.abs() * 1.5 + l.washed * i as f64 / l.nx as f64
                        } else if l.grey_last_row && j == l.ny - 1 {
                            152.0 + grain
                        } else {
                            238.0 + grain * 0.3 - l.washed * 0.6 * j as f64 / l.ny as f64
                        }
                    }
                    _ => {
                        if bx > -l.margin && by > -l.margin && bx < l.nx as f64 + l.margin && by < l.ny as f64 + l.margin {
                            240.0
                        } else {
                            wood
                        }
                    }
                };
                acc += v;
            }
        }
        (acc / (ss * ss) as f64).round() as u8
    });
    let mut truth = Vec::new();
    for j in 1..l.ny {
        for i in 1..l.nx {
            truth.push(board_to_seen(l, i as f64 + ox[i], j as f64 + oy[j]));
        }
    }
    (img, truth)
}

/// Every true corner has a found point within `tol` pixels (as sets, order ignored).
pub fn same_set(found: &[Pt], truth: &[Pt], tol: f64) -> bool {
    found.len() == truth.len() && truth.iter().all(|t| found.iter().any(|f| (f[0] - t[0]).hypot(f[1] - t[1]) < tol))
}

fn spec(c: usize, r: usize) -> BoardSpec {
    BoardSpec { cols: c, rows: r, square_m: 0.025 }
}

fn cases() -> Vec<(String, Look)> {
    let mut v = Vec::new();
    // 1920 x 1080 eye: big squares, and the same board small (about 650 px wide picture)
    for (w, h, sq, name) in [(1920usize, 1080usize, 80.0, "1080p"), (650, 366, 27.0, "650px"), (650, 366, 20.0, "650px-small")] {
        for angle in [0.0, 12.0, 25.0, -25.0] {
            for barrel in [0.0, 0.12] {
                let mut l = Look::new(w, h, 10, 7, sq);
                l.angle_deg = angle;
                l.barrel = barrel;
                v.push((format!("{name} angle {angle} barrel {barrel}"), l));
            }
        }
    }
    v
}

#[test]
fn a_clean_ten_by_seven_board_is_found_at_every_scale_turn_and_barrel() {
    let mut missed = Vec::new();
    for (name, l) in cases() {
        let (img, truth) = draw(&l);
        match find_corners(&img, &spec(9, 6)) {
            Some(f) if same_set(&f, &truth, 2.0) => {}
            other => missed.push(format!("{name}: {}", other.map(|f| format!("wrong points ({})", f.len())).unwrap_or("not found".into()))),
        }
    }
    assert!(missed.is_empty(), "missed:\n{}", missed.join("\n"));
}

#[test]
fn a_hand_drawn_board_with_uneven_squares_is_found() {
    let mut missed = Vec::new();
    for (name, mut l) in cases() {
        l.jitter = 0.08;
        let (img, truth) = draw(&l);
        match find_corners(&img, &spec(9, 6)) {
            Some(f) if same_set(&f, &truth, 2.5) => {}
            _ => missed.push(name),
        }
    }
    assert!(missed.is_empty(), "missed: {missed:?}");
}

#[test]
fn a_board_on_white_paper_with_a_margin_is_found() {
    let mut missed = Vec::new();
    for (name, mut l) in cases() {
        l.margin = 0.6;
        l.jitter = 0.05;
        let (img, truth) = draw(&l);
        match find_corners(&img, &spec(9, 6)) {
            Some(f) if same_set(&f, &truth, 2.5) => {}
            _ => missed.push(name),
        }
    }
    assert!(missed.is_empty(), "missed: {missed:?}");
}

#[test]
fn a_board_whose_last_row_of_white_squares_is_grey_and_whose_dark_squares_are_marker_texture_is_found() {
    let mut missed = Vec::new();
    for (name, mut l) in cases() {
        l.grey_last_row = true;
        l.noise = 14.0;
        l.jitter = 0.06;
        let (img, truth) = draw(&l);
        match find_corners(&img, &spec(9, 6)) {
            Some(f) if same_set(&f, &truth, 2.5) => {}
            _ => missed.push(name),
        }
    }
    assert!(missed.is_empty(), "missed: {missed:?}");
}

/// Local check on a real picture that must never be committed: PGM (P5) file named by IYAKKI_REAL_PGM.
#[test]
#[ignore]
fn the_real_lenovo_picture_is_found() {
    let path = std::env::var("IYAKKI_REAL_PGM").expect("IYAKKI_REAL_PGM");
    let b = std::fs::read(path).unwrap();
    let mut it = b.splitn(4, |&c| c == b'\n');
    let _ = it.next();
    let dims = String::from_utf8(it.next().unwrap().to_vec()).unwrap();
    let _max = it.next();
    let data = it.next().unwrap();
    let mut d = dims.split_whitespace().map(|x| x.parse::<usize>().unwrap());
    let (w, h) = (d.next().unwrap(), d.next().unwrap());
    let img = Image { w, h, channels: 1, data: data.to_vec() };
    let f = find_corners(&img, &spec(9, 6));
    assert!(f.is_some(), "real picture: not found with 9 x 6");
    let a = find_board_auto(&img, 0.025).expect("real picture: auto not found");
    assert_eq!((a.spec.cols, a.spec.rows), (9, 6), "{}", a.sentence());
    assert_eq!(a.corners, f.unwrap());
}


fn auto_cases() -> Vec<(String, Look)> {
    let mut v = Vec::new();
    // (squares across, squares down) the person might draw or print; all with cols + rows (inner corners) odd
    for (nx, ny) in [(10usize, 7usize), (8, 5), (12, 7), (9, 6), (11, 8), (7, 4), (14, 9)] {
        for (w, h, name) in [(1920usize, 1080usize, "1080p"), (650, 366, "650px")] {
            let a = 25f64.to_radians();
            let (nxf, nyf) = (nx as f64, ny as f64);
            // the board fits the picture at every turn up to 25 degrees
            let sq = 0.9 * (h as f64 / (nxf * a.sin() + nyf * a.cos())).min(w as f64 / (nxf * a.cos() + nyf * a.sin()));
            for angle in [0.0, 17.0, -25.0] {
                let mut l = Look::new(w, h, nx, ny, sq);
                l.angle_deg = angle;
                l.barrel = 0.1;
                l.jitter = 0.05;
                l.noise = 10.0;
                v.push((format!("{nx}x{ny} squares {name} angle {angle}"), l));
            }
        }
    }
    v
}

#[test]
fn the_grid_size_is_found_without_being_told_for_every_plausible_board() {
    let mut bad = Vec::new();
    for (name, l) in auto_cases() {
        let (img, truth) = draw(&l);
        match find_board_auto(&img, 0.025) {
            Ok(f) if (f.spec.cols, f.spec.rows) == (l.nx.max(l.ny) - 1, l.nx.min(l.ny) - 1) && same_set(&f.corners, &truth, 2.5) => {
                assert_eq!(f.spec.square_m, 0.025);
            }
            other => bad.push(format!("{name}: {:?}", other.map(|f| (f.spec.cols, f.spec.rows)))),
        }
    }
    assert!(bad.is_empty(), "bad:\n{}", bad.join("\n"));
}

#[test]
fn the_size_seen_is_said_in_squares() {
    let l = Look::new(650, 366, 10, 7, 27.0);
    let (img, _) = draw(&l);
    assert_eq!(find_board_auto(&img, 0.025).unwrap().sentence(), "board seen: 10 x 7 squares");
}

#[test]
fn a_tall_board_is_reported_long_side_first() {
    let mut l = Look::new(650, 366, 7, 10, 25.0);
    l.angle_deg = 3.0;
    let (img, _) = draw(&l);
    let f = find_board_auto(&img, 0.025).expect("not found");
    assert_eq!((f.spec.cols, f.spec.rows), (9, 6));
}

#[test]
fn a_board_with_a_white_margin_and_grey_last_row_is_found_without_being_told() {
    let mut l = Look::new(650, 366, 10, 7, 26.0);
    l.margin = 0.5;
    l.grey_last_row = true;
    l.noise = 12.0;
    l.jitter = 0.06;
    l.angle_deg = 8.0;
    let (img, truth) = draw(&l);
    let f = find_board_auto(&img, 0.025).expect("not found");
    assert_eq!((f.spec.cols, f.spec.rows), (9, 6));
    assert!(same_set(&f.corners, &truth, 2.5));
}

#[test]
fn a_board_that_looks_the_same_after_a_half_turn_is_refused_with_the_size_it_was_seen_at() {
    // 11 x 7 squares: 10 x 6 inner corners, the sum is even
    let l = Look::new(650, 366, 11, 7, 25.0);
    let (img, _) = draw(&l);
    let e = find_board_auto(&img, 0.025).unwrap_err();
    assert_eq!(e, AutoError::Ambiguous(BoardSpec { cols: 10, rows: 6, square_m: 0.025 }));
    let s = e.sentence();
    assert!(s.contains("looks the same turned by a half turn") && s.contains("cover one row"), "{s}");
}

#[test]
fn nothing_is_found_in_a_blank_wood_noise_or_a_board_that_is_too_small() {
    let wood = Image::gray_from_fn(650, 366, |x, y| (176.0 + 14.0 * ((x as f64 * 0.043).sin() + (y as f64 * 0.05).sin())) as u8);
    assert_eq!(find_board_auto(&wood, 0.025), Err(AutoError::NotFound));
    let noise = Image::gray_from_fn(650, 366, |x, y| (hash2(x as i64, y as i64) * 255.0) as u8);
    assert_eq!(find_board_auto(&noise, 0.025), Err(AutoError::NotFound));
    // 3 x 3 squares: two inner corners across, not a board of a plausible size
    let (small, _) = draw(&Look::new(650, 366, 3, 3, 40.0));
    assert_eq!(find_board_auto(&small, 0.025), Err(AutoError::NotFound));
}

#[test]
fn a_board_cut_by_the_edge_of_the_picture_is_not_taken_for_a_smaller_board() {
    // 12 x 7 squares of 60 px in a 650 px wide picture: the right part of the board is outside
    let mut l = Look::new(650, 366, 12, 7, 60.0);
    l.at = (0.78, 0.5);
    let (img, _) = draw(&l);
    assert_eq!(find_board_auto(&img, 0.025), Err(AutoError::NotFound));
}

#[test]
fn ragged_hand_drawn_edges_and_a_washed_out_side_keep_every_corner() {
    let mut missed = Vec::new();
    for (name, mut l) in cases() {
        l.ragged = 0.02;
        l.washed = 95.0;
        l.noise = 8.0;
        l.jitter = 0.05;
        let (img, truth) = draw(&l);
        match (find_corners(&img, &spec(9, 6)), find_board_auto(&img, 0.025)) {
            (Some(f), Ok(a)) if same_set(&f, &truth, 6.0) && same_set(&a.corners, &truth, 6.0) && (a.spec.cols, a.spec.rows) == (9, 6) => {}
            (f, a) => missed.push(format!("{name}: fixed {} auto {:?}", f.is_some(), a.map(|a| (a.spec.cols, a.spec.rows)))),
        }
    }
    assert!(missed.is_empty(), "missed: {missed:?}");
}
