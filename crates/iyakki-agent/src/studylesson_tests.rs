use iyakki_shared::studylesson::*;
use iyakki_shared::study::{Plan, StudyStore};
use std::path::PathBuf;
use crate::calendar::CalendarStore;
use crate::clock::Zone;
use crate::study::PlanSpec;

fn store(tag: &str) -> (StudyStore, CalendarStore, PathBuf) {
    let d = crate::testdir::unique("iyakki-lesson", tag);
    (StudyStore::new(&d.join("study")), CalendarStore::new(&d.join("calendar")), d)
}

fn plan(st: &StudyStore, n: usize) -> Plan {
    let spec = PlanSpec { topic: "Python basics".into(), unit: "days".into(), count: n as u64, start: Some("2030-05-06".into()), sessions: (1..=n).map(|i| (format!("Lesson {i}"), format!("loops; practice {i}. second point"))).collect(), ..PlanSpec::default() };
    st.create_plan("amy", &spec, 1_792_000_000, &Zone::utc()).unwrap()
}

const REPLY: &str = "## Explanation\nA **loop** repeats work.\n[PICTURE: A loop | a circle of arrows]\n## Worked example\nCount to 3.\n## What to do\n1. Open the editor\n* then run it\n## Practice task\nPrint 1 to 5.\n## Recap\nLoops repeat.";

#[test]
fn a_reply_becomes_sections_and_pictures_with_the_markup_gone() {
    let p = parse(REPLY, true);
    let titles: Vec<&str> = p.sections.iter().map(|s| s.title.as_str()).collect();
    assert_eq!(titles, HEADINGS);
    assert_eq!(p.sections[0].text, "A loop repeats work.");
    assert_eq!(p.sections[0].pics, vec![0]);
    assert_eq!(p.pictures[0].caption, "A loop");
    assert!(p.sections[2].text.contains("- then run it"));
    let dirty = parse("## Explanation\n<script>alert(1)</script>Hello <b>there</b> ![x](http://a/b.png) see [docs](http://x) now\n<!-- c -->", true);
    let t = &dirty.sections[0].text;
    assert!(!t.contains('<') && !t.contains("http") && t.contains("Hello there") && t.contains("see docs now"), "{t}");
}

#[test]
fn a_half_written_reply_shows_what_is_there_and_hides_an_unfinished_picture_line() {
    let p = parse("## Explanation\nA loop repeats.\n[PICTURE: A lo", false);
    assert_eq!(p.sections.len(), 1);
    assert!(p.pictures.is_empty() && !p.sections[0].text.contains("PICTURE"));
    let p = parse("<think>hmm ## Explanation</think>## Explanation\nx", false);
    assert_eq!(p.sections[0].text, "x");
    let p = parse("<think>still thinking", false);
    assert!(p.sections.is_empty());
}

#[test]
fn the_code_caps_sections_pictures_and_length() {
    let mut raw = String::new();
    for i in 0..20 {
        raw.push_str(&format!("## Part {i}\n{}\n[PICTURE: c{i} | b]\n", "word ".repeat(1000)));
    }
    let p = parse(&raw, true);
    assert!(p.sections.len() <= MAX_SECTIONS && p.pictures.len() <= MAX_PICTURES);
    assert!(p.sections.iter().all(|s| s.text.chars().count() <= MAX_SECTION_CHARS));
    let cap = parse(&format!("## Explanation\n[PICTURE: {} | b]", "c".repeat(500)), true);
    assert!(cap.pictures[0].caption.chars().count() <= MAX_CAPTION);
}

#[test]
fn the_goals_come_from_the_title_the_notes_and_the_neighbours() {
    let (st, _, _) = store("goals");
    let p = plan(&st, 3);
    let g = goals(&p, 2);
    assert!(g[0].contains("day 2 of 3") && g[0].contains("Lesson 2"), "{g:?}");
    assert!(g.iter().any(|l| l == "loops") && g.iter().any(|l| l == "second point"), "{g:?}");
    assert!(g.iter().any(|l| l.contains("Before this: Lesson 1")) && g.iter().any(|l| l.contains("Next: Lesson 3")));
    assert!(goals(&p, 9).is_empty());
    let m = lesson_messages(&p, 2, 1);
    assert!(m[1].content.contains("Yesterday's lesson was: Lesson 1") && m[1].content.contains("Tomorrow's lesson will be: Lesson 3") && m[0].content.contains("DEEPER"));
}

