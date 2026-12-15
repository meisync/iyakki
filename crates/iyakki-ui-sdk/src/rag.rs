//! The RAG port: what an SDK app needs to search the person's documents, ask a model a question grounded in what was found, run the bounded research loop and
//! look at the evidence it kept, and nothing else. The app never touches the knowledge base, a model, the documents folder or the audit log (the core rule):
//! it starts a job on the port (`start_index`, `start_search`, `start_research`) and takes the finished ones with [`RagPort::answers`]; a real port runs the
//! jobs on threads of its own (embedding may call a remote model) and writes the audit lines. The document, hit and run shapes are the facade's plain data,
//! shared with the older RAG tile.
//!
//! [`MemRag`] is the in-memory port for tests and the browser preview. Clones share one state: a test keeps a handle, hands the other to the app and decides
//! what the "knowledge base" answers. A job answers at the next `answers()` call, or stays running while `hold` is on; every call is written to `calls()`.

use std::cell::RefCell;
use std::rc::Rc;

pub use iyakki_tile_api::rag::{DocRow, HitRow, PassageRow, RunView, SearchOut};

/// A job that finished.
#[derive(Clone, Debug, PartialEq)]
pub enum Answered {
    /// The documents folders were read: the sentence to show.
    Indexed(String),
    /// A search or a question: the answer (ask mode), the hits and the warnings of the backends, or the sentence to show.
    Search(SearchOut),
    /// A research run.
    Research(RunView),
}

pub trait RagPort {
    /// The folders the documents come from, for the empty page.
    fn docs_folders(&mut self) -> String;
    /// How many external RAG backends Settings has switched on.
    fn external_backends(&mut self) -> usize;
    /// Read the documents folders in the background (unchanged files are skipped); `Answered::Indexed` follows.
    fn start_index(&mut self);
    /// The documents of the person's own namespace and the shared one.
    fn docs(&mut self) -> Vec<DocRow>;
    /// The person may delete the document: their own, or a shared one when they manage the system.
    fn can_delete(&mut self, doc: &DocRow) -> bool;
    /// Remove the document from the index and, when it came from a file in the documents folder, the file; writes the audit line.
    fn delete_doc(&mut self, doc: &DocRow) -> Result<(), String>;
    /// Search (and with `ask` answer from what was found) in the background; `Answered::Search` follows. Writes the audit line.
    fn start_search(&mut self, query: &str, ask: bool);
    /// The bounded research loop (plan, search, grade, rewrite, cite) in the background; `Answered::Research` follows. Writes the audit line.
    fn start_research(&mut self, query: &str);
    /// The jobs that finished since the last call, oldest first.
    fn answers(&mut self) -> Vec<Answered>;
    /// The person's kept runs (also the ones the chat made), newest first.
    fn runs(&mut self) -> Vec<RunView>;
    /// Copy text to the clipboard.
    fn copy(&mut self, text: &str);
}

struct Inner {
    docs: Vec<DocRow>,
    out: Option<SearchOut>,
    run: Option<RunView>,
    kept: Vec<RunView>,
    hold: bool,
    queue: Vec<Answered>,
    held: Vec<Answered>,
    calls: Vec<String>,
    copied: Vec<String>,
    manage: bool,
    externals: usize,
    delete_fails: bool,
    /// Files put in the documents folders from outside the port (`seed_file`): (shared, name, text, indexed). The conformance harness reads them as the folder.
    files: Vec<(bool, String, String, bool)>,
    /// The lines the port wrote to the audit log, as the core does: the action and what it names (a question only by its length).
    audit: Vec<String>,
}

/// An in-memory knowledge base and account.
#[derive(Clone)]
pub struct MemRag(Rc<RefCell<Inner>>);

const ME: &str = "user/ada";

impl MemRag {
    /// A knowledge base with one shared sample document and one of the person's own.
    pub fn demo() -> MemRag {
        let m = MemRag::empty();
        m.add_doc("shared", "Operations guide", "sample-ops.md", 6);
        m.add_doc(ME, "Notes on the deploy", "notes.txt", 2);
        m.set_hits(
            Some("The deploy key is kept in the vault [1]."),
            vec![
                HitRow { ns: "shared".into(), doc_id: "d0".into(), title: "Operations guide".into(), source: "sample-ops.md".into(), text: "The deploy key is kept in the system vault and never in a file.".into(), score: 1.0, bm25: 2.5, vector: 0.5 },
                HitRow { ns: ME.into(), doc_id: "d1".into(), title: "Notes on the deploy".into(), source: "notes.txt".into(), text: "Rotate the deploy key every quarter; ask an administrator.".into(), score: 0.8, bm25: 1.9, vector: 0.4 },
            ],
            vec![],
        );
        m.set_run(RunView {
            run_id: "demo1".into(),
            agentic: true,
            summary: "Agentic · 2 of 12 searches · 1 citation · stopped: enough evidence".into(),
            searches: 2,
            citations: 1,
            stop: "enough evidence".into(),
            lines: vec!["Agentic · 2 of 12 searches".into(), "Question: where is the deploy key?".into(), "Plan".into(), "  1. search the operations guide".into(), "Search 1".into(), "  [1] sample-ops.md  0.92".into(), "Grade: enough evidence".into(), "Answer".into(), "  The deploy key is kept in the vault [1].".into()],
            answer: "The deploy key is kept in the vault [1].".into(),
            passages: vec![PassageRow { id: "shared:sample-ops#0".into(), collection: "shared".into(), source: "sample-ops.md".into(), title: "Operations guide".into(), text: "The deploy key is kept in the system vault and never in a file.".into(), score: 0.92, backend: "local".into() }],
            warnings: vec![],
        });
        m
    }

