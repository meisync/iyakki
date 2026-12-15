//! The media key in the app contract (F-SDK-233): an app that does not play anything leaves the key to the shell (the default answers `false`), and an
//! app that does gets the key through the trait, so the shell needs no knowledge of which app is open.

use crate::app::{Flow, UiApp};
use crate::canvas::Canvas;
use crate::cx::UiCx;
use crate::event::UiEvent;
use crate::radio::MediaKey;

/// An app that says nothing about media keys.
struct Silent;

impl UiApp for Silent {
    fn id(&self) -> &'static str {
        "silent"
    }
    fn title(&self) -> String {
        "Silent".into()
    }
    fn event(&mut self, _: &UiEvent, _: &mut UiCx) -> Flow {
        Flow::Stay
    }
    fn view(&mut self, _: &mut dyn Canvas, _: &UiCx) {}
}

/// An app that plays: it counts the keys it was given and takes only play and pause.
struct Player(Vec<MediaKey>);

impl UiApp for Player {
    fn id(&self) -> &'static str {
        "player"
    }
    fn title(&self) -> String {
        "Player".into()
    }
    fn media_key(&mut self, k: MediaKey) -> bool {
        self.0.push(k);
        k == MediaKey::PlayPause
    }
    fn event(&mut self, _: &UiEvent, _: &mut UiCx) -> Flow {
        Flow::Stay
    }
    fn view(&mut self, _: &mut dyn Canvas, _: &UiCx) {}
}

#[test]
fn an_app_without_a_player_does_not_take_a_media_key_and_one_with_a_player_is_asked() {
    let mut s = Silent;
    for k in [MediaKey::PlayPause, MediaKey::Next, MediaKey::Prev, MediaKey::Stop] {
        assert!(!s.media_key(k), "{k:?}: the default leaves the key to the shell");
    }
    let mut p = Player(Vec::new());
    assert!(p.media_key(MediaKey::PlayPause));
    assert!(!p.media_key(MediaKey::Next), "the app says what it did not use");
    assert_eq!(p.0, vec![MediaKey::PlayPause, MediaKey::Next]);
}
