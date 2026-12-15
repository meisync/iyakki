//! The shared Close card (F-SHELL-68): a tile that holds a draft or a running job answers `unsaved_work`, and the header's Back, Home and the
//! tile's own Esc then open one question (Save, Discard, Keep working) before the tile lets go. A fake tile stands in for the real ones so the
//! card is tested apart from any tile's own form; the real tiles that answer are tested in their own crates.

use std::cell::Cell;
use std::rc::Rc;

use super::tests::*;
use super::*;
use crate::apps::{App, AppCx, Unsaved};

/// A tile with a draft that can be switched on and off by the test, and that counts its saves.
struct Draft {
    dirty: Rc<Cell<bool>>,
    can_save: bool,
    saved: Rc<Cell<u32>>,
    save_fails: bool,
    esc_leaves: bool,
}

impl App for Draft {
    fn title(&self) -> &'static str {
        "DRAFT"
    }
    fn icon(&self) -> crate::gfx::Icon {
        crate::gfx::Icon::Clipboard
    }
    fn accent(&self) -> [u8; 4] {
        [80, 160, 220, 255]
    }
    fn hint(&self) -> String {
        "Esc leaves".into()
    }
    fn handle(&mut self, ev: &Event, _cx: &AppCx) -> Flow {
        if self.esc_leaves && matches!(ev, Event::Key(Key::Esc)) {
            return Flow::Back;
        }
        Flow::Stay
    }
    fn unsaved_work(&self) -> Option<Unsaved> {
        self.dirty.get().then(|| Unsaved { what: "The note you are writing".into(), can_save: self.can_save })
    }
    fn save_work(&mut self, _cx: &AppCx) -> Result<(), String> {
        if self.save_fails {
            return Err("The disk is full.".into());
        }
        self.saved.set(self.saved.get() + 1);
        self.dirty.set(false);
        Ok(())
    }
    fn render(&mut self, _g: &mut Gfx, _area: R, _s: f32, _cx: &AppCx, _tick: u64) {}
}

fn rig(tag: &str, can_save: bool, save_fails: bool, esc_leaves: bool) -> (Shell, Gfx, Rc<Cell<bool>>, Rc<Cell<u32>>) {
    let (mut sh, _) = shell_with_users(tag);
    login(&mut sh, "root", "rootpass12");
    let (dirty, saved) = (Rc::new(Cell::new(true)), Rc::new(Cell::new(0)));
    sh.screen = Screen::App(Box::new(Draft { dirty: dirty.clone(), can_save, saved: saved.clone(), save_fails, esc_leaves }), PApp::Sample);
    let mut g = Gfx::new(1280, 720);
    sh.render(&mut g);
    (sh, g, dirty, saved)
}

fn names(sh: &Shell) -> Vec<String> {
    sh.hits().iter().map(|h| h.label.to_string()).collect()
}

#[test]
fn back_with_a_draft_opens_the_card_and_cancel_keeps_the_tile_and_the_draft() {
    let (mut sh, mut g, dirty, saved) = rig("cc-cancel", true, false, false);
    sh.handle(&Event::Tab(volbar_impl::BACK_TAB));
    assert!(sh.close_card_open(), "the question is up");
    assert_eq!(sh.screen_name().as_str(), "app:sample", "and the tile stays");
    sh.render(&mut g);
    let n = names(&sh);
    assert!(["Save", "Discard", "Keep working"].iter().all(|b| n.iter().any(|x| x == b)), "three answers are buttons: {n:?}");
    // Esc is Cancel: nothing leaves, nothing is lost, nothing is saved
    sh.handle(&Event::Key(Key::Esc));
    assert!(!sh.close_card_open());
    assert_eq!((sh.screen_name().as_str(), dirty.get(), saved.get()), ("app:sample", true, 0));
}

#[test]
fn save_saves_then_leaves_and_discard_leaves_without_saving() {
    let (mut sh, _g, dirty, saved) = rig("cc-save", true, false, false);
    sh.handle(&Event::Tab(volbar_impl::BACK_TAB));
    sh.handle(&Event::Key(Key::Char('s')));
    assert_eq!((sh.screen_name().as_str(), saved.get(), dirty.get()), ("launcher", 1, false), "saved once, then left");
    let (mut sh, _g, dirty, saved) = rig("cc-discard", true, false, false);
    sh.handle(&Event::Tab(volbar_impl::BACK_TAB));
    sh.handle(&Event::Key(Key::Char('d')));
    assert_eq!((sh.screen_name().as_str(), saved.get(), dirty.get()), ("launcher", 0, true), "left, nothing saved");
}

#[test]
fn a_save_that_fails_keeps_the_tile_open_and_says_why() {
    let (mut sh, _g, dirty, _saved) = rig("cc-fail", true, true, false);
    sh.handle(&Event::Tab(volbar_impl::BACK_TAB));
    sh.handle(&Event::Key(Key::Char('s')));
    assert_eq!((sh.screen_name().as_str(), dirty.get(), sh.close_card_open()), ("app:sample", true, false), "nothing was lost");
}

