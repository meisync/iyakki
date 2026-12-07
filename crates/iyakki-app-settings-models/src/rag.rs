//! Settings -> Documents (RAG) as a `SettingsPanel` (deep link `tab:rag`): how documents are split and searched when the assistant looks things up (chunk
//! size, overlap, results per question, whether external backends are asked too), what the local knowledge base holds, and the external search backends
//! (Qdrant, Chroma or an HTTP search endpoint). Anyone re-embeds or indexes their documents; only an administrator changes the settings and the backends.
//! A backend's credential is typed in a masked field and goes to the port once as a [`Secret`]. Re-index, indexing and a backend test are jobs the port
//! runs and the page reads on every beat. Keys: `-` and `=` chunk size, `,` and `.` overlap, `[` and `]` results, `u` external, `a` add backend, `e` edit,
//! `d` delete, `x` on or off, `t` test, `r` re-embed, `i` index documents, Up and Down choose a backend.

use iyakki_settings_panel::{Gate, Open};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::modalform::ModalForm;

use crate::draw::{Ink, Tone};
use iyakki_settings_panel::cards::{self as cards, CardSpec, Ink as CInk, Tone as CTone};
use iyakki_settings_panel::rows::{self, Control, Group, Row as SRow};
use iyakki_ui_sdk::cards::Tone as BadgeTone;
use crate::page::{admin_only, note, working, Acts, Body, Meta, Modals, Pg, Status, A_MODAL};
use crate::ports::{BackendDraft, RagPort, Secret};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "search knowledge documents retrieval chunk overlap results embedding index external qdrant chroma rag reindex ingest";

pub type RagPanel = Pg<Rag>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Pick(usize),
    Chunk(i32),
    Overlap(i32),
    Results(i32),
    External,
    Add,
    Edit,
    Delete,
    Toggle,
    Test,
    Reindex,
    Ingest,
    Order,
    /// A button of the card of backend `i`.
    On(usize, BVerb),
    Menu(usize),
}

/// What a button of a backend's card does (the old action of the same name).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BVerb {
    Test,
    Edit,
    Toggle,
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Backend,
    Remove,
}

pub struct Rag {
    menu: Option<usize>,
    port: Box<dyn RagPort>,
    sel: usize,
    status: Status,
    open: Option<Open>,
    editing: Option<String>,
}

pub fn panel(port: Box<dyn RagPort>) -> RagPanel {
    let meta = Meta { id: "rag", aliases: &["documents"], title: "Documents (RAG)", keywords: KEYWORDS, gate: Gate::EVERYONE, port: "RagPort", deep_links: &[], tools: tools };
    Pg::new(meta, crate::AREA, crate::GROUP, Rag { port, sel: 0, menu: None, status: None, open: None, editing: None })
}

