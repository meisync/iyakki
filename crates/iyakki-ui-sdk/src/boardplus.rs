//! The BOARD port's second layer (rows F-SDK-1220 to F-SDK-1223): what the app needs beyond reading and moving rows. Plain data and pure functions only (no file,
//! no process, no socket); the port in `board.rs` hands them over and the app draws them.
//!
//! * editing: [`NewRow`], [`RowEdit`] (a field left `None` is left alone);
//! * the views: a table sorted by a column ([`sorted`]), the phases ([`phases`]), the dependency graph with its layers and its critical path ([`Graph`]),
//!   the rows waiting for a person's OK ([`review_rows`]);
//! * tests, coverage and agents: [`TestReport`], [`AgentInfo`], [`Member`];
//! * hand-offs to the AI IDE that hosts the board: [`HostAct`].
//!
//! The dependency rules are the same as the older tile's (`iyakki_board_model::boarddeps`): a row waits for the ids named in its Depends cell; a row with no
//! unmet dependency is ready; a blocked row, a row in a cycle, and a row waiting for a blocked row are blocked; the critical path is the longest chain of
//! unfinished rows.

use std::collections::{BTreeMap, BTreeSet};

use crate::board::Row;

/// A row to add: the id is made by the port from the area (`F-APP` gives `F-APP-10`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewRow {
    pub title: String,
    pub phase: String,
    pub priority: String,
    /// The id prefix, such as `F-APP`; empty: the port's own choice.
    pub area: String,
}

/// What to change on one row. `None` leaves a field alone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RowEdit {
    pub title: Option<String>,
    pub phase: Option<String>,
    pub priority: Option<String>,
    pub progress: Option<u32>,
    /// Replaces the row's notes.
    pub comment: Option<String>,
    /// Added to what blocks the row.
    pub blocker: Option<String>,
    pub tests: Option<Vec<String>>,
    pub files: Option<Vec<String>>,
    pub acceptance: Option<Vec<String>>,
    /// The Depends cell: row ids.
    pub depends: Option<String>,
}

impl RowEdit {
    pub fn is_empty(&self) -> bool {
        *self == RowEdit::default()
    }
}

/// What the last test run says about the tests one row lists.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TestSummary {
    pub listed: usize,
    pub passed: usize,
    pub failed: usize,
    pub skipped: usize,
    pub not_run: usize,
}

impl TestSummary {
    /// "3/4 pass", "2/4 pass, 1 fail", "not run", or nothing when the row lists no test.
    pub fn label(&self) -> String {
        if self.listed == 0 {
            String::new()
        } else if self.failed > 0 {
            format!("{}/{} pass, {} fail", self.passed, self.listed, self.failed)
        } else if self.passed == 0 && self.skipped == 0 {
            "not run".to_string()
        } else {
            format!("{}/{} pass", self.passed, self.listed)
        }
    }
}

/// Test results and coverage as the port last read them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TestReport {
    /// Unix seconds of the run; 0: no run yet.
    pub ran_at: i64,
    pub rows: Vec<(String, TestSummary)>,
    /// Tests of the run that no row lists.
    pub unlinked: Vec<String>,
    /// Overall line coverage in percent, when a coverage run was read.
    pub coverage: Option<u32>,
    /// Coverage per row (percent), for the rows that name files.
    pub row_coverage: Vec<(String, u32)>,
}

impl TestReport {
    pub fn for_row(&self, id: &str) -> Option<&TestSummary> {
        self.rows.iter().find(|(r, _)| r == id).map(|(_, s)| s)
    }
    pub fn coverage_of(&self, id: &str) -> Option<u32> {
        self.row_coverage.iter().find(|(r, _)| r == id).map(|(_, p)| *p)
    }
}

/// One agent working on rows of the board.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentInfo {
    pub key: String,
    pub name: String,
    pub engine: String,
    /// `working`, `waiting`, `paused`, `done`, `stopped`, `failed`.
    pub state: String,
    pub rows: Vec<String>,
    /// What it is doing now.
    pub last: String,
    pub progress: u32,
}

/// Another computer of the person's fleet, as a chip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub label: String,
    pub up: bool,
}

/// What the board hands to the AI IDE that hosts it (the older tile's `BoardAct`): the board never opens a file or a model itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostAct {
    /// Open a file of the project at a line.
    OpenFile(String, usize),
    /// Open the assistant with this text.
    AskAssistant(String),
    RunTests,
    RunCoverage,
    /// The features file was written: the editor tab of the same file should read it again.
    Saved,
    /// Close the board (leave the IDE's tab).
    Close,
    FullScreen,
    /// Show the Notes tab, on this note when given.
    OpenNotes(Option<String>),
}

