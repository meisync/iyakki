//! The sweep trace: the ring keeps the newest 64, the shell's answer lands on the oldest waiting sweep, the file and the plain lines (KI-4810).

use super::*;

fn sweep(unix: u64, right: bool, pct: u32, outcome: &str) -> PadDecision {
    PadDecision { unix, source: "fingers".into(), fingers: 3, right: Some(right), travel_pct: pct, states: vec!["idle".into(), "swiping".into()], outcome: outcome.into() }
}

#[test]
fn the_ring_keeps_the_newest_64_and_drops_the_oldest() {
    let mut r = Ring::default();
    for i in 0..(KEEP as u64 + 10) {
        r.note(sweep(1_000 + i, true, 20, TURNED));
    }
    let d = r.decisions();
    assert_eq!(d.len(), KEEP);
    assert_eq!(d[0].unix, 1_010, "the ten oldest went");
    assert_eq!(d.last().unwrap().unix, 1_000 + KEEP as u64 + 9);
    r.clear();
    assert!(r.decisions().is_empty());
}

#[test]
fn the_answer_of_the_shell_lands_on_the_oldest_waiting_sweep_and_only_there() {
    let mut r = Ring::default();
    r.note(sweep(1, true, 22, WAITING));
    r.note(sweep(2, false, 30, WAITING));
    r.note(PadDecision { source: SCREEN.into(), fingers: 1, outcome: WAITING.into(), ..Default::default() });
    assert!(r.answer(FINGERS, TURNED));
    assert!(r.answer(FINGERS, "ignored: a menu or dialog is open"));
    let d = r.decisions();
    assert_eq!((d[0].outcome.as_str(), d[1].outcome.as_str()), (TURNED, "ignored: a menu or dialog is open"));
    assert!(!r.answer(FINGERS, TURNED), "nothing of the pad waits: the caller notes a decision of its own");
    assert_eq!(r.decisions()[2].outcome, WAITING, "the touch screen's sweep waits for its own answer");
    assert!(r.answer(SCREEN, TURNED) && !r.answer(SCREEN, TURNED));
    assert_eq!(r.decisions().len(), 3);
}

#[test]
fn a_decision_reads_in_plain_words_with_the_time_the_fingers_the_travel_the_outcome_and_the_states() {
    // 07:12:03 UTC
    let t = 7 * 3600 + 12 * 60 + 3;
    let mut d = sweep(86_400 * 3 + t, true, 22, TURNED);
    d.states.push("idle".into());
    assert_eq!(line(&d), "07:12:03 3 fingers right, 22% of the pad: turned the page (idle -> swiping -> idle)");
    let mut d = sweep(t + 3, true, 24, "ignored: the same touch already turned the page this way");
    d.states.clear();
    assert_eq!(line(&d), "07:12:06 3 fingers right, 24% of the pad: ignored: the same touch already turned the page this way");
    let d = PadDecision { unix: t, source: "fingers".into(), fingers: 2, right: None, travel_pct: 0, states: vec![], outcome: "ignored: too short".into() };
    assert_eq!(line(&d), "07:12:03 2 fingers, 0% of the pad: ignored: too short");
    let d = PadDecision { unix: t, source: "scroll".into(), fingers: 0, right: Some(false), travel_pct: 0, states: vec![], outcome: TURNED.into() };
    assert_eq!(line(&d), "07:12:03 sideways scroll left: turned the page");
    let d = PadDecision { unix: t, source: SCREEN.into(), fingers: 1, right: Some(true), travel_pct: 27, states: vec![], outcome: "turned the page (the finger began on the empty background of Home)".into() };
    assert_eq!(line(&d), "07:12:03 touch screen, one finger right, 27% of the screen's width: turned the page (the finger began on the empty background of Home)");
    let d = PadDecision { unix: t, source: "sweep".into(), right: Some(false), outcome: TURNED.into(), ..Default::default() };
    assert_eq!(line(&d), "07:12:03 sweep left: turned the page");
}

