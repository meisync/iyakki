//! The visual order of one line of a [`crate::multiline::MultiLine`] that holds right-to-left letters (F-SDK-7801, 2026-12-02), so the caret, the
//! selection, a press and the arrows go by what the person SEES. The canvas already draws a string in its visual order (the shaper runs the Unicode
//! bidirectional algorithm); this module computes the same order from the characters so the box can find where each character is. In-house, no
//! dependency; a deliberate subset of the algorithm (UAX 9):
//!
//! * the unit is a cluster (a letter with its marks), as for the caret;
//! * the base direction is the first strong letter of the line; Hebrew, Syriac, Arabic, Thaana and the presentation forms are right to left, any
//!   other letter is left to right, a digit is a number (read left to right, level 2 inside a right-to-left line), everything else is neutral;
//! * a neutral between two letters of one direction takes it, otherwise the direction of the embedding it stands in;
//! * (F-SDK-7801, lane W6-1) the explicit marks are read: LRM and RLM are strong letters of their direction; LRE, RLE, LRO, RLO and PDF open and close
//!   embeddings and overrides, LRI, RLI, FSI and PDI open and close isolates (an isolate's letters do not decide a neutral outside it, and its
//!   first strong letter decides an FSI); the depth is capped, an end that never comes is closed by the end of the line and an end with nothing
//!   open is ignored. Each mark is a slot of its own at the level of what it opens or closes;
//! * then the usual reversal of runs from the highest level down.
//!
//! A line with no right-to-left letter gets `None` and the box keeps its old code path exactly. To remove: this file, its `mod` line in lib.rs and
//! the lines marked F-SDK-7801 (visual) in multiline.rs.

use crate::multiline::cluster_after;

/// The class of a character for the order.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    L,
    R,
    Number,
    Neutral,
}

/// F-SDK-7801 (W6-1): an explicit direction control.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ctl {
    /// LRE, RLE (`over` false) or LRO, RLO (`over` true): `rtl` is the direction.
    Embed { rtl: bool, over: bool },
    /// LRI, RLI (`Some`) or FSI (`None`: the first strong letter inside decides).
    Isolate(Option<bool>),
    /// PDF.
    EndEmbed,
    /// PDI.
    EndIsolate,
}

fn ctl(c: char) -> Option<Ctl> {
    Some(match c as u32 {
        0x202A => Ctl::Embed { rtl: false, over: false },
        0x202B => Ctl::Embed { rtl: true, over: false },
        0x202D => Ctl::Embed { rtl: false, over: true },
        0x202E => Ctl::Embed { rtl: true, over: true },
        0x202C => Ctl::EndEmbed,
        0x2066 => Ctl::Isolate(Some(false)),
        0x2067 => Ctl::Isolate(Some(true)),
        0x2068 => Ctl::Isolate(None),
        0x2069 => Ctl::EndIsolate,
        _ => return None,
    })
}

/// The deepest embedding level kept (the standard's own limit); a start past it is read but opens nothing.
const MAX_LEVEL: u8 = 125;
/// The most embeddings and isolates open at once (a hostile pile of starts costs nothing more than this).
const MAX_OPEN: usize = 60;

fn class(c: char) -> Class {
    let u = c as u32;
    // F-SDK-7801 (W6-1): the marks that are letters of a direction
    if u == 0x200E {
        return Class::L;
    }
    if u == 0x200F || u == 0x061C {
        return Class::R;
    }
    if matches!(u, 0x0590..=0x08FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF) {
        // the Arabic-Indic digits are numbers, the marks are taken with their letter by the cluster
        return if matches!(u, 0x0660..=0x0669 | 0x06F0..=0x06F9) { Class::Number } else { Class::R };
    }
    if c.is_ascii_digit() {
        Class::Number
    } else if c.is_alphabetic() {
        Class::L
    } else {
        Class::Neutral
    }
}

/// One line in its visual order.
#[derive(Clone, Debug)]
pub(crate) struct Visual {
    /// Each cluster as (first char, one past its last char), in logical order.
    pub clusters: Vec<(usize, usize)>,
    /// The embedding level of each cluster (odd: right to left).
    pub level: Vec<u8>,
    /// The cluster at each visual slot, left to right.
    pub order: Vec<usize>,
    /// The left edge of each visual slot, and one more: the right edge of the line (`order.len() + 1` numbers).
    pub edge: Vec<f32>,
    /// F-SDK-7801 (W6-1): the paragraph runs from the right (the first strong letter is right to left); the box aligns such a line to its right edge.
    pub rtl_base: bool,
}

