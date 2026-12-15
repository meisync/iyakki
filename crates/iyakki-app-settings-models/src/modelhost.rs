//! Settings -> Model host as a `SettingsPanel` (deep link `tab:modelhost`, and the item `modelhost:mac` or `modelhost:pc` from the Store): add a Mac or a PC on
//! your own network that runs a model server (Ollama, LM Studio, llama.cpp, vLLM) to Models. The person types a nickname and the computer's address (and an
//! API key if the server needs one, in a masked field: a [`Secret`] that goes to the port once and is never audited or drawn), then Tests the connection and
//! adds the host; an address outside the local network needs the word the port names, typed on purpose. Scan looks for servers on the local network and fills
//! the address. A kept host can be tested, published to the cluster, taken out of it or removed (asks first). Administrators only.
//! Keys: `M` Mac, `P` PC, `1` to `4` server, `e` details, `t` test, `a` test and add, `s` scan, Up and Down choose a kept host.

use iyakki_settings_panel::{Gate, Open};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::modalform::ModalForm;

use crate::draw::{Ink, Tone};
use iyakki_settings_panel::cards::{self as cards, CardSpec, Ink as CInk, Tone as CTone};
use iyakki_settings_panel::rows::{self, Control, Group, Row as SRow};
use iyakki_ui_sdk::cards::Tone as BadgeTone;
use crate::page::{admin_only, note, working, Acts, Body, Meta, Modals, Pg, Status, A_MODAL};
use crate::ports::{HostAct, HostDraft, HostRow, ModelHostPort, Secret};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "model host mac pc studio ollama lm studio llama.cpp vllm network lan address scan publish cluster remote gpu server";

pub type ModelHostPanel = Pg<ModelHost>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Mac(bool),
    Server(usize),
    Details,
    Test,
    TestAdd,
    Scan,
    Use(usize),
    Pick(usize),
    Host(HostAct),
    /// A button of the card of kept host `i`.
    HostOf(usize, HostAct),
    Menu(usize),
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Details,
    Remove,
}

pub struct ModelHost {
    port: Box<dyn ModelHostPort>,
    mac: bool,
    server: usize,
    nickname: String,
    address: String,
    key: Secret,
    confirm: String,
    sel: usize,
    menu: Option<usize>,
    status: Status,
    open: Option<Open>,
}

pub fn panel(port: Box<dyn ModelHostPort>) -> ModelHostPanel {
    let meta = Meta { id: "modelhost", aliases: &[], title: "Model host", keywords: KEYWORDS, gate: Gate::ADMIN, port: "ModelHostPort", deep_links: &["modelhost:"], tools: tools };
    let b = ModelHost { port, mac: true, server: 0, nickname: String::new(), address: String::new(), key: Secret::default(), confirm: String::new(), sel: 0, menu: None, status: None, open: None };
    Pg::new(meta, crate::AREA, crate::GROUP, b)
}

fn tools() -> Vec<ToolSpec> {
    let none = r#"{"type":"object","properties":{}}"#;
    vec![ToolSpec::new("models_list", "List the model providers, among them the model hosts kept on your network. Never shows a key. Changes nothing.", none, false)]
}

impl ModelHost {
    fn draft(&self) -> HostDraft {
        HostDraft { mac: self.mac, server: self.server, nickname: self.nickname.clone(), address: self.address.clone(), key: self.key.clone(), confirm: self.confirm.clone() }
    }

    fn start(&mut self, r: Result<(), String>) {
        if let Err(e) = r {
            self.say(false, e);
        }
    }

    fn host(&self) -> Option<HostRow> {
        self.port.hosts().into_iter().nth(self.sel)
    }

    fn test(&mut self, add: bool) {
        if !admin_only(&*self.port, &mut self.status, "Model host") {
            return;
        }
        let d = self.draft();
        if let Err(e) = self.port.check(&d, add) {
            return self.say(false, e);
        }
        self.port.audit(if add { "settings.modelhost.add" } else { "settings.modelhost.test" }, &format!("{}-{} {}", if self.mac { "mac" } else { "pc" }, self.nickname, self.address));
        let r = self.port.start_test(&d, add);
        self.start(r);
    }
}

impl Body for ModelHost {
    type Act = Act;
    type Kind = Kind;

    fn close_menu(&mut self) -> bool {
        self.menu.take().is_some()
    }

    fn status_mut(&mut self) -> &mut Status {
        &mut self.status
    }

