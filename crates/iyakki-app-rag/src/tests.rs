//! The behaviour tests of RAG as an SDK app. The tests of the older tile (`iyakki-tile-rag`, `src/tests.rs`) are ported onto `Host` and `MemRag` (the first block,
//! named after theirs). Then what the SDK adds: every control named, inside the pane and 44 high on touch at three sizes and text 1x and 3x on every page, the
//! source rules, golden frames at three sizes and Material skins, and the shared scroll harness over the results, the documents and the evidence page.

use std::path::Path;

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Mods, Phase, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::list::{DisplayList, Op};
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::rag::{HitRow, MemRag, PassageRow, RunView};

use super::*;

const SIZES: [(&str, u32, u32); 3] = [("360x740", 360, 740), ("800x480", 800, 480), ("1280x720", 1280, 720)];

fn hit(source: &str, ns: &str) -> HitRow {
    HitRow { ns: ns.into(), doc_id: "d".into(), title: source.into(), source: source.into(), text: format!("text of {source}"), score: 1.0, bm25: 2.5, vector: 0.5 }
}

fn run(agentic: bool, answer: &str, id: &str) -> RunView {
    RunView {
        run_id: id.into(),
        agentic,
        summary: if agentic { "Agentic · 2 of 12 searches".into() } else { "Plain search · no model".into() },
        searches: 2,
        citations: 1,
        stop: "enough evidence".into(),
        lines: (0..40).map(|i| format!("line {i}")).collect(),
        answer: answer.into(),
        passages: vec![PassageRow { id: "shared:ops#0".into(), collection: "shared".into(), source: "ops.md".into(), title: "ops".into(), text: "the key is in the vault".into(), score: 0.9, backend: "local".into() }],
        warnings: vec!["backend slow".into()],
    }
}

fn host_look(mem: &MemRag, look: Look, w: u32, h: u32) -> Host<RagApp> {
    Host::new(RagApp::new(Box::new(mem.clone())), look, Arrangement::single(w, h), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()))
}

/// A host whose indexing sentence has come in.
fn opened(mem: &MemRag) -> Host<RagApp> {
    let mut h = host_look(mem, Look::default(), 1280, 900);
    h.event(&UiEvent::Tick);
    h
}

fn center_of(l: &DisplayList, name: &str) -> (f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Hit(r, hit) = o { (hit.name == name).then_some((r.x + r.w / 2.0, r.y + r.h / 2.0)) } else { None }).unwrap_or_else(|| panic!("no control named {name}: {:?}", names(l)))
}

fn tap(h: &mut Host<RagApp>, name: &str) {
    let l = h.record();
    let (x, y) = center_of(&l, name);
    h.mouse(x, y, Phase::Down, 0);
    h.mouse(x, y, Phase::Up, 60);
}

fn press(h: &mut Host<RagApp>, k: UiKey) -> Flow {
    h.event(&UiEvent::Key(k))
}

fn ctrl(h: &mut Host<RagApp>, c: char) -> Flow {
    h.event(&UiEvent::KeyMod(UiKey::Char(c), Mods::CTRL))
}

fn typed(h: &mut Host<RagApp>, s: &str) {
    h.event(&UiEvent::Text(s.into()));
}

fn has_text(l: &DisplayList, part: &str) -> bool {
    l.texts().iter().any(|t| t.contains(part))
}

fn has_control(l: &DisplayList, name: &str) -> bool {
    l.a11y().iter().any(|n| n.name == name)
}

fn names(l: &DisplayList) -> Vec<String> {
    l.a11y().into_iter().map(|n| n.name).collect()
}

// ---- the tests of the older tile ----

#[test]
fn opening_indexes_the_folders_and_says_how_many_documents() {
    let mem = MemRag::empty();
    mem.add_doc("shared", "Ops", "ops.md", 2);
    mem.add_doc("user/ada", "Notes", "notes.txt", 2);
    let mut h = host_look(&mem, Look::default(), 1280, 900);
    assert!(h.app.is_waiting(), "indexing runs until its sentence arrives");
    h.event(&UiEvent::Tick);
    assert!(!h.app.is_waiting());
    assert_eq!(h.app.info(), "2 documents indexed");
    assert_eq!(mem.calls(), ["index"]);
    assert_eq!((h.app.title().as_str(), h.app.id()), ("RAG", "rag"));
}

