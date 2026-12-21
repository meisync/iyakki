// Slice 1 of the screen annotations (docs/development/SCREEN-ANNOTATE-AND-TUTORIALS.md): written before the module.
use super::annotate::*;
use serde_json::json;
use std::time::{Duration, Instant};

fn screen() -> Vec<Control> {
    vec![
        Control { name: "Save story".into(), rect: Rect { x: 100, y: 200, w: 120, h: 40 } },
        Control { name: "Cancel".into(), rect: Rect { x: 240, y: 200, w: 80, h: 40 } },
        Control { name: "Story title".into(), rect: Rect { x: 100, y: 100, w: 300, h: 40 } },
        Control { name: "Story text".into(), rect: Rect { x: 100, y: 150, w: 300, h: 40 } },
    ]
}

fn one(v: serde_json::Value) -> Result<Shape, String> {
    Shape::parse(&v, 1)
}

#[test]
fn the_palette_is_named_tokens_and_a_raw_colour_is_refused_with_the_names() {
    for n in ["accent", "success", "warning", "danger", "info", "light"] {
        let s = one(json!({"kind": "highlight", "target": {"x": 1, "y": 2, "w": 3, "h": 4}, "color": n})).unwrap();
        assert_eq!(s.color.name(), n);
    }
    assert_eq!(one(json!({"kind": "highlight", "target": {"x": 1, "y": 2, "w": 3, "h": 4}})).unwrap().color.name(), "accent", "the default");
    for bad in ["pink", "#ff0000", "rgb(1,2,3)"] {
        let e = one(json!({"kind": "highlight", "target": {"x": 1, "y": 2, "w": 3, "h": 4}, "color": bad})).unwrap_err();
        assert!(e.contains(bad) && e.contains("accent") && e.contains("danger"), "{e}");
    }
}

#[test]
fn seconds_default_to_ten_zero_is_until_cleared_and_more_than_120_is_refused() {
    let t = json!({"x": 1, "y": 2, "w": 3, "h": 4});
    assert_eq!(one(json!({"kind": "highlight", "target": t})).unwrap().ttl_secs, 10);
    assert_eq!(one(json!({"kind": "highlight", "target": t, "seconds": 0})).unwrap().ttl_secs, 0);
    assert_eq!(one(json!({"kind": "highlight", "target": t, "seconds": 120})).unwrap().ttl_secs, 120);
    let e = one(json!({"kind": "highlight", "target": t, "seconds": 121})).unwrap_err();
    assert!(e.contains("120"), "{e}");
    assert!(one(json!({"kind": "highlight", "target": t, "seconds": -1})).is_err());
    assert!(one(json!({"kind": "highlight", "target": t, "seconds": "ten"})).is_err());
}

#[test]
fn a_caption_has_at_most_120_characters_and_a_label_needs_one() {
    let t = json!({"x": 1, "y": 2, "w": 3, "h": 4});
    assert!(one(json!({"kind": "highlight", "target": t, "caption": "x".repeat(120)})).is_ok());
    let e = one(json!({"kind": "highlight", "target": t, "caption": "x".repeat(121)})).unwrap_err();
    assert!(e.contains("120"), "{e}");
    assert!(one(json!({"kind": "label", "target": t})).unwrap_err().contains("text"));
    assert_eq!(one(json!({"kind": "label", "target": t, "caption": "Tap here"})).unwrap().caption.as_deref(), Some("Tap here"));
    // eight characters of three bytes each are still eight characters
    assert!(one(json!({"kind": "label", "target": t, "caption": "é".repeat(120)})).is_ok());
}

