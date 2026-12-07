//! Settings -> Order of found passages as a `SettingsPanel` (deep link `tab:ragorder`): Graph RAG (a question that names a person, place or product also
//! finds passages about names linked to it) and how found passages are ordered (the search order, an in-house scorer, or a reranking model of the local
//! Lemonade server). Anyone reads; only an administrator changes (audited as `settings.rag`). Keys: `g` Graph RAG, `o` the in-house scorer, `O` a model.

use iyakki_settings_panel::{Gate, Open};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::modalform::ModalForm;

use crate::draw::Ink;
use iyakki_settings_panel::cards::Ink as CInk;
use iyakki_settings_panel::rows::{self, Control, Group, Row as SRow};
use crate::page::{admin_only, Acts, Body, Meta, Modals, Pg, Status, A_MODAL};
use crate::ports::RagOrderPort;

/// The words the search finds the page by.
pub const KEYWORDS: &str = "rag order rerank reranking passages graph links names lexical model lemonade search order";

pub type RagOrderPanel = Pg<RagOrder>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Graph,
    Lexical,
    Model,
    Back,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Model,
}

pub struct RagOrder {
    port: Box<dyn RagOrderPort>,
    status: Status,
    open: Option<Open>,
}

pub fn panel(port: Box<dyn RagOrderPort>) -> RagOrderPanel {
    let meta = Meta { id: "ragorder", aliases: &["rerank", "graphrag"], title: "Order of found passages", keywords: KEYWORDS, gate: Gate::EVERYONE, port: "RagOrderPort", deep_links: &[], tools: tools };
    Pg::new(meta, crate::AREA, crate::GROUP, RagOrder { port, status: None, open: None })
}

fn tools() -> Vec<ToolSpec> {
    vec![
        ToolSpec::new("rag_rerank_status", "Say how found passages are ordered and whether Graph RAG is on. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
        ToolSpec::new("rag_rerank_set", "Change how found passages are ordered (off, the in-house scorer or a model). The person approves first.", r#"{"type":"object","properties":{"mode":{"type":"string"},"model":{"type":"string"}},"required":["mode"]}"#, true),
    ]
}

impl RagOrder {
    fn result(&mut self, r: Result<String, String>, said: &str) {
        match r {
            Ok(m) => {
                self.port.audit("settings.rag", said);
                self.say(true, m);
            }
            Err(e) => self.say(false, e),
        }
    }
}

impl Body for RagOrder {
    type Act = Act;
    type Kind = Kind;

    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: how found passages are ordered. Changing it asks the person first, so the core's own tool of the same name does that.
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Option<Result<String, String>> {
        Some(match tool {
            "rag_rerank_status" => {
                let s = self.port.state();
                Ok(format!("Graph RAG is {}. Ordering of found passages: {}{}.", if s.graph { "on" } else { "off" }, s.mode, if s.model.is_empty() { String::new() } else { format!(" (model {})", s.model) }))
            }
            "rag_rerank_set" => Err("Changing the order asks the person first, so the core's own tool of the same name does it.".into()),
            _ => return None,
        })
    }

    fn status_mut(&mut self) -> &mut Status {
        &mut self.status
    }

    fn key(&mut self, c: char) -> Option<Act> {
        match c {
            'g' => Some(Act::Graph),
            'o' => Some(Act::Lexical),
            'O' => Some(Act::Model),
            _ => None,
        }
    }

    fn act(&mut self, a: Act, m: &mut Modals<Kind>) {
        if a == Act::Back {
            self.open = Some(Open::Tab("rag".into()));
            return;
        }
        if !admin_only(&*self.port, &mut self.status, "Order of found passages") {
            return;
        }
        let s = self.port.state();
        match a {
            Act::Graph => {
                let on = !s.graph;
                let r = self.port.set_graph(on);
                self.result(r, &format!("graph {}", if on { "on" } else { "off" }));
            }
            Act::Lexical => {
                let on = s.mode != "Lexical";
                let r = self.port.set_lexical(on);
                self.result(r, &format!("rerank {}", if on { "Lexical" } else { "Off" }));
            }
            Act::Model => m.open_form(Kind::Model, ModalForm::new(A_MODAL, "Reranking model").text("Model name", &s.model, "a reranking model of the local Lemonade server (empty: no model)")),
            Act::Back => {}
        }
    }

    fn submit(&mut self, _k: Kind, f: &ModalForm, _m: &mut Modals<Kind>) -> Result<String, String> {
        if !self.port.is_admin() {
            return Err("Only an administrator changes this.".into());
        }
        let name = f.value(0).trim().to_string();
        let said = self.port.set_model(&name)?;
        self.port.audit("settings.rag", &format!("rerank {}", if name.is_empty() { "Off".to_string() } else { format!("Model {name}") }));
        Ok(said)
    }

    fn summary(&self) -> Option<String> {
        let s = self.port.state();
        Some(format!("Order: {}; Graph RAG {}", s.mode, if s.graph { "on" } else { "off" }))
    }

    fn take_open(&mut self) -> Option<Open> {
        self.open.take()
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let s = self.port.state();
        let st = self.status.clone();
        let ci = CInk { th: ink.th, m: ink.m };
        let y = ink.status(c, 0.0, 0.0, w, &st);
        let admin = self.port.is_admin();
        let how = match s.mode.as_str() {
            "Lexical" => "An in-house scorer looks at the question's words, their order and how close they sit.",
            "Model" => "A reranking model of the local Lemonade server scores them; when it does not answer, the search order stands.",
            _ => "The search order stands.",
        };
        let mut rs = Vec::new();
        rs.push(if admin { SRow::new("Graph RAG", "A question that names a person, place or product also finds passages about linked names.", Control::Switch(s.graph), acts.reg(Act::Graph)) } else { SRow::new("Graph RAG", "", Control::Value(if s.graph { "on" } else { "off" }.into()), 0) });
        rs.push(if admin { SRow::new("In-house scorer", "Order passages by the question's words.", Control::Switch(s.mode == "Lexical"), acts.reg(Act::Lexical)) } else { SRow::new("Order of found passages", how, Control::Value(s.mode.clone()), 0) });
        if admin {
            rs.push(SRow::new("Reranking model", how, Control::Choice(if s.mode == "Model" { s.model.clone() } else { "none".into() }), acts.reg(Act::Model)));
        }
        rs.push(SRow::new("Open Documents", "", Control::Chevron, acts.reg(Act::Back)));
        rows::draw(ci, c, 0.0, y, w, &Group::new("Order of found passages", rs))
    }
}