#[test]
fn a_search_shows_the_hits_and_a_tap_copies_the_text() {
    let mem = MemRag::empty();
    mem.set_hits(None, vec![hit("runbook", "shared"), hit("wiki", "ext:corp")], vec!["down: corp".into()]);
    let mut h = opened(&mem);
    typed(&mut h, "deploy key");
    mem.hold(true);
    assert_eq!(press(&mut h, UiKey::Enter), Flow::Stay);
    assert!(h.app.is_waiting(), "the search is running");
    assert!(has_text(&h.record(), "searching…"));
    mem.release();
    h.event(&UiEvent::Tick);
    assert_eq!(mem.calls().last().unwrap(), "search deploy key");
    assert_eq!(h.app.results().len(), 2);
    assert!(h.app.answer().is_none());
    assert_eq!(h.app.warnings(), ["down: corp"]);
    let l = h.record();
    assert!(has_text(&l, "[1] runbook") && has_text(&l, "[2] wiki") && has_text(&l, "corp"), "{:?}", l.texts());
    tap(&mut h, "Passage 2 from wiki");
    assert_eq!(mem.copied(), ["text of wiki"]);
    h.app.copy_hit(9);
    assert_eq!(mem.copied().len(), 1, "a row that is not there copies nothing");
}

#[test]
fn a_question_is_ignored_while_empty_or_while_one_is_still_running() {
    let mem = MemRag::empty();
    mem.set_hits(None, vec![hit("a", "shared")], vec![]);
    let mut h = opened(&mem);
    press(&mut h, UiKey::Enter);
    assert!(mem.calls().iter().all(|c| c == "index"), "an empty box asks nothing");
    typed(&mut h, "one");
    mem.hold(true);
    press(&mut h, UiKey::Enter);
    press(&mut h, UiKey::Enter);
    assert_eq!(mem.calls().iter().filter(|c| c.starts_with("search")).count(), 1, "one at a time");
    assert!(h.app.is_waiting());
    mem.release();
    h.event(&UiEvent::Tick);
    assert!(!h.app.is_waiting() && h.app.results().len() == 1);
}

#[test]
fn ask_mode_without_the_research_loop_shows_the_answer_and_a_failure_in_plain_words() {
    let mem = MemRag::empty();
    mem.set_hits(Some("It is in the vault [1]."), vec![hit("ops", "shared")], vec![]);
    let mut h = opened(&mem);
    ctrl(&mut h, 'g');
    assert!(!h.app.is_agentic());
    press(&mut h, UiKey::Tab);
    assert!(h.app.is_asking());
    typed(&mut h, "where");
    press(&mut h, UiKey::Enter);
    assert_eq!(mem.calls().last().unwrap(), "ask where");
    assert_eq!(h.app.answer(), Some("It is in the vault [1]."));
    assert!(has_text(&h.record(), "It is in the vault [1].") && has_control(&h.record(), "Copy answer"));
    tap(&mut h, "Copy answer");
    assert_eq!(mem.copied(), ["It is in the vault [1]."]);
    mem.set_search_error("The model did not answer.");
    press(&mut h, UiKey::Enter);
    assert!(h.app.results().is_empty() && h.app.answer().is_none());
    assert_eq!(h.app.error(), Some("The model did not answer."));
    assert!(has_control(&h.record(), "Ask"), "the button names the mode");
}

