//! The Mobile view of one computer as the page holds it (EXPERIMENTAL, F-MOB-49): the AI IDE's phone app under the OS top bar, its port the
//! phone's side of the link, for one pane. The page asks for a frame (display-list text) and draws it with the client engine's renderer,
//! hands back the finger and the keys as the SDK's input lines, carries the waiting call lines to the computer over its session
//! (`port_call`) and hands the answers back. Nothing here reaches a network, a file or a clock.
//!
//! What the person asks for that this view cannot do is handed back as keys ([`PhoneView::take_asked`]): `remote:` (show the Remote screen;
//! with a folder after the colon, the workspace the person asked to open there), `app:leave`, `bar:settings`, `bar:sound`.
//! HOW TO REMOVE: delete this file, `ffi.rs` and their `mod` lines, and the launcher dependency.

use crate::ide::ID;
use crate::remote::{Link, Shared};
use crate::shell_app::PhoneShell;
use crate::scope::ScopeSet;
use iyakki_app_launcher::chrome::{BarData, BarTap, Chrome};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;

/// The smallest and largest pane and text size (the SDK's own bounds for a client's pane).
const PANE_MIN: f32 = 100.0;
const PANE_MAX: f32 = 4096.0;
const TEXT_MIN: f32 = 1.0;
const TEXT_MAX: f32 = 3.0;
/// The longest computer name on the bar.
const MAX_TITLE: usize = 40;

pub struct PhoneView {
    chrome: Chrome,
    host: Host<PhoneShell>,
    link: Shared,
    title: String,
    clock: String,
    asked: Vec<String>,
}

impl PhoneView {
    /// The view of the computer called `title` for a device that the computer said holds `scopes` (scope words), at a pane of `w` by `h`
    /// units and the person's text size.
    pub fn new(title: &str, scopes: &str, w: f32, h: f32, text_scale: f32) -> PhoneView {
        PhoneView::open(title, scopes, w, h, text_scale, false)
    }

    /// The same view opened on a menu of the phone's tiles: the AI IDE, the workspace browser and the feature browser (F-MOB-181, F-MOB-188).
    pub fn with_tiles(title: &str, scopes: &str, w: f32, h: f32, text_scale: f32) -> PhoneView {
        PhoneView::open(title, scopes, w, h, text_scale, true)
    }

    fn open(title: &str, scopes: &str, w: f32, h: f32, text_scale: f32, tiles: bool) -> PhoneView {
        let (w, h) = (if w.is_finite() { w.clamp(PANE_MIN, PANE_MAX) } else { PANE_MIN }, if h.is_finite() { h.clamp(PANE_MIN, PANE_MAX) } else { PANE_MIN });
        let text = if text_scale.is_finite() { text_scale.clamp(TEXT_MIN, TEXT_MAX) } else { TEXT_MIN };
        let title: String = title.chars().filter(|c| !c.is_control()).take(MAX_TITLE).collect();
        let title = if title.trim().is_empty() { "Computer".to_string() } else { title };
        let link = Link::shared(ScopeSet::parse(scopes));
        // the computer's own word on what this device may do replaces the page's guess with the first answers
        link.borrow_mut().ask_scopes();
        let chrome = Chrome::new(BarData { back: true, ..BarData::os(&title) }, Look::default(), text, w, h);
        let (iw, ih) = chrome.inner_size();
        let mut host = Host::new(PhoneShell::new(link.clone(), tiles), Look::default(), Arrangement::single(iw as u32, ih as u32), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
        host.touch = true;
        host.text_scale = text;
        host.resize(iw, ih);
        // the inbox reads its port on a heartbeat: the first one is given here, so the first frame already asks the computer
        let _ = iyakki_ui_sdk::wire::apply_batch(&mut host, "tick 0");
        PhoneView { chrome, host, link, title, clock: String::new(), asked: Vec::new() }
    }

    /// The time for the bar (`14:05`), from the page.
    pub fn set_clock(&mut self, clock: &str) {
        self.clock = clock.chars().filter(|c| c.is_ascii_digit() || *c == ':').take(5).collect();
    }

    /// The frame as display-list text. Drawing asks the port, so calls may wait afterwards ([`PhoneView::take_out`]).
    pub fn frame(&mut self) -> String {
        let inner = self.host.record().to_text();
        self.chrome.set(BarData { clock: self.clock.clone(), back: true, ..BarData::os(&self.title) });
        self.chrome.compose(&inner).unwrap_or(inner)
    }

    /// Apply a batch of the SDK's input lines and give the next frame. A batch that cannot be read applies nothing and says why.
    pub fn input(&mut self, batch: &str) -> Result<String, String> {
        let (lines, taps) = self.chrome.route(batch);
        let (_, left) = iyakki_ui_sdk::wire::apply_batch(&mut self.host, &lines)?;
        for t in taps {
            match t {
                // Home of a connected computer is its Remote screen (the computer's own Home and every app); Back leaves this view
                BarTap::Home => self.asked.push("remote:".to_string()),
                BarTap::Back => self.back(),
                other => self.asked.push(other.key().to_string()),
            }
        }
        if left {
            self.asked.push("app:leave".to_string());
        }
        if let Some(folder) = self.host.app.take_open() {
            // opening a workspace is the AI IDE itself: not ported, so it is offered on the Remote screen
            self.asked.push(format!("remote:{folder}"));
        }
        Ok(self.frame())
    }

    /// Back on the bar: one step back inside the app (an open conversation closes); from the list the person leaves the view.
    fn back(&mut self) {
        if let Ok((_, true)) = iyakki_ui_sdk::wire::apply_batch(&mut self.host, "key esc") {
            self.asked.push("app:leave".to_string());
        }
    }

    /// The call lines to carry to the computer, oldest first, one a line (empty: none wait).
    pub fn take_out(&mut self) -> Vec<String> {
        self.link.borrow_mut().take_out()
    }

    /// An answer of the computer (the text of a `port_answer`).
    pub fn put(&mut self, answer: &str) {
        self.link.borrow_mut().put(answer);
        // the inbox reads its port again now (not at its next slow heartbeat), so the next frame shows what the computer said. Reading
        // asks the computer again, once: the page spaces those repeats out (a few seconds), which is how the list stays fresh.
        self.host.app.inbox().reload();
    }

    /// The session ended: nothing that waits will be answered; what is on the screen stays.
    pub fn dropped(&mut self) {
        self.link.borrow_mut().dropped();
    }

    /// The computer's own sentences for the person's writes since the last call.
    pub fn take_said(&mut self) -> Vec<String> {
        self.link.borrow_mut().take_said()
    }

    /// What the person asked for that the page does, oldest first.
    pub fn take_asked(&mut self) -> Vec<String> {
        std::mem::take(&mut self.asked)
    }

    /// Round trips answered so far (for the measurements).
    pub fn answered(&self) -> u64 {
        self.link.borrow().answered()
    }
}
