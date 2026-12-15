//! Settings -> Model options as a `SettingsPanel` (deep link `tab:modelopts`): the request options of the chat model of each provider (most tokens in a
//! reply, temperature, top p, the thinking budget), with a note where a provider does not use a field, and the lists of a provider's chat and embedding
//! models to choose from. Anyone reads; only an administrator changes (audited as `settings.model_options` with the provider, the model and the field).
//! Keys: `l` list chat models, `E` list embedding models, `c` clear all, Up and Down choose a provider.

use iyakki_settings_panel::{Gate, Open};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::modalform::ModalForm;

use crate::draw::{Ink, Tone};
use iyakki_settings_panel::cards::{self as cards, CardSpec, Ink as CInk, Tone as CTone};
use iyakki_settings_panel::rows::{self, Control, Group, Row as SRow};
use crate::page::{admin_only, note, working, Acts, Body, Meta, Modals, Pg, Status, A_MODAL};
use crate::ports::ModelOptsPort;

/// The words the search finds the page by.
pub const KEYWORDS: &str = "model options request max tokens temperature top p thinking budget reasoning sampling provider defaults list models embedding";

pub type ModelOptsPanel = Pg<ModelOpts>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Pick(usize),
    Field(usize),
    List(bool),
    Clear,
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Field,
    Clear,
    ChatList,
    EmbedList,
}

pub struct ModelOpts {
    port: Box<dyn ModelOptsPort>,
    sel: usize,
    status: Status,
    open: Option<Open>,
    field: String,
}

pub fn panel(port: Box<dyn ModelOptsPort>) -> ModelOptsPanel {
    let meta = Meta { id: "modelopts", aliases: &[], title: "Model options", keywords: KEYWORDS, gate: Gate::EVERYONE, port: "ModelOptsPort", deep_links: &[], tools: tools };
    Pg::new(meta, crate::AREA, crate::GROUP, ModelOpts { port, sel: 0, status: None, open: None, field: String::new() })
}

