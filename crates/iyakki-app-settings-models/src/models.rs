//! Settings -> Models as a `SettingsPanel` (deep link `tab:models`): the providers (Ollama, OpenAI, Claude, Gemini, NVIDIA NIM, Lemonade, ...), the chat,
//! embedding, vision and tidy models, the token price and tool routing. An administrator adds, edits, removes, switches and tests providers and chooses
//! the models; anyone tests a provider and switches tool routing for themselves. An API key is typed in a masked field and goes to the port once as a
//! [`Secret`]; the audit lines name the provider, never a key. A choice among models is a list in a chooser (the SDK has no select widget).
//! Keys: `a` add, `N` NVIDIA NIM, `f` detect, `e` edit, `d` delete, `k` key, `x` on/off, `t` test, `c` test chat, `m` chat model, `b` embeddings, `v` vision,
//! `y` tidy, `p` price, `T` and `r` tool routing, `P` writes PDFs, Up and Down choose a provider.

use iyakki_settings_panel::{Gate, Open};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::event::UiKey;
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_settings_panel::cards::{self as cards, CardSpec, Ink as CInk, Tone as CTone};
use iyakki_settings_panel::rows::{self, Control, Group, Row};
use iyakki_ui_sdk::cards::Tone as BadgeTone;

use crate::draw::{Ink, Tone};
use crate::page::{admin_only, working, Acts, Body, Meta, Modals, Pg, Status, A_MODAL};
use crate::ports::{KeyState, ModelRole, ModelsPort, ProviderDraft, Secret, AUTO};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "ai chat llm model provider openai claude anthropic gemini grok xai ollama openrouter api key endpoint embedding vision tidy token price tool routing nvidia lemonade";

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
    /// Pictures in LEARN lessons (the picture model is asked only when this is on).
    LessonPics,
    /// F-SDK-560: Check my models (NVIDIA NIM).
    Check,
    Open(&'static str),
    /// A control of the card of provider `i`: the card is chosen first, then the old action runs.
    On(usize, Verb),
    /// The "More" menu of card `i`.
    Menu(usize),
    /// The details of card `i` (providers first, then the keyless ones).
    Expand(usize),
}

/// What a button of a provider's card does (each is the old action of the same name).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verb {
    Test,
    Edit,
    Remove,
    Key,
    Toggle,
    Pdf,
    Check,
    Choose(ModelRole),
    Open(&'static str),
}

impl Verb {
    fn act(self) -> Act {
        match self {
            Verb::Test => Act::Test,
            Verb::Edit => Act::Edit,
            Verb::Remove => Act::Delete,
            Verb::Key => Act::Key,
            Verb::Toggle => Act::Toggle,
            Verb::Pdf => Act::Pdf,
            Verb::Check => Act::Check,
            Verb::Choose(r) => Act::Choose(r),
            Verb::Open(p) => Act::Open(p),
        }
    }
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
    /// D-SECR-6 addendum: the consent card before a key travels over plain http on the home network.
    PlainHttp,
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
    /// The card whose "More" menu is open, and the cards whose details are open.
    menu: Option<usize>,
    expanded: Vec<usize>,
    /// The provider form waiting for Allow or Cancel on the plain-http consent card (with the audit detail the card carries).
    pending_http: Option<(ProviderDraft, String)>,
}

