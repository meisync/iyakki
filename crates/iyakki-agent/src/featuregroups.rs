//! The chat tool `feature_groups` (F-SDK-7411, lane LC, 2026-12-03): the open FEATURES.md rows grouped by their `depends on` links, as plain text.
//!
//! WHAT: [`groups_text`] takes the board and an optional row id. Without an id it lists every group of open rows (planned, partial,
//! blocked) in the order to do them: group number, row id, status and what the row waits for. With an id it lists only the group
//! that holds that row. Done and deprecated rows are left out and counted. Loops are named at the end and never ordered.
//!
//! WHY: an assistant that is about to start work should see which rows can go together and which must wait, before it picks one. The
//! grouping is the pure planner's (`iyakki_shared::planner::plan_groups`); the links are read from the rows' Notes by
//! `iyakki_shared::featuredeps::dependency_links`. The tool only reads the board; it never writes it.
//!
//! HOW TO REMOVE: delete this file, the `pub mod featuregroups;` line in `lib.rs`, the `feature_groups` arms in `boardtools.rs`
//! (the dispatch and the tool list, both marked "feature_groups").

use std::collections::BTreeMap;

use iyakki_shared::featureboard::Board;
use iyakki_shared::featuredeps::dependency_links;
use iyakki_shared::planner::{plan_groups, PlanFeature};

/// The most groups listed in one answer; the rest are counted and the person can ask for one row's group with `id`.
pub const MAX_GROUPS: usize = 50;

/// One open row of the feature map as data (F-SDK-7411): the real Features screen's `FeaturesPort::groups` gets these through the core.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GroupRow {
    /// 1 is the first group to do.
    pub group: usize,
    pub id: String,
    pub status: String,
    pub title: String,
    /// What the row waits for, as the words to show (`F-A-03 (planned)`).
    pub waits_for: Vec<String>,
}

/// The open rows of `board` grouped by their depends-on links, each group in the order to do it, at most [`MAX_GROUPS`] groups. Read-only.
pub fn group_rows(board: &Board) -> Vec<GroupRow> {
    let rows = board.features();
    let status: BTreeMap<&str, &str> = rows.iter().map(|f| (f.id.as_str(), f.status.as_str())).collect();
    let title: BTreeMap<&str, &str> = rows.iter().map(|f| (f.id.as_str(), f.title.as_str())).collect();
    let links = dependency_links(board);
    let waits: BTreeMap<&str, &Vec<String>> = links.iter().map(|l| (l.id.as_str(), &l.depends_on)).collect();
    let plan: Vec<PlanFeature> = rows
        .iter()
        .filter(|f| f.status != "done" && f.status != "deprecated")
        .map(|f| PlanFeature { id: f.id.clone(), depends_on: waits.get(f.id.as_str()).map(|w| (*w).clone()).unwrap_or_default() })
        .collect();
    let answer = plan_groups(&plan);
    let mut out = Vec::new();
    for (g, members) in answer.groups.iter().enumerate().take(MAX_GROUPS) {
        for m in members {
            let w = waits.get(m.as_str()).map(|w| w.iter().map(|d| format!("{d} ({})", status.get(d.as_str()).copied().unwrap_or("unknown"))).collect()).unwrap_or_default();
            out.push(GroupRow { group: g + 1, id: m.clone(), status: status.get(m.as_str()).copied().unwrap_or("").to_string(), title: title.get(m.as_str()).copied().unwrap_or("").to_string(), waits_for: w });
        }
    }
    out
}

