//! F-SHELL-APPTREE: the small pictures of the running-apps switcher (Shift+Super). The UI program already draws every app; this keeps ONE downscaled
//! copy per instance (at most [`THUMB_W`] by [`THUMB_H`], taken by sampling the frame that was drawn anyway, never a full-size copy), refreshed at most
//! every [`REFRESH_MS`] while the switcher is visible and at once when the instance stops being the one in front. The switcher only READS the cache,
//! through [`SharedPreviews::peek`] (a `try_lock`: a busy cache answers [`Preview::Busy`] and the row shows the icon and the name, never a wait).
//!
//! PRIVACY: an app that shows secrets (the vault, password and key fields, sign-in, the approval cards of vault, key and update, private browsing)
//! is private: nothing of it is kept and the row shows a lock placeholder. An app that nobody listed is private too ([`PreviewPolicy`]: the safe
//! default for unknown third-party apps). A picture goes when its instance or app closes, at sign-out and at the lock, and its bytes are zeroed first.
//! Pictures never leave the UI program: nothing here is serialisable and no chat tool reads them.
//!
//! HOW TO REMOVE: delete this file, `apppreview_tests.rs`, the two `mod` lines in lib.rs and the shell's `shell_apptree.rs` calls.

use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, TryLockError};

pub const THUMB_W: u32 = 320;
pub const THUMB_H: u32 = 200;
/// The least time between two pictures of one instance while the switcher is visible.
pub const REFRESH_MS: u64 = 2000;

/// The ids of the screens that show secrets: private whatever else is said (the vault, accounts and keys, sign-in, the update approvals).
pub const ALWAYS_PRIVATE: [&str; 8] = ["vault", "login", "auth", "users", "settings-account", "keys", "store", "remote"];

pub struct Thumb {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

impl Thumb {
    /// Overwrite the pixels (before the buffer is freed).
    pub fn zero(&mut self) {
        self.rgba.fill(0);
        // the optimiser may not drop the write
        std::hint::black_box(&self.rgba);
    }
}

impl Drop for Thumb {
    fn drop(&mut self) {
        self.zero();
    }
}

pub enum Preview {
    /// No picture yet: the row shows the icon and the name.
    None,
    /// A private app: the row shows a lock.
    Private,
    /// The cache was in use by a writer: the row shows the icon and the name this frame.
    Busy,
    Pic(Arc<Thumb>),
}

struct Entry {
    thumb: Arc<Thumb>,
    at: u64,
}

fn key(app: &str, instance: Option<&str>) -> String {
    match instance {
        Some(i) => format!("{app}\u{1}{i}"),
        None => app.to_string(),
    }
}

/// Sample a frame down to at most the thumbnail size (a box of up to 2 by 2 source pixels per target pixel; the frame is not copied).
fn downscale(w: u32, h: u32, px: &[u8]) -> Option<Thumb> {
    if w == 0 || h == 0 || px.len() < (w as usize) * (h as usize) * 4 {
        return None;
    }
    let f = (w as f32 / THUMB_W as f32).max(h as f32 / THUMB_H as f32).max(1.0);
    let (tw, th) = (((w as f32 / f) as u32).max(1), ((h as f32 / f) as u32).max(1));
    let mut out = Vec::with_capacity((tw * th * 4) as usize);
    for ty in 0..th {
        for tx in 0..tw {
            let (sx, sy) = (((tx as f32 + 0.5) * f) as u32, ((ty as f32 + 0.5) * f) as u32);
            let mut acc = [0u32; 4];
            let mut n = 0;
            for (dx, dy) in [(0u32, 0u32), (1, 0), (0, 1), (1, 1)] {
                let (x, y) = ((sx + dx).min(w - 1), (sy + dy).min(h - 1));
                let i = ((y * w + x) * 4) as usize;
                for c in 0..4 {
                    acc[c] += px[i + c] as u32;
                }
                n += 1;
            }
            out.extend(acc.iter().map(|a| (a / n) as u8));
        }
    }
    Some(Thumb { w: tw, h: th, rgba: out })
}

#[derive(Default)]
pub struct PreviewCache {
    map: HashMap<String, Entry>,
    private: BTreeSet<String>,
}

impl PreviewCache {
    fn is_private(&self, a: &str, i: Option<&str>) -> bool {
        self.private.contains(&key(a, i)) || self.private.contains(a)
    }

    /// Whether a picture of this instance may be taken now (none yet, or the last one is [`REFRESH_MS`] old).
    pub fn due(&self, a: &str, i: Option<&str>, now: u64) -> bool {
        !self.is_private(a, i) && self.map.get(&key(a, i)).is_none_or(|e| now.saturating_sub(e.at) >= REFRESH_MS)
    }

