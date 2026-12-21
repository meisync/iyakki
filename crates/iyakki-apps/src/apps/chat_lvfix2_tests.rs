//! Lane lvfix2 (2026-12-17; KI-32002): the drag over a list reply in the Chat tile of the real shell. Written before the code (TDD-RULE). The shell gives a press to the
//! topmost region that takes one and only an unclaimed press reaches the tile as `MouseDown`; this test does the same lookup over the regions the tile drew, so what
//! lies over the words decides. To remove: delete this file and its `mod` line in sdk_apps.rs.
use super::*;
use crate::ui::Key;

fn bound_cx(tag: &str) -> (AppCx, Arc<iyakki_core_fake::FakeCore>) {
    let mut cx = crate::apps::tests::cx_with_admin_store(tag);
    let core = Arc::new(iyakki_core_fake::FakeCore::new());
    cx.core = core.clone();
    (cx, core)
}

const LIST: &str = "Here are ten fruits:\n\n1. Apple\n2. Banana\n3. Mango\n4. Orange\n5. Pear\n6. Plum\n7. Kiwi\n8. Lemon\n9. Peach\n10. Grape\n\n- Fresh\n- Sweet\n\nEnjoy them.";

fn chat_with_list(cx: &AppCx, core: &iyakki_core_fake::FakeCore) -> ChatTile {
    core.assistant_fake().script(vec![iyakki_core_fake::FakeTurn::say(LIST)]);
    let mut t = ChatTile::new();
    t.bound = true;
    t.host.app = make_chat(cx, "admin");
    for c in "List ten fruits".chars() {
        t.handle(&Event::Key(Key::Char(c)), cx);
    }
    t.handle(&Event::Key(Key::Enter), cx);
    for _ in 0..40 {
        t.handle(&Event::Tick, cx);
    }
    t
}

#[test]
fn a_drag_over_a_list_reply_in_the_chat_tile_is_given_to_the_chat_and_selects_it() {
    for (w, h, s) in [(1920u32, 1200u32, 1.5f32), (2560, 1600, 2.0)] {
        let (cx, core) = bound_cx("chat-lvfix2-drag");
        let mut t = chat_with_list(&cx, &core);
        let area = R { x: 0.0, y: 60.0, w: w as f32, h: h as f32 - 60.0 };
        let mut g = Gfx::new(w, h);
        t.render(&mut g, area, s, &cx, 0);
        let l = t.host.record();
        let word = |n: &str| {
            use iyakki_ui_sdk::list::Op;
            l.ops.iter().find_map(|o| match o {
                Op::Text { x, y, text, .. } | Op::TextEx { x, y, text, .. } | Op::TextC { x, y, text, .. } => text.contains(n).then_some((*x, *y)),
                _ => None,
            }).unwrap_or_else(|| panic!("{n:?} is not drawn: {:?}", l.texts()))
        };
        let (a, b) = (word("Apple"), word("Grape"));
        let px = |p: (f32, f32), dx: f32| (((area.x + (p.0 + dx) * s) as i32), ((area.y + (p.1 + 4.0) * s) as i32));
        let (from, to) = (px(a, 1.0), px(b, 40.0));
        // the shell's own lookup: the topmost region that takes a press
        let hit = g.hits.iter().rev().find(|h| !h.passive && h.rect.contains(from.0, from.1));
        assert!(hit.is_none(), "{w}x{h}: a region takes the press over the words: {:?}", hit.map(|h| (&h.label, h.rect)));
        t.handle(&Event::MouseMove(from.0, from.1), &cx);
        t.handle(&Event::MouseDown(from.0, from.1), &cx);
        t.handle(&Event::MouseMove((from.0 + to.0) / 2, (from.1 + to.1) / 2), &cx);
        t.handle(&Event::MouseMove(to.0, to.1), &cx);
        assert!(crate::apps::App::wants_redraw(&mut t), "{w}x{h}: the moves of a held selection ask for a frame at the next heartbeat");
        assert!(!crate::apps::App::wants_redraw(&mut t), "once per change");
        t.handle(&Event::MouseUp(to.0, to.1), &cx);
        assert!(crate::apps::App::wants_redraw(&mut t), "{w}x{h}: and the lift draws the highlight");
        assert_eq!(iyakki_ui_sdk::app::UiApp::text_selected(&t.host.app), Some(true), "{w}x{h}: the words are selected");
        // the frame the shell draws after the lift, and the heartbeats that follow: the highlight is on the screen and stays
        let lit = |t: &mut ChatTile| {
            let mut g = Gfx::new(w, h);
            t.render(&mut g, area, s, &cx, 0);
            t.host.record().ops.iter().filter(|o| matches!(o, iyakki_ui_sdk::list::Op::Rect(_, c) if c[3] == 110)).count()
        };
        assert!(lit(&mut t) >= 3, "{w}x{h}: the selected words are lit after the lift");
        for _ in 0..30 {
            t.handle(&Event::Tick, &cx);
        }
        assert_eq!(iyakki_ui_sdk::app::UiApp::text_selected(&t.host.app), Some(true), "{w}x{h}: the heartbeats do not clear the selection");
        assert!(lit(&mut t) >= 3, "{w}x{h}: and the highlight stays");
    }
}
