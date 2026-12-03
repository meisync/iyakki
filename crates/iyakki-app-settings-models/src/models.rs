//! Settings -> Models as a `SettingsPanel` (deep link `tab:models`): the providers (Ollama, OpenAI, Claude, Gemini, NVIDIA NIM, Lemonade, ...), the chat,
//! embedding, vision and tidy models, the token price and tool routing. An administrator adds, edits, removes, switches and tests providers and chooses
//! the models; anyone tests a provider and switches tool routing for themselves. An API key is typed in a masked field and goes to the port once as a
//! [`Secret`]; the audit lines name the provider, never a key. A choice among models is a list in a chooser (the SDK has no select widget).
//! Keys: `a` add, `N` NVIDIA NIM, `f` detect, `e` edit, `d` delete, `k` key, `x` on/off, `t` test, `c` test chat, `m` chat model, `b` embeddings, `v` vision,
//! `y` tidy, `p` price, `T` and `r` tool routing, `P` writes PDFs, Up and Down choose a provider.

use iyakki_settings_panel::{Gate, Open};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::modalform::ModalForm;

use crate::draw::{Ink, Tone};
use crate::page::{admin_only, line, note, working, Acts, Body, Meta, Modals, Pg, Status, A_MODAL};
use crate::ports::{KeyState, ModelRole, ModelsPort, ProviderDraft, Secret, AUTO};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "ai chat llm model provider openai claude anthropic gemini ollama openrouter api key endpoint embedding vision tidy token price tool routing nvidia lemonade";

pub type ModelsPanel = Pg<Models>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Pick(usize),
    Add,
    Nvidia,
    Detect,
    Edit,
    Delete,
    Test,
    TestChat,
    Key,
    Toggle,
    Pdf,
    Choose(ModelRole),
    Price,
    RouteMachine,
    RouteMine,
    /// F-SDK-560: Check my models (NVIDIA NIM).
    Check,
    Open(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Provider,
    Nvidia,
    Key,
    Price,
    Remove,
    /// F-SDK-560: the question before Check my models.
    Check,
    Role(ModelRole),
}

pub struct Models {
    port: Box<dyn ModelsPort>,
    sel: usize,
    status: Status,
    open: Option<Open>,
    /// The provider a form or question is about.
    target: String,
    /// The provider the open form edits (None: a new one).
    editing: Option<String>,
}

pub fn panel(port: Box<dyn ModelsPort>) -> ModelsPanel {
    let meta = Meta { id: "models", aliases: &[], title: "Models", keywords: KEYWORDS, gate: Gate::EVERYONE, port: "ModelsPort", deep_links: &[], tools: tools };
    Pg::new(meta, crate::AREA, crate::GROUP, Models { port, sel: 0, status: None, open: None, target: String::new(), editing: None })
}

