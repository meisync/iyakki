//! The chat tools of the SDK apps that are open, served to the core (F-SDK-2480, F-SDK-1605, D-APPTOOLS-01).
//!
//! The shell is the program that holds the open apps. On the heartbeat it (1) tells the core which tools the open apps offer, when the list changes and now and
//! then (the core forgets a program that went quiet), (2) asks the core whether the assistant called one and runs the call in the app, and (3) answers. Nothing
//! here decides who may use a tool or whether the person is asked: the core merges the list under the app's id, asks on its own card and audits; this file only
//! carries the list and the calls. While the screen is locked or nobody is signed in the list is empty and a call is answered with a sentence that says why.

use super::*;
use crate::stale_stats::mark_stale;
use iyakki_core_api::apptools::{ProgramTool, ToolCall};

/// The heartbeats between two looks at the core for a call (one heartbeat is about 33 ms).
const POLL_EVERY: u64 = 3;
/// The heartbeats between two readings of the open apps' lists.
const LIST_EVERY: u64 = 15;
/// The heartbeats after which a list that did not change is told again (the core may have restarted).
const TELL_AGAIN_EVERY: u64 = 150;

/// The person's own switch (F-SDK-2903): `off` in the core's app data (`shell` / `app-tools-offer`) keeps every open app's tools from the assistant.
/// WHAT: anything but `off` (no key, `on`) offers them. WHY: a person may want an app open without the assistant able to use it. HOW TO REMOVE: delete
/// this const, `app_tools_offered` and the two places that call it.
pub const OFFER_KEY: &str = "app-tools-offer";

/// F-SDK-7412: the app id under which the shell offers the background list and `app_foreground`.
pub const BACKGROUND_APP: &str = iyakki_core_api::apptools::SHELL_APP;

/// KI-24300: the shell's tool that opens Tales on a saved story.
pub const TALES_SHOW: &str = "tales_show";
/// KI-30301: the shell's own tool that puts an app the person may open in front (the core's `app_open` calls it).
pub const APP_OPEN: &str = "app_open";
/// KI-48266: the shell's own tool that puts the Browser in front on a web address (the core's `open_site` calls it).
pub const OPEN_SITE: &str = "open_site";

#[derive(Default)]
pub(super) struct AppToolsUi {
    /// What the core was told last, for whom, and at which heartbeat.
    told: Vec<ProgramTool>,
    user: String,
    at: u64,
    /// KI-22400: screenless copies of the installed apps that are not open, for the tools they offer (never drawn, never given a key); who they belong to.
    closed: Vec<(PApp, Box<dyn App>)>,
    closed_user: String,
    /// The apps already looked at (a copy that offers no tool is dropped, and not made again until the person signs in again).
    closed_seen: Vec<PApp>,
}

/// How many closed apps are made ready on one reading of the lists (a reading is about half a second): the copies are made one after another, never all at once.
const CLOSED_PER_READING: usize = 3;
/// The apps that are never kept closed: the Chat app's tools reach its assistant through its own session, Settings has its tools in the core, the inbox is the bell.
const NEVER_CLOSED: [PApp; 3] = [PApp::Chat, PApp::Settings, PApp::Inbox];

impl Shell {
    /// Whether this person lets the assistant use the open apps' tools (default yes).
    pub(super) fn app_tools_offered(&self, user: &str) -> bool {
        self.core.app_data().get(user, "shell", OFFER_KEY).map(|v| v.trim() != "off").unwrap_or(true)
    }