#[test]
fn the_agentic_switch_runs_the_research_loop_and_the_evidence_page_shows_the_run() {
    let mem = MemRag::empty();
    mem.set_run(run(true, "The key is in the vault [1].", "r1"));
    let mut h = opened(&mem);
    assert!(h.app.is_agentic(), "agentic is on by default");
    press(&mut h, UiKey::Tab);
    typed(&mut h, "where is the key");
    mem.hold(true);
    press(&mut h, UiKey::Enter);
    assert!(h.app.is_waiting());
    assert!(has_text(&h.record(), "researching…"));
    mem.release();
    h.event(&UiEvent::Tick);
    assert_eq!(mem.calls().last().unwrap(), "research where is the key");
    assert_eq!(h.app.answer(), Some("The key is in the vault [1]."));
    assert_eq!(h.app.ledger().unwrap().citations, 1);
    assert_eq!(h.app.hit_tags(), ["local · shared:ops#0"]);
    assert_eq!(h.app.results()[0].ns, "shared");
    assert_eq!(h.app.warnings(), ["backend slow"]);
    assert!(has_text(&h.record(), "Agentic · 2 of 12 searches"), "the budget used is always shown");
    // the evidence page
    ctrl(&mut h, 'e');
    assert_eq!(h.app.page(), Page::Evidence);
    let l = h.record();
    for name in ["Back", "Older", "Newer"] {
        assert!(has_control(&l, name), "{name}: {:?}", names(&l));
    }
    assert!(has_text(&l, "Evidence ledger · run 1 of 1") && has_text(&l, "line 1"), "{:?}", l.texts());
    ctrl(&mut h, 'e');
    assert_eq!(h.app.page(), Page::Search);
    // a plain search afterwards forgets the run
    ctrl(&mut h, 'g');
    assert!(!h.app.is_agentic());
    mem.set_hits(None, vec![hit("a", "shared")], vec![]);
    press(&mut h, UiKey::Enter);
    assert!(h.app.ledger().is_none() && h.app.hit_tags().is_empty());
}

#[test]
fn a_plain_run_says_so() {
    let mem = MemRag::empty();
    mem.set_run(run(false, "Plain.", "r9"));
    let mut h = opened(&mem);
    press(&mut h, UiKey::Tab);
    typed(&mut h, "x");
    press(&mut h, UiKey::Enter);
    assert!(!h.app.ledger().unwrap().agentic && h.app.ledger().unwrap().summary.contains("no model"));
    assert!(has_text(&h.record(), "Plain search · no model"));
}

#[test]
fn the_evidence_page_lists_kept_runs_once_and_without_a_run_says_so() {
    let mem = MemRag::empty();
    let mut h = opened(&mem);
    ctrl(&mut h, 'e');
    assert_eq!(h.app.page(), Page::Search);
    assert!(h.app.error().unwrap().contains("No research has been run yet"));
    mem.set_kept(vec![run(true, "kept", "r1"), run(true, "older", "r2")]);
    mem.set_run(run(true, "now", "r1"));
    press(&mut h, UiKey::Tab);
    typed(&mut h, "q");
    press(&mut h, UiKey::Enter);
    ctrl(&mut h, 'e');
    assert_eq!((h.app.run_count(), h.app.run_index()), (2, 0), "the run on screen is not listed twice");
    press(&mut h, UiKey::Right);
    assert_eq!(h.app.run_index(), 1);
    press(&mut h, UiKey::Right);
    assert_eq!(h.app.run_index(), 1, "no run beyond the oldest");
    tap(&mut h, "Newer");
    assert_eq!(h.app.run_index(), 0);
    tap(&mut h, "Back");
    assert_eq!(h.app.page(), Page::Search);
}

#[test]
fn the_documents_list_asks_before_it_deletes_and_only_what_the_person_may() {
    let mem = MemRag::empty();
    mem.add_doc("user/ada", "Notes", "notes.txt", 2);
    mem.add_doc("shared", "Ops", "sample-ops.md", 2);
    let mut h = opened(&mem);
    ctrl(&mut h, 'o');
    assert_eq!(h.app.page(), Page::Documents);
    assert_eq!(h.app.docs().len(), 2);
    assert_eq!(h.app.docs()[0].ns, "shared", "shared first");
    assert!(h.app.docs()[0].is_sample() && !h.app.docs()[1].is_sample());
    assert!(has_text(&h.record(), "SAMPLE · shared · 2 passages"));
    // an ordinary account may not delete a shared document
    press(&mut h, UiKey::Char('d'));
    assert!(h.app.confirming().is_none() && h.app.status().unwrap().0.contains("administrator"));
    press(&mut h, UiKey::Down);
    assert_eq!(h.app.chosen_doc(), 1);
    tap(&mut h, "Delete");
    assert_eq!(h.app.confirming().map(|d| d.title.as_str()), Some("Notes"));
    assert!(has_text(&h.record(), "Delete \u{201c}Notes\u{201d} from your documents?"));
    press(&mut h, UiKey::Char('n'));
    assert!(h.app.confirming().is_none());
    assert_eq!(h.app.docs().len(), 2);
    press(&mut h, UiKey::Char('d'));
    press(&mut h, UiKey::Char('y'));
    assert_eq!(h.app.docs().len(), 1);
    assert!(mem.calls().contains(&"delete notes.txt".to_string()));
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Deleted Notes."));
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.page(), Page::Search);
}

