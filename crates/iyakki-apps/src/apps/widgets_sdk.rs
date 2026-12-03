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
}

impl CoreReportPort {
    pub fn new(core: Arc<dyn Core>, user: &str) -> CoreReportPort {
        CoreReportPort { core, user: user.to_string() }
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
        assert!(tile_for(&cx, P::Radio).is_none() && tile_for(&cx, P::Markdown).is_none(), "no other app is touched");
        let mut t = WidgetsTile::new();
        let mut g = crate::gfx::Gfx::new(1280, 720);
        t.render(&mut g, crate::ui::R { x: 0.0, y: 0.0, w: 1280.0, h: 720.0 }, 1.0, &cx, 0);
        set_chosen(&*core, &user, "widgets", false).unwrap();
        assert!(tile_for(&cx, P::Sample).is_none());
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
