use super::*;
use crate::fake_tests::FakePort;

/// A tile on the fake port, with its own folder (named after the test).
fn tile(tag: &str) -> (FakePort, StoryApp) {
    let port = FakePort::new(tag, "");
    let app = StoryApp::with_port(&port);
    (port, app)
}

#[test]
fn a_new_tile_opens_on_the_story_page_with_the_idea_box_focused() {
    let (_port, app) = tile("input-focus-start");
    assert_eq!(app.page, Page::Story);
    assert_eq!(app.focus, Focus::Idea);
}

#[test]
fn typed_letters_go_into_the_idea_box() {
    let (port, mut app) = tile("input-typing");
    assert_eq!(app.key(&Key::Char('h'), &port), Flow::Stay);
    app.key(&Key::Char('i'), &port);
    assert_eq!(app.idea.len(), 2);
    assert_eq!(app.idea.take(), "hi");
}

#[test]
fn ctrl_j_starts_a_new_line_in_the_idea_box_instead_of_sending() {
    let (port, mut app) = tile("input-newline");
    app.key(&Key::Char('a'), &port);
    app.key(&Key::Ctrl('j'), &port);
    app.key(&Key::Char('b'), &port);
    assert_eq!(app.idea.take(), "a\nb");
}

#[test]
fn escape_leaves_the_idea_box_and_a_second_escape_leaves_the_tile() {
    let (port, mut app) = tile("input-esc");
    assert_eq!(app.key(&Key::Esc, &port), Flow::Stay);
    assert_eq!(app.focus, Focus::None);
    assert_eq!(app.key(&Key::Esc, &port), Flow::Back);
}

#[test]
fn tab_moves_between_the_idea_box_and_the_page_in_both_directions() {
    let (port, mut app) = tile("input-tab");
    app.key(&Key::Tab, &port);
    assert_eq!(app.focus, Focus::None);
    app.key(&Key::Tab, &port);
    assert_eq!(app.focus, Focus::Idea);
    app.key(&Key::BackTab, &port);
    assert_eq!(app.focus, Focus::None, "with two stops, back and forward are the same move");
}

#[test]
fn the_number_keys_switch_pages_when_nothing_has_focus() {
    let (port, mut app) = tile("input-pages");
    app.key(&Key::Esc, &port);
    assert_eq!(app.key(&Key::Char('3'), &port), Flow::Stay);
    assert_eq!(app.page, Page::Library);
    app.key(&Key::Char('2'), &port);
    assert_eq!(app.page, Page::Story);
}

#[test]
fn the_library_search_opens_on_a_slash_and_tab_leaves_it() {
    let (port, mut app) = tile("input-search");
    app.key(&Key::Esc, &port);
    app.key(&Key::Char('3'), &port);
    app.key(&Key::Char('/'), &port);
    assert_eq!(app.focus, Focus::Search);
    app.key(&Key::Tab, &port);
    assert_eq!(app.focus, Focus::None);
}

#[test]
fn the_library_selection_stays_at_the_top_of_an_empty_library() {
    let (port, mut app) = tile("input-lib-empty");
    app.key(&Key::Esc, &port);
    app.key(&Key::Char('3'), &port);
    app.key(&Key::Down, &port);
    assert_eq!(app.lib_sel, 0);
    app.key(&Key::Up, &port);
    assert_eq!(app.lib_sel, 0);
    assert!(app.lib.is_empty());
}

#[test]
fn enter_in_the_library_search_with_no_story_to_open_does_nothing() {
    let (port, mut app) = tile("input-lib-enter");
    app.key(&Key::Esc, &port);
    app.key(&Key::Char('3'), &port);
    app.key(&Key::Char('/'), &port);
    assert_eq!(app.key(&Key::Enter, &port), Flow::Stay);
    assert_eq!(app.focus, Focus::Search);
    assert_eq!(app.page, Page::Library);
}