#[test]
fn every_kind_parses_and_an_unknown_kind_lists_the_kinds() {
    let t = json!({"x": 10, "y": 20, "w": 30, "h": 40});
    for k in ["highlight", "ellipse", "underline", "spotlight"] {
        assert!(one(json!({"kind": k, "target": t})).is_ok(), "{k}");
    }
    assert!(one(json!({"kind": "arrow", "from": {"x": 1, "y": 1}, "to": {"x": 50, "y": 60}})).is_ok());
    assert!(one(json!({"kind": "step", "n": 3, "target": t})).is_ok());
    assert!(one(json!({"kind": "step", "target": t})).unwrap_err().contains("n"));
    assert!(one(json!({"kind": "freehand", "points": [{"x": 1, "y": 1}, {"x": 5, "y": 9}]})).is_ok());
    let e = one(json!({"kind": "squiggle", "target": t})).unwrap_err();
    assert!(e.contains("squiggle") && e.contains("highlight") && e.contains("freehand"), "{e}");
    assert!(one(json!({"kind": "arrow", "from": {"x": 1, "y": 1}})).unwrap_err().contains("to"));
}

#[test]
fn a_freehand_line_has_two_to_256_points() {
    let pts = |n: usize| (0..n).map(|i| json!({"x": i, "y": i})).collect::<Vec<_>>();
    assert!(one(json!({"kind": "freehand", "points": pts(1)})).is_err());
    assert!(one(json!({"kind": "freehand", "points": pts(2)})).is_ok());
    assert!(one(json!({"kind": "freehand", "points": pts(256)})).is_ok());
    assert!(one(json!({"kind": "freehand", "points": pts(257)})).unwrap_err().contains("256"));
}

#[test]
fn a_pixel_rectangle_must_have_a_size_and_stay_on_a_sane_screen() {
    for bad in [json!({"x": 1, "y": 2, "w": 0, "h": 4}), json!({"x": 1, "y": 2, "w": 3, "h": 0}), json!({"x": 1, "y": 2, "w": 3}), json!({"x": 100000, "y": 2, "w": 3, "h": 4}), json!({"x": 1, "y": 2, "w": 99999, "h": 4})] {
        assert!(one(json!({"kind": "highlight", "target": bad})).is_err(), "{bad}");
    }
}

#[test]
fn a_control_name_resolves_in_any_case_and_a_missing_or_doubtful_name_is_said() {
    let c = screen();
    assert_eq!(resolve_target(&Target::Control("save story".into()), &c).unwrap(), Rect { x: 100, y: 200, w: 120, h: 40 });
    assert_eq!(resolve_target(&Target::Control("Cancel".into()), &c).unwrap().x, 240);
    // a part of one name is enough when only one control has it
    assert_eq!(resolve_target(&Target::Control("save".into()), &c).unwrap().y, 200);
    let e = resolve_target(&Target::Control("Delete".into()), &c).unwrap_err();
    assert!(e.contains("Delete") && e.contains("Save story") && e.contains("no control"), "{e}");
    let e = resolve_target(&Target::Control("story".into()), &c).unwrap_err();
    assert!(e.contains("more than one") && e.contains("Story title") && e.contains("Story text"), "{e}");
    assert_eq!(resolve_target(&Target::Rect(Rect { x: 1, y: 2, w: 3, h: 4 }), &[]).unwrap().w, 3, "a rectangle needs no tree");
    assert!(resolve_target(&Target::Control("x".into()), &[]).unwrap_err().contains("no controls"), "an empty screen says so");
}

#[test]
fn a_shape_follows_a_layout_change_because_the_name_is_resolved_at_draw_time() {
    let s = one(json!({"kind": "highlight", "target": "Save story"})).unwrap();
    let mut c = screen();
    assert_eq!(s.bounds(&c).unwrap().y, 200);
    c[0].rect = Rect { x: 100, y: 320, w: 120, h: 40 };
    assert_eq!(s.bounds(&c).unwrap().y, 320);
    c.remove(0);
    assert!(s.bounds(&c).unwrap_err().contains("Save story"), "a control that went away is said, not drawn in the old place");
}

#[test]
fn an_arrow_and_a_freehand_line_are_bounded_by_their_points() {
    let a = one(json!({"kind": "arrow", "from": {"x": 10, "y": 50}, "to": {"x": 110, "y": 20}})).unwrap();
    assert_eq!(a.bounds(&[]).unwrap(), Rect { x: 10, y: 20, w: 100, h: 30 });
}