impl HostAct {
    /// What the person sees when it is done.
    pub fn say(&self) -> String {
        match self {
            HostAct::OpenFile(p, l) => format!("Opened {p} at line {l}."),
            HostAct::AskAssistant(_) => "Sent to the assistant.".into(),
            HostAct::RunTests => "Running the tests.".into(),
            HostAct::RunCoverage => "Running the coverage.".into(),
            HostAct::Saved => "The editor was told the file changed.".into(),
            HostAct::Close => "Closed.".into(),
            HostAct::FullScreen => "Full screen toggled.".into(),
            HostAct::OpenNotes(_) => "Opened the notes.".into(),
        }
    }
}

// ---- the table

/// A column of the table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortKey {
    Id,
    Status,
    Phase,
    Priority,
    Progress,
    Title,
}

impl SortKey {
    pub const ALL: [SortKey; 6] = [SortKey::Id, SortKey::Status, SortKey::Phase, SortKey::Priority, SortKey::Progress, SortKey::Title];
    pub fn label(self) -> &'static str {
        match self {
            SortKey::Id => "ID",
            SortKey::Status => "Status",
            SortKey::Phase => "Phase",
            SortKey::Priority => "Priority",
            SortKey::Progress => "Progress",
            SortKey::Title => "Title",
        }
    }
    pub fn parse(s: &str) -> Option<SortKey> {
        SortKey::ALL.into_iter().find(|k| k.label().eq_ignore_ascii_case(s.trim()))
    }
}

/// Numbers inside a text order as numbers (`P2` before `P10`, `F-A-9` before `F-A-10`).
fn natural(a: &str, b: &str) -> std::cmp::Ordering {
    fn parts(s: &str) -> Vec<(bool, String)> {
        let mut v: Vec<(bool, String)> = Vec::new();
        for c in s.chars() {
            let d = c.is_ascii_digit();
            match v.last_mut() {
                Some((was, t)) if *was == d => t.push(c.to_ascii_lowercase()),
                _ => v.push((d, c.to_ascii_lowercase().to_string())),
            }
        }
        v
    }
    let (pa, pb) = (parts(a), parts(b));
    for (x, y) in pa.iter().zip(pb.iter()) {
        let o = if x.0 && y.0 {
            let (nx, ny) = (x.1.trim_start_matches('0'), y.1.trim_start_matches('0'));
            nx.len().cmp(&ny.len()).then(nx.cmp(ny))
        } else {
            x.1.cmp(&y.1)
        };
        if o != std::cmp::Ordering::Equal {
            return o;
        }
    }
    pa.len().cmp(&pb.len())
}

/// The indexes of `rows` ordered by a column (ties keep the file's order); `desc` reverses it. The status column follows the lanes' order.
pub fn sorted(rows: &[Row], key: SortKey, desc: bool, lanes: &[String]) -> Vec<usize> {
    let lane = |s: &str| lanes.iter().position(|l| l == s).unwrap_or(usize::MAX);
    let mut idx: Vec<usize> = (0..rows.len()).collect();
    idx.sort_by(|&a, &b| {
        let (x, y) = (&rows[a], &rows[b]);
        let o = match key {
            SortKey::Id => natural(&x.id, &y.id),
            SortKey::Status => lane(&x.status).cmp(&lane(&y.status)),
            SortKey::Phase => natural(&x.phase, &y.phase),
            SortKey::Priority => natural(&x.priority, &y.priority),
            SortKey::Progress => x.progress.unwrap_or(0).cmp(&y.progress.unwrap_or(0)),
            SortKey::Title => x.title.to_lowercase().cmp(&y.title.to_lowercase()),
        };
        if desc { o.reverse() } else { o }
    });
    idx
}

// ---- the phases

/// One phase with what is in it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PhaseLine {
    pub phase: String,
    pub total: usize,
    pub done: usize,
    pub partial: usize,
    pub planned: usize,
    pub blocked: usize,
    /// Rows done of the rows not deprecated, in percent.
    pub percent: u32,
}

