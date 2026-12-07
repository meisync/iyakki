//! F-SDK-9988: what the Files app and Settings are handed to draw the gathered views (Pictures, Videos, Audio, Documents across the apps) and the usage page of the apps' own folders.
//! WHAT: [`AppDataPort`] answers `usage` (every app's folder with what it uses and its limit, biggest first), `view` (the person's own files of one kind across the apps, by each app's OWN
//! path, never the real one) and `set_limit` (which the core asks the person about); [`MemAppData`] is the in-memory port for tests and the preview. [`ViewKind`] names the four views and
//! the standard folder each stands beside; [`usage_line`] and [`view_line`] are the one sentence a row shows. WHY: the app layer never touches the file system: the core reads the roots
//! (`app_data_usage`, `app_data_view`, `app_data_limit` are the chat tools over the same calls) and the app draws what it is given. HOW to remove: delete this file and `pub mod appdata;` in `lib.rs`.

use crate::files::{DirListing, EntryInfo};
use crate::filesdrives::size_text;
use crate::places::{Place, PlaceConnector, PlaceError, PlaceKind, PlaceState};

/// The four views of the Files app that gather across apps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewKind {
    Pictures,
    Videos,
    Audio,
    Documents,
}

impl ViewKind {
    /// The four, in the order the Files app lists them (the order of the standard folders they stand beside).
    pub const ALL: [ViewKind; 4] = [ViewKind::Documents, ViewKind::Pictures, ViewKind::Videos, ViewKind::Audio];

    /// The word the core's call takes (`app_data_view`).
    pub fn word(self) -> &'static str {
        match self {
            ViewKind::Pictures => "pictures",
            ViewKind::Videos => "videos",
            ViewKind::Audio => "audio",
            ViewKind::Documents => "documents",
        }
    }

    /// The title of the view.
    pub fn title(self) -> &'static str {
        match self {
            ViewKind::Pictures => "Pictures of all apps",
            ViewKind::Videos => "Videos of all apps",
            ViewKind::Audio => "Audio of all apps",
            ViewKind::Documents => "Documents of all apps",
        }
    }

    /// The standard folder of the person's home this view stands beside.
    pub fn folder(self) -> &'static str {
        match self {
            ViewKind::Pictures => "Pictures",
            ViewKind::Videos => "Videos",
            ViewKind::Audio => "Audio",
            ViewKind::Documents => "Documents",
        }
    }
}

/// One app's folder on the usage page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageRow {
    pub app: String,
    pub used: u64,
    /// The size limit of the app's whole folder, when it has one.
    pub limit: Option<u64>,
}

/// One file of a gathered view: the app and the path in that app's own folder (never the real path).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GatheredRow {
    pub app: String,
    pub path: String,
    pub size: u64,
}

/// Why a call was not answered, in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppDataError(pub String);

/// What the core says to a request to change a limit: the question the person answers (nothing changes before that).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LimitAsk {
    pub call: String,
    pub summary: String,
}

pub trait AppDataPort {
    /// Every app's folder, biggest first.
    fn usage(&mut self) -> Result<Vec<UsageRow>, AppDataError>;
    /// The person's own files of one kind across the apps, at most `max` (the core counts the rest).
    fn view(&mut self, kind: ViewKind, max: usize) -> Result<(Vec<GatheredRow>, usize), AppDataError>;
    /// Ask to set the limit of `app` to `mb` megabytes (0 removes it). The core asks the person; nothing changes here.
    fn set_limit(&mut self, app: &str, mb: u64) -> Result<LimitAsk, AppDataError>;
}

/// "mail 2.9 KB of 64.0 MB" or "notes 100 B (no limit)".
pub fn usage_line(r: &UsageRow) -> String {
    match r.limit {
        Some(max) => format!("{} {} of {}", r.app, size_text(r.used), size_text(max)),
        None => format!("{} {} (no limit)", r.app, size_text(r.used)),
    }
}

/// "photos: photo/a.jpg (10 B)".
pub fn view_line(r: &GatheredRow) -> String {
    format!("{}: {} ({})", r.app, r.path.trim_start_matches('/'), size_text(r.size))
}

/// The id of the place "Apps' files" in the Files app's strip.
pub const APP_DATA_PLACE_ID: &str = "apps-files";

/// The most rows one gathered view lists in the Files app (the core counts the rest; the listing says so with `truncated`).
pub const VIEW_ROWS: usize = 200;

/// F-SDK-9571: the place "Apps' files" of the Files app: the top lists the four views ([`ViewKind::ALL`]), a view lists the person's own files of that kind across the apps, one row per file,
/// named by the app and the app's OWN path (never the real one). It only reads rows the core serves: a file is not opened from here (the app that owns it opens it), nothing is written,
/// made or deleted, and a limit is changed by the chat tool `app_data_limit`, which asks.
pub struct AppDataPlace {
    port: Box<dyn AppDataPort>,
}

impl AppDataPlace {
    pub fn new(port: Box<dyn AppDataPort>) -> AppDataPlace {
        AppDataPlace { port }
    }
}

fn refuse(e: AppDataError) -> PlaceError {
    PlaceError::Refused(e.0)
}

