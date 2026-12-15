//! Scroll detection for the picture codec (`pixelcodec`, tile type `T_COPY`, capability `picture.copy`): when a page scrolls, the new picture
//! is the old one moved up or down by a few rows plus a thin strip of new content. Coding every tile again costs the whole picture per step;
//! this finds the move so the stream can say "copy this rectangle from there" (11 bytes) and code only the strip.
//!
//! Pure functions over two RGBA pictures of one size, no clock, no allocation beyond hashes. Per band of `BAND` columns (one tile column) the
//! rows of the new picture are looked up in the old one; the shift that most rows agree on wins, and each run of rows that really equals the old
//! picture shifted (compared byte for byte, never by hash alone) becomes a [`Copy`]. Static parts (a title bar, a side column) are untouched
//! because their rows equal the old ones in place and are never part of a run.

use std::collections::HashMap;

/// Columns per band: one tile column of the codec.
pub const BAND: usize = 64;
/// The largest rectangle one copy record can name (the tile header has one byte for each side).
pub const MAX_SIDE: usize = 255;
/// Shortest run of rows worth a record.
const MIN_RUN: usize = 8;
/// Fewest changed rows that a move must explain.
const MIN_VOTES: usize = 8;

/// `w` by `h` pixels of the NEW picture at (`x`, `y`) equal the OLD picture's pixels at (`x`, `y + dy`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Copy {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
    pub dy: i32,
}