/// The rows grouped by phase, in phase order (`P0` first). Deprecated rows are counted in `total` but not in the percentage.
pub fn phases(rows: &[Row]) -> Vec<PhaseLine> {
    let mut names: Vec<String> = Vec::new();
    for r in rows {
        if !names.contains(&r.phase) {
            names.push(r.phase.clone());
        }
    }
    names.sort_by(|a, b| natural(a, b));
    names
        .into_iter()
        .map(|p| {
            let of: Vec<&Row> = rows.iter().filter(|r| r.phase == p).collect();
            let n = |s: &str| of.iter().filter(|r| r.status == s).count();
            let live = of.iter().filter(|r| r.status != "deprecated").count();
            let done = n("done");
            PhaseLine { phase: if p.is_empty() { "no phase".into() } else { p }, total: of.len(), done, partial: n("partial"), planned: n("planned"), blocked: n("blocked"), percent: if live == 0 { 0 } else { (done * 100 / live) as u32 } }
        })
        .collect()
}

// ---- the review cards

/// The rows waiting for a person's OK: the status `review`.
pub fn review_rows(rows: &[Row]) -> Vec<&Row> {
    rows.iter().filter(|r| r.status == "review").collect()
}

// ---- dependencies

/// Does this word look like a row id (`F-APP-01`, `B-DB-3`)?
pub fn looks_like_id(w: &str) -> bool {
    let w = w.trim();
    if w.len() < 3 || w.len() > 40 || !w.contains('-') {
        return false;
    }
    let first = w.chars().next().unwrap_or(' ');
    first.is_ascii_alphabetic() && w.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') && w.chars().last().is_some_and(|c| c.is_ascii_digit())
}

/// The ids named in a Depends cell, in order, once each. Free words ("the registry") are not ids and never block anything.
pub fn parse_ids(cell: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in cell.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '+' | '/' | '&' | '(' | ')' | '[' | ']' | '`')) {
        let w = w.trim_matches(|c: char| !c.is_ascii_alphanumeric());
        if looks_like_id(w) && !out.iter().any(|x| x == w) {
            out.push(w.to_string());
        }
    }
    out
}

fn finished(status: &str) -> bool {
    matches!(status, "done" | "deprecated")
}

/// What a row can do right now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DepState {
    Done,
    /// Open, and every dependency is done: an agent may take it.
    Ready,
    /// Open, and these dependencies are not done yet.
    Waiting(Vec<String>),
    /// Cannot go on: the row is blocked, waits for a blocked row, or is in a cycle.
    Blocked(Vec<String>),
}

impl DepState {
    pub fn label(&self) -> String {
        match self {
            DepState::Done => "done".into(),
            DepState::Ready => "ready".into(),
            DepState::Waiting(v) => format!("waiting on {}", v.join(", ")),
            DepState::Blocked(v) if v.is_empty() => "blocked".into(),
            DepState::Blocked(v) => format!("blocked by {}", v.join(", ")),
        }
    }
    pub fn is_ready(&self) -> bool {
        matches!(self, DepState::Ready)
    }
}

/// The rows and what they wait for.
#[derive(Clone, Debug, Default)]
pub struct Graph {
    /// In board order: (id, title, status).
    pub nodes: Vec<(String, String, String)>,
    pub deps: BTreeMap<String, Vec<String>>,
    /// Ids named in a Depends cell that are not rows of the board.
    pub unknown: BTreeMap<String, Vec<String>>,
    pub dependants: BTreeMap<String, Vec<String>>,
    states: BTreeMap<String, DepState>,
    cycle: Option<Vec<String>>,
}

fn visit(id: &str, deps: &BTreeMap<String, Vec<String>>, state: &mut BTreeMap<String, u8>, path: &mut Vec<String>) -> Option<Vec<String>> {
    match state.get(id) {
        Some(2) => return None,
        Some(1) => {
            let at = path.iter().position(|p| p == id).unwrap_or(0);
            let mut c: Vec<String> = path[at..].to_vec();
            c.push(id.to_string());
            return Some(c);
        }
        _ => {}
    }
    state.insert(id.to_string(), 1);
    path.push(id.to_string());
    for d in deps.get(id).into_iter().flatten() {
        if let Some(c) = visit(d, deps, state, path) {
            return Some(c);
        }
    }
    path.pop();
    state.insert(id.to_string(), 2);
    None
}

/// A cycle in `id -> dependencies`: the ids around it, the first repeated at the end.
pub fn find_cycle(deps: &BTreeMap<String, Vec<String>>) -> Option<Vec<String>> {
    let mut state = BTreeMap::new();
    for id in deps.keys() {
        if let Some(c) = visit(id, deps, &mut state, &mut Vec::new()) {
            return Some(c);
        }
    }
    None
}

