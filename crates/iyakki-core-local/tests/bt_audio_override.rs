//! The program that draws the screen has no Bluetooth listeners of its own: it hands the core's route to `LocalOs`, and every page asks that.
use std::sync::Arc;

use iyakki_core_api::btaudio::{AudioView, BtAudio};
use iyakki_core_api::Os;

struct FromTheCore;
impl BtAudio for FromTheCore {
    fn receive_view(&self) -> AudioView {
        AudioView { ready: true, why_not: "from the core".into(), ..Default::default() }
    }
}

#[test]
fn once_the_core_route_is_given_the_local_os_answers_through_it() {
    let os = iyakki_core_local::LocalOs::system();
    assert_ne!(os.bt_audio().receive_view().why_not, "from the core");
    iyakki_core_local::btaudio::set_route_provider(|| Some(Arc::new(FromTheCore) as Arc<dyn BtAudio>));
    assert_eq!(os.bt_audio().receive_view().why_not, "from the core");
}