pub fn panel(port: Box<dyn ModelsPort>) -> ModelsPanel {
    let meta = Meta { id: "models", aliases: &[], title: "Models", keywords: KEYWORDS, gate: Gate::EVERYONE, port: "ModelsPort", deep_links: &[], tools: tools };
    Pg::new(meta, crate::AREA, crate::GROUP, Models { port, sel: 0, status: None, open: None, target: String::new(), editing: None, menu: None, expanded: Vec::new(), pending_http: None })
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
            .dropdown("Type", &labels, kind, "Type to search the list, or use Up and Down")
            .text("Base URL", &url, "http://localhost:11434")
            .secret("API key", if editing.is_some() { "leave empty to keep the current key" } else { "stored in the system vault, never in settings" })
            .text("Default model (optional)", "", "pick one later with Chat model")
    }

    fn choose_role(&mut self, role: ModelRole, m: &mut Modals<Kind>) {
        let provider = match role {
            ModelRole::Chat | ModelRole::Embedding => self.current().map(|p| p.id).unwrap_or_default(),
            _ => String::new(),
        };
        // 2026-12-16: the agents the person has (the rows the chat chip lists) are models of the role too, offered the same way in every chooser
        let agents = self.port.agent_candidates(role);
        if provider.is_empty() && matches!(role, ModelRole::Chat | ModelRole::Embedding) && agents.is_empty() {
            return self.say(false, "Choose a provider first.");
        }
        let c = if provider.is_empty() && matches!(role, ModelRole::Chat | ModelRole::Embedding) { Vec::new() } else { self.port.candidates(role, &provider) };
        if agents.is_empty() && c.iter().all(|c| c.id == AUTO) {
            return self.say(false, "No model list yet: Test the provider to fetch it.");
        }
        self.target = provider.clone();
        let rows: Vec<(String, String, String)> = c.into_iter().chain(agents).map(|c| (c.id, c.label, String::new())).collect();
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
                    "Chat model: {}. Embedding model: {}. Tidy model: {}. Vision model: {}. Token price: {} cents. Tool routing: {}. Pictures in LEARN lessons: {}. {}",
                    o.chat.as_deref().unwrap_or("automatic"),
                    o.embedding.as_deref().unwrap_or("built-in"),
                    o.tidy.as_deref().unwrap_or("none"),
                    o.vision,
                    o.price_cents,
                    o.routing,
                    if self.port.lesson_pictures_on() { "on" } else { "off" },
                    o.this_machine
                ));
                Ok(out.join("\n"))
            }
            "pdf_output_set" | "provider_models_fetch" => Err("The PDF switch asks the person first and a fetch is a request to the provider, so the core's own tool of the same name does it.".into()),
            _ => return None,
        })
    }

    fn close_menu(&mut self) -> bool {
        self.menu.take().is_some()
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

    fn key_nav(&mut self, k: UiKey) -> Option<Act> {
        let n = self.port.providers().len();
        if n == 0 {
            return None;
        }
        let sel = self.sel.min(n - 1);
        match k {
            UiKey::Down if sel + 1 < n => {
                self.sel = sel + 1;
                Some(Act::Pick(sel + 1))
            }
            UiKey::Up if sel > 0 => {
                self.sel = sel - 1;
                Some(Act::Pick(sel - 1))
            }
            UiKey::Right if !self.expanded.contains(&sel) => Some(Act::Expand(sel)),
            UiKey::Left if self.expanded.contains(&sel) => Some(Act::Expand(sel)),
            UiKey::Enter => Some(Act::On(sel, Verb::Test)),
            UiKey::Delete => Some(Act::On(sel, Verb::Remove)),
            _ => None,
        }
    }

    fn act(&mut self, a: Act, m: &mut Modals<Kind>) {
        let cur = self.current();
        match a {
            Act::Pick(i) => self.sel = i,
            Act::On(i, v) => {
                self.sel = i;
                self.menu = None;
                self.act(v.act(), m);
            }
            Act::Menu(i) => {
                self.sel = i.min(self.sel.max(i));
                self.menu = if self.menu == Some(i) { None } else { Some(i) };
            }
            Act::Expand(i) => {
                if i < self.port.providers().len() {
                    self.sel = i;
                }
                match self.expanded.iter().position(|x| *x == i) {
                    Some(at) => {
                        self.expanded.remove(at);
                    }
                    None => self.expanded.push(i),
                }
            }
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
            Act::LessonPics if self.admin() => {
                let r = self.port.toggle_lesson_pictures();
                if r.is_ok() {
                    self.port.audit("settings.learn.lesson_pictures", "toggled");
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

    fn submit(&mut self, k: Kind, f: &ModalForm, m: &mut Modals<Kind>) -> Result<String, String> {
        if !self.port.is_admin() {
            return Err("Only an administrator changes this.".into());
        }
        match k {
            Kind::Provider => {
                let editing = self.editing.clone();
                let d = ProviderDraft { id: editing.clone().unwrap_or_else(|| f.value(0)), editing, kind: f.choice_of(1), base_url: f.value(2), key: Secret::new(&f.raw(3)), model: f.value(4), plain_http_ack: false };
                if d.id.trim().is_empty() {
                    return Err("Give the provider a name.".into());
                }
                // D-SECR-6 addendum: refused only because the key would go over plain http on the home network: ask in plain words first
                if let Some(card) = self.port.plain_http_card(&d) {
                    self.pending_http = Some((d, card.audit_detail));
                    m.ask(Kind::PlainHttp, &card.title, &card.body, "Allow", true);
                    return Ok(String::new());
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

    fn no(&mut self, k: Kind, _m: &mut Modals<Kind>) {
        if k == Kind::PlainHttp {
            self.pending_http = None; // Cancel: nothing is saved, nothing is stored in the vault
            self.say(false, "Cancelled: nothing was saved.".to_string());
        }
    }

    fn yes(&mut self, k: Kind, _m: &mut Modals<Kind>) {
        if k == Kind::PlainHttp && self.admin() {
            let Some((mut d, detail)) = self.pending_http.take() else { return };
            d.plain_http_ack = true;
            let r = self.port.save_provider(&d);
            if r.is_ok() {
                self.port.audit(crate::ports::PLAIN_HTTP_AUDIT_ACTION, &detail);
                self.port.audit("settings.provider.save", &d.id);
                self.editing = None;
            }
            self.result(r);
            return;
        }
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
        let ci = CInk { th: ink.th, m: ink.m };
        let mut y = ink.status(c, 0.0, 0.0, w, &st);
        y = working(c, ink, y, w, self.port.busy());
        y = ink.para(c, 0.0, y, w, "Models that answer the chat: your providers, and free ones that need no key.", iyakki_ui_sdk::size::TypeRole::Body, Tone::Muted, iyakki_ui_sdk::canvas::TextStyle::Regular);
        if admin {
            let b = vec![("+ Add provider".to_string(), acts.reg(Act::Add), true), ("Add NVIDIA NIM".to_string(), acts.reg(Act::Nvidia), false), ("Detect servers".to_string(), acts.reg(Act::Detect), false)];
            y = ink.buttons(c, 0.0, y, w, &b);
        }
        // the group of rows: what is in use, one control at the right of each
        let machine_on = !o.routing.starts_with("off for everyone");
        let mine_on = o.routing.starts_with("on");
        let choice = |v: Option<String>, none: &str| v.unwrap_or_else(|| none.to_string());
        let mut rs: Vec<Row> = Vec::new();
        let chat = choice(o.chat.clone(), "none selected");
        let pick = |admin: bool, title: &str, sub: &str, value: String, a: Act, acts: &mut Acts<Act>| {
            if admin {
                Row::new(title, sub, Control::Choice(value), acts.reg(a))
            } else {
                Row::new(title, sub, Control::Value(value), 0)
            }
        };
        rs.push(pick(admin, "Chat model", "The model that answers the chat.", chat, Act::Choose(ModelRole::Chat), acts).tone(if o.chat.is_some() { CTone::Muted } else { CTone::Bad }));
        rs.push(Row::new("Embeddings", "Set from a provider's menu.", Control::Value(choice(o.embedding.clone(), "built-in")), 0));
        rs.push(pick(admin, "Vision model", "Reads pictures.", o.vision.clone(), Act::Choose(ModelRole::Vision), acts));
        rs.push(pick(admin, "Tidy model", "Tidies notes and titles.", choice(o.tidy.clone(), "the chat model"), Act::Choose(ModelRole::Tidy), acts));
        rs.push(Row::new("Shortening model", "Shortens long prompts.", Control::Choice(choice(self.port.shorten_model(), "automatic")), acts.reg(Act::Choose(ModelRole::Shorten))));
        rs.push(pick(admin, "Agent token price", "Used for agent cost budgets.", if o.price_cents == 0 { "not set".to_string() } else { format!("{} cents per million", o.price_cents) }, Act::Price, acts));
        if admin {
            rs.push(Row::new("Tool routing for everyone", "Offer only the tools the chat needs.", Control::Switch(machine_on), acts.reg(Act::RouteMachine)));
        }
        if admin {
            rs.push(Row::new("Pictures in LEARN lessons", "Let lessons ask the picture model for pictures. Off: none are asked for.", Control::Switch(self.port.lesson_pictures_on()), acts.reg(Act::LessonPics)));
        }
        rs.push(Row::new("Tool routing for me", "Offer only the tools the chat needs.", Control::Switch(mine_on), acts.reg(Act::RouteMine)));
        rs.push(Row::new("This machine", "Local models that fit.", Control::Value(o.this_machine.clone()), 0));
        rs.push(Row::new("Test chat", "Send one short message to the chat model.", Control::Chevron, acts.reg(Act::TestChat)));
        y = rows::draw(ci, c, 0.0, y, w, &Group::new("Models in use", rs));
        if list.is_empty() {
            let signed = self.port.signed_in();
            let t = match (signed.is_empty(), admin) {
                (false, true) => format!("Signed in: {}. Chats can be answered by it (pick it in a chat's model list).", signed.join(", ")),
                (false, false) => format!("Signed in: {}. Chats can be answered by it (pick it in a chat's model list). Ask an administrator to add a model provider.", signed.join(", ")),
                (true, true) => "No model providers yet. Add one, or add NVIDIA NIM for a free key.".to_string(),
                (true, false) => "No model providers configured. Ask an administrator.".to_string(),
            };
            y = ink.para(c, 0.0, y, w, &t, iyakki_ui_sdk::size::TypeRole::Body, Tone::Muted, iyakki_ui_sdk::canvas::TextStyle::Regular);
        } else {
            y = ink.para(c, 0.0, y, w, "Providers", iyakki_ui_sdk::size::TypeRole::Large, Tone::Text, iyakki_ui_sdk::canvas::TextStyle::Bold);
        }
        for (i, p) in list.iter().enumerate() {
            let (key, key_tone) = match p.key {
                KeyState::None => ("No key needed", CTone::Good),
                KeyState::Stored => ("Key stored", CTone::Good),
                KeyState::Missing => ("Key locked or missing", CTone::Bad),
                KeyState::Provider => ("Key in an external vault", CTone::Good),
            };
            let mut badges = vec![(p.kind.clone(), BadgeTone::Neutral)];
            if p.chat_active {
                badges.push(("chat model".into(), BadgeTone::Accent));
            }
            if p.writes_pdf {
                badges.push(("writes PDFs".into(), BadgeTone::Neutral));
            }
            if p.plain_http {
                badges.push(("plain http on the home network".into(), BadgeTone::Warn));
            }
            if p.gemini {
                badges.push(("experimental".into(), BadgeTone::Warn));
            }
            let mut menu_items: Vec<(String, u32, bool)> = Vec::new();
            if admin {
                menu_items.push(("Chat model".into(), acts.reg(Act::On(i, Verb::Choose(ModelRole::Chat))), false));
                menu_items.push(("Embedding model".into(), acts.reg(Act::On(i, Verb::Choose(ModelRole::Embedding))), false));
                menu_items.push(("Edit".into(), acts.reg(Act::On(i, Verb::Edit)), false));
                menu_items.push(("API key".into(), acts.reg(Act::On(i, Verb::Key)), false));
                menu_items.push((if p.writes_pdf { "Offer pdf_create again".into() } else { "Writes PDFs itself".into() }, acts.reg(Act::On(i, Verb::Pdf)), false));
                if p.nvidia {
                    menu_items.push(("Check my models".into(), acts.reg(Act::On(i, Verb::Check)), false));
                }
            }
            if p.lemonade {
                menu_items.push(("Lemonade models".into(), acts.reg(Act::On(i, Verb::Open("lemonade"))), false));
            }
            if p.gemini {
                menu_items.push(("Gemini setup".into(), acts.reg(Act::On(i, Verb::Open("gemini"))), false));
            }
            menu_items.push(("Request options".into(), acts.reg(Act::On(i, Verb::Open("modelopts"))), false));
            if admin {
                menu_items.push(("Model host".into(), acts.reg(Act::On(i, Verb::Open("modelhost"))), false));
                menu_items.push(("Remove".into(), acts.reg(Act::On(i, Verb::Remove)), true));
            }
            let mut details: Vec<(String, CTone)> = Vec::new();
            if !p.url.is_empty() {
                details.push((p.url.clone(), CTone::Muted));
            }
            if !p.summary.is_empty() {
                details.push((p.summary.clone(), CTone::Muted));
            }
            details.push((format!("Key: {}.", key.to_lowercase()), CTone::Muted));
            let spec = CardSpec {
                name: p.id.clone(),
                badges,
                state: format!("{}. {}.", if p.enabled { "On" } else { "Off" }, key),
                tone: if !p.enabled { CTone::Muted } else { key_tone },
                switch: if admin { Some((p.enabled, acts.reg(Act::On(i, Verb::Toggle)))) } else { None },
                body: acts.reg(Act::Expand(i)),
                buttons: vec![("Test".into(), acts.reg(Act::On(i, Verb::Test)), true)],
                menu: acts.reg(Act::Menu(i)),
                menu_items,
                menu_open: self.menu == Some(i),
                expanded: self.expanded.contains(&i),
                focused: i == self.sel,
                details,
                progress: None,
            };
            y = cards::draw(ci, c, 0.0, y, w, &spec);
        }
        // lane K2: the models that need no key, as read-only cards (turned on from an assistant window's chooser or by chat; nothing on this page changes it)
        let free = self.port.keyless();
        if !free.is_empty() {
            y = ink.para(c, 0.0, y, w, "Try without a key", iyakki_ui_sdk::size::TypeRole::Large, Tone::Text, iyakki_ui_sdk::canvas::TextStyle::Bold);
            for (j, r) in free.iter().enumerate() {
                let idx = list.len() + j;
                let spec = CardSpec {
                    name: r.name.clone(),
                    badges: vec![("free, no account".into(), BadgeTone::Ok)],
                    state: r.state.clone(),
                    tone: if r.state.starts_with("on") { CTone::Good } else { CTone::Muted },
                    switch: None,
                    body: acts.reg(Act::Expand(idx)),
                    buttons: Vec::new(),
                    menu: 0,
                    menu_items: Vec::new(),
                    menu_open: false,
                    expanded: self.expanded.contains(&idx),
                    focused: false,
                    details: vec![("You are asked before anything is sent. Turn one on with Try a free model in an assistant window's model chooser, or ask the assistant (keyless_enable); withdraw by asking the assistant (keyless_disable). Nothing here changes it.".into(), CTone::Muted)],
                    progress: None,
                };
                y = cards::draw(ci, c, 0.0, y, w, &spec);
            }
        }
        y
    }
}
