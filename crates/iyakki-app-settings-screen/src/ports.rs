//! The ports of the pages of the `screen` area (plan 2.2: each page takes everything from one small trait; nothing here reaches the machine).
//! Every port says who is asking (`Who`: an administrator, a guest) and takes the audit line the page writes after a change that went through.
//! The in-memory fakes are the real thing for the tests and for a browser preview; the shell's adapters implement the same traits over the core.
//!
//! GAP (plan 2.5): the Display and Displays pages read the connected screens, their brightness and the DDC/CI monitors through the shared
//! `DevicesPane` (`devices.rs` in `iyakki-apps`, 1 337 lines, not movable yet). Until it moves, `DisplayPort::screens_line`, `brightness` and
//! `DisplaysPort::state` are what the shell adapter fills from it.

use std::cell::RefCell;
use std::rc::Rc;

/// Who is asking, and where the audit line goes.
pub trait Who {
    fn is_admin(&self) -> bool;
    fn is_guest(&self) -> bool;
    fn audit(&mut self, action: &str, detail: &str);
}

/// What every fake keeps: the role, the audit lines, and a refusal to hand back from the next call.
#[derive(Clone, Debug)]
pub struct Base {
    pub admin: bool,
    pub guest: bool,
    pub audits: Vec<(String, String)>,
    pub fail: Option<String>,
}

impl Default for Base {
    fn default() -> Base {
        Base { admin: true, guest: false, audits: Vec::new(), fail: None }
    }
}

impl Base {
    /// The refusal set for the next call, once.
    pub fn check(&mut self) -> Result<(), String> {
        match self.fail.take() {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
}

macro_rules! mem_who {
    ($t:ty) => {
        impl Who for $t {
            fn is_admin(&self) -> bool {
                self.0.borrow().base.admin
            }
            fn is_guest(&self) -> bool {
                self.0.borrow().base.guest
            }
            fn audit(&mut self, action: &str, detail: &str) {
                self.0.borrow_mut().base.audits.push((action.into(), detail.into()));
            }
        }
    };
}

const LEVELS: [&str; 5] = ["Small 85%", "Normal 100%", "Large 125%", "Larger 150%", "Huge 200%"];

// ---- Display ----

/// What the Display page needs: the text size and the theme (the person's own), the backlight, the line about the screens.
pub trait DisplayPort: Who {
    /// The sizes of text and buttons by name, with the percentage ("Normal 100%").
    fn ui_levels(&self) -> Vec<String>;
    fn ui_level(&self) -> usize;
    fn set_ui_level(&mut self, level: usize) -> Result<String, String>;
    /// The themes the person can choose (the built-in ones, then theme files that can be used) and which one is chosen.
    fn themes(&self) -> Vec<(String, bool)>;
    fn set_theme(&mut self, index: usize) -> Result<String, String>;
    /// The backlight in percent; `None` when this computer has no backlight to set.
    fn brightness(&self) -> Option<i64>;
    fn set_brightness(&mut self, percent: i64) -> Result<String, String>;
    /// The screen in use and the connected displays, in one line (from the shared devices pane).
    fn screens_line(&self) -> String;
    /// Ask the kernel to read the hardware again.
    fn look_again(&mut self) -> String;
}

#[derive(Clone, Debug)]
pub struct DisplayState {
    pub base: Base,
    pub level: usize,
    pub theme: usize,
    pub themes: Vec<String>,
    pub brightness: Option<i64>,
    pub looked: u32,
}

#[derive(Clone)]
pub struct MemDisplay(pub Rc<RefCell<DisplayState>>);

impl MemDisplay {
    pub fn new() -> MemDisplay {
        MemDisplay(Rc::new(RefCell::new(DisplayState { base: Base::default(), level: 1, theme: 0, themes: vec!["Dark".into(), "Light".into(), "High contrast".into()], brightness: Some(60), looked: 0 })))
    }
}

impl Default for MemDisplay {
    fn default() -> Self {
        MemDisplay::new()
    }
}

mem_who!(MemDisplay);

impl DisplayPort for MemDisplay {
    fn ui_levels(&self) -> Vec<String> {
        LEVELS.iter().map(|s| s.to_string()).collect()
    }
    fn ui_level(&self) -> usize {
        self.0.borrow().level
    }
    fn set_ui_level(&mut self, level: usize) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.level = level.min(LEVELS.len() - 1);
        Ok(format!("Text and buttons: {}.", LEVELS[s.level]))
    }
    fn themes(&self) -> Vec<(String, bool)> {
        let s = self.0.borrow();
        s.themes.iter().enumerate().map(|(i, t)| (t.clone(), i == s.theme)).collect()
    }
    fn set_theme(&mut self, index: usize) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        if index >= s.themes.len() {
            return Err("There is no theme under that number.".into());
        }
        s.theme = index;
        Ok(format!("Theme: {}.", s.themes[index]))
    }
    fn brightness(&self) -> Option<i64> {
        self.0.borrow().brightness
    }
    fn set_brightness(&mut self, percent: i64) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.brightness = Some(percent.clamp(1, 100));
        Ok(format!("Brightness {}%.", percent.clamp(1, 100)))
    }
    fn screens_line(&self) -> String {
        "Screen in use: HDMI-A-1 (1920x1080).".into()
    }
    fn look_again(&mut self) -> String {
        self.0.borrow_mut().looked += 1;
        "Looked at the hardware again.".into()
    }
}

