//! Putting loose corner points on a board's lattice, with or without being told the board's size. Points that are not part of the board
//! (a curtain, a shelf, the edge of the paper) are left out: only a full rectangle of the lattice counts.
use super::*;
use std::collections::HashMap;

/// Inner corners across (the long side) that the automatic search tries.
pub const PLAUSIBLE_LONG: std::ops::RangeInclusive<usize> = 4..=14;
/// Inner corners down (the short side) that the automatic search tries.
pub const PLAUSIBLE_SHORT: std::ops::RangeInclusive<usize> = 3..=10;

/// A board found without being told its size.
#[derive(Clone, Debug, PartialEq)]
pub struct BoardFound {
    /// inner corners across (the long side) and down, with the square size that was set
    pub spec: BoardSpec,
    /// the corners in board order (see [`find_corners`])
    pub corners: Vec<Pt>,
}

impl BoardFound {
    /// "board seen: 10 x 7 squares": squares across and down.
    pub fn sentence(&self) -> String {
        format!("board seen: {} x {} squares", self.spec.cols + 1, self.spec.rows + 1)
    }
}

/// Why [`find_board_auto`] gave nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AutoError {
    /// No board of a plausible size is fully seen.
    NotFound,
    /// A board was seen but it looks the same turned half a turn (the size found is in the spec).
    Ambiguous(BoardSpec),
}

impl AutoError {
    pub fn sentence(&self) -> String {
        match self {
            AutoError::NotFound => "no board found: hold the whole board in view of both eyes, flat and sharp, with the dark squares really dark".into(),
            AutoError::Ambiguous(spec) => FindError::Ambiguous.sentence(spec),
        }
    }
}

/// Every group of points that sit on one lattice, grown from a seed along its four nearest neighbours: lattice position -> point index.
/// A point belongs to one group only.
fn lattices(pts: &[Pt]) -> Vec<HashMap<(i32, i32), usize>> {
    let n = pts.len();
    let d2 = |p: Pt, q: Pt| (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2);
    let mut taken = vec![false; n];
    let mut out = Vec::new();
    for seed in 0..n {
        if taken[seed] {
            continue;
        }
        let mut near: Vec<usize> = (0..n).filter(|&k| k != seed).collect();
        near.sort_by(|&a, &b| d2(pts[a], pts[seed]).total_cmp(&d2(pts[b], pts[seed])));
        if near.len() < 4 {
            continue;
        }
        let vec_to = |k: usize| [pts[k][0] - pts[seed][0], pts[k][1] - pts[seed][1]];
        let v: Vec<[f64; 2]> = near[..4].iter().map(|&k| vec_to(k)).collect();
        let cosang = |a: [f64; 2], b: [f64; 2]| (a[0] * b[0] + a[1] * b[1]) / ((a[0].hypot(a[1])) * (b[0].hypot(b[1])));
        // the vector opposite to the first, and the two across
        let opp = (1..4).max_by(|&i, &j| (-cosang(v[0], v[i])).total_cmp(&(-cosang(v[0], v[j])))).unwrap();
        if -cosang(v[0], v[opp]) < 0.85 {
            continue;
        }
        let others: Vec<usize> = (1..4).filter(|&i| i != opp).collect();
        if -cosang(v[others[0]], v[others[1]]) < 0.85 || cosang(v[0], v[others[0]]).abs() > 0.6 {
            continue;
        }
        let u = v[0];
        let vv = if u[0] * v[others[0]][1] - u[1] * v[others[0]][0] > 0.0 { v[others[0]] } else { v[others[1]] };
        let mut label: Vec<Option<(i32, i32)>> = vec![None; n];
        let mut steps: Vec<([f64; 2], [f64; 2])> = vec![([0.0; 2], [0.0; 2]); n];
        label[seed] = Some((0, 0));
        steps[seed] = (u, vv);
        let mut queue = std::collections::VecDeque::from([seed]);
        while let Some(p) = queue.pop_front() {
            let (i, j) = label[p].unwrap();
            let (su, sv) = steps[p];
            for (mi, mj) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let s = if mi != 0 { [su[0] * mi as f64, su[1] * mi as f64] } else { [sv[0] * mj as f64, sv[1] * mj as f64] };
                let pred = [pts[p][0] + s[0], pts[p][1] + s[1]];
                let tol = 0.35 * s[0].hypot(s[1]);
                let Some(q) = (0..n).filter(|&k| k != p).min_by(|&a, &b| d2(pts[a], pred).total_cmp(&d2(pts[b], pred))) else { continue };
                if d2(pts[q], pred).sqrt() > tol || label[q].is_some() {
                    continue;
                }
                label[q] = Some((i + mi, j + mj));
                let moved = [(pts[q][0] - pts[p][0]) * if mi != 0 { mi as f64 } else { mj as f64 }, (pts[q][1] - pts[p][1]) * if mi != 0 { mi as f64 } else { mj as f64 }];
                steps[q] = if mi != 0 { (moved, sv) } else { (su, moved) };
                queue.push_back(q);
            }
        }
        // two points on one lattice place: neither is trusted
        let mut at: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (k, l) in label.iter().enumerate() {
            if let Some(l) = l {
                at.entry(*l).or_default().push(k);
                taken[k] = true;
            }
        }
        let group: HashMap<(i32, i32), usize> = at.into_iter().filter(|(_, v)| v.len() == 1).map(|(k, v)| (k, v[0])).collect();
        if group.len() >= 12 {
            out.push(group);
        }
    }
    out
}

