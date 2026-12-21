//! Put the person back at the desktop after the shell process died (F-SHELL-65, owner decision 2026-11-16: allowed on a developer and
//! test machine). A small ticket in the data folder says who was signed in and when the shell last said so. It is:
//!
//! * short-lived: valid [`MAX_AGE`] seconds after the shell last refreshed it (the shell refreshes it every few seconds while somebody
//!   is signed in), so a machine left alone is not left signed in;
//! * per boot: it carries the kernel's boot id and is worth nothing after a restart of the machine;
//! * one person only, removed at every sign-out, and never holding a password or a key. A person resumed this way has NOT typed the
//!   password, so the vault stays locked until they do (the caller signs in with an empty password);
//! * written only when the caller says the machine may (developer mode on and the Settings switch on): the caller decides, this module
//!   only keeps the file (mode 600).

use std::path::{Path, PathBuf};

/// Seconds a ticket stays good after the shell last refreshed it.
pub const MAX_AGE: u64 = 90;
const FILE: &str = "resume-session.json";
/// The most apps a ticket holds (the one held aside and the one on the screen, with room for panes).
pub const MAX_APPS: usize = 8;
/// The most people a live restart hands over (F-SDK-4900).
pub const MAX_PEOPLE: usize = 16;
const SWITCH: &str = "resume-after-crash.enabled";
/// The marker "somebody is signed in" (F-LIFE-16): no name, no app, nothing to restore; it only lets the next shell say that the screen
/// ended unexpectedly. Written for everybody (also when no ticket may be written), removed at every sign-out.
/// How long after a live restart of the core the resume is allowed without the developer switch.
pub const HANDOVER_SECS: u64 = 120;
const HANDOVER: &str = "live-handover.json";
const OPEN: &str = "session-open.json";
/// A refresh that changes nothing but the time is written at most this often (seconds). A ticket lives [`MAX_AGE`] seconds after its last refresh, so
/// a third of that keeps every ticket fresh while the machine is idle and writes the disk 15 times less than every two seconds (owner report 2026-12-20:
/// constant writes on an idle machine; the 132-byte live record and the open marker were rewritten and synced about every 2 seconds).
pub const REFRESH_SECS: u64 = 30;
/// F-SDK-4901: the apps each signed-in person has open, kept whatever the developer switch says (see [`Resume::remember_live`]).
const LIVE: &str = "live-apps.json";

/// The kernel's id of this boot (empty when it cannot be read).
pub fn boot_id() -> String {
    std::fs::read_to_string(Path::new("/proc").join("sys/kernel/random/boot_id")).map(|s| s.trim().to_string()).unwrap_or_default()
}

/// An app id as the shell names it: short, lower-case letters, digits, `-` and `_`.
fn app_id_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= 24 && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

/// The thing an app holds (a file path): short plain text.
fn item_ok(s: &str) -> bool {
    !s.is_empty() && s.len() <= MAX_ITEM && !s.chars().any(char::is_control)
}

/// The longest item, in bytes.
pub const MAX_ITEM: usize = 512;

pub struct Resume {
    dir: PathBuf,
    boot: String,
}

impl Resume {
    pub fn new(dir: &Path) -> Resume {
        Resume { dir: dir.to_path_buf(), boot: boot_id() }
    }

    /// A test names the boot.
    pub fn with_boot(dir: &Path, boot: &str) -> Resume {
        Resume { dir: dir.to_path_buf(), boot: boot.to_string() }
    }

    fn file(&self) -> PathBuf {
        self.dir.join(FILE)
    }

    /// The Settings switch (a file in the data folder; off when absent).
    pub fn switch_on(&self) -> bool {
        self.dir.join(SWITCH).exists()
    }

    pub fn set_switch(&self, on: bool) -> Result<(), String> {
        let p = self.dir.join(SWITCH);
        if on {
            std::fs::write(&p, b"on\n").map_err(|e| e.to_string())
        } else {
            let _ = std::fs::remove_file(&p);
            self.forget();
            Ok(())
        }
    }

    /// Say who is signed in now (called again every few seconds). Nothing when the boot id is unknown.
    pub fn remember(&self, user: &str, now: u64) -> Result<(), String> {
        if self.boot.is_empty() || user.is_empty() || user.len() > 64 || user.chars().any(char::is_control) {
            return Err("no ticket for this person".into());
        }
        // the open apps stay in the ticket while the same person refreshes it
        let apps = self.apps_of(user, now);
        let items = self.items_of(user, now);
        let v = serde_json::json!({"user": user, "boot": self.boot, "seen": now, "apps": apps, "items": items});
        let tmp = self.dir.join(format!("{FILE}.tmp"));
        std::fs::write(&tmp, v.to_string()).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::rename(&tmp, self.file()).map_err(|e| e.to_string())
    }