#[test]
fn an_administrator_may_delete_a_shared_document_and_a_failure_is_shown() {
    let mem = MemRag::empty();
    mem.set_manage(true);
    mem.add_doc("shared", "Ops", "ops.md", 2);
    let mut h = opened(&mem);
    ctrl(&mut h, 'o');
    press(&mut h, UiKey::Char('d'));
    assert!(h.app.confirming().is_some());
    press(&mut h, UiKey::Enter);
    assert!(h.app.docs().is_empty());
    assert!(has_text(&h.record(), "No documents yet"));
    mem.add_doc("shared", "Wiki", "wiki.md", 1);
    h.app.load_docs();
    mem.set_delete_fails(true);
    press(&mut h, UiKey::Char('d'));
    press(&mut h, UiKey::Char('y'));
    assert_eq!(h.app.docs().len(), 1, "it stays when the port could not remove it");
    assert_eq!(h.app.status().map(|s| s.0.as_str()), Some("Could not remove it: disk full"));
}

#[test]
fn the_empty_page_names_the_folders_and_the_external_backends_are_counted() {
    let mem = MemRag::empty();
    mem.set_externals(2);
    let mut h = opened(&mem);
    let l = h.record();
    assert!(has_text(&l, "docs/ada  and  docs/shared") && has_text(&l, "2 external backend(s)"), "{:?}", l.texts());
    assert!(has_control(&l, "Documents") && has_control(&l, "Evidence") && has_control(&l, "Agentic: on"));
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Back);
}

// ---- what the SDK adds ----

#[test]
fn the_buttons_do_what_the_keys_do() {
    let mem = MemRag::demo();
    let mut h = opened(&mem);
    tap(&mut h, "Agentic: on");
    assert!(!h.app.is_agentic());
    tap(&mut h, "⇄ Ask");
    assert!(h.app.is_asking());
    typed(&mut h, "deploy key");
    tap(&mut h, "Ask");
    assert_eq!(mem.calls().last().unwrap(), "ask deploy key");
    assert_eq!(h.app.answer(), Some("The deploy key is kept in the vault [1]."));
    tap(&mut h, "Documents");
    assert_eq!(h.app.page(), Page::Documents);
    tap(&mut h, "Back to search");
    assert_eq!(h.app.page(), Page::Search);
}

#[test]
fn id_title_hint_and_help_are_the_apps_own_words() {
    let mut a = RagApp::new(Box::new(MemRag::demo()));
    assert_eq!((a.id(), a.title().as_str()), ("rag", "RAG"));
    assert!(a.hint().contains("Ctrl+O") && a.wants_all_keys() && a.wants_keyboard());
    a.open_documents();
    assert!(a.hint().contains("d delete") && !a.wants_keyboard());
    assert_eq!(a.help().len(), HELP.len());
}

