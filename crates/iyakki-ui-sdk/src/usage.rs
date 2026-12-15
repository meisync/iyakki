//! The usage chart's port: how many tokens each model has used, by range, for the person or (for an administrator) for everyone. An SDK app
//! never reads the usage log itself (the core rule): it is handed a [`UsagePort`], and the port is the core's. The data types are the facade's own
//! (`Range`, `Bucket`, `Series`), so the SDK app and the older USAGE tile read one model; [`MemUsage`] is the in-memory port for tests and the
//! browser preview, and it is also a `UsageSource`, so the same fake can feed the older tile in a parity test.
//!
//! The chart's arithmetic that is not drawing (a round axis top, how many grid lines fit, how often a label is written) is here too, so every
//! target and every test reads one rule.

use std::cell::RefCell;
use std::rc::Rc;

pub use iyakki_tile_api::usage::{Bucket, Range, Series, UsageSource};
/// `950`, `12k`, `4.5M`: the words for a token count.
pub use iyakki_uikit::tilekit::fmt_tokens;

/// Whose usage is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// The signed-in person's own.
    Mine,
    /// Everyone's: only for a person who may manage settings (the core refuses anyone else).
    Everyone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UsageError {
    /// The core did not allow it (everyone's usage for a person who may not see it).
    Denied,
    /// The core did not answer, or this program is not given the usage log.
    Unavailable,
}

impl UsageError {
    /// The sentence to show the person.
    pub fn sentence(self) -> &'static str {
        match self {
            UsageError::Denied => "Only your own usage is shown.",
            UsageError::Unavailable => "The usage numbers are not available now.",
        }
    }
}

/// What the app may ask the core for. The port knows who is signed in; the app never names a person.
pub trait UsagePort {
    /// Whether the person may switch to everyone's usage (an administrator): the app shows the switch only then.
    fn can_see_everyone(&mut self) -> bool;
    /// The chart data for `range` ending now, in the machine's time zone (the core's). A port may refuse.
    fn series(&mut self, range: Range, scope: Scope) -> Result<Series, UsageError>;
}

/// A round number at or above `v`: 1, 2, 5 times a power of ten (the top of the axis).
pub fn nice_max(v: u64) -> u64 {
    if v <= 10 {
        return 10;
    }
    let p = 10u64.pow((v as f64).log10().floor() as u32);
    [1, 2, 5, 10].iter().map(|m| m * p).find(|m| *m >= v).unwrap_or(10 * p)
}

/// How many grid lines a plot of height `plot_h` has room for, when each number beside a line needs `step`: 4, 2 or 1.
pub fn grid_lines(plot_h: f32, step: f32) -> u64 {
    if plot_h >= 4.0 * step {
        4
    } else if plot_h >= 2.0 * step {
        2
    } else {
        1
    }
}

/// Every how many bars a label is written, so the labels of a range do not touch.
pub fn label_every(range: Range) -> usize {
    match range {
        Range::Day => 3,
        Range::Week => 1,
        Range::Month => 3,
        Range::Months => 2,
        Range::Year => 1,
    }
}

/// The place of a range in [`Range::ALL`].
pub fn range_index(range: Range) -> usize {
    Range::ALL.iter().position(|r| *r == range).unwrap_or(0)
}

/// One call of a model, for the in-memory port: when (hours ago), who, which model, what was sent and what came back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub hours_ago: i64,
    pub user: String,
    pub model: String,
    pub input: u64,
    pub output: u64,
}

impl Call {
    pub fn new(hours_ago: i64, user: &str, model: &str, input: u64, output: u64) -> Call {
        Call { hours_ago, user: user.to_string(), model: model.to_string(), input, output }
    }
}

struct Mem {
    now: i64,
    viewer: String,
    admin: bool,
    calls: Vec<Call>,
    down: bool,
    asked: Vec<(Range, Scope)>,
}

/// The in-memory usage port. Clones share one state, so a test keeps a handle, hands the other to the app, then adds calls or breaks the
/// port while the app runs. Buckets are as long as the range's bucket size: 24 hours, 7 days, 30 days, 13 weeks, 12 months of 30 days.
#[derive(Clone)]
pub struct MemUsage(Rc<RefCell<Mem>>);

/// (hours in one bucket, number of buckets, the unit written on a label, the unit's word).
fn shape(range: Range) -> (i64, i64, &'static str, &'static str) {
    match range {
        Range::Day => (1, 24, "h", "hours"),
        Range::Week => (24, 7, "d", "days"),
        Range::Month => (24, 30, "d", "days"),
        Range::Months => (24 * 7, 13, "w", "weeks"),
        Range::Year => (24 * 30, 12, "mo", "months"),
    }
}