/// Positions (i0, j0) of every full rectangle of `w` x `h` lattice places in the group.
fn full_rects(g: &HashMap<(i32, i32), usize>, w: usize, h: usize) -> Vec<(i32, i32)> {
    let (Some(imin), Some(imax), Some(jmin), Some(jmax)) = (g.keys().map(|k| k.0).min(), g.keys().map(|k| k.0).max(), g.keys().map(|k| k.1).min(), g.keys().map(|k| k.1).max()) else { return Vec::new() };
    let mut v = Vec::new();
    for i0 in imin..=imax - w as i32 + 1 {
        for j0 in jmin..=jmax - h as i32 + 1 {
            if (0..w as i32).all(|a| (0..h as i32).all(|b| g.contains_key(&(i0 + a, j0 + b)))) {
                v.push((i0, j0));
            }
        }
    }
    v
}

/// The rectangle as `grid[a][b]`, a along `cols`, b along `rows`.
fn take_rect(pts: &[Pt], g: &HashMap<(i32, i32), usize>, at: (i32, i32), (w, h): (usize, usize), (cols, rows): (usize, usize)) -> Vec<Vec<Pt>> {
    let swapped = (w, h) != (cols, rows);
    let mut grid = vec![vec![[0.0; 2]; rows]; cols];
    for a in 0..w {
        for b in 0..h {
            let k = g[&(at.0 + a as i32, at.1 + b as i32)];
            if swapped {
                grid[b][a] = pts[k];
            } else {
                grid[a][b] = pts[k];
            }
        }
    }
    grid
}

/// Puts unordered corners on a `cols` x `rows` lattice. Returns the lattice as `grid[a][b]` (a along `cols`, b along `rows`) in some
/// orientation, or `None`. Corners that are not part of that rectangle are ignored.
pub(super) fn assemble(pts: &[Pt], cols: usize, rows: usize) -> Option<Vec<Vec<Pt>>> {
    for g in lattices(pts) {
        for dims in [(cols, rows), (rows, cols)] {
            if let Some(&at) = full_rects(&g, dims.0, dims.1).first() {
                return Some(take_rect(pts, &g, at, dims, (cols, rows)));
            }
        }
    }
    None
}

/// The biggest full rectangle of a lattice group whose sides are plausible, long side first: (cols, rows, grid). It must hold nearly all
/// of the group, so a few stray points beside a board do not matter but half a board is not taken for a small one.
fn biggest_board(pts: &[Pt], g: &HashMap<(i32, i32), usize>) -> Option<(usize, usize, Vec<Vec<Pt>>)> {
    let mut best: Option<(usize, usize, usize, (i32, i32), (usize, usize))> = None;
    for long in PLAUSIBLE_LONG {
        for short in PLAUSIBLE_SHORT {
            if short > long {
                continue;
            }
            for dims in [(long, short), (short, long)] {
                if let Some(&at) = full_rects(g, dims.0, dims.1).first() {
                    if best.map(|b| long * short > b.0 * b.1).unwrap_or(true) {
                        best = Some((long, short, 0, at, dims));
                    }
                }
            }
        }
    }
    let (long, short, _, at, dims) = best?;
    if (long * short) as f64 / (g.len() as f64) < 0.8 {
        return None;
    }
    Some((long, short, take_rect(pts, g, at, dims, (long, short))))
}

