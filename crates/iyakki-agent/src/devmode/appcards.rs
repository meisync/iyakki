//! The `app.*` cards of the flows a paired computer starts on the device (install, uninstall, clear-data, reset; F-DEVMODE-35).
//! Each flow asks its card first, through the core's one decision ([`iyakki_core_api::devtrust::answer_card`]): a computer at "App development
//! trusted" or full trust answers it, with one audit line (names only: the computer, the card, the app; never the package bytes, a key or
//! a stored value). A computer with no trust level keeps the approval it already had, the scope it was paired with (the line says so):
//! putting the card on the person's screen for such a request needs a pending-card queue that is not written yet.
//! `grant` has no flow here: an app holds exactly its manifest's capabilities (the route answers 501), so there is nothing to ask.

use iyakki_core_api::devtrust::{answer_card, DevLevel, TrustedDevLookup, APP_CARDS};

use super::DevMode;

/// How a card was settled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardWay {
    /// The computer's trust level answered it (audited).
    Trust,
    /// No trust level: the pairing scope stands (audited).
    Scope,
}

/// Whoever settles the cards of the app flows.
pub trait AppCards {
    fn ask(&self, computer: &str, card: &str, app: &str) -> Result<CardWay, String>;
}

/// Run `run` only after `card` was settled for `computer`; a refused card ends the flow with the reason and nothing has run.
pub fn asked<T>(cards: &dyn AppCards, computer: &str, card: &str, app: &str, run: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    if !APP_CARDS.contains(&card) {
        return Err(format!("{card} is not a card of app development"));
    }
    cards.ask(computer, card, app)?;
    run()
}

/// The real cards: the trust list of developer mode, answered through the core.
pub struct DevCards<'a>(pub &'a DevMode);

pub(super) struct Levels<'a>(pub(super) &'a DevMode);

impl TrustedDevLookup for Levels<'_> {
    fn level(&self, computer: &str) -> DevLevel {
        iyakki_shared::devmode_types::trusted::level_of(&self.0.trusted_list(), computer)
    }
    fn note(&self, computer: &str, level: DevLevel, card: &str, app: &str) {
        self.0.log(computer, "", "dev.card.auto", &format!("{card} for {app} answered yes by the {} level", level.word()), true);
    }
    fn secret_class_open(&self) -> bool {
        self.0.secret_class_on()
    }
    fn note_secret_class(&self, computer: &str, card: &str, app: &str) {
        self.0.log(computer, "", "dev.card.secret_class", &format!("{card} for {app} answered yes: the dev image's no-cards switch for secret-class actions is on"), true);
    }
}

impl AppCards for DevCards<'_> {
    fn ask(&self, computer: &str, card: &str, app: &str) -> Result<CardWay, String> {
        if !APP_CARDS.contains(&card) {
            return Err(format!("{card} is not a card of app development"));
        }
        if answer_card(&Levels(self.0), computer, card, app) {
            return Ok(CardWay::Trust);
        }
        self.0.log(computer, "", "dev.card.scope", &format!("{card} for {app}: no trust level, the pairing scope stands"), true);
        Ok(CardWay::Scope)
    }
}