/// The visual order of `chars[s..e]`, or `None` when the line has no right-to-left letter or mark (so the old code path stays as it was). `width_of`
/// is the width of one character.
pub(crate) fn visual(chars: &[char], s: usize, e: usize, width_of: &dyn Fn(char) -> f32) -> Option<Visual> {
    let e = e.min(chars.len());
    if s >= e || !chars[s..e].iter().any(|&c| class(c) == Class::R || matches!(ctl(c), Some(Ctl::Embed { rtl: true, .. } | Ctl::Isolate(Some(true) | None)))) {
        return None;
    }
    let mut clusters = Vec::new();
    let mut i = s;
    while i < e {
        let j = cluster_after(&chars[..e], i).max(i + 1);
        clusters.push((i, j));
        i = j;
    }
    let n = clusters.len();
    let ctls: Vec<Option<Ctl>> = clusters.iter().map(|&(a, _)| ctl(chars[a])).collect();
    let cls: Vec<Class> = clusters.iter().map(|&(a, _)| class(chars[a])).collect();
    // the matching end of each isolate start (or the end of the line): what an isolate holds is skipped by the paragraph direction and an FSI
    let close = isolate_ends(&ctls);
    // the first strong letter of `from..to` that is not inside an isolate: the paragraph's direction (P2) and an FSI's (X5c)
    let first_strong = |from: usize, to: usize| -> Option<bool> {
        let mut k = from;
        while k < to {
            if matches!(ctls[k], Some(Ctl::Isolate(_))) {
                k = close[k] + 1;
                continue;
            }
            match cls[k] {
                Class::R if ctls[k].is_none() => return Some(true),
                Class::L if ctls[k].is_none() => return Some(false),
                _ => {}
            }
            k += 1;
        }
        None
    };
    let base_rtl = first_strong(0, n).unwrap_or(false);
    // pass 1: the embedding level of each cluster, whether an override holds it, and how many isolates are open round it
    let mut stack: Vec<(u8, Option<bool>, bool)> = vec![(u8::from(base_rtl), None, false)];
    let mut emb = vec![0u8; n];
    let mut over: Vec<Option<bool>> = vec![None; n];
    let mut depth = vec![0usize; n];
    let mut open_iso = 0usize;
    for k in 0..n {
        let top = *stack.last().expect("the paragraph level is never popped");
        let next_level = |rtl: bool, len: usize| -> Option<u8> {
            let l = if rtl { (top.0 + 1) | 1 } else { (top.0 + 2) & !1 };
            (l <= MAX_LEVEL && len < MAX_OPEN).then_some(l)
        };
        match ctls[k] {
            Some(Ctl::Embed { rtl, over: ov }) => {
                if let Some(l) = next_level(rtl, stack.len()) {
                    stack.push((l, ov.then_some(rtl), false));
                }
                emb[k] = stack.last().expect("non-empty").0;
                depth[k] = open_iso;
            }
            Some(Ctl::Isolate(d)) => {
                emb[k] = top.0;
                over[k] = top.1;
                depth[k] = open_iso;
                let rtl = d.or_else(|| first_strong(k + 1, close[k])).unwrap_or(false);
                if let Some(l) = next_level(rtl, stack.len()) {
                    stack.push((l, None, true));
                    open_iso += 1;
                }
            }
            Some(Ctl::EndEmbed) => {
                emb[k] = top.0;
                depth[k] = open_iso;
                if !top.2 && stack.len() > 1 {
                    stack.pop();
                }
            }
            Some(Ctl::EndIsolate) => {
                if open_iso > 0 {
                    while stack.len() > 1 && !stack.last().expect("non-empty").2 {
                        stack.pop();
                    }
                    if stack.len() > 1 {
                        stack.pop();
                        open_iso -= 1;
                    }
                }
                let t = *stack.last().expect("non-empty");
                emb[k] = t.0;
                over[k] = t.1;
                depth[k] = open_iso;
            }
            None => {
                emb[k] = top.0;
                over[k] = top.1;
                depth[k] = open_iso;
            }
        }
    }
    // pass 2: the direction of every cluster: a number reads as left to right; a neutral takes the direction of the letters around it (in its own
    // isolate level) when they agree, else that of its embedding; an override forces its own
    let strong = |c: Class| match c {
        Class::R => Some(true),
        Class::Neutral => None,
        _ => Some(false),
    };
    let mut level = vec![0u8; n];
    for k in 0..n {
        let e_rtl = emb[k] % 2 == 1;
        if ctls[k].is_some() {
            level[k] = emb[k];
            continue;
        }
        let number = cls[k] == Class::Number;
        let rtl = match over[k].or_else(|| strong(cls[k])) {
            Some(d) => d,
            None => {
                let prev = (0..k).rev().take_while(|&j| depth[j] >= depth[k]).find(|&j| depth[j] == depth[k] && ctls[j].is_none()).and_then(|j| over[j].or_else(|| strong(cls[j])));
                let next = (k + 1..n).take_while(|&j| depth[j] >= depth[k]).find(|&j| depth[j] == depth[k] && ctls[j].is_none()).and_then(|j| over[j].or_else(|| strong(cls[j])));
                match (prev, next) {
                    (Some(a), Some(b)) if a == b => a,
                    _ => e_rtl,
                }
            }
        };
        // a letter of the embedding's own direction stays on its level, the other direction is one level up; a number is read left to right
        let want_rtl = rtl && !(number && over[k].is_none());
        level[k] = if want_rtl {
            if emb[k] % 2 == 1 { emb[k] } else { emb[k] + 1 }
        } else if emb[k] % 2 == 0 {
            emb[k]
        } else {
            emb[k] + 1
        };
    }
    let order = order_of_levels(&level);
    let w: Vec<f32> = clusters.iter().map(|&(a, b)| chars[a..b].iter().map(|&c| width_of(c)).sum()).collect();
    let mut edge = Vec::with_capacity(n + 1);
    let mut x = 0.0f32;
    edge.push(x);
    for &k in &order {
        x += w[k];
        edge.push(x);
    }
    Some(Visual { clusters, level, order, edge, rtl_base: base_rtl })
}

