//! Developer mode's pure parts, split out of `iyakki_agent::devmode` (F-SPLIT-03): the scope names, the shell request, the key
//! names, the texts and the screen name the UI shows or sends. The state machine itself (pairing, grants, the listener) stays in the agent.

/// The "user" a developer screenshot is asked for: the shell answers it with whatever it is drawing (`*` is never in an account name).
pub const SCREEN_ANY: &str = "*developer*";

/// F-DEV-27: the name a smaller developer picture is asked under. Only a UI program that knows it answers; the core then asks for the whole
/// picture under [`SCREEN_ANY`] and makes it smaller itself.
pub const SCREEN_SMALL: &str = "*developer-small*";

/// F-DEV-27: cut an RGBA picture of `w` x `h` to `region` (x, y, w, h; all 0: the whole picture; the part outside the picture is left out) and
/// make it `scale` times smaller: each new pixel is the mean of a block of `scale` x `scale` (the last row and column take what is left).
/// Returns the new width, height and pixels. A picture whose bytes do not fit its size comes back as it is.
pub fn shrink_rgba(w: u32, h: u32, rgba: &[u8], scale: u8, region: [i32; 4]) -> (u32, u32, Vec<u8>) {
    if w == 0 || h == 0 || rgba.len() != w as usize * h as usize * 4 {
        return (w, h, rgba.to_vec());
    }
    let whole = region == [0; 4] || region[2] <= 0 || region[3] <= 0;
    let (x0, y0) = if whole { (0, 0) } else { ((region[0].max(0) as u32).min(w - 1), (region[1].max(0) as u32).min(h - 1)) };
    let (rw, rh) = if whole { (w, h) } else { ((region[2] as u32).min(w - x0), (region[3] as u32).min(h - y0)) };
    let k = (scale.max(1) as u32).min(rw).min(rh);
    let (ow, oh) = (rw.div_ceil(k), rh.div_ceil(k));
    let mut out = Vec::with_capacity(ow as usize * oh as usize * 4);
    for oy in 0..oh {
        for ox in 0..ow {
            let (bx, by) = (x0 + ox * k, y0 + oy * k);
            let (bw, bh) = (k.min(x0 + rw - bx), k.min(y0 + rh - by));
            let mut sum = [0u32; 4];
            for yy in by..by + bh {
                let row = (yy as usize * w as usize + bx as usize) * 4;
                for px in rgba[row..row + bw as usize * 4].chunks_exact(4) {
                    for (s, v) in sum.iter_mut().zip(px) {
                        *s += *v as u32;
                    }
                }
            }
            let n = bw * bh;
            out.extend(sum.iter().map(|s| ((s + n / 2) / n) as u8));
        }
    }
    (ow, oh, out)
}

/// `2026-10-18 14:03:09` in the device's time zone.
pub fn stamp(t: i64) -> String {
    iyakki_clock::format(&iyakki_clock::Zone::system(), t, "%F %T")
}

pub mod scopes {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum Scope {
        Install,
        Debug,
        Files,
        FilesSystem,
        Config,
        Input,
        InputPassword,
        Shell,
        Power,
        Update,
        Forward,
        Kube,
        KubeWrite,
        Work,
    }

    impl Scope {
        pub const ALL: [Scope; 14] = [Scope::Install, Scope::Debug, Scope::Files, Scope::FilesSystem, Scope::Config, Scope::Input, Scope::InputPassword, Scope::Shell, Scope::Power, Scope::Update, Scope::Forward, Scope::Kube, Scope::KubeWrite, Scope::Work];

        /// What "grant all diagnostic scopes" gives a computer, to help find a fault: look (debug), read and copy files, drive the screen,
        /// look at the dev cluster, and ask for a shell (which still needs the approval on this screen every time). Never the system
        /// update, restart/power, port forwarding, system files, password fields or settings changes.
        pub const DIAGNOSTIC: [Scope; 5] = [Scope::Debug, Scope::Files, Scope::Input, Scope::Kube, Scope::Shell];

        pub fn id(self) -> &'static str {
            match self {
                Scope::Install => "install",
                Scope::Debug => "debug",
                Scope::Files => "files",
                Scope::FilesSystem => "files:system",
                Scope::Config => "config",
                Scope::Input => "input",
                Scope::InputPassword => "input:password",
                Scope::Shell => "shell",
                Scope::Power => "power",
                Scope::Update => "update",
                Scope::Forward => "forward",
                Scope::Kube => "kube",
                Scope::KubeWrite => "kube:write",
                Scope::Work => "work",
            }
        }

