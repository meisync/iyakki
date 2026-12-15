//! RAG on the UI SDK, the shell's side: the app's `RagPort` over the same real port the usual RAG screen uses (`rag_port.rs`: the knowledge base, the research kit, the
//! model, the settings, the documents folder and the audit log of the signed-in person). The app is the crate `iyakki-app-rag`; the tile that carries it is
//! `sdk_apps::RagTile`, the person's choice under the id `rag` (`display_sdk_apps_set` with app `rag`); the usual screen (`rag.rs` over `iyakki-tile-rag`) stays the
//! default.
//!
//! The older port starts a thread per job and answers on a channel it is handed; this port keeps those channels and gives the app the finished ones when it polls,
//! so the two screens can never disagree about what a search found.

use std::sync::mpsc::{channel, Receiver, TryRecvError};

use iyakki_tile_api::rag::{RagPort as TilePort, RunView, SearchOut};
use iyakki_ui_sdk::rag::{Answered, DocRow, RagPort};

use super::rag_port::CxPort;
use super::AppCx;

pub struct CoreRagPort {
    cx: AppCx,
    indexing: Vec<Receiver<String>>,
    searching: Vec<Receiver<SearchOut>>,
    researching: Vec<Receiver<RunView>>,
}

impl CoreRagPort {
    pub fn new(cx: &AppCx) -> CoreRagPort {
        CoreRagPort { cx: cx.clone(), indexing: Vec::new(), searching: Vec::new(), researching: Vec::new() }
    }
}

/// Take what has arrived on each receiver; one that is empty stays, one whose sender went away is dropped.
fn drain<T>(rxs: &mut Vec<Receiver<T>>, mut give: impl FnMut(T)) {
    rxs.retain(|rx| match rx.try_recv() {
        Ok(v) => {
            give(v);
            false
        }
        Err(TryRecvError::Empty) => true,
        Err(TryRecvError::Disconnected) => false,
    });
}

impl RagPort for CoreRagPort {
    fn docs_folders(&mut self) -> String {
        CxPort(&self.cx).docs_folders()
    }

    fn external_backends(&mut self) -> usize {
        CxPort(&self.cx).external_backends()
    }

    fn start_index(&mut self) {
        let (tx, rx) = channel();
        CxPort(&self.cx).index(tx);
        self.indexing.push(rx);
    }

    fn docs(&mut self) -> Vec<DocRow> {
        CxPort(&self.cx).docs()
    }

    fn can_delete(&mut self, doc: &DocRow) -> bool {
        CxPort(&self.cx).can_delete(doc)
    }

    fn delete_doc(&mut self, doc: &DocRow) -> Result<(), String> {
        CxPort(&self.cx).delete_doc(doc)
    }

    fn start_search(&mut self, query: &str, ask: bool) {
        let (tx, rx) = channel();
        CxPort(&self.cx).search(query, ask, tx);
        self.searching.push(rx);
    }

    fn start_research(&mut self, query: &str) {
        let (tx, rx) = channel();
        CxPort(&self.cx).research(query, tx);
        self.researching.push(rx);
    }

    fn answers(&mut self) -> Vec<Answered> {
        let mut out = Vec::new();
        drain(&mut self.indexing, |m| out.push(Answered::Indexed(m)));
        drain(&mut self.searching, |r| out.push(Answered::Search(r)));
        drain(&mut self.researching, |l| out.push(Answered::Research(l)));
        out
    }

    fn runs(&mut self) -> Vec<RunView> {
        CxPort(&self.cx).runs()
    }

    fn copy(&mut self, text: &str) {
        CxPort(&self.cx).copy(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::sdk_apps::RagTile;
    use crate::apps::App;

    #[test]
    fn the_port_lists_the_documents_and_indexes_the_folders_through_the_real_knowledge_base() {
        let cx = crate::apps::tests::cx_with_admin_store("rag-sdk-port");
        let mut p = CoreRagPort::new(&cx);
        assert!(p.docs_folders().contains("shared"));
        assert_eq!(p.external_backends(), 0);
        p.start_index();
        let wall = std::time::Instant::now();
        let mut got = Vec::new();
        while got.is_empty() && wall.elapsed() < std::time::Duration::from_secs(30) {
            got = p.answers();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(matches!(got.as_slice(), [Answered::Indexed(m)] if m.contains("documents indexed")), "{got:?}");
        assert!(p.docs().iter().all(|d| !d.id.is_empty()));
    }

    #[test]
    fn the_tile_opens_the_rag_app_and_names_it_like_the_usual_screen() {
        let t = RagTile::new();
        assert_eq!((t.title(), t.help().is_empty()), ("RAG", false));
    }
}