#[test]
fn the_lines_say_why_there_is_nothing_and_list_the_decisions_oldest_first() {
    assert!(lines(None, 100)[0].starts_with("no sweep trace from the shell"));
    let empty = PadTrace { written_unix: 90, decisions: vec![] };
    assert!(lines(Some(&empty), 100)[0].contains("written 10 s ago"));
    let t = PadTrace { written_unix: 95, decisions: vec![sweep(10, true, 20, TURNED), sweep(20, false, 25, "ignored: Home is not the screen shown")] };
    let l = lines(Some(&t), 100);
    assert_eq!(l.len(), 3);
    assert!(l[0].contains("2 pad decision(s)") && l[0].contains("5 s ago"), "{}", l[0]);
    assert!(l[1].contains("right") && l[2].contains("left") && l[2].ends_with("ignored: Home is not the screen shown (idle -> swiping)"), "{l:?}");
    let v = to_json(Some(&t), 100);
    assert_eq!(v["reported"], true);
    assert_eq!(v["decisions"].as_array().unwrap().len(), 2);
    assert_eq!(v["lines"].as_array().unwrap().len(), 3);
    assert_eq!(to_json(None, 100)["reported"], false);
}

#[test]
fn the_trace_survives_its_file_is_written_only_when_due_and_holds_no_position() {
    let dir = std::env::temp_dir().join(format!("iyakki-padtrace-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let touch = dir.join("ui/touch-devices.json");
    let file = beside(&touch);
    assert_eq!(file, dir.join("ui/pad-trace.json"));
    assert!(read(&file).is_none());
    let mut r = Ring::default();
    r.note(sweep(1_000, true, 22, TURNED));
    assert_eq!(r.publish_due(0, 1_001), Ok(false), "kept in memory only until a file is named");
    r.publish_to(Some(file.clone()));
    assert_eq!(r.publish_due(10, 1_001), Ok(true));
    let back = read(&file).expect("written");
    assert_eq!((back.written_unix, back.decisions.len()), (1_001, 1));
    assert_eq!(r.publish_due(5_000, 1_006), Ok(false), "nothing changed: no write");
    r.note(sweep(1_002, false, 30, WAITING));
    assert_eq!(r.publish_due(10 + WRITE_EVERY_MS - 1, 1_006), Ok(false), "changed, but the last write (at 10 ms) is younger than half a second");
    assert_eq!(r.publish_due(10 + WRITE_EVERY_MS, 1_007), Ok(true));
    assert_eq!(read(&file).unwrap().decisions.len(), 2);
    // the file holds counts, shares and words: no coordinate field
    let text = std::fs::read_to_string(&file).unwrap();
    for word in ["\"x\"", "\"y\"", "position", "key\""] {
        assert!(!text.contains(word), "{word} in {text}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_shared_ring_takes_notes_and_answers() {
    with(|r| r.clear());
    note(sweep(0, true, 20, WAITING));
    assert!(with(|r| r.decisions())[0].unix > 0, "a note without a time gets the time of now");
    assert!(answer(TURNED));
    assert_eq!(with(|r| r.decisions())[0].outcome, TURNED);
    with(|r| r.clear());
}

#[test]
fn a_touch_screen_sweep_with_two_or_three_fingers_says_how_many() {
    let t = 1_700_000_000u64;
    let d = PadDecision { unix: t, source: SCREEN.into(), fingers: 2, right: Some(true), travel_pct: 21, states: vec![], outcome: TURNED.into() };
    assert_eq!(line(&d), "22:13:20 touch screen, two fingers right, 21% of the screen's width: turned the page");
    let d = PadDecision { fingers: 3, right: Some(false), outcome: "ignored: Home is not the screen shown".into(), ..d };
    assert_eq!(line(&d), "22:13:20 touch screen, three fingers left, 21% of the screen's width: ignored: Home is not the screen shown");
}
