//! One input model for every target: pointer (with an id, so several fingers), wheel, keys, text, the actions of hit regions, resize and
//! the heartbeat. A mobile view is the same events with touch pointers; [`crate::gesture`] turns raw pointers into taps, long presses,
//! drags and swipes.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Down,
    Move,
    Up,
    Cancel,
}

/// The `Pointer::id` of the secondary (right) button of a mouse, for an app that says `UiApp::wants_pointer`.
pub const SECONDARY: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pointer {
    /// Which finger or device (0 for a mouse).
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub phase: Phase,
    /// Milliseconds on any steady clock; only differences are used.
    pub t_ms: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Gesture {
    Tap { x: f32, y: f32 },
    LongPress { x: f32, y: f32 },
    DragStart { x: f32, y: f32 },
    /// The distance moved since the drag began.
    Drag { dx: f32, dy: f32 },
    DragEnd { dx: f32, dy: f32 },
    /// F-SDK-740 (lane W6-1): the speed of the finger when it lifted from a drag, in units a second (`vx`, `vy`; up is negative `vy`), told right after the
    /// `DragEnd` and only when the finger was still moving fast. The host keeps a vertical drag going with it (see `Host::finger`); an app does not get it.
    Fling { vx: f32, vy: f32 },
    Swipe(Dir),
    /// The finger moved after a long press (it holds what the press picked up): the distance moved since the press. Only a list that can be reordered reads it.
    HeldDrag { dx: f32, dy: f32 },
    /// The held finger lifted (or a second finger came down): the distance moved since the press.
    HeldDragEnd { dx: f32, dy: f32 },
    /// Two fingers: the distance between them now over the distance when the second one came down (1.0 = unchanged), and the place
    /// half way between them.
    Pinch { scale: f32, x: f32, y: f32 },
    /// A finger of the pinch lifted; the last scale.
    PinchEnd { scale: f32 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiKey {
    Char(char),
    Enter,
    Backspace,
    Delete,
    Esc,
    Tab,
    Up,
    Down,
    Left,
    Right,
    /// Home, End, Page Up, Page Down and the function keys F1 to F12 are given only to an app that says `UiApp::wants_all_keys` (F-SDK-342).
    Home,
    End,
    PageUp,
    PageDown,
    /// F1 to F12 (the number, 1 to 12).
    F(u8),
}

impl UiKey {
    /// A key an app was never given before `wants_all_keys`: Home, End, Page Up, Page Down and the function keys.
    pub fn is_extended(self) -> bool {
        matches!(self, UiKey::Home | UiKey::End | UiKey::PageUp | UiKey::PageDown | UiKey::F(_))
    }

    /// The name of the key on the wire and in a test failure (`up`, `pageup`, `f5`; a character is `char`).
    pub fn name(self) -> String {
        match self {
            UiKey::Char(_) => "char".into(),
            UiKey::Enter => "enter".into(),
            UiKey::Backspace => "backspace".into(),
            UiKey::Delete => "delete".into(),
            UiKey::Esc => "esc".into(),
            UiKey::Tab => "tab".into(),
            UiKey::Up => "up".into(),
            UiKey::Down => "down".into(),
            UiKey::Left => "left".into(),
            UiKey::Right => "right".into(),
            UiKey::Home => "home".into(),
            UiKey::End => "end".into(),
            UiKey::PageUp => "pageup".into(),
            UiKey::PageDown => "pagedown".into(),
            UiKey::F(n) => format!("f{n}"),
        }
    }

    /// The key a wire name stands for (not `char`); F1 to F12 only.
    pub fn from_name(n: &str) -> Option<UiKey> {
        Some(match n {
            "enter" => UiKey::Enter,
            "backspace" => UiKey::Backspace,
            "delete" => UiKey::Delete,
            "esc" => UiKey::Esc,
            "tab" => UiKey::Tab,
            "up" => UiKey::Up,
            "down" => UiKey::Down,
            "left" => UiKey::Left,
            "right" => UiKey::Right,
            "home" => UiKey::Home,
            "end" => UiKey::End,
            "pageup" => UiKey::PageUp,
            "pagedown" => UiKey::PageDown,
            f if f.starts_with('f') => match f[1..].parse::<u8>() {
                Ok(k @ 1..=12) if f[1..] == k.to_string() => UiKey::F(k),
                _ => return None,
            },
            _ => return None,
        })
    }
}

/// The modifier keys held with a key. Meta (Command, the Windows key) is never given to an app: it is the host's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

impl Mods {
    pub const NONE: Mods = Mods { shift: false, ctrl: false, alt: false };
    pub const CTRL: Mods = Mods { shift: false, ctrl: true, alt: false };
    pub const SHIFT: Mods = Mods { shift: true, ctrl: false, alt: false };
    pub const ALT: Mods = Mods { shift: false, ctrl: false, alt: true };

    pub fn is_none(self) -> bool {
        self == Mods::NONE
    }

    /// From the tile ABI's bits (1 shift, 2 ctrl, 4 alt, 8 meta; meta is left out).
    pub fn from_abi(bits: u8) -> Mods {
        Mods { shift: bits & 1 != 0, ctrl: bits & 2 != 0, alt: bits & 4 != 0 }
    }

    /// The words of the wire: `ctrl+alt+shift` in this order, empty for none.
    pub fn text(self) -> String {
        let mut v = Vec::new();
        if self.ctrl {
            v.push("ctrl");
        }
        if self.alt {
            v.push("alt");
        }
        if self.shift {
            v.push("shift");
        }
        v.join("+")
    }

    /// Read the words of the wire (`ctrl+shift`, any order); none, an unknown word or a repeated one is `None`.
    pub fn parse(s: &str) -> Option<Mods> {
        let mut m = Mods::NONE;
        for w in s.split('+') {
            let f = match w {
                "ctrl" => &mut m.ctrl,
                "alt" => &mut m.alt,
                "shift" => &mut m.shift,
                _ => return None,
            };
            if *f {
                return None;
            }
            *f = true;
        }
        Some(m)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum UiEvent {
    Pointer(Pointer),
    Gesture(Gesture),
    /// Positive = towards older content.
    Wheel(i32),
    /// The same sideways (a tilt wheel, a trackpad's two-finger sideways scroll): positive = towards the start (left), whole steps like
    /// [`UiEvent::Wheel`]. Additive (F-KBD-9985): only a view that scrolls sideways (a diff with long lines, a table with column widths)
    /// uses it; any other ignores it. `WheelX(0)` is nothing.
    WheelX(i32),
    Key(UiKey),
    /// A key with Ctrl or Alt held, or Shift held with a key that is not a character (Shift+Tab, Shift+Arrow), given only to an app that says
    /// `UiApp::wants_all_keys` (F-SDK-342). A character is the character the person typed (Shift already made it a capital); Ctrl+C is
    /// `KeyMod(Char('c'), Mods::CTRL)` and Ctrl+Shift+C is `KeyMod(Char('c'), ctrl and shift)`. A plain press is always `Key`, as before.
    KeyMod(UiKey, Mods),
    /// Text for the focused field (typed, pasted or composed by an input method).
    Text(String),
    /// A hit region was used (a click, a tap, Enter on a focused control).
    Action(u32),
    /// A drag that began on one hit region ended on another: the action of the region it was picked up from and the action of the region
    /// it was let go over (drag and drop; made by the host from the drag gestures and the last frame's hit regions, never sent by a client).
    Drop { from: u32, to: u32 },
    /// The pane changed size, screen or view: ask `cx` again.
    Resized,
    /// About 30 times a second.
    Tick,
    /// The host's refresh of one of the app's ports is due, or the port said it has news (F-SDK-343): the name the app gave in
    /// `UiApp::refresh_plan`. Made by the host, never sent by a client; an app with no plan never gets one.
    Refresh(&'static str),
}

impl UiEvent {
    /// The event for a key with modifiers held: `Key` when nothing the app must tell apart is held (no Ctrl, no Alt, and Shift only with a
    /// character, which Shift already changed), else `KeyMod`.
    pub fn key_with(k: UiKey, m: Mods) -> UiEvent {
        if m.ctrl || m.alt || (m.shift && !matches!(k, UiKey::Char(_))) {
            UiEvent::KeyMod(k, m)
        } else {
            UiEvent::Key(k)
        }
    }

    /// The key and its modifiers of a `Key` or `KeyMod` event (the app that does not care which asks this and uses the key either way).
    pub fn key_parts(&self) -> Option<(UiKey, Mods)> {
        match self {
            UiEvent::Key(k) => Some((*k, Mods::NONE)),
            UiEvent::KeyMod(k, m) => Some((*k, *m)),
            _ => None,
        }
    }
}
