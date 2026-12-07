//! Settings -> Notifications -> "Where to reach me": the Matrix account as a `SettingsPanel` (deep link `tab:matrix`, item `matrix:add` opens the form). A form
//! (name, address of the homeserver, how to sign in, user name, password or access token, room), a test message, the copy of new messages into the INBOX (per
//! account and per room) and removal. Sign-in and the test run in the background and are read on the heartbeat. The password is typed in a masked field, goes to
//! the port once as a [`Secret`] and is not kept; the token goes into the person's vault; nothing here shows or audits either. Keys: `a` add, `t` test, `m` copy
//! on or off, `r` the next room in or out of the copy, `x` remove.

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::toolargs::Args;

use crate::cards::{self, CardSpec};
use crate::draw::{Ink, Tone};
use crate::page::{Acts, Modals, Out, Shell};
use crate::ports::{MatrixAuth, MatrixPort, MatrixRoom, Secret};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "matrix account homeserver element where to reach me message messaging inbox copy mirror room test token chat notify";

const A_FORM: u32 = 2000;
/// The key of the removal question (the form is 0).
const K_REMOVE: u8 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Add,
    Test,
    Mirror,
    Room,
    Remove,
    Notifications,
    Body,
    Menu,
}

pub struct MatrixPanel {
    shell: Shell<Act>,
    modals: Modals<u8>,
    st: State,
}

struct State {
    port: Box<dyn MatrixPort>,
    status: Option<(bool, String)>,
    /// Which saved room the next `r` switches (it goes round the rooms).
    room_cursor: usize,
    open: Option<Open>,
    menu: bool,
    shown: bool,
}

impl MatrixPanel {
    pub fn new(port: Box<dyn MatrixPort>) -> MatrixPanel {
        MatrixPanel { shell: Shell::default(), modals: Modals::default(), st: State { port, status: None, room_cursor: 0, open: None, menu: false, shown: false } }
    }
    pub fn status(&self) -> Option<&(bool, String)> {
        self.st.status.as_ref()
    }
    pub fn modal_open(&self) -> bool {
        self.modals.is_open()
    }
}

fn form() -> ModalForm {
    ModalForm::new(A_FORM, "Matrix account (rooms without encryption only)")
        .text("Name for this account", "Home", "for example Home")
        .text("Homeserver address", "", "https://matrix.example.org, or cluster://iyakki-matrix/matrix:8008 for the server from Store")
        .choice("Sign in with", &["user name and password", "an access token"], 0, "")
        .text("User name (not needed with a token)", "", "the part before the colon, for example alice")
        .secret("Password, or the access token", "the password is used once and not kept; the token goes into your vault")
        .text("Room id (empty: the only room you are in)", "", "!abcdef:server.org (Element: room settings, Advanced). The room must not be encrypted")
}

/// The saved rooms in words: `room "main"`, or `rooms "main" (2 unread), "alerts" (left out)` when there are several or a room is left out of the copy or has
/// unread copies.
pub fn rooms_words(rooms: &[MatrixRoom], unread: &[(String, usize)]) -> String {
    match rooms {
        [] => "no room yet".to_string(),
        [r] if r.mirror && unread.iter().all(|(_, n)| *n == 0) => format!("room \"{}\"", r.name),
        _ => {
            let parts: Vec<String> = rooms
                .iter()
                .map(|r| {
                    let n = unread.iter().find(|(name, _)| name == &r.name).map_or(0, |(_, n)| *n);
                    if !r.mirror {
                        format!("\"{}\" (left out)", r.name)
                    } else if n > 0 {
                        format!("\"{}\" ({n} unread)", r.name)
                    } else {
                        format!("\"{}\"", r.name)
                    }
                })
                .collect();
            format!("{} {}", if rooms.len() == 1 { "room" } else { "rooms" }, parts.join(", "))
        }
    }
}

impl State {
    fn say(&mut self, ok: bool, t: impl Into<String>) {
        self.status = Some((ok, t.into()));
    }

