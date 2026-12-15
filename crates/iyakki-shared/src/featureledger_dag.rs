//! The DAG view model of a feature page (F-IDE-35; docs/development/FEATURE-LEDGER-PLAN.md section 7): the graph of a feature's tasks
//! turned into columns, rows, colours and actions, with no drawing in it.
//!
//! WHAT: [`layout`] puts each task in a column (tasks it waited for are further left) and a row (the critical path first),
//! [`colour_of`] gives the state colour class, [`node_actions`] says what a node offers (Open; Resume for an interrupted node, Retry for
//! a failed one), and [`plain_list`] is the indented list a small window shows instead of the graph.
//!
//! WHY: the screen (a view in the UI SDK) and the chat card read one place for what a node is and what it offers, so the graph, the
//! list and the keys never disagree, and the logic is tested without a canvas.
//!
//! HOW TO REMOVE: delete this file, `featureledger_dag_tests.rs` and the `pub mod featureledger_dag;` line in lib.rs.

use crate::featureledger::*;
use std::collections::BTreeMap;

/// The colour class of a node (the plan's list: queued, running, needs you, interrupted, failed, done, merged).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeColour {
    Queued,
    Running,
    NeedsYou,
    Interrupted,
    Failed,
    Done,
    Merged,
    /// A `depends_on` id that no task event defines.
    Unknown,
}

impl NodeColour {
    /// The word the screen and the plain list use.
    pub fn word(self) -> &'static str {
        match self {
            NodeColour::Queued => "queued",
            NodeColour::Running => "running",
            NodeColour::NeedsYou => "needs you",
            NodeColour::Interrupted => "interrupted",
            NodeColour::Failed => "failed",
            NodeColour::Done => "done",
            NodeColour::Merged => "merged",
            NodeColour::Unknown => "unknown task",
        }
    }
}

/// A node's colour class. A task that stopped (usage limit, crash) is `Failed`; one merged into the release is `Merged` whatever it said.
pub fn colour_of(n: &TaskNode) -> NodeColour {
    if n.unknown {
        return NodeColour::Unknown;
    }
    if matches!(n.merge, MergeStatus::Merged { .. }) {
        return NodeColour::Merged;
    }
    match n.state {
        Some(StateName::Running) => NodeColour::Running,
        Some(StateName::NeedsYou) => NodeColour::NeedsYou,
        Some(StateName::Interrupted) => NodeColour::Interrupted,
        Some(StateName::Stopped) => NodeColour::Failed,
        Some(StateName::Done) => NodeColour::Done,
        Some(StateName::Queued) | None => NodeColour::Queued,
    }
}

/// What a node offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeAction {
    /// Open the task's own page.
    Open,
    Resume,
    Retry,
}

pub fn node_actions(c: NodeColour) -> Vec<NodeAction> {
    match c {
        NodeColour::Unknown => vec![],
        NodeColour::Interrupted => vec![NodeAction::Open, NodeAction::Resume],
        NodeColour::Failed => vec![NodeAction::Open, NodeAction::Retry],
        _ => vec![NodeAction::Open],
    }
}

/// One node placed on the grid.
#[derive(Debug, Clone, PartialEq)]
pub struct LaidNode {
    pub id: String,
    pub label: String,
    pub col: usize,
    pub row: usize,
    pub colour: NodeColour,
    pub critical: bool,
    pub actions: Vec<NodeAction>,
}

/// The placed graph: `edges` are (from index, to index) into `nodes`, drawn from the task that waited to the one it waited for.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Layout {
    pub nodes: Vec<LaidNode>,
    pub edges: Vec<(usize, usize)>,
    pub cols: usize,
    pub rows: usize,
    /// The refused cycles, in words, to show under the graph.
    pub notes: Vec<String>,
}

fn label_of(n: &TaskNode) -> String {
    let title = n.title.clone().unwrap_or_default();
    let agent = n.agent.as_deref().map(|a| format!(" ({a})")).unwrap_or_default();
    if title.is_empty() { format!("{}{agent}", n.id) } else { format!("{} {title}{agent}", n.id) }
}