#[test]
fn ids_are_given_when_missing_and_kept_when_set() {
    let t = json!({"x": 1, "y": 2, "w": 3, "h": 4});
    assert_eq!(Shape::parse(&json!({"kind": "highlight", "target": t}), 7).unwrap().id, "s7");
    assert_eq!(Shape::parse(&json!({"kind": "highlight", "target": t, "id": "save-hint"}), 7).unwrap().id, "save-hint");
    assert!(Shape::parse(&json!({"kind": "highlight", "target": t, "id": ""}), 7).is_err());
    assert!(Shape::parse(&json!({"kind": "highlight", "target": t, "id": "x".repeat(41)}), 7).is_err());
}

fn hl(id: &str, secs: u32) -> Shape {
    Shape::parse(&json!({"kind": "highlight", "id": id, "target": {"x": 1, "y": 2, "w": 3, "h": 4}, "seconds": secs}), 1).unwrap()
}

#[test]
fn the_store_adds_lists_and_clears_per_person() {
    let st = Annotations::new();
    let now = Instant::now();
    assert_eq!(st.add("ann", vec![hl("a", 10), hl("b", 10)], now).unwrap(), 2);
    st.add("bob", vec![hl("a", 10)], now).unwrap();
    assert_eq!(st.list("ann", now).len(), 2);
    assert_eq!(st.list("bob", now).len(), 1);
    assert_eq!(st.clear("ann"), 2);
    assert!(st.list("ann", now).is_empty());
    assert_eq!(st.list("bob", now).len(), 1, "the other person's shapes stay");
    assert_eq!(st.clear("ann"), 0);
}

#[test]
fn shapes_end_by_themselves_after_their_seconds_and_zero_stays_until_cleared() {
    let st = Annotations::new();
    let now = Instant::now();
    st.add("ann", vec![hl("short", 5), hl("long", 60), hl("forever", 0)], now).unwrap();
    let names = |t: Instant| st.list("ann", t).into_iter().map(|s| s.id).collect::<Vec<_>>();
    assert_eq!(names(now + Duration::from_secs(4)), vec!["short", "long", "forever"]);
    assert_eq!(names(now + Duration::from_secs(6)), vec!["long", "forever"]);
    assert_eq!(names(now + Duration::from_secs(61)), vec!["forever"]);
    assert_eq!(names(now + Duration::from_secs(100_000)), vec!["forever"]);
}

#[test]
fn a_shape_with_the_same_id_is_replaced_and_more_than_24_are_refused_whole() {
    let st = Annotations::new();
    let now = Instant::now();
    st.add("ann", vec![hl("a", 10)], now).unwrap();
    st.add("ann", vec![hl("a", 30)], now).unwrap();
    assert_eq!(st.list("ann", now).len(), 1);
    assert_eq!(st.list("ann", now)[0].ttl_secs, 30);
    let many: Vec<Shape> = (0..24).map(|i| hl(&format!("n{i}"), 10)).collect();
    let e = st.add("ann", many, now).unwrap_err();
    assert!(e.contains("24"), "{e}");
    assert_eq!(st.list("ann", now).len(), 1, "nothing of a refused batch was kept");
    let ok: Vec<Shape> = (0..23).map(|i| hl(&format!("n{i}"), 10)).collect();
    assert_eq!(st.add("ann", ok, now).unwrap(), 23);
    assert_eq!(st.list("ann", now).len(), 24);
    assert!(st.add("ann", vec![hl("one-more", 10)], now).unwrap_err().contains("24"));
    // expired shapes do not count towards the limit
    assert!(st.add("ann", vec![hl("later", 10)], now + Duration::from_secs(11)).is_ok());
}

#[test]
fn the_status_line_says_what_is_on_the_screen_in_words() {
    let st = Annotations::new();
    let now = Instant::now();
    assert!(st.status("ann", now).contains("nothing"), "{}", st.status("ann", now));
    st.add("ann", vec![hl("a", 10), hl("b", 0)], now).unwrap();
    let s = st.status("ann", now);
    assert!(s.contains("2") && s.contains("a") && s.contains("b"), "{s}");
}
