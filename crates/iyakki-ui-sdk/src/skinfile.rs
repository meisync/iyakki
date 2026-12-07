//! A skin text kept in the person's profile (F-SDK-3900). The format is the one of F-SDK-807 (`stylesheet`: a `skin` block, a `theme` block and
//! selector blocks), the same text the F-SDK-800 extras use; there is **one file per person** (`skin-<person>.css`), read strictly when the
//! shell starts and written only by [`apply`], which asks first.
//!
//! The SDK has no file access of its own (the core rule), so the file is reached through the [`SkinStore`] port; the shell hands the real one
//! (a file in the profile folder, written by the core after its own approval and audit line), tests hand [`MemorySkinStore`].
//!
//! Choices where the plan was silent (stricter on purpose): a text over `stylesheet::MAX_BYTES` is refused, not cut; a person name that is not
//! letters, digits, `-` or `_` is refused (no path can be made from it); a text that fails any rule is refused as a whole, with every problem and its
//! line in the words; a file that went bad on disk is reported and never replaces the Look the person had; the tool always asks (it changes how the
//! whole screen looks) and an unanswered question writes nothing.
//!
//! To remove: this file, `skinfile_tests.rs` and their two lines in lib.rs.

use std::cell::{Cell, RefCell};

use crate::skin::Skin;
use crate::stylesheet::{self, Sheet, MAX_BYTES};

/// The chat tool that sets (or, with an empty text, takes away) the skin text.
pub const TOOL_NAME: &str = "display_skin_set";
/// The tool asks the person before it writes (always).
pub const TOOL_ASKS: bool = true;

/// What the person answered to the approval card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Approval {
    /// Not asked yet.
    Ask,
    Yes,
    No,
}

/// What [`apply`] and [`remove`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SkinSet {
    /// The person has to be asked; nothing was written.
    NeedsApproval,
    /// The person said no; nothing was written.
    Declined,
    /// Written (or taken away).
    Kept,
    /// Refused, in words (every problem with its line).
    Refused(String),
}

/// What the start finds in the person's profile.
#[derive(Clone, Debug)]
pub enum StartSkin {
    /// No file: the Look the person chose draws alone.
    None,
    /// A good file.
    Loaded(Sheet),
    /// A file that cannot be read now: the words; the Look the person had stays.
    Refused(String),
}

impl PartialEq for StartSkin {
    fn eq(&self, o: &StartSkin) -> bool {
        match (self, o) {
            (StartSkin::None, StartSkin::None) => true,
            (StartSkin::Refused(a), StartSkin::Refused(b)) => a == b,
            (StartSkin::Loaded(a), StartSkin::Loaded(b)) => stylesheet::to_css(&a.skin) == stylesheet::to_css(&b.skin) && a.theme.is_some() == b.theme.is_some(),
            _ => false,
        }
    }
}

/// The port to the file in the profile.
pub trait SkinStore {
    fn read(&self, person: &str) -> Option<String>;
    fn write(&mut self, person: &str, text: &str) -> Result<(), String>;
    fn delete(&mut self, person: &str) -> Result<(), String>;
}

/// The in-memory store of the tests (and of an app run with no profile).
#[derive(Default)]
pub struct MemorySkinStore {
    files: Vec<(String, String)>,
}

impl MemorySkinStore {
    /// Put text in with no check, as a file edited by hand would be.
    pub fn put_raw(&mut self, person: &str, text: &str) {
        self.files.retain(|(p, _)| p != person);
        self.files.push((person.to_string(), text.to_string()));
    }
}

impl SkinStore for MemorySkinStore {
    fn read(&self, person: &str) -> Option<String> {
        self.files.iter().find(|(p, _)| p == person).map(|(_, t)| t.clone())
    }
    fn write(&mut self, person: &str, text: &str) -> Result<(), String> {
        self.put_raw(person, text);
        Ok(())
    }
    fn delete(&mut self, person: &str) -> Result<(), String> {
        self.files.retain(|(p, _)| p != person);
        Ok(())
    }
}

/// The name of the person's file, None when the person's name could make a path (only letters, digits, `-` and `_`, 1 to 64 of them).
pub fn file_name(person: &str) -> Option<String> {
    let ok = !person.is_empty() && person.len() <= 64 && person.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    ok.then(|| format!("skin-{person}.css"))
}

/// Read a text strictly. The refusal is words: every problem with its line and column, one per line.
pub fn check_text(text: &str) -> Result<Sheet, String> {
    if text.len() > MAX_BYTES {
        return Err(format!("the skin text is {} bytes; the most it may be is {MAX_BYTES}", text.len()));
    }
    stylesheet::parse(text).map_err(|errs| {
        let mut w = format!("the skin text was refused ({} problem{}):", errs.len(), if errs.len() == 1 { "" } else { "s" });
        for e in &errs {
            w.push_str(&format!("\n  {e}"));
        }
        w
    })
}

/// Read the person's file when the shell starts.
pub fn load_at_start(store: &dyn SkinStore, person: &str) -> StartSkin {
    if file_name(person).is_none() {
        return StartSkin::None;
    }
    match store.read(person) {
        None => StartSkin::None,
        Some(t) => match check_text(&t) {
            Ok(s) => StartSkin::Loaded(s),
            Err(w) => StartSkin::Refused(w),
        },
    }
}

