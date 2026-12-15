//! The port of the LINUX WINDOW app: what an SDK app needs of the Linux apps sandbox, and nothing else. The app never starts a process, opens a
//! socket to the display or reads the process table (the core rule): it is handed a [`LinuxWinPort`], and the port is the core's.
//!
//! The data types are the older tile's own (`Program`, `Usage`, `SandboxInfo`, `ScreenUpdate`: plain data of `iyakki-tile-api`), so the old tile and
//! the SDK app share one model. The older tile's port hands out a rig with threads; this one is plain calls an app can make from `event` and `view`
//! without threads of its own: a start is *begun* with one call and *asked for* with another (`begin_start`, `start_answer`), and so is an install.
//! A window is named by its slot (0 to `MAX_SLOTS - 1`), the sandbox's display number.
//!
//! [`MemLinuxWin`] is the in-memory port for tests and the browser preview. Clones share one state, so a test keeps a handle, hands the other to
//! the app and plays the sandbox: it queues the display's updates, ends a window, finishes or refuses a start, and reads what the app sent.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

pub use iyakki_tile_api::linuxwin::{cpu_percent, keysyms, Program, SandboxInfo, ScreenUpdate, Usage, MAX_SIZE, MAX_SLOTS, MIN_SIZE, NOTE, TEST_PROGRAMS};

/// What the app may ask the core for. The port knows who is signed in; the app never names a person.
pub trait LinuxWinPort {
    /// The person has the full command-line permission (Linux windows run programs of the person's choosing).
    fn full_cli(&mut self) -> bool;
    /// The person may install programs for the sandbox (administrators).
    fn can_install(&mut self) -> bool;
    /// The person's network policy is "any host".
    fn all_hosts(&mut self) -> bool;
    /// The "Install Linux windows" job of this person is running now.
    fn base_install_running(&mut self) -> bool;
    /// Start that install as a detached job (administrators); the audit line is written there. A refusal is a sentence.
    fn start_base_install(&mut self) -> Result<(), String>;
    /// What is installed (files only); an error says why the sandbox manager could not be made.
    fn sandbox(&mut self) -> Result<SandboxInfo, String>;
    /// The network switch of the sandbox, which a start checks before it runs anything.
    fn network(&mut self) -> Result<bool, String>;
    /// Begin to start `program` in `slot` with a screen of `w` x `h`: the sandbox, the display and the connection come up in the background.
    fn begin_start(&mut self, program: &Program, w: u32, h: u32, slot: u32) -> Result<(), String>;
    /// How the start of `slot` went: `None` while it comes up, then the answer once (a window ready, or the reason it did not start).
    fn start_answer(&mut self, slot: u32) -> Option<Result<(), String>>;
    /// Give up waiting for the start of `slot` (and stop what was started).
    fn cancel_start(&mut self, slot: u32);
    /// What the display of `slot` changed since the last call.
    fn updates(&mut self, slot: u32) -> Vec<ScreenUpdate>;
    /// Why the window of `slot` ended (the connection or the program), when it did.
    fn ended(&mut self, slot: u32) -> Option<String>;
    /// A pointer move or press: position in the remote screen and the button mask (1 left, 4 right, 8 wheel up, 16 wheel down).
    fn pointer(&mut self, slot: u32, x: i32, y: i32, buttons: u8);
    /// A key event `(down, keysym)`.
    fn key(&mut self, slot: u32, down: bool, keysym: u32);
    /// Put typed text on the program's clipboard.
    fn cut_text(&mut self, slot: u32, text: &str);
    /// Ask for a new screen size; false when the server cannot resize.
    fn request_resize(&mut self, slot: u32, w: u32, h: u32) -> bool;
    /// What the processes of the window use now.
    fn usage(&mut self, slot: u32) -> Usage;
    /// Stop the program of `slot` and everything of the sandbox that runs for it.
    fn stop(&mut self, slot: u32);
    /// Begin to install one of the test programs with apt in the sandbox (administrators); a refusal is a sentence.
    fn begin_install(&mut self, package: &str) -> Result<(), String>;
    /// How the install went: `None` while it runs, then the answer once.
    fn install_answer(&mut self) -> Option<Result<(), String>>;
    /// The last key press was a Command chord of the Mac profile (Command+C arrives as Ctrl+C).
    fn last_press_was_command(&mut self) -> bool;
    /// The person's clipboard text, when it has some.
    fn clipboard_text(&mut self) -> Option<String>;
    /// Put text on the person's clipboard.
    fn set_clipboard(&mut self, text: &str);
}

