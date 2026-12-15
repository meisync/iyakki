//! Names and roles of fleet members (F-FLEET-58 to F-FLEET-61; docs/development/ALPHA-8-DECISIONS.md, D-ROLES-1 to D-ROLES-8).
//!
//! A member can be given a display NAME (John, Karthik) and one or more ROLES (software engineer, tester, code reviewer, ...). Both are labels
//! for people and for the planner:
//!
//! * A name is never an identity: the member's key (its fingerprint) stays the identity, and every place that shows a name shows it WITH the
//!   short form of the key, and flags two members that carry the same name.
//! * A role is never a grant. It is a label, the kinds of task the planner sends to it by default (`kinds`) and a hint put in the task's goal.
//!   It does not change what a host may do: every task still asks the person, every merge still asks.
//! * The text is untrusted: at most 40 characters, no control or direction-changing characters, no brackets (the label puts the key in
//!   brackets), nothing that looks like a fingerprint.
//!
//! The table is kept on the computer that plans (`<data>/fleet/roles.json`, mode 0600), keyed by fleet id and member id. It is not part of the
//! signed fleet record (D-ROLES-1): a record format change would reach every member before it could be read.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

pub const MAX_NAME: usize = 40;
pub const MAX_NOTE: usize = 120;
pub const MAX_ROLES: usize = 4;

/// A built-in role: its words, the kinds of task it takes by default and the hint the planner adds to a task given to it.
pub struct Builtin {
    pub name: &'static str,
    pub kinds: &'static [&'static str],
    pub hint: &'static str,
}

/// The kinds of task a plan can name (`kind` of a feature).
pub const KINDS: [&str; 5] = ["code", "test", "review", "integrate", "tag"];

pub const BUILTIN: [Builtin; 5] = [
    Builtin { name: "software engineer", kinds: &["code"], hint: "write the change and its tests; keep the work log honest." },
    Builtin { name: "tester", kinds: &["test"], hint: "run the tests, try to break the change and report what fails." },
    Builtin { name: "individual contributor", kinds: &["code", "test", "review", "integrate", "tag"], hint: "does the whole task: change, tests and notes." },
    Builtin { name: "code reviewer", kinds: &["review"], hint: "read the change and say what is wrong or missing; do not rewrite it." },
    Builtin { name: "merge and release tagger", kinds: &["integrate", "tag"], hint: "prepare the integration and the release tag; the person still approves the merge." },
];

pub fn builtin(role: &str) -> Option<&'static Builtin> {
    let r = role.trim().to_lowercase();
    BUILTIN.iter().find(|b| b.name == r)
}

fn odd(c: char) -> bool {
    c.is_control() || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2060}'..='\u{2069}' | '\u{FEFF}')
}

/// Whether the text holds something shaped like a fingerprint group pair (`ab12-cd34`).
fn looks_like_key(s: &str) -> bool {
    let b: Vec<char> = s.chars().collect();
    b.windows(9).any(|w| w[4] == '-' && w[..4].iter().chain(w[5..].iter()).all(|c| c.is_ascii_hexdigit()))
}

/// A label (a name, a role, a note) that is safe to keep and to show; the same text comes back trimmed, or a plain refusal.
pub fn check_label(what: &str, s: &str, max: usize) -> Result<String, String> {
    let t = s.trim();
    if t.is_empty() {
        return Err(format!("the {what} is empty"));
    }
    if t.chars().count() > max {
        return Err(format!("the {what} is longer than {max} characters"));
    }
    if t.chars().any(odd) {
        return Err(format!("the {what} has a control or direction character"));
    }
    if t.chars().any(|c| matches!(c, '[' | ']' | '(' | ')')) {
        return Err(format!("the {what} may not hold brackets (the label shows the key in brackets)"));
    }
    if looks_like_key(t) {
        return Err(format!("the {what} looks like a key fingerprint"));
    }
    Ok(t.to_string())
}

/// A role as kept: the built-in words when it is one, else the custom text checked like a name.
pub fn check_role(s: &str) -> Result<String, String> {
    if let Some(b) = builtin(s) {
        return Ok(b.name.to_string());
    }
    check_label("role", s, MAX_NAME).map(|r| r.to_lowercase())
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    /// The display name; empty keeps the name the member joined with.
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub roles: Vec<String>,
    #[serde(default)]
    pub note: String,
}

impl Profile {
    /// Check and clean a profile from what a person or the assistant typed. A blank name is allowed (the joined name stays); roles are checked
    /// one by one, at most [`MAX_ROLES`], no repeats.
    pub fn checked(name: &str, roles: &[String], note: &str) -> Result<Profile, String> {
        let name = if name.trim().is_empty() { String::new() } else { check_label("name", name, MAX_NAME)? };
        if roles.len() > MAX_ROLES {
            return Err(format!("a member has at most {MAX_ROLES} roles"));
        }
        let mut out: Vec<String> = vec![];
        for r in roles {
            let r = check_role(r)?;
            if out.contains(&r) {
                return Err(format!("the role \"{r}\" is listed twice"));
            }
            out.push(r);
        }
        let note = if note.trim().is_empty() { String::new() } else { check_label("note", note, MAX_NOTE)? };
        if name.is_empty() && out.is_empty() && note.is_empty() {
            return Err("give a name, a role or a note".into());
        }
        Ok(Profile { name, roles: out, note })
    }

