//! Settings -> Lemonade models as a `SettingsPanel` (deep link `tab:lemonade`): the models of an AMD Lemonade server by type (Chat, Vision, Embeddings,
//! Image, Speech-to-text, Text-to-speech) with their state (loaded, available, not downloaded) and the downloads in progress. The model list is a list in a
//! chooser (the SDK has no select widget) whose rows show a download's percent, read again on every beat from [`LemonadePort::pulls`]; choosing a model
//! offers what fits its type: use it as the chat model, for embeddings, as the TALES picture model, as the reading voice or for speech-to-text, and
//! Download or Load, which ask first on a card naming the model, its size and where the server runs. A server on another machine gets text or sound only
//! after a yes (once per server). Administrators change things; anyone reads. Keys: `m` models, `r` refresh, `g` GPU or CPU, `k` keep the model loaded,
//! `u` unload now, Up and Down choose a server. F-AI-23: the page says where each loaded model lives (on the GPU with the card, or in RAM).
//! An Omni collection (F-SDK-560) shows Use all parts, Install missing parts and Undo as its actions, each behind a question that names the parts and the place.

use iyakki_settings_panel::{Gate, Open};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::Canvas;

use crate::draw::{Ink, Tone};
use iyakki_settings_panel::cards::{self as cards, CardSpec, Ink as CInk, Tone as CTone};
use iyakki_settings_panel::rows::{self, Control, Group, Row as SRow};
use iyakki_ui_sdk::cards::Tone as BadgeTone;
use crate::page::{admin_only, working, Acts, Body, Meta, Modals, Pg, Status};
use crate::ports::{LemAction, LemModelRow, LemState, LemonadePort, MemAct, KEEP_LABELS};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "lemonade amd local models pull download load unload memory ram vram idle keep loaded gpu cpu chat vision embeddings image speech voice whisper kokoro omni";

/// F-AI-23: what the page says when the server holds no model.
const NOTHING_LOADED: &str = "No model is loaded: Lemonade uses no memory for models now.";

pub type LemonadePanel = Pg<Lemonade>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Pick(usize),
    Models,
    Refresh,
    Compute,
    /// F-AI-23: the next time of Keep the model loaded.
    Keep,
    /// F-AI-23: unload every model now.
    Unload,
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The list of the server's models.
    Models,
    /// What to do with the chosen model.
    Actions,
    /// Which voice reads aloud.
    Voice,
    Pull,
    Load,
    /// Yes to sending text to a server on another machine, then the voice is used.
    RemoteVoice,
    /// Yes to sending sound to a server on another machine, then speech-to-text is used.
    RemoteStt,
    /// F-SDK-560: yes to Use all parts of an Omni collection.
    UseAll,
    /// F-SDK-560: yes to downloading the missing parts of an Omni collection.
    InstallParts,
}

pub struct Lemonade {
    port: Box<dyn LemonadePort>,
    sel: usize,
    status: Status,
    open: Option<Open>,
    /// The model the actions chooser and the questions are about.
    model: String,
    voice: String,
    /// The models chooser is open (its rows follow the downloads).
    browsing: bool,
    /// The actions of the chosen model, by the number the chooser's rows carry.
    actions: Vec<LemAction>,
    /// F-AI-23: where the server runs, what it holds in memory and how long an unused model stays: read once per beat, never while drawing.
    st: LemState,
}

pub fn panel(port: Box<dyn LemonadePort>) -> LemonadePanel {
    let meta = Meta { id: "lemonade", aliases: &[], title: "Lemonade models", keywords: KEYWORDS, gate: Gate::EVERYONE, port: "LemonadePort", deep_links: &[], tools: tools };
    let st = port.state();
    Pg::new(meta, crate::AREA, crate::GROUP, Lemonade { port, sel: 0, status: None, open: None, model: String::new(), voice: String::new(), browsing: false, actions: vec![], st })
}