    /// Offer the frame that was drawn; kept (downscaled) only when due and the instance is not private. True: the picture was taken.
    pub fn offer(&mut self, a: &str, i: Option<&str>, w: u32, h: u32, px: &[u8], now: u64) -> bool {
        self.due(a, i, now) && self.store(a, i, w, h, px, now)
    }

    /// The instance stops being the one in front: take the picture whatever the clock says.
    pub fn offer_on_leave(&mut self, a: &str, i: Option<&str>, w: u32, h: u32, px: &[u8], now: u64) -> bool {
        !self.is_private(a, i) && self.store(a, i, w, h, px, now)
    }

    fn store(&mut self, a: &str, i: Option<&str>, w: u32, h: u32, px: &[u8], now: u64) -> bool {
        let Some(t) = downscale(w, h, px) else { return false };
        self.map.insert(key(a, i), Entry { thumb: Arc::new(t), at: now });
        true
    }

    pub fn get(&self, a: &str, i: Option<&str>) -> Preview {
        if self.is_private(a, i) {
            return Preview::Private;
        }
        self.map.get(&key(a, i)).map_or(Preview::None, |e| Preview::Pic(e.thumb.clone()))
    }

    /// Mark an instance (or the app) private or not; a picture taken before is dropped at once.
    pub fn set_private(&mut self, a: &str, i: Option<&str>, p: bool) {
        let k = key(a, i);
        if p {
            self.map.remove(&k);
            if i.is_none() {
                self.map.retain(|m, _| m != a && !m.starts_with(&format!("{a}\u{1}")));
            }
            self.private.insert(k);
        } else {
            self.private.remove(&k);
        }
    }

    /// The bytes of pictures kept.
    pub fn bytes(&self) -> usize {
        self.map.values().map(|e| e.thumb.rgba.len()).sum()
    }

    pub fn drop_instance(&mut self, a: &str, i: &str) {
        self.drop_key(&key(a, Some(i)));
    }

    /// The app closed: every instance of it.
    pub fn drop_app(&mut self, a: &str) {
        let pre = format!("{a}\u{1}");
        let gone: Vec<String> = self.map.keys().filter(|k| *k == a || k.starts_with(&pre)).cloned().collect();
        for k in gone {
            self.drop_key(&k);
        }
        self.private.retain(|k| k != a && !k.starts_with(&pre));
    }

    fn drop_key(&mut self, k: &str) {
        if let Some(mut e) = self.map.remove(k) {
            // zero now when nobody else holds it; a holder's copy is zeroed by Drop when it lets go
            if let Some(t) = Arc::get_mut(&mut e.thumb) {
                t.zero();
            }
        }
    }

    /// Sign-out and lock: every picture goes, zeroed.
    pub fn clear(&mut self) {
        let keys: Vec<String> = self.map.keys().cloned().collect();
        for k in keys {
            self.drop_key(&k);
        }
        self.private.clear();
    }
}

/// Which apps may be pictured at all: the ones that were allowed, and never the secret screens. Unknown ones are private.
#[derive(Default)]
pub struct PreviewPolicy {
    allowed: BTreeSet<String>,
}

impl PreviewPolicy {
    pub fn allow(&mut self, app: &str) {
        self.allowed.insert(app.to_string());
    }

    pub fn private(&self, app: &str) -> bool {
        ALWAYS_PRIVATE.contains(&app) || !self.allowed.contains(app)
    }
}

/// The cache shared between the program that draws (the writer) and the switcher (the reader).
#[derive(Clone, Default)]
pub struct SharedPreviews(Arc<Mutex<PreviewCache>>);

impl SharedPreviews {
    pub fn with<R>(&self, f: impl FnOnce(&mut PreviewCache) -> R) -> R {
        f(&mut self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }

    /// Read a picture without ever waiting: a cache in use answers [`Preview::Busy`].
    pub fn peek(&self, a: &str, i: Option<&str>) -> Preview {
        match self.0.try_lock() {
            Ok(c) => c.get(a, i),
            Err(TryLockError::Poisoned(p)) => p.into_inner().get(a, i),
            Err(TryLockError::WouldBlock) => Preview::Busy,
        }
    }

    /// Offer a frame; skipped (false) when the cache is busy or the picture is not due.
    pub fn try_offer(&self, a: &str, i: Option<&str>, w: u32, h: u32, px: &[u8], now: u64) -> bool {
        match self.0.try_lock() {
            Ok(mut c) => c.offer(a, i, w, h, px, now),
            Err(_) => false,
        }
    }

    pub fn clear(&self) {
        self.with(PreviewCache::clear);
    }

    /// Hold the cache like a slow writer (tests of readers that must never wait).
    #[doc(hidden)]
    pub fn hold_for_test(&self) -> std::sync::MutexGuard<'_, PreviewCache> {
        self.0.lock().unwrap()
    }
}