    /// Whether a role of this profile takes a kind of task by default (a custom role takes none).
    pub fn takes(&self, kind: &str) -> bool {
        self.roles.iter().any(|r| builtin(r).is_some_and(|b| b.kinds.contains(&kind)))
    }

    /// The hints of the roles, for the goal of a task.
    pub fn hints(&self) -> String {
        self.roles.iter().filter_map(|r| builtin(r).map(|b| format!("as {}: {}", b.name, b.hint))).collect::<Vec<_>>().join(" ")
    }
}

/// One member as the planner and the cards see it.
#[derive(Clone, Debug)]
pub struct Entry {
    pub id: String,
    pub fingerprint: String,
    /// The name the member joined with (from the signed record; untrusted text).
    pub joined_name: String,
    pub profile: Option<Profile>,
    pub me: bool,
}

impl Entry {
    pub fn name(&self) -> &str {
        self.profile.as_ref().map(|p| p.name.as_str()).filter(|n| !n.is_empty()).unwrap_or(&self.joined_name)
    }
    pub fn roles(&self) -> &[String] {
        self.profile.as_ref().map(|p| p.roles.as_slice()).unwrap_or(&[])
    }
    /// The first two groups of the fingerprint, the short form shown next to every name.
    pub fn short_key(&self) -> &str {
        self.fingerprint.get(..9).unwrap_or(&self.fingerprint)
    }
}

/// `Karthik (code reviewer) [ab12-cd34]`; a name another member also carries gets `, same name as another member` in the brackets part.
pub fn label(all: &[Entry], e: &Entry) -> String {
    label_with(all, e, e.short_key())
}

/// The same with the key text of the caller's choice (the status shows the whole fingerprint).
pub fn label_with(all: &[Entry], e: &Entry, key: &str) -> String {
    let n = e.name().to_lowercase();
    let twin = all.iter().filter(|o| o.id != e.id && o.name().to_lowercase() == n).count() > 0;
    let roles = if e.roles().is_empty() { String::new() } else { format!(" ({})", e.roles().join(", ")) };
    format!("{}{roles} [{key}]{}", e.name(), if twin { " [same name as another member]" } else { "" })
}

/// Who exists, for a refusal message.
pub fn who_exists(all: &[Entry]) -> String {
    let l: Vec<String> = all.iter().filter(|e| !e.me).map(|e| label(all, e)).collect();
    if l.is_empty() { "no other member".into() } else { l.join("; ") }
}

/// What `assignee` means: a member's name (display or joined, any case) or a role. Exactly one member for a name; every member with the role for
/// a role. A name that matches nobody, a role nobody has and a name two members carry are refused in words (never guessed).
pub fn resolve(all: &[Entry], want: &str) -> Result<Vec<Entry>, String> {
    let w = want.trim();
    if w.is_empty() {
        return Err("say a name or a role".into());
    }
    let lw = w.to_lowercase();
    let by_name: Vec<&Entry> = all.iter().filter(|e| e.name().to_lowercase() == lw || e.joined_name.to_lowercase() == lw).collect();
    match by_name.len() {
        1 => return Ok(vec![by_name[0].clone()]),
        n if n > 1 => {
            return Err(format!("\"{w}\" is the name of {n} members, so it is not clear who is meant: {}. Give the fingerprint or rename one of them with fleet_member_set.", by_name.iter().map(|e| label(all, e)).collect::<Vec<_>>().join("; ")));
        }
        _ => {}
    }
    let role = check_role(w).ok();
    let by_role: Vec<Entry> = all.iter().filter(|e| role.as_ref().is_some_and(|r| e.roles().contains(r))).cloned().collect();
    if by_role.is_empty() {
        return Err(format!("no member is called \"{w}\" and no member has the role \"{w}\". Members: {}", who_exists(all)));
    }
    Ok(by_role)
}

/// The table, kept on disk.
pub struct Book {
    path: Option<PathBuf>,
    inner: Mutex<BTreeMap<String, BTreeMap<String, Profile>>>,
}

impl Book {
    pub fn load(path: PathBuf) -> Book {
        let m: BTreeMap<String, BTreeMap<String, Profile>> = std::fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        Book { path: Some(path), inner: Mutex::new(m) }
    }

    fn guard(&self) -> std::sync::MutexGuard<'_, BTreeMap<String, BTreeMap<String, Profile>>> {
        self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn get(&self, fleet: &str, member: &str) -> Option<Profile> {
        self.guard().get(fleet).and_then(|m| m.get(member)).cloned()
    }

    /// Keep a profile and save the table (an empty one clears the member).
    pub fn set(&self, fleet: &str, member: &str, p: Profile) -> Result<(), String> {
        let mut g = self.guard();
        g.entry(fleet.to_string()).or_default().insert(member.to_string(), p);
        self.save(&g)
    }

    pub fn clear(&self, fleet: &str, member: &str) -> Result<(), String> {
        let mut g = self.guard();
        if let Some(m) = g.get_mut(fleet) {
            m.remove(member);
        }
        self.save(&g)
    }

    fn save(&self, g: &BTreeMap<String, BTreeMap<String, Profile>>) -> Result<(), String> {
        match &self.path {
            Some(p) => crate::fleet_hub::write_private(p, &serde_json::to_string_pretty(g).map_err(|e| e.to_string())?),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
#[path = "fleet_roles_tests.rs"]
mod tests;
