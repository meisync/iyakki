//! The core-backed RAG port of the WASM tile (row F-SDK-2600): the app's [`RagPort`] over the tile's one door, `call("rag", method, json)`. The host checks the
//! manifest's capability (`rag`) before a call reaches the core; the core reads the person's namespaces, searches, asks the model, runs the research loop and writes
//! the audit lines, so the tile never sees a knowledge base, a model or a file. A host that does not know the domain refuses each call and the port says so in words.
//!
//! The wire, one JSON object each way:
//!
//! * `docs_folders` → `{"folders": "..."}`; `external_backends` → `{"n": 0}`; `can_delete` `{"doc": Doc}` → `{"yes": true}`;
//! * `index` → `{"message": "..."}` (the sentence of the finished job) or `{"error": "..."}`;
//! * `docs` → `{"docs": [Doc]}`, a `Doc` being `{"ns", "id", "title", "source", "chunks"}`; `delete_doc` `{"doc": Doc}` → `{}` or `{"error"}`;
//! * `search` `{"query", "ask"}` → `{"answer"?: "...", "hits": [Hit], "warnings": [".."]}` or `{"error": "..."}`;
//! * `research` `{"query"}` → `{"run": Run}` or `{"error": "..."}`; `runs` → `{"runs": [Run]}`; `copy` `{"text"}` → `{}`.
//!
//! * (F-SDK-2807) the jobs that do not hold the tile: `index_start`, `search_start` `{"query", "ask"}` and `research_start` `{"query"}` answer `{}` at once, and `answers`
//!   → `{"answers": [{"kind": "indexed", "message"} | {"kind": "search", "answer"?, "hits", "warnings"} | {"kind": "search", "failure"} | {"kind": "research", "run"}]}`
//!   hands over what has finished since the last call. The tile asks for them only while a job is out, on its heartbeat, so a research run of minutes never blocks it.
//!   (The blocking calls `index`, `search` and `research` above are still served by the host.)
//!
//! The finished jobs are put in a queue that [`RagPort::answers`] hands the app once.

use iyakki_sdk_tile::kit::Source;
use iyakki_sdk_tile::ports::Shared;
use iyakki_ui_sdk::rag::{Answered, DocRow, HitRow, PassageRow, RagPort, RunView};
use serde_json::{json, Value};

/// The door refused or did not answer.
const UNAVAILABLE: &str = "The core did not answer the RAG call.";

pub struct CoreRag<S: Source> {
    door: Shared<S>,
    queue: Vec<Answered>,
    /// Jobs started and not handed over yet.
    out: usize,
}

impl<S: Source> CoreRag<S> {
    pub fn new(door: Shared<S>) -> CoreRag<S> {
        CoreRag { door, queue: Vec::new(), out: 0 }
    }

    fn call(&mut self, method: &str, args: Value) -> Result<Value, String> {
        let v = self.door.call("rag", method, &args).map_err(|_| UNAVAILABLE.to_string())?;
        match v.get("error").and_then(Value::as_str) {
            Some(e) => Err(e.to_string()),
            None => Ok(v),
        }
    }
}

fn text(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
}

fn num(v: &Value, k: &str) -> f32 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0) as f32
}

fn list(v: &Value, k: &str) -> Vec<Value> {
    v.get(k).and_then(Value::as_array).cloned().unwrap_or_default()
}

fn strings(v: &Value, k: &str) -> Vec<String> {
    list(v, k).iter().filter_map(|s| s.as_str().map(str::to_string)).collect()
}

fn doc_of(v: &Value) -> DocRow {
    DocRow { ns: text(v, "ns"), id: text(v, "id"), title: text(v, "title"), source: text(v, "source"), chunks: v.get("chunks").and_then(Value::as_u64).unwrap_or(0) as usize }
}

fn doc_json(d: &DocRow) -> Value {
    json!({ "ns": d.ns, "id": d.id, "title": d.title, "source": d.source, "chunks": d.chunks })
}

fn hit_of(v: &Value) -> HitRow {
    HitRow { ns: text(v, "ns"), doc_id: text(v, "doc_id"), title: text(v, "title"), source: text(v, "source"), text: text(v, "text"), score: num(v, "score"), bm25: num(v, "bm25"), vector: num(v, "vector") }
}