impl Graph {
    pub fn build(rows: &[Row]) -> Graph {
        let mut g = Graph::default();
        let known: BTreeSet<&str> = rows.iter().map(|r| r.id.as_str()).collect();
        for r in rows {
            g.nodes.push((r.id.clone(), r.title.clone(), r.status.clone()));
            let (mut ok, mut bad) = (Vec::new(), Vec::new());
            for d in parse_ids(&r.depends) {
                if d == r.id {
                    continue;
                }
                if known.contains(d.as_str()) {
                    ok.push(d);
                } else {
                    bad.push(d);
                }
            }
            for d in &ok {
                g.dependants.entry(d.clone()).or_default().push(r.id.clone());
            }
            if !ok.is_empty() {
                g.deps.insert(r.id.clone(), ok);
            }
            if !bad.is_empty() {
                g.unknown.insert(r.id.clone(), bad);
            }
        }
        g.cycle = find_cycle(&g.deps);
        let in_cycle: BTreeSet<String> = g.cycle.clone().unwrap_or_default().into_iter().collect();
        let status: BTreeMap<&str, &str> = g.nodes.iter().map(|n| (n.0.as_str(), n.2.as_str())).collect();
        let st = |id: &str| status.get(id).copied().unwrap_or("");
        let mut blocked: BTreeSet<String> = g.nodes.iter().filter(|n| n.2 == "blocked" || in_cycle.contains(&n.0)).map(|n| n.0.clone()).collect();
        loop {
            let mut grew = false;
            for (id, ds) in &g.deps {
                if blocked.contains(id) || finished(st(id)) {
                    continue;
                }
                if ds.iter().any(|d| blocked.contains(d) && !finished(st(d))) {
                    blocked.insert(id.clone());
                    grew = true;
                }
            }
            if !grew {
                break;
            }
        }
        let mut states = BTreeMap::new();
        for (id, _, s) in &g.nodes {
            let unmet: Vec<String> = g.deps.get(id).map(|ds| ds.iter().filter(|d| !finished(st(d))).cloned().collect()).unwrap_or_default();
            let v = if finished(s) {
                DepState::Done
            } else if blocked.contains(id) {
                let by: Vec<String> = unmet.iter().filter(|d| blocked.contains(*d)).cloned().collect();
                DepState::Blocked(if in_cycle.contains(id) { g.cycle.clone().unwrap_or_default().into_iter().filter(|x| x != id).collect() } else { by })
            } else if unmet.is_empty() {
                DepState::Ready
            } else {
                DepState::Waiting(unmet)
            };
            states.insert(id.clone(), v);
        }
        g.states = states;
        g
    }

    pub fn state(&self, id: &str) -> Option<&DepState> {
        self.states.get(id)
    }

    /// Rows that wait for `id` and are not finished.
    pub fn unblocks(&self, id: &str) -> usize {
        self.dependants.get(id).map_or(0, |v| v.iter().filter(|d| self.states.get(*d).is_some_and(|s| *s != DepState::Done)).count())
    }

    /// The rows with a dependency or a dependant.
    pub fn connected(&self) -> Vec<String> {
        self.nodes.iter().filter(|n| self.deps.contains_key(&n.0) || self.dependants.contains_key(&n.0)).map(|n| n.0.clone()).collect()
    }

    pub fn cycle(&self) -> Option<&[String]> {
        self.cycle.as_deref()
    }

    /// The rows an agent may start now: ready, and not finished.
    pub fn ready(&self) -> Vec<String> {
        self.nodes.iter().filter(|n| !finished(&n.2) && self.states.get(&n.0).is_some_and(DepState::is_ready)).map(|n| n.0.clone()).collect()
    }

    /// Layers, left to right: a row sits one layer after its deepest dependency. Only connected rows are laid out.
    pub fn layers(&self) -> Vec<Vec<String>> {
        let nodes = self.connected();
        let mut depth: BTreeMap<String, usize> = BTreeMap::new();
        fn d(id: &str, g: &Graph, memo: &mut BTreeMap<String, usize>, stack: &mut Vec<String>) -> usize {
            if let Some(v) = memo.get(id) {
                return *v;
            }
            if stack.iter().any(|s| s == id) {
                return 0;
            }
            stack.push(id.to_string());
            let v = g.deps.get(id).map_or(0, |ds| ds.iter().map(|x| d(x, g, memo, stack) + 1).max().unwrap_or(0));
            stack.pop();
            memo.insert(id.to_string(), v);
            v
        }
        for n in &nodes {
            let v = d(n, self, &mut depth, &mut Vec::new());
            depth.insert(n.clone(), v);
        }
        let top = depth.values().copied().max().unwrap_or(0);
        let mut layers: Vec<Vec<String>> = vec![Vec::new(); if nodes.is_empty() { 0 } else { top + 1 }];
        for n in &nodes {
            layers[depth[n]].push(n.clone());
        }
        layers
    }

