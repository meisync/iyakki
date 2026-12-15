//! WIDGETS (the component test bench) on the UI SDK, the shell's side: the app's `ReportPort` over the core's app data for the signed-in person. The app is
//! the crate `iyakki-app-widgets`; the tile that carries it is `sdk_apps::WidgetsTile`, the person's choice under the id `widgets`
//! (`display_sdk_apps_set` with app `widgets`, Settings, Appearance, key B), which opens in place of SAMPLE.
//!
//! The reports, the marks and the summary are files of the app's own data folder (`reports/<date>-<n>.json`, `reports/<date>-<n>.md`, `marks.txt`,
//! `summary.md`), written through the core's `app_data` so the person's own folder layout and the core's limits apply (64 KB for one file, 256 KB for all of
//! them: the Reports page can delete a report to make room). The app never opens a file; nothing is sent anywhere.

use std::sync::Arc;

use iyakki_app_widgets::port::ReportPort;
use iyakki_core_api::Core;

/// The app id the files are kept under.
pub const APP: &str = iyakki_app_widgets::ID;

pub struct CoreReportPort {
    core: Arc<dyn Core>,
    user: String,
    open: CoreOpenPort,
}

impl CoreReportPort {
    pub fn new(core: Arc<dyn Core>, user: &str) -> CoreReportPort {
        CoreReportPort { open: CoreOpenPort { core: core.clone(), user: user.to_string() }, core, user: user.to_string() }
    }
}

/// F-SDK-3904, the shell's hook for a link of a dialog: the core is asked (it checks the address and makes the card), and only after the person's yes the
/// address the core gives back is handed to the shell, which opens the BROWSER on it (`appopen`, the same queue the chat's links use). The app never opens
/// anything itself; with a core that does not serve the call the app gets the core's sentence and nothing opens.
pub struct CoreOpenPort {
    core: Arc<dyn Core>,
    user: String,
}

impl CoreOpenPort {
    pub fn new(core: Arc<dyn Core>, user: &str) -> CoreOpenPort {
        CoreOpenPort { core, user: user.to_string() }
    }
}

impl iyakki_ui_sdk::openaddress::OpenAddressPort for CoreOpenPort {
    fn ask(&mut self, app: &str, address: &str) -> Result<iyakki_ui_sdk::openaddress::OpenCard, String> {
        let c = self.core.open_address().ask(&self.user, app, address)?;
        Ok(iyakki_ui_sdk::openaddress::OpenCard { id: c.id, words: c.words, address: c.address, warn: c.warn })
    }
    fn answer(&mut self, id: &str, allow: bool) -> Result<Option<String>, String> {
        self.core.open_address().answer(&self.user, id, allow)
    }
    fn open(&mut self, address: &str) -> Result<(), String> {
        iyakki_shared::appopen::request(&self.user, "browser", address);
        Ok(())
    }
}

impl ReportPort for CoreReportPort {
    fn host(&mut self) -> String {
        "device shell".into()
    }

    fn today(&mut self) -> String {
        iyakki_clock::today()
    }

    fn list(&mut self) -> Result<Vec<String>, String> {
        if self.user.is_empty() {
            return Err("Sign in to keep reports.".into());
        }
        Ok(self.core.app_data().keys(&self.user, APP))
    }

    fn read(&mut self, name: &str) -> Result<Option<String>, String> {
        if self.user.is_empty() {
            return Err("Sign in to read reports.".into());
        }
        Ok(self.core.app_data().get(&self.user, APP, name))
    }

    fn write(&mut self, name: &str, text: &str) -> Result<(), String> {
        if self.user.is_empty() {
            return Err("Sign in to keep reports.".into());
        }
        self.core.app_data().set(&self.user, APP, name, text)
    }

    fn remove(&mut self, name: &str) -> Result<(), String> {
        self.core.app_data().remove(&self.user, APP, name)
    }

    fn copy(&mut self, text: &str) {
        crate::ui::clipboard::copy(text);
    }