/// What the app sent to a window of the in-memory port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sent {
    Pointer(i32, i32, u8),
    Key(bool, u32),
    Text(String),
    Resize(u32, u32),
}

/// How a start of the in-memory port goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartMode {
    /// The window is ready at once.
    Ready,
    /// The start waits until the test calls [`MemLinuxWin::finish_start`] or [`MemLinuxWin::fail_start`].
    Pending,
}

#[derive(Default)]
struct MemScreen {
    updates: Vec<ScreenUpdate>,
    ended: Option<String>,
    sent: Vec<Sent>,
    usage: Usage,
}

struct State {
    full_cli: bool,
    can_install: bool,
    all_hosts: bool,
    job_running: bool,
    command_chord: bool,
    sandbox: Result<SandboxInfo, String>,
    network: Result<bool, String>,
    mode: StartMode,
    can_resize: bool,
    starting: BTreeMap<u32, Option<Result<(), String>>>,
    screens: BTreeMap<u32, MemScreen>,
    install: Option<Option<Result<(), String>>>,
    install_refusal: Option<String>,
    base_refusal: Option<String>,
    clipboard: Option<String>,
    calls: Vec<String>,
}

/// An in-memory sandbox: a screen per slot, programs, permissions and a record of every call that changes something.
#[derive(Clone)]
pub struct MemLinuxWin {
    s: Rc<RefCell<State>>,
}

fn program(id: &str, name: &str) -> Program {
    Program { id: id.to_string(), name: name.to_string(), exec: vec![id.to_string()] }
}

impl MemLinuxWin {
    /// An installed sandbox with two programs, an administrator with the full command line, the network off, starts that finish at once.
    pub fn new() -> MemLinuxWin {
        let programs = vec![program("xterm", "XTerm"), program("xclock", "XClock")];
        MemLinuxWin {
            s: Rc::new(RefCell::new(State {
                full_cli: true,
                can_install: true,
                all_hosts: true,
                job_running: false,
                command_chord: false,
                sandbox: Ok(SandboxInfo { ready: true, programs, network: false }),
                network: Ok(false),
                mode: StartMode::Ready,
                can_resize: true,
                starting: BTreeMap::new(),
                screens: BTreeMap::new(),
                install: None,
                install_refusal: None,
                base_refusal: None,
                clipboard: None,
                calls: Vec::new(),
            })),
        }
    }

    /// The same with no sandbox installed.
    pub fn not_installed() -> MemLinuxWin {
        let m = MemLinuxWin::new();
        m.s.borrow_mut().sandbox = Ok(SandboxInfo { ready: false, programs: Vec::new(), network: false });
        m
    }

    /// What a browser preview shows: an installed sandbox whose windows draw a small test picture.
    pub fn demo() -> MemLinuxWin {
        MemLinuxWin::new()
    }