        pub fn parse(s: &str) -> Option<Scope> {
            Scope::ALL.into_iter().find(|x| x.id() == s.trim().to_ascii_lowercase())
        }

        pub fn label(self) -> &'static str {
            match self {
                Scope::Install => "Install, run, logs, screenshot",
                Scope::Debug => "Debug (read-only status, processes, logs)",
                Scope::Files => "Files in home and workspaces",
                Scope::FilesSystem => "Read system files",
                Scope::Config => "Change settings",
                Scope::Input => "Send keys and taps",
                Scope::InputPassword => "Send keys into password fields",
                Scope::Shell => "SHELL: run commands",
                Scope::Power => "Reboot and power off",
                Scope::Update => "SYSTEM UPDATE: replace boot files",
                Scope::Forward => "Forward ports of this device",
                Scope::Kube => "Look at the dev cluster (read-only)",
                Scope::KubeWrite => "KUBE: change things in its own cluster namespace",
                Scope::Work => "WORK: send, stop and steer the fleet's work",
            }
        }

        pub fn describe(self) -> &'static str {
            match self {
                Scope::Install => "install, upgrade and remove apps, read their logs, open them, take a screenshot",
                Scope::Debug => "read device info, processes, the kernel and system logs, service status, a snapshot of the screen's text, inbox titles and the diagnostic bundle; changes nothing",
                Scope::Files => "copy files to and from the account's home folder, workspaces and /tmp/iyakki-dev; delete there",
                Scope::FilesSystem => "read (never write) /etc, /lib/modules and IYAKKI's data folder; passwords, vault and keys are never readable",
                Scope::Config => "change a fixed list of settings (sound, display, time zone, host name, firewall, models, apps); API keys are write-only",
                Scope::Input => "press keys, tap, click a button by its label and type on the screen as if at the keyboard (never into password fields)",
                Scope::InputPassword => "the same while a password field has focus",
                Scope::Shell => "run any command as the account; each use needs your approval on this screen",
                Scope::Power => "restart or switch off this device",
                Scope::Update => "replace the kernel, initrd and boot menu with new ones (the old pair is kept)",
                Scope::Forward => "open TCP ports of this device's own services (local model server, dev cluster) on the computer",
                Scope::Kube => "read-only kubectl on the dev cluster (get, describe, logs, top, events); Secrets are blocked, nothing can be changed",
                Scope::KubeWrite => "create, apply, delete and run Jobs, Deployments, Pods, ConfigMaps, volume claims and Secrets in a namespace of its own on the dev cluster (dev-<computer>, made after one approval on this screen); no other namespace, no cluster-wide kind, no host access; Secrets are write-only; never implied by the kube scope",
                Scope::Work => "change the fleet's work from this computer (assign, cancel, pause, resume, plans, the kill switch); each change is audited by name; reading the work (status, digest, watch) needs only the debug scope",
            }
        }

        /// Powers that can take the whole device: shown in red, and only for administrator accounts.
        pub fn dangerous(self) -> bool {
            matches!(self, Scope::Shell | Scope::Update | Scope::Forward | Scope::Power | Scope::FilesSystem | Scope::InputPassword | Scope::KubeWrite | Scope::Work)
        }

        /// Needs an account that may manage settings (administrator role). The others work with any role that may use developer mode,
        /// within what the role allows.
        pub fn needs_admin(self) -> bool {
            matches!(self, Scope::Shell | Scope::Update | Scope::Forward | Scope::Power | Scope::FilesSystem | Scope::Kube | Scope::KubeWrite | Scope::Work)
        }

        /// Scopes that must be on for this one to mean anything.
        pub fn requires(self) -> Option<Scope> {
            match self {
                Scope::FilesSystem => Some(Scope::Files),
                Scope::InputPassword => Some(Scope::Input),
                _ => None,
            }
        }
    }
}

