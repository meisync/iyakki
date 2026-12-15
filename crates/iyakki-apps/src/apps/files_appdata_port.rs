//! F-SDK-9571: the Files app's "Apps' files" place over the core's app-data rows. WHAT: [`CoreAppData`] is an `AppDataPort`, a THIN CLIENT of the core's two reads `Files::app_data_usage` and
//! `Files::app_data_view` (the roots engine counts and walks the person's app folders in the core; the rows carry the app's OWN path, never the real one). A limit is not changed here: it is the
//! chat tool `app_data_limit`, which asks the person. WHY: the UI program must not link the agent, and the app layer never touches the file system. HOW to remove: delete this file, its `mod`
//! line and the `.with_app_data(...)` lines in `make_files` and the Kept page's `usage` port method.

use std::sync::Arc;

use iyakki_core_api::Core;
use iyakki_ui_sdk::appdata::{AppDataError, AppDataPort, GatheredRow, LimitAsk, UsageRow, ViewKind};

pub struct CoreAppData {
    core: Arc<dyn Core>,
    user: String,
}

impl CoreAppData {
    pub fn new(core: Arc<dyn Core>, user: &str) -> CoreAppData {
        CoreAppData { core, user: user.to_string() }
    }

    /// The port for this person, only when the core serves the rows AND some app keeps something in a folder of its own (otherwise the strip shows nothing extra).
    pub fn probe(core: Arc<dyn Core>, user: &str) -> Option<CoreAppData> {
        let mut p = CoreAppData::new(core, user);
        p.usage().ok().filter(|u| !u.is_empty())?;
        Some(p)
    }
}

impl AppDataPort for CoreAppData {
    fn usage(&mut self) -> Result<Vec<UsageRow>, AppDataError> {
        let rows = self.core.files().app_data_usage(&self.user).map_err(AppDataError)?;
        Ok(rows.into_iter().map(|r| UsageRow { app: r.app, used: r.used, limit: r.limit }).collect())
    }

    fn view(&mut self, kind: ViewKind, max: usize) -> Result<(Vec<GatheredRow>, usize), AppDataError> {
        let (rows, left) = self.core.files().app_data_view(&self.user, kind.word(), max).map_err(AppDataError)?;
        Ok((rows.into_iter().map(|r| GatheredRow { app: r.app, path: r.path, size: r.size }).collect(), left))
    }

    fn set_limit(&mut self, _app: &str, _mb: u64) -> Result<LimitAsk, AppDataError> {
        Err(AppDataError("A limit is changed by asking the assistant (it asks you first): \"limit the folder of mail to 64 MB\".".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::tests::cx_with_admin_store;
    use iyakki_app_files::FilesApp;

    fn rig(tag: &str) -> (crate::apps::AppCx, Arc<iyakki_core_fake::FakeCore>, String) {
        let mut cx = cx_with_admin_store(tag);
        let core = Arc::new(iyakki_core_fake::FakeCore::new());
        cx.core = core.clone();
        let user = cx.session.user.clone();
        (cx, core, user)
    }

    /// F-SDK-9571 (test first): the port reads the core's rows (the core's usage biggest first, a view by the app's own path with the rest counted), a limit only points to the chat tool, and the
    /// Files app gets the place only when some app keeps something.
    #[test]
    fn the_port_reads_the_cores_rows_and_the_place_appears_only_when_an_app_keeps_something() {
        let (cx, core, user) = rig("ad-place");
        assert!(CoreAppData::probe(cx.core.clone(), &user).is_none(), "nothing kept, nothing to show");
        assert_eq!(crate::apps::sdk_apps::make_files(&cx, &user).place_names(), ["My files"]);
        let tree = core.file_tree_fake();
        tree.put_app_usage(&user, "notes", 100, None);
        tree.put_app_usage(&user, "mail", 3000, Some(64 << 20));
        tree.put_app_row(&user, "pictures", "photos", "/photo/a.jpg", 10);
        tree.put_app_row(&user, "pictures", "camera", "/photo/b.jpg", 2048);
        let mut p = CoreAppData::probe(cx.core.clone(), &user).unwrap();
        let u = p.usage().unwrap();
        assert_eq!(u.iter().map(|r| r.app.as_str()).collect::<Vec<_>>(), ["mail", "notes"]);
        assert_eq!(u[0].limit, Some(64 << 20));
        let (rows, left) = p.view(ViewKind::Pictures, 1).unwrap();
        assert_eq!((rows.len(), left, rows[0].path.as_str()), (1, 1, "/photo/a.jpg"));
        assert!(p.set_limit("mail", 8).unwrap_err().0.contains("assistant"));
        let app: FilesApp = crate::apps::sdk_apps::make_files(&cx, &user);
        assert_eq!(app.place_names(), ["My files", "Apps' files"]);
    }

    /// A core with no rows shows no place.
    #[test]
    fn a_core_with_no_rows_shows_no_place() {
        let (cx, _core, user) = rig("ad-none");
        assert!(CoreAppData::probe(cx.core.clone(), &user).is_none());
    }
}
