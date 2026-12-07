//! Names, counters and the error every call returns.

use serde::{Deserialize, Serialize};

/// A count of the caller's own monotonic steps. Never a wall clock, never compared between two machines.
pub type Tick = u64;

macro_rules! name_type {
    ($(#[$m:meta])* $n:ident) => {
        $(#[$m])*
        #[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $n(pub String);
        impl $n {
            pub fn new(s: &str) -> $n {
                $n(s.to_string())
            }
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
        impl std::fmt::Display for $n {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

name_type!(
    /// The id of a work item: chosen by whoever makes the item, unique in a fleet, never reused.
    WorkId
);
name_type!(
    /// A member of the fleet (the public signing key's short form in the real system).
    HostId
);
name_type!(
    /// A proposed DAG of work items.
    PlanId
);
name_type!(
    /// The caller's own key for "this is the same request": a second assign with the same key makes nothing new.
    IdemKey
);
name_type!(
    /// The digest of a result or a bundle, as `sha256:<64 hex digits>`. This crate compares digests; it never computes one.
    Digest
);

/// The fencing token of a lease. Every lease of every item gets a larger one than any before it (the master's term first, then a counter), so
/// "is this the newest lease?" is one comparison and a host that slept through a re-lease can never win with its old token.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Fence {
    pub term: u32,
    pub n: u64,
}

/// The codes of [`WorkError`]. They are part of the wire format: a code is never renamed or reused; a reader that meets a code it does not
/// know reads `unknown`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    BadRequest,
    TooLarge,
    UnknownWork,
    UnknownHost,
    UnknownPlan,
    IdemConflict,
    Cycle,
    UnknownDep,
    QueueFull,
    StaleFence,
    StaleTerm,
    WrongState,
    NotAllowed,
    NeedsGrant,
    RateLimited,
    VersionMismatch,
    Deposed,
    Corrupt,
    NewerSchema,
    #[serde(other)]
    Unknown,
}

/// What a refused call says: a code for programs and words for people. Never a secret, never the content of a work item.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkError {
    pub code: ErrorCode,
    pub words: String,
}

impl WorkError {
    pub fn new(code: ErrorCode, words: impl Into<String>) -> WorkError {
        WorkError { code, words: words.into() }
    }
}

impl std::fmt::Display for WorkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {}", self.code, self.words)
    }
}

pub type WorkResult<T> = Result<T, WorkError>;

/// A name that may travel: 1 to `max` bytes of ASCII letters, digits and `. _ / - :`.
pub fn check_name(what: &str, s: &str, max: usize) -> WorkResult<()> {
    if s.is_empty() || s.len() > max {
        return Err(WorkError::new(if s.len() > max { ErrorCode::TooLarge } else { ErrorCode::BadRequest }, format!("{what}: 1 to {max} characters")));
    }
    if !s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '/' | '-' | ':')) {
        return Err(WorkError::new(ErrorCode::BadRequest, format!("{what}: letters, digits and . _ / - : only")));
    }
    Ok(())
}

/// Text for a person: at most `max` bytes, no control characters except a line break.
pub fn check_text(what: &str, s: &str, max: usize) -> WorkResult<()> {
    if s.len() > max {
        return Err(WorkError::new(ErrorCode::TooLarge, format!("{what}: at most {max} bytes")));
    }
    if s.chars().any(|c| c.is_control() && c != '\n') {
        return Err(WorkError::new(ErrorCode::BadRequest, format!("{what}: odd characters")));
    }
    Ok(())
}

/// `sha256:` and 64 lowercase hex digits.
pub fn check_digest(d: &Digest) -> WorkResult<()> {
    match d.0.strip_prefix("sha256:") {
        Some(h) if h.len() == 64 && h.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')) => Ok(()),
        _ => Err(WorkError::new(ErrorCode::BadRequest, "a digest is sha256: and 64 lowercase hex digits")),
    }
}

/// Cut `s` to at most `max` bytes on a character boundary; `true` when something was cut.
pub fn cut(s: &str, max: usize) -> (String, bool) {
    if s.len() <= max {
        return (s.to_string(), false);
    }
    let mut end = max;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    (s[..end].to_string(), true)
}