    /// The longest chain of unfinished rows, first to last; empty when no unfinished row waits for another.
    pub fn critical_path(&self) -> Vec<String> {
        let open: BTreeSet<&str> = self.nodes.iter().filter(|n| !finished(&n.2)).map(|n| n.0.as_str()).collect();
        let mut best: BTreeMap<String, (usize, Option<String>)> = BTreeMap::new();
        fn len(id: &str, g: &Graph, open: &BTreeSet<&str>, memo: &mut BTreeMap<String, (usize, Option<String>)>, stack: &mut Vec<String>) -> usize {
            if let Some(v) = memo.get(id) {
                return v.0;
            }
            if stack.iter().any(|s| s == id) {
                return 1;
            }
            stack.push(id.to_string());
            let mut top: (usize, Option<String>) = (1, None);
            for dd in g.deps.get(id).into_iter().flatten().filter(|x| open.contains(x.as_str())) {
                let l = len(dd, g, open, memo, stack) + 1;
                if l > top.0 {
                    top = (l, Some(dd.clone()));
                }
            }
            stack.pop();
            memo.insert(id.to_string(), top.clone());
            top.0
        }
        let mut end: Option<(usize, String)> = None;
        for id in open.iter() {
            let l = len(id, self, &open, &mut best, &mut Vec::new());
            if end.as_ref().is_none_or(|e| l > e.0) {
                end = Some((l, id.to_string()));
            }
        }
        let Some((l, mut cur)) = end else { return vec![] };
        if l < 2 {
            return vec![];
        }
        let mut path = vec![cur.clone()];
        let mut guard = 0;
        while let Some((_, Some(prev))) = best.get(&cur).cloned() {
            path.push(prev.clone());
            cur = prev;
            guard += 1;
            if guard > self.nodes.len() {
                break;
            }
        }
        path.reverse();
        path
    }
}

