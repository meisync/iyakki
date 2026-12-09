//! What a paired computer may answer on the person's behalf, by trust level (D-DEV-TRUST-1, KI-5920).
//!
//! Three levels, ordered: [`DevLevel::Default`] answers nothing (the person presses every card); [`DevLevel::App`] ("App development trusted")
//! answers only the cards of app development (install, remove, open, push a tile app that developer mode installed, its grants, clear-data,
//! reset, logs, the developer's own namespace); [`DevLevel::Os`] ("Trusted dev computer", OS development) answers every card a person could
//! answer except the never-list. Turning a switch on is person-only at the screen and is not decided here.
//!
//! The never-list holds at BOTH levels: entering or revealing a secret or vault item, licence consent, erasing or formatting a disk, the trust
//! switch itself, who may sign in and account passwords. An unknown card name is refused (fail closed). Pure functions, no I/O.

/// How far a paired computer is trusted. Ordered: `Default < App < Os`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum DevLevel {
    #[default]
    Default,
    App,
    Os,
}

impl DevLevel {
    pub fn word(self) -> &'static str {
        match self {
            DevLevel::Default => "default",
            DevLevel::App => "app development",
            DevLevel::Os => "os development",
        }
    }
}

/// The cards of app development (what the `App` level may answer).
pub const APP_CARDS: &[&str] = &["app.install", "app.uninstall", "app.open", "app.push", "app.grant", "app.clear_data", "app.reset", "app.logs", "kube.devnamespace"];

/// Cards that no dev connection answers, at any level.
pub fn never_answerable(card: &str) -> bool {
    const PARTS: &[&str] = &["vault", "secret", "licen", "trust", "password", "passwd", "signin", "sign_in", "account", "users.", "disk.install", "disk.partition", "disk.unlock", "erase", "format"];
    let c = card.to_ascii_lowercase();
    PARTS.iter().any(|p| c.contains(p))
}

/// May a computer at `level` answer the card `card`?
pub fn may_answer(level: DevLevel, card: &str) -> bool {
    if never_answerable(card) {
        return false;
    }
    match level {
        DevLevel::Default => false,
        DevLevel::App => APP_CARDS.contains(&card),
        // a card name this release does not know is refused (fail closed)
        DevLevel::Os => APP_CARDS.contains(&card) || crate::appcaps::lookup(card).is_some(),
    }
}

/// Who answers cards for a paired computer, and where the audit line goes. The real one reads the trusted-computer store.
pub trait TrustedDevLookup: Send + Sync {
    fn level(&self, computer: &str) -> DevLevel;
    /// One audit line per answered card: names only (card, level, requester, app), never a secret or a code.
    fn note(&self, computer: &str, level: DevLevel, card: &str, app: &str);
}

/// The one decision for a card a paired computer answers (a key it sent, or a flow it started such as an app install): is it allowed at the
/// computer's level, and if so one audit line (names only). `false` means the person must answer. Used by the gesture card and by the flows.
pub fn answer_card(lookup: &dyn TrustedDevLookup, computer: &str, card: &str, app: &str) -> bool {
    let level = lookup.level(computer);
    if !may_answer(level, card) {
        return false;
    }
    lookup.note(computer, level, card, app);
    true
}

#[cfg(test)]
mod tests;