fn tools() -> Vec<ToolSpec> {
    let none = r#"{"type":"object","properties":{}}"#;
    vec![
        ToolSpec::new("search_documents", "Search the person's documents. Changes nothing.", r#"{"type":"object","properties":{"query":{"type":"string"}},"required":["query"]}"#, false),
        ToolSpec::new("rag_sources_add_folder", "Index a folder of documents so the assistant can search it. The person approves first.", r#"{"type":"object","properties":{"path":{"type":"string"}},"required":["path"]}"#, true),
        ToolSpec::new("rag_rerank_status", "Say how found passages are ordered. Changes nothing.", none, false),
    ]
}

impl Rag {
    fn backend(&self) -> Option<crate::ports::BackendRow> {
        self.port.state().backends.into_iter().nth(self.sel)
    }

    fn result(&mut self, r: Result<String, String>) {
        match r {
            Ok(m) => {
                self.port.audit("settings.rag", "");
                self.say(true, m)
            }
            Err(e) => self.say(false, e),
        }
    }

    fn start(&mut self, r: Result<(), String>) {
        if let Err(e) = r {
            self.say(false, e);
        }
    }

    fn form(&self, e: Option<&crate::ports::BackendRow>) -> ModalForm {
        let kind = e.map_or(0, |b| ["Qdrant", "Chroma", "HTTP"].iter().position(|k| *k == b.kind).unwrap_or(0));
        ModalForm::new(A_MODAL, if e.is_some() { "Edit external RAG" } else { "Add external RAG" })
            .text("Name (lowercase id)", e.map_or("", |b| b.id.as_str()), "e.g. team-qdrant")
            .required()
            .choice("Type", &["Qdrant", "Chroma", "HTTP search endpoint"], kind, "")
            .text("URL", e.map_or("", |b| b.url.as_str()), "http://host:6333  /  http://host:8000  /  https://search.corp/api")
            .required()
            .text("Collection (Qdrant / Chroma)", e.map_or("", |b| b.collection.as_str()), "collection name")
            .secret("API key / token (optional)", if e.is_some_and(|b| b.has_credential) { "leave empty to keep the current credential" } else { "stored in the system vault" })
    }
}

impl Body for Rag {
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
            self.result(r);
        }
    }

    fn key(&mut self, c: char) -> Option<Act> {
        Some(match c {
            '-' => Act::Chunk(-1),
            '=' => Act::Chunk(1),
            ',' => Act::Overlap(-1),
            '.' => Act::Overlap(1),
            '[' => Act::Results(-1),
            ']' => Act::Results(1),
            'u' => Act::External,
            'a' => Act::Add,
            'e' => Act::Edit,
            'd' => Act::Delete,
            'x' => Act::Toggle,
            't' => Act::Test,
            'r' => Act::Reindex,
            'i' => Act::Ingest,
            'o' | 'O' | 'g' => Act::Order,
            _ => return None,
        })
    }

    fn act(&mut self, a: Act, m: &mut Modals<Kind>) {
        let st = self.port.state();
        match a {
            Act::Pick(i) => self.sel = i,
            Act::Menu(i) => self.menu = if self.menu == Some(i) { None } else { Some(i) },
            Act::On(i, v) => {
                self.sel = i;
                self.menu = None;
                let a = match v {
                    BVerb::Test => Act::Test,
                    BVerb::Edit => Act::Edit,
                    BVerb::Toggle => Act::Toggle,
                    BVerb::Delete => Act::Delete,
                };
                self.act(a, m);
            }
            Act::Order => self.open = Some(Open::Tab("ragorder".into())),
            Act::Reindex => {
                let r = self.port.start_reindex();
                self.start(r);
            }
            Act::Ingest => {
                let r = self.port.start_ingest();
                self.start(r);
            }
            Act::Test => match self.backend() {
                Some(b) => {
                    let r = self.port.start_test(&b.id);
                    self.start(r);
                }
                None => self.say(false, "Choose a backend first."),
            },
            _ if !admin_only(&*self.port, &mut self.status, "Documents") => {}
            Act::Chunk(d) => {
                let chunk = (st.chunk as i32 + d * 100).clamp(100, 4000) as u32;
                let overlap = st.overlap.min((chunk / 2).saturating_sub(1)) / 20 * 20;
                let r = self.port.set_retrieval(chunk, overlap, st.top_k);
                self.result(r);
            }
            Act::Overlap(d) => {
                let r = self.port.set_retrieval(st.chunk, (st.overlap as i32 + d * 20).max(0) as u32, st.top_k);
                self.result(r);
            }
            Act::Results(d) => {
                let r = self.port.set_retrieval(st.chunk, st.overlap, (st.top_k as i32 + d).clamp(1, 50) as u32);
                self.result(r);
            }
            Act::External => {
                let r = self.port.set_use_external(!st.use_external);
                self.result(r);
            }
            Act::Add => {
                self.editing = None;
                m.open_form(Kind::Backend, self.form(None));
            }
            Act::Edit | Act::Delete | Act::Toggle => {
                let Some(b) = self.backend() else { return self.say(false, "Add a backend first.") };
                match a {
                    Act::Edit => {
                        self.editing = Some(b.id.clone());
                        m.open_form(Kind::Backend, self.form(Some(&b)));
                    }
                    Act::Delete => m.ask(Kind::Remove, "Remove backend", &format!("Remove backend \u{201C}{}\u{201D}?", b.id), "Remove", true),
                    _ => {
                        let r = self.port.toggle_backend(&b.id);
                        self.result(r);
                    }
                }
            }
        }
    }

    fn submit(&mut self, _k: Kind, f: &ModalForm, _m: &mut Modals<Kind>) -> Result<String, String> {
        if !self.port.is_admin() {
            return Err("Only an administrator changes this.".into());
        }
        let id = self.editing.clone().unwrap_or_else(|| f.value(0));
        let d = BackendDraft { editing: self.editing.clone(), kind: f.choice_of(1), id: id.clone(), url: f.value(2), collection: f.value(3), key: Secret::new(&f.raw(4)) };
        let said = self.port.save_backend(&d)?;
        self.port.audit("settings.external.save", &id);
        Ok(said)
    }

    fn yes(&mut self, k: Kind, _m: &mut Modals<Kind>) {
        if k != Kind::Remove || !admin_only(&*self.port, &mut self.status, "Documents") {
            return;
        }
        if let Some(b) = self.backend() {
            let r = self.port.remove_backend(&b.id);
            self.sel = 0;
            self.result(r);
        }
    }

    fn summary(&self) -> Option<String> {
        let s = self.port.state();
        Some(format!("{} document(s) indexed, {} external backend(s)", s.namespaces.iter().map(|n| n.docs).sum::<u64>(), s.backends.len()))
    }

    fn take_open(&mut self) -> Option<Open> {
        self.open.take()
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let s = self.port.state();
        let admin = self.port.is_admin();
        self.sel = self.sel.min(s.backends.len().saturating_sub(1));
        let st = self.status.clone();
        let ci = CInk { th: ink.th, m: ink.m };
        let mut y = ink.status(c, 0.0, 0.0, w, &st);
        y = working(c, ink, y, w, self.port.busy());
        let num = |title: &str, sub: &str, v: String, less: Act, more: Act, acts: &mut Acts<Act>| if admin { SRow::new(title, sub, Control::Number(v, acts.reg(less), acts.reg(more)), 0) } else { SRow::new(title, sub, Control::Value(v), 0) };
        let mut rs = vec![
            num("Chunk size", "Characters in one searchable piece.", s.chunk.to_string(), Act::Chunk(-1), Act::Chunk(1), acts),
            num("Overlap", "Characters shared by neighbouring pieces.", s.overlap.to_string(), Act::Overlap(-1), Act::Overlap(1), acts),
            num("Results", "Pieces per question.", s.top_k.to_string(), Act::Results(-1), Act::Results(1), acts),
        ];
        rs.push(if admin { SRow::new("Search external backends", "Ask the backends below too.", Control::Switch(s.use_external), acts.reg(Act::External)) } else { SRow::new("Search external backends", "", Control::Value(if s.use_external { "yes" } else { "no" }.into()), 0) });
        rs.push(SRow::new("Order of found passages", "", Control::Chevron, acts.reg(Act::Order)));
        y = rows::draw(ci, c, 0.0, y, w, &Group::new("Search", rs));
        let mut kb = vec![SRow::new("Embedding", if s.reindexing { "Updating documents in the background." } else { "" }, Control::Value(s.embedder.clone()), 0).tone(CTone::Text)];
        if s.namespaces.is_empty() {
            kb.push(SRow::new("The knowledge base is empty", "Choose Index documents.", Control::Value(String::new()), 0));
        }
        for n in &s.namespaces {
            let un = if n.unembedded > 0 { format!("{} without vectors: choose Re-embed.", n.unembedded) } else { String::new() };
            kb.push(SRow::new(&n.name, &un, Control::Value(format!("{} docs, {} chunks", n.docs, n.chunks)), 0).tone(if n.unembedded > 0 { CTone::Warn } else { CTone::Muted }));
        }
        kb.push(SRow::new("Re-embed", "", Control::Chevron, acts.reg(Act::Reindex)));
        kb.push(SRow::new("Index documents", "", Control::Chevron, acts.reg(Act::Ingest)));
        y = rows::draw(ci, c, 0.0, y, w, &Group::new("Knowledge base", kb));
        y = ink.para(c, 0.0, y, w, "External RAG backends", iyakki_ui_sdk::size::TypeRole::Large, Tone::Text, iyakki_ui_sdk::canvas::TextStyle::Bold);
        if s.backends.is_empty() {
            y = note(c, ink, y, w, if admin { "None: choose Add backend for Qdrant, Chroma or a custom HTTP search service." } else { "None configured." });
        }
        for (i, e) in s.backends.iter().enumerate() {
            let mut menu_items = Vec::new();
            if admin {
                menu_items.push(("Edit".to_string(), acts.reg(Act::On(i, BVerb::Edit)), false));
                menu_items.push(("Delete".to_string(), acts.reg(Act::On(i, BVerb::Delete)), true));
            }
            let spec = CardSpec {
                name: e.id.clone(),
                badges: vec![(e.kind.clone(), BadgeTone::Neutral)],
                state: if e.enabled { "On" } else { "Off" }.to_string(),
                tone: if e.enabled { CTone::Good } else { CTone::Muted },
                switch: if admin { Some((e.enabled, acts.reg(Act::On(i, BVerb::Toggle)))) } else { None },
                body: acts.reg(Act::Pick(i)),
                buttons: vec![("Test backend".into(), acts.reg(Act::On(i, BVerb::Test)), true)],
                menu: if menu_items.is_empty() { 0 } else { acts.reg(Act::Menu(i)) },
                menu_items,
                menu_open: self.menu == Some(i),
                expanded: i == self.sel && admin,
                focused: i == self.sel,
                details: if admin { vec![(format!("{}  {}", e.url, e.collection), CTone::Muted)] } else { Vec::new() },
                progress: None,
            };
            y = cards::draw(ci, c, 0.0, y, w, &spec);
        }
        if admin {
            y = rows::draw(ci, c, 0.0, y, w, &Group::new("", vec![SRow::new("Add backend", "Qdrant, Chroma or an HTTP search service.", Control::Chevron, acts.reg(Act::Add))]));
        }
        y
    }
}