// ---- Displays ----

/// One connected (or known) output.
#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    pub name: String,
    pub connected: bool,
    pub current: Option<(u32, u32)>,
    /// The distinct sizes it offers, the biggest first.
    pub modes: Vec<(u32, u32)>,
    pub primary: bool,
    pub pos: (i32, i32),
    /// Where it sits beside the main one: 0 right of, 1 left of, 2 above, 3 below.
    pub placement: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TouchLine {
    pub id: String,
    pub name: String,
    /// The display it shows on now, and whether the person chose it (else matched automatically).
    pub display: Option<String>,
    pub chosen: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Monitor {
    pub id: String,
    pub label: String,
    pub percent: Result<u32, String>,
    pub chosen: bool,
}

/// What the display loop reports.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DisplaysState {
    /// The shell drives each display itself (else one picture, the framebuffer).
    pub kms: bool,
    pub why_not: String,
    pub outputs: Vec<Output>,
    /// Seconds left of the "Keep these settings?" trial.
    pub trial_secs: Option<u32>,
    pub mirror: bool,
    pub notes: Vec<String>,
    /// Screen features: 0 Automatic, 1 Always on, 2 Off.
    pub features: usize,
    pub memory_line: String,
    /// The size kept for the next start (one framebuffer display).
    pub saved_size: Option<(u32, u32)>,
    pub touch: Vec<TouchLine>,
    pub calibrating: Option<String>,
}

/// What the page is editing: the sizes, the main display, the side of each other display and mirror or extend.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub sizes: Vec<(String, (u32, u32))>,
    pub primary: Option<String>,
    pub placements: Vec<(String, usize)>,
    pub mirror: bool,
}

pub trait DisplaysPort: Who {
    fn state(&self) -> DisplaysState;
    /// Try the draft: it is undone in 15 seconds unless it is kept.
    fn apply(&mut self, draft: &Draft) -> Result<String, String>;
    fn keep(&mut self) -> String;
    fn revert(&mut self) -> String;
    fn identify(&mut self) -> String;
    fn look_again(&mut self) -> String;
    /// 0 Automatic, 1 Always on, 2 Off.
    fn set_features(&mut self, index: usize) -> Result<String, String>;
    /// One framebuffer display: keep this size for the next start.
    fn save_single_size(&mut self, output: &str, size: (u32, u32)) -> Result<String, String>;
    /// The external monitors that answer over DDC/CI (reading is slow: only when asked).
    fn monitors(&mut self) -> Vec<Monitor>;
    /// F-SDK-7498: whether the core serves the monitors at all. False is "the core did not serve this" (the page says it cannot read it and does not list
    /// nothing as "none answers"); true with an empty list is "none answers". The default is true.
    fn monitors_served(&mut self) -> bool {
        true
    }
    fn monitor_choose(&mut self, id: Option<&str>) -> Result<(), String>;
    fn monitor_brightness(&mut self, percent: u32) -> Result<u32, String>;
    /// Show a touch screen on this display (`None`: match automatically).
    fn touch_set(&mut self, id: &str, display: Option<&str>) -> Result<String, String>;
    fn touch_calibrate(&mut self, start: bool) -> String;
}

