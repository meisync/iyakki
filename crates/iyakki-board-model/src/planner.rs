//! The planner's groups of features (F-SDK-7411, owner 2026-11-30): a feature lists the features it `depends on`; the planner puts the features
//! that are linked into one group, in the order they must be done (what a feature waits for comes first), and every feature with no open link to
//! another group is a group of its own. Pure: no store, no clock, no agent. A loop of features that wait for each other is reported in `cycles`
//! and never looped over; the features of a loop stay in their group, sorted by id after the ones that could be ordered.

use std::collections::{BTreeMap, BTreeSet};

/// One feature and the features it depends on. A `depends_on` id that no feature has is ignored: the planner can only wait for a feature it has.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlanFeature {
    pub id: String,
    pub depends_on: Vec<String>,
}

/// The planner's answer. Each group lists the ids in the order to do them; groups are sorted by their first id.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Plan {
    pub groups: Vec<Vec<String>>,
    /// Each loop of features that wait for each other (a feature that waits on itself is a loop of one), its ids sorted.
    pub cycles: Vec<Vec<String>>,
}

/// Groups the features by their `depends on` links. A repeated id keeps its first entry.
pub fn plan_groups(features: &[PlanFeature]) -> Plan {
    // the first entry of each id, sorted by id: the index of an id is its place in this order
    let mut first: BTreeMap<&str, &PlanFeature> = BTreeMap::new();
    for f in features {
        first.entry(f.id.as_str()).or_insert(f);
    }
    let ids: Vec<&str> = first.keys().copied().collect();
    let at: BTreeMap<&str, usize> = ids.iter().enumerate().map(|(i, id)| (*id, i)).collect();
    let n = ids.len();

    // waits[i]: the features i waits for; an unknown id is not a link
    let mut waits: Vec<BTreeSet<usize>> = vec![BTreeSet::new(); n];
    for (i, id) in ids.iter().enumerate() {
        for d in &first[id].depends_on {
            if let Some(&j) = at.get(d.as_str()) {
                waits[i].insert(j);
            }
        }
    }

    // every feature reachable from `start` by one or more waits (no looping: a visited set)
    let reach = |start: usize| -> BTreeSet<usize> {
        let mut seen = BTreeSet::new();
        let mut todo: Vec<usize> = waits[start].iter().copied().collect();
        while let Some(j) = todo.pop() {
            if seen.insert(j) {
                todo.extend(waits[j].iter().copied());
            }
        }
        seen
    };

    // loops: the features that can reach themselves; each loop (strongly connected set) is reported once
    let mut cycles: Vec<Vec<String>> = Vec::new();
    let mut in_cycle = vec![false; n];
    for i in 0..n {
        if in_cycle[i] {
            continue;
        }
        let r = reach(i);
        if !r.contains(&i) {
            continue;
        }
        let members: Vec<usize> = r.iter().copied().filter(|&j| j == i || reach(j).contains(&i)).collect();
        for &m in &members {
            in_cycle[m] = true;
        }
        cycles.push(members.iter().map(|&m| ids[m].to_string()).collect());
    }

    // groups: the sets linked by waits, each ordered so that what a feature waits for comes first
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for i in 0..n {
        for &j in &waits[i] {
            adj[i].push(j);
            adj[j].push(i);
        }
    }
    let mut seen = vec![false; n];
    let mut groups: Vec<Vec<String>> = Vec::new();
    for start in 0..n {
        if seen[start] {
            continue;
        }
        let mut comp = Vec::new();
        let mut todo = vec![start];
        seen[start] = true;
        while let Some(v) = todo.pop() {
            comp.push(v);
            for &w in &adj[v] {
                if !seen[w] {
                    seen[w] = true;
                    todo.push(w);
                }
            }
        }
        comp.sort_unstable();
        // place the ready features (every wait placed) lowest id first; what never gets ready is a loop, placed last by id
        let mut placed: Vec<usize> = Vec::new();
        loop {
            let next = comp.iter().copied().find(|v| !placed.contains(v) && waits[*v].iter().all(|w| placed.contains(w)));
            match next {
                Some(v) => placed.push(v),
                None => break,
            }
        }
        for &v in &comp {
            if !placed.contains(&v) {
                placed.push(v);
            }
        }
        groups.push(placed.iter().map(|&v| ids[v].to_string()).collect());
    }
    groups.sort();
    Plan { groups, cycles }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn f(id: &str, deps: &[&str]) -> PlanFeature {
        PlanFeature { id: id.into(), depends_on: deps.iter().map(|d| d.to_string()).collect() }
    }

    fn g(groups: &[&[&str]]) -> Vec<Vec<String>> {
        groups.iter().map(|grp| grp.iter().map(|s| s.to_string()).collect()).collect()
    }

    #[test]
    fn no_features_give_no_groups_and_no_cycles() {
        assert_eq!(plan_groups(&[]), Plan::default());
    }

    #[test]
    fn independent_features_are_separate_groups_sorted_by_id() {
        let p = plan_groups(&[f("b", &[]), f("a", &[])]);
        assert_eq!(p.groups, g(&[&["a"], &["b"]]));
        assert!(p.cycles.is_empty());
    }

    #[test]
    fn a_chain_is_one_group_in_the_order_to_do_it() {
        let p = plan_groups(&[f("c", &["b"]), f("b", &["a"]), f("a", &[])]);
        assert_eq!(p.groups, g(&[&["a", "b", "c"]]));
        assert!(p.cycles.is_empty());
    }

    #[test]
    fn a_diamond_is_one_group_with_the_root_first_and_the_join_last() {
        let p = plan_groups(&[f("d", &["b", "c"]), f("c", &["a"]), f("b", &["a"]), f("a", &[])]);
        assert_eq!(p.groups, g(&[&["a", "b", "c", "d"]]));
        assert!(p.cycles.is_empty());
    }

    #[test]
    fn a_loop_is_reported_as_a_cycle_and_nothing_loops_forever() {
        let p = plan_groups(&[f("a", &["b"]), f("b", &["a"]), f("c", &[])]);
        assert_eq!(p.groups, g(&[&["a", "b"], &["c"]]));
        assert_eq!(p.cycles, g(&[&["a", "b"]]));
    }

    #[test]
    fn a_feature_that_waits_on_itself_is_a_loop_of_one() {
        let p = plan_groups(&[f("a", &["a"])]);
        assert_eq!(p.groups, g(&[&["a"]]));
        assert_eq!(p.cycles, g(&[&["a"]]));
    }

    #[test]
    fn a_link_to_an_unknown_feature_is_ignored() {
        let p = plan_groups(&[f("a", &["zzz"])]);
        assert_eq!(p.groups, g(&[&["a"]]));
        assert!(p.cycles.is_empty());
    }

    #[test]
    fn a_feature_that_waits_on_a_loop_joins_the_loop_group_and_is_not_itself_a_loop() {
        let p = plan_groups(&[f("a", &["c"]), f("b", &["a"]), f("c", &["a"])]);
        assert_eq!(p.groups, g(&[&["a", "b", "c"]]));
        assert_eq!(p.cycles, g(&[&["a", "c"]]));
    }

    #[test]
    fn a_repeated_id_keeps_its_first_entry() {
        let p = plan_groups(&[f("a", &[]), f("a", &["b"]), f("b", &[])]);
        assert_eq!(p.groups, g(&[&["a"], &["b"]]));
    }
}
