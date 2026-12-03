//! F-SDK-7412 (lane C3, 2026-12-02): apps sent to the background and brought back, like minimizing a window. This is the registry a shell keeps (the
//! SDK's part: what it holds, what the list says, the two chat tools and the audit words); the shell owns the running apps and the core keeps the list per
//! account so a screen restart keeps it (the shell side is the next step, see the row note). The registry never starts, stops or draws an app: it only
//! says which apps are in the background, with what status, and which one the person brings back.
//!
//! * A background app holds no keyboard and draws nothing: [`Registry::may_draw`] and [`Registry::may_hold_keys`] say so (the shell asks).
//! * A status of `waiting for you` raises one notification line ([`Registry::waiting_lines`]); the others stay quiet.
//! * The list is per account; one person never sees or brings back another's app.
//!
//! HOW TO REMOVE: delete this file, its tests (`background_tests.rs`) and the two `mod` lines in lib.rs.

use crate::assistant::ToolSpec;
use crate::toolargs::Args;

/// What a background app says it is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Running,
    /// A card or a question waits for the person.
    Waiting,
    Done,
}

impl Status {
    pub fn word(self) -> &'static str {
        match self {
            Status::Running => "running",
            Status::Waiting => "waiting for you",
            Status::Done => "done",
        }
    }

    pub fn from_word(w: &str) -> Option<Status> {
        match w {
            "running" => Some(Status::Running),
            "waiting for you" | "waiting" => Some(Status::Waiting),
            "done" => Some(Status::Done),
            _ => None,
        }
    }
}

/// One app in the background.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub user: String,
    /// The app's id (`ide`, `chat`, ...).
    pub app: String,
    /// The words the list shows (the app's own, e.g. `Build 40 %`); empty: none.
    pub note: String,
    pub status: Status,
}

/// At most this many apps stay in the background for one person (the shell keeps their state in memory).
pub const MAX_BACKGROUND: usize = 16;

/// The apps in the background, for every signed-in account of this screen.
#[derive(Clone, Debug, Default)]
pub struct Registry {
    entries: Vec<Entry>,
    /// What was done, as audit lines (`action`, `detail`), for the host to write out.
    audit: Vec<(String, String)>,
}

impl Registry {
    pub fn new() -> Registry {
        Registry::default()
    }

