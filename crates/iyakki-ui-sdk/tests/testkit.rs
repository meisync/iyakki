//! The step-file runner (F-SDK-9999k): a JSON step file drives an SDK app through the `Host`, with no Rust per app. Written first (TDD-RULE).

#[path = "../../../docs/sdk/recipes/list_selection.rs"]
mod list_selection;

use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::testkit::{run_steps, MemOut, StepOut};
use list_selection::ListApp;

fn host() -> Host<ListApp> {
    Host::new(ListApp::new(&["Alpha", "Beta", "Gamma"]), Look::default(), Arrangement::single(360, 740), Box::new(MemDock::knowing(&["list-demo"])), Box::new(MemWallpaper::default()))
}

fn run(steps: &str) -> iyakki_ui_sdk::testkit::Report {
    run_steps(&mut host(), steps, &mut MemOut::default())
}

#[test]
fn a_tap_and_the_expectations_pass() {
    let r = run(r#"{"steps":[{"expect-control":"Beta"},{"tap":"Beta"},{"expect-text":"Gamma"},{"expect-no-text":"Delta"}]}"#);
    assert!(r.passed(), "{}", r.render());
    assert_eq!(r.results.len(), 4);
}

#[test]
fn a_failed_expectation_is_a_numbered_fail_and_the_run_is_not_passed() {
    let r = run(r#"[{"expect-text":"Alpha"},{"expect-text":"Delta"},{"expect-control":"Nope"},{"expect-no-text":"Alpha"}]"#);
    assert!(!r.passed());
    let t = r.render();
    assert!(t.contains("1. PASS expect-text Alpha"), "{t}");
    assert!(t.contains("2. FAIL expect-text Delta"), "{t}");
    assert!(t.contains("3. FAIL expect-control Nope"), "{t}");
    assert!(t.contains("4. FAIL expect-no-text Alpha"), "{t}");
    assert!(t.contains("3 of 4 steps FAILED") || t.contains("FAIL: 3 of 4"), "{t}");
}

#[test]
fn a_step_that_does_not_exist_or_a_control_that_is_missing_fails_by_name() {
    let r = run(r#"[{"tap":"Nowhere"},{"dance":"now"},{"resize":[1]}]"#);
    let t = r.render();
    assert!(t.contains("1. FAIL tap Nowhere"), "{t}");
    assert!(t.contains("unknown step `dance`"), "{t}");
    assert!(t.contains("3. FAIL resize"), "{t}");
}

#[test]
fn not_json_is_one_failed_result_not_a_panic() {
    let r = run("{ steps ");
    assert!(!r.passed());
    assert!(r.render().contains("1. FAIL"), "{}", r.render());
}

#[test]
fn keys_resize_text_scale_and_wait_work() {
    let r = run(r#"[{"key":"down"},{"key":"esc"},{"resize":[800,480]},{"text-scale":3},{"wait":200},{"expect-control":"Gamma"}]"#);
    assert!(r.passed(), "{}", r.render());
}

#[test]
fn dump_tree_lists_controls_and_focus_and_screenshot_is_kept() {
    let mut out = MemOut::default();
    let r = run_steps(&mut host(), r#"[{"dump-tree":"t.json"},{"screenshot":"s.png"}]"#, &mut out);
    assert!(r.passed(), "{}", r.render());
    let t = String::from_utf8(out.files["t.json"].clone()).unwrap();
    assert!(t.contains("\"controls\"") && t.contains("\"name\": \"Beta\"") && t.contains("\"focus\""), "{t}");
    assert!(out.files["s.png"].starts_with(&[0x89, b'P', b'N', b'G']), "a PNG");
}

#[test]
fn golden_writes_first_matches_then_fails_on_a_change() {
    let mut out = MemOut::default();
    let a = run_steps(&mut host(), r#"[{"golden":"first"}]"#, &mut out);
    assert!(a.passed() && a.render().contains("written"), "{}", a.render());
    let b = run_steps(&mut host(), r#"[{"golden":"first"}]"#, &mut out);
    assert!(b.passed() && !b.render().contains("written"), "{}", b.render());
    let c = run_steps(&mut host(), r#"[{"tap":"Gamma"},{"resize":[800,480]},{"golden":"first"}]"#, &mut out);
    assert!(!c.passed(), "{}", c.render());
    assert!(c.render().contains("differs"), "{}", c.render());
    // the update switch
    out.update_golden = true;
    let d = run_steps(&mut host(), r#"[{"resize":[800,480]},{"golden":"first"}]"#, &mut out);
    assert!(d.passed() && d.render().contains("updated"), "{}", d.render());
}

#[test]
fn the_step_file_of_the_sample_runs_from_a_folder() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/steps");
    let tmp = std::env::temp_dir().join(format!("iyakki-steps-{}", std::process::id()));
    let mut out = DirOut::new(&tmp);
    let text = std::fs::read_to_string(dir.join("list_demo.json")).unwrap();
    let r = run_steps(&mut host(), &text, &mut out);
    assert!(r.passed(), "{}", r.render());
    assert!(tmp.join("golden/list-demo-wide.json").exists());
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn type_and_touch_steps_pass_and_a_bad_text_scale_a_bad_wait_and_a_step_with_two_keys_fail_in_words() {
    let r = run(r#"[{"type":"hello"},{"type":42},{"touch":true},{"touch":false},{"expect-control":"Alpha"}]"#);
    assert!(r.passed(), "{}", r.render());
    let r = run(r#"[{"text-scale":9},{"text-scale":"big"},{"wait":"soon"},{"tap":"Alpha","key":"down"},"tap"]"#);
    let t = r.render();
    assert!(t.contains("1. FAIL text-scale 9") && t.contains("0.5 to 4"), "{t}");
    assert!(t.contains("2. FAIL text-scale big"), "{t}");
    assert!(t.contains("3. FAIL wait soon") && t.contains("milliseconds"), "{t}");
    assert!(t.contains("4. FAIL step") && t.contains("exactly one key"), "{t}");
    assert!(t.contains("5. FAIL step"), "{t}");
    assert!(!r.passed());
}

#[test]
fn keys_with_modifiers_function_keys_and_one_character_are_read_and_an_unknown_key_says_what_is_allowed() {
    let r = run(r#"[{"key":"ctrl+shift+a"},{"key":"Alt+x"},{"key":"f5"},{"key":"PageDown"},{"key":"space"},{"key":"z"},{"key":"f13"},{"key":"ctrl+"},{"key":"hyper"}]"#);
    let t = r.render();
    for n in 1..=6 {
        assert!(t.contains(&format!("{n}. PASS key")), "{t}");
    }
    for n in 7..=9 {
        assert!(t.contains(&format!("{n}. FAIL key")) && t.contains("unknown key"), "{t}");
    }
}

#[test]
fn a_file_name_that_leaves_the_folder_or_has_the_wrong_ending_is_refused_and_nothing_is_written() {
    let mut out = MemOut::default();
    let r = run_steps(&mut host(), r#"[{"screenshot":"../x.png"},{"screenshot":"/etc/x.png"},{"screenshot":"a.jpg"},{"dump-tree":"a\\b.json"},{"dump-tree":"t.txt"},{"golden":"a/b"},{"golden":""}]"#, &mut out);
    let t = r.render();
    for n in 1..=7 {
        assert!(t.contains(&format!("{n}. FAIL")), "{t}");
    }
    assert!(out.files.is_empty(), "nothing was written: {:?}", out.files.keys().collect::<Vec<_>>());
}

#[test]
fn a_run_goes_on_after_a_failed_step_and_the_report_counts_them_and_the_object_form_names_the_run() {
    let r = run(r#"{"name":"two of three","steps":[{"expect-text":"Nope"},{"expect-text":"Alpha"},{"expect-control":"Missing"}]}"#);
    let t = r.render();
    assert!(!r.passed() && r.results.len() == 3, "{t}");
    assert!(t.contains("2. PASS expect-text Alpha"), "a failure does not stop the run: {t}");
    assert!(t.contains("two of three"), "{t}");
}

/// The worked example of docs/sdk/testing.md (section Step files) is the first ```json block after that heading: it is run here, so the guide cannot show a file that fails.
#[test]
fn the_step_file_in_the_guide_runs_and_passes() {
    let guide = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/sdk/testing.md")).unwrap();
    let after = guide.split("## Step files").nth(1).expect("docs/sdk/testing.md has no section `Step files`");
    let json = after.split("```json").nth(1).and_then(|t| t.split("```").next()).expect("the section has no json block");
    let r = run_steps(&mut host(), json, &mut MemOut::default());
    assert!(r.passed(), "{}", r.render());
    assert!(r.results.len() >= 5, "the worked example shows several steps");
}

/// Files in a folder: the part of a test that is allowed to touch the disk (the SDK itself has no machine access).
struct DirOut {
    root: std::path::PathBuf,
}

impl DirOut {
    fn new(root: &std::path::Path) -> DirOut {
        DirOut { root: root.to_path_buf() }
    }
}

impl StepOut for DirOut {
    fn put(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        let p = self.root.join(name);
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
        std::fs::write(&p, bytes).map_err(|e| format!("{}: {e}", p.display()))
    }
    fn get(&self, name: &str) -> Option<Vec<u8>> {
        std::fs::read(self.root.join(name)).ok()
    }
    fn wants_update(&self) -> bool {
        std::env::var("IYAKKI_GOLDEN_WRITE").map(|v| v == "1").unwrap_or(false)
    }
}

#[test]
fn expect_region_checks_that_a_named_control_lies_inside_a_rectangle_and_says_where_it_is_when_not() {
    let r = run(r#"[{"expect-region":["Beta",0,0,360,740]},{"expect-region":["Beta",0,0,10,10]},{"expect-region":["Nope",0,0,360,740]},{"expect-region":["Beta",0,0]},{"expect-region":"Beta"}]"#);
    assert!(r.results[0].ok, "{}", r.render());
    assert!(!r.results[1].ok && r.results[1].note.contains("Beta") && r.results[1].note.contains("is at"), "{}", r.render());
    assert!(!r.results[2].ok && r.results[2].note.contains("no control named"), "{}", r.render());
    assert!(!r.results[3].ok && r.results[3].note.contains("[name, x, y, width, height]"), "{}", r.render());
    assert!(!r.results[4].ok);
}
