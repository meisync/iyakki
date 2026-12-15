//! The DAG of work items: is a set of specs a DAG, in which order may it run, and what do an item's edges say right now.

use std::collections::BTreeMap;

use crate::ids::*;
use crate::spec::*;
use crate::state::ItemState;

/// What an item's edges say about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DepVerdict {
    /// Every edge is satisfied.
    Ready,
    /// Something it waits for has not ended.
    Waiting,
    /// A `required` upstream ended without success (failed, expired, poisoned): the item is blocked until a person retries the upstream.
    UpstreamFailed(WorkId),
    /// A `required` upstream was cancelled: the item is cancelled too.
    UpstreamCancelled(WorkId),
    /// An `on_failure` upstream did not fail: the item is not needed.
    NotNeeded,
}

/// Check `new` as an addition to what already exists and give an order in which it can run (every item after all it waits for; among
/// items that are ready together the higher priority first, then the order given).
///
/// Refuses: an id twice in `new`, an edge to an item that is neither in `new` nor known (`exists`), and a cycle (the error names its path).
/// Existing items cannot be part of a cycle with new ones, because an existing item never gains an edge.
pub fn validate(new: &[WorkSpec], exists: &dyn Fn(&WorkId) -> bool) -> WorkResult<Vec<WorkId>> {
    let mut pos: BTreeMap<&WorkId, usize> = BTreeMap::new();
    for (i, s) in new.iter().enumerate() {
        if pos.insert(&s.id, i).is_some() {
            return Err(WorkError::new(ErrorCode::BadRequest, format!("the item {} is there twice", s.id)));
        }
    }
    // edges inside `new`, each counted once
    let mut waits: Vec<Vec<usize>> = vec![vec![]; new.len()];
    for (i, s) in new.iter().enumerate() {
        for d in &s.deps {
            match pos.get(&d.on) {
                Some(&j) if j == i => return Err(WorkError::new(ErrorCode::Cycle, format!("the item {} waits for itself", s.id))),
                Some(&j) => {
                    if !waits[i].contains(&j) {
                        waits[i].push(j);
                    }
                }
                None if exists(&d.on) => {}
                None => return Err(WorkError::new(ErrorCode::UnknownDep, format!("the item {} waits for {}, which does not exist", s.id, d.on))),
            }
        }
    }
    let mut left: Vec<usize> = waits.iter().map(|w| w.len()).collect();
    let mut done = vec![false; new.len()];
    let mut order = Vec::with_capacity(new.len());
    loop {
        let next = (0..new.len()).filter(|&i| !done[i] && left[i] == 0).max_by_key(|&i| (new[i].priority, std::cmp::Reverse(i)));
        let Some(i) = next else { break };
        done[i] = true;
        order.push(new[i].id.clone());
        for (k, w) in waits.iter().enumerate() {
            if !done[k] && w.contains(&i) {
                left[k] -= 1;
            }
        }
    }
    if order.len() < new.len() {
        // every item that is left waits for another one that is left: walk until one comes round again
        let mut at = (0..new.len()).find(|&i| !done[i]).unwrap_or(0);
        let mut path = vec![at];
        loop {
            let Some(&next) = waits[at].iter().find(|&&j| !done[j]) else { break };
            if let Some(start) = path.iter().position(|&p| p == next) {
                let mut names: Vec<String> = path[start..].iter().map(|&p| new[p].id.0.clone()).collect();
                names.push(new[next].id.0.clone());
                return Err(WorkError::new(ErrorCode::Cycle, format!("a cycle: {} (each waits for the next)", names.join(" -> "))));
            }
            path.push(next);
            at = next;
        }
        return Err(WorkError::new(ErrorCode::Cycle, "a cycle"));
    }
    Ok(order)
}

/// What the edges of an item say, given the state of each item they point to (`None`: not known yet, which counts as not ended).
pub fn dep_verdict(deps: &[Dep], state_of: &dyn Fn(&WorkId) -> Option<ItemState>) -> DepVerdict {
    use ItemState::*;
    let mut waiting = false;
    let mut failed = None;
    for d in deps {
        let st = state_of(&d.on);
        match (d.kind, st) {
            (EdgeKind::Required, Some(Succeeded)) => {}
            (EdgeKind::Required, Some(Cancelled)) => return DepVerdict::UpstreamCancelled(d.on.clone()),
            (EdgeKind::Required, Some(Failed | Expired | Poisoned)) => failed = failed.or(Some(d.on.clone())),
            (EdgeKind::Optional, Some(s)) if s.is_final() => {}
            (EdgeKind::OnFailure, Some(Failed | Expired | Poisoned)) => {}
            (EdgeKind::OnFailure, Some(Succeeded | Cancelled)) => return DepVerdict::NotNeeded,
            _ => waiting = true,
        }
    }
    match (failed, waiting) {
        (Some(w), _) => DepVerdict::UpstreamFailed(w),
        (None, true) => DepVerdict::Waiting,
        (None, false) => DepVerdict::Ready,
    }
}