    pub fn set_full_cli(&self, on: bool) {
        self.s.borrow_mut().full_cli = on;
    }
    pub fn set_can_install(&self, on: bool) {
        self.s.borrow_mut().can_install = on;
    }
    pub fn set_all_hosts(&self, on: bool) {
        self.s.borrow_mut().all_hosts = on;
    }
    pub fn set_job_running(&self, on: bool) {
        self.s.borrow_mut().job_running = on;
    }
    pub fn set_command_chord(&self, on: bool) {
        self.s.borrow_mut().command_chord = on;
    }
    pub fn set_sandbox(&self, r: Result<SandboxInfo, String>) {
        self.s.borrow_mut().sandbox = r;
    }
    pub fn set_programs(&self, programs: Vec<Program>) {
        self.s.borrow_mut().sandbox = Ok(SandboxInfo { ready: true, programs, network: false });
    }
    pub fn set_network(&self, r: Result<bool, String>) {
        self.s.borrow_mut().network = r;
    }
    pub fn set_start_mode(&self, m: StartMode) {
        self.s.borrow_mut().mode = m;
    }
    pub fn set_can_resize(&self, on: bool) {
        self.s.borrow_mut().can_resize = on;
    }
    pub fn refuse_install(&self, why: &str) {
        self.s.borrow_mut().install_refusal = Some(why.to_string());
    }
    pub fn refuse_base_install(&self, why: &str) {
        self.s.borrow_mut().base_refusal = Some(why.to_string());
    }
    pub fn set_clipboard_text(&self, t: Option<&str>) {
        self.s.borrow_mut().clipboard = t.map(str::to_string);
    }
    pub fn clipboard(&self) -> Option<String> {
        self.s.borrow().clipboard.clone()
    }

    /// A pending start of `slot` is ready.
    pub fn finish_start(&self, slot: u32) {
        let mut s = self.s.borrow_mut();
        if let Some(a) = s.starting.get_mut(&slot) {
            *a = Some(Ok(()));
        }
        s.screens.entry(slot).or_default();
    }

    /// A pending start of `slot` failed with this reason.
    pub fn fail_start(&self, slot: u32, why: &str) {
        if let Some(a) = self.s.borrow_mut().starting.get_mut(&slot) {
            *a = Some(Err(why.to_string()));
        }
    }

    /// The display of `slot` sent an update.
    pub fn push_update(&self, slot: u32, u: ScreenUpdate) {
        self.s.borrow_mut().screens.entry(slot).or_default().updates.push(u);
    }

    /// The whole picture of `slot`, one colour.
    pub fn paint(&self, slot: u32, w: u32, h: u32, rgb: [u8; 3]) {
        let rgba: Vec<u8> = (0..w * h).flat_map(|_| [rgb[0], rgb[1], rgb[2], 255]).collect();
        self.push_update(slot, ScreenUpdate::Full { w, h, rgba });
    }

    /// The window of `slot` ended (the connection dropped, the program quit).
    pub fn end(&self, slot: u32, why: &str) {
        self.s.borrow_mut().screens.entry(slot).or_default().ended = Some(why.to_string());
    }

    pub fn set_usage(&self, slot: u32, u: Usage) {
        self.s.borrow_mut().screens.entry(slot).or_default().usage = u;
    }

    /// An install of a test program finished.
    pub fn finish_install(&self, r: Result<(), String>) {
        let mut s = self.s.borrow_mut();
        if let Some(i) = s.install.as_mut() {
            *i = Some(r);
        }
    }

    /// What the app sent to the window of `slot`, in order.
    pub fn sent(&self, slot: u32) -> Vec<Sent> {
        self.s.borrow().screens.get(&slot).map(|m| m.sent.clone()).unwrap_or_default()
    }

    /// Every call that changed something, in order (`start xterm 1024x640 slot 0`, `stop 0`, `install xterm`, ...).
    pub fn calls(&self) -> Vec<String> {
        self.s.borrow().calls.clone()
    }

    /// Whether a window of this slot is alive in the port (started and not stopped).
    pub fn alive(&self, slot: u32) -> bool {
        self.s.borrow().screens.contains_key(&slot)
    }
}

impl Default for MemLinuxWin {
    fn default() -> Self {
        MemLinuxWin::new()
    }
}