    pub fn empty() -> MemRag {
        MemRag(Rc::new(RefCell::new(Inner { docs: Vec::new(), out: None, run: None, kept: Vec::new(), hold: false, queue: Vec::new(), held: Vec::new(), calls: Vec::new(), copied: Vec::new(), manage: false, externals: 0, delete_fails: false, files: Vec::new(), audit: Vec::new() })))
    }

    pub fn add_doc(&self, ns: &str, title: &str, source: &str, chunks: usize) {
        let mut i = self.0.borrow_mut();
        let n = i.docs.len();
        i.docs.push(DocRow { ns: ns.into(), id: format!("d{n}"), title: title.into(), source: source.into(), chunks });
    }

    /// What the next search answers: the model's answer (ask mode) and the hits.
    pub fn set_hits(&self, answer: Option<&str>, hits: Vec<HitRow>, warnings: Vec<String>) {
        self.0.borrow_mut().out = Some(Ok((answer.map(str::to_string), hits, warnings)));
    }

    /// The next search fails with this sentence.
    pub fn set_search_error(&self, why: &str) {
        self.0.borrow_mut().out = Some(Err(why.to_string()));
    }

    /// What the next research run answers.
    pub fn set_run(&self, run: RunView) {
        self.0.borrow_mut().run = Some(run);
    }

    /// The runs kept from earlier (what the chat made).
    pub fn set_kept(&self, kept: Vec<RunView>) {
        self.0.borrow_mut().kept = kept;
    }

    /// Keep jobs running until `release`.
    pub fn hold(&self, on: bool) {
        self.0.borrow_mut().hold = on;
    }

    /// Let the held jobs finish.
    pub fn release(&self) {
        let mut i = self.0.borrow_mut();
        let held = std::mem::take(&mut i.held);
        i.queue.extend(held);
    }

    pub fn set_manage(&self, on: bool) {
        self.0.borrow_mut().manage = on;
    }

    pub fn set_externals(&self, n: usize) {
        self.0.borrow_mut().externals = n;
    }

    pub fn set_delete_fails(&self, on: bool) {
        self.0.borrow_mut().delete_fails = on;
    }

    /// Put a file in the person's documents folder (or the shared one) from outside the port, as another program would: the next `start_index` reads it, and a search with no
    /// scripted answer (`set_hits`) finds it by its words. Why: the fake then does what the real knowledge base does for the conformance contract; remove with the contract.
    pub fn seed_file(&self, shared: bool, name: &str, text: &str) {
        self.0.borrow_mut().files.push((shared, name.into(), text.into(), false));
    }

    /// Whether that file is still in the documents folder.
    pub fn file_exists(&self, shared: bool, name: &str) -> bool {
        self.0.borrow().files.iter().any(|f| f.0 == shared && f.1 == name)
    }

    /// The audit lines the port wrote (`action detail`, one per call).
    pub fn audit_text(&self) -> String {
        self.0.borrow().audit.iter().map(|l| format!("{l}\n")).collect()
    }

    pub fn calls(&self) -> Vec<String> {
        self.0.borrow().calls.clone()
    }

    pub fn copied(&self) -> Vec<String> {
        self.0.borrow().copied.clone()
    }

    pub fn doc_count(&self) -> usize {
        self.0.borrow().docs.len()
    }

    /// A search with no scripted answer: the seeded, indexed files that hold a word of the question, the most matching words first.
    fn find_in_files(&self, query: &str) -> SearchOut {
        let words: Vec<String> = query.split_whitespace().map(|w| w.to_lowercase()).collect();
        let i = self.0.borrow();
        let mut found: Vec<(usize, HitRow)> = Vec::new();
        for (shared, name, text, indexed) in &i.files {
            let lower = text.to_lowercase();
            let n = words.iter().filter(|w| lower.contains(w.as_str())).count();
            if *indexed && n > 0 {
                let ns = if *shared { "shared" } else { ME };
                let id = i.docs.iter().find(|d| d.ns == ns && d.source == *name).map(|d| d.id.clone()).unwrap_or_default();
                found.push((n, HitRow { ns: ns.into(), doc_id: id, title: name.clone(), source: name.clone(), text: text.clone(), score: n as f32, bm25: n as f32, vector: 0.0 }));
            }
        }
        found.sort_by_key(|f| std::cmp::Reverse(f.0));
        if found.is_empty() {
            Err("No matching passages.".into())
        } else {
            Ok((None, found.into_iter().map(|f| f.1).collect(), Vec::new()))
        }
    }