    fn apps_of(&self, user: &str, now: u64) -> Vec<String> {
        let Some(v) = std::fs::read_to_string(self.file()).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else { return vec![] };
        if v["user"].as_str() != Some(user) || v["boot"].as_str() != Some(self.boot.as_str()) || v["seen"].as_u64().is_none_or(|s| now < s || now - s > MAX_AGE) {
            return vec![];
        }
        v["apps"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).filter(|x| app_id_ok(x)).take(MAX_APPS).map(String::from).collect()).unwrap_or_default()
    }

    /// Say which apps are open (their ids only), for the person the ticket names. Refused when the ticket is not fresh or names someone else.
    pub fn remember_apps(&self, user: &str, apps: &[String], now: u64) -> Result<(), String> {
        let apps: Vec<&String> = apps.iter().filter(|a| app_id_ok(a)).take(MAX_APPS).collect();
        if self.who(now).as_deref() != Some(user) {
            return Err("there is no fresh ticket for this person".into());
        }
        let items = self.items_of(user, now);
        let v = serde_json::json!({"user": user, "boot": self.boot, "seen": now, "apps": apps, "items": items});
        let tmp = self.dir.join(format!("{FILE}.tmp"));
        std::fs::write(&tmp, v.to_string()).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::rename(&tmp, self.file()).map_err(|e| e.to_string())
    }

    fn items_of(&self, user: &str, now: u64) -> serde_json::Map<String, serde_json::Value> {
        let Some(v) = std::fs::read_to_string(self.file()).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else { return Default::default() };
        if v["user"].as_str() != Some(user) || v["boot"].as_str() != Some(self.boot.as_str()) || v["seen"].as_u64().is_none_or(|s| now < s || now - s > MAX_AGE) {
            return Default::default();
        }
        v["items"].as_object().map(|o| o.iter().filter(|(k, x)| app_id_ok(k) && x.as_str().is_some_and(item_ok)).take(MAX_APPS).map(|(k, x)| (k.clone(), x.clone())).collect()).unwrap_or_default()
    }

    /// Say what each open app holds (an app id and the thing it shows, such as the path of the file an editor has open: text only, the app's
    /// own words for it, never a password or the text being typed). Refused when the ticket is not fresh or names someone else. Items of apps
    /// that are not in the ticket's list are dropped.
    pub fn remember_items(&self, user: &str, items: &[(String, String)], now: u64) -> Result<(), String> {
        if self.who(now).as_deref() != Some(user) {
            return Err("there is no fresh ticket for this person".into());
        }
        let apps = self.apps_of(user, now);
        let kept: serde_json::Map<String, serde_json::Value> = items.iter().filter(|(a, i)| app_id_ok(a) && item_ok(i) && apps.contains(a)).take(MAX_APPS).map(|(a, i)| (a.clone(), serde_json::Value::String(i.clone()))).collect();
        let v = serde_json::json!({"user": user, "boot": self.boot, "seen": now, "apps": apps, "items": kept});
        let tmp = self.dir.join(format!("{FILE}.tmp"));
        std::fs::write(&tmp, v.to_string()).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::rename(&tmp, self.file()).map_err(|e| e.to_string())
    }

    /// The (app id, item) pairs of the ticket to put back, when it is fresh.
    pub fn items(&self, now: u64) -> Vec<(String, String)> {
        match self.who(now) {
            Some(u) => self.items_of(&u, now).into_iter().filter_map(|(k, v)| v.as_str().map(|s| (k, s.to_string()))).collect(),
            None => vec![],
        }
    }

    /// The app ids to open again, when the ticket is fresh (otherwise none).
    pub fn apps(&self, now: u64) -> Vec<String> {
        match self.who(now) {
            Some(u) => self.apps_of(&u, now),
            None => vec![],
        }
    }

    /// The person to put back, if a ticket of this boot is fresh. The ticket stays until the person signs out or it goes stale.
    pub fn who(&self, now: u64) -> Option<String> {
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(self.file()).ok()?).ok()?;
        let (user, boot, seen) = (v["user"].as_str()?, v["boot"].as_str()?, v["seen"].as_u64()?);
        (!self.boot.is_empty() && boot == self.boot && now >= seen && now - seen <= MAX_AGE && !user.is_empty()).then(|| user.to_string())
    }

    pub fn forget(&self) {
        let _ = std::fs::remove_file(self.file());
        let _ = std::fs::remove_file(self.dir.join(HANDOVER));
        let _ = std::fs::remove_file(self.dir.join(OPEN));
    }

    /// Say that somebody is signed in (called again every few seconds with the ticket; no name, nothing to restore).
    pub fn note_open(&self, now: u64) -> Result<(), String> {
        if self.boot.is_empty() {
            return Err("the boot id is unknown".into());
        }
        // the marker is only a sign of life: while the last one is young enough nothing is written
        let fresh = std::fs::read_to_string(self.dir.join(OPEN)).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).is_some_and(|v| v["boot"].as_str() == Some(self.boot.as_str()) && v["seen"].as_u64().is_some_and(|s| now >= s && now - s < REFRESH_SECS));
        if fresh {
            return Ok(());
        }
        let v = serde_json::json!({"boot": self.boot, "seen": now});
        let (p, tmp) = (self.dir.join(OPEN), self.dir.join(format!("{OPEN}.tmp")));
        let res = (|| -> std::io::Result<()> {
            use std::io::Write;
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(v.to_string().as_bytes())?;
            f.sync_all()?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
            }
            std::fs::rename(&tmp, &p)
        })();
        if res.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        res.map_err(|e| e.to_string())
    }


    /// A live restart of the core hands the signed-in person over (F-SDK-760): the new core writes the ticket for `user` and opens a short window in
    /// which the resume is allowed whatever the developer switch says, so the UI program the new core starts is put back at the desktop and does not show
    /// the sign-in screen. Only this boot, only [`HANDOVER_SECS`], one person, no password or key in the file (the vault keys travel in the memory
    /// file of the live restart). The ticket keeps the open apps while it is fresh.
    pub fn hand_over(&self, user: &str, now: u64) -> Result<(), String> {
        self.hand_over_people(&[user.to_string()], now).map(|_| ())
    }

    /// F-SDK-4900: hand over EVERY signed-in person of a live restart. The first listed is the person on the screen and gets the ticket; the
    /// others are written in the hand-over file (names only, each once, at most [`MAX_PEOPLE`]) so they can be put back too: [`handed_over`]
    /// says so and [`switch_to`] moves the ticket to one of them without a password. Same limits as one person: this boot, [`HANDOVER_SECS`],
    /// no secret in the file. Returns the people written, in order. Stricter choice (the plan was silent): a bad name anywhere refuses the
    /// whole list, so a half-valid list never puts anybody back. To remove: use `hand_over` for one person and drop `people` from the file.
    pub fn hand_over_people(&self, users: &[String], now: u64) -> Result<Vec<String>, String> {
        let mut people: Vec<String> = Vec::new();
        for u in users {
            if u.is_empty() || u.len() > 64 || u.chars().any(char::is_control) {
                return Err("no ticket for this person".into());
            }
            if !people.contains(u) {
                people.push(u.clone());
            }
        }
        people.truncate(MAX_PEOPLE);
        let Some(first) = people.first() else { return Err("nobody to hand over".into()) };
        self.remember(first, now)?;
        let v = serde_json::json!({"boot": self.boot, "until": now + HANDOVER_SECS, "people": people});
        self.write_handover(&v)?;
        // F-SDK-4901: the person on the screen gets their open apps back whether or not the developer switch ever wrote a ticket: the live record
        // (read only now, inside this window, for a person just listed as handed over) is copied into the ticket the new screen reads.
        let (apps, items) = self.live_of(first, now);
        if !apps.is_empty() {
            self.remember_apps(first, &apps, now)?;
            self.remember_items(first, &items, now)?;
        }
        Ok(people)
    }

    /// F-SDK-4901: keep which apps `user` has open (ids) and what they hold (plain text), for a LIVE restart of the core. Unlike the ticket this is kept for every
    /// signed-in person whatever the developer switch says, and it is never a way to sign in: [`Resume::live_of`] gives it back only inside the hand-over window
    /// of this boot, only for a person the restart handed over, only while it is no older than a ticket lives. The file is mode 600, holds ids and plain items
    /// (no password, no key, no app content) and at most [`MAX_PEOPLE`] people. To remove: delete this, `live_of`, `forget_live` and the seeding in `hand_over_people`.
    pub fn remember_live(&self, user: &str, apps: &[String], items: &[(String, String)], now: u64) -> Result<(), String> {
        if self.boot.is_empty() || user.is_empty() || user.len() > 64 || user.chars().any(char::is_control) {
            return Err("nothing is kept for this person".into());
        }
        self.write_live(user, Some(apps), Some(items), now)
    }

    /// The screen says the person is still here: refresh the record and name them as the person on the screen, keeping the apps and items.
    pub fn touch_live(&self, user: &str, now: u64) -> Result<(), String> {
        if self.boot.is_empty() || user.is_empty() || user.len() > 64 || user.chars().any(char::is_control) {
            return Err("nothing is kept for this person".into());
        }
        // nothing but the time would change: leave the file alone while the last refresh is young enough (see REFRESH_SECS)
        let young = std::fs::read_to_string(self.dir.join(LIVE)).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()).is_some_and(|v| {
            v["boot"].as_str() == Some(self.boot.as_str()) && v["screen"].as_str() == Some(user) && v["people"][user]["seen"].as_u64().is_some_and(|s| now >= s && now - s < REFRESH_SECS)
        });
        if young {
            return Ok(());
        }
        self.write_live(user, None, None, now)
    }

    /// The ids of the open apps alone (the items kept stay, for the listed apps).
    pub fn update_live_apps(&self, user: &str, apps: &[String], now: u64) -> Result<(), String> {
        self.write_live(user, Some(apps), None, now)
    }

    /// The items alone (the apps kept stay; items of unlisted apps are dropped).
    pub fn update_live_items(&self, user: &str, items: &[(String, String)], now: u64) -> Result<(), String> {
        self.write_live(user, None, Some(items), now)
    }

    #[cfg(test)]
    fn live_of_for_test(&self, user: &str) -> Vec<String> {
        self.live_people().get(user).and_then(|v| v["apps"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())).unwrap_or_default()
    }

    /// The person the last refresh of the live record named (the one on the screen), if the record is of this boot.
    pub fn live_screen(&self) -> Option<String> {
        let v = std::fs::read_to_string(self.dir.join(LIVE)).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())?;
        (!self.boot.is_empty() && v["boot"].as_str() == Some(self.boot.as_str())).then(|| v["screen"].as_str().map(String::from)).flatten()
    }

    fn write_live(&self, user: &str, apps: Option<&[String]>, items: Option<&[(String, String)]>, now: u64) -> Result<(), String> {
        if self.boot.is_empty() || user.is_empty() || user.len() > 64 || user.chars().any(char::is_control) {
            return Err("nothing is kept for this person".into());
        }
        let mut people = self.live_people();
        let old = people.get(user).cloned().unwrap_or_default();
        let apps: Vec<String> = match apps {
            Some(a) => a.iter().filter(|a| app_id_ok(a)).take(MAX_APPS).cloned().collect(),
            None => old["apps"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).filter(|x| app_id_ok(x)).map(String::from).collect()).unwrap_or_default(),
        };
        let items: Vec<(String, String)> = match items {
            Some(i) => i.to_vec(),
            None => old["items"].as_object().map(|o| o.iter().filter_map(|(k, x)| x.as_str().map(|s| (k.clone(), s.to_string()))).collect()).unwrap_or_default(),
        };
        let kept: serde_json::Map<String, serde_json::Value> = items.iter().filter(|(a, i)| app_id_ok(a) && item_ok(i) && apps.contains(a)).take(MAX_APPS).map(|(a, i)| (a.clone(), serde_json::Value::String(i.clone()))).collect();
        people.insert(user.to_string(), serde_json::json!({"seen": now, "apps": apps, "items": kept}));
        while people.len() > MAX_PEOPLE {
            // the oldest record goes first
            let Some(old) = people.iter().min_by_key(|(_, v)| v["seen"].as_u64().unwrap_or(0)).map(|(k, _)| k.clone()) else { break };
            people.remove(&old);
        }
        let v = serde_json::json!({"boot": self.boot, "screen": user, "people": people});
        let (p, tmp) = (self.dir.join(LIVE), self.dir.join(format!("{LIVE}.tmp")));
        std::fs::write(&tmp, v.to_string()).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::rename(&tmp, p).map_err(|e| e.to_string())
    }

    /// The people of the live record of this boot (empty for another boot or a bad file).
    fn live_people(&self) -> serde_json::Map<String, serde_json::Value> {
        let Some(v) = std::fs::read_to_string(self.dir.join(LIVE)).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else { return Default::default() };
        if self.boot.is_empty() || v["boot"].as_str() != Some(self.boot.as_str()) {
            return Default::default();
        }
        v["people"].as_object().cloned().unwrap_or_default()
    }

    /// The apps and items the live record kept for `user`, or nothing: only when `user` was handed over by a live restart and its window is open (stricter than
    /// the ticket: no switch can open it), and the record is no older than [`MAX_AGE`] seconds.
    pub fn live_of(&self, user: &str, now: u64) -> (Vec<String>, Vec<(String, String)>) {
        if !self.handed_over(user, now) {
            return (vec![], vec![]);
        }
        let people = self.live_people();
        let Some(r) = people.get(user) else { return (vec![], vec![]) };
        if r["seen"].as_u64().is_none_or(|s| now < s || now - s > MAX_AGE) {
            return (vec![], vec![]);
        }
        let apps: Vec<String> = r["apps"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).filter(|x| app_id_ok(x)).take(MAX_APPS).map(String::from).collect()).unwrap_or_default();
        let items = r["items"].as_object().map(|o| o.iter().filter(|(k, x)| app_id_ok(k) && apps.contains(k) && x.as_str().is_some_and(item_ok)).filter_map(|(k, x)| x.as_str().map(|s| (k.clone(), s.to_string()))).collect()).unwrap_or_default();
        (apps, items)
    }

    /// A sign-out: drop the live record (every person's; only the screen writes it).
    pub fn forget_live(&self) {
        let _ = std::fs::remove_file(self.dir.join(LIVE));
    }

    /// Was `user` handed over by a live restart, and is the window still open (this boot)?
    pub fn handed_over(&self, user: &str, now: u64) -> bool {
        let Some(v) = std::fs::read_to_string(self.dir.join(HANDOVER)).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else { return false };
        !self.boot.is_empty() && v["boot"].as_str() == Some(self.boot.as_str()) && v["until"].as_u64().is_some_and(|u| now <= u) && v["people"].as_array().is_some_and(|a| a.iter().any(|p| p.as_str() == Some(user)))
    }

    /// Move the ticket to another handed-over person (the screen switches to them without a password). Refused for anybody not handed over.
    pub fn switch_to(&self, user: &str, now: u64) -> Result<(), String> {
        if !self.handed_over(user, now) {
            return Err("this person was not handed over by the live restart".into());
        }
        self.remember(user, now)
    }

    /// F-SDK-9100: the ticket by account: is `user` on the hand-over list of this boot inside its window? Writes nothing (the ticket of the person on the screen stays), so two
    /// connections of two people cannot take it from each other. Refused for anybody else.
    pub fn ticket_for(&self, user: &str, now: u64) -> Result<(), String> {
        if self.handed_over(user, now) {
            Ok(())
        } else {
            Err("this person was not handed over by the live restart".into())
        }
    }

    fn write_handover(&self, v: &serde_json::Value) -> Result<(), String> {
        let v = v.clone();
        let (p, tmp) = (self.dir.join(HANDOVER), self.dir.join(format!("{HANDOVER}.tmp")));
        std::fs::write(&tmp, v.to_string()).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::rename(&tmp, p).map_err(|e| e.to_string())
    }

    /// Is the window of a live-restart hand-over open (this boot, not past its end)?
    pub fn hand_over_open(&self, now: u64) -> bool {
        let Some(v) = std::fs::read_to_string(self.dir.join(HANDOVER)).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else { return false };
        !self.boot.is_empty() && v["boot"].as_str() == Some(self.boot.as_str()) && v["until"].as_u64().is_some_and(|u| now <= u)
    }

    /// Did the shell end while somebody was signed in, without a sign-out, in this boot? Takes the marker: true once, then false.
    /// (A marker of an earlier boot is removed and says nothing: the machine was restarted, not the screen.)
    pub fn take_unexpected_end(&self) -> bool {
        let p = self.dir.join(OPEN);
        let v = std::fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok());
        let _ = std::fs::remove_file(&p);
        v.and_then(|v| v["boot"].as_str().map(|b| !self.boot.is_empty() && b == self.boot)).unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("iyakki-resume-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_fresh_ticket_of_this_boot_names_the_person_and_goes_stale_and_is_forgotten() {
        let d = tmp("a");
        let r = Resume::with_boot(&d, "boot-1");
        assert_eq!(r.who(1000), None);
        r.remember("alice", 1000).unwrap();
        assert_eq!(r.who(1000).as_deref(), Some("alice"));
        assert_eq!(r.who(1000 + MAX_AGE).as_deref(), Some("alice"));
        assert_eq!(r.who(1000 + MAX_AGE + 1), None, "stale");
        r.remember("alice", 2000).unwrap();
        assert_eq!(r.who(2010).as_deref(), Some("alice"), "refreshing keeps it good");
        r.forget();
        assert_eq!(r.who(2010), None, "a sign-out removes it");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_open_apps_ride_in_the_ticket_for_the_same_person_only_and_go_with_it() {
        let d = tmp("apps");
        let r = Resume::with_boot(&d, "boot-1");
        assert!(r.remember_apps("alice", &["chat".into()], 5).is_err(), "no ticket yet");
        r.remember("alice", 1000).unwrap();
        r.remember_apps("alice", &["ide".into(), "chat".into(), "Bad Id!".into(), "x".repeat(40)], 1001).unwrap();
        assert_eq!(r.apps(1002), vec!["ide".to_string(), "chat".to_string()], "only plain ids, in order");
        r.remember("alice", 1010).unwrap();
        assert_eq!(r.apps(1011), vec!["ide".to_string(), "chat".to_string()], "a refresh keeps them");
        assert!(r.remember_apps("bob", &["chat".into()], 1012).is_err());
        assert_eq!(Resume::with_boot(&d, "boot-2").apps(1012), Vec::<String>::new(), "another boot");
        assert_eq!(r.apps(1010 + MAX_AGE + 1), Vec::<String>::new(), "stale");
        r.remember("bob", 1020).unwrap();
        assert!(r.apps(1021).is_empty(), "another person starts with none");
        r.forget();
        assert!(r.apps(1021).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn what_an_app_holds_rides_in_the_ticket_as_plain_text_for_listed_apps_and_goes_with_it() {
        let d = tmp("items");
        let r = Resume::with_boot(&d, "boot-1");
        r.remember("alice", 1000).unwrap();
        r.remember_apps("alice", &["edit".into(), "chat".into()], 1001).unwrap();
        let items = vec![("edit".to_string(), "/home/alice/notes.txt".to_string()), ("files".to_string(), "/x".to_string()), ("chat".to_string(), "a\nb".to_string()), ("edit2".to_string(), "x".repeat(MAX_ITEM + 1))];
        r.remember_items("alice", &items, 1002).unwrap();
        assert_eq!(r.items(1003), vec![("edit".to_string(), "/home/alice/notes.txt".to_string())], "only listed apps, only plain text");
        r.remember("alice", 1010).unwrap();
        assert_eq!(r.items(1011).len(), 1, "a refresh keeps them");
        r.remember_apps("alice", &["chat".into()], 1012).unwrap();
        assert!(r.items(1013).len() <= 1);
        assert!(r.remember_items("bob", &items, 1013).is_err());
        assert!(Resume::with_boot(&d, "boot-2").items(1013).is_empty(), "another boot");
        assert!(r.items(1010 + MAX_AGE + 5).is_empty(), "stale");
        r.forget();
        assert!(r.items(1013).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_ticket_is_worth_nothing_after_another_boot_or_with_a_clock_gone_back_or_a_bad_name() {
        let d = tmp("b");
        Resume::with_boot(&d, "boot-1").remember("alice", 1000).unwrap();
        assert_eq!(Resume::with_boot(&d, "boot-2").who(1001), None);
        assert_eq!(Resume::with_boot(&d, "boot-1").who(999), None);
        assert!(Resume::with_boot(&d, "boot-1").remember("", 1).is_err());
        assert!(Resume::with_boot(&d, "boot-1").remember("a\nb", 1).is_err());
        assert!(Resume::with_boot(&d, "").remember("alice", 1).is_err(), "an unknown boot id writes nothing");
        std::fs::write(d.join(FILE), "not json").unwrap();
        assert_eq!(Resume::with_boot(&d, "boot-1").who(1), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_switch_is_off_until_set_and_turning_it_off_removes_the_ticket_and_the_file_is_private() {
        let d = tmp("c");
        let r = Resume::with_boot(&d, "b");
        assert!(!r.switch_on());
        r.set_switch(true).unwrap();
        assert!(r.switch_on());
        r.remember("bob", 5).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(d.join(FILE)).unwrap().permissions().mode() & 0o777, 0o600);
        }
        r.set_switch(false).unwrap();
        assert!(!r.switch_on() && r.who(6).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_live_restart_hand_over_puts_one_person_back_for_a_short_window_of_this_boot_only_and_a_sign_out_ends_it() {
        let d = tmp("handover");
        let r = Resume::with_boot(&d, "boot-1");
        assert!(!r.hand_over_open(10), "no window without a hand-over");
        // the old ticket (developer switch on) carried the open apps: the hand-over keeps them
        r.remember("alice", 1000).unwrap();
        r.remember_apps("alice", &["files".to_string()], 1000).unwrap();
        r.hand_over("alice", 1005).unwrap();
        assert_eq!(r.who(1006).as_deref(), Some("alice"));
        assert_eq!(r.apps(1006), vec!["files".to_string()]);
        assert!(r.hand_over_open(1005) && r.hand_over_open(1005 + HANDOVER_SECS));
        assert!(!r.hand_over_open(1005 + HANDOVER_SECS + 1), "the window closes");
        assert!(!Resume::with_boot(&d, "boot-2").hand_over_open(1006), "another boot has no window");
        let text = std::fs::read_to_string(d.join(HANDOVER)).unwrap() + &std::fs::read_to_string(d.join(FILE)).unwrap();
        assert!(!text.contains("password") && !text.contains("key"), "no secret in the files: {text}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(d.join(HANDOVER)).unwrap().permissions().mode() & 0o777, 0o600);
        }
        // a person who signs out ends it at once
        r.forget();
        assert!(!r.hand_over_open(1006) && r.who(1006).is_none());
        // a name that cannot be a ticket hands nothing over
        assert!(r.hand_over("", 1).is_err() && !r.hand_over_open(1));
        let _ = std::fs::remove_dir_all(&d);
    }

    /// F-SDK-4900: a live restart hands over every signed-in person. The ticket holds the person on the screen (the first listed); the
    /// hand-over file lists all of them, only for this boot and the short window, and the ticket can be moved to another listed person.
    #[test]
    fn a_hand_over_lists_every_signed_in_person_and_the_ticket_can_move_to_another_listed_person_only() {
        let d = tmp("handover-many");
        let r = Resume::with_boot(&d, "boot-1");
        let people: Vec<String> = ["alice", "bob", "alice", "carol"].iter().map(|s| s.to_string()).collect();
        assert_eq!(r.hand_over_people(&people, 1000).unwrap(), vec!["alice".to_string(), "bob".to_string(), "carol".to_string()], "each once, in order");
        assert_eq!(r.who(1001).as_deref(), Some("alice"), "the first is on the screen");
        for p in ["alice", "bob", "carol"] {
            assert!(r.handed_over(p, 1001), "{p} stays signed in");
        }
        assert!(!r.handed_over("mallory", 1001), "somebody who was not handed over is not put back");
        assert!(!r.handed_over("bob", 1000 + HANDOVER_SECS + 1), "the window closes for everybody");
        assert!(!Resume::with_boot(&d, "boot-2").handed_over("bob", 1001), "another boot has nobody");
        // the ticket moves to bob on request; mallory is refused and the ticket stays
        // the ticket by account (F-SDK-9100) answers for a listed person and moves nothing
        let fresh = tmp("handover-ticket-for");
        let t = Resume::with_boot(&fresh, "boot-1");
        t.hand_over_people(&people, 1000).unwrap();
        t.ticket_for("carol", 1001).unwrap();
        assert_eq!(t.who(1002).as_deref(), Some("alice"), "asking for carol moved nothing: the person on the screen keeps the ticket");
        assert!(t.ticket_for("mallory", 1001).is_err(), "nobody who was not handed over");
        assert!(t.ticket_for("bob", 1000 + HANDOVER_SECS + 1).is_err(), "not after the window");
        assert!(Resume::with_boot(&fresh, "boot-2").ticket_for("bob", 1001).is_err(), "not in another boot");
        r.switch_to("bob", 1002).unwrap();
        assert_eq!(r.who(1003).as_deref(), Some("bob"));
        assert!(r.switch_to("mallory", 1003).is_err());
        assert_eq!(r.who(1004).as_deref(), Some("bob"));
        // the list holds no secret and is private
        let text = std::fs::read_to_string(d.join(HANDOVER)).unwrap();
        assert!(!text.contains("password") && !text.contains("key"), "{text}");
        // a sign-out of the screen ends the whole hand-over
        r.forget();
        assert!(!r.handed_over("carol", 1004));
        // nobody listed, or a bad name in the list: nothing is handed over
        assert!(r.hand_over_people(&[], 1).is_err());
        assert!(r.hand_over_people(&["".to_string()], 1).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    /// F-SDK-4901: the open apps of a person are kept in a LIVE record whatever the developer switch says; the record is only ever read back inside the
    /// hand-over window of a live restart and only for a person handed over. Written test first (red: `remember_live` did not exist).
    #[test]
    fn the_open_apps_are_kept_without_a_ticket_and_come_back_only_to_a_handed_over_person_inside_the_window() {
        let d = tmp("live-apps");
        let r = Resume::with_boot(&d, "boot-1");
        // no switch, no ticket: the live record still keeps plain ids and plain items for the person
        assert!(r.who(1000).is_none());
        r.remember_live("alice", &["ide".into(), "Bad Id!".into(), "files".into()], &[("ide".into(), "/home/alice/a.rs".into()), ("files".into(), "a\nb".into()), ("chat".into(), "/x".into())], 1000).unwrap();
        // without a hand-over nothing is read back (the record is not a ticket)
        assert_eq!(r.live_of("alice", 1001), (vec![], vec![]), "no window, no apps");
        r.hand_over_people(&["alice".to_string(), "bob".to_string()], 1005).unwrap();
        assert_eq!(r.apps(1006), vec!["ide".to_string(), "files".to_string()], "the ticket of the screen's person carries the apps of the live record");
        assert_eq!(r.items(1006), vec![("ide".to_string(), "/home/alice/a.rs".to_string())], "listed apps, plain text only");
        // bob was handed over but kept nothing; mallory was not handed over and is refused even with a record
        r.remember_live("mallory", &["chat".into()], &[], 1006).unwrap();
        assert_eq!(r.live_of("bob", 1006), (vec![], vec![]));
        assert_eq!(r.live_of("mallory", 1006), (vec![], vec![]), "a person who was not handed over gets nothing");
        // not after the window, not in another boot, not when the screen was dead longer than a ticket lives
        assert_eq!(r.live_of("alice", 1005 + HANDOVER_SECS + 1), (vec![], vec![]));
        assert_eq!(Resume::with_boot(&d, "boot-2").live_of("alice", 1006), (vec![], vec![]));
        let stale = tmp("live-apps-stale");
        let s = Resume::with_boot(&stale, "boot-1");
        s.remember_live("alice", &["ide".into()], &[], 1000).unwrap();
        s.hand_over_people(&["alice".to_string()], 1000 + MAX_AGE + 1).unwrap();
        assert!(s.apps(1000 + MAX_AGE + 2).is_empty(), "a record older than a ticket lives is not used");
        // the file is private, holds no secret, and a sign-out removes it
        let text = std::fs::read_to_string(d.join("live-apps.json")).unwrap();
        assert!(!text.contains("password") && !text.contains("key"), "{text}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(d.join("live-apps.json")).unwrap().permissions().mode() & 0o777, 0o600);
        }
        r.forget_live();
        assert!(!d.join("live-apps.json").exists());
        // the ordinary forget (called on every refresh when no ticket may be written) leaves the live record alone
        r.remember_live("alice", &["ide".into()], &[], 2000).unwrap();
        r.forget();
        assert!(d.join("live-apps.json").exists());
        // a bad name or an unknown boot writes nothing
        assert!(r.remember_live("", &[], &[], 1).is_err() && Resume::with_boot(&d, "").remember_live("alice", &[], &[], 1).is_err());
    }

    /// Owner report 2026-12-20 (constant disk writes on an idle machine). Written first (red: both rewrote the file on every call).
    #[test]
    fn a_refresh_that_changes_only_the_time_writes_the_file_at_most_every_refresh_secs() {
        let d = tmp("refresh-throttle");
        let r = Resume::with_boot(&d, "boot-1");
        let seen = |f: &str, who: Option<&str>| -> u64 {
            let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(d.join(f)).unwrap()).unwrap();
            match who { Some(u) => v["people"][u]["seen"].as_u64().unwrap(), None => v["seen"].as_u64().unwrap() }
        };
        r.touch_live("alice", 100).unwrap();
        r.note_open(100).unwrap();
        for t in [102, 104, 110, 129] {
            r.touch_live("alice", t).unwrap();
            r.note_open(t).unwrap();
        }
        assert_eq!((seen(LIVE, Some("alice")), seen(OPEN, None)), (100, 100), "young refreshes wrote nothing");
        r.touch_live("alice", 100 + REFRESH_SECS).unwrap();
        r.note_open(100 + REFRESH_SECS).unwrap();
        assert_eq!((seen(LIVE, Some("alice")), seen(OPEN, None)), (130, 130), "the next refresh is written");
        // a change is never held back: new apps are written at once, and another person or another boot too
        r.update_live_apps("alice", &["ide".into()], 131).unwrap();
        assert_eq!(r.live_of_for_test("alice"), vec!["ide".to_string()]);
        r.touch_live("bob", 132).unwrap();
        assert_eq!(seen(LIVE, Some("bob")), 132);
        // a ticket stays fresh through a whole idle stretch: refreshed every 30 s it is never 90 s old
        assert!(REFRESH_SECS * 3 <= MAX_AGE);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// F-SDK-9002 (real folder, 2026-12-20): ten idle minutes of one refresh every 2 s are driven against a REAL folder (iyakki-testkit root) and the
    /// number of times the two files really changed on disk is counted by reading them back after every call. Before the throttle this was 300
    /// changes of each file; now it is the first write plus one per REFRESH_SECS. Only the time is virtual (the given `now`); the files are real.
    /// To remove: delete this test; the throttle test above keeps the rule.
    #[test]
    fn ten_idle_minutes_of_two_second_refreshes_change_the_real_files_only_once_per_refresh_period() {
        iyakki_testkit::run("resume-idle-writes", |cx| {
            let d = cx.root().path().to_path_buf();
            let r = Resume::with_boot(&d, "boot-1");
            let read = |f: &str| std::fs::read_to_string(d.join(f)).unwrap_or_default();
            let (mut live, mut open) = (String::new(), String::new());
            let (mut live_changes, mut open_changes) = (0u32, 0u32);
            let start = 1_000u64;
            let mut t = start;
            while t < start + 600 {
                r.touch_live("alice", t).unwrap();
                r.note_open(t).unwrap();
                let (l, o) = (read(LIVE), read(OPEN));
                if l != live { live_changes += 1; live = l; }
                if o != open { open_changes += 1; open = o; }
                t += 2;
            }
            let most = (600 / REFRESH_SECS + 1) as u32;
            assert!((1..=most).contains(&live_changes), "{LIVE} changed {live_changes} times in 300 refreshes (at most {most})");
            assert!((1..=most).contains(&open_changes), "{OPEN} changed {open_changes} times in 300 refreshes (at most {most})");
            assert!(REFRESH_SECS * 3 <= MAX_AGE, "the ticket never grows older than a refresh period plus the idle step");
        });
    }

    /// F-SDK-4901: the screen refreshes ids and items in separate calls; each keeps the other, and the screen's person is the one named by the last refresh.
    #[test]
    fn the_live_record_takes_ids_and_items_in_separate_calls_for_the_person_on_the_screen() {
        let d = tmp("live-parts");
        let r = Resume::with_boot(&d, "boot-1");
        assert_eq!(r.live_screen(), None);
        r.touch_live("alice", 10).unwrap();
        assert_eq!(r.live_screen().as_deref(), Some("alice"));
        r.update_live_apps("alice", &["ide".into()], 11).unwrap();
        r.update_live_items("alice", &[("ide".into(), "/a".into())], 12).unwrap();
        r.touch_live("alice", 13).unwrap();
        r.hand_over_people(&["alice".to_string()], 14).unwrap();
        assert_eq!((r.apps(15), r.items(15)), (vec!["ide".to_string()], vec![("ide".to_string(), "/a".to_string())]), "the touch kept both");
        assert!(r.touch_live("a\nb", 1).is_err());
    }

    /// F-SDK-4901, test-e 2026-12-10: the live record is a real file: at most MAX_PEOPLE people stay (the oldest go first) and a damaged file is no record
    /// and is replaced whole by the next write.
    #[test]
    fn the_live_file_keeps_the_newest_sixteen_people_and_a_damaged_file_is_no_record_and_is_replaced() {
        let d = tmp("live-cap");
        let r = Resume::with_boot(&d, "boot-1");
        for i in 0..(MAX_PEOPLE + 4) {
            r.remember_live(&format!("u{i}"), &["ide".into()], &[], 100 + i as u64).unwrap();
        }
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(d.join("live-apps.json")).unwrap()).unwrap();
        let people = v["people"].as_object().unwrap();
        assert_eq!(people.len(), MAX_PEOPLE, "the file holds at most {MAX_PEOPLE} people");
        assert!(!people.contains_key("u0") && !people.contains_key("u3"), "the oldest went first");
        assert!(people.contains_key("u4") && people.contains_key(&format!("u{}", MAX_PEOPLE + 3)), "the newest stayed");
        // a damaged file is nobody's record; the next write makes a whole file again with only the new person
        std::fs::write(d.join("live-apps.json"), "{not json at all").unwrap();
        assert_eq!(r.live_screen(), None, "a damaged file names no screen person");
        assert_eq!(r.live_of("u5", 200), (vec![], vec![]));
        r.remember_live("alice", &["files".into()], &[], 300).unwrap();
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(d.join("live-apps.json")).unwrap()).unwrap();
        assert_eq!(v["people"].as_object().unwrap().keys().collect::<Vec<_>>(), vec!["alice"], "the damaged text was replaced");
        assert_eq!(r.live_screen().as_deref(), Some("alice"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_real_boot_id_is_read_where_there_is_one() {
        let id = boot_id();
        if cfg!(target_os = "linux") {
            assert!(!id.is_empty());
        }
    }

    #[test]
    fn a_marker_of_a_signed_in_person_is_taken_once_after_the_shell_ended_and_a_sign_out_removes_it() {
        let d = tmp("open-marker");
        let r = Resume::with_boot(&d, "boot-1");
        assert!(!r.take_unexpected_end(), "nobody was signed in");
        r.note_open(100).unwrap();
        let text = std::fs::read_to_string(d.join("session-open.json")).unwrap();
        assert!(!text.contains("alice") && text.contains("boot-1"), "no name in it: {text}");
        assert!(r.take_unexpected_end(), "the shell ended without a sign-out");
        assert!(!r.take_unexpected_end(), "taken once");
        r.note_open(200).unwrap();
        r.forget();
        assert!(!r.take_unexpected_end(), "a sign-out is not a crash");
        assert!(!d.join("session-open.json.tmp").exists());
    }

    #[test]
    fn a_marker_of_an_earlier_boot_says_nothing_and_is_removed() {
        let d = tmp("open-marker-boot");
        Resume::with_boot(&d, "boot-1").note_open(100).unwrap();
        let later = Resume::with_boot(&d, "boot-2");
        assert!(!later.take_unexpected_end(), "the machine was restarted, not the screen");
        assert!(!d.join("session-open.json").exists());
        assert!(Resume::with_boot(&d, "").note_open(1).is_err(), "an unknown boot id writes nothing");
    }
}