#[test]
fn a_tile_that_cannot_save_offers_only_discard_and_keep_working() {
    let (mut sh, mut g, _dirty, saved) = rig("cc-nosave", false, false, false);
    sh.handle(&Event::Tab(volbar_impl::BACK_TAB));
    sh.render(&mut g);
    let n = names(&sh);
    assert!(!n.iter().any(|x| x == "Save") && n.iter().any(|x| x == "Discard") && n.iter().any(|x| x == "Keep working"), "{n:?}");
    // the Save key does nothing when there is no Save
    sh.handle(&Event::Key(Key::Char('s')));
    assert!(sh.close_card_open() && saved.get() == 0);
}

#[test]
fn home_and_the_tiles_own_esc_ask_the_same_question_and_a_clean_tile_leaves_at_once() {
    // the tile's own Esc (Flow::Back) is held back by the same card
    let (mut sh, _g, _d, _s) = rig("cc-esc", true, false, true);
    sh.handle(&Event::Key(Key::Esc));
    assert!(sh.close_card_open() && sh.screen_name() == "app:sample");
    // Home asks it too
    let (mut sh, _g, _d, _s) = rig("cc-home", true, false, false);
    assert!(!sh.app_may_leave() && sh.close_card_open());
    // nothing to lose: Back leaves with no question
    let (mut sh, _g, dirty, _s) = rig("cc-clean", true, false, false);
    dirty.set(false);
    sh.handle(&Event::Tab(volbar_impl::BACK_TAB));
    assert!(!sh.close_card_open());
    assert_eq!(sh.screen_name().as_str(), "launcher");
}

/// Press the button called `label` on the screen the way a finger or mouse does (the middle of its rectangle).
fn press(sh: &mut Shell, label: &str) {
    let r = sh.hits().iter().find(|h| h.label == label).unwrap_or_else(|| panic!("no button {label}")).rect;
    sh.handle(&Event::MouseDown((r.x + r.w / 2.0) as i32, (r.y + r.h / 2.0) as i32));
}

#[test]
fn the_buttons_of_the_card_work_by_mouse_keep_working_stays_and_discard_leaves() {
    let (mut sh, mut g, dirty, saved) = rig("cc-mouse", true, false, false);
    sh.handle(&Event::Tab(volbar_impl::BACK_TAB));
    sh.render(&mut g);
    press(&mut sh, "Keep working");
    assert_eq!((sh.close_card_open(), sh.screen_name().as_str(), dirty.get(), saved.get()), (false, "app:sample", true, 0));
    // the draft is still there, so Back asks again
    sh.handle(&Event::Tab(volbar_impl::BACK_TAB));
    assert!(sh.close_card_open(), "asked again");
    sh.render(&mut g);
    press(&mut sh, "Discard");
    assert_eq!((sh.close_card_open(), sh.screen_name().as_str(), saved.get()), (false, "launcher", 0));
}

#[test]
fn the_save_button_by_mouse_saves_once_and_leaves() {
    let (mut sh, mut g, dirty, saved) = rig("cc-mouse-save", true, false, false);
    sh.handle(&Event::Tab(volbar_impl::BACK_TAB));
    sh.render(&mut g);
    press(&mut sh, "Save");
    assert_eq!((sh.screen_name().as_str(), saved.get(), dirty.get()), ("launcher", 1, false));
}

#[test]
fn while_the_card_is_open_other_keys_do_not_answer_it_and_k_keeps_working() {
    let (mut sh, _g, dirty, saved) = rig("cc-otherkeys", true, false, false);
    sh.handle(&Event::Tab(volbar_impl::BACK_TAB));
    for c in ['x', 'q', 'y', ' '] {
        sh.handle(&Event::Key(Key::Char(c)));
        assert!(sh.close_card_open(), "{c:?} must not answer the question");
    }
    assert_eq!((sh.screen_name().as_str(), dirty.get(), saved.get()), ("app:sample", true, 0));
    sh.handle(&Event::Key(Key::Char('k')));
    assert!(!sh.close_card_open() && sh.screen_name() == "app:sample" && dirty.get());
}

#[test]
fn a_draft_that_is_gone_before_the_answer_means_the_next_back_leaves_with_no_question() {
    let (mut sh, _g, dirty, _s) = rig("cc-gone", true, false, false);
    sh.handle(&Event::Tab(volbar_impl::BACK_TAB));
    sh.handle(&Event::Key(Key::Esc));
    dirty.set(false);
    sh.handle(&Event::Tab(volbar_impl::BACK_TAB));
    assert!(!sh.close_card_open());
    assert_eq!(sh.screen_name().as_str(), "launcher");
}
