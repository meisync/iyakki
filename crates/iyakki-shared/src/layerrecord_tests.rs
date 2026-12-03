use super::*;
use serde_json::json;

const GOLDEN: &str = include_str!("../tests/golden/layers-example.json");
const BUILT: u64 = 1_764_547_200;

fn full(short: &str) -> String {
    format!("{short}{}", "0".repeat(33))
}

fn rec(layer: &str, commit: &str, profile: &str) -> LayerRecord {
    LayerRecord {
        layer: layer.to_string(),
        version: "0.1.0-alpha.13".to_string(),
        commit: commit.to_string(),
        commit_full: full(commit),
        tree_clean: true,
        profile: profile.to_string(),
        target: "x86_64-unknown-linux-musl".to_string(),
        built: BUILT,
        host_class: "build-amd".to_string(),
        sha256: "a".repeat(64),
        provides: BTreeMap::new(),
        requires: BTreeMap::new(),
        via: Via::Image,
        previous: None,
        extra: BTreeMap::new(),
    }
}

fn file(layers: Vec<LayerRecord>) -> LayerFile {
    LayerFile { schema: SCHEMA, layers, extra: BTreeMap::new() }
}

#[test]
fn round_trip_keeps_unknown_fields_at_file_and_record_level() {
    let text = r#"{"schema":1,"layers":[{"layer":"base","version":"0.1.0-alpha.13","commit":"1a2b3c4","commit_full":"1a2b3c4000000000000000000000000000000000","tree_clean":true,"profile":"release","target":"x86_64-unknown-linux-musl","built":1764547200,"host_class":"build-amd","sha256":"aa","via":{"kind":"image"},"future_record_field":{"b":2,"a":1}}],"future_top_field":"kept"}"#;
    let parsed = parse(text).expect("a file with unknown fields parses");
    assert_eq!(parsed.extra.get("future_top_field"), Some(&json!("kept")));
    assert_eq!(parsed.layers[0].extra.get("future_record_field"), Some(&json!({"b": 2, "a": 1})));
    let written = write(&parsed);
    let again = parse(&written).expect("the written file parses again");
    assert_eq!(again, parsed, "nothing is lost in a round trip");
    assert!(written.contains("\"future_top_field\": \"kept\""), "the unknown top-level field is written back: {written}");
    assert!(written.contains("\"future_record_field\""), "the unknown record field is written back: {written}");
}

#[test]
fn golden_file_reads_strictly_and_writes_back_byte_for_byte() {
    let parsed = parse(GOLDEN).expect("the golden file reads strictly");
    assert_eq!(parsed.schema, 1);
    assert_eq!(parsed.layers.len(), 3);
    assert_eq!(write(&parsed), GOLDEN, "the writer reproduces the golden file exactly");
}