fn gate(person: &str, ok: Approval) -> Option<SkinSet> {
    if file_name(person).is_none() {
        return Some(SkinSet::Refused("the person's name is not a name a file may carry (letters, digits, - and _ only)".into()));
    }
    match ok {
        Approval::Ask => Some(SkinSet::NeedsApproval),
        Approval::No => Some(SkinSet::Declined),
        Approval::Yes => None,
    }
}

/// `display_skin_set`: check the text, ask, and only after the yes keep it. A text that is refused is refused before the person is asked.
pub fn apply(store: &mut dyn SkinStore, person: &str, text: &str, ok: Approval) -> SkinSet {
    if file_name(person).is_none() {
        return gate(person, ok).unwrap_or(SkinSet::Kept);
    }
    if let Err(w) = check_text(text) {
        return SkinSet::Refused(w);
    }
    if let Some(r) = gate(person, ok) {
        return r;
    }
    match store.write(person, text) {
        Ok(()) => SkinSet::Kept,
        Err(e) => SkinSet::Refused(format!("the skin could not be kept: {e}")),
    }
}

/// Take the person's skin text away (the Look they chose draws alone again); asks first.
pub fn remove(store: &mut dyn SkinStore, person: &str, ok: Approval) -> SkinSet {
    if let Some(r) = gate(person, ok) {
        return r;
    }
    match store.delete(person) {
        Ok(()) => SkinSet::Kept,
        Err(e) => SkinSet::Refused(format!("the skin could not be taken away: {e}")),
    }
}

// ---- the file in the profile and the call at start (F-SDK-3900, lane M1 2026-12-02) ----

/// The real store: the person's own file in the profile folder (`<data>/themes/<person>/skin-<person>.css`). The folder work is
/// `iyakki_uikit::skinstore` (the SDK itself touches no file); the text rules are the ones above.
#[derive(Clone, Debug)]
pub struct DirSkinStore(iyakki_uikit::skinstore::DirStore);

impl DirSkinStore {
    pub fn new(data: &std::path::Path) -> DirSkinStore {
        DirSkinStore(iyakki_uikit::skinstore::DirStore::new(data))
    }
}

const BAD_NAME: &str = "the person's name is not one a file may carry";

impl SkinStore for DirSkinStore {
    fn read(&self, person: &str) -> Option<String> {
        self.0.read(person, &file_name(person)?)
    }
    fn write(&mut self, person: &str, text: &str) -> Result<(), String> {
        self.0.write(person, &file_name(person).ok_or(BAD_NAME)?, text)
    }
    fn delete(&mut self, person: &str) -> Result<(), String> {
        self.0.delete(person, &file_name(person).ok_or(BAD_NAME)?)
    }
}

const NO_FILE: &str = "no skin file (the Look you chose draws alone)";

thread_local! {
    /// The skin of the file in force and the sentence that says so (same thread as the shell, like the Look and the theme choices).
    static ACTIVE: RefCell<Option<Skin>> = const { RefCell::new(None) };
    static STATUS: RefCell<String> = RefCell::new(NO_FILE.to_string());
    /// True while the custom theme in force came from a skin file, so taking the file away lets go of that theme and of no other.
    static OWNS_THEME: Cell<bool> = const { Cell::new(false) };
}

/// The skin of the skin file in force, None when there is none. `Skin::of` asks this first, so every app draws with it from its next frame.
pub fn active_skin() -> Option<Skin> {
    ACTIVE.with(|a| a.borrow().clone())
}

/// What Settings, Look and the chat tool say about the file now: in use, none, refused (with its lines) or overruled by High contrast.
pub fn status() -> String {
    STATUS.with(|s| s.borrow().clone())
}

/// Read the person's file as the shell starts, signs a person in or hears that the file changed, and put it in force. Returns the sentence of
/// [`status`]. A file that cannot be read never replaces what was drawn before (the Look alone then draws); High contrast overrules the file
/// (accessibility wins); the sheet's `theme` block is the theme in force only while the skin is. The caller applies the person's saved theme
/// first, because that call lets go of any custom theme.
pub fn install_at_start(store: &dyn SkinStore, person: &str, high_contrast: bool) -> String {
    let (skin, said) = match load_at_start(store, person) {
        StartSkin::None => (None, NO_FILE.to_string()),
        _ if high_contrast => (None, "a skin file is kept but High contrast overrules it".to_string()),
        StartSkin::Refused(w) => (None, format!("the skin file was refused and is not used: {w}")),
        StartSkin::Loaded(sheet) => {
            let theme = sheet.theme.and_then(|t| iyakki_uikit::usertheme::leak(&iyakki_uikit::usertheme::UserTheme { name: "Skin file".into(), theme: t }));
            if theme.is_some() {
                iyakki_uikit::theme::set_custom(theme);
            }
            OWNS_THEME.with(|o| o.set(theme.is_some()));
            (Some(sheet.skin), format!("the skin file is in use{}", if theme.is_some() { " (with its colours)" } else { "" }))
        }
    };
    if skin.is_none() && OWNS_THEME.with(|o| o.replace(false)) {
        iyakki_uikit::theme::set_custom(None);
    }
    ACTIVE.with(|a| *a.borrow_mut() = skin);
    STATUS.with(|s| *s.borrow_mut() = said.clone());
    said
}