/// The usual reversal of runs: the visual order (left to right) of items whose embedding levels are `level`, from the highest level down to the
/// lowest odd one (F-SDK-7802, W6-1: the rich text puts the words of a mixed line in order with it too).
pub(crate) fn order_of_levels(level: &[u8]) -> Vec<usize> {
    let n = level.len();
    let mut order: Vec<usize> = (0..n).collect();
    let top = level.iter().copied().max().unwrap_or(0);
    let low_odd = level.iter().copied().filter(|l| l % 2 == 1).min().unwrap_or(top + 1);
    let mut lv = top;
    while lv >= low_odd.max(1) && lv >= 1 {
        let mut k = 0;
        while k < n {
            if level[order[k]] >= lv {
                let mut j = k;
                while j < n && level[order[j]] >= lv {
                    j += 1;
                }
                order[k..j].reverse();
                k = j;
            } else {
                k += 1;
            }
        }
        lv -= 1;
    }
    order
}

/// For each isolate start (LRI, RLI, FSI) the index of its matching PDI, or the last cluster when none comes; other places hold their own index.
fn isolate_ends(ctls: &[Option<Ctl>]) -> Vec<usize> {
    let n = ctls.len();
    let mut out: Vec<usize> = (0..n).collect();
    let mut open: Vec<usize> = Vec::new();
    for k in 0..n {
        match ctls[k] {
            Some(Ctl::Isolate(_)) => open.push(k),
            Some(Ctl::EndIsolate) => {
                if let Some(o) = open.pop() {
                    out[o] = k;
                }
            }
            _ => {}
        }
    }
    for o in open {
        out[o] = n.saturating_sub(1);
    }
    out
}

impl Visual {
    /// Move the whole line to the right by `dx` (F-SDK-7801, W6-1: a right-to-left paragraph is aligned to the right edge of the box): every edge
    /// shifts, so a caret, a selection and a press all find the letters where they are drawn.
    pub fn shift(&mut self, dx: f32) {
        if dx > 0.0 {
            for x in &mut self.edge {
                *x += dx;
            }
        }
    }

    /// Where the line starts on the screen (the left edge of the first slot): zero unless the line was shifted.
    pub fn left(&self) -> f32 {
        self.edge[0]
    }

    /// The total width of the line's letters.
    pub fn width(&self) -> f32 {
        self.edge[self.edge.len() - 1] - self.edge[0]
    }

    /// The place and the visual boundary of the left (`right` false) or right edge of the line (F-SDK-7801, W6-1: Home and End go by what is seen).
    pub fn edge_pos(&self, right: bool) -> (usize, usize) {
        let b = if right { self.order.len() } else { 0 };
        (self.pos_of_boundary(b), b)
    }
}

impl Visual {
    fn slot_of(&self, cluster: usize) -> usize {
        self.order.iter().position(|&k| k == cluster).unwrap_or(0)
    }

    fn is_rtl(&self, cluster: usize) -> bool {
        self.level[cluster] % 2 == 1
    }

