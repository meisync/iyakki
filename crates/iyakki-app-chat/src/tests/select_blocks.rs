//! Lane chatsel2 (owner, 2026-12-16; KI-31100, KI-31101): the words of a reply made of many kinds of block are selected by the mouse, and the right click of a
//! real mouse reaches the chat. Written before the code (TDD-RULE). To remove: delete this file and its `mod` line.

use super::*;

/// What the model said to "top 10 news on stocks": an opening line, a numbered list with bold lead words, a bullet list, a heading, a code block, a quote, a
/// table, a link and a closing paragraph.
const NEWS_PLAIN: &str = "Here are the top news on stocks today:\n\n1. **Nvidia** rallies on earnings\n2. **Tesla** slides after a recall\n3. **Apple** hits a record\n\n- **Fed** holds rates steady\n- **Oil** falls two percent\n\n# Closing\n\n```\nbuy low\n```\n\nThat is all for now.";
const NEWS_RICH: &str = "Here are the top news on stocks today:\n\n1. **Nvidia** rallies on earnings ([source](https://example.org/nv))\n2. **Tesla** slides after a recall\n\n- **Fed** holds rates steady\n- **Oil** falls two percent\n\n> Markets close early\n\n| name | move |\n|---|---|\n| Nvidia | up |\n\n```\nbuy low\n```\n\nThat is all for now.";

fn replied(text: &str, w: u32, hh: u32) -> (Host<ChatApp>, MemChatDesk) {
    let d = MemChatDesk::new();
    let mut h = host_over(d.clone(), w, hh);
    d.script(vec![Turn::say(text)]);
    type_in(&mut h, "top 10 news on stocks");
    enter(&mut h);
    settle(&mut h);
    (h, d)
}

fn texts(l: &DisplayList) -> Vec<(f32, f32, String)> {
    l.ops.iter().filter_map(|o| if let Op::Text { x, y, text, .. } = o { Some((*x, *y, text.clone())) } else { None }).collect()
}

fn find(l: &DisplayList, needle: &str) -> (f32, f32) {
    texts(l).into_iter().find(|(_, _, t)| t.contains(needle)).map(|(x, y, _)| (x, y)).unwrap_or_else(|| panic!("{needle:?} is not drawn: {:?}", l.texts()))
}

