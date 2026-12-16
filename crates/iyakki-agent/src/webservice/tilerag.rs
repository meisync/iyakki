//! The `rag` domain of the browser tile host (F-SDK-2601): what the RAG tile (`iyakki-app-rag`, the wire is written in its `core_port.rs`) asks of the core,
//! answered over the SDK's `RagPort`: the person's own namespace and the shared one, the deletes by the person's rights, the audit lines, and the model for
//! ask and research. The real port is [`ServicesRag`], the same rules as the shell's `rag_port.rs` over the machine's knowledge base.
//!
//! The SDK port starts a job and hands the answer later. Since F-SDK-2807 a tile starts a job with `index_start`, `search_start` or `research_start` (answered at once)
//! and asks for the finished ones with `answers` on its heartbeat, so a long research run or a slow model never holds the tile: it keeps drawing and taking keys while the
//! job goes on. The older blocking calls (`index`, `search`, `research`) are still served: they start the job and wait for it, up to [`WAIT`] (a model that is slow ends in a
//! sentence, not a hang).

use super::tiledomain::{args, clean, flag, lock, text, TileDomain};
use crate::services::Services;
use iyakki_sec::policy::Policy;
use iyakki_ui_sdk::rag::{Answered, DocRow, HitRow, PassageRow, RagPort, RunView};
use serde_json::{json, Value};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long one call waits for a finished job (a search, an ask, a research run, an index).
pub const WAIT: Duration = Duration::from_secs(300);

fn doc_of(v: &Value) -> DocRow {
    DocRow { ns: text(v, "ns").into(), id: text(v, "id").into(), title: text(v, "title").into(), source: text(v, "source").into(), chunks: v.get("chunks").and_then(Value::as_u64).unwrap_or(0) as usize }
}

fn doc_json(d: &DocRow) -> Value {
    json!({ "ns": d.ns, "id": d.id, "title": d.title, "source": d.source, "chunks": d.chunks })
}

fn hit_json(h: &HitRow) -> Value {
    json!({ "ns": h.ns, "doc_id": h.doc_id, "title": h.title, "source": h.source, "text": h.text, "score": h.score, "bm25": h.bm25, "vector": h.vector })
}

fn passage_json(p: &PassageRow) -> Value {
    json!({ "id": p.id, "collection": p.collection, "source": p.source, "title": p.title, "text": p.text, "score": p.score, "backend": p.backend })
}

fn run_json(r: &RunView) -> Value {
    json!({
        "run_id": r.run_id, "agentic": r.agentic, "summary": r.summary, "searches": r.searches, "citations": r.citations, "stop": r.stop, "lines": r.lines,
        "answer": r.answer, "passages": r.passages.iter().map(passage_json).collect::<Vec<_>>(), "warnings": r.warnings,
    })
}

/// One finished job as the tile's `answers` call hands it over; a failure travels as `failure`, so it is never taken for a refusal of the call.
fn answered_json(a: &Answered) -> Value {
    match a {
        Answered::Indexed(m) => json!({ "kind": "indexed", "message": m }),
        Answered::Search(Ok((answer, hits, warnings))) => json!({ "kind": "search", "answer": answer, "hits": hits.iter().map(hit_json).collect::<Vec<_>>(), "warnings": warnings }),
        Answered::Search(Err(e)) => json!({ "kind": "search", "failure": e }),
        Answered::Research(r) => json!({ "kind": "research", "run": run_json(r) }),
    }
}

fn error(e: String) -> String {
    json!({ "error": e }).to_string()
}

/// The most passages `passages` hands over (the chat tile attaches at most this many to one message).
const PASSAGES_MAX: usize = 4;