#[derive(Clone, Debug)]
pub struct DisplaysMem {
    pub base: Base,
    pub st: DisplaysState,
    pub applied: Vec<Draft>,
    pub identified: u32,
    pub looked: u32,
    pub mons: Vec<Monitor>,
    /// F-SDK-7498: the core did not serve the monitors (the fake says so through `monitors_served`).
    pub mons_unserved: bool,
}

#[derive(Clone)]
pub struct MemDisplays(pub Rc<RefCell<DisplaysMem>>);

impl MemDisplays {
    /// Two connected displays driven by the shell.
    pub fn new() -> MemDisplays {
        let out = |n: &str, primary: bool, x: i32| Output { name: n.into(), connected: true, current: Some((1920, 1080)), modes: vec![(1920, 1080), (1280, 720)], primary, pos: (x, 0), placement: 0 };
        let st = DisplaysState { kms: true, outputs: vec![out("HDMI-A-1", true, 0), out("DP-1", false, 1920)], features: 0, memory_line: "Memory: enough for two displays.".into(), ..Default::default() };
        MemDisplays(Rc::new(RefCell::new(DisplaysMem { base: Base::default(), st, applied: Vec::new(), identified: 0, looked: 0, mons: Vec::new(), mons_unserved: false })))
    }

    /// One display the shell does not drive (the framebuffer case).
    pub fn framebuffer() -> MemDisplays {
        let m = MemDisplays::new();
        {
            let mut s = m.0.borrow_mut();
            s.st.kms = false;
            s.st.why_not = "the card is held by another program".into();
            s.st.outputs.truncate(1);
        }
        m
    }
}

impl Default for MemDisplays {
    fn default() -> Self {
        MemDisplays::new()
    }
}

mem_who!(MemDisplays);

impl DisplaysPort for MemDisplays {
    fn state(&self) -> DisplaysState {
        self.0.borrow().st.clone()
    }
    fn apply(&mut self, draft: &Draft) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.applied.push(draft.clone());
        s.st.trial_secs = Some(15);
        Ok("Trying the new settings: keep them within 15 seconds or they are undone.".into())
    }
    fn keep(&mut self) -> String {
        self.0.borrow_mut().st.trial_secs = None;
        "Display settings kept.".into()
    }
    fn revert(&mut self) -> String {
        self.0.borrow_mut().st.trial_secs = None;
        "Going back to the old display settings.".into()
    }
    fn identify(&mut self) -> String {
        self.0.borrow_mut().identified += 1;
        "A number is shown on each display for three seconds.".into()
    }
    fn look_again(&mut self) -> String {
        self.0.borrow_mut().looked += 1;
        "Looking at the displays again: nothing new.".into()
    }
    fn set_features(&mut self, index: usize) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.st.features = index.min(2);
        Ok(format!("Screen features: {}.", ["Automatic", "Always on", "Off"][s.st.features]))
    }
    fn save_single_size(&mut self, output: &str, size: (u32, u32)) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        s.st.saved_size = Some(size);
        s.st.features = 1;
        Ok(format!("{output} will use {}x{} the next time the shell starts driving it. Screen features is now Always on.", size.0, size.1))
    }
    fn monitors(&mut self) -> Vec<Monitor> {
        self.0.borrow().mons.clone()
    }
    fn monitors_served(&mut self) -> bool {
        !self.0.borrow().mons_unserved
    }
    fn monitor_choose(&mut self, id: Option<&str>) -> Result<(), String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        for m in s.mons.iter_mut() {
            m.chosen = Some(m.id.as_str()) == id;
        }
        Ok(())
    }
    fn monitor_brightness(&mut self, percent: u32) -> Result<u32, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        for m in s.mons.iter_mut().filter(|m| m.chosen) {
            m.percent = Ok(percent);
        }
        Ok(percent)
    }
    fn touch_set(&mut self, id: &str, display: Option<&str>) -> Result<String, String> {
        let mut s = self.0.borrow_mut();
        s.base.check()?;
        let Some(t) = s.st.touch.iter_mut().find(|t| t.id == id) else { return Err("No touch screen was found.".into()) };
        t.display = display.map(String::from);
        t.chosen = display.is_some();
        Ok(match display {
            Some(d) => format!("Touch screen {}: shows on {d}.", t.name),
            None => format!("Touch screen {}: matched automatically.", t.name),
        })
    }
    fn touch_calibrate(&mut self, start: bool) -> String {
        self.0.borrow_mut().st.calibrating = if start { Some("HDMI-A-1".into()) } else { None };
        if start { "Touch the highlighted screen with the touch screen that belongs to it.".into() } else { "Touch calibration stopped.".into() }
    }
}