fn tools() -> Vec<ToolSpec> {
    let provider = r#"{"type":"object","properties":{"provider":{"type":"string"}},"required":["provider"]}"#;
    vec![
        ToolSpec::new("model_options_get", "Read the request options of a provider's chat model. Changes nothing.", provider, false),
        ToolSpec::new("model_options_set", "Change a request option of a provider's chat model. The person approves first.", r#"{"type":"object","properties":{"provider":{"type":"string"},"field":{"type":"string"},"value":{"type":"string"}},"required":["provider","field"]}"#, true),
        ToolSpec::new("provider_models_fetch", "Ask a provider for the models it offers. Changes nothing.", provider, false),
    ]
}

impl ModelOpts {
    fn target(&self) -> Option<crate::ports::OptTarget> {
        self.port.targets().into_iter().nth(self.sel)
    }

    fn result(&mut self, r: Result<String, String>) {
        match r {
            Ok(m) => self.say(true, m),
            Err(e) => self.say(false, e),
        }
    }
}

impl Body for ModelOpts {
    type Act = Act;
    type Kind = Kind;

    fn status_mut(&mut self) -> &mut Status {
        &mut self.status
    }

    fn tick(&mut self, m: &mut Modals<Kind>) {
        if let Some(r) = self.port.take_done() {
            self.result(r);
        }
        if let Some((provider, embed, list)) = self.port.take_list() {
            match list {
                Err(e) => self.say(false, format!("{provider}: {e}")),
                Ok(ids) if ids.is_empty() => self.say(false, format!("{provider} listed no models for this key.")),
                Ok(ids) => {
                    let rows: Vec<(String, String, String)> = ids.into_iter().map(|i| (i.clone(), i, String::new())).collect();
                    m.pick(if embed { Kind::EmbedList } else { Kind::ChatList }, &format!("{} model on {provider}", if embed { "Embedding" } else { "Chat" }), &rows);
                }
            }
        }
    }

    fn key(&mut self, c: char) -> Option<Act> {
        match c {
            'l' => Some(Act::List(false)),
            'E' => Some(Act::List(true)),
            'c' => Some(Act::Clear),
            _ => None,
        }
    }

    fn act(&mut self, a: Act, m: &mut Modals<Kind>) {
        let Some(t) = self.target() else { return };
        match a {
            Act::Pick(i) => self.sel = i,
            Act::Back => self.open = Some(Open::Tab("models".into())),
            Act::Field(i) if admin_only(&*self.port, &mut self.status, "Model options") => {
                let Some(row) = t.rows.get(i) else { return };
                let Some(model) = &t.model else { return self.say(false, "Choose a chat model for this provider first (Models, Chat model, or List chat models).") };
                self.field = row.field.clone();
                let cur = if row.value.starts_with('(') { String::new() } else { row.value.split(' ').next().unwrap_or("").to_string() };
                let help = self.port.help(&t.provider, &row.field);
                m.open_form(Kind::Field, ModalForm::new(A_MODAL, &format!("{} for {model}", row.field)).with_note(&help).text(&row.field, &cur, "a number; empty clears it"));
            }
            Act::Clear if admin_only(&*self.port, &mut self.status, "Model options") => {
                if t.model.is_some() {
                    m.ask(Kind::Clear, "Clear options", &format!("Clear all request options of {}? The provider's own defaults apply.", t.provider), "Clear", true);
                }
            }
            Act::List(embed) if admin_only(&*self.port, &mut self.status, "Model options") => {
                let r = self.port.start_list(&t.provider, embed);
                if let Err(e) = r {
                    self.say(false, e);
                }
            }
            _ => {}
        }
    }

    fn submit(&mut self, _k: Kind, f: &ModalForm, _m: &mut Modals<Kind>) -> Result<String, String> {
        if !self.port.is_admin() {
            return Err("Only an administrator changes model options.".into());
        }
        let t = self.target().ok_or("Choose a provider first.")?;
        let said = self.port.set_field(&t.provider, &self.field, &f.value(0))?;
        self.port.audit("settings.model_options", &format!("{}/{} {}", t.provider, t.model.unwrap_or_default(), self.field));
        Ok(said)
    }

    fn yes(&mut self, k: Kind, _m: &mut Modals<Kind>) {
        if k != Kind::Clear || !admin_only(&*self.port, &mut self.status, "Model options") {
            return;
        }
        let Some(t) = self.target() else { return };
        let r = self.port.clear(&t.provider);
        if r.is_ok() {
            self.port.audit("settings.model_options", &format!("{}/{} cleared", t.provider, t.model.unwrap_or_default()));
        }
        self.result(r);
    }

    fn picked(&mut self, k: Kind, id: &str, _m: &mut Modals<Kind>) {
        let embed = match k {
            Kind::ChatList => false,
            Kind::EmbedList => true,
            _ => return,
        };
        if !admin_only(&*self.port, &mut self.status, "Model options") {
            return;
        }
        let Some(t) = self.target() else { return };
        let r = self.port.choose_listed(&t.provider, embed, id);
        if r.is_ok() {
            self.port.audit(if embed { "settings.embedding_model" } else { "settings.chat_model" }, &format!("{}/{id}", t.provider));
        }
        self.result(r);
    }

    fn summary(&self) -> Option<String> {
        let t = self.target()?;
        Some(format!("{}: {}", t.provider, t.summary))
    }

    fn take_open(&mut self) -> Option<Open> {
        self.open.take()
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let targets = self.port.targets();
        self.sel = self.sel.min(targets.len().saturating_sub(1));
        let st = self.status.clone();
        let ci = CInk { th: ink.th, m: ink.m };
        let mut y = ink.status(c, 0.0, 0.0, w, &st);
        y = working(c, ink, y, w, self.port.busy());
        if targets.is_empty() {
            let id = acts.reg(Act::Back);
            y = note(c, ink, y, w, "There is no model provider yet. Add one in Models.");
            return rows::draw(ci, c, 0.0, y, w, &Group::new("", vec![SRow::new("Open Models", "", Control::Chevron, id)]));
        }
        y = note(c, ink, y, w, "Request options of a provider's chat model.");
        for (i, t) in targets.iter().enumerate() {
            let spec = CardSpec {
                name: t.provider.clone(),
                badges: Vec::new(),
                state: t.model.clone().unwrap_or_else(|| "No chat model chosen".into()),
                tone: if t.model.is_some() { CTone::Good } else { CTone::Muted },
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
        let t = &targets[self.sel];
        if let Some(wn) = &t.warning {
            y = ink.para(c, 0.0, y, w, wn, iyakki_ui_sdk::size::TypeRole::Body, Tone::Warn, iyakki_ui_sdk::canvas::TextStyle::Bold);
        }
        let admin = self.port.is_admin();
        if t.model.is_none() {
            y = note(c, ink, y, w, "Choose a chat model for this provider first (Models, Chat model, or List chat models).");
        }
        let mut rs: Vec<SRow> = Vec::new();
        for (i, r) in t.rows.iter().enumerate() {
            if admin && t.model.is_some() {
                rs.push(SRow::new(&r.field, &r.note, Control::Choice(r.value.clone()), acts.reg(Act::Field(i))));
            } else {
                rs.push(SRow::new(&r.field, &r.note, Control::Value(r.value.clone()), 0).tone(CTone::Muted));
            }
        }
        if admin {
            rs.push(SRow::new("List chat models", "Ask the provider for its chat models.", Control::Chevron, acts.reg(Act::List(false))));
            rs.push(SRow::new("List embedding models", "", Control::Chevron, acts.reg(Act::List(true))));
            rs.push(SRow::new("Clear all options", "", Control::Chevron, acts.reg(Act::Clear)));
        }
        rs.push(SRow::new("Open Models", "", Control::Chevron, acts.reg(Act::Back)));
        rows::draw(ci, c, 0.0, y, w, &Group::new(&format!("Options of {}", t.provider), rs))
    }
}