#[test]
fn every_control_is_named_inside_the_pane_and_big_enough_at_every_size_and_text_size_on_every_page() {
    for (_, w, hh) in SIZES {
        for scale in [1.0f32, 3.0] {
            for touch in [false, true] {
                for screen in ["search", "results", "answer", "docs", "confirm", "evidence"] {
                    let mem = MemRag::demo();
                    mem.set_run(run(true, "The key is in the vault [1].", "r1"));
                    let mut h = host_look(&mem, Look::default(), w, hh);
                    h.touch = touch;
                    h.text_scale = scale;
                    h.event(&UiEvent::Tick);
                    match screen {
                        "results" | "answer" => {
                            if screen == "answer" {
                                h.app.ask_mode = true;
                            }
                            h.app.type_query("deploy key");
                            h.app.submit();
                        }
                        "docs" => h.app.open_documents(),
                        "confirm" => {
                            h.app.open_documents();
                            h.app.choose_doc(1);
                            h.app.ask_delete();
                        }
                        "evidence" => {
                            h.app.ask_mode = true;
                            h.app.type_query("q");
                            h.app.submit();
                            h.app.open_evidence();
                        }
                        _ => {}
                    }
                    h.event(&UiEvent::Tick);
                    let l = h.record();
                    for n in l.a11y() {
                        assert!(!n.name.is_empty(), "a control has no name at {screen} {w}x{hh}, text x{scale}");
                        assert!(n.rect.x >= -0.5 && n.rect.y >= -0.5 && n.rect.x + n.rect.w <= w as f32 + 0.5 && n.rect.y + n.rect.h <= hh as f32 + 0.5, "`{}` leaves the pane at {screen} {w}x{hh}, text x{scale}: {:?}", n.name, n.rect);
                        if touch && matches!(n.role, Role::Button | Role::ListItem | Role::Tab) && n.name != "Scroll bar" {
                            assert!(n.rect.h >= 44.0 - 0.5, "`{}` is {} high on touch at {screen} {w}x{hh}, text x{scale}", n.name, n.rect.h);
                        }
                    }
                }
            }
        }
    }
}

// ---- source rules and golden frames ----

#[test]
fn no_styling_numbers_in_the_drawing_code() {
    let code = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs")).unwrap();
    let bad = iyakki_ui_sdk::lint::style_literals(&code);
    assert!(bad.is_empty(), "src/lib.rs has styling numbers; use m.size(TypeRole::..), m.gap(Space::..), m.radius(Radius::..), m.line(Line::..):\n{}", bad.join("\n"));
}

#[test]
fn the_source_keeps_the_sdk_rules_and_the_manifest_names_no_other_iyakki_crate() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let code = std::fs::read_to_string(dir.join("src/lib.rs")).unwrap();
    for bad in ["rgb(", "rgba(", "Color::new(", "std::fs", "std::net", "std::process", "std::thread", "iyakki_uikit", "iyakki_agent", "iyakki_shell", "iyakki_tile", "iyakki_shared", "\"/proc", "\"/sys", "\"/dev"] {
        assert!(!code.contains(bad), "src/lib.rs contains `{bad}`: colours come from cx.colors(), the knowledge base only through a port");
    }
    let m = std::fs::read_to_string(dir.join("Cargo.toml")).unwrap();
    let mut in_deps = false;
    for l in m.lines() {
        if l.starts_with('[') {
            in_deps = l.trim() == "[dependencies]";
        } else if in_deps && l.starts_with("iyakki-") {
            assert!(l.starts_with("iyakki-ui-sdk") || l.starts_with("iyakki-sdk-tile = { path = \"../iyakki-sdk-tile\", optional = true }"), "Cargo.toml [dependencies] has `{l}`");
        }
    }
    let manifest = std::fs::read_to_string(dir.join("app.toml")).unwrap();
    assert!(manifest.contains(&format!("id = \"{ID}\"")) && manifest.contains("ports = [\"rag\"]"));
}

fn golden(dir: &Path, kind: &str, name: &str, got: &str) {
    let file = dir.join(format!("{kind}-{name}.txt"));
    if std::env::var("IYAKKI_GOLDEN_WRITE").is_ok_and(|v| v == "1") {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(&file, got).unwrap();
        return;
    }
    let Ok(want) = std::fs::read_to_string(&file) else {
        // the first run makes the golden file; read it and commit it (a later run compares against it)
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(&file, got).unwrap();
        eprintln!("wrote {}: read it and commit it", file.display());
        return;
    };
    assert_eq!(got, want, "the {kind} {name} frame changed; if you meant it, delete tests/golden and run the tests once, then read the diff");
}

