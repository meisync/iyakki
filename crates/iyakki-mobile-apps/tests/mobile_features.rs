//! F-MOB-183..187 (written before the code; red, then green): the phone's FEATURE BROWSER. The computer reads its own feature matrix and serves
//! `features.page` (a filtered page of rows), `features.row` (one row's detail) and `features.act` (run or open one where the core offers a
//! call). Row parsing, filter, paging, wording and the act rules are plain Rust here, over a fake matrix and a fake port.
use iyakki_mobile_apps::features::{
    page_read, parse_matrix, row_read, serve_features, status_words, FeaturePort, MemFeatures, Query, MAX_NOTES, PAGE,
};
use iyakki_mobile_apps::scope::{needed, Scope, ScopeSet};
use iyakki_mobile_apps::wire::Answer;
use iyakki_ui_sdk::work::WorkError;

const MATRIX: &str = "\
# Features

| ID | Feature | Phase | Status | Pri | Impl/Test | Manual | Tests | Notes |
|---|---|---|---|---|---|---|---|---|
| F-MOB-14 | Phone home digest | P5 | partial | P2 | 100/50 | needed | `a::b::c`<br>`d::e::f` | Built on a fake. |
| F-MOB-173 | Resume of upload | P5 | planned | P2 | 0/0 | none | — | PARKED. |
| F-SDK-1 | Buttons | P1 | done | P1 | 100/100 | none | `x::y` | Fine. |
| F-SDK-2 | Menu with a | pipe in the title | P1 | deprecated | P3 | 100/30 | none | `q::r` | Old. |
not a row at all
| F-CORE-9 | Files facet | P1 | partial | P1 | 100/70 | needed | `core::files` | Real on a Mac; the phone browse needs this. |
";

fn mem() -> MemFeatures {
    let mut m = MemFeatures::new(MATRIX);
    m.offer("F-CORE-9", "Open the Files app");
    m
}

fn ask(m: &mut MemFeatures, scopes: ScopeSet, line: &str, audit: &mut Vec<String>) -> Answer {
    Answer::parse(&serve_features(m, scopes, line, &mut |a, d| audit.push(format!("{a} {d}")))).unwrap()
}

#[test]
fn the_matrix_text_is_read_into_rows_and_everything_else_is_skipped() {
    let rows = parse_matrix(MATRIX);
    assert_eq!(rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), vec!["F-MOB-14", "F-MOB-173", "F-SDK-1", "F-SDK-2", "F-CORE-9"]);
    let r = &rows[0];
    assert_eq!((r.title.as_str(), r.status.as_str(), r.implp, r.testp, r.manual.as_str()), ("Phone home digest", "partial", 100, 50, "needed"));
    assert_eq!(r.tests, vec!["a::b::c", "d::e::f"]);
    assert!(rows[1].tests.is_empty(), "the dash means no test named");
    // a stray pipe inside the title does not shift the columns: the status word is found and the title is what lies before the phase
    assert_eq!((rows[3].title.as_str(), rows[3].status.as_str(), rows[3].implp, rows[3].testp), ("Menu with a | pipe in the title", "deprecated", 100, 30));
}

#[test]
fn status_words_say_what_the_numbers_honestly_mean() {
    let rows = parse_matrix(MATRIX);
    assert_eq!(status_words(&rows[0]), "Partly built: code 100, tested 50. Needs a person to try it.");
    assert_eq!(status_words(&rows[1]), "Planned: not built.");
    assert_eq!(status_words(&rows[2]), "Done: code 100, tested 100.");
}

#[test]
fn the_calls_need_the_read_scope_and_acting_needs_the_control_scope() {
    assert_eq!(needed("features.page"), Some(Scope::WorkRead));
    assert_eq!(needed("features.row"), Some(Scope::WorkRead));
    assert_eq!(needed("features.act"), Some(Scope::WorkControl));
}

#[test]
fn a_page_filters_by_status_area_and_words_and_counts_what_matched() {
    let rows = parse_matrix(MATRIX);
    let q = Query { status: "partial".into(), ..Query::default() };
    assert_eq!(q.apply(&rows).iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), vec!["F-MOB-14", "F-CORE-9"]);
    let q = Query { area: "F-MOB".into(), ..Query::default() };
    assert_eq!(q.apply(&rows).len(), 2);
    let q = Query { text: "RESUME".into(), ..Query::default() };
    assert_eq!(q.apply(&rows).iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), vec!["F-MOB-173"]);
    let q = Query { manual_needed: true, ..Query::default() };
    assert_eq!(q.apply(&rows).len(), 2);
    // area is a whole prefix word, not a substring: F-MO does not match F-MOB
    let q = Query { area: "F-MO".into(), ..Query::default() };
    assert!(q.apply(&rows).is_empty());
}