/// Wait for the one answer a started job gives.
fn wait_for(port: &mut dyn RagPort, wait: Duration) -> Result<Answered, String> {
    let start = Instant::now();
    loop {
        if let Some(a) = port.answers().into_iter().next() {
            return Ok(a);
        }
        if start.elapsed() > wait {
            return Err("The search took too long and was given up.".into());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Run one call of the tile on a port; the text is the JSON `CoreRag` decodes. `wait` is how long a started job may take.
pub fn call_on(port: &mut dyn RagPort, wait: Duration, audit: &dyn Fn(&str, &str), method: &str, json: &str) -> Result<String, String> {
    let a = args(json)?;
    Ok(match method {
        "docs_folders" => json!({ "folders": port.docs_folders() }).to_string(),
        "external_backends" => json!({ "n": port.external_backends() }).to_string(),
        "can_delete" => json!({ "yes": port.can_delete(&doc_of(&a["doc"])) }).to_string(),
        "docs" => json!({ "docs": port.docs().iter().map(doc_json).collect::<Vec<_>>() }).to_string(),
        "delete_doc" => match port.delete_doc(&doc_of(&a["doc"])) {
            Ok(()) => json!({}).to_string(),
            Err(e) => error(e),
        },
        "index" => {
            port.start_index();
            match wait_for(port, wait) {
                Ok(Answered::Indexed(m)) => json!({ "message": m }).to_string(),
                Ok(_) => error("the knowledge base answered something else".into()),
                Err(e) => error(e),
            }
        }
        "search" => {
            port.start_search(text(&a, "query"), flag(&a, "ask"));
            match wait_for(port, wait) {
                Ok(Answered::Search(Ok((answer, hits, warnings)))) => json!({ "answer": answer, "hits": hits.iter().map(hit_json).collect::<Vec<_>>(), "warnings": warnings }).to_string(),
                Ok(Answered::Search(Err(e))) => error(e),
                Ok(_) => error("the knowledge base answered something else".into()),
                Err(e) => error(e),
            }
        }
        // F-SDK-3504: the narrow door of the CHAT tile (`rag.passages` in its manifest, nothing else of `rag`): the best passages of the person's own and shared
        // documents for a question, as source and text. No model is asked, nothing is scored or named, and the audit line never carries the question. An empty
        // question searches nothing and says yes: it is how the tile learns that the door is there (a host without it refuses the call).
        "passages" => {
            let q = text(&a, "question").trim().to_string();
            if q.is_empty() {
                return Ok(json!({ "passages": [] }).to_string());
            }
            port.start_search(&q, false);
            match wait_for(port, wait) {
                Ok(Answered::Search(Ok((_, hits, _)))) => {
                    audit("rag.passages", "found");
                    json!({ "passages": hits.iter().take(PASSAGES_MAX).map(|h| json!({ "source": h.source, "text": h.text })).collect::<Vec<_>>() }).to_string()
                }
                Ok(Answered::Search(Err(e))) => error(e),
                Ok(_) => error("the knowledge base answered something else".into()),
                Err(e) => error(e),
            }
        }
        "research" => {
            port.start_research(text(&a, "query"));
            match wait_for(port, wait) {
                Ok(Answered::Research(r)) => json!({ "run": run_json(&r) }).to_string(),
                Ok(Answered::Search(Err(e))) => error(e),
                Ok(_) => error("the knowledge base answered something else".into()),
                Err(e) => error(e),
            }
        }
        // the jobs that do not hold the tile (F-SDK-2807): started at once, handed over when they are finished
        "index_start" => {
            port.start_index();
            json!({}).to_string()
        }
        "search_start" => {
            port.start_search(text(&a, "query"), flag(&a, "ask"));
            json!({}).to_string()
        }
        "research_start" => {
            port.start_research(text(&a, "query"));
            json!({}).to_string()
        }
        "answers" => json!({ "answers": port.answers().iter().map(answered_json).collect::<Vec<_>>() }).to_string(),
        "runs" => json!({ "runs": port.runs().iter().map(run_json).collect::<Vec<_>>() }).to_string(),
        "copy" => {
            port.copy(text(&a, "text"));
            json!({}).to_string()
        }
        "audit" => {
            audit(&clean(text(&a, "action")), &clean(text(&a, "subject")));
            json!({}).to_string()
        }
        _ => return Err("unknown method".into()),
    })
}

/// One person's RAG domain over a port.
pub struct RagDomain {
    port: Mutex<Box<dyn RagPort + Send>>,
    wait: Duration,
}

impl RagDomain {
    pub fn new(port: Box<dyn RagPort + Send>) -> RagDomain {
        RagDomain { port: Mutex::new(port), wait: WAIT }
    }
}

impl TileDomain for RagDomain {
    fn call(&self, method: &str, json: &str, audit: &dyn Fn(&str, &str)) -> Result<String, String> {
        call_on(&mut **lock(&self.port), self.wait, audit, method, json)
    }
}

// ---- the real port ----

/// The knowledge base of the machine for one person, with their documents folder, the settings, the model and the audit line. The rules are the shell's
/// `rag_port.rs` and `rag_sdk.rs`; a search or a research run goes on a thread of its own and its answer is handed over once.
pub struct ServicesRag {
    pub svc: Arc<Services>,
    pub user: String,
    pub policy: Policy,
    pub chat: Arc<dyn crate::chat::ChatBackend>,
    pub audit: Arc<dyn Fn(&str, &str) + Send + Sync>,
    pub docs_dir: std::path::PathBuf,
    indexing: Vec<Receiver<String>>,
    searching: Vec<Receiver<Result<(Option<String>, Vec<HitRow>, Vec<String>), String>>>,
    researching: Vec<Receiver<RunView>>,
}

impl ServicesRag {
    pub fn new(svc: Arc<Services>, user: &str, policy: Policy, chat: Arc<dyn crate::chat::ChatBackend>, audit: Arc<dyn Fn(&str, &str) + Send + Sync>) -> ServicesRag {
        ServicesRag::with_ai_conf(svc, user, policy, chat, audit, AI_CONF)
    }

    /// The same over another machine configuration file (a test): the documents folder is the file's `rag.docs` (F-SDK-2803).
    pub fn with_ai_conf(svc: Arc<Services>, user: &str, policy: Policy, chat: Arc<dyn crate::chat::ChatBackend>, audit: Arc<dyn Fn(&str, &str) + Send + Sync>, ai_conf: &str) -> ServicesRag {
        let docs_dir = docs_dir_of(svc.dir(), std::fs::read_to_string(ai_conf).ok().as_deref());
        ServicesRag { svc, user: user.to_string(), policy, chat, audit, docs_dir, indexing: vec![], searching: vec![], researching: vec![] }
    }

    fn namespaces(&self) -> Vec<String> {
        vec![format!("user/{}", self.user), "shared".to_string()]
    }

    fn base(&self, ns: &str) -> std::path::PathBuf {
        self.docs_dir.join(if ns == "shared" { "shared" } else { self.user.as_str() })
    }
}

/// The machine's AI configuration (`rag.docs`, the folder of the documents, and the chat defaults).
pub const AI_CONF: &str = "/etc/iyakki/ai.conf";

/// The folder the documents are read from: the `rag.docs` of the machine's AI configuration when it names one (the shell reads the same line), else `<data dir>/docs`.
/// A configuration that does not read (a wrong line) is no configuration, as in the shell, which then uses the default folder of the configuration.
pub fn docs_dir_of(data_dir: &std::path::Path, ai_conf: Option<&str>) -> std::path::PathBuf {
    let named = ai_conf.is_some_and(|t| t.lines().any(|l| l.split('#').next().unwrap_or("").trim().split_once('=').is_some_and(|(k, v)| k.trim() == "rag.docs" && !v.trim().is_empty())));
    match ai_conf.and_then(|t| iyakki_shared::aiconfig::AiConfig::parse(t).ok()) {
        Some(c) if named => std::path::PathBuf::from(c.rag_docs),
        _ => data_dir.join("docs"),
    }
}

fn run_view(l: &iyakki_shared::agenticrag::Ledger) -> RunView {
    use iyakki_shared::agenticrag::Mode;
    RunView {
        run_id: l.run_id.clone(),
        agentic: l.mode == Mode::Agentic,
        summary: l.summary_line(),
        searches: l.searches,
        citations: l.citations.len(),
        stop: l.stop.text().to_string(),
        lines: l.lines(),
        answer: l.answer.clone(),
        passages: l.passages.iter().map(|p| PassageRow { id: p.id.clone(), collection: p.collection.clone(), source: p.source.clone(), title: p.title.clone(), text: p.text.clone(), score: p.score, backend: p.backend.clone() }).collect(),
        warnings: l.warnings.clone(),
    }
}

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

impl RagPort for ServicesRag {
    fn docs_folders(&mut self) -> String {
        format!("{}/{}  and  {}/shared", self.docs_dir.display(), self.user, self.docs_dir.display())
    }

    fn external_backends(&mut self) -> usize {
        self.svc.settings.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get().external_rag.iter().filter(|e| e.enabled).count()
    }

    fn start_index(&mut self) {
        let (tx, rx) = channel();
        let (svc, base, user) = (self.svc.clone(), self.docs_dir.clone(), self.user.clone());
        std::thread::spawn(move || {
            let kb = svc.kb.clone();
            let (a1, _) = iyakki_agent_api::KnowledgeBaseApi::ingest_dir(&kb, &format!("user/{user}"), &base.join(&user));
            let (a2, _) = iyakki_agent_api::KnowledgeBaseApi::ingest_dir(&kb, "shared", &base.join("shared"));
            let docs: usize = ["shared".to_string(), format!("user/{user}")].iter().filter_map(|n| iyakki_agent_api::KnowledgeBaseApi::stats(&kb, n)).map(|s| s.docs).sum();
            let _ = tx.send(format!("{docs} documents indexed{}", if a1 + a2 > 0 { format!(" ({} new)", a1 + a2) } else { String::new() }));
        });
        self.indexing.push(rx);
    }

    fn docs(&mut self) -> Vec<DocRow> {
        let mut v = Vec::new();
        for ns in self.namespaces().into_iter().rev() {
            for d in iyakki_agent_api::KnowledgeBaseApi::docs(&self.svc.kb, &ns) {
                v.push(DocRow { ns: ns.clone(), id: d.id, title: d.title, source: d.source, chunks: d.chunks });
            }
        }
        v
    }

    fn can_delete(&mut self, d: &DocRow) -> bool {
        d.ns == format!("user/{}", self.user) || (d.ns == "shared" && self.policy.manage_settings)
    }

    fn delete_doc(&mut self, d: &DocRow) -> Result<(), String> {
        if !self.can_delete(d) {
            return Err("You may not delete that document.".into());
        }
        iyakki_agent_api::KnowledgeBaseApi::remove_document(&self.svc.kb, &d.ns, &d.id).map_err(|e| e.to_string())?;
        // only a plain file inside the documents folder is touched; a file that is already gone is no error
        let base = self.base(&d.ns);
        let file = base.join(&d.source);
        if d.source.is_empty() || d.source.contains("..") || d.source.starts_with('/') {
            (self.audit)("rag.delete.file", &format!("{}: not a plain name", d.source));
        } else if let Err(e) = std::fs::remove_file(&file) {
            if e.kind() != std::io::ErrorKind::NotFound {
                (self.audit)("rag.delete.file", &format!("{}: {e}", d.source));
            }
        }
        (self.audit)("rag.delete", &d.source);
        Ok(())
    }

    fn start_search(&mut self, q: &str, ask: bool) {
        (self.audit)(if ask { "rag.ask" } else { "rag.search" }, &format!("{} chars", q.len()));
        let (tx, rx) = channel();
        let (svc, backend, q, nss) = (self.svc.clone(), self.chat.clone(), q.to_string(), self.namespaces());
        std::thread::spawn(move || {
            let k = svc.settings.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get().rag.top_k;
            let refs: Vec<&str> = nss.iter().map(String::as_str).collect();
            let (hits, warnings) = svc.search(&refs, &q, k);
            if hits.is_empty() {
                let _ = tx.send(Err(if warnings.is_empty() { "No matching passages.".into() } else { format!("No results. {}", warnings.join("; ")) }));
                return;
            }
            let answer = if ask {
                let ps: Vec<iyakki_shared::rag::Passage> = hits.iter().take(k.min(6)).map(iyakki_shared::rag::Passage::from).collect();
                match backend.complete(&iyakki_shared::rag::build_prompt(&q, &ps)) {
                    Ok(a) => Some(a),
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        return;
                    }
                }
            } else {
                None
            };
            let rows = hits.into_iter().map(|h| HitRow { ns: h.ns, doc_id: h.doc_id, title: h.title, source: h.source, text: h.text, score: h.score, bm25: h.bm25, vector: h.vector }).collect();
            let _ = tx.send(Ok((answer, rows, warnings)));
        });
        self.searching.push(rx);
    }

    fn start_research(&mut self, q: &str) {
        (self.audit)("rag.research", &format!("{} chars", q.len()));
        let (tx, rx) = channel();
        let (svc, backend, user, q) = (self.svc.clone(), self.chat.clone(), self.user.clone(), q.to_string());
        std::thread::spawn(move || {
            let k = svc.settings.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get().rag.top_k;
            let l = iyakki_agent_api::ServicesB6::rag_kit(&svc, &user).research(&q, k, Some(backend.as_ref()));
            let _ = tx.send(run_view(&l));
        });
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
        iyakki_agent_api::ServicesB6::rag_kit(&self.svc, &self.user).runs().iter().map(run_view).collect()
    }

    fn copy(&mut self, text: &str) {
        super::tiles::clipboard_put(&self.user, text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::rag::MemRag;

    fn j(r: Result<String, String>) -> Value {
        serde_json::from_str(&r.unwrap()).unwrap()
    }

    const T: Duration = Duration::from_secs(2);

    #[test]
    fn a_job_is_started_at_once_and_handed_over_on_a_later_call_so_a_slow_job_never_holds_the_call() {
        let audit = |_: &str, _: &str| {};
        let mut m = MemRag::demo();
        let started = std::time::Instant::now();
        assert_eq!(call_on(&mut m, Duration::from_millis(1), &audit, "search_start", r#"{"query":"deploy key","ask":true}"#).unwrap(), "{}");
        assert_eq!(call_on(&mut m, Duration::from_millis(1), &audit, "research_start", r#"{"query":"where is the key"}"#).unwrap(), "{}");
        assert_eq!(call_on(&mut m, Duration::from_millis(1), &audit, "index_start", "{}").unwrap(), "{}");
        assert!(started.elapsed() < Duration::from_secs(1), "the starts do not wait for the jobs"); // flaky-ok: a generous upper bound (1 s) on three calls that return at once
        let got = j(call_on(&mut m, Duration::from_millis(1), &audit, "answers", "{}"));
        let kinds: Vec<&str> = got["answers"].as_array().unwrap().iter().map(|a| a["kind"].as_str().unwrap()).collect();
        assert_eq!(kinds.len(), 3, "{got}");
        for k in ["indexed", "search", "research"] {
            assert!(kinds.contains(&k), "{k} in {kinds:?}");
        }
        let search = got["answers"].as_array().unwrap().iter().find(|a| a["kind"] == "search").unwrap();
        assert_eq!(search["answer"], "The deploy key is kept in the vault [1].");
        assert!(j(call_on(&mut m, Duration::from_millis(1), &audit, "answers", "{}"))["answers"].as_array().unwrap().is_empty(), "each job is handed over once");
        m.set_search_error("No matching passages.");
        call_on(&mut m, Duration::from_millis(1), &audit, "search_start", r#"{"query":"nothing","ask":false}"#).unwrap();
        let failed = j(call_on(&mut m, Duration::from_millis(1), &audit, "answers", "{}"));
        assert_eq!((failed["answers"][0]["kind"].as_str(), failed["answers"][0]["failure"].as_str()), (Some("search"), Some("No matching passages.")), "a failure is `failure`, never a refusal of the call");
    }

    #[test]
    fn the_documents_folder_is_the_one_the_machine_configuration_names_and_the_data_folders_docs_when_it_names_none_or_does_not_read() {
        let data = std::path::Path::new("/data");
        assert_eq!(docs_dir_of(data, None), std::path::PathBuf::from("/data/docs"));
        assert_eq!(docs_dir_of(data, Some("")), std::path::PathBuf::from("/data/docs"));
        assert_eq!(docs_dir_of(data, Some("chat.model = llama3\n")), std::path::PathBuf::from("/data/docs"), "a file with no rag.docs line");
        assert_eq!(docs_dir_of(data, Some("# the folder\nchat.model = x\nrag.docs = /srv/papers  # mine\n")), std::path::PathBuf::from("/srv/papers"));
        assert_eq!(docs_dir_of(data, Some("rag.docs =\n")), std::path::PathBuf::from("/data/docs"), "an empty value is no value");
        assert_eq!(docs_dir_of(data, Some("rag.docs = /srv/papers\nnonsense line\n")), std::path::PathBuf::from("/data/docs"), "a file that does not read is no configuration");
    }

    /// test-e 2026-12-10 (F-SDK-2803): the REAL port (real `Services` over a temp data folder, a real configuration file, real documents) indexes the folder
    /// the configuration names and not `<data dir>/docs`; with no configuration the data folder's `docs` is read.
    #[test]
    fn the_real_port_indexes_the_folder_the_configuration_file_names_and_else_the_data_folders_docs() {
        struct NoModel;
        impl crate::chat::ChatBackend for NoModel {
            fn complete(&self, _: &[crate::chat::Message]) -> Result<String, String> {
                Err("no model in this test".into())
            }
        }
        struct Dead;
        impl iyakki_proxy::Upstream for Dead {
            fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
                Err("offline".into())
            }
        }
        let t = crate::testdir::outside_project("iyakki-rag", "conf");
        let data = t.join("svc");
        let svc = Services::open(&data, Arc::new(Dead), Arc::new(Dead)).unwrap();
        let papers = t.join("papers");
        std::fs::create_dir_all(papers.join("alice")).unwrap();
        std::fs::write(papers.join("alice").join("deploy.md"), "# Deploy\n\nThe deploy key is kept in the vault.\n").unwrap();
        std::fs::create_dir_all(data.join("docs").join("alice")).unwrap();
        std::fs::write(data.join("docs").join("alice").join("decoy.md"), "# Decoy\n\nThis one lives in the data folder.\n").unwrap();
        let conf = t.join("ai.conf");
        std::fs::write(&conf, format!("rag.docs = {}\n", papers.display())).unwrap();
        let sources = |port: &mut ServicesRag| {
            port.start_index();
            let said = iyakki_testkit::wait_for_state(Duration::from_secs(60), || match port.answers().into_iter().next() {
                Some(Answered::Indexed(m)) => Ok(m),
                Some(other) => Err(format!("an answer that is not the index: {other:?}")),
                None => Err("not indexed yet".to_string()),
            });
            let mut v: Vec<String> = port.docs().into_iter().map(|d| d.source).collect();
            v.sort();
            (said, v)
        };
        let mut named = ServicesRag::with_ai_conf(svc.clone(), "alice", iyakki_sec::policy::Role::User.template(), Arc::new(NoModel), Arc::new(|_: &str, _: &str| {}), conf.to_str().unwrap());
        assert_eq!(named.docs_dir, papers, "the folder is the one the file names");
        assert!(named.docs_folders().contains(&papers.display().to_string()));
        let (said, v) = sources(&mut named);
        assert_eq!(v, vec!["deploy.md".to_string()], "only the named folder was read: {said}");
        assert!(said.starts_with("1 documents indexed"), "{said}");
        // no configuration file: the data folder's own `docs` is read (and the earlier document stays in the index)
        let mut plain = ServicesRag::with_ai_conf(svc, "alice", iyakki_sec::policy::Role::User.template(), Arc::new(NoModel), Arc::new(|_: &str, _: &str| {}), t.join("no-such.conf").to_str().unwrap());
        assert_eq!(plain.docs_dir, data.join("docs"));
        let (_, v) = sources(&mut plain);
        assert_eq!(v, vec!["decoy.md".to_string(), "deploy.md".to_string()]);
        let _ = std::fs::remove_dir_all(&t);
    }

    /// F-SDK-2807 over the REAL port (real `Services` over a private data folder, a real documents folder, the real index and the real search; only the model
    /// is missing): the index and a search start at once with an empty answer, the tile reads them on later calls (each once), and a search with nothing
    /// found is a `failure` in the answer, never a refused call.
    #[test]
    fn the_real_port_starts_an_index_and_a_search_at_once_and_hands_each_over_once_on_a_later_call() {
        struct NoModel;
        impl crate::chat::ChatBackend for NoModel {
            fn complete(&self, _: &[crate::chat::Message]) -> Result<String, String> {
                Err("no model in this test".into())
            }
        }
        struct Dead;
        impl iyakki_proxy::Upstream for Dead {
            fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
                Err("offline".into())
            }
        }
        let t = crate::testdir::outside_project("iyakki-rag", "jobs");
        let svc = Services::open(&t.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap();
        let papers = t.join("papers");
        std::fs::create_dir_all(papers.join("alice")).unwrap();
        std::fs::write(papers.join("alice").join("deploy.md"), "# Deploy\n\nThe deploy key is kept in the vault.\n").unwrap();
        let conf = t.join("ai.conf");
        std::fs::write(&conf, format!("rag.docs = {}\n", papers.display())).unwrap();
        let port = ServicesRag::with_ai_conf(svc, "alice", iyakki_sec::policy::Role::User.template(), Arc::new(NoModel), Arc::new(|_: &str, _: &str| {}), conf.to_str().unwrap());
        let dom = RagDomain::new(Box::new(port));
        let audit = |_: &str, _: &str| {};
        let call = |m: &str, a: &str| dom.call(m, a, &audit).unwrap();
        assert_eq!(call("index_start", "{}"), "{}", "the start answers at once with nothing");
        let kinds = |v: &serde_json::Value| v["answers"].as_array().unwrap().iter().map(|a| a["kind"].as_str().unwrap_or("").to_string()).collect::<Vec<_>>();
        let first = iyakki_testkit::wait_for_state(Duration::from_secs(60), || {
            let v: serde_json::Value = serde_json::from_str(&call("answers", "{}")).unwrap();
            if kinds(&v).is_empty() { Err("not indexed yet".to_string()) } else { Ok(v) }
        });
        assert_eq!(kinds(&first), ["indexed"], "{first}");
        assert!(first["answers"][0]["message"].as_str().unwrap_or("").starts_with("1 documents indexed"), "{first}");
        let again: serde_json::Value = serde_json::from_str(&call("answers", "{}")).unwrap();
        assert!(again["answers"].as_array().unwrap().is_empty(), "each job is handed over once: {again}");
        // the real index finds the real document; the search runs on its own thread and the answer comes on a later call
        assert_eq!(call("search_start", r#"{"query":"deploy key","ask":false}"#), "{}");
        let found = iyakki_testkit::wait_for_state(Duration::from_secs(60), || {
            let v: serde_json::Value = serde_json::from_str(&call("answers", "{}")).unwrap();
            if kinds(&v).is_empty() { Err("not found yet".to_string()) } else { Ok(v) }
        });
        assert_eq!(kinds(&found), ["search"], "{found}");
        let hits = found["answers"][0]["hits"].as_array().expect("hits");
        assert!(hits.iter().any(|h| h["source"] == "deploy.md"), "{found}");
        // a question with no match is a failure in the answer, not a refusal of the call
        assert_eq!(call("search_start", r#"{"query":"zzzzqqqq","ask":false}"#), "{}");
        let none = iyakki_testkit::wait_for_state(Duration::from_secs(60), || {
            let v: serde_json::Value = serde_json::from_str(&call("answers", "{}")).unwrap();
            if kinds(&v).is_empty() { Err("not answered yet".to_string()) } else { Ok(v) }
        });
        assert_eq!(none["answers"][0]["kind"], "search");
        assert!(none["answers"][0]["failure"].is_string(), "{none}");
        let _ = std::fs::remove_dir_all(&t);
    }

    #[test]
    fn documents_hits_and_the_ask_answer_leave_in_the_wire_the_tile_reads_and_a_delete_by_a_stranger_is_refused() {
        let audit = |_: &str, _: &str| {};
        let mut m = MemRag::demo();
        let docs = j(call_on(&mut m, T, &audit, "docs", "{}"));
        assert_eq!(docs["docs"].as_array().unwrap().len(), 2);
        assert_eq!(docs["docs"][0]["title"], "Operations guide");
        let one = docs["docs"][0].clone();
        let can = j(call_on(&mut m, T, &audit, "can_delete", &json!({ "doc": one }).to_string()));
        assert!(can["yes"].is_boolean());
        let found = j(call_on(&mut m, T, &audit, "search", r#"{"query":"deploy key","ask":true}"#));
        assert_eq!(found["answer"], "The deploy key is kept in the vault [1].");
        assert_eq!(found["hits"][0]["source"], "sample-ops.md");
        assert!((found["hits"][1]["bm25"].as_f64().unwrap() - 1.9).abs() < 1e-4);
        let plain = j(call_on(&mut m, T, &audit, "search", r#"{"query":"deploy key","ask":false}"#));
        assert!(plain.get("hits").is_some());
        assert!(call_on(&mut m, T, &audit, "nope", "{}").is_err());
        assert!(call_on(&mut m, T, &audit, "docs", "not json").is_err());
    }

    #[test]
    fn a_search_that_finds_nothing_says_so_a_research_run_comes_back_whole_and_a_job_that_never_ends_gives_up_in_words() {
        let audit = |_: &str, _: &str| {};
        let mut m = MemRag::demo();
        m.set_search_error("No matching passages.");
        assert_eq!(j(call_on(&mut m, T, &audit, "search", r#"{"query":"nothing","ask":false}"#))["error"], "No matching passages.");
        let run = j(call_on(&mut m, T, &audit, "research", r#"{"query":"where is the deploy key?"}"#));
        assert_eq!(run["run"]["run_id"], "demo1");
        assert_eq!(run["run"]["passages"][0]["backend"], "local");
        assert_eq!(run["run"]["searches"], 2);
        assert!(j(call_on(&mut m, T, &audit, "runs", "{}"))["runs"].is_array());
        // a port that never answers
        struct Silent;
        impl RagPort for Silent {
            fn docs_folders(&mut self) -> String {
                String::new()
            }
            fn external_backends(&mut self) -> usize {
                0
            }
            fn start_index(&mut self) {}
            fn docs(&mut self) -> Vec<DocRow> {
                vec![]
            }
            fn can_delete(&mut self, _: &DocRow) -> bool {
                false
            }
            fn delete_doc(&mut self, _: &DocRow) -> Result<(), String> {
                Err("no".into())
            }
            fn start_search(&mut self, _: &str, _: bool) {}
            fn start_research(&mut self, _: &str) {}
            fn answers(&mut self) -> Vec<Answered> {
                vec![]
            }
            fn runs(&mut self) -> Vec<RunView> {
                vec![]
            }
            fn copy(&mut self, _: &str) {}
        }
        let mut s = Silent;
        let out = j(call_on(&mut s, Duration::from_millis(30), &audit, "search", r#"{"query":"x","ask":true}"#));
        assert!(out["error"].as_str().unwrap().contains("too long"), "{out}");
        assert!(j(call_on(&mut s, Duration::from_millis(30), &audit, "index", "{}"))["error"].is_string());
    }

    // F-SDK-3504: the narrow door the CHAT tile uses for My documents: `passages {question}` answers the best passages as source and text only (at most four, no score, no
    // title, no id), never the answer of a model, and an empty question asks nothing and says yes (the tile's way to learn that the door is there). It writes one audit line that
    // never carries the question. To remove: delete this test, the `passages` arm and the tile's `rag.passages` capability.
    #[test]
    fn passages_hands_the_chat_tile_the_best_four_passages_as_source_and_text_only_and_an_empty_question_asks_nothing() {
        let lines = std::sync::Mutex::new(Vec::<String>::new());
        let audit = |a: &str, s: &str| lines.lock().unwrap().push(format!("{a} {s}"));
        let mut m = MemRag::demo();
        let none = j(call_on(&mut m, T, &audit, "passages", r#"{"question":"  "}"#));
        assert_eq!(none["passages"].as_array().unwrap().len(), 0, "{none}");
        assert!(lines.lock().unwrap().is_empty(), "nothing was searched, nothing is audited");
        let got = j(call_on(&mut m, T, &audit, "passages", r#"{"question":"deploy key"}"#));
        let p = got["passages"].as_array().unwrap();
        assert!(!p.is_empty() && p.len() <= 4, "{got}");
        assert_eq!(p[0]["source"], "sample-ops.md");
        assert!(p[0]["text"].as_str().is_some_and(|t| !t.is_empty()));
        assert!(p[0].get("score").is_none() && p[0].get("bm25").is_none() && p[0].get("doc_id").is_none() && got.get("answer").is_none(), "{got}");
        let said = lines.lock().unwrap().join("|");
        assert_eq!(said, "rag.passages found", "the audit line names the call and says nothing of the question: {said}");
        // no match is a sentence, never an empty success that hides a failure
        m.set_search_error("No matching passages.");
        assert_eq!(j(call_on(&mut m, T, &audit, "passages", r#"{"question":"zzz"}"#))["error"], "No matching passages.");
    }
}