fn screens(look: Look, w: u32, hh: u32) -> Vec<(&'static str, DisplayList)> {
    let mut out = Vec::new();
    let mem = MemRag::demo();
    mem.set_run(run(true, "The key is in the vault [1].", "r1"));
    let mk = |look: &Look| {
        let mut h = host_look(&mem, look.clone(), w, hh);
        h.event(&UiEvent::Tick);
        h
    };
    out.push(("search", mk(&look).record()));
    let mut h = mk(&look);
    h.app.type_query("deploy key");
    h.app.submit();
    h.event(&UiEvent::Tick);
    out.push(("results", h.record()));
    let mut h = mk(&look);
    h.app.ask_mode = true;
    h.app.type_query("where is the key");
    h.app.submit();
    h.event(&UiEvent::Tick);
    out.push(("research", h.record()));
    h.app.open_evidence();
    out.push(("evidence", h.record()));
    let mut h = mk(&look);
    h.app.open_documents();
    out.push(("documents", h.record()));
    h.app.choose_doc(1);
    h.app.ask_delete();
    out.push(("confirm", h.record()));
    out
}

#[test]
fn the_frames_match_their_golden_files() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for (name, w, hh) in SIZES {
        for (kind, l) in screens(Look::default(), w, hh) {
            golden(&dir, kind, name, &l.to_text());
        }
    }
}

#[test]
fn the_material_skins_draw_the_same_screens_from_their_own_tokens() {
    use iyakki_ui_sdk::skins::{shipped, MATERIAL_FLAVOURS};
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden");
    for key_name in ["material-light", "material-dark"] {
        assert!(MATERIAL_FLAVOURS.contains(&key_name));
        let look = shipped().into_iter().find(|(k, _)| k == key_name).unwrap().1.unwrap_or_else(|p| panic!("{p:?}")).look;
        let got = screens(look, 800, 480);
        let classic = screens(Look::default(), 800, 480);
        for ((kind, f), (_, c)) in got.iter().zip(classic.iter()) {
            if *kind == "results" || *kind == "confirm" {
                golden(&dir, &format!("{kind}-{key_name}"), "800x480", &f.to_text());
            }
            assert_ne!(c.to_text(), f.to_text(), "{key_name} {kind}: the skin changes how the page is drawn");
        }
    }
}

// ---- the shared scroll harness (F-SDK-870): many results, many documents and a long ledger on a short pane

#[test]
fn many_results_scroll_by_wheel_trackpad_and_a_finger() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemRag::empty();
    mem.set_hits(Some("An answer."), (0..40).map(|i| hit(&format!("doc{i}.md"), "shared")).collect(), vec![]);
    let mut h = host_look(&mem, Look::default(), 800, 400);
    h.event(&UiEvent::Tick);
    h.app.type_query("many");
    h.app.submit();
    h.event(&UiEvent::Tick);
    let l = h.record();
    let s = check(&mut h, &Probe::new("the results", iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.7, l.width, l.height * 0.25))).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

#[test]
fn many_documents_scroll_by_wheel_trackpad_keys_and_a_finger() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemRag::empty();
    for i in 0..60 {
        mem.add_doc("shared", &format!("Document {i:02}"), &format!("d{i}.md"), 3);
    }
    let mut h = host_look(&mem, Look::default(), 800, 400);
    h.event(&UiEvent::Tick);
    h.app.open_documents();
    let l = h.record();
    let s = check(&mut h, &Probe::new("the documents", iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.6, l.width, l.height * 0.35)).with_keys()).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

#[test]
fn a_long_ledger_scrolls_by_wheel_and_trackpad() {
    use iyakki_ui_sdk::scrolltest::{check, Probe};
    let mem = MemRag::empty();
    mem.set_run(run(true, "a", "r1"));
    let mut h = host_look(&mem, Look::default(), 800, 400);
    h.event(&UiEvent::Tick);
    press(&mut h, UiKey::Tab);
    h.app.type_query("q");
    h.app.submit();
    h.event(&UiEvent::Tick);
    h.app.open_evidence();
    let l = h.record();
    let s = check(&mut h, &Probe::new("the ledger", iyakki_ui_sdk::geom::Rect::new(0.0, l.height * 0.6, l.width, l.height * 0.35))).unwrap_or_else(|e| panic!("{e}"));
    assert!(s.steps_to_end > 1, "{s:?}");
}

