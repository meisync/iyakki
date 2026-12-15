//! Parity with the older tile (`iyakki-tile-doctor`): the same machine (one `MemDoctor` each) and the same keys give the same findings, the same
//! chosen finding, the same audit lines, the same requests to the shell, the same saves and the same questions put to the machine. The older tile
//! reads the machine through its own port (`iyakki_tile_api::doctor::DoctorPort`); the adapter below is that port over the SDK's in-memory one.

use std::path::{Path, PathBuf};

use iyakki_app_doctor::DoctorApp;
use iyakki_tile_api::doctor as api;
use iyakki_tile_doctor::{DoctorTile, NoPane};
use iyakki_ui_sdk::app::UiApp;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::doctor::{DoctorPort, MemDoctor};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_uikit::ui::{Event, Key};

struct Old(MemDoctor);

impl api::DoctorPort for Old {
    fn admin(&self) -> bool {
        self.0.clone().admin()
    }
    fn gather(&self) -> Vec<api::Finding> {
        self.0.clone().gather()
    }
    fn slow_job(&self) -> api::SlowJob {
        Box::new(|| Box::new(()) as api::SlowDone)
    }
    fn finish_slow(&self, _done: api::SlowDone) -> Vec<api::Finding> {
        let mut m = self.0.clone();
        m.slow_start();
        m.slow_answer().unwrap_or_default()
    }
    fn build_share(&self) -> String {
        self.0.clone().build_share()
    }
    fn share_dests(&self) -> Vec<api::Dest> {
        self.0.clone().share_dests()
    }
    fn save_share(&self, dir: &Path) -> Result<PathBuf, String> {
        let at = self.0.clone().share_dests().iter().position(|d| d.dir == dir).unwrap_or(99);
        self.0.clone().save_share(at).map(PathBuf::from)
    }
    fn audit(&self, action: &str, subject: &str) {
        DoctorPort::audit(&mut self.0.clone(), action, subject);
    }
    fn extend_devmode(&self, hours: u32) -> Result<i64, String> {
        self.0.clone().extend_devmode(hours).map(|_| 0)
    }
    fn stamp(&self, _unix: i64) -> String {
        "18:30".into()
    }
}

fn counts(m: &MemDoctor) -> Vec<String> {
    m.calls().into_iter().filter(|c| c != "slow_start").collect()
}

#[test]
fn the_same_keys_make_the_same_calls_audit_lines_requests_and_saves_in_both() {
    let (a, b) = (MemDoctor::demo(), MemDoctor::demo());
    for m in [&a, &b] {
        m.set_slow(vec![iyakki_ui_sdk::doctor::Finding { id: "model.down", severity: iyakki_ui_sdk::doctor::Severity::Warning, text: "x".into(), detail: String::new(), fix: None }]);
    }
    let old_port = Old(a.clone());
    let mut old = DoctorTile::new(&old_port);
    old.wait_checks(&old_port);
    let mut new = Host::new(DoctorApp::new(Box::new(b.clone())), Look::default(), Arrangement::single(1280, 900), Box::new(MemDock::knowing(&["doctor"])), Box::new(MemWallpaper::default()));
    new.tick(10);
    let script: [(Key, UiKey); 12] = [
        (Key::Down, UiKey::Down),
        (Key::Down, UiKey::Down),
        (Key::Enter, UiKey::Enter),
        (Key::Char('r'), UiKey::Char('r')),
        (Key::Up, UiKey::Up),
        (Key::Enter, UiKey::Enter),
        (Key::Char('s'), UiKey::Char('s')),
        (Key::Char('s'), UiKey::Char('s')),
        (Key::Char('s'), UiKey::Char('s')),
        (Key::Esc, UiKey::Esc),
        (Key::Down, UiKey::Down),
        (Key::Enter, UiKey::Enter),
    ];
    let mut requests = (Vec::new(), Vec::new());
    for (ok, nk) in script {
        old.handle(&Event::Key(ok), &old_port, &mut NoPane);
        old.wait_checks(&old_port);
        new.event(&UiEvent::Key(nk));
        new.tick(10);
        assert_eq!(old.sel, new.app.chosen(), "the same finding is chosen after {nk:?}");
        assert_eq!(old.found.iter().map(|f| f.id).collect::<Vec<_>>(), new.app.findings().iter().map(|f| f.id).collect::<Vec<_>>(), "the same findings after {nk:?}");
        assert_eq!(old.preview.is_some(), new.app.share_open(), "the share preview is open in both or in neither after {nk:?}");
        requests.0.extend(old.take_request());
        requests.1.extend(new.app.take_request());
    }
    assert_eq!(requests.0, requests.1, "the same requests to the shell");
    assert_eq!(a.audit(), b.audit(), "the same audit lines in the same order");
    assert_eq!(counts(&a), counts(&b), "the same questions put to the machine");
    assert_eq!(a.saved(), b.saved(), "the same saves");
    assert!(!a.saved().is_empty() && !a.audit().is_empty());
}

#[test]
fn the_two_say_the_same_hint_for_the_findings_apart_from_the_manual_tab() {
    let old = DoctorTile::new(&Old(MemDoctor::demo()));
    let new = DoctorApp::new(Box::new(MemDoctor::demo()));
    let strip = |s: String| s.replace(" · m manual tests", "");
    assert_eq!(strip(old.hint()).replace(" · Esc back", ""), new.hint().replace(" · Esc back", ""));
}
