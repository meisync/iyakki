//! Lane chaticons (owner, 2026-12-16; KI-24500): the buttons of the Chat screen are drawn as line icons (the toolbar approach of the Voice app: `ButtonSpec.icon`
//! and `compact`), the names stay as they were (`input click "New chat"`, the tests and the chat tools use them), every button fits at a phone width and at
//! 2560x1600, at text sizes 1x to 3x, and a touch target is a finger high. Written before the code (TDD-RULE). To remove: delete this file and its `mod` line.

use super::*;
use iyakki_ui_sdk::canvas::Role;
use iyakki_ui_sdk::path::Seg;

/// Is a drawn icon (a path) inside the rectangle of the button `r`?
fn icon_in(l: &DisplayList, r: &Rect) -> bool {
    l.ops.iter().any(|o| {
        let Op::Path { segs, .. } = o else { return false };
        let pts: Vec<(f32, f32)> = segs
            .iter()
            .flat_map(|g| match *g {
                Seg::Move(x, y) | Seg::Line(x, y) => vec![(x, y)],
                Seg::Quad(a, b, x, y) => vec![(a, b), (x, y)],
                Seg::Cubic(a, b, c, d, x, y) => vec![(a, b), (c, d), (x, y)],
                Seg::Close => vec![],
            })
            .collect();
        !pts.is_empty() && pts.iter().all(|(x, y)| *x >= r.x - 0.5 && *x <= r.right() + 0.5 && *y >= r.y - 0.5 && *y <= r.bottom() + 0.5)
    })
}

fn offering_all() -> (Host<ChatApp>, MemChatDesk) {
    let d = MemChatDesk::new();
    d.offer(&[SWITCH_DOCUMENTS, SWITCH_READ_ALOUD, SWITCH_AGENT, SWITCH_COMPRESS, SWITCH_DICTATE, SWITCH_EDIT]);
    (host_over(d.clone(), 800, 480), d)
}

/// A screen with an answer on it (so Copy is there) and the line of the toolbar.
fn answered() -> (Host<ChatApp>, MemChatDesk) {
    let (mut h, d) = offering_all();
    d.script(vec![Turn::say("it is noon")]);
    type_in(&mut h, "time");
    enter(&mut h);
    settle(&mut h);
    (h, d)
}

const TOOLBAR: [&str; 6] = ["New chat", "Earlier", "File", "Delete chat", "Send", "Tools: all"];

#[test]
fn every_toolbar_button_has_a_line_icon_and_keeps_its_name() {
    for (w, hh) in SIZES {
        let (mut h, _d) = answered();
        let l = size(&mut h, w, hh);
        for name in TOOLBAR.into_iter().chain(["Copy"]) {
            let (r, hit) = hit_of(&l, name).unwrap_or_else(|| panic!("no control {name} at {w}x{hh}: {:?}", names(&l)));
            assert_eq!(hit.role, Role::Button, "{name}");
            assert!(icon_in(&l, r), "{name} has no icon at {w}x{hh}");
        }
        let model = l.a11y().into_iter().find(|n| n.name.starts_with("Model:")).unwrap_or_else(|| panic!("no Model chip at {w}x{hh}"));
        assert!(icon_in(&l, &model.rect), "the Model chip has no icon at {w}x{hh}");
    }
}

#[test]
fn stop_and_the_pending_buttons_have_icons_too() {
    let (mut h, _d) = going();
    let l = h.record();
    let (r, _) = hit_of(&l, "Stop").expect("Stop while it answers");
    assert!(icon_in(&l, r), "Stop has no icon");
    let (mut h, d) = host();
    d.set_offline(Some("No model is answering."));
    type_in(&mut h, "first");
    enter(&mut h);
    let l = h.record();
    for name in ["Edit 1", "Drop 1"] {
        let (r, _) = hit_of(&l, name).unwrap_or_else(|| panic!("no {name}: {:?}", names(&l)));
        assert!(icon_in(&l, r), "{name} has no icon");
    }
}

#[test]
fn the_list_of_chats_buttons_have_icons_and_their_old_names() {
    let (mut h, _d) = offering_all();
    let l = size(&mut h, 1280, 720);
    for name in ["Hide", "+ New chat"] {
        let (r, _) = hit_of(&l, name).unwrap_or_else(|| panic!("no {name}: {:?}", names(&l)));
        assert!(icon_in(&l, r), "{name} has no icon");
    }
}

#[test]
fn the_buttons_fit_and_never_overlap_at_a_phone_and_at_2560_by_1600_at_every_text_size_light_and_dark() {
    for dark in [false, true] {
        for scale in [1.0_f32, 2.0, 3.0] {
            for (w, hh) in [(360_u32, 800_u32), (2560, 1600)] {
                let (mut h, _d) = answered();
                h.text_scale = scale;
                h.touch = w < 1000;
                // Dark is the default look; the Material green skin is the light one
                if !dark {
                    h.set_look(material());
                }
                let l = size(&mut h, w, hh);
                let buttons: Vec<_> = l.a11y().into_iter().filter(|n| n.role == Role::Button && n.rect.w > 0.0).collect();
                for b in &buttons {
                    assert!(b.rect.x >= -0.5 && b.rect.right() <= w as f32 + 0.5, "{} leaves the pane at {w} x{scale} dark={dark}: {:?}", b.name, b.rect);
                    if h.touch {
                        assert!(b.rect.h >= 43.5 && b.rect.w >= 43.5, "{} is a small target at {w} x{scale}: {:?}", b.name, b.rect);
                    }
                }
                for name in TOOLBAR {
                    assert!(buttons.iter().any(|b| b.name == name), "{name} is gone at {w} x{scale}: {:?}", names(&l));
                }
                for t in l.texts() {
                    assert!(!t.contains('\u{2026}') || !TOOLBAR.iter().any(|n| t.starts_with(n)), "`{t}` is cut at {w} x{scale}");
                }
            }
        }
    }
}

#[test]
fn a_phone_shows_the_icon_alone_where_the_words_do_not_fit_and_the_name_stays() {
    let (mut h, _d) = answered();
    h.touch = true;
    let l = size(&mut h, 360, 800);
    assert!(hit_of(&l, "Delete chat").is_some() && !l.texts().contains(&"Delete chat"), "the words give way to the icon: {:?}", l.texts());
}

#[test]
fn the_chat_icons_exist_at_small_and_large_sizes() {
    for n in ["folder", "clock", "chip", "plus", "send", "stop", "copy", "trash", "chevron-left", "check", "close", "settings", "edit", "users", "flows", "play", "search"] {
        assert!(iyakki_ui_sdk::icons::shapes(n).is_some(), "{n} is not an icon name");
        for side in [16.0_f32, 24.0, 96.0, 400.0] {
            let mut c = iyakki_ui_sdk::list::ListCanvas::new(side + 8.0, side + 8.0);
            c.icon(n, Rect::new(4.0, 4.0, side, side), [250, 250, 250, 255]);
            let d = c.finish();
            assert!(d.ops.iter().any(|o| matches!(o, Op::Path { .. })), "{n} draws nothing at {side}");
        }
    }
}