/// The groups as plain text (see the module note). `Err` only when `id` names no row of the board.
pub fn groups_text(board: &Board, id: Option<&str>) -> Result<String, String> {
    let rows = board.features();
    let status: BTreeMap<&str, &str> = rows.iter().map(|f| (f.id.as_str(), f.status.as_str())).collect();
    if let Some(want) = id {
        if !status.contains_key(want) {
            return Err(format!("{want} is not a row of this board"));
        }
    }
    let open: Vec<&str> = rows.iter().filter(|f| f.status != "done" && f.status != "deprecated").map(|f| f.id.as_str()).collect();
    let left_out = rows.len() - open.len();
    // the planner sees the open rows only: a wait on a done row is met, so it names no group
    let links = dependency_links(board);
    let waits: BTreeMap<&str, &Vec<String>> = links.iter().map(|l| (l.id.as_str(), &l.depends_on)).collect();
    let plan: Vec<PlanFeature> = open.iter().map(|id| PlanFeature { id: id.to_string(), depends_on: waits.get(id).map(|w| (*w).clone()).unwrap_or_default() }).collect();
    let answer = plan_groups(&plan);

    let mut out = String::new();
    let group_of = |want: &str| answer.groups.iter().position(|g| g.iter().any(|m| m == want));
    let shown: Vec<usize> = match id {
        Some(want) => match group_of(want) {
            Some(g) => vec![g],
            None => return Ok(format!("{want} is {} and is in no group (only open rows are grouped).", status[want])),
        },
        None => (0..answer.groups.len()).take(MAX_GROUPS).collect(),
    };
    let total_open = open.len();
    out.push_str(&format!("Feature groups: {total_open} open rows in {} groups, in the order to do them. {left_out} done or deprecated rows left out.\n", answer.groups.len()));
    for g in shown {
        let members = &answer.groups[g];
        out.push_str(&format!("Group {} ({} row{})\n", g + 1, members.len(), if members.len() == 1 { "" } else { "s" }));
        for m in members {
            let st = status[m.as_str()];
            let w: Vec<String> = waits.get(m.as_str()).map(|w| w.iter().map(|d| format!("{d} ({})", status.get(d.as_str()).copied().unwrap_or("unknown"))).collect()).unwrap_or_default();
            let what = if w.is_empty() { "waits for nothing open".to_string() } else { format!("waits for {}", w.join(", ")) };
            out.push_str(&format!("  {m}  {st}  {what}\n"));
        }
    }
    if id.is_none() && answer.groups.len() > MAX_GROUPS {
        out.push_str(&format!("... and {} more groups; ask with an id for the group of one row.\n", answer.groups.len() - MAX_GROUPS));
    }
    if !answer.cycles.is_empty() {
        let loops: Vec<String> = answer.cycles.iter().map(|c| c.join(", ")).collect();
        out.push_str(&format!("Loop, not ordered: {}\n", loops.join("; ")));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A board of the nine FEATURES.md columns with the given (id, status, notes) rows.
    fn board(rows: &[(&str, &str, &str)]) -> Board {
        let mut t = String::from("# Features\n\n| ID | Feature | Phase | Status | Pri | Impl/Test | Manual | Tests | Notes |\n|---|---|---|---|---|---|---|---|---|\n");
        for (id, status, notes) in rows {
            t.push_str(&format!("| {id} | A feature | P1 | {status} | P1 | 0/0 | none | — | {notes} |\n"));
        }
        Board::parse(&t)
    }

    #[test]
    fn a_chain_is_one_numbered_group_in_the_order_to_do_it() {
        let b = board(&[("F-A-01", "planned", "Needs F-A-02."), ("F-A-02", "partial", "Needs F-A-03."), ("F-A-03", "planned", "")]);
        let t = groups_text(&b, None).unwrap();
        assert!(t.contains("Group 1 (3 rows)"), "{t}");
        assert!(!t.contains("Group 2"), "{t}");
        let (at3, at2, at1) = (t.find("F-A-03").unwrap(), t.find("F-A-02").unwrap(), t.find("F-A-01").unwrap());
        assert!(at3 < at2 && at2 < at1, "what a row waits for comes first: {t}");
        assert!(t.contains("F-A-02  partial  waits for F-A-03 (planned)"), "{t}");
        assert!(t.contains("F-A-03  planned  waits for nothing open"), "{t}");
    }

    #[test]
    fn independent_rows_are_each_their_own_group() {
        let b = board(&[("F-B-01", "planned", ""), ("F-B-02", "planned", "after the vendor")]);
        let t = groups_text(&b, None).unwrap();
        assert!(t.contains("Group 1 (1 row)") && t.contains("Group 2 (1 row)"), "{t}");
    }

    #[test]
    fn done_and_deprecated_rows_are_left_out_and_counted() {
        let b = board(&[("F-C-01", "done", ""), ("F-C-02", "deprecated", ""), ("F-C-03", "planned", "")]);
        let t = groups_text(&b, None).unwrap();
        assert!(!t.contains("F-C-01") && !t.contains("F-C-02"), "{t}");
        assert!(t.contains("F-C-03"), "{t}");
        assert!(t.contains("2 done or deprecated rows left out"), "{t}");
    }

    #[test]
    fn a_wait_on_a_done_row_is_met_and_does_not_join_the_groups() {
        let b = board(&[("F-E-01", "planned", "Needs F-E-02."), ("F-E-02", "done", "")]);
        let t = groups_text(&b, None).unwrap();
        assert!(t.contains("Group 1 (1 row)"), "{t}");
        assert!(t.contains("F-E-01  planned  waits for F-E-02 (done)"), "{t}");
    }

    #[test]
    fn a_loop_is_named_and_not_ordered() {
        let b = board(&[("F-D-01", "planned", "Needs F-D-02."), ("F-D-02", "planned", "Needs F-D-01.")]);
        let t = groups_text(&b, None).unwrap();
        assert!(t.contains("Loop, not ordered: F-D-01, F-D-02"), "{t}");
    }

    #[test]
    fn an_id_shows_only_the_group_that_holds_it() {
        let b = board(&[("F-A-01", "planned", "Needs F-A-02."), ("F-A-02", "planned", ""), ("F-B-01", "planned", "")]);
        let t = groups_text(&b, Some("F-A-01")).unwrap();
        assert!(t.contains("F-A-01") && t.contains("F-A-02"), "{t}");
        assert!(!t.contains("F-B-01"), "{t}");
        assert!(!t.contains("Group 2"), "{t}");
    }

    #[test]
    fn an_id_that_is_not_a_row_is_refused_in_a_sentence() {
        let b = board(&[("F-A-01", "planned", "")]);
        let e = groups_text(&b, Some("F-NOPE-9")).unwrap_err();
        assert!(e.contains("F-NOPE-9 is not a row of this board"), "{e}");
    }

    #[test]
    fn more_than_fifty_groups_are_cut_and_the_rest_are_counted() {
        let rows: Vec<(String, &str, &str)> = (1..=55).map(|i| (format!("F-G-{i:02}"), "planned", "")).collect();
        let refs: Vec<(&str, &str, &str)> = rows.iter().map(|(a, b, c)| (a.as_str(), *b, *c)).collect();
        let t = groups_text(&board(&refs), None).unwrap();
        assert!(t.contains("Group 50 (1 row)") && !t.contains("Group 51"), "{t}");
        assert!(t.contains("5 more groups"), "{t}");
    }
}