/// What the top bar says about the access the paired computers hold (owner 2026-12-08): one pure function, so the sign, the chat status and the
/// tests agree. `APP_LEVEL` mirrors the `APP DEV` preset; the `OS DEV` box ticks every scope, so any key holding an OS-level one reads OS DEV.
pub mod access {
    /// A scope that reaches the operating system itself: replace boot files, read system files, restart, change the dev cluster.
    pub const OS_LEVEL: &[&str] = &["update", "files:system", "power", "kube:write"];
    /// What the `APP DEV` preset holds.
    pub const APP_LEVEL: &[&str] = &["install", "debug", "files", "input", "kube"];

    /// `OS DEV` when any paired computer holds an OS-level scope, else `APP DEV` when the scopes of all of them together are within
    /// [`APP_LEVEL`] (and not empty), else `DEV · custom`; plain `DEV` when nobody is paired.
    pub fn label(keys: &[Vec<String>]) -> &'static str {
        if keys.is_empty() {
            return "DEV";
        }
        let held = |id: &&str| keys.iter().any(|k| k.iter().any(|s| s == id));
        if OS_LEVEL.iter().any(|id| held(id)) {
            return "OS DEV";
        }
        let any = keys.iter().any(|k| !k.is_empty());
        if any && keys.iter().all(|k| k.iter().all(|s| APP_LEVEL.contains(&s.as_str()))) {
            "APP DEV"
        } else {
            "DEV \u{00b7} custom"
        }
    }

    /// The top-bar word: [`label`], with ` \u{00b7} pairing` appended while a pairing code is open.
    pub fn top_label(keys: &[Vec<String>], pairing_open: bool) -> String {
        let l = label(keys);
        if pairing_open { format!("{l} \u{00b7} pairing") } else { l.to_string() }
    }
}

pub mod grants {
    use serde::{Deserialize, Serialize};

    /// The longest a computer may ask for, and the longest a "once" grant lasts.
    pub const MAX_MINUTES: u32 = 720;
    /// What the card offers for the automatic approval.
    pub const AUTO_DEFAULT_HOURS: u32 = 8;

    fn shell_kind() -> String {
        "shell".into()
    }

    /// The kind a card shows for a developer-namespace approval (F-K8S-35): the request says what it asks, so the title can too.
    pub fn kube_card_kind(approval_kind: &str) -> &'static str {
        match approval_kind {
            "reveal" => "kube.reveal",
            "delete_ns" => "kube.delete",
            "share" => "kube.share",
            _ => "kube.create",
        }
    }

    /// Is this card kind one of the developer-namespace approvals?
    pub fn is_kube_kind(kind: &str) -> bool {
        kind == "kube" || kind.starts_with("kube.")
    }

    #[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
    pub struct ShellRequest {
        /// `shell` (run commands) or `power` (restart / switch off only).
        #[serde(default = "shell_kind")]
        pub kind: String,
        pub computer: String,
        pub account: String,
        /// Asked to run as root (only an account named root can get it).
        pub as_root: bool,
        pub minutes: u32,
        pub why: String,
        pub at: i64,
    }
}

pub mod input {
    /// What a paired computer is told when its input meets an approval card.
    pub const APPROVAL_SENTENCE: &str = "an approval or power card is open on the device: answer this on the device's own screen (input from a paired computer never answers it)";

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum InputEv {
        Tap(i32, i32),
        /// From, to, milliseconds.
        Swipe(i32, i32, i32, i32, u32),
        /// A named key: `Enter`, `Esc`, `Tab`, `Backspace`, `Delete`, `Up`..., `F1`..`F12`, `Ctrl+c`, or one character.
        Key(String),
        Text(String),
        /// F-DEV-29: the pointer goes to a place and the wheel turns: place, notches up (negative: down), notches towards the start (negative: right).
        Wheel(i32, i32, i32, i32),
        /// F-DEV-29: two fingers spread or close around a place: place, the scale they start at and the scale they end at (1000 is as they
        /// landed), milliseconds.
        Pinch(i32, i32, u32, u32, u32),
        /// F-DEV-28: a drag that is a drag: from, to, milliseconds the press is held before it moves, milliseconds of travel, and whether it is a
        /// finger (touch events and a pixel scroll, never a click) or the mouse button (press, moves, release, each at its own time).
        Drag(i32, i32, i32, i32, u32, u32, bool),
        /// F-DEV-28: one step of a drag made by hand: the button goes down, the pointer moves with it, the button comes up.
        Pointer(PointerStep, i32, i32),
        /// F-DEV-36: a right click (the context menu button) at a place: the pointer goes there, the menu button is pressed. Never a left click.
        RightClick(i32, i32),
        /// F-DEV-36: a drag of the mouse button with its own number of steps: from, to, the number of moves between press and release (2 to 200)
        /// and the milliseconds the travel takes. The button is down at the start and up at the end, and every move leaves the press place.
        Stepped(i32, i32, i32, i32, u32, u32),
        /// F-DEV-36: set the text size of the signed-in person (an index into the five sizes of Settings, Display: [`TEXT_SIZES`]) and draw at
        /// it at once. Not an input: the shell applies it to its own drawing and nothing reaches an app.
        TextSize(u8),
        /// F-DEV-31: draw the whole screen on a test surface of this size (top left of the real screen) for this many seconds; `0, 0`: the real
        /// screen again. Not an input: the UI program applies it to its own drawing and nothing reaches an app.
        Surface(u32, u32, u32),
        /// F-DEV-27: the next developer picture is cut to a region (x, y, w, h; all 0: the whole screen) and made `scale` times smaller in the UI
        /// program, before it crosses to the core. Not an input.
        Shot(u8, [i32; 4]),
    }