    /// The tools the open apps offer now, as the core takes them (the same tool of one app opened twice is listed once). KI-22400: the apps in the background
    /// and the installed apps that are closed offer theirs too, without coming to the front; the core asks, cards and audits them as it does for an open app.
    pub(super) fn open_app_tools(&mut self) -> Vec<ProgramTool> {
        let mut out: Vec<ProgramTool> = Vec::new();
        let push = |out: &mut Vec<ProgramTool>, app: &dyn App| {
            for (id, t) in app.app_tools() {
                if !out.iter().any(|o| o.app == id && o.name == t.name) {
                    out.push(ProgramTool { app: id.to_string(), name: t.name, description: t.description, schema: t.schema, ask: t.ask });
                }
            }
        };
        self.each_open_app(&mut |app| push(&mut out, app.as_ref()));
        for (_, app) in &self.bg.held {
            push(&mut out, app.as_ref());
        }
        self.warm_closed_apps(&out);
        let open: Vec<String> = out.iter().map(|t| t.app.clone()).collect();
        for (pa, app) in &self.app_tools.closed {
            if !open.iter().any(|o| o == pa.id()) {
                push(&mut out, app.as_ref());
            }
        }
        // KI-24300: the shell's own `tales_show`, offered whether or not Tales is open: the core's `tales_story_add` calls it to put Tales in front on the story it saved
        if self.session.as_ref().is_some_and(|s| s.policy.allows_app(PApp::Tales)) {
            out.push(ProgramTool { app: BACKGROUND_APP.to_string(), name: TALES_SHOW.to_string(), description: "Bring Tales to the front on a saved story (id from tales_library_list)".to_string(), schema: "{\"type\":\"object\",\"properties\":{\"id\":{\"type\":\"string\"}},\"required\":[\"id\"]}".to_string(), ask: true });
        }
        // KI-30301: the shell's own `app_open`, offered with nothing open
        if self.session.is_some() {
            out.push(ProgramTool { app: BACKGROUND_APP.to_string(), name: APP_OPEN.to_string(), description: "Bring an app the person may open to the front (app id or title)".to_string(), schema: "{\"type\":\"object\",\"properties\":{\"app\":{\"type\":\"string\"}},\"required\":[\"app\"]}".to_string(), ask: true });
        }
        // KI-48266: the shell's own `open_site`, for a person whose account may use the Browser
        if self.session.as_ref().is_some_and(|s| s.policy.allows_app(PApp::Browser)) {
            out.push(ProgramTool { app: BACKGROUND_APP.to_string(), name: OPEN_SITE.to_string(), description: "Bring the Browser to the front on an https or http address".to_string(), schema: "{\"type\":\"object\",\"properties\":{\"url\":{\"type\":\"string\"}},\"required\":[\"url\"]}".to_string(), ask: true });
        }
        // F-SDK-7412: the two tools of the apps in the background are the shell's own, offered while at least one is there
        if !self.bg_is_empty() {
            for t in crate::apps::sdk_background::tool_specs() {
                out.push(ProgramTool { app: BACKGROUND_APP.to_string(), name: t.name, description: t.description, schema: t.schema, ask: t.ask });
            }
        }
        // F-SHELL-APPTREE: the three tools of the running-apps tree (Shift+Super) are the shell's own, offered after sign-in
        if self.session.is_some() {
            for t in crate::apps::sdk_apptree::tool_specs() {
                out.push(ProgramTool { app: BACKGROUND_APP.to_string(), name: t.name, description: t.description, schema: t.schema, ask: t.ask });
            }
        }
        out
    }

    /// Make ready, a few at a time, the screenless copy of each installed app that is not open (KI-22400). Only an app on the UI SDK that this person's role may open,
    /// that is not hidden and is served here; a copy that offers no tool is dropped. A copy of an app that was opened since is dropped (the open one answers).
    fn warm_closed_apps(&mut self, open_tools: &[ProgramTool]) {
        let Some(user) = self.session.as_ref().map(|s| s.user.clone()) else { return };
        if self.app_tools.closed_user != user {
            self.app_tools.closed.clear();
            self.app_tools.closed_seen.clear();
            self.app_tools.closed_user = user;
        }
        let open_now: Vec<&str> = open_tools.iter().map(|t| t.app.as_str()).collect();
        // an app that was opened since: its copy goes (the open one answers) and is made again when it is closed
        let reopened: Vec<PApp> = self.app_tools.closed.iter().map(|(p, _)| *p).filter(|p| open_now.contains(&p.id())).collect();
        self.app_tools.closed.retain(|(p, _)| !reopened.contains(p));
        self.app_tools.closed_seen.retain(|p| !reopened.contains(p));
        let mut made = 0;
        for pa in PApp::ALL {
            if made >= CLOSED_PER_READING {
                break;
            }
            if NEVER_CLOSED.contains(&pa) || open_now.contains(&pa.id()) || self.app_tools.closed_seen.contains(&pa) || self.cloud.hides_app(pa) {
                continue;
            }
            self.app_tools.closed_seen.push(pa);
            let Some(cx) = self.cx_for(pa) else { return };
            if !cx.session.policy.allows_app(pa) || crate::apps::unserved::missing(pa, &cx).is_some() {
                continue;
            }
            let Some(mut app) = crate::apps::sdk_apps::tile_for_in(&cx, pa, &self.cloud) else { continue };
            made += 1;
            // the first event of an SDK tile binds it to the person's ports; it is never given anything else
            app.handle(&Event::Tick, &cx);
            if !app.app_tools().is_empty() {
                self.app_tools.closed.push((pa, app));
            }
        }
    }

