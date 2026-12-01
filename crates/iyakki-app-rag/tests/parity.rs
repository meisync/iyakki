//! Parity of the SDK app with the older tile (`iyakki-tile-rag`): both are driven with the same data and the same keys, and what they ask the core for (the calls), what
//! they show of it (results, answer, the run, the documents) and which page they are on are compared after every key. What a test cannot compare (the pictures) stays the
//! by-eye comparison of the migration template. This file goes away with the older tile (docs/development/SDK-MIGRATION-TEMPLATE.md).

use std::sync::mpsc::Sender;

use iyakki_app_rag::{Page, RagApp, ID};
use iyakki_tile_api::rag::{DocRow, RagPort as OldPort, RunView, SearchOut};
use iyakki_tile_rag::RagTile;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Mods, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::rag::{Answered, MemRag, RagPort};
use iyakki_uikit::ui::{Event, Key};

/// The older tile's port over the same in-memory knowledge base the SDK app gets (a clone shares the state).
struct Old(MemRag);

impl OldPort for Old {
    fn namespaces(&self) -> Vec<String> {
        vec!["user/ada".into(), "shared".into()]
    }
    fn docs_folders(&self) -> String {
        self.0.clone().docs_folders()
    }
    fn external_backends(&self) -> usize {
        self.0.clone().external_backends()
    }
    fn index(&self, done: Sender<String>) {
        let mut m = self.0.clone();
        m.start_index();
        for a in m.answers() {
            if let Answered::Indexed(s) = a {
                let _ = done.send(s);
            }
        }
    }
    fn docs(&self) -> Vec<DocRow> {
        self.0.clone().docs()
    }
    fn can_delete(&self, doc: &DocRow) -> bool {
        self.0.clone().can_delete(doc)
    }
    fn delete_doc(&self, doc: &DocRow) -> Result<(), String> {
        self.0.clone().delete_doc(doc)
    }
    fn search(&self, query: &str, ask: bool, done: Sender<SearchOut>) {
        let mut m = self.0.clone();
        m.start_search(query, ask);
        for a in m.answers() {
            if let Answered::Search(o) = a {
                let _ = done.send(o);
            }
        }
    }
    fn research(&self, query: &str, done: Sender<RunView>) {
        let mut m = self.0.clone();
        m.start_research(query);
        for a in m.answers() {
            if let Answered::Research(r) = a {
                let _ = done.send(r);
            }
        }
    }
    fn runs(&self) -> Vec<RunView> {
        self.0.clone().runs()
    }
    fn copy(&self, text: &str) {
        self.0.clone().copy(text);
    }
}

/// One key, as each of them is given it.
#[derive(Clone, Copy, Debug)]
enum K {
    Ch(char),
    Enter,
    Tab,
    Esc,
    Down,
    Ctrl(char),
}

struct Pair {
    old_mem: MemRag,
    new_mem: MemRag,
    old: RagTile,
    old_port: Old,
    new: Host<RagApp>,
}

