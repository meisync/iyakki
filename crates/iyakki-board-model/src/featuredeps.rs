//! Feature-level `depends on` links read from the Notes of FEATURES.md rows (F-SDK-7411, lane LC, 2026-12-03).
//!
//! WHAT: [`dependency_links`] returns, for every row of a board, the ids of the rows its Notes say it waits for. The phrases read are
//! `depends on`, `depend on`, `waits for`, `waiting for`, `needs`, `after` and `blocked by` (the words the rows use today). The ids are the
//! ones inside the same clause: the text after the phrase up to the next `;`, a line end or a full stop.
//!
//! WHY: the pure planner (`iyakki_ide_model::planner::plan_groups`) groups features by these links; without a source it has nothing to
//! group. The board keeps its own Depends column (`boarddeps`); FEATURES.md has no such column, so the links come from the words.
//!
//! RULES: an id that is not a row of the board is ignored (the planner can only wait for a row it has); a row never waits for itself;
//! a row with no link is listed with an empty list, so every row appears; a loop is NOT removed here: both links stay and the planner
//! reports the loop.
//!
//! HOW TO REMOVE: delete this file and the `pub mod featuredeps;` line in `lib.rs`; the planner keeps working on hand-made links.

use crate::featureboard::Board;

/// The phrases that start a dependency. Lower case; matched on a word boundary.
const PHRASES: [&str; 7] = ["depends on", "depend on", "waits for", "waiting for", "needs", "after", "blocked by"];

/// One row and the row ids its Notes say it waits for (in the order written, each once, never itself, only rows of the board).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureLinks {
    pub id: String,
    pub depends_on: Vec<String>,
}

/// The dependency links of every row of `board`, in the board's row order.
pub fn dependency_links(board: &Board) -> Vec<FeatureLinks> {
    let rows = board.features();
    let known: Vec<String> = rows.iter().map(|f| f.id.clone()).collect();
    rows.iter()
        .map(|f| FeatureLinks { id: f.id.clone(), depends_on: links_in_notes(&f.notes, &f.id, &known) })
        .collect()
}

/// The known row ids named after a phrase in `notes`, clause by clause, in order, once each, never `own`.
fn links_in_notes(notes: &str, own: &str, known: &[String]) -> Vec<String> {
    // ASCII lower case keeps every byte offset of the original text, so positions found here index `notes` too
    let lower = notes.to_ascii_lowercase();
    let mut out: Vec<String> = Vec::new();
    for phrase in PHRASES {
        for (at, _) in lower.match_indices(phrase) {
            if !word_start(&lower, at) {
                continue;
            }
            let from = at + phrase.len();
            let to = clause_end(&notes[from..]).map(|n| from + n).unwrap_or(notes.len());
            for id in ids_in(&notes[from..to]) {
                if id != own && known.iter().any(|k| *k == id) && !out.contains(&id) {
                    out.push(id);
                }
            }
        }
    }
    // the order is the order written in the notes, not the order of the phrases
    let mut ordered: Vec<(usize, String)> = out
        .into_iter()
        .map(|id| (notes.find(id.as_str()).unwrap_or(usize::MAX), id))
        .collect();
    ordered.sort();
    ordered.into_iter().map(|(_, id)| id).collect()
}

/// True when `at` begins a word (nothing alphanumeric right before it).
fn word_start(text: &str, at: usize) -> bool {
    text[..at].chars().next_back().map_or(true, |c| !c.is_ascii_alphanumeric())
}

/// Where the clause starting at `s` ends: the first `;`, line break or full stop (followed by a space or the end), as an offset into `s`.
fn clause_end(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    (0..b.len()).find(|&i| b[i] == b';' || b[i] == b'\n' || (b[i] == b'.' && (i + 1 == b.len() || b[i + 1] == b' ')))
}