/// Is `text` (a Depends cell) acceptable for row `id`: every id known, not itself, no cycle? The sentence says what is wrong.
pub fn check_depends(rows: &[Row], id: &str, text: &str) -> Result<Vec<String>, String> {
    let ids = parse_ids(text);
    for d in &ids {
        if d == id {
            return Err(format!("{id} cannot wait for itself."));
        }
        if !rows.iter().any(|r| &r.id == d) {
            return Err(format!("There is no row {d} to wait for."));
        }
    }
    let mut trial: Vec<Row> = rows.to_vec();
    if let Some(r) = trial.iter_mut().find(|r| r.id == id) {
        r.depends = ids.join(", ");
    }
    let g = Graph::build(&trial);
    if let Some(c) = g.cycle() {
        return Err(format!("That would make a loop: {}.", c.join(" -> ")));
    }
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(id: &str, st: &str, dep: &str) -> Row {
        let mut x = Row::new(id, &format!("title {id}"), "P1", st, "P2");
        x.depends = dep.into();
        x
    }

    #[test]
    fn ids_are_read_out_of_a_depends_cell_and_words_are_ignored() {
        assert_eq!(parse_ids("F-A-1, `F-B-22` and the registry; F-A-1"), ["F-A-1", "F-B-22"]);
        assert!(parse_ids("the registry").is_empty());
    }

    #[test]
    fn a_row_is_ready_waiting_or_blocked_by_what_it_waits_for() {
        let rows = vec![r("A-1", "done", ""), r("A-2", "planned", "A-1"), r("A-3", "planned", "A-2"), r("A-4", "blocked", ""), r("A-5", "planned", "A-4"), r("A-6", "planned", "X-9")];
        let g = Graph::build(&rows);
        assert_eq!(g.state("A-1"), Some(&DepState::Done));
        assert_eq!(g.state("A-2"), Some(&DepState::Ready));
        assert_eq!(g.state("A-3"), Some(&DepState::Waiting(vec!["A-2".into()])));
        assert_eq!(g.state("A-5"), Some(&DepState::Blocked(vec!["A-4".into()])));
        assert_eq!(g.state("A-6"), Some(&DepState::Ready), "an unknown id never blocks");
        assert_eq!(g.unknown.get("A-6"), Some(&vec!["X-9".to_string()]));
        assert_eq!(g.ready(), ["A-2", "A-6"]);
        assert_eq!(g.unblocks("A-2"), 1);
        assert_eq!(g.state("A-3").unwrap().label(), "waiting on A-2");
    }

    #[test]
    fn the_layers_and_the_critical_path_follow_the_longest_chain_of_open_rows() {
        let rows = vec![r("A-1", "planned", ""), r("A-2", "planned", "A-1"), r("A-3", "planned", "A-2"), r("A-4", "planned", "A-1"), r("A-9", "planned", "")];
        let g = Graph::build(&rows);
        assert_eq!(g.layers(), vec![vec!["A-1".to_string()], vec!["A-2".to_string(), "A-4".to_string()], vec!["A-3".to_string()]]);
        assert_eq!(g.critical_path(), ["A-1", "A-2", "A-3"]);
        assert_eq!(g.connected(), ["A-1", "A-2", "A-3", "A-4"], "A-9 has no dependency and nobody waits for it");
        let none = Graph::build(&[r("A-1", "planned", "")]);
        assert!(none.critical_path().is_empty() && none.layers().is_empty());
    }

    #[test]
    fn a_cycle_is_found_and_its_rows_are_blocked() {
        let rows = vec![r("A-1", "planned", "A-2"), r("A-2", "planned", "A-1")];
        let g = Graph::build(&rows);
        assert!(g.cycle().is_some());
        assert!(matches!(g.state("A-1"), Some(DepState::Blocked(_))));
    }

    #[test]
    fn a_depends_cell_is_refused_for_itself_an_unknown_row_and_a_loop() {
        let rows = vec![r("A-1", "planned", ""), r("A-2", "planned", "A-1")];
        assert_eq!(check_depends(&rows, "A-1", "A-1").unwrap_err(), "A-1 cannot wait for itself.");
        assert_eq!(check_depends(&rows, "A-1", "A-7").unwrap_err(), "There is no row A-7 to wait for.");
        assert!(check_depends(&rows, "A-1", "A-2").unwrap_err().starts_with("That would make a loop"));
        assert_eq!(check_depends(&rows, "A-2", "A-1").unwrap(), ["A-1"]);
    }

    #[test]
    fn the_table_sorts_numbers_as_numbers_statuses_by_lane_and_reverses() {
        let lanes: Vec<String> = ["planned", "partial", "done"].iter().map(|s| s.to_string()).collect();
        let mut a = r("F-A-10", "done", "");
        a.phase = "P10".into();
        let mut b = r("F-A-9", "planned", "");
        b.phase = "P2".into();
        b.progress = Some(40);
        let rows = vec![a, b];
        assert_eq!(sorted(&rows, SortKey::Id, false, &lanes), [1, 0]);
        assert_eq!(sorted(&rows, SortKey::Id, true, &lanes), [0, 1]);
        assert_eq!(sorted(&rows, SortKey::Phase, false, &lanes), [1, 0]);
        assert_eq!(sorted(&rows, SortKey::Status, false, &lanes), [1, 0]);
        assert_eq!(sorted(&rows, SortKey::Progress, true, &lanes), [1, 0]);
        assert_eq!(SortKey::parse(" status "), Some(SortKey::Status));
    }

    #[test]
    fn the_phases_count_each_status_and_leave_deprecated_rows_out_of_the_percentage() {
        let mut rows = vec![r("A-1", "done", ""), r("A-2", "partial", ""), r("A-3", "deprecated", "")];
        rows.push({
            let mut x = r("A-4", "planned", "");
            x.phase = "P0".into();
            x
        });
        let p = phases(&rows);
        assert_eq!(p.iter().map(|l| l.phase.as_str()).collect::<Vec<_>>(), ["P0", "P1"]);
        assert_eq!((p[1].total, p[1].done, p[1].partial, p[1].percent), (3, 1, 1, 50));
        assert_eq!(p[0].percent, 0);
    }

    #[test]
    fn the_test_label_says_what_ran() {
        assert_eq!(TestSummary::default().label(), "");
        assert_eq!(TestSummary { listed: 4, passed: 3, ..Default::default() }.label(), "3/4 pass");
        assert_eq!(TestSummary { listed: 4, passed: 2, failed: 1, ..Default::default() }.label(), "2/4 pass, 1 fail");
        assert_eq!(TestSummary { listed: 2, not_run: 2, ..Default::default() }.label(), "not run");
    }
}