    fn open_address(&mut self) -> Option<&mut dyn iyakki_ui_sdk::openaddress::OpenAddressPort> {
        if self.user.is_empty() {
            return None;
        }
        Some(&mut self.open)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_core_fake::FakeCore;

    fn port(user: &str) -> (CoreReportPort, Arc<FakeCore>) {
        let core = Arc::new(FakeCore::new());
        (CoreReportPort::new(core.clone(), user), core)
    }

    #[test]
    fn the_port_keeps_lists_reads_and_removes_files_of_the_persons_own_app_data_only() {
        let (mut p, core) = port("amy");
        assert_eq!(p.host(), "device shell");
        assert_eq!(p.today().len(), 10);
        p.write("reports/2026-11-27-1.json", "{}").unwrap();
        p.write("marks.txt", "listview 0 W\n").unwrap();
        assert_eq!(p.list().unwrap(), vec!["marks.txt", "reports/2026-11-27-1.json"]);
        assert_eq!(p.read("marks.txt").unwrap().as_deref(), Some("listview 0 W\n"));
        assert_eq!(p.read("nothing").unwrap(), None);
        // another person's folder is not this one's
        let mut bob = CoreReportPort::new(core.clone(), "bob");
        assert!(bob.list().unwrap().is_empty());
        assert_eq!(core.app_data().get("amy", "widgets", "marks.txt").as_deref(), Some("listview 0 W\n"));
        p.remove("marks.txt").unwrap();
        assert_eq!(p.list().unwrap(), vec!["reports/2026-11-27-1.json"]);
    }

    #[test]
    fn nobody_signed_in_keeps_nothing_and_says_so() {
        let (mut p, core) = port("");
        assert!(p.write("marks.txt", "x").unwrap_err().contains("Sign in"));
        assert!(p.list().unwrap_err().contains("Sign in") && p.read("marks.txt").is_err());
        assert!(core.app_data().keys("", "widgets").is_empty());
    }

    #[test]
    fn the_bench_opens_in_place_of_sample_only_when_the_person_chose_it_and_draws_over_the_core() {
        use crate::apps::sdk_apps::{set_chosen, tile_for, WidgetsTile};
        use crate::apps::App;
        use iyakki_sec::policy::App as P;
        let mut cx = crate::apps::tests::cx_with_admin_store("widgets-tile");
        let core = Arc::new(FakeCore::new());
        cx.core = core.clone();
        let user = cx.session.user.clone();
        assert!(tile_for(&cx, P::Sample).is_none(), "SAMPLE is the default");
        set_chosen(&*core, &user, "widgets", true).unwrap();
        assert_eq!(tile_for(&cx, P::Sample).map(|t| t.title()), Some("Widgets"));
        // Radio has no switch since F-SDK-8702 (the SDK Radio is the only one); Markdown stays the usual screen; the SDK Calendar is the default now (it is in DEFAULT_ON, `classic-calendar` brings the old one back)
        assert!(tile_for(&cx, P::Markdown).is_none(), "no other app is touched");
        let mut t = WidgetsTile::new();
        let mut g = crate::gfx::Gfx::new(1280, 720);
        t.render(&mut g, crate::ui::R { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 }, 1.0, &cx, 0);
        set_chosen(&*core, &user, "widgets", false).unwrap();
        assert!(tile_for(&cx, P::Sample).is_none());
    }

    /// F-SDK-3904: the shell's hook asks the REAL core (its checks, its card, its audit); only a yes queues the BROWSER, and the address queued is the
    /// one the core gave back.
    #[test]
    fn a_link_goes_through_the_core_which_asks_and_only_a_yes_queues_the_browser() {
        use iyakki_ui_sdk::openaddress::OpenAddressPort;
        let cx = crate::apps::tests::cx_with_admin_store("widgets-open").0;
        let core: Arc<dyn Core> = Arc::new(iyakki_agent::corehandle::AgentCore::new(iyakki_agent::services::Services::from_handle(&cx.services)));
        let mut p = CoreOpenPort::new(core, "wopen-ann");
        // a scheme the core does not open never reaches a card
        assert!(p.ask("widgets", "javascript:alert(1)").unwrap_err().contains("only http and https"));
        assert!(p.ask("widgets", "file:///etc/passwd").is_err());
        let card = p.ask("widgets", "https://example.org/guide").unwrap();
        assert!(card.words.contains("widgets") && card.words.contains("example.org"), "{}", card.words);
        assert_eq!(iyakki_shared::appopen::take("wopen-ann"), None, "asking queues nothing");
        // a no queues nothing
        assert_eq!(p.answer(&card.id, false).unwrap(), None);
        assert_eq!(iyakki_shared::appopen::take("wopen-ann"), None);
        // a yes gives the address back once, and the shell queues the BROWSER on it
        let card = p.ask("widgets", "https://example.org/guide").unwrap();
        let address = p.answer(&card.id, true).unwrap().expect("a yes gives the address");
        assert!(p.answer(&card.id, true).is_err(), "one use");
        p.open(&address).unwrap();
        assert_eq!(iyakki_shared::appopen::take("wopen-ann"), Some(("browser".to_string(), "https://example.org/guide".to_string())));
        // nobody signed in: the app is given no port at all
        let (mut anon, _) = port("");
        assert!(anon.open_address().is_none());
    }

    #[test]
    fn the_whole_bench_saves_a_report_through_the_core_and_a_second_session_reads_it_back() {
        use iyakki_app_widgets::report::Report;
        let (p, core) = port("amy");
        let mut app = iyakki_app_widgets::WidgetsApp::new(Box::new(p));
        let r = Report { component: "ListView".into(), did: "tapped".into(), happened: "nothing".into(), severity: "Major".into(), ..Report::default() };
        let id = app.save_report(r.clone()).unwrap();
        assert!(id.starts_with(&iyakki_clock::today()), "{id}");
        let kept = core.app_data().keys("amy", "widgets");
        assert!(kept.contains(&format!("reports/{id}.json")) && kept.contains(&format!("reports/{id}.md")) && kept.contains(&"summary.md".to_string()), "{kept:?}");
        let back = Report::from_json(&core.app_data().get("amy", "widgets", &format!("reports/{id}.json")).unwrap()).unwrap();
        assert_eq!((back.component.as_str(), back.did.as_str(), back.id.as_str()), ("ListView", "tapped", id.as_str()));
    }
}
