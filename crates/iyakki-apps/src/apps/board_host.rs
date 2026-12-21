//! The link between the AI IDE and the BOARD app written on the UI SDK when the IDE shows that app as its Board tab (F-SDK-3100).
//!
//! The IDE registers its workspace folder here when it hosts the app; the app's shell port (`board_sdk::CoreBoardPort`) finds the link by the project folder
//! and queues what the app hands off (open a file at a line, ask the assistant, run the tests, the file was saved, close, full screen, the notes). The IDE takes
//! the queue on every tick and does what its own Board tab does for the same act. A port with no link says in words that there is no IDE. Nothing here reads or
//! writes a file or a device: the queue holds the app's asks and the IDE (a screen of the shell) acts on them.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use iyakki_ui_sdk::board::HostAct;

/// Acts waiting for the IDE, at most this many (a flood of taps is dropped, the newest kept).
pub const MAX_QUEUED: usize = 32;

/// The queue of one hosted board.
#[derive(Default)]
pub struct HostLink {
    acts: Mutex<Vec<HostAct>>,
    /// The IDE's current auto-assign setting as the board's words (`ask`, `auto`, `leave`), written by the IDE on every beat (F-SDK-6202); none before the first.
    policy: Mutex<Option<String>>,
    /// Whether the IDE holds this workspace read-only (another session has it), written by the IDE on every beat (F-SDK-966).
    read_only: std::sync::atomic::AtomicBool,
    /// What the IDE has to say about an act the board handed off (an agent that started, or why it could not), once.
    said: Mutex<Vec<(String, bool)>>,
}

impl HostLink {
    /// Queue one act for the IDE. The oldest is dropped when the queue is full.
    pub fn push(&self, act: HostAct) {
        let mut q = self.acts.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if q.len() >= MAX_QUEUED {
            q.remove(0);
        }
        q.push(act);
    }

    /// The IDE says its current auto-assign setting.
    pub fn set_policy(&self, word: &str) {
        *self.policy.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(word.to_string());
    }

    /// The IDE says whether it holds the workspace read-only.
    pub fn set_read_only(&self, yes: bool) {
        self.read_only.store(yes, std::sync::atomic::Ordering::Relaxed);
    }

    /// The IDE has a sentence for the person about an act it was handed (the newest few are kept).
    pub fn say(&self, text: &str, ok: bool) {
        let mut q = self.said.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if q.len() >= 8 {
            q.remove(0);
        }
        q.push((text.to_string(), ok));
    }

    /// The oldest sentence not yet taken.
    pub fn take_said(&self) -> Option<(String, bool)> {
        let mut q = self.said.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if q.is_empty() { None } else { Some(q.remove(0)) }
    }

    /// Whether the IDE last said the workspace is read-only.
    pub fn read_only(&self) -> bool {
        self.read_only.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// What the IDE last said about auto-assign, or none.
    pub fn policy(&self) -> Option<String> {
        self.policy.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    /// Everything queued, oldest first.
    pub fn take(&self) -> Vec<HostAct> {
        std::mem::take(&mut *self.acts.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }
}

type Links = Mutex<Vec<(PathBuf, Arc<HostLink>)>>;

fn links() -> &'static Links {
    static L: OnceLock<Links> = OnceLock::new();
    L.get_or_init(|| Mutex::new(Vec::new()))
}

/// What the IDE keeps while it hosts the board: the registration ends when this is dropped.
pub struct HostGuard {
    root: PathBuf,
    link: Arc<HostLink>,
}

impl HostGuard {
    pub fn link(&self) -> &Arc<HostLink> {
        &self.link
    }
}

impl Drop for HostGuard {
    fn drop(&mut self) {
        let mut l = links().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        l.retain(|(r, k)| !(r == &self.root && Arc::ptr_eq(k, &self.link)));
    }
}

/// The IDE hosts the board of the project at `root`.
pub fn register(root: &Path) -> HostGuard {
    let link = Arc::new(HostLink::default());
    links().lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((root.to_path_buf(), link.clone()));
    HostGuard { root: root.to_path_buf(), link }
}

/// The link of the IDE that hosts the board of the project at `root`, if there is one.
pub fn lookup(root: &Path) -> Option<Arc<HostLink>> {
    links().lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().rev().find(|(r, _)| r == root).map(|(_, l)| l.clone())
}

/// The key of the person's choice (app data `shell`): `on` means the IDE shows the SDK Board app in its Board tab. The usual Board tab is the default.
pub const CHOICE_KEY: &str = iyakki_shared::sdkapps::IDE_BOARD_KEY;

/// Whether the person chose the SDK Board app for the IDE's Board tab.
pub fn chosen(core: &dyn iyakki_core_api::Core, user: &str) -> bool {
    core.app_data().get(user, iyakki_shared::sdkapps::APP, CHOICE_KEY).as_deref() == Some("on")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_registered_root_has_a_link_the_port_finds_and_dropping_the_guard_removes_it() {
        let root = PathBuf::from("/board-host-test/one");
        assert!(lookup(&root).is_none());
        let g = register(&root);
        let l = lookup(&root).expect("the link");
        l.push(HostAct::Close);
        l.push(HostAct::FullScreen);
        assert_eq!(g.link().take(), vec![HostAct::Close, HostAct::FullScreen]);
        assert!(g.link().take().is_empty(), "taken once");
        drop(g);
        assert!(lookup(&root).is_none());
    }

    #[test]
    fn the_queue_keeps_the_newest_acts_when_it_is_full() {
        let l = HostLink::default();
        for i in 0..(MAX_QUEUED + 5) {
            l.push(HostAct::OpenFile("a.rs".into(), i));
        }
        let q = l.take();
        assert_eq!(q.len(), MAX_QUEUED);
        assert_eq!(q[0], HostAct::OpenFile("a.rs".into(), 5));
    }
}