fn pair() -> Pair {
    let (old_mem, new_mem) = (MemRag::demo(), MemRag::demo());
    let old_port = Old(old_mem.clone());
    let old = RagTile::new(&old_port);
    let new = Host::new(RagApp::new(Box::new(new_mem.clone())), Look::default(), Arrangement::single(1200, 800), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    let mut p = Pair { old_mem, new_mem, old, old_port, new };
    p.tick();
    p
}

impl Pair {
    fn tick(&mut self) {
        self.old.handle(&Event::Tick, &self.old_port);
        self.new.event(&UiEvent::Tick);
    }

    fn press(&mut self, k: K) {
        let (ok, uk, m) = match k {
            K::Ch(c) => (Key::Char(c), UiKey::Char(c), Mods::NONE),
            K::Enter => (Key::Enter, UiKey::Enter, Mods::NONE),
            K::Tab => (Key::Tab, UiKey::Tab, Mods::NONE),
            K::Esc => (Key::Esc, UiKey::Esc, Mods::NONE),
            K::Down => (Key::Down, UiKey::Down, Mods::NONE),
            K::Ctrl(c) => (Key::Ctrl(c), UiKey::Char(c), Mods::CTRL),
        };
        self.old.handle(&Event::Key(ok), &self.old_port);
        self.new.key(uk, m);
        self.tick();
    }

    fn type_text(&mut self, t: &str) {
        for c in t.chars() {
            self.press(K::Ch(c));
        }
    }

    /// What each shows, written the same way.
    fn same(&mut self, step: &str) {
        let old_hits: Vec<&str> = self.old.hits.iter().map(|h| h.source.as_str()).collect();
        let new_hits: Vec<&str> = self.new.app.results().iter().map(|h| h.source.as_str()).collect();
        assert_eq!(old_hits, new_hits, "{step}: the results");
        assert_eq!(self.old.answer.as_deref(), self.new.app.answer(), "{step}: the answer");
        assert_eq!(self.old.warnings, self.new.app.warnings(), "{step}: the warnings");
        assert_eq!(self.old.ask_mode, self.new.app.is_asking(), "{step}: search or ask");
        assert_eq!(self.old.agentic, self.new.app.is_agentic(), "{step}: agentic");
        assert_eq!(self.old.ledger.as_ref().map(|l| (l.run_id.clone(), l.summary.clone())), self.new.app.ledger().map(|l| (l.run_id.clone(), l.summary.clone())), "{step}: the run on screen");
        assert_eq!(self.old.hit_tags, self.new.app.hit_tags(), "{step}: where each result came from");
        let page = if self.old.docs_open {
            Page::Documents
        } else if self.old.ledger_open {
            Page::Evidence
        } else {
            Page::Search
        };
        assert_eq!(page, self.new.app.page(), "{step}: the page");
        assert_eq!(self.old_mem.calls(), self.new_mem.calls(), "{step}: what was asked of the knowledge base");
        assert_eq!(self.old_mem.copied(), self.new_mem.copied(), "{step}: what was copied");
    }
}

#[test]
fn the_same_keys_ask_the_knowledge_base_the_same_things_and_show_the_same_results_and_the_same_run() {
    let mut p = pair();
    p.same("start");
    assert_eq!(p.old_mem.calls(), ["index"], "both read the documents folders once, at the start");
    // a plain search
    p.type_text("deploy key");
    p.press(K::Enter);
    p.same("a plain search");
    assert!(!p.new.app.results().is_empty());
    // ask mode with the research loop (agentic is on in both at the start)
    p.press(K::Tab);
    p.press(K::Enter);
    p.same("a question, the research loop");
    assert!(p.new.app.ledger().is_some(), "a run is on screen");
    // the evidence page and back
    p.press(K::Ctrl('e'));
    p.same("the evidence page");
    p.press(K::Esc);
    p.same("back from the evidence page");
    // agentic off: a question is one grounded search
    p.press(K::Ctrl('g'));
    p.same("agentic off");
    p.press(K::Enter);
    p.same("a question, one search");
}

#[test]
fn the_documents_list_deletes_the_same_documents_and_refuses_the_same_ones() {
    let mut p = pair();
    p.press(K::Ctrl('o'));
    p.same("the documents list");
    let old_titles: Vec<&str> = p.old.docs.iter().map(|d| d.title.as_str()).collect();
    let new_titles: Vec<&str> = p.new.app.docs().iter().map(|d| d.title.as_str()).collect();
    assert_eq!(old_titles, new_titles, "the same documents in the same order");
    // the shared sample document: not the person's to delete, neither tile asks the knowledge base to remove it
    p.press(K::Ch('d'));
    p.press(K::Ch('y'));
    p.same("a shared document the person may not delete");
    assert_eq!(p.new_mem.doc_count(), 2);
    // the person's own: asked, answered, gone
    p.press(K::Down);
    p.press(K::Ch('d'));
    p.press(K::Ch('y'));
    p.same("the person's own document");
    assert_eq!(p.old_mem.doc_count(), 1);
    assert_eq!(p.new_mem.doc_count(), 1);
    assert!(p.new_mem.calls().iter().any(|c| c == "delete notes.txt"), "{:?}", p.new_mem.calls());
    p.press(K::Esc);
    p.same("back from the documents list");
}