const READ_ONLY: &str = "These are the files the apps keep in their own folders. Open one in its app; nothing is changed from here.";

/// The name of one row in a listing: the app and the app's own path, with no `/` in it (a name is never a path).
pub fn row_name(r: &GatheredRow) -> String {
    format!("{}: {}", r.app, r.path.trim_start_matches('/').replace('/', " \u{203a} "))
}

impl PlaceConnector for AppDataPlace {
    fn place(&self) -> Place {
        Place { id: APP_DATA_PLACE_ID.into(), kind: PlaceKind::Own, name: "Apps' files".into(), state: PlaceState::Ready }
    }
    fn consent_card(&self) -> String {
        String::new()
    }
    fn grant(&mut self) -> Result<(), PlaceError> {
        Ok(())
    }
    fn sign_out(&mut self) {}
    fn list(&mut self, dir: &str) -> Result<DirListing, PlaceError> {
        if dir.is_empty() {
            let entries = ViewKind::ALL.iter().map(|k| EntryInfo { name: k.folder().into(), is_dir: true, size: 0 }).collect();
            return Ok(DirListing { dir: String::new(), entries, truncated: false });
        }
        let kind = ViewKind::ALL.iter().copied().find(|k| k.folder() == dir).ok_or(PlaceError::NotFound)?;
        let (rows, left) = self.port.view(kind, VIEW_ROWS).map_err(refuse)?;
        let entries = rows.iter().map(|r| EntryInfo { name: row_name(r), is_dir: false, size: r.size }).collect();
        Ok(DirListing { dir: dir.into(), entries, truncated: left > 0 })
    }
    fn read(&mut self, _path: &str) -> Result<Vec<u8>, PlaceError> {
        Err(PlaceError::Refused(READ_ONLY.into()))
    }
    fn write(&mut self, _path: &str, _bytes: &[u8], _replace: bool) -> Result<(), PlaceError> {
        Err(PlaceError::Refused(READ_ONLY.into()))
    }
    fn make_dir(&mut self, _path: &str) -> Result<(), PlaceError> {
        Err(PlaceError::Refused(READ_ONLY.into()))
    }
    fn delete(&mut self, _path: &str) -> Result<(), PlaceError> {
        Err(PlaceError::Refused(READ_ONLY.into()))
    }
    fn share_link(&mut self, _path: &str) -> Result<String, PlaceError> {
        Err(PlaceError::Unavailable)
    }
    fn upload_begin(&mut self, _path: &str, _total: u64, _replace: bool) -> Result<String, PlaceError> {
        Err(PlaceError::Refused(READ_ONLY.into()))
    }
    fn upload_chunk(&mut self, _session: &str, _offset: u64, _bytes: &[u8]) -> Result<u64, PlaceError> {
        Err(PlaceError::Unavailable)
    }
    fn upload_next(&mut self, _session: &str) -> Result<u64, PlaceError> {
        Err(PlaceError::Unavailable)
    }
    fn upload_finish(&mut self, _session: &str) -> Result<(), PlaceError> {
        Err(PlaceError::Unavailable)
    }
    fn details(&mut self) -> Vec<String> {
        match self.port.usage() {
            Ok(rows) => rows.iter().take(5).map(usage_line).collect(),
            Err(e) => vec![format!("The core did not answer: {}", e.0)],
        }
    }
}

/// The in-memory port: the rows are given, a limit asks and keeps the call (the preview and the tests).
#[derive(Default)]
pub struct MemAppData {
    pub usage: Vec<UsageRow>,
    pub gathered: Vec<(ViewKind, GatheredRow)>,
    pub asked: Vec<(String, u64)>,
}