// ---- selecting part of the answer with the pointer (F-SDK-1001)

use iyakki_ui_sdk::event::Gesture;

const ANSWER: &str = "It is in the vault under the key [1].";

/// An app with a plain answer on the screen, and where the answer's line was drawn: (x, y, character width).
fn with_answer(touch: bool) -> (MemRag, Host<RagApp>, (f32, f32, f32)) {
    let mem = MemRag::empty();
    mem.set_hits(Some(ANSWER), vec![hit("ops", "shared")], vec![]);
    let mut h = opened(&mem);
    h.touch = touch;
    ctrl(&mut h, 'g');
    press(&mut h, UiKey::Tab);
    typed(&mut h, "where");
    press(&mut h, UiKey::Enter);
    let l = h.record();
    let at = l.ops.iter().find_map(|o| if let Op::Text { x, y, size, text, .. } = o { (text == ANSWER).then_some((*x, *y, *size)) } else { None }).expect("the answer is drawn as one line at this width");
    (mem, h, (at.0, at.1 + at.2 / 2.0, at.2 * 0.55))
}

#[test]
fn a_mouse_drag_selects_part_of_the_answer_ctrl_c_copies_that_part_and_esc_clears_it() {
    let (mem, mut h, (x, y, cw)) = with_answer(false);
    let before = h.record().to_text();
    h.event(&UiEvent::Gesture(Gesture::DragStart { x: x + 6.0 * cw + 1.0, y }));
    h.event(&UiEvent::Gesture(Gesture::DragEnd { dx: 12.0 * cw, dy: 0.0 }));
    let lit = h.record().to_text();
    assert_ne!(before, lit, "the selected part is drawn lit");
    h.event(&UiEvent::KeyMod(UiKey::Char('c'), Mods::CTRL));
    assert_eq!(mem.copied(), ["in the vault"]);
    assert!(has_text(&h.record(), "Copied 12 characters of the answer."));
    press(&mut h, UiKey::Esc);
    assert_eq!(h.app.page(), Page::Search, "Esc cleared the selection first");
    tap(&mut h, "Dismiss message");
    assert_eq!(h.record().to_text(), before, "with nothing selected the frame is as it was");
    // the whole answer is still copied by its button
    tap(&mut h, "Copy answer");
    assert_eq!(mem.copied().last().map(String::as_str), Some(ANSWER));
}

#[test]
fn a_long_press_on_a_touch_screen_selects_a_word_and_a_finger_drag_still_scrolls() {
    let (mem, mut h, (x, y, cw)) = with_answer(true);
    // a finger drag is not a selection
    h.event(&UiEvent::Gesture(Gesture::DragStart { x: x + 6.0 * cw, y }));
    h.event(&UiEvent::Gesture(Gesture::DragEnd { dx: 12.0 * cw, dy: 0.0 }));
    h.event(&UiEvent::KeyMod(UiKey::Char('c'), Mods::CTRL));
    assert!(mem.copied().is_empty(), "nothing was selected by a finger drag");
    h.event(&UiEvent::Gesture(Gesture::LongPress { x: x + 13.0 * cw, y }));
    h.event(&UiEvent::KeyMod(UiKey::Char('c'), Mods::CTRL));
    assert_eq!(mem.copied(), ["vault"]);
}

#[test]
fn ctrl_a_stays_the_question_boxs_and_a_drag_outside_the_answer_selects_nothing() {
    let (mem, mut h, (x, _, cw)) = with_answer(false);
    h.event(&UiEvent::KeyMod(UiKey::Char('a'), Mods::CTRL));
    h.event(&UiEvent::KeyMod(UiKey::Char('c'), Mods::CTRL));
    assert_eq!(mem.copied(), ["where"], "Ctrl+A selected the question's text, not the answer");
    h.event(&UiEvent::Gesture(Gesture::DragStart { x: x + 2.0 * cw, y: 1.0 }));
    h.event(&UiEvent::Gesture(Gesture::DragEnd { dx: 5.0 * cw, dy: 0.0 }));
    assert!(!has_text(&h.record(), "Copied"), "a drag outside the answer selected nothing of it");
}

