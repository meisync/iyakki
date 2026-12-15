//! The Bluetooth picker popup over the in-memory source: paired devices with Forget (and a confirm), nearby devices to pair, the number comparison,
//! the Scan button, the "Bluetooth settings" button, and a plain sentence for every refusal.

use super::*;
use crate::ui::Key;

fn near(addr: &str, name: &str, ok: bool) -> Near {
    Near { address: addr.into(), name: name.into(), bars: 3, pairable: ok, note: if ok { String::new() } else { "Only keyboards, mice and the like.".into() } }
}

fn paired(addr: &str, name: &str) -> Paired {
    Paired { address: addr.into(), name: name.into(), kind: "keyboard".into(), connected: false }
}

fn source() -> MemBtSource {
    let m = MemBtSource::new();
    m.set_paired(vec![paired("AA:00:00:00:00:01", "Keychron")]);
    m.set_near(vec![near("BB:00:00:00:00:02", "Pixel", true), near("BB:00:00:00:00:03", "TV", false)]);
    m
}

fn opened(m: &MemBtSource, manage: bool) -> BtPick {
    let mut p = BtPick::open(Box::new(m.clone()));
    p.set_manage(manage);
    assert_eq!(p.tick(), Out::None);
    p
}

fn text(p: &mut BtPick) -> String {
    let mut g = crate::gfx::Gfx::new(1024, 700);
    p.draw(&mut g, 1024, 700, 1.0);
    g.text_log.iter().map(|(_, _, s)| s.as_str()).collect::<Vec<_>>().join(" | ")
}

#[test]
fn paired_devices_come_first_then_the_nearby_ones() {
    let m = source();
    let p = opened(&m, true);
    assert_eq!(p.rows(), vec!["Keychron".to_string(), "Pixel".to_string(), "TV".to_string()]);
}

#[test]
fn a_paired_row_has_a_forget_button_and_forgetting_asks_first_then_uses_the_backend() {
    let m = source();
    let mut p = opened(&m, true);
    assert!(text(&mut p).contains("Forget"));
    assert_eq!(p.tab(TAB_FORGET), Out::None, "the first tap only asks");
    assert!(text(&mut p).contains("Forget Keychron? It must be paired again to be used."));
    assert!(m.calls().iter().all(|c| !c.starts_with("forget")));
    assert_eq!(p.tab(TAB_FORGET_YES), Out::Forgot("Keychron".into()));
    assert_eq!(m.calls().last().unwrap(), "forget AA:00:00:00:00:01");
    assert_eq!(p.rows().len(), 2, "the row is gone");
}

#[test]
fn cancelling_the_forget_card_forgets_nothing() {
    let m = source();
    let mut p = opened(&m, true);
    p.tab(TAB_FORGET);
    assert_eq!(p.tab(TAB_FORGET_NO), Out::None);
    assert!(m.calls().iter().all(|c| !c.starts_with("forget")));
    assert_eq!(p.rows().len(), 3);
}

#[test]
fn without_an_administrator_there_is_no_forget_and_no_settings_link() {
    let m = source();
    let mut p = opened(&m, false);
    let t = text(&mut p);
    assert!(!t.contains("Forget") && !t.contains("Bluetooth settings"), "{t}");
    assert_eq!(p.tab(TAB_FORGET), Out::None);
    assert_eq!(p.tab(TAB_SETTINGS), Out::None);
    assert!(m.calls().iter().all(|c| !c.starts_with("forget")));
}

#[test]
fn the_settings_button_asks_the_shell_to_close_and_open_the_bluetooth_page() {
    let m = source();
    let mut p = opened(&m, true);
    assert!(text(&mut p).contains("Bluetooth settings"));
    assert_eq!(p.tab(TAB_SETTINGS), Out::Settings);
}

#[test]
fn a_forget_that_fails_says_why_and_keeps_the_row() {
    let m = source();
    let mut p = opened(&m, true);
    m.fail_next_forget("the controller did not answer");
    p.tab(TAB_FORGET);
    assert_eq!(p.tab(TAB_FORGET_YES), Out::None);
    assert_eq!(p.msg.as_deref(), Some("the controller did not answer"));
    assert_eq!(p.rows().len(), 3);
}

#[test]
fn tapping_a_nearby_device_pairs_it_and_the_number_comparison_is_answered_in_the_popup() {
    let m = source();
    m.set_pair_script(vec![PairView::Compare("Pixel".into(), Some(123456)), PairView::Done(Ok("Pixel is paired.".into()))]);
    let mut p = opened(&m, true);
    assert_eq!(p.tab(TAB_ROW + 1), Out::None);
    assert_eq!(m.calls().last().unwrap(), "pair BB:00:00:00:00:02");
    p.tick();
    let t = text(&mut p);
    assert!(t.contains("123456") && t.contains("Pixel"), "{t}");
    p.tab(TAB_YES);
    assert_eq!(m.calls().last().unwrap(), "answer yes");
    assert_eq!(p.tick(), Out::Paired("Pixel".into()));
}

#[test]
fn a_refused_comparison_sends_no_and_a_failed_pairing_says_why() {
    let m = source();
    m.set_pair_script(vec![PairView::Compare("Pixel".into(), None), PairView::Done(Err("pairing failed: the device did not answer in time".into()))]);
    let mut p = opened(&m, true);
    p.tab(TAB_ROW + 1);
    p.tick();
    p.key(&Key::Esc);
    assert_eq!(m.calls().last().unwrap(), "answer no");
    assert_eq!(p.tick(), Out::None);
    assert_eq!(p.msg.as_deref(), Some("pairing failed: the device did not answer in time"));
}

#[test]
fn a_device_that_cannot_be_paired_here_says_why_and_is_not_asked() {
    let m = source();
    let mut p = opened(&m, true);
    p.tab(TAB_ROW + 2);
    assert_eq!(p.msg.as_deref(), Some("Only keyboards, mice and the like."));
    assert!(m.calls().iter().all(|c| !c.starts_with("pair")));
}

#[test]
fn a_typed_passkey_is_not_taken_here_the_popup_sends_the_person_to_settings() {
    let m = source();
    m.set_pair_script(vec![PairView::Type("Pixel".into())]);
    let mut p = opened(&m, true);
    p.tab(TAB_ROW + 1);
    p.tick();
    assert!(text(&mut p).contains("Type it in Bluetooth settings"));
}

#[test]
fn scan_looks_again_and_a_missing_controller_is_said_in_words() {
    let m = source();
    let mut p = opened(&m, true);
    let before = m.calls().iter().filter(|c| *c == "scan").count();
    p.tab(TAB_RESCAN);
    p.tick();
    assert_eq!(m.calls().iter().filter(|c| *c == "scan").count(), before + 1);
    let m = MemBtSource::new();
    m.set_absent("This computer has no Bluetooth.");
    let p = BtPick::open(Box::new(m));
    assert_eq!(p.msg.as_deref(), Some("This computer has no Bluetooth."));
}

#[test]
fn esc_closes_the_popup_and_the_close_button_too() {
    let m = source();
    let mut p = opened(&m, true);
    assert_eq!(p.key(&Key::Esc), Out::Close);
    assert_eq!(p.tab(TAB_CLOSE), Out::Close);
}