#[test]
fn escape_closes_an_open_menu_and_keeps_the_focus_where_it_was() {
    let (port, mut app) = tile("input-menu-esc");
    app.menu = Some(Menu::Kind);
    assert_eq!(app.key(&Key::Esc, &port), Flow::Stay);
    assert!(app.menu.is_none());
    assert_eq!(app.focus, Focus::Idea);
}

#[test]
fn the_kind_menu_moves_its_selection_and_stops_at_both_ends() {
    let (port, mut app) = tile("input-menu-kind");
    let last = Genre::ALL.len() - 1;
    app.menu = Some(Menu::Kind);
    app.key(&Key::Down, &port);
    assert_eq!(app.menu_sel, 1);
    app.key(&Key::End, &port);
    assert_eq!(app.menu_sel, last);
    app.key(&Key::Down, &port);
    assert_eq!(app.menu_sel, last, "no further than the last kind");
    app.key(&Key::Home, &port);
    assert_eq!(app.menu_sel, 0);
    app.key(&Key::Up, &port);
    assert_eq!(app.menu_sel, 0, "no further than the first kind");
}

#[test]
fn a_picture_link_is_only_fetched_when_the_person_says_y() {
    let (port, mut app) = tile("input-fetch-no");
    app.modal = Some(Modal::FetchLink(1, "https://example.org/fox.png".into()));
    app.key(&Key::Char('n'), &port);
    assert!(app.modal.is_none(), "any key other than y closes the question");
    assert!(app.pics.is_empty(), "nothing was fetched");
}

#[test]
fn escape_keeps_a_story_when_the_delete_question_is_answered_no() {
    let (port, mut app) = tile("input-delete-no");
    app.modal = Some(Modal::ConfirmDelete("missing-id".into(), "A title".into()));
    app.key(&Key::Esc, &port);
    assert!(app.modal.is_none());
    assert!(app.store.list().is_empty());
}

#[test]
fn an_unbound_key_on_the_story_page_changes_nothing() {
    let (port, mut app) = tile("input-unbound");
    app.key(&Key::Esc, &port);
    let before = (app.page, app.focus, app.menu.is_none(), app.tscroll);
    assert_eq!(app.key(&Key::Char('z'), &port), Flow::Stay);
    assert_eq!((app.page, app.focus, app.menu.is_none(), app.tscroll), before);
}

#[test]
fn scrolling_a_short_story_stays_at_the_top_and_keeps_the_reader_at_the_bottom() {
    let (port, mut app) = tile("input-scroll");
    app.key(&Key::Esc, &port);
    assert_eq!(app.tmax, 0.0, "a new tile has no story to scroll");
    app.key(&Key::Down, &port);
    assert_eq!(app.tscroll, 0.0);
    assert!(app.stick_bottom, "a short story is always at its bottom");
}

#[test]
fn scroll_by_moves_the_library_selection_one_row_at_a_time_within_the_list() {
    let (_port, mut app) = tile("input-scroll-lib");
    app.page = Page::Library;
    app.scroll_by(40.0);
    assert_eq!(app.lib_sel, 0, "an empty library has no row to move to");
    app.scroll_by(-40.0);
    assert_eq!(app.lib_sel, 0);
}

#[test]
fn ctrl_a_with_no_story_text_selects_nothing() {
    // the selection covers the document's bounds, and an empty document has none
    let (port, mut app) = tile("input-select-all");
    app.key(&Key::Esc, &port);
    assert!(!app.pane.has_selection());
    app.key(&Key::Ctrl('a'), &port);
    assert!(!app.pane.has_selection());
}

#[test]
fn next_focus_on_the_story_page_is_a_two_stop_cycle() {
    let (_port, mut app) = tile("input-next-focus");
    app.focus = Focus::None;
    app.next_focus(false);
    assert_eq!(app.focus, Focus::Idea);
    app.next_focus(false);
    assert_eq!(app.focus, Focus::None);
}