    /// The visual boundary (0 to `order.len()`) a caret at the logical place `pos` stands on: the leading edge of the character after it, or the
    /// trailing edge of the last character at the end of the line.
    pub fn boundary(&self, pos: usize) -> usize {
        let n = self.clusters.len();
        match self.clusters.iter().position(|&(a, b)| pos >= a && pos < b) {
            Some(k) => {
                let slot = self.slot_of(k);
                if self.is_rtl(k) { slot + 1 } else { slot }
            }
            None => {
                let last = n - 1;
                let slot = self.slot_of(last);
                if self.is_rtl(last) { slot } else { slot + 1 }
            }
        }
    }

    /// Where a caret at `pos` is drawn, from the left of the line.
    pub fn caret_x(&self, pos: usize) -> f32 {
        self.edge[self.boundary(pos).min(self.edge.len() - 1)]
    }

    /// The logical place a caret on visual boundary `b` stands for: the character at its right whose leading edge is on the left, else the one at its
    /// left whose trailing edge is on the right, else the one at its left whose leading edge is on the right, else the one at its right.
    pub fn pos_of_boundary(&self, b: usize) -> usize {
        let n = self.order.len();
        let right = (b < n).then(|| self.order[b]);
        let left = (b > 0).then(|| self.order[b - 1]);
        if let Some(r) = right.filter(|&r| !self.is_rtl(r)) {
            return self.clusters[r].0;
        }
        if let Some(l) = left.filter(|&l| !self.is_rtl(l)) {
            return self.clusters[l].1;
        }
        if let Some(l) = left {
            return self.clusters[l].0;
        }
        match right {
            Some(r) => self.clusters[r].1,
            None => self.clusters[0].0,
        }
    }

    /// The caret one step to the visual left (`right` false) or right of the visual boundary `from`: its new logical place and its new boundary, or
    /// `None` at the edge of the line. (A logical place can stand on two boundaries where a right-to-left run meets a left-to-right one, so the box
    /// keeps the boundary the caret is on, see `MultiLine::vis`.)
    pub fn step_from(&self, from: usize, right: bool) -> Option<(usize, usize)> {
        let nb = if right { from.checked_add(1).filter(|&x| x <= self.order.len())? } else { from.checked_sub(1)? };
        Some((self.pos_of_boundary(nb), nb))
    }

    /// The visual boundary whose edge is nearest to `x` (F-SDK-9948: the exact spot for Up and Down; the first of two equally near wins).
    pub fn nearest_boundary(&self, x: f32) -> usize {
        let mut best = 0;
        for b in 1..self.edge.len() {
            if (self.edge[b] - x).abs() < (self.edge[best] - x).abs() {
                best = b;
            }
        }
        best.min(self.order.len())
    }

    /// The x of a visual boundary.
    pub fn boundary_x(&self, b: usize) -> f32 {
        self.edge[b.min(self.edge.len() - 1)]
    }

    /// Whether the cluster at the visual edge of the line (left when `right` is false) runs right to left: when it does, the line's logical end is
    /// at that edge, so a key that leaves the line there goes to the next line, not the one before.
    pub fn edge_is_rtl(&self, right: bool) -> bool {
        let slot = if right { self.order.len() - 1 } else { 0 };
        self.is_rtl(self.order[slot])
    }

    /// The place in the line a press at `x` (from the left of the line) means: the nearest edge of the character under it.
    pub fn pos_at(&self, x: f32) -> usize {
        let n = self.order.len();
        let slot = (0..n).find(|&k| x < self.edge[k + 1]).unwrap_or(n - 1);
        let k = self.order[slot];
        let left_half = x < (self.edge[slot] + self.edge[slot + 1]) / 2.0;
        let (a, b) = self.clusters[k];
        // the left half of a letter is before it, the right half after it; in a right-to-left letter before is at the right
        if left_half != self.is_rtl(k) { a } else { b }
    }

    /// The stretches of the line (left edge, right edge) that the characters `lo..hi` take: one when they touch on the screen, more when a
    /// right-to-left run splits them.
    pub fn spans(&self, lo: usize, hi: usize) -> Vec<(f32, f32)> {
        let mut out: Vec<(f32, f32)> = Vec::new();
        for slot in 0..self.order.len() {
            let (a, b) = self.clusters[self.order[slot]];
            if a >= lo && b <= hi {
                let (x0, x1) = (self.edge[slot], self.edge[slot + 1]);
                match out.last_mut() {
                    Some(last) if (last.1 - x0).abs() < 0.01 => last.1 = x1,
                    _ => out.push((x0, x1)),
                }
            }
        }
        out
    }
}