/// The column of each task: 0 when it waited for nothing, else one more than the furthest column it waited for. The cycle-closing
/// edges are already gone from the graph, so this ends.
fn columns(g: &Graph) -> BTreeMap<String, usize> {
    let mut deps: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for e in g.edges.iter().filter(|e| e.kind == EdgeKind::DependsOn) {
        deps.entry(e.from.as_str()).or_default().push(e.to.as_str());
    }
    fn col<'a>(id: &'a str, deps: &BTreeMap<&'a str, Vec<&'a str>>, memo: &mut BTreeMap<String, usize>, guard: usize) -> usize {
        if let Some(c) = memo.get(id) {
            return *c;
        }
        // the guard keeps a malformed graph from recursing without end (the fold removes cycles, a hand-built graph may not)
        let c = if guard == 0 { 0 } else { deps.get(id).map_or(0, |d| d.iter().map(|x| col(x, deps, memo, guard - 1) + 1).max().unwrap_or(0)) };
        memo.insert(id.to_string(), c);
        c
    }
    let mut memo = BTreeMap::new();
    for n in &g.nodes {
        col(&n.id, &deps, &mut memo, g.nodes.len() + 1);
    }
    memo
}

/// Places the tasks of a feature: columns by what each waited for, rows by the critical path first and then by task id.
pub fn layout(g: &Graph) -> Layout {
    if g.nodes.is_empty() {
        return Layout::default();
    }
    let cols = columns(g);
    let critical = g.critical_path();
    let mut per_col: BTreeMap<usize, Vec<&TaskNode>> = BTreeMap::new();
    for n in &g.nodes {
        per_col.entry(cols[&n.id]).or_default().push(n);
    }
    let mut placed: Vec<LaidNode> = Vec::new();
    let mut rows = 0;
    for (c, list) in per_col.iter_mut() {
        list.sort_by(|a, b| critical.contains(&b.id).cmp(&critical.contains(&a.id)).then_with(|| a.id.cmp(&b.id)));
        rows = rows.max(list.len());
        for (r, n) in list.iter().enumerate() {
            let colour = colour_of(n);
            placed.push(LaidNode { id: n.id.clone(), label: label_of(n), col: *c, row: r, colour, critical: critical.contains(&n.id), actions: node_actions(colour) });
        }
    }
    // the order of `nodes` follows the graph's, so the screen's focus order is the order the events came in
    let order: BTreeMap<&str, usize> = g.nodes.iter().enumerate().map(|(i, n)| (n.id.as_str(), i)).collect();
    placed.sort_by_key(|n| order[n.id.as_str()]);
    let index: BTreeMap<&str, usize> = placed.iter().enumerate().map(|(i, n)| (n.id.as_str(), i)).collect();
    let edges = g.edges.iter().filter_map(|e| Some((*index.get(e.from.as_str())?, *index.get(e.to.as_str())?))).collect();
    Layout { nodes: placed, edges, cols: per_col.len(), rows, notes: g.refused.clone() }
}

/// The plain list of a small window: dependencies first, indented two spaces per column, with the state word and the action.
pub fn plain_list(g: &Graph) -> Vec<String> {
    let l = layout(g);
    let by_id: BTreeMap<&str, &LaidNode> = l.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    g.topological_order()
        .iter()
        .filter_map(|id| by_id.get(id.as_str()))
        .map(|n| {
            let act = if n.actions.contains(&NodeAction::Resume) {
                " — Resume"
            } else if n.actions.contains(&NodeAction::Retry) {
                " — Retry"
            } else {
                ""
            };
            format!("{}{} [{}]{act}", "  ".repeat(n.col), n.label, n.colour.word())
        })
        .collect()
}

/// The graph needs room; below this width (pixels, at the person's text size) the screen shows [`plain_list`].
pub const GRAPH_MIN_WIDTH: u32 = 600;

pub fn use_plain_list(width_px: u32) -> bool {
    width_px < GRAPH_MIN_WIDTH
}

#[cfg(test)]
#[path = "featureledger_dag_tests.rs"]
mod tests;