    /// A step of a drag made by hand ([`InputEv::Pointer`]).
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum PointerStep {
        Press,
        Move,
        Release,
    }

    impl PointerStep {
        pub fn id(self) -> &'static str {
            match self {
                PointerStep::Press => "press",
                PointerStep::Move => "move",
                PointerStep::Release => "release",
            }
        }

        pub fn parse(s: &str) -> Option<PointerStep> {
            [PointerStep::Press, PointerStep::Move, PointerStep::Release].into_iter().find(|p| p.id() == s)
        }
    }

    /// F-DEV-36: the text sizes of Settings, Display (the same words and factors as `iyakki_uikit::uisize::LEVELS`; a test keeps them equal).
    pub const TEXT_SIZES: [(&str, f32); 5] = [("Small", 0.85), ("Normal", 1.0), ("Large", 1.25), ("Larger", 1.5), ("Huge", 2.0)];

    /// F-DEV-36: a text size said as a word (`Large`, any case) or as its factor (`1.25`, `1.5`, `2`): the index in [`TEXT_SIZES`]. A factor that is
    /// no size of the list is `None`: the five are the only ones the display settings know.
    pub fn text_size_level(s: &str) -> Option<u8> {
        let s = s.trim();
        if let Some(i) = TEXT_SIZES.iter().position(|(n, _)| n.eq_ignore_ascii_case(s)) {
            return Some(i as u8);
        }
        let f: f32 = s.parse().ok()?;
        TEXT_SIZES.iter().position(|(_, x)| (x - f).abs() < 0.001).map(|i| i as u8)
    }

    /// F-DEV-36: the short names of the media keys (`MediaPlayPause`, `MediaNext`, `MediaPrevious`, `MediaStop`, `VolumeUp`, `VolumeDown`,
    /// `VolumeMute`; any case) are the Fn keys of [`FN_SAFE`] under their longer spelling.
    fn media_alias(k: &str) -> Option<&'static str> {
        Some(match k.to_ascii_lowercase().as_str() {
            "mediaplaypause" => "Fn+PlayPause",
            "medianext" => "Fn+Next",
            "mediaprevious" | "mediaprev" => "Fn+Prev",
            "mediastop" => "Fn+Stop",
            "volumeup" => "Fn+VolumeUp",
            "volumedown" => "Fn+VolumeDown",
            "volumemute" => "Fn+VolumeMute",
            _ => return None,
        })
    }

    /// The Fn keys a paired computer may press (`Fn+VolumeUp`): sound, light and player keys. Power, sleep, lock, sign-out, the radios and the
    /// screen reader are not in the list: they are a person's.
    pub const FN_SAFE: [&str; 12] = ["VolumeUp", "VolumeDown", "VolumeMute", "MicMute", "BrightnessUp", "BrightnessDown", "KbdLightUp", "KbdLightDown", "PlayPause", "Next", "Prev", "Stop"];

    /// A key with the modifiers held (F-DEV-30): `base` is a named key in its one spelling (`Tab`, `Left`, `F5`, `VolumeUp`) or one character.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Chord {
        pub ctrl: bool,
        pub alt: bool,
        pub shift: bool,
        /// An Fn key of [`FN_SAFE`] (no other modifier).
        pub fnk: bool,
        pub base: String,
    }

    const NAVS: [&str; 8] = ["Left", "Right", "Up", "Down", "Home", "End", "PageUp", "PageDown"];

    impl Chord {
        fn base_char(&self) -> Option<char> {
            let mut it = self.base.chars();
            match (it.next(), it.next()) {
                (Some(c), None) => Some(c),
                _ => None,
            }
        }

        /// Is there a shell event for this chord? Only what a keyboard can make here is accepted, so a chord that is taken is never a guess.
        fn representable(&self) -> bool {
            let ch = self.base_char();
            let letter = ch.is_some_and(|c| c.is_ascii_alphabetic());
            let nav = NAVS.contains(&self.base.as_str());
            let arrow = ["Left", "Right", "Up", "Down"].contains(&self.base.as_str());
            let tab = self.base == "Tab";
            if self.fnk {
                return !self.ctrl && !self.alt && !self.shift && FN_SAFE.contains(&self.base.as_str());
            }
            match (self.ctrl, self.alt, self.shift) {
                (false, false, false) => true,
                // Shift+Enter: a new line in a box that sends on Enter (KI-48206)
                (false, false, true) => letter || nav || tab || self.base == "Enter",
                (true, false, false) => ch.is_some_and(|c| !c.is_whitespace()) || nav || tab,
                (true, false, true) => letter || nav || tab,
                (false, true, false) => ch.is_some_and(|c| !c.is_whitespace()),
                (false, true, true) => letter,
                // the pane and display chords (Ctrl+Alt+1..9, 0, arrows, Tab, M, S)
                (true, true, false) => ch.is_some_and(|c| c.is_ascii_digit() || c == 'm' || c == 's') || arrow || tab,
                (true, true, true) => arrow || tab,
            }
        }

        /// The one spelling: `Ctrl+Alt+Shift+` in that order, then the key (a letter under Ctrl or Alt in lower case).
        pub fn name(&self) -> String {
            let mut s = String::new();
            for (on, word) in [(self.fnk, "Fn+"), (self.ctrl, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")] {
                if on {
                    s.push_str(word);
                }
            }
            s + &self.base
        }
    }

    /// Read a chord (`ctrl+shift+l`, `Alt+2`, `ctrl+alt+left`, `shift+tab`, `fn+volumeup`; names in any case). `None` when it is not one the
    /// shell can press. A key with no modifier is a chord with none.
    pub fn parse_chord(k: &str) -> Option<Chord> {
        let mut c = Chord { ctrl: false, alt: false, shift: false, fnk: false, base: String::new() };
        let mut rest = k;
        loop {
            let low = rest.to_ascii_lowercase();
            let cut = [("ctrl+", 0), ("control+", 0), ("alt+", 1), ("shift+", 2), ("fn+", 3)].into_iter().find(|(w, _)| low.starts_with(w) && rest.len() > w.len());
            let Some((word, which)) = cut else { break };
            let seen = match which {
                0 => std::mem::replace(&mut c.ctrl, true),
                1 => std::mem::replace(&mut c.alt, true),
                2 => std::mem::replace(&mut c.shift, true),
                _ => std::mem::replace(&mut c.fnk, true),
            };
            if seen {
                return None;
            }
            rest = &rest[word.len()..];
        }
        c.base = if c.fnk {
            FN_SAFE.iter().find(|n| n.eq_ignore_ascii_case(rest))?.to_string()
        } else {
            let plain = plain_key(rest)?;
            // `Ctrl+x` is already a chord in the old spelling: a second Ctrl is not a key
            if plain.starts_with("Ctrl+") || plain == "BackTab" && (c.ctrl || c.alt || c.shift) {
                return None;
            }
            let one = plain.chars().count() == 1;
            if one && (c.ctrl || c.alt) {
                plain.to_ascii_lowercase()
            } else {
                plain
            }
        };
        c.representable().then_some(c)
    }

    const NAMED: [&str; 22] = ["Enter", "Esc", "Tab", "Backspace", "Delete", "Up", "Down", "Left", "Right", "Home", "End", "PageUp", "PageDown", "BackTab", "Space", "F1", "F2", "F3", "F4", "F5", "F6", "F7"];

    /// The one spelling of a key name: names are not case-sensitive (`ctrl+a`, `BACKSPACE`, `f5`, `escape`, `return` all work);
    /// a single character keeps its case (`A` is not `a`). `None` when it is no key the shell knows.
    pub fn canonical_key(k: &str) -> Option<String> {
        if let Some(n) = plain_key(k) {
            return Some(n);
        }
        if let Some(n) = media_alias(k) {
            return Some(n.to_string());
        }
        // F-DEV-30: a chord beyond Ctrl+letter (`ctrl+shift+l`, `alt+2`, `ctrl+2`, `ctrl+alt+left`, `shift+tab`, `fn+volumeup`)
        let c = parse_chord(k)?;
        Some(match (c.ctrl, c.alt, c.shift, c.base.as_str()) {
            (false, false, true, "Tab") => "BackTab".to_string(),
            // Shift and a letter is the capital letter, as typed
            (false, false, true, b) if b.chars().count() == 1 => b.to_uppercase(),
            _ => c.name(),
        })
    }

    /// The keys that were names before chords existed: a named key, `F1`..`F12`, `Ctrl+letter`, or one character.
    fn plain_key(k: &str) -> Option<String> {
        if let Some(n) = NAMED.iter().find(|n| n.eq_ignore_ascii_case(k)) {
            return Some((*n).to_string());
        }
        match k.to_ascii_lowercase().as_str() {
            "escape" => return Some("Esc".into()),
            "return" => return Some("Enter".into()),
            "bksp" | "back" => return Some("Backspace".into()),
            "del" => return Some("Delete".into()),
            "pgup" => return Some("PageUp".into()),
            "pgdn" | "pgdown" => return Some("PageDown".into()),
            _ => {}
        }
        if k.len() > 1 && k.starts_with(['F', 'f']) {
            if let Ok(n) = k[1..].parse::<u8>() {
                return (1..=12).contains(&n).then(|| format!("F{n}"));
            }
        }
        if k.len() > 5 && k[..5].eq_ignore_ascii_case("ctrl+") {
            let mut it = k[5..].chars();
            return match (it.next(), it.next()) {
                (Some(c), None) if c.is_ascii_alphabetic() => Some(format!("Ctrl+{}", c.to_ascii_lowercase())),
                _ => None,
            };
        }
        (k.chars().count() == 1 && !k.chars().any(|c| c.is_control())).then(|| k.to_string())
    }

    /// Is this a key name the shell understands?
    pub fn valid_key(k: &str) -> bool {
        canonical_key(k).is_some()
    }
}