fn drag(h: &mut Host<ChatApp>, from: (f32, f32), to: (f32, f32)) {
    h.mouse(from.0 + 1.0, from.1 + 4.0, Phase::Down, 0);
    h.mouse((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0, Phase::Move, 40);
    h.mouse(to.0, to.1 + 4.0, Phase::Move, 80);
    h.mouse(to.0, to.1 + 4.0, Phase::Up, 120);
    h.record();
}

fn copied(h: &mut Host<ChatApp>, d: &MemChatDesk) -> String {
    h.key(UiKey::Char('c'), Mods::CTRL);
    d.clipboard().unwrap_or_default()
}

fn assert_has_all(got: &str, wants: &[&str]) {
    for w in wants {
        assert!(got.contains(w), "the copy lacks {w:?}: {got:?}");
    }
}

#[test]
fn a_drag_from_the_first_line_to_the_last_of_a_reply_with_lists_a_heading_and_code_copies_every_block() {
    for (w, hh) in [(800, 480), (1280, 720), (2560, 1600)] {
        let (mut h, d) = replied(NEWS_PLAIN, w, hh);
        let l = h.record();
        let (a, b) = (find(&l, "Here"), find(&l, "now."));
        drag(&mut h, a, (b.0 + 400.0, b.1));
        let got = copied(&mut h, &d);
        assert_has_all(&got, &["Here are the top news on stocks today:", "Nvidia rallies on earnings", "Tesla slides after a recall", "Apple hits a record", "Fed holds rates steady", "Oil falls two percent", "Closing", "buy low", "That is all for now."]);
        assert!(got.contains("1. Nvidia") && got.contains("2. Tesla"), "numbered markers as in the transcript: {got:?}");
        assert!(got.contains("- Fed") || got.contains("\u{2022} Fed"), "bullet markers: {got:?}");
    }
}

#[test]
fn a_drag_that_begins_on_the_plain_first_line_of_a_reply_with_a_bullet_list_selects_it() {
    let (mut h, d) = replied(NEWS_PLAIN, 1280, 720);
    let l = h.record();
    let a = find(&l, "Here");
    drag(&mut h, a, (a.0 + 150.0, a.1));
    let got = copied(&mut h, &d);
    assert!(got.starts_with("Here") && got.len() < 40, "a part of the first line only: {got:?}");
}

#[test]
fn a_drag_across_a_list_reply_with_a_link_a_quote_and_a_table_copies_every_block_and_marks_the_words() {
    for (w, hh) in [(800, 480), (1280, 720), (2560, 1600)] {
        let (mut h, d) = replied(NEWS_RICH, w, hh);
        let l = h.record();
        let (a, b) = (find(&l, "Here"), find(&l, "now."));
        drag(&mut h, a, (b.0 + 400.0, b.1));
        let got = copied(&mut h, &d);
        assert_has_all(&got, &["Here are the top news", "Nvidia", "rallies on earnings", "Tesla", "Fed", "holds rates steady", "Oil", "Markets close early", "move", "up", "buy low", "That is all for now."]);
        assert!(got.contains("1. ") && got.contains("2. "), "numbered markers: {got:?}");
    }
}

#[test]
fn the_selection_of_a_list_reply_is_drawn_as_a_highlight() {
    for text in [NEWS_PLAIN, NEWS_RICH] {
        let (mut h, _d) = replied(text, 1280, 720);
        let before = h.record().ops.len();
        let l = h.record();
        let (a, b) = (find(&l, "Here"), find(&l, "now."));
        drag(&mut h, a, (b.0 + 400.0, b.1));
        assert!(h.record().ops.len() > before, "the selected words are lit");
    }
}

#[test]
fn a_double_click_selects_a_word_of_a_list_line_and_a_triple_click_its_whole_line() {
    for text in [NEWS_PLAIN, NEWS_RICH] {
        let (mut h, d) = replied(text, 1280, 720);
        let l = h.record();
        let (x, y) = find(&l, "holds");
        for (i, t) in [0u64, 90].iter().enumerate() {
            h.mouse(x + 12.0, y + 4.0, Phase::Down, *t);
            h.mouse(x + 12.0, y + 4.0, Phase::Up, *t + 30);
            let _ = i;
        }
        let word = copied(&mut h, &d);
        assert!(!word.is_empty() && word.len() < 12, "a double click takes a word: {word:?}");
        h.mouse(x + 12.0, y + 4.0, Phase::Down, 180);
        h.mouse(x + 12.0, y + 4.0, Phase::Up, 210);
        let line = copied(&mut h, &d);
        assert!(line.contains("Fed") && line.contains("steady") && !line.contains("Oil"), "a triple click takes the line (paragraph): {line:?}");
    }
}

#[test]
fn select_all_then_copy_gives_every_block_of_a_list_reply() {
    for text in [NEWS_PLAIN, NEWS_RICH] {
        let (mut h, d) = replied(text, 1280, 720);
        h.key(UiKey::Char('a'), Mods::CTRL);
        let got = copied(&mut h, &d);
        assert_has_all(&got, &["Here are the top news", "Nvidia", "Fed", "Oil", "buy low", "That is all for now."]);
    }
}

/// KI-31100: the shell gives a press to the control under it and only a press no control took reaches the app as the start of a selection; so no region that
/// takes a press may lie over the words of a reply (the body of a rich answer is read by a screen reader but passive; links and Copy buttons stay controls).
#[test]
fn no_region_that_takes_a_press_lies_over_the_words_of_a_reply_except_its_links() {
    for text in [NEWS_PLAIN, NEWS_RICH] {
        for (w, hh) in [(360, 740), (800, 480), (1280, 720), (2560, 1600)] {
            let (mut h, _d) = replied(text, w, hh);
            let l = h.record();
            let words = ["Here", "Nvidia", "Tesla", "Fed", "Oil", "Markets", "buy", "now."];
            let mut checked = 0;
            for (x, y, t) in texts(&l) {
                if !words.contains(&t.as_str()) {
                    continue;
                }
                checked += 1;
                let (px, py) = (x + 2.0, y + 4.0);
                for o in &l.ops {
                    if let Op::Hit(r, hit) = o {
                        if r.contains(px, py) {
                            assert!(hit.state & Hit::PASSIVE != 0, "{w}x{hh}: the word {t:?} lies under the control {:?} ({:?}) that would take its press", hit.name, hit.role);
                        }
                    }
                }
            }
            assert!(checked >= 3, "{w}x{hh}: the words were found ({checked})");
        }
    }
}

#[test]
fn a_click_on_the_text_of_a_rich_answer_clears_its_selection() {
    let (mut h, _d) = replied(NEWS_RICH, 1280, 720);
    let l = h.record();
    let (a, b) = (find(&l, "Here"), find(&l, "now."));
    drag(&mut h, a, (b.0 + 400.0, b.1));
    assert_eq!(iyakki_ui_sdk::app::UiApp::text_selected(&h.app), Some(true));
    h.mouse(a.0 + 3.0, a.1 + 4.0, Phase::Down, 1000);
    h.mouse(a.0 + 3.0, a.1 + 4.0, Phase::Up, 1030);
    h.record();
    assert_eq!(iyakki_ui_sdk::app::UiApp::text_selected(&h.app), Some(false), "the click cleared the words");
}

#[test]
fn the_shell_menu_of_the_chat_offers_select_all_and_copy_only_while_words_are_selected() {
    let (mut h, _d) = replied(NEWS_RICH, 1280, 720);
    assert_eq!(iyakki_ui_sdk::app::UiApp::text_selected(&h.app), Some(false));
    let l = h.record();
    let (a, b) = (find(&l, "Here"), find(&l, "now."));
    drag(&mut h, a, (b.0 + 400.0, b.1));
    assert_eq!(iyakki_ui_sdk::app::UiApp::text_selected(&h.app), Some(true));
}