    fn tick(&mut self, _m: &mut Modals<Kind>) {
        if let Some(r) = self.port.take_done() {
            match r {
                Ok(t) => self.say(true, t),
                Err(e) => self.say(false, e),
            }
        }
    }

    fn key(&mut self, c: char) -> Option<Act> {
        Some(match c {
            'M' => Act::Mac(true),
            'P' => Act::Mac(false),
            '1'..='4' => Act::Server(c as usize - '1' as usize),
            'e' => Act::Details,
            't' => Act::Test,
            'a' => Act::TestAdd,
            's' => Act::Scan,
            _ => return None,
        })
    }

    fn open_item(&mut self, item: &str, _m: &mut Modals<Kind>) {
        if let Some(which) = item.strip_prefix("modelhost:") {
            self.mac = which != "pc";
        }
    }

    fn act(&mut self, a: Act, m: &mut Modals<Kind>) {
        if !matches!(a, Act::Back | Act::Pick(_) | Act::Use(_) | Act::Menu(_)) && !admin_only(&*self.port, &mut self.status, "Model host") {
            return;
        }
        match a {
            Act::Back => self.open = Some(Open::Tab("models".into())),
            Act::Mac(mac) => self.mac = mac,
            Act::Server(i) => self.server = i.min(self.port.servers().len().saturating_sub(1)),
            Act::Pick(i) => self.sel = i,
            Act::Menu(i) => self.menu = if self.menu == Some(i) { None } else { Some(i) },
            Act::HostOf(i, h) => {
                self.sel = i;
                self.menu = None;
                self.act(Act::Host(h), m);
            }
            Act::Use(i) => {
                if let Some(f) = self.port.found().get(i) {
                    self.address = f.address.clone();
                    self.say(true, if self.nickname.is_empty() { "Address filled in. Give it a nickname (Edit details), then Test and Add to Models." } else { "Address filled in. Press Test." });
                }
            }
            Act::Details => {
                let port = self.port.public_word();
                m.open_form(Kind::Details, ModalForm::new(A_MODAL, if self.mac { "Model host: Mac" } else { "Model host: PC" })
                    .text("Nickname", &self.nickname, "for example studio: the provider is named mac-studio (letters and digits)")
                    .text("Address", &self.address, "the computer's address on your network, for example 192.168.1.20 or studio.local; add :port for another port")
                    .secret("API key (optional)", "only if the server needs one; stored in the system vault when you add the host")
                    .text("Outside your network?", &self.confirm, &format!("type {port} only for an address that is not on your local network (your prompts then cross the internet unencrypted)")));
            }
            Act::Test => self.test(false),
            Act::TestAdd => self.test(true),
            Act::Scan => {
                self.port.audit("settings.modelhost.scan", "local /24");
                let r = self.port.start_scan();
                self.start(r);
            }
            Act::Host(h) => {
                let Some(host) = self.host() else { return self.say(false, "Choose a kept host first.") };
                if h == HostAct::Remove {
                    return m.ask(Kind::Remove, "Remove host", &format!("Remove the model host \u{201C}{}\u{201D} from Models?", host.id), "Remove", true);
                }
                self.port.audit("settings.modelhost.action", &format!("{} {}", host.id, h.word()));
                let r = self.port.start_host_action(&host.id, h);
                self.start(r);
            }
        }
    }

    fn submit(&mut self, _k: Kind, f: &ModalForm, _m: &mut Modals<Kind>) -> Result<String, String> {
        let mut d = self.draft();
        d.nickname = f.value(0);
        d.address = f.value(1);
        d.confirm = f.value(3);
        let key = Secret::new(&f.raw(2));
        if !key.is_empty() {
            d.key = key;
        }
        if !d.nickname.is_empty() || !d.address.is_empty() {
            self.port.check(&d, !d.nickname.is_empty())?;
        }
        self.nickname = d.nickname;
        self.address = d.address;
        self.confirm = d.confirm;
        self.key = d.key;
        Ok("Saved. Press Test to check the connection.".into())
    }

    fn yes(&mut self, k: Kind, _m: &mut Modals<Kind>) {
        if k != Kind::Remove || !admin_only(&*self.port, &mut self.status, "Model host") {
            return;
        }
        let Some(host) = self.host() else { return };
        self.port.audit("settings.modelhost.action", &format!("{} remove", host.id));
        let r = self.port.start_host_action(&host.id, HostAct::Remove);
        self.start(r);
        self.sel = 0;
    }

    fn summary(&self) -> Option<String> {
        let n = self.port.hosts().len();
        (n > 0).then(|| format!("{n} model host(s) kept"))
    }