fn tools() -> Vec<ToolSpec> {
    let none = r#"{"type":"object","properties":{}}"#;
    vec![
        ToolSpec::new("models_list", "List the model providers, the chat, embedding, vision and tidy models and the token price. Never shows a key. Changes nothing.", none, false),
        ToolSpec::new("provider_models_fetch", "Ask a provider for the models it offers (a request to the provider). Changes nothing.", r#"{"type":"object","properties":{"provider":{"type":"string"}},"required":["provider"]}"#, false),
        ToolSpec::new("pdf_output_set", "Mark a provider's models as writing PDF files themselves, or not. The person approves first.", r#"{"type":"object","properties":{"provider":{"type":"string"},"on":{"type":"boolean"}},"required":["provider","on"]}"#, true),
    ]
}

impl Models {
    fn admin(&mut self) -> bool {
        admin_only(&*self.port, &mut self.status, "Models")
    }

    fn current(&self) -> Option<crate::ports::ProviderRow> {
        self.port.providers().into_iter().nth(self.sel)
    }

    fn result(&mut self, r: Result<String, String>) {
        match r {
            Ok(m) => self.say(true, m),
            Err(e) => self.say(false, e),
        }
    }

    fn provider_form(&self, editing: Option<&crate::ports::ProviderRow>) -> ModalForm {
        let kinds = self.port.kinds();
        let labels: Vec<&str> = kinds.iter().map(String::as_str).collect();
        let kind = editing.and_then(|p| kinds.iter().position(|k| *k == p.kind)).unwrap_or(0);
        let url = editing.map(|p| p.url.clone()).filter(|u| !u.is_empty()).unwrap_or_else(|| self.port.default_url(kind));
        ModalForm::new(A_MODAL, if editing.is_some() { "Edit model provider" } else { "Add model provider" })
            .with_note("Keys are stored in the system vault. For NVIDIA NIM (free) use Add NVIDIA NIM: it shows how to get the key.")
            .text("Name (lowercase id)", editing.map_or("", |p| p.id.as_str()), "e.g. local-ollama, openai, claude")
            .choice("Type", &labels, kind, "")
            .text("Base URL", &url, "http://localhost:11434")
            .secret("API key", if editing.is_some() { "leave empty to keep the current key" } else { "stored in the system vault, never in settings" })
            .text("Default model (optional)", "", "pick one later with Chat model")
    }

    fn choose_role(&mut self, role: ModelRole, m: &mut Modals<Kind>) {
        let provider = match role {
            ModelRole::Chat | ModelRole::Embedding => self.current().map(|p| p.id).unwrap_or_default(),
            _ => String::new(),
        };
        if provider.is_empty() && matches!(role, ModelRole::Chat | ModelRole::Embedding) {
            return self.say(false, "Choose a provider first.");
        }
        let c = self.port.candidates(role, &provider);
        if c.iter().all(|c| c.id == AUTO) {
            return self.say(false, "No model list yet: Test the provider to fetch it.");
        }
        self.target = provider.clone();
        let rows: Vec<(String, String, String)> = c.into_iter().map(|c| (c.id, c.label, String::new())).collect();
        m.pick(Kind::Role(role), &format!("{}{}", role.word(), if provider.is_empty() { String::new() } else { format!(" on {provider}") }), &rows);
    }
}

impl Body for Models {
    type Act = Act;
    type Kind = Kind;

    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the list as the page shows it (the providers with their kind and state, never a key; the chosen models and the token price). Asking a provider
    /// for its models is a request to it, and the PDF switch asks the person first, so the core's own tools of the same names do those, said in words.
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Option<Result<String, String>> {
        Some(match tool {
            "models_list" => {
                let o = self.port.overview();
                let mut out: Vec<String> = self
                    .port
                    .providers()
                    .iter()
                    .map(|p| {
                        let key = match p.key {
                            KeyState::None => "no key needed",
                            KeyState::Stored => "key stored",
                            KeyState::Missing => "key missing or locked",
                            KeyState::Provider => "key in an external vault",
                        };
                        format!("{} ({}{}): {}, {key}{}{}", p.id, p.kind, if p.url.is_empty() { String::new() } else { format!(", {}", p.url) }, if p.enabled { "on" } else { "off" }, if p.chat_active { ", the chat provider" } else { "" }, if p.summary.is_empty() { String::new() } else { format!(". {}", p.summary) })
                    })
                    .collect();
                out.push(format!(
                    "Chat model: {}. Embedding model: {}. Tidy model: {}. Vision model: {}. Token price: {} cents. Tool routing: {}. {}",
                    o.chat.as_deref().unwrap_or("automatic"),
                    o.embedding.as_deref().unwrap_or("built-in"),
                    o.tidy.as_deref().unwrap_or("none"),
                    o.vision,
                    o.price_cents,
                    o.routing,
                    o.this_machine
                ));
                Ok(out.join("\n"))
            }
            "pdf_output_set" | "provider_models_fetch" => Err("The PDF switch asks the person first and a fetch is a request to the provider, so the core's own tool of the same name does it.".into()),
            _ => return None,
        })
    }

    fn status_mut(&mut self) -> &mut Status {
        &mut self.status
    }

    fn tick(&mut self, _m: &mut Modals<Kind>) {
        if let Some(r) = self.port.take_done() {
            self.result(r);
        }
    }

    fn key(&mut self, c: char) -> Option<Act> {
        Some(match c {
            'a' => Act::Add,
            'N' => Act::Nvidia,
            'K' => Act::Check,
            'f' => Act::Detect,
            'e' => Act::Edit,
            'd' => Act::Delete,
            'k' => Act::Key,
            'x' => Act::Toggle,
            't' => Act::Test,
            'c' => Act::TestChat,
            'm' => Act::Choose(ModelRole::Chat),
            'b' => Act::Choose(ModelRole::Embedding),
            'v' => Act::Choose(ModelRole::Vision),
            'y' => Act::Choose(ModelRole::Tidy),
            'z' => Act::Choose(ModelRole::Shorten),
            'p' => Act::Price,
            'T' => Act::RouteMachine,
            'r' => Act::RouteMine,
            'P' => Act::Pdf,
            'l' => Act::Open("lemonade"),
            'g' => Act::Open("gemini"),
            'H' => Act::Open("modelhost"),
            'o' => Act::Open("modelopts"),
            _ => return None,
        })
    }

    fn act(&mut self, a: Act, m: &mut Modals<Kind>) {
        let cur = self.current();
        match a {
            Act::Pick(i) => self.sel = i,
            Act::Open(page) => self.open = Some(Open::Tab(page.into())),
            Act::Add if self.admin() => {
                self.editing = None;
                m.open_form(Kind::Provider, self.provider_form(None));
            }
            Act::Nvidia if self.admin() => m.open_form(Kind::Nvidia, ModalForm::new(A_MODAL, "Add NVIDIA NIM (free)").with_note("Steps: build.nvidia.com, sign in, open a model, Get API Key.").secret("NVIDIA API key", "paste the key that starts with nvapi-")),
            // F-SDK-560: only an NVIDIA NIM provider is checked (the others answer for every model they list); the question says what it costs
            Act::Check if self.admin() => match cur.filter(|p| p.nvidia) {
                Some(p) => {
                    self.target = p.id.clone();
                    m.ask(Kind::Check, "Check my models", &format!("Check my models on {}? NVIDIA lists models your key cannot use. This sends one tiny request to each chat model, one after the other, which uses part of your rate limit, and stops if NVIDIA says you are sending too many. Models your key cannot use are then hidden from the model list for 24 hours.", p.id), "Check", false);
                }
                None => self.say(false, "Choose an NVIDIA NIM provider first."),
            },
            Act::Detect if self.admin() => {
                self.port.audit("settings.provider.detect", "this machine");
                let r = self.port.start_detect();
                if let Err(e) = r {
                    self.say(false, e);
                }
            }
            // F-SDK-8901: the shortening model is the person's own setting, so it is not an administrator's page
            Act::Choose(ModelRole::Shorten) => self.choose_role(ModelRole::Shorten, m),
            Act::Choose(role) if self.admin() => self.choose_role(role, m),
            Act::Price if self.admin() => {
                let p = self.port.overview().price_cents;
                m.open_form(Kind::Price, ModalForm::new(A_MODAL, "Agent token price").number("US cents per million tokens", &p.to_string(), Some(0.0), None, "0 = free or untracked; used for agent cost budgets"));
            }
            Act::RouteMachine if self.admin() => {
                let r = self.port.toggle_routing_machine();
                if r.is_ok() {
                    self.port.audit("settings.tool_routing", "machine");
                }
                self.result(r);
            }
            Act::RouteMine => {
                let r = self.port.toggle_routing_mine();
                if r.is_ok() {
                    self.port.audit("settings.tool_routing_own", "toggled");
                }
                self.result(r);
            }
            Act::TestChat => {
                if let Err(e) = self.port.start_chat_test() {
                    self.say(false, e);
                }
            }
            Act::Test => match cur {
                Some(p) => {
                    if let Err(e) = self.port.start_test(&p.id) {
                        self.say(false, e);
                    }
                }
                None => self.say(false, "Choose a provider first."),
            },
            Act::Edit | Act::Delete | Act::Key | Act::Toggle | Act::Pdf => {
                let Some(p) = cur else { return self.say(false, "Choose a provider first.") };
                if !self.admin() {
                    return;
                }
                self.target = p.id.clone();
                match a {
                    Act::Edit => {
                        self.editing = Some(p.id.clone());
                        m.open_form(Kind::Provider, self.provider_form(Some(&p)));
                    }
                    Act::Delete => m.ask(Kind::Remove, "Remove provider", &format!("Remove provider \u{201C}{}\u{201D}?", p.id), "Remove", true),
                    Act::Key => m.open_form(Kind::Key, ModalForm::new(A_MODAL, &format!("API key for {}", p.id)).secret("API key", "stored in the system vault").required()),
                    Act::Toggle => {
                        let r = self.port.toggle_enabled(&p.id);
                        self.result(r);
                    }
                    _ => {
                        let r = self.port.toggle_pdf_output(&p.id);
                        if r.is_ok() {
                            self.port.audit("settings.native_pdf_output", &p.id);
                        }
                        self.result(r);
                    }
                }
            }
            _ => {}
        }
    }

    fn submit(&mut self, k: Kind, f: &ModalForm, _m: &mut Modals<Kind>) -> Result<String, String> {
        if !self.port.is_admin() {
            return Err("Only an administrator changes this.".into());
        }
        match k {
            Kind::Provider => {
                let editing = self.editing.clone();
                let d = ProviderDraft { id: editing.clone().unwrap_or_else(|| f.value(0)), editing, kind: f.choice_of(1), base_url: f.value(2), key: Secret::new(&f.raw(3)), model: f.value(4) };
                if d.id.trim().is_empty() {
                    return Err("Give the provider a name.".into());
                }
                let said = self.port.save_provider(&d)?;
                let kinds = self.port.kinds();
                self.port.audit("settings.provider.save", &format!("{} ({})", d.id, kinds.get(d.kind).cloned().unwrap_or_default()));
                self.editing = None;
                Ok(said)
            }
            Kind::Nvidia => {
                let key = Secret::new(&f.raw(0));
                if key.is_empty() {
                    return Err("Paste the key first. Steps: build.nvidia.com, sign in, open a model, Get API Key.".into());
                }
                let said = self.port.add_nvidia(&key)?;
                self.port.audit("settings.provider.save", "nvidia (NVIDIA NIM)");
                Ok(said)
            }
            Kind::Key => {
                let key = Secret::new(&f.raw(0));
                if key.is_empty() {
                    return Err("Type the key first.".into());
                }
                let said = self.port.set_key(&self.target.clone(), &key)?;
                self.port.audit("settings.provider.key", &self.target.clone());
                Ok(said)
            }
            Kind::Price => {
                let cents = f.number_of(0).filter(|n| *n >= 0.0 && n.fract() == 0.0).ok_or("enter a whole number of cents (0 or more)")? as u64;
                let said = self.port.set_price(cents)?;
                self.port.audit("settings.token_price", &cents.to_string());
                Ok(said)
            }
            _ => Ok(String::new()),
        }
    }

    fn yes(&mut self, k: Kind, _m: &mut Modals<Kind>) {
        if k == Kind::Check && self.admin() {
            let id = self.target.clone();
            self.port.audit("settings.models.check", &id);
            if let Err(e) = self.port.start_check_models(&id) {
                self.say(false, e);
            }
            return;
        }
        if k == Kind::Remove && self.admin() {
            let id = self.target.clone();
            let r = self.port.remove_provider(&id);
            if r.is_ok() {
                self.port.audit("settings.provider.remove", &id);
                self.sel = 0;
            }
            self.result(r);
        }
    }

    fn picked(&mut self, k: Kind, id: &str, _m: &mut Modals<Kind>) {
        let Kind::Role(role) = k else { return };
        if role != ModelRole::Shorten && !self.admin() {
            return;
        }
        let want = if id == AUTO { "" } else { id };
        let r = self.port.choose(role, &self.target.clone(), want);
        if r.is_ok() {
            let (action, detail) = match role {
                ModelRole::Chat => ("settings.chat_model", want.to_string()),
                ModelRole::Embedding => ("settings.embedding_model", want.to_string()),
                ModelRole::Vision => ("settings.vision_model", if want.is_empty() { "automatic".into() } else { want.to_string() }),
                ModelRole::Tidy => ("settings.tidy_model", if want.is_empty() { "chat model".into() } else { want.to_string() }),
                ModelRole::Shorten => ("settings.shorten_model", if want.is_empty() { "automatic".into() } else { want.to_string() }),
            };
            self.port.audit(action, &detail);
        }
        self.result(r);
    }

    fn summary(&self) -> Option<String> {
        let o = self.port.overview();
        Some(match o.chat {
            Some(c) => format!("Chat model: {c}"),
            None => "No AI model chosen yet".to_string(),
        })
    }

    fn take_open(&mut self) -> Option<Open> {
        self.open.take()
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let admin = self.port.is_admin();
        let o = self.port.overview();
        let list = self.port.providers();
        self.sel = self.sel.min(list.len().saturating_sub(1));
        let st = self.status.clone();
        let mut y = ink.status(c, 0.0, 0.0, w, &st);
        y = working(c, ink, y, w, self.port.busy());
        let none = |t: &str| t.to_string();
        y = line(c, ink, y, w, "Chat model", &o.chat.clone().unwrap_or_else(|| none("none selected")), if o.chat.is_some() { Tone::Good } else { Tone::Bad });
        y = line(c, ink, y, w, "Embeddings", &o.embedding.clone().unwrap_or_else(|| none("built-in (hashing, no model needed)")), Tone::Text);
        y = line(c, ink, y, w, "Tidy model", &o.tidy.clone().unwrap_or_else(|| none("the chat model")), Tone::Text);
        y = line(c, ink, y, w, "Vision model", &o.vision, Tone::Text);
        y = line(c, ink, y, w, "Shortening model", &self.port.shorten_model().unwrap_or_else(|| none("automatic (a small local model, else the model picked in the chat)")), Tone::Text);
        y = line(c, ink, y, w, "Agent price", &if o.price_cents == 0 { "not set (cost budgets are not enforced)".to_string() } else { format!("{} cents per million tokens", o.price_cents) }, Tone::Text);
        y = line(c, ink, y, w, "Tool routing", &o.routing, Tone::Text);
        y = line(c, ink, y, w, "This machine", &o.this_machine, Tone::Text);
        let mut b: Vec<(String, u32, bool)> = Vec::new();
        if admin {
            b.push(("Add provider".into(), acts.reg(Act::Add), true));
            b.push(("Add NVIDIA NIM".into(), acts.reg(Act::Nvidia), false));
            b.push(("Detect servers".into(), acts.reg(Act::Detect), false));
            b.push(("Vision model".into(), acts.reg(Act::Choose(ModelRole::Vision)), false));
            b.push(("Tidy model".into(), acts.reg(Act::Choose(ModelRole::Tidy)), false));
            b.push(("Token price".into(), acts.reg(Act::Price), false));
            b.push(("Tool routing: everyone".into(), acts.reg(Act::RouteMachine), false));
        }
        b.push(("Shortening model".into(), acts.reg(Act::Choose(ModelRole::Shorten)), false));
        b.push(("Tool routing: me".into(), acts.reg(Act::RouteMine), false));
        b.push(("Test chat".into(), acts.reg(Act::TestChat), false));
        y = ink.buttons(c, 0.0, y, w, &b);
        if list.is_empty() {
            let t = if admin { "No model providers yet. Choose Add provider for Ollama, OpenAI, Claude, Gemini, OpenRouter or any OpenAI-compatible server, or Add NVIDIA NIM for a free key." } else { "No model providers configured. Ask an administrator." };
            return ink.para(c, 0.0, y, w, t, iyakki_ui_sdk::size::TypeRole::Body, Tone::Muted, iyakki_ui_sdk::canvas::TextStyle::Regular);
        }
        for (i, p) in list.iter().enumerate() {
            let key = match p.key {
                KeyState::None => "no key",
                KeyState::Stored => "key stored",
                KeyState::Missing => "key locked or missing",
                KeyState::Provider => "key: provider",
            };
            let mut chips = vec![p.kind.clone(), key.to_string()];
            if p.chat_active {
                chips.push("chat".into());
            }
            if !p.enabled {
                chips.push("off".into());
            }
            if p.writes_pdf {
                chips.push("writes PDFs".into());
            }
            if p.gemini {
                chips.push("experimental".into());
            }
            let url = if p.url.is_empty() { String::new() } else { format!("  {}", p.url) };
            let text = format!("{}  [{}]{}  {}", p.id, chips.join(", "), url, p.summary);
            let id = acts.reg(Act::Pick(i));
            y = ink.tap(c, 0.0, y, w, &text, if p.key == KeyState::Missing { Tone::Bad } else { Tone::Text }, id, Some(i == self.sel));
        }
        if let Some(p) = list.get(self.sel) {
            let mut b: Vec<(String, u32, bool)> = Vec::new();
            b.push(("Test".into(), acts.reg(Act::Test), true));
            if admin {
                b.push(("Chat model".into(), acts.reg(Act::Choose(ModelRole::Chat)), false));
                b.push(("Embedding model".into(), acts.reg(Act::Choose(ModelRole::Embedding)), false));
                b.push(("Edit".into(), acts.reg(Act::Edit), false));
                b.push(("API key".into(), acts.reg(Act::Key), false));
                b.push((if p.enabled { "Turn off".into() } else { "Turn on".into() }, acts.reg(Act::Toggle), false));
                b.push((if p.writes_pdf { "Offer pdf_create again".into() } else { "Writes PDFs itself".into() }, acts.reg(Act::Pdf), false));
                b.push(("Delete".into(), acts.reg(Act::Delete), false));
            }
            if admin && p.nvidia {
                b.push(("Check my models".into(), acts.reg(Act::Check), false));
            }
            if p.lemonade {
                b.push(("Lemonade models".into(), acts.reg(Act::Open("lemonade")), false));
            }
            if p.gemini {
                b.push(("Gemini setup".into(), acts.reg(Act::Open("gemini")), false));
            }
            b.push(("Request options".into(), acts.reg(Act::Open("modelopts")), false));
            if admin {
                b.push(("Model host".into(), acts.reg(Act::Open("modelhost")), false));
            }
            y = ink.buttons(c, 0.0, y, w, &b);
        }
        note(c, ink, y, w, "A model host, the request options of a model and the Lemonade and Gemini pages open from the buttons above.")
    }
}
