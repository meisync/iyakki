//! File changes as a CALLBACK, not a poll (owner decision 2026-12-20, "what keeps touching my disk").
//!
//! An app that wants to know when a file or folder changes asks the core once ([`FileWatchPort::subscribe`]) and later takes what happened from a mailbox
//! ([`FileWatchPort::take`], never blocks, so it is safe in `tick()`; see docs/development/NEVER-BLOCK-THE-UI.md and `bgport`). It does not list the folder
//! on every tick and nobody probes with writes. The core feeds a [`WatchHub`] from the kernel's change notifications (the agent's `fnotify::DirWatch`,
//! inotify); the hub is plain data driven by an explicit clock, so tests need no sleeps and no inotify:
//!
//! * events of one path are **coalesced** (a burst of writes is one `Changed`; created then removed is nothing) and held back until the path was quiet for
//!   [`DEBOUNCE_MS`], so a download that writes for a minute is one event at its end;
//! * the hub is **bounded**: [`MAX_WATCHES`] watches in all, [`MAX_PER_APP`] per app, [`MAX_PENDING`] unread events per watch; when a watch overflows, its
//!   queue becomes ONE [`WatchKind::Rescan`] ("look at the whole place again");
//! * a subscription is only taken when the **permission check** the core gives says the app may see that path (the same rules the Files port uses);
//! * [`WatchHub::status`] says which watches exist, per app, with their event counts (the chat tool `files_watch_status` answers from it).

use std::collections::BTreeMap;

