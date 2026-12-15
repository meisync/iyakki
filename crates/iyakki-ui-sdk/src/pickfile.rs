//! F-SDK-9965: the picker view. WHAT: an app that only needs ONE file of the person's (VOICE opens a text into its box) holds a [`PickerView`] instead of a home port. The view draws the shell's file
//! chooser (the SDK's own `PathField` chooser, a picker the person drives: choose, then confirm with a second tap or Select), tells the core the choice, and keeps the answer: the name and the size of
//! the file, never where it is. The app then takes the file's text or bytes ONCE through the view. WHY: an app that holds a list-and-read port sees the whole home; this one cannot list, cannot
//! read a path it makes up, and cannot read a file the person did not choose (the core keeps the path and refuses the second read). HOW: the door behind the view is [`PickerPort`] (the shell's
//! implementation is the core's `Files::pick_*`); its `browse` is used by the chooser only, because the field is private to the view and no method of the view takes a path. HOW to remove: delete this
//! file, `pickfile_tests.rs` and their lines in `lib.rs`, and give the app a files port again.

use crate::canvas::Canvas;
use crate::event::{Gesture, UiKey};
use crate::files::{Ask, Change, DirListing, FilesError, FilesPort};
use crate::geom::Rect;
use crate::pathfield::{PathEvent, PathField, PickMode};
use crate::size::Metrics;
use crate::theme::Theme;

/// What the person chose: the file's name and size. Never its place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickedInfo {
    pub name: String,
    pub size: u64,
}

/// The picked file's text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickedText {
    pub name: String,
    pub text: String,
}

/// The picked file's bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickedBytes {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// The shell's door behind a [`PickerView`]. `browse` lists a folder of the home for the CHOOSER only; `grant` tells the core the person's choice; `take_*` give the chosen file once.
/// An app is never handed this trait: the view owns it.
pub trait PickerPort {
    /// A folder of the person's home, for the chooser the person drives.
    fn browse(&mut self, dir: &str) -> Result<DirListing, FilesError>;
    /// The person confirmed `path` in the chooser: the core keeps it for this app and answers with the name and size.
    fn grant(&mut self, path: &str) -> Result<PickedInfo, FilesError>;
    /// What waits for this app now (the name and the size), without using it up.
    fn waiting(&mut self) -> Option<PickedInfo>;
    /// The chosen file's text (at most `max` bytes), ONCE.
    fn take_text(&mut self, max: usize) -> Result<PickedText, FilesError>;
    /// The chosen file's bytes (at most `max`), ONCE.
    fn take_bytes(&mut self, max: usize) -> Result<PickedBytes, FilesError>;
}

/// The chooser's own files port: it lists (through `browse`) and nothing else. A read, a change or an answer is refused in words, so the chooser cannot be used to read a file.
pub struct BrowseOnly(Box<dyn PickerPort>);

impl BrowseOnly {
    pub fn new(port: Box<dyn PickerPort>) -> BrowseOnly {
        BrowseOnly(port)
    }
}

impl FilesPort for BrowseOnly {
    fn list(&mut self, dir: &str) -> Result<DirListing, FilesError> {
        self.0.browse(dir)
    }
    fn read_text(&mut self, _path: &str, _max: usize) -> Result<String, FilesError> {
        Err(FilesError::Refused("the file chooser only shows names; the app gets the file you choose".into()))
    }
    fn change(&mut self, _c: &Change) -> Result<Ask, FilesError> {
        Err(FilesError::Refused("the file chooser changes no files".into()))
    }
    fn decide(&mut self, _call: &str, _approve: bool) -> Result<String, FilesError> {
        Err(FilesError::Refused("the file chooser changes no files".into()))
    }
}

/// What the view answered to an event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PickOut {
    /// Nothing the app needs to act on (the chooser may still be open).
    None,
    /// The person chose: the app may now take the file with `take_text` or `take_bytes`.
    Picked(PickedInfo),
    /// The choice was refused (a sentence for the person); the chooser is closed.
    Failed(String),
}

/// The chooser and the one file it chose.
pub struct PickerView {
    field: PathField,
    door: BrowseOnly,
    picked: Option<PickedInfo>,
}

impl PickerView {
    /// A view over the shell's door. `action_base` is the first of the `pathfield::ACTIONS` numbers the chooser uses; `label` says what is being chosen ("a text file").
    pub fn new(port: Box<dyn PickerPort>, action_base: u32, label: &str) -> PickerView {
        let mut field = PathField::new(action_base, label, PickMode::File);
        // a chooser that only picks makes no folder
        field.set_can_make_folder(false);
        PickerView { field, door: BrowseOnly::new(port), picked: None }
    }

    /// Show the chooser at the home folder (a choice made before is dropped from the view; the core's ticket is replaced by the next choice).
    pub fn open(&mut self) {
        self.picked = None;
        self.field.set_value("");
        self.field.open(&mut self.door);
    }

    pub fn is_open(&self) -> bool {
        self.field.is_open()
    }

    /// An action number is the chooser's.
    pub fn owns(&self, a: u32) -> bool {
        self.field.owns(a)
    }

    /// Whether the on-screen keyboard is wanted (the chooser types nothing today, so false).
    pub fn wants_keyboard(&self) -> bool {
        self.field.wants_keyboard()
    }

    /// The chooser takes the keys while it is open.
    pub fn wants_keys(&self) -> bool {
        self.field.wants_keys()
    }

    /// The name and size of the file chosen and not taken yet.
    pub fn picked(&self) -> Option<&PickedInfo> {
        self.picked.as_ref()
    }

    pub fn action(&mut self, a: u32) -> PickOut {
        let ev = self.field.action(a, &mut self.door);
        self.after(ev)
    }

    pub fn key(&mut self, k: UiKey) -> PickOut {
        let ev = self.field.key(k, &mut self.door);
        self.after(ev)
    }

    pub fn text(&mut self, t: &str) {
        self.field.text(t);
    }

    pub fn wheel(&mut self, n: i32) {
        self.field.wheel(n);
    }

    pub fn gesture(&mut self, g: &Gesture) -> bool {
        self.field.gesture(g)
    }

    /// Draw the chooser over the whole `area` while it is open (call it last).
    pub fn draw_overlay(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        self.field.draw_overlay(c, th, m, area);
    }

    /// The chooser confirmed a path: the core is told, the path is dropped here at once and only the name and size stay.
    fn after(&mut self, ev: PathEvent) -> PickOut {
        let PathEvent::Changed(path) = ev else { return PickOut::None };
        self.field.set_value("");
        match self.door.0.grant(&path) {
            Ok(info) => {
                self.picked = Some(info.clone());
                PickOut::Picked(info)
            }
            Err(e) => {
                self.picked = None;
                PickOut::Failed(e.sentence())
            }
        }
    }

    /// The chosen file's text, ONCE. The view forgets the choice whatever the answer is (a refusal says why; the person chooses again).
    pub fn take_text(&mut self, max: usize) -> Result<PickedText, String> {
        self.picked = None;
        self.door.0.take_text(max).map_err(|e| e.sentence())
    }

    /// The chosen file's bytes, ONCE (as [`PickerView::take_text`]).
    pub fn take_bytes(&mut self, max: usize) -> Result<PickedBytes, String> {
        self.picked = None;
        self.door.0.take_bytes(max).map_err(|e| e.sentence())
    }

    /// Whether the core still holds a choice for this app (a choice made and not yet taken).
    pub fn waiting(&mut self) -> Option<PickedInfo> {
        self.door.0.waiting()
    }
}
