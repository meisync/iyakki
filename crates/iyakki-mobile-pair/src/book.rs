//! The instance's book of pairing offers that are open: each can be used once, runs out by itself, and can be cancelled before it is
//! used. Only the SHA-256 of a token is kept, so reading the book (or a copy of its memory) gives nobody a token to pair with.
//!
//! This is the pure rule set, in memory, with the time handed in. On a device the same rules are kept by the client link's token file
//! (`iyakki-shared::clientlink`: `create_token`, `redeem_token`); the book adds cancelling one offer and telling "cancelled" from
//! "unknown", and is what the device wiring is tested against. A phone that was paired is cut off by revoking its device entry, which
//! is the client link's `revoke_device`, not this book.

use sha2::{Digest, Sha256};

/// Offers that may be open at once.
pub const MAX_OPEN: usize = 8;
/// The shortest and longest life of an offer, seconds.
pub const TTL_MIN: u64 = 30;
pub const TTL_MAX: u64 = 900;
/// Used, cancelled and run-out entries are remembered this long after their expiry, so a second try gets the true reason.
const KEEP_SECS: u64 = 600;
const MAX_ROWS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Open,
    Used,
    Cancelled,
}

#[derive(Debug, Clone)]
struct Row {
    hash: [u8; 32],
    by: String,
    expires: u64,
    state: State,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BookError {
    /// [`MAX_OPEN`] offers are open already.
    TooManyOpen,
    /// This token was offered before.
    Duplicate,
    Unknown,
    Used,
    Expired,
    Cancelled,
}

/// The short public name of an offer (the first 8 bytes of its token's hash), for the list in Settings and for cancelling.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OfferId(pub [u8; 8]);

#[derive(Debug, Default)]
pub struct OfferBook {
    rows: Vec<Row>,
}

fn hash(token: &[u8; 32]) -> [u8; 32] {
    Sha256::digest(token).into()
}

fn id_of(hash: &[u8; 32]) -> OfferId {
    let mut id = [0u8; 8];
    id.copy_from_slice(&hash[..8]);
    OfferId(id)
}

impl OfferBook {
    pub fn new() -> OfferBook {
        OfferBook::default()
    }

    fn sweep(&mut self, now: u64) {
        self.rows.retain(|r| r.expires + KEEP_SECS > now);
        if self.rows.len() >= MAX_ROWS {
            // make room for one more: drop the oldest closed entries; open ones are bounded by MAX_OPEN
            let mut extra = self.rows.len() + 1 - MAX_ROWS;
            self.rows.retain(|r| {
                if extra > 0 && r.state != State::Open {
                    extra -= 1;
                    return false;
                }
                true
            });
        }
    }

    /// Note a new offer. `token` is 32 random bytes from the caller; `by` is who made it (for the audit line); `ttl` is clamped to
    /// [`TTL_MIN`]..[`TTL_MAX`]. Gives the offer's id and the time it runs out.
    pub fn issue(&mut self, token: &[u8; 32], by: &str, now: u64, ttl: u64) -> Result<(OfferId, u64), BookError> {
        self.sweep(now);
        let h = hash(token);
        if self.rows.iter().any(|r| r.hash == h) {
            return Err(BookError::Duplicate);
        }
        if self.open(now) >= MAX_OPEN {
            return Err(BookError::TooManyOpen);
        }
        let expires = now + ttl.clamp(TTL_MIN, TTL_MAX);
        self.rows.push(Row { hash: h, by: by.chars().filter(|c| !c.is_control()).take(80).collect(), expires, state: State::Open });
        Ok((id_of(&h), expires))
    }

    /// Use a token: once, and only before it runs out. Gives who made the offer.
    pub fn redeem(&mut self, token: &[u8; 32], now: u64) -> Result<String, BookError> {
        let h = hash(token);
        let row = self.rows.iter_mut().find(|r| r.hash == h).ok_or(BookError::Unknown)?;
        match row.state {
            State::Used => Err(BookError::Used),
            State::Cancelled => Err(BookError::Cancelled),
            State::Open if now >= row.expires => Err(BookError::Expired),
            State::Open => {
                row.state = State::Used;
                Ok(row.by.clone())
            }
        }
    }

    /// Take an open offer back. `true` when it was open and is now cancelled.
    pub fn cancel(&mut self, id: OfferId, now: u64) -> bool {
        match self.rows.iter_mut().find(|r| id_of(&r.hash) == id && r.state == State::Open && now < r.expires) {
            Some(r) => {
                r.state = State::Cancelled;
                true
            }
            None => false,
        }
    }

    /// Take every open offer back (the switch was turned off). Gives how many.
    pub fn cancel_all(&mut self, now: u64) -> usize {
        let mut n = 0;
        for r in self.rows.iter_mut().filter(|r| r.state == State::Open && now < r.expires) {
            r.state = State::Cancelled;
            n += 1;
        }
        n
    }

    /// How many offers can still be used.
    pub fn open(&self, now: u64) -> usize {
        self.rows.iter().filter(|r| r.state == State::Open && now < r.expires).count()
    }

    /// The open offers for the list in Settings: id, who made it, when it runs out.
    pub fn list(&self, now: u64) -> Vec<(OfferId, String, u64)> {
        self.rows.iter().filter(|r| r.state == State::Open && now < r.expires).map(|r| (id_of(&r.hash), r.by.clone(), r.expires)).collect()
    }
}