// ---- the WASM tile starts without asking (F-SDK-2600)

#[test]
fn a_deferred_app_asks_nothing_while_it_is_made_and_reads_the_folders_at_its_first_heartbeat() {
    let mem = MemRag::demo();
    let app = RagApp::deferred(Box::new(mem.clone()));
    assert!(mem.calls().is_empty(), "nothing is asked while the module is made");
    let mut h = Host::new(app, Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    h.event(&UiEvent::Tick);
    assert_eq!(mem.calls(), ["index"], "the first heartbeat asks, once");
    h.event(&UiEvent::Tick);
    assert_eq!(mem.calls(), ["index"]);
    assert!(h.app.info().contains("indexed"), "the sentence of the finished job is shown");
}


/// F-SDK-7495: the second keyboard-walk key (F6, Ctrl+Tab) reaches every button and tab of the first frame, Shift goes back, Enter uses the one the ring
/// is on and Esc takes it away (that the app is never told the key is the SDK host test `second_walk_tests`).
#[test]
fn the_second_walk_key_reaches_every_button_and_esc_takes_the_ring_away() {
    iyakki_ui_sdk::walktest::assert_second_key_walk(&mut host_look(&MemRag::empty(), Look::default(), 800, 480));
}

// F-SDK-811b: the delete card is kept until its exit has been seen
fn full_motion_host_on_a_document(mem: &MemRag) -> Host<RagApp> {
    mem.add_doc("user/ada", "Notes", "notes.txt", 1);
    let mut h = opened(mem);
    h.set_look(Look { motion: iyakki_ui_sdk::look::Motion::Full, ..Look::default() });
    ctrl(&mut h, 'o');
    press(&mut h, UiKey::Char('d'));
    h.tick(1000);
    let _ = h.record();
    h
}

#[test]
fn a_cancelled_delete_card_fades_out_and_is_dropped_when_closed() {
    let mem = MemRag::empty();
    let mut h = full_motion_host_on_a_document(&mem);
    assert!(h.app.confirming().is_some());
    h.tick(1050);
    press(&mut h, UiKey::Char('n'));
    h.tick(1060);
    assert!(has_text(&h.record(), "from your documents?"), "the card vanished at the answer: no exit was seen");
    h.tick(9000);
    assert!(!has_text(&h.record(), "from your documents?"), "the card stayed after its exit");
    assert!(h.app.confirming().is_none() && h.app.docs().len() == 1);
}

#[test]
fn a_confirmed_delete_runs_at_once_and_the_card_fades_out_after() {
    let mem = MemRag::empty();
    let mut h = full_motion_host_on_a_document(&mem);
    h.tick(1050);
    press(&mut h, UiKey::Char('y'));
    h.tick(1060);
    assert!(mem.calls().contains(&"delete notes.txt".to_string()), "the delete waited for the fade");
    assert!(has_text(&h.record(), "from your documents?"));
    h.tick(9000);
    assert!(!has_text(&h.record(), "from your documents?"));
}

/// F-SDK-811b: with reduced motion there is no exit to wait for: the answered card is gone at the next frame and the delete still runs at once.
#[test]
fn with_reduced_motion_the_answered_delete_card_is_gone_at_once() {
    let mem = MemRag::empty();
    mem.add_doc("user/ada", "Notes", "notes.txt", 1);
    let mut h = opened(&mem);
    h.set_look(Look { motion: iyakki_ui_sdk::look::Motion::Reduced, ..Look::default() });
    ctrl(&mut h, 'o');
    press(&mut h, UiKey::Char('d'));
    h.tick(1000);
    assert!(has_text(&h.record(), "from your documents?"));
    h.tick(1050);
    press(&mut h, UiKey::Char('y'));
    h.tick(1060);
    assert!(mem.calls().contains(&"delete notes.txt".to_string()));
    assert!(!has_text(&h.record(), "from your documents?"), "no exit to see: the card is gone at the next frame");
    assert!(h.app.confirming().is_none());
}