fn passage_of(v: &Value) -> PassageRow {
    PassageRow { id: text(v, "id"), collection: text(v, "collection"), source: text(v, "source"), title: text(v, "title"), text: text(v, "text"), score: num(v, "score"), backend: text(v, "backend") }
}

fn run_of(v: &Value) -> RunView {
    RunView {
        run_id: text(v, "run_id"),
        agentic: v.get("agentic").and_then(Value::as_bool).unwrap_or(false),
        summary: text(v, "summary"),
        searches: v.get("searches").and_then(Value::as_u64).unwrap_or(0) as usize,
        citations: v.get("citations").and_then(Value::as_u64).unwrap_or(0) as usize,
        stop: text(v, "stop"),
        lines: strings(v, "lines"),
        answer: text(v, "answer"),
        passages: list(v, "passages").iter().map(passage_of).collect(),
        warnings: strings(v, "warnings"),
    }
}

/// One finished job of the `answers` call.
fn answered_of(v: &Value) -> Option<Answered> {
    Some(match text(v, "kind").as_str() {
        "indexed" => Answered::Indexed(text(v, "message")),
        "search" => Answered::Search(match v.get("failure").and_then(Value::as_str) {
            Some(e) => Err(e.to_string()),
            None => Ok((v.get("answer").and_then(Value::as_str).map(str::to_string), list(v, "hits").iter().map(hit_of).collect(), strings(v, "warnings"))),
        }),
        "research" => Answered::Research(run_of(v.get("run").unwrap_or(&Value::Null))),
        _ => return None,
    })
}

impl<S: Source> RagPort for CoreRag<S> {
    fn docs_folders(&mut self) -> String {
        self.call("docs_folders", json!({})).map(|v| text(&v, "folders")).unwrap_or_default()
    }

    fn external_backends(&mut self) -> usize {
        self.call("external_backends", json!({})).ok().and_then(|v| v.get("n").and_then(Value::as_u64)).unwrap_or(0) as usize
    }

    fn start_index(&mut self) {
        match self.call("index_start", json!({})) {
            Ok(_) => self.out += 1,
            Err(e) => self.queue.push(Answered::Indexed(e)),
        }
    }

    fn docs(&mut self) -> Vec<DocRow> {
        self.call("docs", json!({})).map(|v| list(&v, "docs").iter().map(doc_of).collect()).unwrap_or_default()
    }

    fn can_delete(&mut self, doc: &DocRow) -> bool {
        matches!(self.call("can_delete", json!({ "doc": doc_json(doc) })), Ok(v) if v.get("yes").and_then(Value::as_bool) == Some(true))
    }

    fn delete_doc(&mut self, doc: &DocRow) -> Result<(), String> {
        self.call("delete_doc", json!({ "doc": doc_json(doc) })).map(|_| ())
    }

    fn start_search(&mut self, query: &str, ask: bool) {
        match self.call("search_start", json!({ "query": query, "ask": ask })) {
            Ok(_) => self.out += 1,
            Err(e) => self.queue.push(Answered::Search(Err(e))),
        }
    }

    fn start_research(&mut self, query: &str) {
        match self.call("research_start", json!({ "query": query })) {
            Ok(_) => self.out += 1,
            Err(e) => self.queue.push(Answered::Search(Err(e))),
        }
    }

    fn answers(&mut self) -> Vec<Answered> {
        if self.out > 0 {
            match self.call("answers", json!({})) {
                Ok(v) => {
                    for a in list(&v, "answers").iter().filter_map(answered_of) {
                        self.out = self.out.saturating_sub(1);
                        self.queue.push(a);
                    }
                }
                // the door gave up: every job that was out ends in the sentence, so the page never waits for ever
                Err(e) => {
                    for _ in 0..std::mem::take(&mut self.out) {
                        self.queue.push(Answered::Search(Err(e.clone())));
                    }
                }
            }
        }
        std::mem::take(&mut self.queue)
    }

    fn runs(&mut self) -> Vec<RunView> {
        self.call("runs", json!({})).map(|v| list(&v, "runs").iter().map(run_of).collect()).unwrap_or_default()
    }