fn compute(m: &Mem, range: Range, user: Option<&str>) -> Series {
    let (len, n, unit, word) = shape(range);
    let mine: Vec<&Call> = m.calls.iter().filter(|c| user.is_none_or(|u| u == c.user) && c.hours_ago >= 0 && c.hours_ago < len * n).collect();
    // biggest first, as the core's series is (ties keep the order of first use)
    let mut by_total: Vec<(String, u64)> = Vec::new();
    for c in &mine {
        match by_total.iter_mut().find(|(name, _)| *name == c.model) {
            Some(t) => t.1 += c.input + c.output,
            None => by_total.push((c.model.clone(), c.input + c.output)),
        }
    }
    by_total.sort_by_key(|t| std::cmp::Reverse(t.1));
    let models: Vec<String> = by_total.iter().map(|t| t.0.clone()).collect();
    let totals: Vec<u64> = by_total.iter().map(|t| t.1).collect();
    let mut buckets: Vec<Bucket> = (0..n)
        .map(|i| {
            let ago = n - 1 - i;
            let (label, full) = if ago == 0 { ("now".to_string(), "now".to_string()) } else { (format!("-{ago}{unit}"), format!("{ago} {word} ago")) };
            Bucket { label, full, start: 0, end: 0, by_model: vec![0; models.len()], input: 0, output: 0, calls: 0 }
        })
        .collect();
    let (mut input, mut output) = (0, 0);
    for c in &mine {
        let b = &mut buckets[(n - 1 - c.hours_ago / len) as usize];
        if let Some(mi) = models.iter().position(|x| *x == c.model) {
            b.by_model[mi] += c.input + c.output;
        }
        b.input += c.input;
        b.output += c.output;
        b.calls += 1;
        input += c.input;
        output += c.output;
    }
    Series { models, buckets, totals, input, output, calls: mine.len() as u64 }
}

impl MemUsage {
    /// A port for `viewer` (an administrator when `admin`) over these calls; the clock reads 1_800_000_000.
    pub fn new(viewer: &str, admin: bool, calls: Vec<Call>) -> MemUsage {
        MemUsage(Rc::new(RefCell::new(Mem { now: 1_800_000_000, viewer: viewer.to_string(), admin, calls, down: false, asked: Vec::new() })))
    }

    /// No calls, no person: what an app shows before the core is bound.
    pub fn empty() -> MemUsage {
        MemUsage::new("", false, Vec::new())
    }

    pub fn add(&self, call: Call) {
        self.0.borrow_mut().calls.push(call);
    }

    pub fn set_admin(&self, admin: bool) {
        self.0.borrow_mut().admin = admin;
    }

    /// While down the port answers `Unavailable`.
    pub fn set_down(&self, down: bool) {
        self.0.borrow_mut().down = down;
    }

    /// Every (range, scope) the app asked for, oldest first.
    pub fn asked(&self) -> Vec<(Range, Scope)> {
        self.0.borrow().asked.clone()
    }
}

impl UsageSource for MemUsage {
    fn now_unix(&self) -> i64 {
        self.0.borrow().now
    }
    fn series(&self, range: Range, _now_unix: i64, user: Option<&str>) -> Series {
        compute(&self.0.borrow(), range, user)
    }
}

impl UsagePort for MemUsage {
    fn can_see_everyone(&mut self) -> bool {
        self.0.borrow().admin
    }
    fn series(&mut self, range: Range, scope: Scope) -> Result<Series, UsageError> {
        let mut m = self.0.borrow_mut();
        m.asked.push((range, scope));
        if m.down {
            return Err(UsageError::Unavailable);
        }
        match scope {
            Scope::Mine => {
                let who = m.viewer.clone();
                Ok(compute(&m, range, Some(&who)))
            }
            Scope::Everyone if m.admin => Ok(compute(&m, range, None)),
            Scope::Everyone => Err(UsageError::Denied),
        }
    }
}

/// Forty-five days of calls of three models for `user`, from a fixed seed: the data of the golden pictures and of the browser preview.
pub fn demo_calls(user: &str) -> Vec<Call> {
    let mut seed = 7u64;
    let mut rnd = |m: u64| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) % m
    };
    let mut calls = Vec::new();
    for day in 0..45i64 {
        for (model, scale) in [("qwen3:8b", 30_000u64), ("llama3.2", 12_000), ("big-model", 8_000)] {
            if rnd(3) == 0 {
                continue;
            }
            let n = rnd(scale) + 500;
            calls.push(Call::new(day * 24 + rnd(24) as i64, user, model, n, n / 2));
        }
    }
    calls
}
