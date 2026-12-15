//! "Keep this phone signed in" (D-CONN-1, docs/development/ALPHA-8-DECISIONS.md): a DEVICE-BOUND RESUME TICKET, never the password.
//!
//! After a successful password sign-in with the box ticked, the computer issues a ticket for one (person, device): 256 random bits, shown to the
//! device once and kept here only as a SHA-256 hash with its times. The device proves its own key on the connection first (the signed challenge of
//! `clientlink`), then presents the ticket; the ticket row is looked up by the proven device id, so a ticket carried to another device finds nothing.
//!
//! Rules, each with a test (`resume_tests.rs`):
//! * 14 days by default (an administrator may shorten it, 0 turns it off), sliding from each use, never longer than [`HARD_MAX_DAYS`] after the
//!   password sign-in that began the chain.
//! * Every use ROTATES the ticket. An old ticket shown again is a copy or a theft: the whole chain ends and the password is asked.
//! * The account's credential stamp is stored with the ticket: a password change (or a removed account) ends it.
//! * Removing the device, signing the device out, signing everyone out and expiry end it; a new password sign-in replaces it.
//! * File `<data>/client/resume.json`, mode 0600, under the same lock as the other client files. A write that fails means the ticket was not issued
//!   or spent: fail closed.
//! * `signouts.json` holds a counter per device (and one for "everywhere") that an open session compares with the value it began with; a changed
//!   counter ends the session within a second.

use super::{folder, hash, lock, random_hex, same, write_private};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Days a ticket lasts when nobody set otherwise.
pub const DEFAULT_DAYS: i64 = 14;
/// The longest a chain of tickets lives after the password sign-in that began it.
pub const HARD_MAX_DAYS: i64 = 30;
const DAY: i64 = 86_400;
const MAX_ROWS: usize = 64;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Row {
    person: String,
    device: String,
    hash: String,
    /// The hash before the last rotation: showing it again is a replay.
    #[serde(default)]
    prev: Option<String>,
    /// The credential stamp of the account when the chain began.
    stamp: String,
    /// When the chain began (the password sign-in).
    started: i64,
    /// When the ticket was last issued (issue or rotation).
    issued: i64,
}

/// A fresh ticket, to hand to the device once.
pub struct Issued {
    pub ticket: String,
    /// When it stops working unless it is used before (never later than the hard maximum).
    pub until: i64,
}

impl std::fmt::Debug for Issued {
    // never the ticket
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Issued(until {})", self.until)
    }
}

/// A ticket that was accepted: who it is for and the next ticket.
pub struct Resumed {
    pub person: String,
    pub ticket: String,
    pub until: i64,
}

impl std::fmt::Debug for Resumed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Resumed({}, until {})", self.person, self.until)
    }
}

/// What the lists show about a ticket: never the ticket, never its hash.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    pub device: String,
    pub person: String,
    pub until: i64,
}

/// Why a ticket was not accepted. The codes of the wire are [`ResumeError::code`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResumeError {
    /// No such ticket for this device (also: a ticket of another device).
    Unknown,
    Expired,
    /// The password changed or the account is gone.
    Changed,
    /// An old ticket was shown again: the chain was ended.
    Replayed,
    /// An administrator turned resuming off.
    Off,
}

impl ResumeError {
    pub fn code(self) -> &'static str {
        match self {
            ResumeError::Unknown => "ticket_unknown",
            ResumeError::Expired => "ticket_expired",
            ResumeError::Changed => "ticket_changed",
            ResumeError::Replayed => "ticket_replayed",
            ResumeError::Off => "ticket_off",
        }
    }

    /// Plain words for the person; the page then asks for the password.
    pub fn words(self) -> &'static str {
        match self {
            ResumeError::Unknown => "This phone is not kept signed in any more. Sign in with your password.",
            ResumeError::Expired => "Staying signed in ran out. Sign in with your password.",
            ResumeError::Changed => "Your password changed, so this phone was signed out. Sign in with your password.",
            ResumeError::Replayed => "That sign-in key was used twice, so it was cancelled to be safe. Sign in with your password.",
            ResumeError::Off => "The administrator of this computer turned off staying signed in. Sign in with your password.",
        }
    }
}