    fn poll(&mut self) {
        if let Some((ok, t)) = self.port.poll() {
            self.say(ok, t);
        }
    }

    fn act(&mut self, a: Act, m: &mut Modals<u8>) {
        let f = self.port.facts();
        match a {
            Act::Menu => {
                self.menu = !self.menu;
                return;
            }
            Act::Body => {
                self.shown = !self.shown;
                return;
            }
            _ => self.menu = false,
        }
        match a {
            Act::Menu | Act::Body => {}
            Act::Notifications => self.open = Some(Open::Tab("notifications".into())),
            Act::Add => m.open_form(0, form()),
            Act::Test => match self.port.test_send() {
                Ok(()) => self.say(true, "Sending a test message..."),
                Err(e) => self.say(false, e),
            },
            Act::Mirror => {
                let Some(acc) = f.account else { return self.say(false, "Connect a Matrix account first.") };
                let on = !f.mirror_on;
                match self.port.set_mirror(on) {
                    Ok(()) => {
                        self.port.audit("msg.mirror.set", &format!("account={} on={on}", acc.id));
                        self.say(true, if on { format!("New messages of the rooms you saved for {} are now copied into the INBOX, about once a minute. Nothing is sent because of them.", acc.label) } else { format!("Messages of {} are no longer copied into the INBOX.", acc.label) });
                    }
                    Err(e) => self.say(false, e),
                }
            }
            Act::Room => {
                let Some(acc) = f.account else { return self.say(false, "Connect a Matrix account first.") };
                if f.rooms.is_empty() {
                    return self.say(false, "There is no saved room yet.");
                }
                let r = &f.rooms[self.room_cursor % f.rooms.len()];
                self.room_cursor = (self.room_cursor + 1) % f.rooms.len();
                match self.port.set_room_mirror(&r.name, !r.mirror) {
                    Ok(now) => {
                        self.port.audit("msg.mirror.room", &format!("account={} room=\"{}\" on={}", acc.id, now.name, now.mirror));
                        let more = if f.rooms.len() > 1 { " Choose it again for the next room." } else { "" };
                        self.say(true, if now.mirror { format!("The room \"{}\" is copied into the INBOX again.{more}", now.name) } else { format!("The room \"{}\" is left out of the copy into the INBOX; what is there stays.{more}", now.name) });
                    }
                    Err(e) => self.say(false, e),
                }
            }
            Act::Remove => match f.account {
                // KI-4895: the account and its token leave the vault only after a question
                Some(acc) => m.ask(K_REMOVE, "Remove the Matrix account", &format!("Remove the Matrix account {} and its token from your vault? You would have to sign in again to use it.", acc.label), "Yes, remove", true),
                None => match self.port.remove() {
                    Ok(label) => self.say(true, format!("Removed the Matrix account {label} and its token from your vault.")),
                    Err(e) => self.say(false, e),
                },
            },
        }
    }

    /// The question of `Act::Remove` was answered yes.
    fn remove_now(&mut self) {
        match self.port.remove() {
            Ok(label) => self.say(true, format!("Removed the Matrix account {label} and its token from your vault.")),
            Err(e) => self.say(false, e),
        }
    }