/// The cells of a grid alternate: the mean brightness of the cell centres falls in two classes, by (i + j) parity, apart from each other.
pub(super) fn cells_alternate(blur: &[f32], w: usize, h: usize, grid: &[Vec<Pt>]) -> bool {
    let (cols, rows) = (grid.len(), grid[0].len());
    let (mut even, mut odd) = (Vec::new(), Vec::new());
    for i in 0..cols - 1 {
        for j in 0..rows - 1 {
            let c = [(grid[i][j][0] + grid[i + 1][j][0] + grid[i][j + 1][0] + grid[i + 1][j + 1][0]) / 4.0, (grid[i][j][1] + grid[i + 1][j][1] + grid[i][j + 1][1] + grid[i + 1][j + 1][1]) / 4.0];
            let v = bilinear(blur, w, h, c[0], c[1]);
            if (i + j) % 2 == 0 {
                even.push(v);
            } else {
                odd.push(v);
            }
        }
    }
    let med = |v: &mut Vec<f32>| {
        v.sort_by(|a, b| a.total_cmp(b));
        v[v.len() / 2]
    };
    let (me, mo) = (med(&mut even.clone()), med(&mut odd.clone()));
    if (me - mo).abs() < 30.0 {
        return false;
    }
    let mid = (me + mo) / 2.0;
    let right = |v: &[f32], m: f32| v.iter().filter(|&&x| (x > mid) == (m > mid)).count();
    (right(&even, me) + right(&odd, mo)) as f64 >= 0.85 * (even.len() + odd.len()) as f64
}

/// Finds a board without being told its size: tries every plausible number of inner corners (4 to 14 across, 3 to 10 down, long side
/// first) and takes the biggest that fits the corners found. The square size is the fixed one given.
pub fn find_board_auto(img: &Image, square_m: f64) -> Result<BoardFound, AutoError> {
    let Some(c) = corner_candidates(img) else { return Err(AutoError::NotFound) };
    let mut best: Option<(usize, usize, Vec<Vec<Pt>>)> = None;
    for g in lattices(&c.pts) {
        let Some((cols, rows, grid)) = biggest_board(&c.pts, &g) else { continue };
        if !cells_alternate(&c.blur, c.w, c.h, &grid) {
            continue;
        }
        if best.as_ref().map(|b| cols * rows > b.0 * b.1).unwrap_or(true) {
            best = Some((cols, rows, grid));
        }
    }
    let Some((cols, rows, grid)) = best else { return Err(AutoError::NotFound) };
    // the board's own outer corners, one square outside the outermost inner corners, are inside the picture: a board cut by the edge
    // shows a smaller full rectangle that is not the board
    let ext = |a: Pt, b: Pt| [2.0 * a[0] - b[0], 2.0 * a[1] - b[1]];
    let (pad, margin) = (PAD as f64, 3.0);
    let outer = [ext(grid[0][0], grid[1][1]), ext(grid[cols - 1][0], grid[cols - 2][1]), ext(grid[0][rows - 1], grid[1][rows - 2]), ext(grid[cols - 1][rows - 1], grid[cols - 2][rows - 2])];
    if outer.iter().any(|p| p[0] < pad - margin || p[1] < pad - margin || p[0] > c.w as f64 - pad + margin || p[1] > c.h as f64 - pad + margin) {
        return Err(AutoError::NotFound);
    }
    let spec = BoardSpec { cols, rows, square_m };
    if spec.is_ambiguous() {
        return Err(AutoError::Ambiguous(spec));
    }
    let found = orient(&c.blur, c.w, c.h, grid, &spec).ok_or(AutoError::NotFound)?;
    let corners = c.unpad(found).ok_or(AutoError::NotFound)?;
    Ok(BoardFound { spec, corners })
}