    /// Send an app to the background. `Err` (a sentence): the person has [`MAX_BACKGROUND`] already, or the app id is not a plain word. An app that is
    /// there already only gets its status and note updated.
    pub fn send(&mut self, user: &str, app: &str, status: Status, note: &str) -> Result<(), String> {
        if app.is_empty() || !app.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.') || app.len() > 48 {
            return Err("That is not an app id.".into());
        }
        let note: String = note.chars().filter(|c| !c.is_control()).take(80).collect();
        if let Some(e) = self.entries.iter_mut().find(|e| e.user == user && e.app == app) {
            e.status = status;
            e.note = note;
            return Ok(());
        }
        if self.entries.iter().filter(|e| e.user == user).count() >= MAX_BACKGROUND {
            return Err(format!("{MAX_BACKGROUND} apps are in the background already; bring one back or close one first."));
        }
        self.entries.push(Entry { user: user.into(), app: app.into(), note, status });
        self.audit.push(("app.background".into(), format!("{user} {app}")));
        Ok(())
    }

    /// The app tells its status again (a build ended, a card appeared). False: it is not in the background.
    pub fn update(&mut self, user: &str, app: &str, status: Status, note: &str) -> bool {
        match self.entries.iter_mut().find(|e| e.user == user && e.app == app) {
            Some(e) => {
                e.status = status;
                e.note = note.chars().filter(|c| !c.is_control()).take(80).collect();
                true
            }
            None => false,
        }
    }

    /// Bring an app back to the front: it leaves the list. `None`: it was not in the background (or is another person's).
    pub fn bring_front(&mut self, user: &str, app: &str) -> Option<Entry> {
        let at = self.entries.iter().position(|e| e.user == user && e.app == app)?;
        self.audit.push(("app.foreground".into(), format!("{user} {app}")));
        Some(self.entries.remove(at))
    }

    /// The person's background apps, those that wait for them first, then the running ones, then the finished ones; each group in the order sent.
    pub fn list(&self, user: &str) -> Vec<Entry> {
        let mut v: Vec<Entry> = self.entries.iter().filter(|e| e.user == user).cloned().collect();
        v.sort_by_key(|e| match e.status {
            Status::Waiting => 0,
            Status::Running => 1,
            Status::Done => 2,
        });
        v
    }

    /// A background app draws nothing and holds no keyboard (the shell asks before it gives either to an app).
    pub fn may_draw(&self, user: &str, app: &str) -> bool {
        !self.is_background(user, app)
    }

    pub fn may_hold_keys(&self, user: &str, app: &str) -> bool {
        !self.is_background(user, app)
    }

    pub fn is_background(&self, user: &str, app: &str) -> bool {
        self.entries.iter().any(|e| e.user == user && e.app == app)
    }

    /// The notification lines of the apps that wait for the person: one line each, keyed by the app (the inbox keeps one line for each key).
    pub fn waiting_lines(&self, user: &str) -> Vec<(String, String)> {
        self.entries.iter().filter(|e| e.user == user && e.status == Status::Waiting).map(|e| (format!("background/{}", e.app), if e.note.is_empty() { format!("{} waits for you", e.app) } else { format!("{} waits for you: {}", e.app, e.note) })).collect()
    }

    /// The audit lines written since the last call, `(action, detail)`.
    pub fn take_audit(&mut self) -> Vec<(String, String)> {
        std::mem::take(&mut self.audit)
    }

    /// The words of the list, one line for each app: `ide: waiting for you (Build 40 %)`; `No apps are in the background.` when there are none.
    pub fn words(&self, user: &str) -> String {
        let l = self.list(user);
        if l.is_empty() {
            return "No apps are in the background.".into();
        }
        l.iter().map(|e| if e.note.is_empty() { format!("{}: {}", e.app, e.status.word()) } else { format!("{}: {} ({})", e.app, e.status.word(), e.note) }).collect::<Vec<_>>().join("\n")
    }
}

/// The two chat tools of the row: the list is a free read, bringing an app back asks (it changes what is on the screen).
pub fn tool_specs() -> Vec<ToolSpec> {
    vec![
        ToolSpec::new("apps_background_list", "List the apps that are in the background (name, status, a few words), those that wait for the person first", "{\"type\":\"object\",\"properties\":{}}", false),
        ToolSpec::new("app_foreground", "Bring one background app back to the front (app id from apps_background_list); the person is asked first", "{\"type\":\"object\",\"properties\":{\"app\":{\"type\":\"string\"}},\"required\":[\"app\"]}", true),
    ]
}

/// Serve one of the two tools for `user`. The host does the bringing (it owns the running app): `foreground` is told the app id and answers whether the
/// app is in front now; the registry only forgets the entry once the host said yes, so a refusal keeps the app where it was.
pub fn run_tool(reg: &mut Registry, user: &str, tool: &str, args: &str, foreground: &mut dyn FnMut(&str) -> Result<(), String>) -> Result<String, String> {
    match tool {
        "apps_background_list" => Ok(reg.words(user)),
        "app_foreground" => {
            let a = Args::parse(args)?;
            let app = a.str("app").ok_or("an app id is needed (see apps_background_list)")?.to_string();
            if !reg.is_background(user, &app) {
                return Err(format!("{app} is not in the background."));
            }
            foreground(&app)?;
            reg.bring_front(user, &app);
            Ok(format!("{app} is in front."))
        }
        _ => Err("not a background tool".into()),
    }
}
