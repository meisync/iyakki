//! Settings area `models` on the UI SDK (lane S8 of `docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`): nine panels, each a `SettingsPanel` over its own port in
//! [`ports`]: Models ([`models::ModelsPanel`], `tab:models`), Model host ([`modelhost::ModelHostPanel`], `tab:modelhost`, item `modelhost:`), Model options
//! ([`modelopts::ModelOptsPanel`], `tab:modelopts`), Lemonade models ([`lemonade::LemonadePanel`], `tab:lemonade`), Google Gemini ([`gemini::GeminiPanel`],
//! `tab:gemini`), Documents ([`rag::RagPanel`], `tab:rag`), Order of found passages ([`ragorder::RagOrderPanel`], `tab:ragorder`), Skills ([`skills::SkillsPanel`],
//! `tab:skills`) and the Model router ([`router::RouterPanel`], `tab:modelrouter`). The crate touches no machine: the real ports are the shell adapter's,
//! [`ports::MemModels`] and its siblings are the in-memory fakes the tests and the browser preview use.
//!
//! An API key or a token is typed only in the SDK's masked form field, travels only as a [`ports::Secret`] (stars in `Debug`, overwritten when dropped) and is never
//! an audit line, a status sentence or part of a drawn frame. Work that takes time (a provider test, a model download, a re-index, a scan) is started with one
//! port call and read with a polled call. The SDK has no select widget: a choice among models, voices or strategies is a list in a chooser ([`page::Modals::pick`]).
//!
//! [`panels`] returns the nine panels over the fakes (the registry's frozen call takes no port); the shell adapter calls [`panels_with`] with the real ports.

use iyakki_settings_panel::SettingsPanel;

pub mod gemini;
pub mod lemonade;
pub mod modelhost;
pub mod modelopts;
pub mod managedialog;
pub mod models;
mod draw;
pub mod page;
pub mod ports;
pub mod rag;
pub mod ragorder;
pub mod router;
pub mod skills;

/// The crate's area name (the registry lists panels by it).
pub const AREA: &str = "models";
/// The heading of the left list the pages sit under (one of the eight of the old screen).
pub const GROUP: &str = "Apps & AI";
/// The pages of this area, by their deep-link name (`tab:<name>`).
pub const PAGES: &[&str] = &["models", "modelhost", "modelopts", "lemonade", "gemini", "rag", "ragorder", "skills", "modelrouter"];
/// The title of each page, `(page, title)`: what the host's list shows (KI-1055). The host reads this next to [`PAGES`].
pub const TITLES: &[(&str, &str)] = &[
    ("models", "Models"),
    ("modelhost", "Model host"),
    ("modelopts", "Model options"),
    ("lemonade", "Lemonade models"),
    ("gemini", "Google Gemini (experimental)"),
    ("rag", "Documents (RAG)"),
    ("ragorder", "Order of found passages"),
    ("skills", "Skills"),
    ("modelrouter", "Model router (experimental)"),
];
/// The words each page is found by in the search: `(page, words)` (the old `Tab::keywords`).
pub const KEYWORDS: &[(&str, &str)] = &[
    ("models", models::KEYWORDS),
    ("modelhost", modelhost::KEYWORDS),
    ("modelopts", modelopts::KEYWORDS),
    ("lemonade", lemonade::KEYWORDS),
    ("gemini", gemini::KEYWORDS),
    ("rag", rag::KEYWORDS),
    ("ragorder", ragorder::KEYWORDS),
    ("skills", skills::KEYWORDS),
    ("modelrouter", router::KEYWORDS),
];

/// The ports of the nine pages (the shell adapter fills them with the real ones).
pub struct Ports {
    pub models: Box<dyn ports::ModelsPort>,
    pub modelhost: Box<dyn ports::ModelHostPort>,
    pub modelopts: Box<dyn ports::ModelOptsPort>,
    pub lemonade: Box<dyn ports::LemonadePort>,
    pub gemini: Box<dyn ports::GeminiPort>,
    pub rag: Box<dyn ports::RagPort>,
    pub ragorder: Box<dyn ports::RagOrderPort>,
    pub skills: Box<dyn ports::SkillsPort>,
    pub router: Box<dyn ports::RouterPort>,
}

impl Ports {
    /// The in-memory fakes, for an administrator or not.
    pub fn fakes(admin: bool) -> Ports {
        Ports {
            models: Box::new(ports::MemModels::new(admin)),
            modelhost: Box::new(ports::MemModelHost::new(admin)),
            modelopts: Box::new(ports::MemModelOpts::new(admin)),
            lemonade: Box::new(ports::MemLemonade::new(admin)),
            gemini: Box::new(ports::MemGemini::new(admin)),
            rag: Box::new(ports::MemRag::new(admin)),
            ragorder: Box::new(ports::MemRagOrder::new(admin)),
            skills: Box::new(ports::MemSkills::new(admin)),
            router: Box::new(ports::MemRouter::new(admin)),
        }
    }
}

/// The panels of this area over the in-memory fakes.
pub fn panels() -> Vec<Box<dyn SettingsPanel>> {
    panels_with(Ports::fakes(true))
}

/// The panels of this area over these ports (the shell adapter passes the real ones).
pub fn panels_with(p: Ports) -> Vec<Box<dyn SettingsPanel>> {
    vec![
        Box::new(models::panel(p.models)),
        Box::new(modelhost::panel(p.modelhost)),
        Box::new(modelopts::panel(p.modelopts)),
        Box::new(lemonade::panel(p.lemonade)),
        Box::new(gemini::panel(p.gemini)),
        Box::new(rag::panel(p.rag)),
        Box::new(ragorder::panel(p.ragorder)),
        Box::new(skills::panel(p.skills)),
        Box::new(router::panel(p.router)),
    ]
}

#[cfg(test)]
mod cards_tests;
#[cfg(test)]
mod docs_tests;
#[cfg(test)]
mod kit_tests;
#[cfg(test)]
mod managedialog_tests;
#[cfg(test)]
mod lemonade_tests;
#[cfg(test)]
mod pick_tests;
#[cfg(test)]
mod agentpick_tests;
#[cfg(test)]
mod models_tests;
#[cfg(test)]
mod tests;