/// Days a ticket lasts now (0: staying signed in is off).
pub fn days(data: &Path) -> i64 {
    match std::fs::read_to_string(folder(data).join("resume-days")).ok().and_then(|t| t.trim().parse::<i64>().ok()) {
        Some(n) => n.clamp(0, HARD_MAX_DAYS),
        None => DEFAULT_DAYS,
    }
}

/// An administrator's limit: 0 to [`HARD_MAX_DAYS`] days (0 turns staying signed in off).
pub fn set_days(data: &Path, n: i64) -> Result<(), String> {
    if !(0..=HARD_MAX_DAYS).contains(&n) {
        return Err(format!("staying signed in lasts 0 to {HARD_MAX_DAYS} days (0 is off)"));
    }
    let _g = lock(data);
    write_private(&folder(data).join("resume-days"), format!("{n}\n").as_bytes())
}

fn read_rows(data: &Path) -> Vec<Row> {
    std::fs::read(folder(data).join("resume.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write_rows(data: &Path, rows: &[Row]) -> Result<(), String> {
    write_private(&folder(data).join("resume.json"), serde_json::to_string(rows).map_err(|e| e.to_string())?.as_bytes())
}

fn until_of(r: &Row, days: i64) -> i64 {
    (r.issued + days * DAY).min(r.started + HARD_MAX_DAYS * DAY)
}

/// Issue a ticket for (`person`, `device`) after a password sign-in. A ticket the pair had is replaced.
pub fn issue(data: &Path, person: &str, device: &str, stamp: &str, now: i64) -> Result<Issued, String> {
    let n = days(data);
    if n == 0 {
        return Err("The administrator of this computer turned off staying signed in.".into());
    }
    let _g = lock(data);
    let mut rows = read_rows(data);
    rows.retain(|r| !(r.device == device && r.person == person) && until_of(r, n) > now);
    if rows.len() >= MAX_ROWS {
        return Err("too many phones are kept signed in: sign one out first".into());
    }
    let ticket = random_hex(32)?;
    let row = Row { person: person.into(), device: device.into(), hash: hash(&ticket), prev: None, stamp: stamp.into(), started: now, issued: now };
    let until = until_of(&row, n);
    rows.push(row);
    write_rows(data, &rows)?;
    Ok(Issued { ticket, until })
}

/// Use a ticket on a connection whose device key was proven as `device`. `stamp_of(person)` is the account's credential stamp now (none: the account
/// is gone). On success the old ticket is spent and a new one is returned; every refusal that ends the chain removes it.
pub fn redeem(data: &Path, device: &str, ticket: &str, stamp_of: &dyn Fn(&str) -> Option<String>, now: i64) -> Result<Resumed, ResumeError> {
    let n = days(data);
    if n == 0 {
        return Err(ResumeError::Off);
    }
    let _g = lock(data);
    let mut rows = read_rows(data);
    let h = hash(ticket);
    let Some(i) = rows.iter().position(|r| r.device == device) else { return Err(ResumeError::Unknown) };
    let row = rows[i].clone();
    if let Some(prev) = &row.prev {
        if same(prev, &h) {
            rows.remove(i);
            write_rows(data, &rows).map_err(|_| ResumeError::Unknown)?;
            return Err(ResumeError::Replayed);
        }
    }
    if !same(&row.hash, &h) {
        return Err(ResumeError::Unknown);
    }
    if until_of(&row, n) <= now {
        rows.remove(i);
        let _ = write_rows(data, &rows);
        return Err(ResumeError::Expired);
    }
    if stamp_of(&row.person).as_deref() != Some(row.stamp.as_str()) {
        rows.remove(i);
        let _ = write_rows(data, &rows);
        return Err(ResumeError::Changed);
    }
    let next = random_hex(32).map_err(|_| ResumeError::Unknown)?;
    rows[i].prev = Some(row.hash);
    rows[i].hash = hash(&next);
    rows[i].issued = now;
    let until = until_of(&rows[i], n);
    // not written down means not spent: fail closed
    write_rows(data, &rows).map_err(|_| ResumeError::Unknown)?;
    Ok(Resumed { person: row.person, ticket: next, until })
}

/// Is `device` kept signed in, and until when (none when it is not or the ticket ran out)?
pub fn info(data: &Path, device: &str, now: i64) -> Option<Info> {
    list(data, now).into_iter().find(|i| i.device == device)
}

/// Every ticket that still counts, as what a list may show.
pub fn list(data: &Path, now: i64) -> Vec<Info> {
    let n = days(data);
    if n == 0 {
        return Vec::new();
    }
    read_rows(data).iter().filter(|r| until_of(r, n) > now).map(|r| Info { device: r.device.clone(), person: r.person.clone(), until: until_of(r, n) }).collect()
}

fn forget_where(data: &Path, f: &dyn Fn(&Row) -> bool) -> usize {
    let _g = lock(data);
    let mut rows = read_rows(data);
    let before = rows.len();
    rows.retain(|r| !f(r));
    let gone = before - rows.len();
    if gone > 0 && write_rows(data, &rows).is_err() {
        // could not write the shorter list: empty it rather than leave a ticket the person ended
        let _ = write_rows(data, &[]);
    }
    gone
}

/// End the ticket of one device. True when it had one.
pub fn forget_device(data: &Path, device: &str) -> bool {
    forget_where(data, &|r| r.device == device) > 0
}

/// End every ticket of one person (a password change, an account removed). How many.
pub fn forget_person(data: &Path, person: &str) -> usize {
    forget_where(data, &|r| r.person == person)
}

/// End every ticket ("Sign out everywhere"). How many.
pub fn forget_all(data: &Path) -> usize {
    forget_where(data, &|_| true)
}

// ------------------------------------------------------------------------------------------------------------------ sign-out marks

fn read_marks(data: &Path) -> std::collections::BTreeMap<String, u64> {
    std::fs::read(folder(data).join("signouts.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

/// A number that changes whenever `device` is signed out (or everyone is). A session notes it when it begins and ends when it differs.
pub fn signout_mark(data: &Path, device: &str) -> u64 {
    let m = read_marks(data);
    m.get(device).copied().unwrap_or(0).wrapping_add(m.get("*").copied().unwrap_or(0).wrapping_mul(1_000_003))
}

fn bump(data: &Path, key: &str) {
    let _g = lock(data);
    let mut m = read_marks(data);
    *m.entry(key.to_string()).or_insert(0) += 1;
    if m.len() > 256 {
        // keep the file small: devices that were signed out long ago do not matter (a session of theirs ended with the change)
        let keep: Vec<String> = m.keys().take(m.len() - 256).cloned().filter(|k| k != "*").collect();
        for k in keep {
            m.remove(&k);
        }
    }
    let _ = write_private(&folder(data).join("signouts.json"), serde_json::to_string(&m).unwrap_or_default().as_bytes());
}

/// Sign one device out: its ticket ends and an open session of it closes within a second. The device stays added.
pub fn sign_out_device(data: &Path, device: &str) -> bool {
    let had = forget_device(data, device);
    bump(data, device);
    had
}

/// Sign every device out. How many tickets ended.
pub fn sign_out_all(data: &Path) -> usize {
    let n = forget_all(data);
    bump(data, "*");
    n
}

/// "20 Dec 2026": a date for a list (UTC, English month names, no time of day).
pub fn date_words(unix: i64) -> String {
    const M: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (y, m, d) = iyakki_clock::civil(unix.div_euclid(DAY));
    format!("{d} {} {y}", M[(m as usize).clamp(1, 12) - 1])
}

/// What a session opened by a resume ticket is told when a card is up and its key or click was dropped (D-CONN-2).
pub const NO_APPROVALS_SENTENCE: &str = "This session cannot answer approval cards: answer them on the computer.";
