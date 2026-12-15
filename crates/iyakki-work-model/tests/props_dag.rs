//! Property tests of the DAG check (`dag::validate`): random graphs from a seeded generator (`sim::Rng`, no new dependency).
//! Acyclic graphs are always accepted in an order that respects every edge; graphs with a cycle are always refused with a cycle whose
//! path is made of real edges.

use iyakki_work_model::sim::Rng;
use iyakki_work_model::*;
use std::collections::BTreeMap;

fn shuffle<T>(rng: &mut Rng, v: &mut [T]) {
    for i in (1..v.len()).rev() {
        let j = rng.below(i as u64 + 1) as usize;
        v.swap(i, j);
    }
}

fn kind(rng: &mut Rng) -> EdgeKind {
    [EdgeKind::Required, EdgeKind::Optional, EdgeKind::OnFailure][rng.below(3) as usize]
}

/// `n` items; each may wait for others with probability `pct`. Acyclic: an item only waits for earlier ones. Otherwise any other item.
fn random_graph(rng: &mut Rng, n: usize, pct: u64, acyclic: bool) -> Vec<WorkSpec> {
    let mut specs = vec![];
    for i in 0..n {
        let mut s = WorkSpec::simple(&format!("n{i}"));
        s.priority = rng.below(256) as u8;
        for j in 0..n {
            let allowed = if acyclic { j < i } else { j != i };
            if allowed && rng.below(100) < pct {
                let k = kind(rng);
                s = s.after(&format!("n{j}"), k);
            }
        }
        specs.push(s);
    }
    shuffle(rng, &mut specs);
    specs
}

fn no_outside(_: &WorkId) -> bool {
    false
}

#[test]
fn every_random_acyclic_graph_is_accepted_in_an_order_that_respects_every_edge() {
    for seed in 0..400u64 {
        let mut rng = Rng::new(seed);
        let n = 1 + rng.below(40) as usize;
        let pct = rng.below(70);
        let specs = random_graph(&mut rng, n, pct, true);
        let order = dag::validate(&specs, &no_outside).unwrap_or_else(|e| panic!("seed {seed}: an acyclic graph was refused: {e}"));
        assert_eq!(order.len(), n, "seed {seed}: every item is in the order once");
        let pos: BTreeMap<&WorkId, usize> = order.iter().enumerate().map(|(i, w)| (w, i)).collect();
        assert_eq!(pos.len(), n, "seed {seed}: no item twice");
        for s in &specs {
            for d in &s.deps {
                assert!(pos[&d.on] < pos[&s.id], "seed {seed}: {} runs before {} which it waits for", s.id, d.on);
            }
        }
        // the first item is a root of the highest priority among the roots
        let roots: Vec<&WorkSpec> = specs.iter().filter(|s| s.deps.is_empty()).collect();
        if let Some(best) = roots.iter().map(|s| s.priority).max() {
            let first = specs.iter().find(|s| s.id == order[0]).unwrap();
            assert!(first.deps.is_empty() && first.priority == best, "seed {seed}: the first item is the best ready one");
        }
    }
}

#[test]
fn every_random_graph_with_a_cycle_is_refused_and_the_path_is_made_of_real_edges() {
    let mut refused = 0;
    for seed in 0..400u64 {
        let mut rng = Rng::new(seed ^ 0xD1CE);
        let n = 2 + rng.below(30) as usize;
        let pct = rng.below(40);
        let mut specs = random_graph(&mut rng, n, pct, false);
        // plant a cycle of length 2..=n among random items: each waits for the next
        let len = 2 + rng.below((n - 1) as u64) as usize;
        let mut nodes: Vec<usize> = (0..n).collect();
        shuffle(&mut rng, &mut nodes);
        let cyc: Vec<usize> = nodes[..len].to_vec();
        for k in 0..len {
            let (a, b) = (cyc[k], cyc[(k + 1) % len]);
            let s = specs.iter_mut().find(|s| s.id == WorkId::new(&format!("n{a}"))).unwrap();
            if !s.deps.iter().any(|d| d.on == WorkId::new(&format!("n{b}"))) {
                s.deps.push(Dep { on: WorkId::new(&format!("n{b}")), kind: EdgeKind::Required });
            }
        }
        let err = dag::validate(&specs, &no_outside).expect_err("a planted cycle must be refused");
        assert_eq!(err.code, ErrorCode::Cycle, "seed {seed}: {err}");
        let text = err.words.strip_prefix("a cycle: ").unwrap_or_else(|| panic!("seed {seed}: the cycle names its path: {err}"));
        let text = text.strip_suffix(" (each waits for the next)").unwrap_or_else(|| panic!("seed {seed}: {err}"));
        let path: Vec<&str> = text.split(" -> ").collect();
        assert!(path.len() >= 2, "seed {seed}: {err}");
        assert_eq!(path.first(), path.last(), "seed {seed}: the path closes: {err}");
        for pair in path.windows(2) {
            let s = specs.iter().find(|s| s.id.as_str() == pair[0]).unwrap_or_else(|| panic!("seed {seed}: {} is not an item", pair[0]));
            assert!(s.deps.iter().any(|d| d.on.as_str() == pair[1]), "seed {seed}: {} does not wait for {} (the path is not made of edges)", pair[0], pair[1]);
        }
        refused += 1;
    }
    assert_eq!(refused, 400);
}

#[test]
fn a_self_wait_and_a_duplicate_and_an_unknown_edge_are_refused_with_their_own_codes() {
    let mut s = WorkSpec::simple("x");
    s.deps.push(Dep { on: WorkId::new("x"), kind: EdgeKind::Required });
    assert_eq!(dag::validate(&[s], &no_outside).unwrap_err().code, ErrorCode::Cycle);
    let a = WorkSpec::simple("a");
    assert_eq!(dag::validate(&[a.clone(), a.clone()], &no_outside).unwrap_err().code, ErrorCode::BadRequest);
    let b = WorkSpec::simple("b").after("ghost", EdgeKind::Required);
    assert_eq!(dag::validate(std::slice::from_ref(&b), &no_outside).unwrap_err().code, ErrorCode::UnknownDep);
    // an edge to an item the master already has is fine
    assert!(dag::validate(std::slice::from_ref(&b), &|w: &WorkId| w.as_str() == "ghost").is_ok());
}