fn tools() -> Vec<ToolSpec> {
    let none = r#"{"type":"object","properties":{}}"#;
    vec![
        ToolSpec::new("lemonade_compute_status", "Say whether the Lemonade server runs its models on the GPU or the CPU. Changes nothing.", none, false),
        ToolSpec::new("lemonade_compute_set", "Move the Lemonade server's models to the GPU or the CPU. The person approves first.", r#"{"type":"object","properties":{"on":{"type":"string","enum":["gpu","cpu"]}},"required":["on"]}"#, true),
        ToolSpec::new("lemonade_memory_status", "Say which models the Lemonade server holds in memory, where each lives (on the GPU or in RAM) and after how long an unused model is unloaded. Changes nothing.", none, false),
        ToolSpec::new("lemonade_keep_loaded_set", "Choose how long the Lemonade server keeps an unused model in memory: 2, 5 or 15 minutes, or always. The person approves first.", r#"{"type":"object","properties":{"keep":{"type":"string","enum":["2","5","15","always"]}},"required":["keep"]}"#, true),
        ToolSpec::new("lemonade_unload_now", "Unload every model from the Lemonade server's memory now. The person approves first.", none, true),
    ]
}

fn detail_of(m: &LemModelRow, pulls: &[crate::ports::PullRow]) -> String {
    // a download's percent comes first: the detail column is narrow and cuts the end
    match pulls.iter().find(|p| p.model == m.id) {
        Some(p) => format!("downloading {} \u{b7} {}", p.percent.map_or(p.note.clone(), |n| format!("{n}%")), m.kind),
        None => format!("{} \u{b7} {} \u{b7} {}", m.kind, m.status, m.size),
    }
}

impl Lemonade {
    fn provider(&self) -> Option<String> {
        self.port.servers().into_iter().nth(self.sel)
    }

    fn rows(&self) -> Vec<(String, String, String)> {
        let Some(p) = self.provider() else { return vec![] };
        let pulls = self.port.pulls(&p);
        self.port.models(&p).iter().map(|m| (m.id.clone(), m.id.clone(), detail_of(m, &pulls))).collect()
    }

    fn row_of(&self, model: &str) -> Option<LemModelRow> {
        let p = self.provider()?;
        self.port.models(&p).into_iter().find(|m| m.id == model)
    }

    fn result(&mut self, r: Result<String, String>) {
        match r {
            Ok(m) => self.say(true, m),
            Err(e) => self.say(false, e),
        }
    }

    fn start(&mut self, r: Result<(), String>) {
        if let Err(e) = r {
            self.say(false, e);
        }
    }

    /// Use the model for one thing, writing the audit line of the old page.
    fn use_it(&mut self, what: LemAction, voice: Option<&str>) {
        let (Some(p), model) = (self.provider(), self.model.clone()) else { return };
        let r = self.port.use_model(&p, &model, what, voice);
        if r.is_ok() {
            match what {
                LemAction::UseChat => self.port.audit("settings.chat_model", &format!("{p}/{model}")),
                LemAction::UseEmbed => self.port.audit("settings.embedding_model", &format!("{p}/{model}")),
                LemAction::UsePictures => self.port.audit("story.picture_model", &format!("{p} {model}")),
                LemAction::UseStt => self.port.audit("settings.voice", &format!("stt lemonade {p}/{model}")),
                LemAction::UseVoice => self.port.audit("settings.voice", &format!("tts lemonade {p}/{model} {}", voice.unwrap_or(""))),
                _ => {}
            }
        }
        self.result(r);
    }
}

impl Body for Lemonade {
    type Act = Act;
    type Kind = Kind;

    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: where the Lemonade server runs its models. Moving them asks the person first, so the core's own tool of the same name does that.
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Option<Result<String, String>> {
        Some(match tool {
            "lemonade_compute_status" => Ok(format!("The Lemonade server runs its models on the {}.", self.st.compute)),
            "lemonade_compute_set" => Err("Moving the models asks the person first, so the core's own tool of the same name does it.".into()),
            "lemonade_memory_status" => {
                let said = if self.st.in_memory.is_empty() { NOTHING_LOADED.to_string() } else { self.st.in_memory.join("\n") };
                Ok(format!("{said}\nKeep the model loaded: {}.", self.st.keep))
            }
            "lemonade_keep_loaded_set" | "lemonade_unload_now" => Err("Changing what Lemonade holds in memory asks the person first, so the core's own tool of the same name does it.".into()),
            _ => return None,
        })
    }

    fn status_mut(&mut self) -> &mut Status {
        &mut self.status
    }

    fn tick(&mut self, m: &mut Modals<Kind>) {
        if let Some(r) = self.port.take_done() {
            self.result(r);
        }
        self.st = self.port.state();
        if self.browsing && m.is_pick() {
            m.refresh_pick(&self.rows());
        }
    }

    fn key(&mut self, c: char) -> Option<Act> {
        match c {
            'm' => Some(Act::Models),
            'r' => Some(Act::Refresh),
            'g' => Some(Act::Compute),
            'k' => Some(Act::Keep),
            'u' => Some(Act::Unload),
            _ => None,
        }
    }

    fn act(&mut self, a: Act, m: &mut Modals<Kind>) {
        match a {
            Act::Pick(i) => self.sel = i,
            Act::Back => self.open = Some(Open::Tab("models".into())),
            Act::Models => {
                let rows = self.rows();
                match self.provider() {
                    None => self.say(false, "There is no Lemonade provider yet: add one in Models (type Lemonade or Auto-detect)."),
                    Some(_) if rows.is_empty() => self.say(false, "The models are not read yet: choose Refresh."),
                    Some(p) => {
                        self.browsing = true;
                        m.pick(Kind::Models, &format!("Models on {p}"), &rows);
                    }
                }
            }
            Act::Refresh => match self.provider() {
                Some(p) => {
                    let r = self.port.start_refresh(&p);
                    self.start(r);
                }
                None => self.say(false, "There is no Lemonade provider yet."),
            },
            Act::Compute => {
                if !admin_only(&*self.port, &mut self.status, "Lemonade") {
                    return;
                }
                let next = if self.st.compute == "GPU" { "cpu" } else { "gpu" };
                self.port.audit("settings.lemonade.compute", next);
                let r = self.port.start_compute_toggle();
                self.start(r);
            }
            Act::Keep | Act::Unload => {
                if !admin_only(&*self.port, &mut self.status, "Lemonade") {
                    return;
                }
                let what = if a == Act::Unload {
                    if self.st.in_memory.is_empty() {
                        return self.say(true, NOTHING_LOADED);
                    }
                    MemAct::UnloadAll
                } else {
                    // the next of the four times, round
                    let at = KEEP_LABELS.iter().position(|l| *l == self.st.keep).unwrap_or(1);
                    MemAct::Keep(KEEP_LABELS[(at + 1) % KEEP_LABELS.len()].to_string())
                };
                // a job: the press never waits for the core; the port writes the audit line
                let r = self.port.start_memory(what);
                self.start(r);
            }
        }
    }

    fn no(&mut self, k: Kind, _m: &mut Modals<Kind>) {
        if k == Kind::Models {
            self.browsing = false;
        }
    }

    fn picked(&mut self, k: Kind, id: &str, m: &mut Modals<Kind>) {
        match k {
            Kind::Models => {
                self.browsing = false;
                let Some(row) = self.row_of(id) else { return self.say(false, format!("{id} is no longer listed.")) };
                let Some(p) = self.provider() else { return };
                if !self.port.is_admin() {
                    return self.say(false, format!("{id} is {} on {p}. Only an administrator can change what it is used for.", row.status));
                }
                self.model = id.to_string();
                self.actions = row.actions.clone();
                if self.actions.is_empty() {
                    return self.say(true, format!("{id} ({}, {}): nothing to choose for this type.", row.kind, row.status));
                }
                let rows: Vec<(String, String, String)> = self.actions.iter().enumerate().map(|(i, a)| (i.to_string(), a.label().to_string(), String::new())).collect();
                m.pick(Kind::Actions, &format!("{id} ({}, {})", row.kind, row.status), &rows);
            }
            Kind::Actions => {
                let Some(what) = id.parse::<usize>().ok().and_then(|i| self.actions.get(i).copied()) else { return };
                if !admin_only(&*self.port, &mut self.status, "Lemonade") {
                    return;
                }
                let (Some(p), model) = (self.provider(), self.model.clone()) else { return };
                let size = self.row_of(&model).map(|r| r.size).unwrap_or_default();
                let place = self.port.place(&p);
                match what {
                    LemAction::UseChat | LemAction::UseEmbed | LemAction::UsePictures => self.use_it(what, None),
                    LemAction::UseStt => match self.port.needs_remote_yes(&p) {
                        Some(host) => m.ask(Kind::RemoteStt, "Send sound to another machine?", &format!("{p} ({host}) runs on another machine. Speech-to-text with it sends what the microphone hears, and speech made for reading aloud, to that machine. Send sound to {host} from now on?"), "Yes, send", true),
                        None => self.use_it(what, None),
                    },
                    LemAction::UseVoice => {
                        let voices = self.port.voices(&model);
                        if voices.is_empty() {
                            return self.say(false, format!("{model} lists no voices."));
                        }
                        let rows: Vec<(String, String, String)> = voices.into_iter().map(|v| (v.clone(), v, String::new())).collect();
                        m.pick(Kind::Voice, &format!("Voice of {model}"), &rows);
                    }
                    LemAction::UseAllParts => {
                        let parts = self.port.parts(&p, &model).join("; ");
                        m.ask(Kind::UseAll, "Use all parts", &format!("Use all parts of {model} (Omni collection) on {place}: {parts}. Chat, pictures, what the microphone hears and what is read aloud then go to {place}. Everything is set together or nothing is, and Undo puts the old choices back. Use it?"), "Use all parts", false)
                    }
                    LemAction::InstallParts => {
                        let parts = self.port.parts(&p, &model).join("; ");
                        m.ask(Kind::InstallParts, "Install missing parts", &format!("Download the missing parts of {model} ({size}) into the Lemonade server {place}? Parts: {parts}. Lemonade fetches them from its model source and keeps them on that machine. Progress shows on this page. Nothing is changed until every part is installed and you choose Use all parts."), "Download parts", false)
                    }
                    LemAction::UndoParts => {
                        self.port.audit("settings.lemonade.use_all_parts_undo", &format!("{p}/{model}"));
                        let r = self.port.undo_all_parts();
                        self.result(r);
                    }
                    LemAction::Pull => m.ask(Kind::Pull, "Download a model", &format!("Download {model} ({size}) into the Lemonade server {place}? Lemonade fetches it from its model source and keeps it on that machine. Progress shows on this page."), "Download", false),
                    LemAction::Load => m.ask(Kind::Load, "Load a model", &format!("Load {model} ({size}) into memory on the Lemonade server {place}? It uses that machine's memory until it is unloaded. Lemonade also loads a model by itself on its first use."), "Load", false),
                    LemAction::Unload => {
                        self.port.audit("settings.lemonade.unload", &format!("{p}/{model}"));
                        let r = self.port.start_load(&p, &model, false);
                        self.start(r);
                    }
                }
            }
            Kind::Voice => {
                self.voice = id.to_string();
                let Some(p) = self.provider() else { return };
                match self.port.needs_remote_yes(&p) {
                    Some(host) => m.ask(Kind::RemoteVoice, "Send text to another machine?", &format!("{p} ({host}) runs on another machine. Reading aloud with it sends the text being read (stories, chat replies) to that machine, and its sound comes back from there. Send text to {host} from now on?"), "Yes, send", true),
                    None => {
                        let v = self.voice.clone();
                        self.use_it(LemAction::UseVoice, Some(&v));
                    }
                }
            }
            _ => {}
        }
    }

    fn yes(&mut self, k: Kind, _m: &mut Modals<Kind>) {
        if !admin_only(&*self.port, &mut self.status, "Lemonade") {
            return;
        }
        let (Some(p), model) = (self.provider(), self.model.clone()) else { return };
        match k {
            Kind::Pull => {
                self.port.audit("settings.lemonade.pull", &format!("{p}/{model}"));
                let r = self.port.start_pull(&p, &model);
                self.result(r);
            }
            Kind::UseAll => {
                let r = self.port.use_all_parts(&p, &model);
                if r.is_ok() {
                    self.port.audit("settings.lemonade.use_all_parts", &format!("{p}/{model}"));
                }
                self.result(r);
            }
            Kind::InstallParts => {
                self.port.audit("settings.lemonade.pull", &format!("{p}/{model}"));
                let r = self.port.install_missing_parts(&p, &model);
                self.result(r);
            }
            Kind::Load => {
                self.port.audit("settings.lemonade.load", &format!("{p}/{model}"));
                let r = self.port.start_load(&p, &model, true);
                self.start(r);
            }
            Kind::RemoteVoice | Kind::RemoteStt => {
                self.port.audit("settings.voice.remote_ok", &p);
                if let Err(e) = self.port.allow_remote(&p) {
                    return self.say(false, e);
                }
                if k == Kind::RemoteVoice {
                    let v = self.voice.clone();
                    self.use_it(LemAction::UseVoice, Some(&v));
                } else {
                    self.use_it(LemAction::UseStt, None);
                }
            }
            _ => {}
        }
    }

    fn summary(&self) -> Option<String> {
        let p = self.provider()?;
        let ms = self.port.models(&p);
        let have = ms.iter().filter(|m| m.downloaded || m.loaded).count();
        Some(format!("{have} installed \u{b7} {} available on {p}", ms.len() - have))
    }

    fn take_open(&mut self) -> Option<Open> {
        self.open.take()
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let servers = self.port.servers();
        self.sel = self.sel.min(servers.len().saturating_sub(1));
        let st = self.status.clone();
        let ci = CInk { th: ink.th, m: ink.m };
        let mut y = ink.status(c, 0.0, 0.0, w, &st);
        y = working(c, ink, y, w, self.port.busy());
        if servers.is_empty() {
            let id = acts.reg(Act::Back);
            y = ink.para(c, 0.0, y, w, "There is no Lemonade provider yet. Add one in Models: type Lemonade, or Auto-detect with the server's address.", iyakki_ui_sdk::size::TypeRole::Body, Tone::Muted, iyakki_ui_sdk::canvas::TextStyle::Regular);
            return rows::draw(ci, c, 0.0, y, w, &Group::new("", vec![SRow::new("Open Models", "", Control::Chevron, id)]));
        }
        for (i, s) in servers.iter().enumerate() {
            let spec = CardSpec {
                name: s.clone(),
                badges: vec![("Lemonade".into(), BadgeTone::Neutral)],
                state: self.port.place(s),
                tone: CTone::Muted,
                switch: None,
                body: acts.reg(Act::Pick(i)),
                buttons: Vec::new(),
                menu: 0,
                menu_items: Vec::new(),
                menu_open: false,
                expanded: false,
                focused: i == self.sel,
                details: Vec::new(),
                progress: None,
            };
            y = cards::draw(ci, c, 0.0, y, w, &spec);
        }
        let p = servers[self.sel].clone();
        let models = self.port.models(&p);
        let compute = self.st.compute.clone();
        let admin = self.port.is_admin();
        let mut rs: Vec<SRow> = Vec::new();
        if admin {
            rs.push(SRow::new("Runs on", &format!("Move to the {}.", if compute == "GPU" { "CPU" } else { "GPU" }), Control::Choice(compute.clone()), acts.reg(Act::Compute)));
        } else {
            rs.push(SRow::new("Runs on", "", Control::Value(compute.clone()), 0));
        }
        // F-AI-23: where each loaded model lives, how long an unused one stays, and the way to free the memory at once
        let held = self.st.in_memory.clone();
        if held.is_empty() {
            rs.push(SRow::new("In memory", NOTHING_LOADED, Control::Value(String::new()), 0));
        }
        for line in &held {
            rs.push(SRow::new("In memory", line, Control::Value(String::new()), 0));
        }
        let keep = self.st.keep.clone();
        if admin {
            rs.push(SRow::new("Keep the model loaded", "How long a model stays in memory without use; it loads again by itself.", Control::Choice(keep), acts.reg(Act::Keep)));
            if !held.is_empty() {
                rs.push(SRow::new("Unload now", "Free the memory of every loaded model.", Control::Chevron, acts.reg(Act::Unload)));
            }
        } else {
            rs.push(SRow::new("Keep the model loaded", "", Control::Value(keep), 0));
        }
        if models.is_empty() {
            rs.push(SRow::new("Models", "The models are not read yet: choose Refresh.", Control::Value(String::new()), 0));
        } else {
            let have = models.iter().filter(|m| m.downloaded || m.loaded).count();
            rs.push(SRow::new("Models", &format!("{have} installed \u{b7} {} available", models.len() - have), Control::Chevron, acts.reg(Act::Models)));
        }
        rs.push(SRow::new("Refresh", "Read the models again.", Control::Chevron, acts.reg(Act::Refresh)));
        let pulls = self.port.pulls(&p);
        if pulls.is_empty() {
            rs.push(SRow::new("Downloads", "No download is going on.", Control::Value(String::new()), 0));
        }
        for pr in &pulls {
            let said = match pr.percent {
                Some(n) => format!("{n}%"),
                None => pr.note.clone(),
            };
            rs.push(SRow::new(&format!("Downloading {}", pr.model), "", Control::Value(said), 0).tone(CTone::Warn));
        }
        rs.push(SRow::new("Open Models", "", Control::Chevron, acts.reg(Act::Back)));
        rows::draw(ci, c, 0.0, y, w, &Group::new("Lemonade models", rs))
    }
}