#[test]
fn the_page_call_pages_through_a_long_matrix_with_the_total_and_nothing_twice() {
    let mut text = String::from("| ID | Feature | Phase | Status | Pri | Impl/Test | Manual | Tests | Notes |\n|---|---|---|---|---|---|---|---|---|\n");
    for i in 0..(PAGE * 2 + 5) {
        text.push_str(&format!("| F-X-{i} | Row {i} | P1 | planned | P2 | 0/0 | none | — | n |\n"));
    }
    let mut m = MemFeatures::new(&text);
    let mut audit = Vec::new();
    let s = ScopeSet::phone_default();
    let p0 = page_read(&ask(&mut m, s, "call 1 features.page\t\t\t\t0", &mut audit).result.unwrap());
    assert_eq!((p0.total, p0.offset, p0.rows.len()), (PAGE * 2 + 5, 0, PAGE));
    let p2 = page_read(&ask(&mut m, s, &format!("call 2 features.page\t\t\t\t{}", PAGE * 2), &mut audit).result.unwrap());
    assert_eq!(p2.rows.len(), 5);
    assert_eq!(p2.rows[0].id, format!("F-X-{}", PAGE * 2));
    let past = page_read(&ask(&mut m, s, "call 3 features.page\t\t\t\t99999", &mut audit).result.unwrap());
    assert!(past.rows.is_empty());
    assert!(audit.is_empty(), "reads are not audited: {audit:?}");
}

#[test]
fn a_page_row_carries_the_short_facts_and_a_filter_that_is_not_a_status_is_refused() {
    let mut m = mem();
    let mut audit = Vec::new();
    let p = page_read(&ask(&mut m, ScopeSet::phone_default(), "call 1 features.page\tpartial\t\t\t0", &mut audit).result.unwrap());
    assert_eq!((p.total, p.rows[0].id.as_str(), p.rows[0].status.as_str(), p.rows[0].implp, p.rows[0].testp, p.rows[0].manual.as_str()), (2, "F-MOB-14", "partial", 100, 50, "needed"));
    let e = ask(&mut m, ScopeSet::phone_default(), "call 2 features.page\tshiny\t\t\t0", &mut audit).result.unwrap_err();
    assert_eq!(e.0, "bad_request");
    let e = ask(&mut m, ScopeSet::none(), "call 3 features.page\t\t\t\t0", &mut audit).result.unwrap_err();
    assert_eq!(e.0, "scope");
}

#[test]
fn one_row_gives_its_notes_cut_at_the_bound_its_tests_and_whether_the_core_offers_to_run_it() {
    let mut m = mem();
    let mut audit = Vec::new();
    let r = row_read(&ask(&mut m, ScopeSet::phone_default(), "call 1 features.row\tF-CORE-9", &mut audit).result.unwrap()).unwrap();
    assert_eq!(r.id, "F-CORE-9");
    assert_eq!(r.tests, vec!["core::files"]);
    assert!(r.notes.starts_with("Real on a Mac"));
    assert_eq!(r.action, "Open the Files app");
    assert!(r.words.starts_with("Partly built"));
    let r = row_read(&ask(&mut m, ScopeSet::phone_default(), "call 2 features.row\tF-MOB-14", &mut audit).result.unwrap()).unwrap();
    assert_eq!(r.action, "", "no call offered: the phone shows no button");
    let long = format!("| F-L-1 | Long | P1 | partial | P1 | 100/50 | none | — | {} |\n", "x".repeat(MAX_NOTES * 3));
    let mut m2 = MemFeatures::new(&long);
    let r = row_read(&ask(&mut m2, ScopeSet::phone_default(), "call 3 features.row\tF-L-1", &mut audit).result.unwrap()).unwrap();
    assert!(r.notes.chars().count() <= MAX_NOTES + 1 && r.notes.ends_with('…'), "{}", r.notes.len());
    let e = ask(&mut m, ScopeSet::phone_default(), "call 4 features.row\tF-NOPE-1", &mut audit).result.unwrap_err();
    assert_eq!(e.0, "refused");
    let e = ask(&mut m, ScopeSet::phone_default(), "call 5 features.row\t../x", &mut audit).result.unwrap_err();
    assert_eq!(e.0, "bad_request");
}

#[test]
fn acting_on_a_row_needs_the_control_scope_an_offered_call_and_is_audited_by_the_row_id_only() {
    let mut m = mem();
    let mut audit = Vec::new();
    let e = ask(&mut m, ScopeSet::phone_default(), "call 1 features.act\tF-CORE-9", &mut audit).result.unwrap_err();
    assert_eq!(e.0, "scope");
    assert!(m.acted.is_empty());
    let control = ScopeSet::phone_default().with(Scope::WorkControl);
    let e = ask(&mut m, control, "call 2 features.act\tF-MOB-14", &mut audit).result.unwrap_err();
    assert_eq!(e.0, "refused", "the core offers no call for this row");
    assert!(m.acted.is_empty());
    let a = ask(&mut m, control, "call 3 features.act\tF-CORE-9", &mut audit);
    assert!(a.result.is_ok());
    assert_eq!(m.acted, vec!["F-CORE-9".to_string()]);
    assert!(audit.iter().any(|l| l == "mobile.call features.act F-CORE-9 done"), "{audit:?}");
    m.fail = Some(WorkError::Refused("The person at the computer said no.".into()));
    let e = ask(&mut m, control, "call 4 features.act\tF-CORE-9", &mut audit).result.unwrap_err();
    assert_eq!(e.1, "The person at the computer said no.");
    let _: &mut dyn FeaturePort = &mut m;
}