impl LinuxWinPort for MemLinuxWin {
    fn full_cli(&mut self) -> bool {
        self.s.borrow().full_cli
    }
    fn can_install(&mut self) -> bool {
        self.s.borrow().can_install
    }
    fn all_hosts(&mut self) -> bool {
        self.s.borrow().all_hosts
    }
    fn base_install_running(&mut self) -> bool {
        self.s.borrow().job_running
    }
    fn start_base_install(&mut self) -> Result<(), String> {
        let mut s = self.s.borrow_mut();
        if let Some(why) = s.base_refusal.clone() {
            return Err(why);
        }
        s.calls.push("install base".into());
        s.job_running = true;
        Ok(())
    }
    fn sandbox(&mut self) -> Result<SandboxInfo, String> {
        self.s.borrow().sandbox.clone()
    }
    fn network(&mut self) -> Result<bool, String> {
        self.s.borrow().network.clone()
    }
    fn begin_start(&mut self, program: &Program, w: u32, h: u32, slot: u32) -> Result<(), String> {
        let mut s = self.s.borrow_mut();
        s.calls.push(format!("start {} {w}x{h} slot {slot}", program.id));
        match s.mode {
            StartMode::Ready => {
                s.starting.insert(slot, Some(Ok(())));
                s.screens.entry(slot).or_default();
            }
            StartMode::Pending => {
                s.starting.insert(slot, None);
            }
        }
        Ok(())
    }
    fn start_answer(&mut self, slot: u32) -> Option<Result<(), String>> {
        let mut s = self.s.borrow_mut();
        let ready = matches!(s.starting.get(&slot), Some(Some(_)));
        if ready {
            s.starting.remove(&slot).flatten()
        } else {
            None
        }
    }
    fn cancel_start(&mut self, slot: u32) {
        let mut s = self.s.borrow_mut();
        s.starting.remove(&slot);
        s.screens.remove(&slot);
        s.calls.push(format!("cancel {slot}"));
    }
    fn updates(&mut self, slot: u32) -> Vec<ScreenUpdate> {
        self.s.borrow_mut().screens.get_mut(&slot).map(|m| std::mem::take(&mut m.updates)).unwrap_or_default()
    }
    fn ended(&mut self, slot: u32) -> Option<String> {
        self.s.borrow().screens.get(&slot).and_then(|m| m.ended.clone())
    }
    fn pointer(&mut self, slot: u32, x: i32, y: i32, buttons: u8) {
        self.s.borrow_mut().screens.entry(slot).or_default().sent.push(Sent::Pointer(x, y, buttons));
    }
    fn key(&mut self, slot: u32, down: bool, keysym: u32) {
        self.s.borrow_mut().screens.entry(slot).or_default().sent.push(Sent::Key(down, keysym));
    }
    fn cut_text(&mut self, slot: u32, text: &str) {
        self.s.borrow_mut().screens.entry(slot).or_default().sent.push(Sent::Text(text.to_string()));
    }
    fn request_resize(&mut self, slot: u32, w: u32, h: u32) -> bool {
        let mut s = self.s.borrow_mut();
        let ok = s.can_resize;
        if ok {
            s.screens.entry(slot).or_default().sent.push(Sent::Resize(w, h));
        }
        ok
    }
    fn usage(&mut self, slot: u32) -> Usage {
        self.s.borrow().screens.get(&slot).map(|m| m.usage).unwrap_or_default()
    }
    fn stop(&mut self, slot: u32) {
        let mut s = self.s.borrow_mut();
        s.screens.remove(&slot);
        s.starting.remove(&slot);
        s.calls.push(format!("stop {slot}"));
    }
    fn begin_install(&mut self, package: &str) -> Result<(), String> {
        let mut s = self.s.borrow_mut();
        if let Some(why) = s.install_refusal.clone() {
            return Err(why);
        }
        s.calls.push(format!("install {package}"));
        s.install = Some(None);
        Ok(())
    }
    fn install_answer(&mut self) -> Option<Result<(), String>> {
        let mut s = self.s.borrow_mut();
        if matches!(s.install, Some(Some(_))) {
            s.install.take().flatten()
        } else {
            None
        }
    }
    fn last_press_was_command(&mut self) -> bool {
        self.s.borrow().command_chord
    }
    fn clipboard_text(&mut self) -> Option<String> {
        self.s.borrow().clipboard.clone()
    }
    fn set_clipboard(&mut self, text: &str) {
        self.s.borrow_mut().clipboard = Some(text.to_string());
    }
}