    fn take_open(&mut self) -> Option<Open> {
        self.open.take()
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let st = self.status.clone();
        let ci = CInk { th: ink.th, m: ink.m };
        let mut y = ink.status(c, 0.0, 0.0, w, &st);
        y = working(c, ink, y, w, self.port.busy());
        y = note(c, ink, y, w, "Run a model server on a Mac or a PC on your own network, then add it here. Prompts stay on your network.");
        let servers = self.port.servers();
        let next = if servers.is_empty() { 0 } else { (self.server + 1) % servers.len() };
        let mut rs = vec![
            SRow::new("Computer", "", Control::Choice(if self.mac { "Mac" } else { "PC" }.into()), acts.reg(Act::Mac(!self.mac))),
            SRow::new("Server program", "Ollama, LM Studio, llama.cpp or vLLM.", Control::Choice(servers.get(self.server).cloned().unwrap_or_default()), acts.reg(Act::Server(next))),
            SRow::new("Nickname", "", Control::Choice(if self.nickname.is_empty() { "(not set)".into() } else { self.nickname.clone() }), acts.reg(Act::Details)),
            SRow::new("Address", "", Control::Choice(if self.address.is_empty() { "(not set)".into() } else { self.address.clone() }), acts.reg(Act::Details)),
            SRow::new("API key", "Typed in a masked field, never shown.", Control::Choice(if self.key.is_empty() { "none".into() } else { "typed (not shown)".into() }), acts.reg(Act::Details)),
            SRow::new("Test", "Try the connection.", Control::Chevron, acts.reg(Act::Test)),
            SRow::new("Test and add to Models", "", Control::Chevron, acts.reg(Act::TestAdd)),
            SRow::new("Scan my network", "Look for model servers and fill in the address.", Control::Chevron, acts.reg(Act::Scan)),
        ];
        if let Some(r) = self.port.report() {
            rs.push(SRow::new("Last answer", &r, Control::Value(String::new()), 0).tone(CTone::Text));
        }
        y = rows::draw(ci, c, 0.0, y, w, &Group::new("Add a host", rs));
        let found = self.port.found();
        if !found.is_empty() {
            let rs: Vec<SRow> = found.iter().enumerate().map(|(i, f)| SRow::new(&format!("{}  ({})", f.address, f.app), "Choose it to fill in its address.", Control::Chevron, acts.reg(Act::Use(i)))).collect();
            y = rows::draw(ci, c, 0.0, y, w, &Group::new("Found on your network", rs));
        }
        let hosts = self.port.hosts();
        self.sel = self.sel.min(hosts.len().saturating_sub(1));
        y = ink.para(c, 0.0, y, w, &if hosts.is_empty() { "Kept hosts: none yet".to_string() } else { "Kept hosts".to_string() }, iyakki_ui_sdk::size::TypeRole::Large, Tone::Text, iyakki_ui_sdk::canvas::TextStyle::Bold);
        for (i, h) in hosts.iter().enumerate() {
            let mut menu_items = vec![
                (if h.in_cluster { "Take out of the cluster" } else { "Publish to the cluster" }.to_string(), acts.reg(Act::HostOf(i, if h.in_cluster { HostAct::Unpublish } else { HostAct::Publish })), false),
                ("Test from the cluster".to_string(), acts.reg(Act::HostOf(i, HostAct::ClusterTest)), false),
            ];
            menu_items.push(("Remove".to_string(), acts.reg(Act::HostOf(i, HostAct::Remove)), true));
            let mut badges = Vec::new();
            if h.in_cluster {
                badges.push(("published to the cluster".to_string(), BadgeTone::Accent));
            }
            let spec = CardSpec {
                name: h.id.clone(),
                badges,
                state: h.label.clone(),
                tone: CTone::Muted,
                switch: None,
                body: acts.reg(Act::Pick(i)),
                buttons: vec![("Test host".into(), acts.reg(Act::HostOf(i, HostAct::Test)), true)],
                menu: acts.reg(Act::Menu(i)),
                menu_items,
                menu_open: self.menu == Some(i),
                expanded: false,
                focused: i == self.sel,
                details: Vec::new(),
                progress: None,
            };
            y = cards::draw(ci, c, 0.0, y, w, &spec);
        }
        rows::draw(ci, c, 0.0, y, w, &Group::new("", vec![SRow::new("Open Models", "", Control::Chevron, acts.reg(Act::Back))]))
    }
}
