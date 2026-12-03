//! The tests of the page keys (F-SDK-325) and of the deferred start of the WASM tile (F-SDK-329).

use super::*;
use iyakki_ui_sdk::runlog::MemRunLog;

#[test]
fn page_up_and_page_down_page_the_record_like_left_and_right_and_home_and_end_go_to_its_ends() {
    let mem = MemRunLog::demo();
    let mut h = host(&mem, 1280, 720);
    assert!(h.app.wants_all_keys(), "the host gives the app the keys it was never given before");
    assert_eq!(h.app.scroll, 0);
    press(&mut h, UiKey::PageDown);
    assert_eq!(h.app.scroll, PAGE_ROWS, "a page towards the end of the record, as Right does");
    press(&mut h, UiKey::PageDown);
    assert_eq!(h.app.scroll, 2 * PAGE_ROWS);
    press(&mut h, UiKey::PageUp);
    assert_eq!(h.app.scroll, PAGE_ROWS, "a page back, as Left does");
    press(&mut h, UiKey::Right);
    press(&mut h, UiKey::Left);
    assert_eq!(h.app.scroll, PAGE_ROWS, "the old keys still work");
    press(&mut h, UiKey::End);
    assert!(h.app.scroll > 1_000, "End goes to the end; the drawing cuts it to the last row");
    press(&mut h, UiKey::Home);
    assert_eq!(h.app.scroll, 0);
    press(&mut h, UiKey::PageUp);
    assert_eq!(h.app.scroll, 0, "a page back from the top stays at the top");
}

#[test]
fn page_keys_page_the_job_log_and_end_follows_it() {
    let mem = MemRunLog::demo();
    let mut h = host(&mem, 1280, 720);
    key(&mut h, 'j');
    press(&mut h, UiKey::Enter);
    let l = h.record();
    assert!(has_control(&l, "Close") && has_control(&l, "Copy log"), "the log is open: {:?}", names(&l));
    press(&mut h, UiKey::PageUp);
    assert!(h.app.open_log.as_ref().is_some_and(|o| o.scroll > 0), "a page towards older lines");
    press(&mut h, UiKey::End);
    assert_eq!(h.app.open_log.as_ref().map(|o| o.scroll), Some(0), "End follows the end of the log, as the Follow button");
    press(&mut h, UiKey::PageDown);
    assert_eq!(h.app.open_log.as_ref().map(|o| o.scroll), Some(0), "a page towards the end from the end stays there");
}

/// Where the record's line that starts with `start` is drawn: its left edge and its middle height.
fn line_at(l: &DisplayList, start: &str) -> (f32, f32, f32) {
    l.ops.iter().find_map(|o| if let Op::Text { x, y, size, text, .. } = o { text.starts_with(start).then_some((*x, *y + *size / 2.0, *size)) } else { None }).unwrap_or_else(|| panic!("no line {start}: {:?}", l.texts()))
}

#[test]
fn a_drag_over_the_record_selects_text_and_ctrl_c_puts_it_in_the_copy_slot_and_esc_clears_it() {
    use iyakki_ui_sdk::event::Mods;
    let mem = MemRunLog::demo();
    let mut h = host(&mem, 1280, 720);
    let l = h.record();
    let (x, y, size) = line_at(&l, "You: Tidy the notes folder");
    h.mouse(x + 1.0, y, Phase::Down, 0);
    h.mouse(x + 20.0, y, Phase::Move, 30);
    h.mouse(x + 12.0 * size, y, Phase::Move, 60);
    h.mouse(x + 12.0 * size, y, Phase::Up, 90);
    h.record();
    h.event(&UiEvent::KeyMod(UiKey::Char('c'), Mods::CTRL));
    let copied = mem.clipboard().expect("Ctrl+C copied the selection");
    assert!(!copied.is_empty() && "You: Tidy the notes folder".contains(&copied), "{copied:?}");
    assert!(calls_of(&mem, "copy") >= 1);
    // Esc clears the selection first and does not leave the screen
    assert_eq!(press(&mut h, UiKey::Esc), Flow::Stay);
    h.event(&UiEvent::KeyMod(UiKey::Char('c'), Mods::CTRL));
    assert_eq!(mem.clipboard().as_deref(), Some(copied.as_str()), "nothing is selected now, so nothing new was copied");
}

#[test]
fn ctrl_a_selects_the_whole_record_and_copy_gives_the_lines_joined() {
    use iyakki_ui_sdk::event::Mods;
    let mem = MemRunLog::demo();
    let mut h = host(&mem, 1280, 720);
    h.record();
    h.event(&UiEvent::KeyMod(UiKey::Char('a'), Mods::CTRL));
    h.event(&UiEvent::KeyMod(UiKey::Char('c'), Mods::CTRL));
    let all = mem.clipboard().expect("copied");
    assert!(all.contains("You: Tidy the notes folder") && all.contains("Answer: I left the files alone."), "{all}");
}

#[test]
fn a_deferred_app_asks_nothing_until_its_first_heartbeat_then_reads_the_runs() {
    let mem = MemRunLog::demo();
    let mut h = Host::new(RunLogApp::deferred(Box::new(mem.clone())), Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    assert!(mem.calls().is_empty(), "nothing is asked while the app is made: {:?}", mem.calls());
    h.tick(100);
    assert!(calls_of(&mem, "list") >= 1, "{:?}", mem.calls());
    assert!(has_text(&h.record(), "Tidy the notes folder"), "{:?}", h.record().texts());
}