pub mod restarttools {
    pub const PROMPT_RULE: &str = "\nRESTART GRANT: restart_grant_status shows which paired computers may restart or switch off this device without asking (developer mode). restart_grant ticks or unticks that for one paired computer; it asks the person first and only an administrator may. The grant lasts exactly as long as the developer connection unless persist: true is said (then it is kept until the person switches it off by hand and developer mode stays on; that is a hard ask), covers restart and switch-off only (never commands, root or patching), is audited at every use, and a second restart waits until the device reported a successful start.\nTRUSTED DEV COMPUTER (dev and test machines only): trusted_computer_status shows which paired computers have every approval answered yes by themselves; trusted_computer switches that on or off for one paired computer (a hard ask: the person confirms on the device's screen every time, also in Auto mode; hours 4 or 12 for a timed switch, none to keep it until the person switches it off, developer mode then stays on). patch_grant / patch_grant_status do the same for the patch approval only (Patches without asking). A request to run commands as root is answered too (audited as root). Never covers passwords, the vault or a scope the computer does not hold; every auto-approval is logged and the top bar shows DEV · TRUSTED COMPUTER <name>.\nSTORE SETUP: setup_status shows the Store's Setup items (installed or not, the newest job, the last failure). setup_install starts the install of one item as the Store's Install button does, and setup_repair repairs one (for gpu-nvidia: it reads the device plugin pod and, on `exec format error`, removes the cached image from the cluster's containerd once and pulls it again); both ask the person first and only an administrator may. Their progress and log are the Store's.";