// ---- Screen saver ----

/// The person's (or the sign-in screen's) choices: indexes into the lists the page shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Saver {
    /// 0 do nothing, 1 screen saver, 2 turn the screen off.
    pub first: usize,
    /// Index into [`AFTER`].
    pub after: usize,
    /// Index into [`THEN`].
    pub then: usize,
    /// Index into [`STYLES`].
    pub style: usize,
    /// Index into [`DIM`].
    pub dim: usize,
    pub battery_shorter: bool,
}

impl Default for Saver {
    fn default() -> Saver {
        Saver { first: 1, after: 4, then: 3, style: 0, dim: 0, battery_shorter: true }
    }
}

pub const AFTER: [u32; 7] = [0, 1, 2, 5, 10, 15, 30];
pub const THEN: [u32; 5] = [0, 1, 5, 10, 30];
pub const DIM: [u32; 4] = [0, 50, 25, 10];
pub const AUTO_LOCK: [u32; 6] = [0, 5, 10, 15, 30, 60];
pub const FIRST: [&str; 3] = ["Do nothing", "Screen saver", "Turn the screen off"];
pub const STYLES: [&str; 6] = ["Logo", "Logo + clock", "Small logo", "Breathing", "Stars", "Photos"];

pub trait ScreensaverPort: Who {
    /// This person's choices (the standard ones for a guest).
    fn person(&self) -> Saver;
    fn save_person(&mut self, s: &Saver) -> Result<(), String>;
    /// What the sign-in screen does before anyone has signed in.
    fn signin(&self) -> Saver;
    fn save_signin(&mut self, s: &Saver) -> Result<(), String>;
    /// Index into [`AUTO_LOCK`].
    fn auto_lock(&self) -> usize;
    fn set_auto_lock(&mut self, index: usize) -> Result<(), String>;
    fn lock_now(&mut self);
    /// Show the screen saver for five seconds.
    fn preview(&mut self);
}

#[derive(Clone, Debug)]
pub struct SaverMem {
    pub base: Base,
    pub person: Saver,
    pub signin: Saver,
    pub auto_lock: usize,
    pub locked: u32,
    pub previewed: u32,
}

#[derive(Clone)]
pub struct MemScreensaver(pub Rc<RefCell<SaverMem>>);

impl MemScreensaver {
    pub fn new() -> MemScreensaver {
        MemScreensaver(Rc::new(RefCell::new(SaverMem { base: Base::default(), person: Saver::default(), signin: Saver::default(), auto_lock: 0, locked: 0, previewed: 0 })))
    }
}