/// Every feature id (`F-AREA-nn`) written in `s`, in order.
fn ids_in(s: &str) -> Vec<String> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i + 2 < b.len() {
        let starts = b[i] == b'F' && b[i + 1] == b'-' && word_start(s, i);
        if starts {
            let mut j = i + 2;
            while j < b.len() && b[j].is_ascii_uppercase() {
                j += 1;
            }
            let letters = j - (i + 2);
            if letters > 0 && j < b.len() && b[j] == b'-' {
                let d = j + 1;
                let mut k = d;
                while k < b.len() && b[k].is_ascii_digit() {
                    k += 1;
                }
                if k > d && (k == b.len() || !b[k].is_ascii_alphanumeric()) {
                    out.push(s[i..k].to_string());
                    i = k;
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A board of the nine FEATURES.md columns with the given (id, notes) rows.
    fn board(rows: &[(&str, &str)]) -> Board {
        let mut t = String::from("# Features\n\n| ID | Feature | Phase | Status | Pri | Impl/Test | Manual | Tests | Notes |\n|---|---|---|---|---|---|---|---|---|\n");
        for (id, notes) in rows {
            t.push_str(&format!("| {id} | A feature | P1 | planned | P1 | 0/0 | none | — | {notes} |\n"));
        }
        Board::parse(&t)
    }

    fn links(rows: &[(&str, &str)]) -> Vec<FeatureLinks> {
        dependency_links(&board(rows))
    }

    fn deps_of(out: &[FeatureLinks], id: &str) -> Vec<String> {
        out.iter().find(|l| l.id == id).unwrap().depends_on.clone()
    }

    #[test]
    fn a_depends_on_phrase_names_the_row_it_waits_for() {
        let out = links(&[("F-A-01", "Done in part. Depends on F-B-02 for the screen."), ("F-B-02", "Base row.")]);
        assert_eq!(deps_of(&out, "F-A-01"), vec!["F-B-02"]);
        assert!(deps_of(&out, "F-B-02").is_empty());
    }

    #[test]
    fn after_needs_and_waits_for_are_read_like_depends_on() {
        let out = links(&[
            ("F-A-01", "After F-B-01 lands."),
            ("F-A-02", "Needs the tile mechanism of F-B-01."),
            ("F-A-03", "Waits for F-B-01 and F-B-02."),
            ("F-A-04", "Waiting for the checklist (F-B-02)."),
            ("F-B-01", ""),
            ("F-B-02", ""),
        ]);
        assert_eq!(deps_of(&out, "F-A-01"), vec!["F-B-01"]);
        assert_eq!(deps_of(&out, "F-A-02"), vec!["F-B-01"]);
        assert_eq!(deps_of(&out, "F-A-03"), vec!["F-B-01", "F-B-02"]);
        assert_eq!(deps_of(&out, "F-A-04"), vec!["F-B-02"]);
    }

    #[test]
    fn an_id_that_is_not_a_row_is_ignored() {
        let out = links(&[("F-A-01", "Depends on F-GONE-09 and F-B-01.")]);
        assert_eq!(deps_of(&out, "F-A-01"), Vec::<String>::new());
        let out = links(&[("F-A-01", "Depends on F-GONE-09 and F-B-01."), ("F-B-01", "")]);
        assert_eq!(deps_of(&out, "F-A-01"), vec!["F-B-01"]);
    }

    #[test]
    fn a_row_with_no_link_is_independent_and_still_listed() {
        let out = links(&[("F-A-01", "Plain words, no phrase."), ("F-A-02", "")]);
        assert_eq!(out.len(), 2);
        assert!(out.iter().all(|l| l.depends_on.is_empty()));
    }

    #[test]
    fn a_row_never_waits_for_itself() {
        let out = links(&[("F-A-01", "Needs F-A-01 itself, and nothing else.")]);
        assert!(deps_of(&out, "F-A-01").is_empty());
    }

    #[test]
    fn a_loop_is_kept_as_both_links_for_the_planner_to_report() {
        let out = links(&[("F-A-01", "Depends on F-A-02."), ("F-A-02", "Needs F-A-01.")]);
        assert_eq!(deps_of(&out, "F-A-01"), vec!["F-A-02"]);
        assert_eq!(deps_of(&out, "F-A-02"), vec!["F-A-01"]);
    }

    #[test]
    fn the_link_stops_at_the_end_of_its_clause() {
        let out = links(&[("F-A-01", "Needs F-B-01; the screen names F-B-02 for its look."), ("F-B-01", ""), ("F-B-02", "")]);
        assert_eq!(deps_of(&out, "F-A-01"), vec!["F-B-01"]);
    }

    #[test]
    fn a_word_that_only_ends_in_after_is_not_a_phrase() {
        let out = links(&[("F-A-01", "Thereafter F-B-01 is named."), ("F-B-01", "")]);
        assert!(deps_of(&out, "F-A-01").is_empty());
    }

    #[test]
    fn the_real_features_file_has_links_and_every_target_is_a_row() {
        let text = include_str!("../../../FEATURES.md");
        let b = Board::parse(text);
        let out = dependency_links(&b);
        let ids: Vec<String> = b.features().iter().map(|f| f.id.clone()).collect();
        let total: usize = out.iter().map(|l| l.depends_on.len()).sum();
        assert!(total > 0, "the real rows name at least one dependency");
        for l in &out {
            for d in &l.depends_on {
                assert!(ids.contains(d), "{d} is a row");
                assert_ne!(d, &l.id);
            }
        }
    }
}