    fn copy(&mut self, text: &str) {
        let _ = self.call("copy", json!({ "text": text }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// A door that answers from a script and keeps what it was asked.
    struct Script(Rc<RefCell<Vec<String>>>, Box<dyn FnMut(&str, &Value) -> Result<Value, String>>);

    impl Source for Script {
        fn call(&mut self, domain: &str, method: &str, json: &str) -> Result<String, String> {
            self.0.borrow_mut().push(format!("{domain}.{method} {json}"));
            let a: Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
            (self.1)(method, &a).map(|v| v.to_string())
        }
    }

    /// A door whose core answers the jobs the way the host does: `*_start` answers `{}` at once, the finished job is handed over by the next `answers`.
    /// `f` answers the plain questions and the result of each job by its old name (`index`, `search`, `research`).
    fn port(f: fn(&str, &Value) -> Result<Value, String>) -> (CoreRag<Script>, Rc<RefCell<Vec<String>>>) {
        let log = Rc::new(RefCell::new(Vec::new()));
        let finished: Rc<RefCell<Vec<Value>>> = Rc::new(RefCell::new(Vec::new()));
        let g = move |m: &str, a: &Value| -> Result<Value, String> {
            let job = |kind: &str, old: &str| -> Result<Value, String> {
                let done = match f(old, a) {
                    Ok(mut v) => {
                        v["kind"] = json!(kind);
                        v
                    }
                    Err(e) => json!({ "kind": kind, "failure": e }),
                };
                finished.borrow_mut().push(done);
                Ok(json!({}))
            };
            match m {
                "index_start" => job("indexed", "index"),
                "search_start" => job("search", "search"),
                "research_start" => job("research", "research"),
                "answers" => Ok(json!({ "answers": std::mem::take(&mut *finished.borrow_mut()) })),
                other => f(other, a),
            }
        };
        (CoreRag::new(Shared::new(Script(log.clone(), Box::new(g)))), log)
    }

    fn closed() -> CoreRag<Script> {
        CoreRag::new(Shared::new(Script(Rc::new(RefCell::new(Vec::new())), Box::new(|_, _| Err("unknown domain".into())))))
    }

    fn the_core(m: &str, a: &Value) -> Result<Value, String> {
        Ok(match m {
            "docs_folders" => json!({ "folders": "docs/ada and docs/shared" }),
            "external_backends" => json!({ "n": 2 }),
            "index" => json!({ "message": "3 documents indexed" }),
            "docs" => json!({ "docs": [{ "ns": "shared", "id": "d0", "title": "Operations guide", "source": "sample-ops.md", "chunks": 6 }] }),
            "can_delete" => json!({ "yes": a["doc"]["ns"] == "user/ada" }),
            "delete_doc" if a["doc"]["id"] == "d9" => json!({ "error": "disk full" }),
            "search" if a["query"] == "nothing" => return Err("No matching passages.".into()),
            "search" => json!({ "answer": (if a["ask"] == true { json!("Kept in the vault [1].") } else { Value::Null }), "hits": [{ "ns": "shared", "doc_id": "d0", "title": "Operations guide", "source": "sample-ops.md", "text": "the deploy key", "score": 0.5, "bm25": 2.0, "vector": 0.25 }], "warnings": ["backend x was slow"] }),
            "research" => json!({ "run": { "run_id": "r1", "agentic": true, "summary": "Agentic · 2 searches", "searches": 2, "citations": 1, "stop": "enough evidence", "lines": ["Agentic", "Question"], "answer": "In the vault [1].", "passages": [{ "id": "p1", "collection": "shared", "source": "sample-ops.md", "title": "Ops", "text": "t", "score": 0.9, "backend": "local" }], "warnings": [] } }),
            "runs" => json!({ "runs": [{ "run_id": "old", "agentic": false, "summary": "Search", "searches": 1, "citations": 0, "stop": "", "lines": [], "answer": "", "passages": [], "warnings": [] }] }),
            _ => json!({}),
        })
    }

    #[test]
    fn every_request_is_encoded_for_the_core_and_every_answer_is_decoded_into_what_the_app_waits_for() {
        let (mut p, log) = port(the_core);
        assert_eq!((p.docs_folders().as_str(), p.external_backends()), ("docs/ada and docs/shared", 2));
        p.start_index();
        p.start_search("deploy key", true);
        p.start_search("deploy key", false);
        p.start_search("nothing", false);
        p.start_research("where is the key");
        let got = p.answers();
        assert_eq!(got.len(), 5);
        assert_eq!(got[0], Answered::Indexed("3 documents indexed".into()));
        match &got[1] {
            Answered::Search(Ok((Some(a), hits, w))) => {
                assert_eq!((a.as_str(), hits[0].source.as_str(), hits[0].bm25, w[0].as_str()), ("Kept in the vault [1].", "sample-ops.md", 2.0, "backend x was slow"));
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(&got[2], Answered::Search(Ok((None, h, _))) if h.len() == 1));
        assert_eq!(got[3], Answered::Search(Err("No matching passages.".into())));
        match &got[4] {
            Answered::Research(r) => assert_eq!((r.run_id.as_str(), r.searches, r.passages[0].backend.as_str(), r.answer.as_str()), ("r1", 2, "local", "In the vault [1].")),
            other => panic!("{other:?}"),
        }
        assert!(p.answers().is_empty(), "each answer is handed over once");
        assert_eq!(p.runs()[0].run_id, "old");
        let l = log.borrow();
        assert!(l.iter().any(|x| x.contains("rag.search_start") && x.contains("\"ask\":true") && x.contains("deploy key")), "{l:?}");
        assert!(l.iter().any(|x| x.contains("rag.research_start") && x.contains("where is the key")));
        assert!(l.iter().filter(|x| x.contains("rag.answers")).count() == 1, "the finished jobs are asked for once, then nothing is out: {l:?}");
    }

    #[test]
    fn documents_are_listed_deleted_and_refused_in_the_cores_words() {
        let (mut p, _log) = port(the_core);
        let docs = p.docs();
        assert_eq!(docs.len(), 1);
        assert!(!p.can_delete(&docs[0]));
        let mine = DocRow { ns: "user/ada".into(), id: "d1".into(), title: "Notes".into(), source: "notes.txt".into(), chunks: 2 };
        assert!(p.can_delete(&mine));
        assert!(p.delete_doc(&mine).is_ok());
        let full = DocRow { id: "d9".into(), ..mine };
        assert_eq!(p.delete_doc(&full).unwrap_err(), "disk full");
        p.copy("the answer");
    }

    #[test]
    fn a_closed_door_is_said_so_in_words_and_nothing_panics() {
        let mut p = closed();
        assert_eq!(p.docs_folders(), "");
        assert_eq!(p.external_backends(), 0);
        assert!(p.docs().is_empty() && p.runs().is_empty());
        p.start_search("x", false);
        p.start_research("x");
        let got = p.answers();
        assert_eq!(got[0], Answered::Search(Err(UNAVAILABLE.into())));
        assert_eq!(got[1], Answered::Search(Err(UNAVAILABLE.into())));
        assert_eq!(p.delete_doc(&DocRow { ns: String::new(), id: String::new(), title: String::new(), source: String::new(), chunks: 0 }).unwrap_err(), UNAVAILABLE);
    }

    #[test]
    fn a_job_that_is_out_is_asked_for_on_the_heartbeat_only_while_it_is_out_and_a_door_that_gives_up_ends_every_job_in_the_sentence() {
        let (mut p, log) = port(the_core);
        assert!(p.answers().is_empty());
        assert!(!log.borrow().iter().any(|x| x.contains("rag.answers")), "nothing is asked while no job is out");
        p.start_search("deploy key", false);
        p.start_research("where is the key");
        assert!(log.borrow().iter().all(|x| !x.contains("rag.search ") && !x.contains("rag.research ")), "the blocking calls are not used: {:?}", log.borrow());
        assert_eq!(p.answers().len(), 2);
        assert!(p.answers().is_empty());
        assert_eq!(log.borrow().iter().filter(|x| x.contains("rag.answers")).count(), 1);
        // a core that goes away while two jobs are out: each of them ends in the sentence
        let mut gone = CoreRag::new(Shared::new(Script(Rc::new(RefCell::new(Vec::new())), Box::new(|m: &str, _: &Value| if m.ends_with("_start") { Ok(json!({})) } else { Err("the connection closed".into()) }))));
        gone.start_index();
        gone.start_search("x", false);
        let got = gone.answers();
        assert_eq!(got.len(), 2, "{got:?}");
        assert!(got.iter().all(|a| matches!(a, Answered::Search(Err(e)) if e == UNAVAILABLE)));
        assert!(gone.answers().is_empty(), "nothing is out any more");
    }
}