impl Default for MemScreensaver {
    fn default() -> Self {
        MemScreensaver::new()
    }
}

mem_who!(MemScreensaver);

impl ScreensaverPort for MemScreensaver {
    fn person(&self) -> Saver {
        self.0.borrow().person.clone()
    }
    fn save_person(&mut self, s: &Saver) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        m.base.check()?;
        m.person = s.clone();
        Ok(())
    }
    fn signin(&self) -> Saver {
        self.0.borrow().signin.clone()
    }
    fn save_signin(&mut self, s: &Saver) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        m.base.check()?;
        m.signin = s.clone();
        Ok(())
    }
    fn auto_lock(&self) -> usize {
        self.0.borrow().auto_lock
    }
    fn set_auto_lock(&mut self, index: usize) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        m.base.check()?;
        m.auto_lock = index.min(AUTO_LOCK.len() - 1);
        Ok(())
    }
    fn lock_now(&mut self) {
        self.0.borrow_mut().locked += 1;
    }
    fn preview(&mut self) {
        self.0.borrow_mut().previewed += 1;
    }
}

// ---- Accessibility ----

/// The person's accessibility choices (the shell applies them within a second).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Access {
    pub screen_reader: bool,
    pub speak_notices: bool,
    pub high_contrast: bool,
    pub large_pointer: bool,
    pub big_ring: bool,
    pub reduce_motion: bool,
    pub sticky_keys: bool,
    pub typing_echo: bool,
    pub braille: bool,
    pub braille_contracted: bool,
    /// Index into [`SLOW_KEYS`].
    pub slow_keys: usize,
}

pub const SLOW_KEYS: [u32; 5] = [0, 300, 500, 800, 1200];

pub trait AccessPort: Who {
    fn get(&self) -> Access;
    fn save(&mut self, a: &Access) -> Result<(), String>;
    /// Whether a reading voice is installed.
    fn voice_ready(&self) -> bool;
    fn speak_test(&mut self) -> Result<(), String>;
    /// What the braille display driver found.
    fn braille_status(&self) -> String;
    /// The text size by name, and the level.
    fn text_size(&self) -> (usize, Vec<String>);
    fn set_text_size(&mut self, level: usize) -> Result<String, String>;
}

#[derive(Clone, Debug)]
pub struct AccessMem {
    pub base: Base,
    pub access: Access,
    pub voice: bool,
    pub level: usize,
    pub spoken: u32,
}

#[derive(Clone)]
pub struct MemAccess(pub Rc<RefCell<AccessMem>>);

impl MemAccess {
    pub fn new() -> MemAccess {
        MemAccess(Rc::new(RefCell::new(AccessMem { base: Base::default(), access: Access::default(), voice: true, level: 1, spoken: 0 })))
    }
}

impl Default for MemAccess {
    fn default() -> Self {
        MemAccess::new()
    }
}

mem_who!(MemAccess);

impl AccessPort for MemAccess {
    fn get(&self) -> Access {
        self.0.borrow().access.clone()
    }
    fn save(&mut self, a: &Access) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        m.base.check()?;
        m.access = a.clone();
        Ok(())
    }
    fn voice_ready(&self) -> bool {
        self.0.borrow().voice
    }
    fn speak_test(&mut self) -> Result<(), String> {
        let mut m = self.0.borrow_mut();
        m.base.check()?;
        m.spoken += 1;
        Ok(())
    }
    fn braille_status(&self) -> String {
        "No braille display found.".into()
    }
    fn text_size(&self) -> (usize, Vec<String>) {
        (self.0.borrow().level, LEVELS.iter().map(|s| s.to_string()).collect())
    }
    fn set_text_size(&mut self, level: usize) -> Result<String, String> {
        let mut m = self.0.borrow_mut();
        m.base.check()?;
        m.level = level.min(LEVELS.len() - 1);
        Ok(format!("Text and buttons: {}.", LEVELS[m.level]))
    }
}