    /// The screenless copy of the closed `app`, taken out of the closed list to become its screen; none when there is no copy, when it is another
    /// person's, or when the app no longer opens as an SDK screen for this person.
    pub(super) fn take_closed_copy(&mut self, app: PApp, cx: &AppCx) -> Option<Box<dyn App>> {
        if self.app_tools.closed_user != cx.session.user {
            return None;
        }
        let i = self.app_tools.closed.iter().position(|(p, _)| *p == app)?;
        crate::apps::sdk_apps::tile_for_in(cx, app, &self.cloud)?;
        self.app_tools.closed_seen.retain(|p| *p != app);
        Some(self.app_tools.closed.remove(i).1)
    }

    pub(super) fn run_app_tool_call(&mut self, call: &ToolCall) -> Result<String, String> {
        if self.is_locked() {
            return Err("the screen is locked: the person has to unlock it first".into());
        }
        let who = self.session.as_ref().map(|s| s.user.clone());
        if who.is_some_and(|u| !self.app_tools_offered(&u)) {
            return Err("the person switched off the offer of the open apps' tools to the assistant".into());
        }
        if call.app == BACKGROUND_APP {
            return match call.tool.as_str() {
                TALES_SHOW => {
                    let a = crate::apps::sdk_toolargs::Args::parse(&call.args)?;
                    let id = a.str("id").ok_or("a story id is needed")?.to_string();
                    if id.is_empty() || id.len() > 120 || id.contains(['/', '\\']) || id.starts_with('.') {
                        return Err("that is not a story id".into());
                    }
                    if !self.session.as_ref().is_some_and(|s| s.policy.allows_app(PApp::Tales)) {
                        return Err("Tales is not allowed for this account".into());
                    }
                    self.open_linked_from_app("tales");
                    if let (Some(cx), Screen::App(app, _)) = (self.cx(), &mut self.screen) {
                        app.open_item(&format!("story:{id}"), &cx);
                    }
                    mark_stale!(self);
                    Ok("Tales is in front on the story.".to_string())
                }
                OPEN_SITE => {
                    let a = crate::apps::sdk_toolargs::Args::parse(&call.args)?;
                    let url = crate::apps::chat_open_site::checked_url(a.str("url").ok_or("an address is needed")?)?;
                    if !self.session.as_ref().is_some_and(|s| s.policy.allows_app(PApp::Browser)) {
                        return Err("the Browser is not allowed for this account".into());
                    }
                    self.open_linked_from_app("browser");
                    if let (Some(cx), Screen::App(app, _)) = (self.cx(), &mut self.screen) {
                        app.open_item(&format!("newtab:{url}"), &cx);
                    }
                    mark_stale!(self);
                    Ok(format!("The Browser is in front on {}.", crate::apps::chat_open_site::host_of(&url)))
                }
                APP_OPEN => {
                    let a = crate::apps::sdk_toolargs::Args::parse(&call.args)?;
                    let mut want = a.str("app").ok_or("an app id or title is needed")?.trim().to_lowercase();
                    // KI-36201: BOARD is a tab of the AI IDE, not an app of the policy: it is opened where it lives
                    let board = want == "board";
                    if board {
                        want = "ide".into();
                    }
                    let allowed: Vec<PApp> = PApp::ALL.into_iter().filter(|p| self.session.as_ref().is_some_and(|s| s.policy.allows_app(*p))).collect();
                    let Some(pa) = allowed.iter().copied().find(|p| p.id() == want || p.label().to_lowercase() == want) else {
                        return Err(format!("there is no app `{want}` you can open; the apps are: {}", allowed.iter().map(|p| p.id()).collect::<Vec<_>>().join(", ")));
                    };
                    if board {
                        // `open_linked_from_app("ide")` is the RUNS jump back to an IDE kept aside; a person asking for the Board opens the IDE itself
                        self.open(PApp::Ide);
                    } else {
                        self.open_linked_from_app(pa.id());
                    }
                    mark_stale!(self);
                    Ok(if board { "ide is in front: the Board is a tab of the AI IDE. The board_* tools (board_view_status, board_undo and the row tools) are there only while a workspace is open in it: open a workspace first, then ask for the tools again.".to_string() } else { format!("{} is in front.", pa.id()) })
                }
                "apps_running_tree" | "app_instance_focus" | "app_instance_close" => self.apptree_tool(&call.tool, &call.args),
                "apps_background_list" => Ok(self.background_words()),
                "app_foreground" => {
                    let a = crate::apps::sdk_toolargs::Args::parse(&call.args)?;
                    let app = a.str("app").ok_or("an app id is needed (see apps_background_list)")?.to_string();
                    self.foreground_tool(&app)
                }
                other => Err(format!("{other} is not a tool of the background list")),
            };
        }
        let mut found: Option<Result<String, String>> = None;
        self.each_open_app(&mut |app| {
            if found.is_some() || !app.app_tools().iter().any(|(id, t)| *id == call.app && t.name == call.tool) {
                return;
            }
            found = Some(Self::run_guarded(app, call));
        });
        if found.is_none() {
            for (_, app) in self.bg.held.iter_mut() {
                if app.app_tools().iter().any(|(id, t)| *id == call.app && t.name == call.tool) {
                    found = Some(Self::run_guarded(app, call));
                    break;
                }
            }
        }
        if found.is_none() {
            if let Some((_, app)) = self.app_tools.closed.iter_mut().find(|(_, a)| a.app_tools().iter().any(|(id, t)| *id == call.app && t.name == call.tool)) {
                found = Some(Self::run_guarded(app, call));
                if let Some(u) = who_name(&self.session) {
                    self.env.audit.record(&u, "app.tool.closed", &format!("{}:{}", call.app, call.tool));
                }
            }
        }
        found.unwrap_or_else(|| Err(format!("{} is not open any more", call.app)))
    }