    /// The form was filled in: the port checks the address and the network policy, then signs in in the background.
    fn submit(&mut self, f: &mut ModalForm) -> Result<String, String> {
        if self.port.busy().is_some() {
            return Err("A Matrix job is still running.".into());
        }
        let secret = Secret::new(&f.raw(4));
        if secret.is_empty() {
            return Err("Enter the password, or paste the access token.".into());
        }
        let auth = if f.choice_of(2) == 0 {
            if f.value(3).is_empty() {
                return Err("Enter the user name.".into());
            }
            MatrixAuth::Password { user: f.value(3), password: secret }
        } else {
            MatrixAuth::Token(secret)
        };
        self.port.add(&f.value(0), &f.value(1), auth, &f.value(5))?;
        f.clear_secrets();
        Ok("Signing in to the Matrix server...".into())
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let f = self.port.facts();
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        y = ink.para(c, 0.0, y, w, "Where the assistant and your flows can reach you, and where your messages are copied from.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        let busy = self.port.busy();
        let spec = match &f.account {
            None => {
                let mut sp = CardSpec::new("Matrix", &busy.map(|b| format!("{b}...")).unwrap_or_else(|| "Not set up. Connect your own server or any homeserver.".into()), Tone::Warn).body(acts.reg(Act::Body), self.shown).button("Connect a Matrix account", acts.reg(Act::Add), true);
                sp = sp.menu(acts.reg(Act::Menu), self.menu, vec![("Notifications".to_string(), acts.reg(Act::Notifications), false)]);
                sp.detail("Flows send through the Notify step (Also tell me by: matrix).")
            }
            Some(a) => {
                let unread = if f.mirror_on { f.unread.clone() } else { Vec::new() };
                let room = rooms_words(&f.rooms, &unread);
                let state = match busy {
                    Some(b) => format!("{b}..."),
                    None => format!("Connected, {room}. New messages are {} the INBOX.", if f.mirror_on { "copied into" } else { "not copied into" }),
                };
                let items = vec![
                    ("Matrix account...".to_string(), acts.reg(Act::Add), false),
                    ("Room in or out of the copy".to_string(), acts.reg(Act::Room), false),
                    ("Notifications".to_string(), acts.reg(Act::Notifications), false),
                    ("Remove Matrix account".to_string(), acts.reg(Act::Remove), true),
                ];
                CardSpec::new(&a.label, &state, Tone::Good)
                    .badge(&a.user_id)
                    .body(acts.reg(Act::Body), self.shown)
                    .switch(f.mirror_on, acts.reg(Act::Mirror))
                    .button("Test message", acts.reg(Act::Test), true)
                    .menu(acts.reg(Act::Menu), self.menu, items)
                    .detail(&format!("Server: {}. The switch copies new messages of your saved rooms into the INBOX, about once a minute.", a.homeserver))
                    .detail("Flows send through the Notify step (Also tell me by: matrix).")
            }
        };
        cards::draw(ink, c, 0.0, y, w, &spec)
    }
}

impl SettingsPanel for MatrixPanel {
    fn id(&self) -> &'static str {
        "matrix"
    }
    fn title(&self) -> String {
        "Matrix account".into()
    }
    fn area(&self) -> &'static str {
        crate::AREA
    }
    fn group(&self) -> &'static str {
        crate::GROUP
    }
    fn keywords(&self) -> &'static str {
        KEYWORDS
    }
    fn gate(&self) -> Gate {
        Gate::EVERYONE
    }
    fn port(&self) -> &'static str {
        "MatrixPort"
    }
    fn summary(&self) -> Option<String> {
        Some(match self.st.port.facts().account {
            Some(a) => format!("Matrix {} ({})", a.label, a.user_id),
            None => "No Matrix account".to_string(),
        })
    }
    fn deep_links(&self) -> &'static [&'static str] {
        &["matrix:add"]
    }
    fn open_item(&mut self, item: &str) {
        if item == "matrix:add" {
            self.modals.open_form(0, form());
        }
    }
    fn take_open(&mut self) -> Option<Open> {
        self.st.open.take()
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("message_unread", "Say how many unread copies of Matrix messages each saved room has. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("message_mirror_set", "Copy new messages of the saved Matrix rooms into the INBOX, or stop.", r#"{"type":"object","properties":{"on":{"type":"boolean"}},"required":["on"]}"#, true),
            ToolSpec::new("message_room_mirror_set", "Put one saved room in or out of the copy into the INBOX.", r#"{"type":"object","properties":{"room":{"type":"string"},"on":{"type":"boolean"}},"required":["room","on"]}"#, true),
        ]
    }
    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the unread copies by room, and the copy into the INBOX switched on or off for all rooms or for one room (by name) through the same port
    /// calls and the same audit lines as the keys `m` and `r`. The state it already has changes and audits nothing; each tool names its value, the keys flip.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let f = self.st.port.facts();
        match tool {
            "message_unread" => {
                let Some(acc) = &f.account else { return Ok("No Matrix account is connected.".into()) };
                let rooms: Vec<String> = f.rooms.iter().map(|r| format!("{}: {} unread{}", r.name, f.unread.iter().find(|(n, _)| *n == r.name).map_or(0, |(_, n)| *n), if r.mirror { "" } else { " (left out of the copy)" })).collect();
                Ok(format!("Matrix {}: the copy into the INBOX is {}. {}", acc.label, if f.mirror_on { "on" } else { "off" }, if rooms.is_empty() { "No room is saved.".to_string() } else { rooms.join("; ") }))
            }
            "message_mirror_set" => {
                let on = Args::parse(args_json)?.bool("on").ok_or("Say on: true or false.")?;
                let Some(acc) = &f.account else { return Err("Connect a Matrix account first.".into()) };
                if f.mirror_on == on {
                    return Ok(format!("The copy into the INBOX is already {}.", if on { "on" } else { "off" }));
                }
                self.st.port.set_mirror(on)?;
                self.st.port.audit("msg.mirror.set", &format!("account={} on={on}", acc.id));
                Ok(if on { format!("New messages of the rooms you saved for {} are now copied into the INBOX, about once a minute.", acc.label) } else { format!("Messages of {} are no longer copied into the INBOX.", acc.label) })
            }
            "message_room_mirror_set" => {
                let a = Args::parse(args_json)?;
                let (Some(room), Some(on)) = (a.str("room"), a.bool("on")) else { return Err("Say the room and on (true or false).".into()) };
                let Some(acc) = &f.account else { return Err("Connect a Matrix account first.".into()) };
                let Some(r) = f.rooms.iter().find(|r| r.name.eq_ignore_ascii_case(room.trim())) else {
                    return Err(format!("There is no saved room called {room}. The rooms are {}.", f.rooms.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(", ")));
                };
                if r.mirror == on {
                    return Ok(format!("The room \"{}\" is already {}.", r.name, if on { "copied into the INBOX" } else { "left out of the copy" }));
                }
                let now = self.st.port.set_room_mirror(&r.name, on)?;
                self.st.port.audit("msg.mirror.room", &format!("account={} room=\"{}\" on={}", acc.id, now.name, now.mirror));
                Ok(if now.mirror { format!("The room \"{}\" is copied into the INBOX again.", now.name) } else { format!("The room \"{}\" is left out of the copy into the INBOX; what is there stays.", now.name) })
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if let UiEvent::Tick = ev {
            self.st.poll();
            return Flow::Stay;
        }
        if self.modals.is_open() {
            match self.modals.feed(ev) {
                Out::Submit(k, mut f) => match self.st.submit(&mut f) {
                    Ok(m) => self.st.say(true, m),
                    Err(e) => self.modals.reopen(k, f, &e),
                },
                Out::Yes(K_REMOVE) => self.st.remove_now(),
                Out::Yes(_) | Out::No(_) | Out::None => {}
            }
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(UiKey::Esc) => return if std::mem::take(&mut self.st.menu) { Flow::Stay } else { Flow::Back },
            UiEvent::Key(UiKey::Char('a')) => self.st.act(Act::Add, &mut self.modals),
            UiEvent::Key(UiKey::Char('t')) => self.st.act(Act::Test, &mut self.modals),
            UiEvent::Key(UiKey::Char('m')) => self.st.act(Act::Mirror, &mut self.modals),
            UiEvent::Key(UiKey::Char('r')) => self.st.act(Act::Room, &mut self.modals),
            UiEvent::Key(UiKey::Char('x')) => self.st.act(Act::Remove, &mut self.modals),
            other => {
                if let Some(a) = self.shell.event(other) {
                    self.st.act(a, &mut self.modals);
                }
            }
        }
        Flow::Stay
    }
    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let st = &mut self.st;
        self.shell.draw(canvas, cx, &mut |c, ink, w, acts| st.body(c, ink, w, acts));
        self.modals.draw(canvas, cx);
    }
}
