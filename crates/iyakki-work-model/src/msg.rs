//! The messages between a master and its hosts. They ride inside the fleet's existing sealed envelope (kind `work`, the group key, the
//! nonce and the signature of `fleet_hub`): this crate adds no crypto and changes no existing message.
//!
//! Every message from the master carries its **term**; a host ignores a lower term than the highest it has seen. Every message about a
//! lease carries the item and its **fence**. A message may arrive twice, late or not at all: each one is safe to repeat.

use serde::{Deserialize, Serialize};

use crate::command::Suggestion;
use crate::ids::*;
use crate::spec::*;

/// The protocol versions this crate speaks, lowest and highest.
pub const PROTOCOL_VERSIONS: (u16, u16) = (1, 1);

/// The highest version both sides speak.
pub fn negotiate(mine: (u16, u16), theirs: (u16, u16)) -> WorkResult<u16> {
    let hi = mine.1.min(theirs.1);
    let lo = mine.0.max(theirs.0);
    if mine.0 > mine.1 || theirs.0 > theirs.1 || lo > hi {
        return Err(WorkError::new(ErrorCode::VersionMismatch, format!("no common version: this side speaks {} to {}, the other {} to {}", mine.0, mine.1, theirs.0, theirs.1)));
    }
    Ok(hi)
}

/// What a result is: a digest and a size. The bytes (a Git bundle, a log, a test report) travel apart, in chunks, by this digest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResultRef {
    pub digest: Digest,
    #[serde(default)]
    pub size: u64,
    /// One line for people (`42 passed, 0 failed`).
    #[serde(default)]
    pub summary: String,
}

/// The approval card an item waits on, as the master may know it: an id and one line. Never the content the card protects.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Card {
    pub id: String,
    pub summary: String,
}

/// One lease, as the host gets it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaseGrant {
    pub work: WorkId,
    pub fence: Fence,
    /// Renew before this many of the host's own ticks pass without an answer from the master, or stop working.
    pub ttl: u64,
    pub spec: WorkSpec,
}

/// What a host sends, with the master term it believes in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FromHost {
    pub term: u32,
    pub host: HostId,
    pub msg: HostMsg,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HostMsg {
    /// First contact, and after a restart.
    Hello { caps: HostCaps, versions: (u16, u16) },
    /// "I am hungry": pull. The answer is an `offer` with 0 to n leases.
    WantWork { free_slots: u32, caps: HostCaps },
    /// The host took the lease and is about to run it.
    Start { work: WorkId, fence: Fence },
    /// Heartbeat of the leases the host holds.
    Renew { leases: Vec<(WorkId, Fence)> },
    /// How it is going. `host_seq` rises by one per message of a lease; cost and tokens are totals of this lease so far.
    Progress { work: WorkId, fence: Fence, host_seq: u64, text: String, pct: u8, cost_cents: u64, tokens: u64 },
    /// A card waits for the person on the host.
    NeedsApproval { work: WorkId, fence: Fence, card: Card },
    /// The person on the host answered the card with this id (or the host's own modes did). It names the card, so an answer that
    /// overtakes its own `needs_approval` on the way is still understood, and a late copy of the card is not taken for a new one.
    ApprovalAnswered { work: WorkId, fence: Fence, card: String, approved: bool },
    Complete { work: WorkId, fence: Fence, result: ResultRef },
    Fail { work: WorkId, fence: Fence, words: String, retryable: bool },
    /// "Not me", in words. The item goes to somebody else and is not offered to this host again.
    Decline { work: WorkId, fence: Fence, words: String },
    /// The host finishes what it has and takes nothing new (before an update or a shutdown).
    Drain { on: bool },
    /// Advice from the host about its own lease (F-FLEET-28). The master records it as a suggestion; it changes no state.
    /// `id` is the host's own name for it (repeating it changes nothing).
    Advise { work: WorkId, fence: Fence, id: String, text: String },
    /// One chunk of the log of a finished job (F-FLEET-39): sent after the `complete` was acknowledged, by the host that completed, for
    /// the digest and size the result named. `data` is the chunk's bytes as lower-case hex (a chunk can cut a character in two). The master
    /// answers with `log_have`. Repeating a chunk changes nothing.
    LogChunk { work: WorkId, fence: Fence, digest: Digest, size: u64, chunk: u32, index: u32, data: String },
    #[serde(other)]
    Unknown,
}

/// The largest log the master keeps for one item (bytes).
pub const MAX_LOG_BYTES: u64 = 128 * 1024;
/// Bytes of a log in one chunk (the hex form is twice this).
pub const LOG_CHUNK: u32 = 8 * 1024;

/// What the master answered about a lease message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Accepted,
    /// The same message was accepted before: nothing changed, and the host may forget it.
    Duplicate,
    /// The lease is not the item's lease any more: stop, and throw the work of this lease away.
    Stale,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AckOf {
    Start,
    Approval,
    Complete,
    Fail,
    Decline,
    Advise,
}

/// What the master wants of a lease that is still good.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Directive {
    Continue,
    /// Keep the lease, stop the work until `continue` comes.
    Pause,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MasterMsg {
    Welcome { term: u32, version: u16 },
    /// Leases: the answer to `want_work`, or a push. `retry_after` > 0: ask again after that many ticks, not before.
    Offer { term: u32, leases: Vec<LeaseGrant>, retry_after: u64 },
    RenewAck { term: u32, live: Vec<(WorkId, Fence, Directive)>, stale: Vec<(WorkId, Fence)>, suggestions: Vec<Suggestion> },
    Ack { term: u32, of: AckOf, work: WorkId, fence: Fence, verdict: Verdict },
    /// The lease ended on the master's side (cancelled, expired, taken away): stop now. Best effort; the renew answer says it again.
    Revoke { term: u32, work: WorkId, fence: Fence },
    Refused { term: u32, error: WorkError },
    /// How far the log of `work` got on the master (F-FLEET-39): `next` is the first chunk it does not have, `None` when it holds the whole
    /// log and the digest matched.
    LogHave { term: u32, work: WorkId, digest: Digest, next: Option<u32> },
    #[serde(other)]
    Unknown,
}

impl MasterMsg {
    pub fn term(&self) -> Option<u32> {
        match self {
            MasterMsg::Welcome { term, .. } | MasterMsg::Offer { term, .. } | MasterMsg::RenewAck { term, .. } | MasterMsg::Ack { term, .. } | MasterMsg::Revoke { term, .. } | MasterMsg::Refused { term, .. } | MasterMsg::LogHave { term, .. } => Some(*term),
            MasterMsg::Unknown => None,
        }
    }
}