#[test]
fn higher_major_schema_is_refused_in_words() {
    let err = parse(r#"{"schema":2,"layers":[]}"#).expect_err("schema 2 is refused by this code");
    assert!(err.contains("schema 2"), "names the schema it found: {err}");
    assert!(err.contains("newer"), "says the file is newer than this code reads: {err}");
    assert!(err.contains("not used"), "says what happens to the file: {err}");
}

#[test]
fn lower_schema_is_read() {
    let parsed = parse(r#"{"schema":0,"layers":[]}"#).expect("a lower schema is read");
    assert_eq!(parsed.schema, 0);
    assert!(parsed.layers.is_empty());
}

#[test]
fn missing_schema_is_refused_in_words() {
    let err = parse(r#"{"layers":[]}"#).expect_err("a file with no schema is not read");
    assert!(err.contains("no schema"), "says the schema is missing: {err}");
}

#[test]
fn different_commit_is_named_in_words() {
    let f = file(vec![rec("base", "5d6e7f8", "release"), rec("core", "1a2b3c4", "release"), rec("ui", "5d6e7f8", "release")]);
    assert_eq!(
        mismatches(&f),
        vec!["core is built from commit 1a2b3c4 with profile release; base and ui from commit 5d6e7f8 with profile release".to_string()]
    );
}

#[test]
fn different_profile_is_named_in_words() {
    let f = file(vec![rec("base", "5d6e7f8", "release"), rec("core", "5d6e7f8", "device"), rec("ui", "5d6e7f8", "release")]);
    assert_eq!(
        mismatches(&f),
        vec!["core is built from commit 5d6e7f8 with profile device; base and ui from commit 5d6e7f8 with profile release".to_string()]
    );
}

#[test]
fn commit_and_profile_together_name_both_groups() {
    let f = file(vec![rec("base", "5d6e7f8", "release"), rec("core", "1a2b3c4", "device"), rec("ui", "5d6e7f8", "release")]);
    assert_eq!(
        mismatches(&f),
        vec!["core is built from commit 1a2b3c4 with profile device; base and ui from commit 5d6e7f8 with profile release".to_string()]
    );
}

#[test]
fn unmet_requires_names_the_provider_and_its_version() {
    let mut base = rec("base", "5d6e7f8", "release");
    base.provides.insert("core_contract".into(), Ver::parse("0.2").unwrap());
    let mut ui = rec("ui", "5d6e7f8", "release");
    ui.requires.insert("core_contract".into(), Range::parse("0.3..0.3").unwrap());
    let f = file(vec![base, ui]);
    assert_eq!(mismatches(&f), vec!["ui requires core_contract 0.3..0.3 but base provides 0.2".to_string()]);
}

#[test]
fn a_requirement_nobody_provides_is_named() {
    let mut ui = rec("ui", "5d6e7f8", "release");
    ui.requires.insert("core_contract".into(), Range::parse("0.3..0.3").unwrap());
    let f = file(vec![rec("base", "5d6e7f8", "release"), ui]);
    assert_eq!(mismatches(&f), vec!["ui requires core_contract 0.3..0.3 but nothing provides core_contract".to_string()]);
}

#[test]
fn a_met_requirement_and_a_clean_build_say_nothing() {
    let mut core = rec("core", "5d6e7f8", "release");
    core.provides.insert("core_contract".into(), Ver::parse("0.3").unwrap());
    core.provides.insert("tile_abi".into(), Ver::parse("2.1").unwrap());
    let mut ui = rec("ui", "5d6e7f8", "release");
    ui.requires.insert("core_contract".into(), Range::parse("0.3..0.3").unwrap());
    ui.requires.insert("tile_abi".into(), Range::parse("2..").unwrap());
    let f = file(vec![rec("base", "5d6e7f8", "release"), core, ui]);
    assert_eq!(mismatches(&f), Vec::<String>::new(), "a fitting set with one commit and profile is clean");
}

#[test]
fn describe_gives_one_line_per_layer() {
    let mut patched = rec("ui", "5d6e7f8", "release");
    patched.via = Via::Patch { name: "fix-tile".into() };
    let f = file(vec![rec("base", "5d6e7f8", "release"), rec("core", "1a2b3c4", "device"), patched]);
    let now = BUILT + 3 * 3600 + 5;
    assert_eq!(
        describe(&f, now),
        vec![
            "base 0.1.0-alpha.13 5d6e7f8 release age 3 h via image".to_string(),
            "core 0.1.0-alpha.13 1a2b3c4 device age 3 h via image".to_string(),
            "ui 0.1.0-alpha.13 5d6e7f8 release age 3 h via patch fix-tile".to_string(),
        ]
    );
}

#[test]
fn describe_marks_a_dirty_tree_and_young_ages_in_minutes() {
    let mut core = rec("core", "1a2b3c4", "device");
    core.tree_clean = false;
    let f = file(vec![core]);
    assert_eq!(describe(&f, BUILT + 90), vec!["core 0.1.0-alpha.13 1a2b3c4 device age 1 min via image (tree dirty)".to_string()]);
}

#[test]
fn output_is_deterministic_and_ends_with_a_newline() {
    let mut a = rec("core", "1a2b3c4", "device");
    a.provides.insert("core_contract".into(), Ver::parse("0.2").unwrap());
    a.provides.insert("client_protocol".into(), Ver::parse("1").unwrap());
    let f = file(vec![a]);
    let once = write(&f);
    assert_eq!(once, write(&f), "the same record gives the same bytes");
    assert!(once.ends_with("}\n"), "a trailing newline: {once:?}");
    let client = once.find("client_protocol").expect("present");
    let contract = once.find("core_contract").expect("present");
    assert!(client < contract, "map keys are written in sorted order");
}

#[test]
fn versions_compare_by_number_not_text() {
    assert!(Ver::parse("0.10").unwrap() > Ver::parse("0.9").unwrap());
    assert_eq!(Ver::parse("1").unwrap(), Ver::parse("1.0").unwrap());
    assert!(Ver::parse("").is_err());
    assert!(Ver::parse("0.x").is_err());
}

#[test]
fn open_ended_range_contains_what_it_should() {
    let r = Range::parse("2..").unwrap();
    assert!(r.contains(&Ver::parse("2").unwrap()));
    assert!(r.contains(&Ver::parse("9.1").unwrap()));
    assert!(!r.contains(&Ver::parse("1.9").unwrap()));
    assert!(Range::parse("3..2").is_err(), "an empty range is refused");
    assert!(Range::parse("3").is_err(), "a range needs ..");
}