    fn finish(&self, a: Answered) {
        let mut i = self.0.borrow_mut();
        if i.hold {
            i.held.push(a);
        } else {
            i.queue.push(a);
        }
    }
}

impl RagPort for MemRag {
    fn docs_folders(&mut self) -> String {
        "docs/ada  and  docs/shared".into()
    }

    fn external_backends(&mut self) -> usize {
        self.0.borrow().externals
    }

    fn start_index(&mut self) {
        self.0.borrow_mut().calls.push("index".into());
        // the files seeded into the folders become documents (an unchanged file is skipped, as the real index does)
        let fresh: Vec<(bool, String)> = self
            .0
            .borrow_mut()
            .files
            .iter_mut()
            .filter(|f| !f.3)
            .map(|f| {
                f.3 = true;
                (f.0, f.1.clone())
            })
            .collect();
        for (shared, name) in fresh {
            self.add_doc(if shared { "shared" } else { ME }, &name, &name, 1);
        }
        let n = self.0.borrow().docs.len();
        self.finish(Answered::Indexed(format!("{n} documents indexed")));
    }

    fn docs(&mut self) -> Vec<DocRow> {
        self.0.borrow().docs.clone()
    }

    fn can_delete(&mut self, d: &DocRow) -> bool {
        let i = self.0.borrow();
        d.ns == ME || (d.ns == "shared" && i.manage)
    }

    fn delete_doc(&mut self, d: &DocRow) -> Result<(), String> {
        let mut i = self.0.borrow_mut();
        if i.delete_fails {
            return Err("disk full".into());
        }
        // the port itself refuses what the person may not delete (as the real one does), not only the button
        if !(d.ns == ME || (d.ns == "shared" && i.manage)) {
            return Err("Only an administrator can delete a shared document.".into());
        }
        i.calls.push(format!("delete {}", d.source));
        i.audit.push(format!("rag.delete {}", d.source));
        i.docs.retain(|x| x.id != d.id);
        let shared = d.ns == "shared";
        i.files.retain(|f| !(f.0 == shared && f.1 == d.source));
        Ok(())
    }

    fn start_search(&mut self, query: &str, ask: bool) {
        self.0.borrow_mut().calls.push(format!("{} {query}", if ask { "ask" } else { "search" }));
        // the audit names the action and the length of the question, never the question
        self.0.borrow_mut().audit.push(format!("{} {} chars", if ask { "rag.ask" } else { "rag.search" }, query.len()));
        let scripted = self.0.borrow().out.clone();
        let out = scripted.unwrap_or_else(|| self.find_in_files(query));
        self.finish(Answered::Search(out));
    }

    fn start_research(&mut self, query: &str) {
        self.0.borrow_mut().calls.push(format!("research {query}"));
        let run = self.0.borrow().run.clone();
        match run {
            Some(r) => self.finish(Answered::Research(r)),
            None => self.finish(Answered::Search(Err("The research loop is not available.".into()))),
        }
    }

    fn answers(&mut self) -> Vec<Answered> {
        std::mem::take(&mut self.0.borrow_mut().queue)
    }

    fn runs(&mut self) -> Vec<RunView> {
        self.0.borrow().kept.clone()
    }

    fn copy(&mut self, text: &str) {
        self.0.borrow_mut().copied.push(text.to_string());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_answers_at_the_next_call_unless_it_is_held() {
        let mut m = MemRag::demo();
        m.start_index();
        assert_eq!(m.answers(), vec![Answered::Indexed("2 documents indexed".into())]);
        m.hold(true);
        m.start_search("deploy key", false);
        assert!(m.answers().is_empty(), "held jobs are still running");
        m.release();
        assert!(matches!(m.answers().as_slice(), [Answered::Search(Ok((Some(_), hits, _)))] if hits.len() == 2));
        assert_eq!(m.calls(), ["index", "search deploy key"]);
    }

    #[test]
    fn only_what_the_person_may_is_deleted() {
        let mut m = MemRag::demo();
        let docs = m.docs();
        let (shared, mine) = (docs[0].clone(), docs[1].clone());
        assert!(shared.is_sample() && !mine.is_sample());
        assert!(!m.can_delete(&shared) && m.can_delete(&mine));
        m.set_manage(true);
        assert!(m.can_delete(&shared));
        m.set_delete_fails(true);
        assert_eq!(m.delete_doc(&mine), Err("disk full".to_string()));
        m.set_delete_fails(false);
        assert!(m.delete_doc(&mine).is_ok());
        assert_eq!(m.doc_count(), 1);
    }
}