    pub const PAIRING_RULE: &str = "\nPAIRED COMPUTERS: devmode_pairings lists the computers paired with this device (developer mode): when each was paired and last used, what it may do and which shell windows it has open (free; administrators). devmode_pairing_remove removes one that is not needed any more and says what that took away (its scopes, grants and open shell windows end at once; it asks the person first, every time; the computer must pair again with a new code to come back). On the computer's own side `iyakki dev devices --prune` or `--forget NAME` removes the saved copy.";
}

pub mod apiscopes {
    /// The families a scope can name, with the words shown for each.
    pub const FAMILIES: [(&str, &str); 12] = [
        ("api:status", "who am I, version, models, tools, the API description"),
        ("api:chat", "chat runs, their events and the list of waiting approvals (a program cannot answer them)"),
        ("api:flows", "list, read and run flows, read their runs"),
        ("api:schedules", "flow schedules"),
        ("api:files", "files of the account: list, read, write, move, delete, upload, download"),
        ("api:git", "clone and look at repositories"),
        ("api:data", "the data service"),
        ("api:tenant", "tenants, namespaces, their members, configuration and approvals"),
        ("api:notify", "the notification inbox and its channels"),
        ("api:tiles", "the tiles of the web view and the event stream"),
        ("api:metrics", "the service's own numbers (`/metrics`): counts and sizes only, no names, addresses or tokens; the account that paired must be an administrator"),
        ("api:admin", "administrator routes (never grantable to a program)"),
    ];
}