#[test]
fn a_lesson_is_saved_with_its_pictures_loaded_again_and_goes_with_its_plan() {
    let (st, cal, d) = store("save");
    let p = plan(&st, 2);
    assert!(st.lesson("amy", &p.id, 1).is_none());
    let parsed = parse(REPLY, true);
    let mut l = Lesson { plan: p.id.clone(), session: 1, created: 5, sections: parsed.sections, pictures: parsed.pictures, ..Default::default() };
    l.pictures[0].file = "pic1.svg".into();
    st.save_lesson("amy", &p.id, 1, &l, &[("pic1.svg".into(), placeholder_svg("a loop").into_bytes())]).unwrap();
    assert_eq!(st.lesson("amy", &p.id, 1).unwrap(), l);
    assert!(st.lesson_image("amy", &p.id, 1, "pic1.svg").unwrap().starts_with(b"<svg"));
    assert!(st.lesson_image("amy", &p.id, 1, "../lesson.json").is_none() && st.lesson_image("amy", &p.id, 1, "").is_none());
    st.add_qa("amy", &p.id, 1, "why?", "because").unwrap();
    assert_eq!(st.lesson("amy", &p.id, 1).unwrap().qa, vec![Qa { q: "why?".into(), a: "because".into() }]);
    use std::os::unix::fs::PermissionsExt;
    let dir = d.join("study").join("amy.lessons").join(format!("{}-1", p.id));
    assert_eq!(std::fs::metadata(dir.join("lesson.json")).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
    // a plan id that is a path is refused
    assert!(st.save_lesson("amy", "../x", 1, &l, &[]).is_err());
    st.delete_plan("amy", &p.id, &cal).unwrap();
    assert!(st.lesson("amy", &p.id, 1).is_none() && !dir.exists());
}

#[test]
fn the_placeholder_passes_the_same_sanitiser_as_every_other_drawing() {
    let s = placeholder_svg("anything at all");
    assert!(crate::story::sanitize_svg(&s).is_ok(), "{s}");
    assert_ne!(placeholder_svg("a"), placeholder_svg("b"));
}

// ---- KI-41300: the lesson writer calls the picture model only when the person switched lesson pictures on ----

mod lesson_pictures {
    use super::*;
    use crate::chat::{ChatBackend, Message};
    use iyakki_shared::studylesson::{generate, Hooks, LessonHost};
    use std::sync::atomic::{AtomicBool, AtomicUsize};
    use std::sync::Arc;

    struct Chat;
    impl ChatBackend for Chat {
        fn complete(&self, m: &[Message]) -> Result<String, String> {
            // The lesson text asks for a picture; the drawing request (an SVG) is answered with a small one.
            if m[0].content.contains("teaching illustration") {
                return Ok("<svg viewBox=\"0 0 400 240\"><rect width=\"400\" height=\"240\" fill=\"#ffffff\"/></svg>".into());
            }
            Ok(REPLY.to_string())
        }
    }

    struct Host {
        st: Arc<StudyStore>,
        on: bool,
        model: bool,
        fail: bool,
        calls: AtomicUsize,
    }
    impl LessonHost for Host {
        fn study(&self) -> &StudyStore {
            &self.st
        }
        fn has_image_model(&self) -> bool {
            self.model
        }
        fn lesson_pictures_on(&self) -> bool {
            self.on
        }
        fn generate_image(&self, _p: &str, _s: &str) -> Result<Vec<u8>, String> {
            self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if self.fail { Err("image helper exited with 139".into()) } else { Ok(b"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 400 240\"><rect width=\"400\" height=\"240\" fill=\"#ffffff\"/><circle cx=\"200\" cy=\"120\" r=\"50\" fill=\"#3366cc\"/></svg>".to_vec()) }
        }
    }

    fn run(tag: &str, on: bool, model: bool, fail: bool) -> (Result<iyakki_shared::studylesson::Lesson, String>, usize, Vec<String>) {
        let (st, _, _) = store(tag);
        let p = plan(&st, 2);
        let host = Host { st: Arc::new(st), on, model, fail, calls: AtomicUsize::new(0) };
        let stop = AtomicBool::new(false);
        let mut phases: Vec<String> = Vec::new();
        let (mut on_text, mut on_pic) = (|_: &_| {}, |_: usize, _: &str, _: &[u8]| {});
        let mut on_phase = |s: &str| phases.push(s.to_string());
        let mut h = Hooks { on_text: &mut on_text, on_pic: &mut on_pic, on_phase: &mut on_phase, stop: &stop };
        let r = generate(&Chat, &host, "amy", &p, 1, 0, &mut h);
        (r, host.calls.load(std::sync::atomic::Ordering::SeqCst), phases)
    }

    #[test]
    fn with_lesson_pictures_off_the_picture_model_is_never_called_even_when_the_server_lists_one() {
        let (r, calls, _) = run("pic-off", false, true, false);
        let l = r.unwrap();
        assert_eq!(calls, 0, "the picture model must not be called");
        assert!(l.pictures.iter().all(|p| p.how != "image model"), "{:?}", l.pictures);
    }

    #[test]
    fn with_lesson_pictures_on_and_a_picture_model_the_model_draws() {
        let (r, calls, phases) = run("pic-on", true, true, false);
        let l = r.unwrap();
        assert!(calls >= 1);
        assert!(!l.pictures.is_empty(), "{phases:?}");
        assert_eq!(l.pictures[0].how, "image model");
    }

    #[test]
    fn a_failing_picture_call_writes_the_lesson_without_pictures_says_so_once_and_is_not_retried() {
        let (r, calls, phases) = run("pic-fail", true, true, true);
        let l = r.unwrap();
        assert_eq!(calls, 1, "one call, no retry");
        assert!(l.pictures.is_empty() && l.sections.iter().all(|s| s.pics.is_empty()), "no pictures: {:?}", l.pictures);
        assert!(l.sections.iter().any(|s| s.text.contains("loop")), "the text stays");
        let said: Vec<&String> = phases.iter().filter(|p| p.contains("without pictures")).collect();
        assert_eq!(said.len(), 1, "{phases:?}");
        assert!(said[0].contains("139"), "the reason is named: {said:?}");
    }
}

#[test]
fn the_lesson_pictures_setting_is_a_dev_config_key_off_by_default_and_a_chat_tool_that_asks() {
    let def = crate::devmode::config::DEFS.iter().find(|d| d.key == "learn.lesson_pictures").expect("listed in `dev config list`");
    assert_eq!(def.ty, crate::devmode::config::Ty::Bool);
    assert!(!iyakki_shared::settings::Settings::default().learn_lesson_pictures, "off by default");
    let d = crate::study_tools::defs(false);
    let t = d.iter().find(|d| d.spec.name == "learn_pictures_set").expect("a chat tool");
    assert_eq!(t.risk, crate::agent::Risk::Ask);
    assert!(crate::study_tools::NAMES.contains(&"learn_pictures_set"));
    assert!(crate::study_tools::describe("learn_pictures_set", &serde_json::json!({"on": true})).unwrap().contains("let the lesson writer use"));
}
