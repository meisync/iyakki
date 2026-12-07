//! F-SDK-9947: the shell's one line that tells the key reader whether the open tile takes Ctrl+Tab as its walk key (`app_wants_walk` after each dispatch).
//! The wiring existed before this file (it had no test of its own); the file proves it. The switch is one process-wide flag that any other shell test
//! also resets, so each check looks up to 200 times instead of once.

use super::tests::*;
use super::*;

struct Walker(bool);

impl App for Walker {
    fn title(&self) -> &'static str {
        "WALKER"
    }
    fn icon(&self) -> Icon {
        Icon::Chat
    }
    fn accent(&self) -> [u8; 4] {
        [10, 200, 10, 255]
    }
    fn hint(&self) -> String {
        "walk".into()
    }
    fn handle(&mut self, _ev: &Event, _cx: &AppCx) -> Flow {
        Flow::Stay
    }
    fn render(&mut self, _g: &mut Gfx, _area: R, _s: f32, _cx: &AppCx, _tick: u64) {}
    fn wants_walk(&self) -> bool {
        self.0
    }
}

fn seen(sh: &mut Shell, want: bool) -> bool {
    for _ in 0..200 {
        sh.handle(&Event::Tick);
        if crate::input::walk_passthrough() == want {
            return true;
        }
    }
    false
}

#[test]
fn the_shell_tells_the_key_reader_to_give_ctrl_tab_only_while_a_tile_that_opted_in_is_open() {
    let (mut sh, _) = shell_with_users("walkkey");
    login(&mut sh, "root", "rootpass12");
    assert!(!sh.app_wants_walk(), "the launcher does not take it");
    sh.show_app_for_test(Box::new(Walker(true)), PApp::Browser);
    assert!(sh.app_wants_walk(), "a tile that opted in takes it");
    assert!(seen(&mut sh, true), "after a dispatch the key reader is told: yes");
    sh.show_app_for_test(Box::new(Walker(false)), PApp::Data);
    assert!(!sh.app_wants_walk());
    assert!(seen(&mut sh, false), "another tile: the key reader is told: no, plain Tab as before");
    sh.show_app_for_test(Box::new(Walker(true)), PApp::Calendar);
    assert!(seen(&mut sh, true));
    key(&mut sh, Key::Ctrl('M')); // to the background: the launcher is in front again
    assert!(seen(&mut sh, false), "with no tile in front the flag is cleared");
}