impl AppDataPort for MemAppData {
    fn usage(&mut self) -> Result<Vec<UsageRow>, AppDataError> {
        let mut v = self.usage.clone();
        v.sort_by(|a, b| b.used.cmp(&a.used).then_with(|| a.app.cmp(&b.app)));
        Ok(v)
    }
    fn view(&mut self, kind: ViewKind, max: usize) -> Result<(Vec<GatheredRow>, usize), AppDataError> {
        let all: Vec<GatheredRow> = self.gathered.iter().filter(|(k, _)| *k == kind).map(|(_, r)| r.clone()).collect();
        let left = all.len().saturating_sub(max);
        Ok((all.into_iter().take(max).collect(), left))
    }
    fn set_limit(&mut self, app: &str, mb: u64) -> Result<LimitAsk, AppDataError> {
        if app.is_empty() || app.contains(['/', '.']) {
            return Err(AppDataError("that is not an app name".into()));
        }
        self.asked.push((app.to_string(), mb));
        Ok(LimitAsk { call: format!("limit-{}", self.asked.len()), summary: if mb == 0 { format!("Remove the size limit of the folder of {app}.") } else { format!("Let the folder of {app} hold at most {mb} MB.") } })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(app: &str, path: &str, size: u64) -> GatheredRow {
        GatheredRow { app: app.into(), path: path.into(), size }
    }

    /// F-SDK-9988 (test first): the usage page is biggest first with the limit in words, a view holds one kind with the app's own path, a long view says how many are left, a limit only asks.
    #[test]
    fn the_usage_and_the_gathered_views_are_read_through_the_port_and_a_limit_only_asks() {
        let mut p = MemAppData::default();
        p.usage = vec![UsageRow { app: "notes".into(), used: 100, limit: None }, UsageRow { app: "mail".into(), used: 3000, limit: Some(64 << 20) }];
        let u = p.usage().unwrap();
        assert_eq!(u.iter().map(usage_line).collect::<Vec<_>>(), ["mail 2 KB of 64.0 MB", "notes 100 B (no limit)"]);
        p.gathered.push((ViewKind::Pictures, row("photos", "/photo/a.jpg", 10)));
        p.gathered.push((ViewKind::Pictures, row("camera", "/photo/b.jpg", 2048)));
        p.gathered.push((ViewKind::Documents, row("notes", "/document/n.txt", 5)));
        let (rows, left) = p.view(ViewKind::Pictures, 10).unwrap();
        assert_eq!((rows.len(), left), (2, 0));
        assert_eq!(view_line(&rows[0]), "photos: photo/a.jpg (10 B)");
        assert!(rows.iter().all(|r| r.app != "notes"), "no other kind");
        let (rows, left) = p.view(ViewKind::Pictures, 1).unwrap();
        assert_eq!((rows.len(), left), (1, 1), "the rest is counted");
        assert!(p.view(ViewKind::Videos, 5).unwrap().0.is_empty());
        let ask = p.set_limit("mail", 8).unwrap();
        assert!(ask.summary.contains("8 MB") && !ask.call.is_empty());
        assert!(p.set_limit("../x", 8).is_err());
        assert!(p.set_limit("mail", 0).unwrap().summary.contains("Remove"));
    }

    #[test]
    fn the_four_views_stand_beside_the_standard_folders_and_take_the_words_the_core_takes() {
        for k in ViewKind::ALL {
            assert!(crate::filesdrives::STANDARD_FOLDERS.contains(&k.folder()), "{k:?}");
            assert_eq!(k.word(), k.folder().to_ascii_lowercase());
            assert!(k.title().ends_with("of all apps"));
        }
        assert_eq!(ViewKind::ALL.len(), 4);
    }

    /// F-SDK-9571 (test first): the place lists the four views, a view lists one row per file by the app's own path (no `/` in a name), a long view says it is cut, nothing is read, written or deleted, and a
    /// port that cannot answer says so instead of an empty list.
    #[test]
    fn the_apps_files_place_lists_the_four_views_and_the_rows_by_the_apps_own_path_and_changes_nothing() {
        let mut m = MemAppData::default();
        m.usage = vec![UsageRow { app: "mail".into(), used: 3000, limit: Some(64 << 20) }];
        m.gathered.push((ViewKind::Pictures, row("photos", "/photo/a.jpg", 10)));
        m.gathered.push((ViewKind::Pictures, row("camera", "/photo/trip/b.jpg", 2048)));
        let mut p = AppDataPlace::new(Box::new(m));
        assert_eq!((p.place().id.as_str(), p.place().state.clone()), (APP_DATA_PLACE_ID, PlaceState::Ready));
        let top = p.list("").unwrap();
        assert_eq!(top.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["Documents", "Pictures", "Videos", "Audio"]);
        assert!(top.entries.iter().all(|e| e.is_dir));
        let pics = p.list("Pictures").unwrap();
        assert_eq!(pics.entries.len(), 2);
        assert!(pics.entries.iter().all(|e| !e.is_dir && !e.name.contains('/')), "{:?}", pics.entries);
        assert!(pics.entries.iter().any(|e| e.name.starts_with("photos: photo")) && pics.entries.iter().any(|e| e.name.contains("trip")), "{:?}", pics.entries);
        assert!(!pics.truncated && p.list("Videos").unwrap().entries.is_empty());
        assert_eq!(p.list("Music").unwrap_err(), PlaceError::NotFound, "only the four views");
        assert!(p.read("Pictures/x").is_err() && p.write("Pictures/x", b"a", true).is_err() && p.make_dir("New").is_err() && p.delete("Pictures/x").is_err());
        assert!(p.details().iter().any(|l| l.contains("mail")), "{:?}", p.details());
        // a port that cannot answer says so
        struct Dead;
        impl AppDataPort for Dead {
            fn usage(&mut self) -> Result<Vec<UsageRow>, AppDataError> {
                Err(AppDataError("the core did not answer".into()))
            }
            fn view(&mut self, _k: ViewKind, _m: usize) -> Result<(Vec<GatheredRow>, usize), AppDataError> {
                Err(AppDataError("the core did not answer".into()))
            }
            fn set_limit(&mut self, _a: &str, _m: u64) -> Result<LimitAsk, AppDataError> {
                Err(AppDataError("the core did not answer".into()))
            }
        }
        let mut d = AppDataPlace::new(Box::new(Dead));
        assert!(matches!(d.list("Pictures"), Err(PlaceError::Refused(e)) if e.contains("did not answer")));
        assert!(d.details()[0].contains("did not answer"));
    }
}