fn row_hash(px: &[u8]) -> u64 {
    // FNV-1a over 8-byte words; speed matters (every picture is hashed), quality only has to avoid accidents: matches are verified byte for byte
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut chunks = px.chunks_exact(8);
    for c in &mut chunks {
        h ^= u64::from_le_bytes(c.try_into().expect("8 bytes"));
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
        h ^= h >> 29;
    }
    for b in chunks.remainder() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// The copies that turn `old` into `new` (RGBA, `sw` by `sh`, alpha ignored), at most one shift per band. `src_ok(x, y, w, h)` says whether
/// the client holds EXACTLY the old pixels of that rectangle (a lossy tile does not); a copy from a place where it does not is not made.
/// Copies of one band come in the order the decoder must apply them (top to bottom for a move up, bottom to top for a move down), so that a
/// copy never reads rows an earlier copy of the same message already overwrote.
pub fn find(old: &[u8], new: &[u8], sw: usize, sh: usize, src_ok: &dyn Fn(usize, usize, usize, usize) -> bool) -> Vec<Copy> {
    let mut out = Vec::new();
    if old.len() != new.len() || old.len() != sw * sh * 4 || sh < 2 * MIN_RUN {
        return out;
    }
    let max_d = (sh / 2).min(1024) as i64;
    let mut x0 = 0;
    while x0 < sw {
        let w = BAND.min(sw - x0);
        band(old, new, sw, sh, x0, w, max_d, src_ok, &mut out);
        x0 += BAND;
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn band(old: &[u8], new: &[u8], sw: usize, sh: usize, x0: usize, w: usize, max_d: i64, src_ok: &dyn Fn(usize, usize, usize, usize) -> bool, out: &mut Vec<Copy>) {
    // the bytes of row `y` of this band (the pictures have one size, so the range is the same in both)
    let slice = |_: &[u8], y: usize| -> std::ops::Range<usize> {
        let a = (y * sw + x0) * 4;
        a..a + w * 4
    };
    let hp: Vec<u64> = (0..sh).map(|y| row_hash(&old[slice(old, y)])).collect();
    let hn: Vec<u64> = (0..sh).map(|y| row_hash(&new[slice(new, y)])).collect();
    let changed: Vec<bool> = (0..sh).map(|y| hp[y] != hn[y] || old[slice(old, y)] != new[slice(new, y)]).collect();
    let n_changed = changed.iter().filter(|c| **c).count();
    if n_changed < MIN_VOTES {
        return;
    }
    // how often each row value occurs: a row that is the same all over the band (blank lines) says nothing about a move
    let mut seen_old: HashMap<u64, Vec<usize>> = HashMap::new();
    for (y, h) in hp.iter().enumerate() {
        seen_old.entry(*h).or_default().push(y);
    }
    let mut count_new: HashMap<u64, usize> = HashMap::new();
    for h in &hn {
        *count_new.entry(*h).or_default() += 1;
    }
    let mut votes: HashMap<i64, usize> = HashMap::new();
    for y in 0..sh {
        if !changed[y] || count_new[&hn[y]] > 3 {
            continue;
        }
        if let Some(rows) = seen_old.get(&hn[y]) {
            if rows.len() > 3 {
                continue;
            }
            for &yo in rows {
                let d = yo as i64 - y as i64;
                if d != 0 && d.abs() <= max_d {
                    *votes.entry(d).or_default() += 1;
                }
            }
        }
    }
    let Some((&d, &best)) = votes.iter().max_by_key(|(d, v)| (**v, -d.abs())) else { return };
    if best < MIN_VOTES || best * 4 < n_changed {
        return;
    }
    // rows of the new picture that equal the old picture's row `y + d`
    let eq: Vec<bool> = (0..sh)
        .map(|y| {
            let ys = y as i64 + d;
            ys >= 0 && (ys as usize) < sh && hn[y] == hp[ys as usize] && new[slice(new, y)] == old[slice(old, ys as usize)]
        })
        .collect();
    let mut runs: Vec<(usize, usize)> = Vec::new(); // (first row, rows)
    let mut y = 0;
    while y < sh {
        if !eq[y] {
            y += 1;
            continue;
        }
        let start = y;
        while y < sh && eq[y] {
            y += 1;
        }
        let rows = y - start;
        let useful = (start..y).filter(|r| changed[*r]).count();
        if rows >= MIN_RUN && useful >= MIN_RUN / 2 {
            runs.push((start, rows));
        }
    }
    // pieces of at most MAX_SIDE rows, in the order the decoder applies them
    let mut pieces: Vec<Copy> = Vec::new();
    for (start, rows) in runs {
        let mut r = 0;
        while r < rows {
            let h = MAX_SIDE.min(rows - r);
            let ys = (start as i64 + r as i64 + d) as usize;
            if src_ok(x0, ys, w, h) {
                pieces.push(Copy { x: x0, y: start + r, w, h, dy: d as i32 });
            }
            r += h;
        }
    }
    if d > 0 {
        pieces.sort_by_key(|c| c.y);
    } else {
        pieces.sort_by_key(|c| std::cmp::Reverse(c.y));
    }
    out.extend(pieces);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(w: usize, h: usize, scroll: usize) -> Vec<u8> {
        // unique rows (so a move can be found), a static 20-row title bar, a static 16-column side
        let mut v = vec![255u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let o = (y * w + x) * 4;
                let c = if y < 20 {
                    [30, 30, 60]
                } else if x < 16 {
                    [0, 90, 160]
                } else {
                    let cy = y - 20 + scroll;
                    let k = (cy * 2654435761 ^ x * 40503) as u32;
                    if k % 5 < 2 { [(k >> 8) as u8, (k >> 16) as u8, 40] } else { [255, 255, 255] }
                };
                v[o..o + 3].copy_from_slice(&c);
            }
        }
        v
    }

    /// What a decoder does with the copies (same order, memmove rows).
    fn apply(canvas: &mut [u8], sw: usize, cs: &[Copy]) {
        for c in cs {
            let rows: Vec<usize> = if c.dy > 0 { (0..c.h).collect() } else { (0..c.h).rev().collect() };
            for r in rows {
                let (d, s) = (((c.y + r) * sw + c.x) * 4, (((c.y + r) as i64 + c.dy as i64) as usize * sw + c.x) * 4);
                canvas.copy_within(s..s + c.w * 4, d);
            }
        }
    }

    #[test]
    fn a_scroll_up_is_found_in_every_band_and_the_copies_rebuild_all_but_the_new_strip() {
        let (w, h) = (192, 300);
        let old = page(w, h, 0);
        let new = page(w, h, 24);
        let cs = find(&old, &new, w, h, &|_, _, _, _| true);
        assert!(!cs.is_empty());
        assert!(cs.iter().all(|c| c.dy == 24 && c.w <= BAND && c.h <= MAX_SIDE), "{cs:?}");
        let bands: std::collections::BTreeSet<usize> = cs.iter().map(|c| c.x).collect();
        assert_eq!(bands.len(), 3, "every band moved");
        let mut got = old.clone();
        apply(&mut got, w, &cs);
        // every row is right except the strip at the bottom that the tiles still have to code
        for y in 0..h {
            if got[y * w * 4..(y + 1) * w * 4] != new[y * w * 4..(y + 1) * w * 4] {
                assert!(y >= h - 24, "row {y} is wrong but is not in the strip");
            }
        }
    }

    #[test]
    fn a_scroll_down_applies_bottom_to_top_and_gives_the_same_rows() {
        let (w, h) = (128, 260);
        let old = page(w, h, 100);
        let new = page(w, h, 70);
        let cs = find(&old, &new, w, h, &|_, _, _, _| true);
        assert!(cs.iter().all(|c| c.dy == -30));
        for b in cs.windows(2).filter(|p| p[0].x == p[1].x) {
            assert!(b[0].y > b[1].y, "bottom to top");
        }
        let mut got = old.clone();
        apply(&mut got, w, &cs);
        for c in &cs {
            for r in 0..c.h {
                let y = c.y + r;
                assert_eq!(got[(y * w + c.x) * 4..(y * w + c.x + c.w) * 4], new[(y * w + c.x) * 4..(y * w + c.x + c.w) * 4], "row {y}");
            }
        }
    }

    #[test]
    fn nothing_moved_or_a_small_edit_gives_no_copy() {
        let (w, h) = (128, 200);
        let old = page(w, h, 0);
        assert!(find(&old, &old, w, h, &|_, _, _, _| true).is_empty());
        let mut new = old.clone();
        for y in 100..104 {
            new[(y * w + 70) * 4] ^= 0xff;
        }
        assert!(find(&old, &new, w, h, &|_, _, _, _| true).is_empty(), "four changed rows are a caret, not a scroll");
    }

    #[test]
    fn a_source_the_client_holds_lossily_is_never_copied() {
        let (w, h) = (128, 300);
        let (old, new) = (page(w, h, 0), page(w, h, 16));
        assert!(!find(&old, &new, w, h, &|_, _, _, _| true).is_empty());
        assert!(find(&old, &new, w, h, &|_, _, _, _| false).is_empty());
    }

    #[test]
    fn blank_rows_alone_do_not_make_a_move() {
        // a white page where a few rows changed: the blank rows all look the same and must not vote
        let (w, h) = (64, 200);
        let old = vec![255u8; w * h * 4];
        let mut new = old.clone();
        for y in 50..70 {
            new[(y * w) * 4] = 0;
        }
        assert!(find(&old, &new, w, h, &|_, _, _, _| true).is_empty());
    }
}