/// A path must be quiet this long (milliseconds) before its event is handed out.
pub const DEBOUNCE_MS: u64 = 200;
/// Watches in all, and per app.
pub const MAX_WATCHES: usize = 64;
pub const MAX_PER_APP: usize = 16;
/// Unread events one watch keeps before it says "rescan" instead.
pub const MAX_PENDING: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum WatchKind {
    Created,
    Changed,
    Removed,
    /// Too many changes (or the kernel lost some): look at the whole watched place again.
    Rescan,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchEvent {
    pub path: String,
    pub kind: WatchKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WatchId(pub u64);

/// One line of [`WatchHub::status`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatchStatus {
    pub id: WatchId,
    pub app: String,
    pub path: String,
    /// Events handed out so far, and events still waiting to be read or to settle.
    pub delivered: u64,
    pub waiting: usize,
    pub rescans: u64,
}

/// What an app asks (the SDK port; the core's facet and an in-memory fake implement it).
pub trait FileWatchPort {
    /// Watch a file or a folder (and everything below it). Refused in words when the app may not see the path or the limits are used up.
    fn subscribe(&mut self, app: &str, path: &str) -> Result<WatchId, String>;
    /// What happened since the last call; returns at once, in the order the paths settled.
    fn take(&mut self, id: WatchId) -> Vec<WatchEvent>;
    fn unsubscribe(&mut self, id: WatchId);
    fn status(&self) -> Vec<WatchStatus>;
}

struct Pending {
    kind: WatchKind,
    last_ms: u64,
}

struct Watch {
    app: String,
    path: String,
    pending: BTreeMap<String, Pending>,
    ready: Vec<WatchEvent>,
    delivered: u64,
    rescans: u64,
}

/// The core's side: subscriptions, coalescing, debounce and limits, driven by the caller's clock.
pub struct WatchHub {
    watches: BTreeMap<WatchId, Watch>,
    next: u64,
    allow: Box<dyn Fn(&str, &str) -> bool + Send>,
}

fn inside(root: &str, path: &str) -> bool {
    let r = root.trim_end_matches('/');
    path == r || path.strip_prefix(r).is_some_and(|rest| rest.starts_with('/'))
}

fn merge(old: WatchKind, new: WatchKind) -> Option<WatchKind> {
    use WatchKind::*;
    Some(match (old, new) {
        (Created, Changed) => Created,
        (Created, Removed) => return None,
        (_, Removed) => Removed,
        (Removed, Created) => Changed,
        (_, Rescan) | (Rescan, _) => Rescan,
        (Changed, Created) => Changed,
        (a, _) => a,
    })
}

impl WatchHub {
    /// `allow(app, path)` is the Files port's rule for what an app may see.
    pub fn new(allow: impl Fn(&str, &str) -> bool + Send + 'static) -> WatchHub {
        WatchHub { watches: BTreeMap::new(), next: 1, allow: Box::new(allow) }
    }

    pub fn subscribe(&mut self, app: &str, path: &str) -> Result<WatchId, String> {
        if path.is_empty() || path.contains('\0') || path.split('/').any(|c| c == "..") {
            return Err("that is not a path an app may watch".into());
        }
        if !(self.allow)(app, path) {
            return Err(format!("{app} may not watch {path}"));
        }
        if self.watches.len() >= MAX_WATCHES {
            return Err(format!("{MAX_WATCHES} places are watched already; close one first"));
        }
        if self.watches.values().filter(|w| w.app == app).count() >= MAX_PER_APP {
            return Err(format!("{app} watches {MAX_PER_APP} places already"));
        }
        let id = WatchId(self.next);
        self.next += 1;
        self.watches.insert(id, Watch { app: app.into(), path: path.into(), pending: BTreeMap::new(), ready: Vec::new(), delivered: 0, rescans: 0 });
        Ok(id)
    }

    pub fn unsubscribe(&mut self, id: WatchId) {
        self.watches.remove(&id);
    }

    /// An app closed: all its watches go.
    pub fn unsubscribe_app(&mut self, app: &str) {
        self.watches.retain(|_, w| w.app != app);
    }

    /// The kernel said something happened at `path` (`now_ms` on the caller's steady clock).
    pub fn feed(&mut self, path: &str, kind: WatchKind, now_ms: u64) {
        for w in self.watches.values_mut() {
            if kind == WatchKind::Rescan {
                if inside(&w.path, path) || inside(path, &w.path) {
                    Self::rescan(w);
                }
                continue;
            }
            if !inside(&w.path, path) {
                continue;
            }
            if w.pending.len() >= MAX_PENDING && !w.pending.contains_key(path) {
                Self::rescan(w);
                continue;
            }
            match w.pending.get(path).map(|p| p.kind) {
                None => {
                    w.pending.insert(path.into(), Pending { kind, last_ms: now_ms });
                }
                Some(old) => match merge(old, kind) {
                    Some(k) => {
                        w.pending.insert(path.into(), Pending { kind: k, last_ms: now_ms });
                    }
                    None => {
                        w.pending.remove(path);
                    }
                },
            }
        }
    }

    fn rescan(w: &mut Watch) {
        w.pending.clear();
        w.ready.clear();
        w.ready.push(WatchEvent { path: w.path.clone(), kind: WatchKind::Rescan });
        w.rescans += 1;
    }

    /// Move the paths that were quiet for [`DEBOUNCE_MS`] to the mailboxes. Cheap; the core calls it when it wakes (an event, or a slow timer).
    pub fn settle(&mut self, now_ms: u64) {
        for w in self.watches.values_mut() {
            if w.ready.first().is_some_and(|e| e.kind == WatchKind::Rescan) {
                continue;
            }
            let due: Vec<String> = w.pending.iter().filter(|(_, p)| now_ms.saturating_sub(p.last_ms) >= DEBOUNCE_MS).map(|(k, _)| k.clone()).collect();
            for k in due {
                if let Some(p) = w.pending.remove(&k) {
                    w.ready.push(WatchEvent { path: k, kind: p.kind });
                }
            }
        }
    }

    /// When the next path settles (so the core can sleep until then and not tick), or none.
    pub fn next_due(&self) -> Option<u64> {
        self.watches.values().flat_map(|w| w.pending.values().map(|p| p.last_ms + DEBOUNCE_MS)).min()
    }

    pub fn take(&mut self, id: WatchId) -> Vec<WatchEvent> {
        let Some(w) = self.watches.get_mut(&id) else { return Vec::new() };
        let out = std::mem::take(&mut w.ready);
        w.delivered += out.len() as u64;
        out
    }

    pub fn status(&self) -> Vec<WatchStatus> {
        self.watches.iter().map(|(id, w)| WatchStatus { id: *id, app: w.app.clone(), path: w.path.clone(), delivered: w.delivered, waiting: w.pending.len() + w.ready.len(), rescans: w.rescans }).collect()
    }

    /// The words of the chat tool `files_watch_status`.
    pub fn status_text(&self) -> String {
        let s = self.status();
        if s.is_empty() {
            return "No app watches a file or a folder; nothing is polled for changes.".into();
        }
        s.iter().map(|w| format!("{}: {} · {} event{} delivered, {} waiting{}", w.app, w.path, w.delivered, if w.delivered == 1 { "" } else { "s" }, w.waiting, if w.rescans > 0 { format!(", {} rescan{}", w.rescans, if w.rescans == 1 { "" } else { "s" }) } else { String::new() })).collect::<Vec<_>>().join("\n")
    }
}

/// The in-memory port for tests: a hub with a clock the test moves.
pub struct MemFileWatch {
    pub hub: WatchHub,
    pub now_ms: u64,
}

impl MemFileWatch {
    pub fn new(allow: impl Fn(&str, &str) -> bool + Send + 'static) -> MemFileWatch {
        MemFileWatch { hub: WatchHub::new(allow), now_ms: 0 }
    }
    /// A change happens at `path` now.
    pub fn happen(&mut self, path: &str, kind: WatchKind) {
        self.hub.feed(path, kind, self.now_ms);
    }
    pub fn advance(&mut self, ms: u64) {
        self.now_ms += ms;
        self.hub.settle(self.now_ms);
    }
}

impl FileWatchPort for MemFileWatch {
    fn subscribe(&mut self, app: &str, path: &str) -> Result<WatchId, String> {
        self.hub.subscribe(app, path)
    }
    fn take(&mut self, id: WatchId) -> Vec<WatchEvent> {
        self.hub.take(id)
    }
    fn unsubscribe(&mut self, id: WatchId) {
        self.hub.unsubscribe(id)
    }
    fn status(&self) -> Vec<WatchStatus> {
        self.hub.status()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake() -> MemFileWatch {
        MemFileWatch::new(|app, path| app != "guest" && path.starts_with("/home/ada"))
    }

    #[test]
    fn a_burst_of_writes_is_one_event_that_arrives_after_the_path_was_quiet() {
        let mut w = fake();
        let id = w.subscribe("files", "/home/ada/Docs").unwrap();
        for _ in 0..50 {
            w.happen("/home/ada/Docs/a.txt", WatchKind::Changed);
            w.advance(20);
        }
        assert!(w.take(id).is_empty(), "still being written: nothing yet");
        w.advance(DEBOUNCE_MS);
        assert_eq!(w.take(id), vec![WatchEvent { path: "/home/ada/Docs/a.txt".into(), kind: WatchKind::Changed }]);
        assert!(w.take(id).is_empty(), "taken once");
    }

    #[test]
    fn kinds_merge_and_a_file_made_and_removed_inside_the_window_is_nothing() {
        let mut w = fake();
        let id = w.subscribe("editor", "/home/ada").unwrap();
        w.happen("/home/ada/new.rs", WatchKind::Created);
        w.happen("/home/ada/new.rs", WatchKind::Changed);
        w.happen("/home/ada/tmp", WatchKind::Created);
        w.happen("/home/ada/tmp", WatchKind::Removed);
        w.happen("/home/ada/old", WatchKind::Changed);
        w.happen("/home/ada/old", WatchKind::Removed);
        w.advance(DEBOUNCE_MS);
        let mut e = w.take(id);
        e.sort_by(|a, b| a.path.cmp(&b.path));
        assert_eq!(e, vec![WatchEvent { path: "/home/ada/new.rs".into(), kind: WatchKind::Created }, WatchEvent { path: "/home/ada/old".into(), kind: WatchKind::Removed }]);
    }

    #[test]
    fn only_paths_inside_the_watched_place_reach_the_app_and_a_sibling_with_the_same_prefix_does_not() {
        let mut w = fake();
        let id = w.subscribe("files", "/home/ada/Docs").unwrap();
        w.happen("/home/ada/Docs2/x", WatchKind::Changed);
        w.happen("/home/ada/Other/x", WatchKind::Changed);
        w.happen("/home/ada/Docs", WatchKind::Changed);
        w.advance(DEBOUNCE_MS);
        assert_eq!(w.take(id).len(), 1);
    }

    #[test]
    fn too_many_changes_become_one_rescan_and_an_overflow_from_the_kernel_does_too() {
        let mut w = fake();
        let id = w.subscribe("files", "/home/ada").unwrap();
        for i in 0..MAX_PENDING + 10 {
            w.happen(&format!("/home/ada/f{i}"), WatchKind::Created);
        }
        w.advance(DEBOUNCE_MS);
        assert_eq!(w.take(id), vec![WatchEvent { path: "/home/ada".into(), kind: WatchKind::Rescan }]);
        w.happen("/home/ada/x", WatchKind::Changed);
        w.happen("/home/ada", WatchKind::Rescan);
        w.advance(DEBOUNCE_MS);
        assert_eq!(w.take(id).len(), 1, "the kernel lost events: one rescan replaces what was waiting");
        assert_eq!(w.status()[0].rescans, 2);
    }

    #[test]
    fn a_person_cannot_watch_what_the_files_rules_hide_and_the_limits_hold() {
        let mut w = fake();
        assert!(w.subscribe("guest", "/home/ada").is_err(), "the check refuses the app");
        assert!(w.subscribe("files", "/home/bob").is_err(), "the check refuses another person's folder");
        assert!(w.subscribe("files", "/home/ada/../bob").is_err(), "no way out with ..");
        for i in 0..MAX_PER_APP {
            w.subscribe("files", &format!("/home/ada/{i}")).unwrap();
        }
        assert!(w.subscribe("files", "/home/ada/more").unwrap_err().contains("already"));
        for a in 0..10 {
            for i in 0..MAX_PER_APP {
                if w.status().len() < MAX_WATCHES {
                    let _ = w.subscribe(&format!("app{a}"), &format!("/home/ada/{i}"));
                }
            }
        }
        assert!(w.status().len() <= MAX_WATCHES);
        assert!(w.subscribe("last", "/home/ada/x").is_err() || w.status().len() < MAX_WATCHES);
    }

    #[test]
    fn closing_an_app_ends_its_watches_and_the_status_names_each_watch_with_its_counts() {
        let mut w = fake();
        let a = w.subscribe("files", "/home/ada/A").unwrap();
        let _b = w.subscribe("editor", "/home/ada/B").unwrap();
        assert!(w.hub.status_text().contains("files: /home/ada/A") && w.hub.status_text().contains("0 events delivered"));
        w.happen("/home/ada/A/x", WatchKind::Changed);
        w.advance(DEBOUNCE_MS);
        assert_eq!(w.status().iter().find(|s| s.id == a).unwrap().waiting, 1);
        w.take(a);
        assert!(w.hub.status_text().contains("1 event delivered"));
        w.hub.unsubscribe_app("files");
        assert_eq!(w.status().len(), 1);
        w.unsubscribe(WatchId(2));
        assert!(w.hub.status_text().starts_with("No app watches"), "nothing is polled when nobody watches");
    }

    #[test]
    fn the_core_can_sleep_until_the_next_path_settles() {
        let mut w = fake();
        let _ = w.subscribe("files", "/home/ada").unwrap();
        assert_eq!(w.hub.next_due(), None, "nothing waiting: no timer at all");
        w.now_ms = 1000;
        w.happen("/home/ada/x", WatchKind::Changed);
        assert_eq!(w.hub.next_due(), Some(1000 + DEBOUNCE_MS));
    }
}