pub mod contract {
    /// The contract scopes an administrator can grant a computer (never `local`: no scope unlocks a local-only call).
    pub const GRANTABLE: [&str; 10] = [
        iyakki_core_api::contract::Scope::SETTINGS_READ,
        iyakki_core_api::contract::Scope::SETTINGS_WRITE,
        iyakki_core_api::contract::Scope::VAULT_STATUS,
        iyakki_core_api::contract::Scope::VAULT_LOCK,
        iyakki_core_api::contract::Scope::VAULT_USE,
        iyakki_core_api::contract::Scope::FLOWS_READ,
        iyakki_core_api::contract::Scope::FLOWS_RUN,
        iyakki_core_api::contract::Scope::FLOWS_APPROVE,
        iyakki_core_api::contract::Scope::CONSENT_READ,
        iyakki_core_api::contract::Scope::EVENTS_READ,
    ];
}

#[cfg(test)]
mod access_tests {
    use super::access::*;

    fn k(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn the_label_follows_the_scopes_the_paired_computers_hold() {
        let table: Vec<(Vec<Vec<String>>, &str)> = vec![
            (vec![], "DEV"),
            (vec![k(&["install"])], "APP DEV"),
            (vec![k(&["install", "debug", "files", "input", "kube"])], "APP DEV"),
            (vec![k(&["install", "update"])], "OS DEV"),
            (vec![k(&["install", "files", "files:system"])], "OS DEV"),
            (vec![k(&["install", "power"])], "OS DEV"),
            (vec![k(&["install", "kube", "kube:write"])], "OS DEV"),
            (vec![k(&["install"]), k(&["install", "update"])], "OS DEV"),
            (vec![k(&["install"]), k(&["debug"])], "APP DEV"),
            (vec![k(&["install", "config"])], "DEV \u{00b7} custom"),
            (vec![k(&["install", "shell"])], "DEV \u{00b7} custom"),
            // owner 2026-12-08: password input alone is not OS-level (it does not reach the boot files), and it is more than APP DEV: custom
            (vec![k(&["install", "input:password"])], "DEV \u{00b7} custom"),
            (vec![k(&["install", "input", "input:password"])], "DEV \u{00b7} custom"),
            // the OS DEV box now ticks every scope: it reads OS DEV
            (vec![k(&["install", "debug", "files", "files:system", "config", "input", "input:password", "shell", "power", "update", "forward", "kube", "kube:write", "work"])], "OS DEV"),
            (vec![k(&["install"]), k(&["forward"])], "DEV \u{00b7} custom"),
            (vec![k(&[])], "DEV \u{00b7} custom"),
        ];
        for (keys, want) in table {
            assert_eq!(label(&keys), want, "{keys:?}");
            assert_eq!(top_label(&keys, false), want);
            assert_eq!(top_label(&keys, true), format!("{want} \u{00b7} pairing"), "{keys:?}");
        }
    }

    #[test]
    fn the_lists_are_in_the_scope_names_of_the_engine() {
        use super::scopes::Scope;
        for id in OS_LEVEL.iter().chain(APP_LEVEL) {
            assert!(Scope::parse(id).is_some(), "{id} is not a scope");
        }
    }
}