    fn run_guarded(app: &mut Box<dyn App>, call: &ToolCall) -> Result<String, String> {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.run_app_tool(&call.tool, &call.args))) {
            Ok(r) => r,
            Err(_) => Err(format!("{} stopped while it ran {}", call.app, call.tool)),
        }
    }

    /// The heartbeat's work: tell the core the list when it changed (or is due again), take one waiting call, run it, answer it.
    pub(super) fn app_tools_tick(&mut self) {
        if self.tick % POLL_EVERY != 0 {
            return;
        }
        let user = match (&self.session, self.is_locked()) {
            (Some(s), false) => s.user.clone(),
            _ => String::new(),
        };
        let core = self.core.clone();
        let tools = core.app_tools();
        // somebody left or the screen locked: the core is told at once that nothing is offered any more
        if user.is_empty() {
            self.app_tools.closed.clear();
            self.app_tools.closed_seen.clear();
            if !self.app_tools.told.is_empty() {
                let who = std::mem::take(&mut self.app_tools.user);
                self.app_tools.told.clear();
                if !who.is_empty() {
                    let _ = tools.publish(&who, &[]);
                }
            }
            return;
        }
        if self.tick % LIST_EVERY == 0 {
            let now = if self.app_tools_offered(&user) { self.open_app_tools() } else { Vec::new() };
            let due = self.tick.saturating_sub(self.app_tools.at) >= TELL_AGAIN_EVERY;
            if now != self.app_tools.told || self.app_tools.user != user || (due && !now.is_empty()) {
                if self.app_tools.user != user && !self.app_tools.user.is_empty() {
                    let _ = tools.publish(&self.app_tools.user, &[]);
                }
                // a core with no such facet refuses in words; the list is then not kept as told, so the next reading tries again
                if tools.publish(&user, &now).is_ok() {
                    self.app_tools.told = now;
                    self.app_tools.user = user.clone();
                    self.app_tools.at = self.tick;
                }
            }
        }
        if let Some(call) = tools.next_call(&user) {
            let r = self.run_app_tool_call(&call);
            let _ = tools.answer(&user, &call.id, r);
            mark_stale!(self);
        }
    }
}

fn who_name(s: &Option<Session>) -> Option<String> {
    s.as_ref().map(|s| s.user.clone())
}
