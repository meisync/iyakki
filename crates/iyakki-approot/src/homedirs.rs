//! F-APPFS-05: the person's own home has the same standard folders as the apps' roots, made when the account is made and checked at every sign-in. WHAT:
//! [`ensure_home_folders`] makes `Documents`, `Pictures`, `Videos`, `Audio`, `Downloads`, `Stories` and `Workspaces` (mode 0700, owned by the account) when they are missing,
//! tightens a mode that lets others in, and REFUSES (reports, never changes) a link, a file or a folder of another owner where a folder belongs. Nothing is renamed, moved or
//! deleted. WHY: Files, the pickers and the gathered views (F-APPFS-03) agree on the names. HOW to remove: delete this file and its `mod`/`pub use` lines in `lib.rs`; the
//! folders are then made on first use as before.

use super::*;
use std::os::unix::fs::MetadataExt;

/// The folders of the person's home (`Stories` and `Workspaces` were there already).
/// F-SDK-2465: `Desktop` is one of them (made at the first sign-in, like the others; the Files view lists it with the standard folders).
pub const HOME_FOLDERS: [&str; 8] = ["Documents", "Pictures", "Videos", "Audio", "Downloads", "Desktop", "Stories", "Workspaces"];

/// F-SDK-2465: the standard folders in the order the Files view lists them (the core lists them; the app shows the list as given). `Stories` and
/// `Workspaces` are not standard: they are the apps' own. HOW to remove: delete this function and the re-export in `lib.rs`.
pub fn standard_folders_in_order() -> &'static [&'static str] {
    &["Documents", "Pictures", "Videos", "Audio", "Downloads", "Desktop"]
}

/// What a check did: what it made, what it tightened, what it refused to touch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HomeCheck {
    pub made: Vec<String>,
    pub tightened: Vec<String>,
    pub refused: Vec<String>,
}

/// Make and check the standard folders of `home`. `uid` is the account's user id: a folder of another owner is refused (this crate cannot change an owner). The home itself
/// must be a real folder (not a link).
pub fn ensure_home_folders(home: &Path, uid: Option<u32>) -> Result<HomeCheck, RootError> {
    use std::os::unix::fs::PermissionsExt;
    if !std::fs::symlink_metadata(home).is_ok_and(|m| m.is_dir()) {
        return Err(RootError::Io("the home folder is not there".into()));
    }
    let mut out = HomeCheck::default();
    for f in HOME_FOLDERS {
        let p = home.join(f);
        match std::fs::symlink_metadata(&p) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                mkdir_private(&p)?;
                out.made.push(f.to_string());
            }
            Err(e) => return Err(io(e)),
            Ok(m) if !m.is_dir() => out.refused.push(f.to_string()),
            Ok(m) if uid.is_some_and(|u| m.uid() != u) => out.refused.push(f.to_string()),
            Ok(m) => {
                if m.permissions().mode() & 0o077 != 0 {
                    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o700)).map_err(io)?;
                    out.tightened.push(f.to_string());
                }
            }
        }
    }
    Ok(out)
}

/// The folder of the person's home that a view gathers (the same names the apps' roots use for their kinds).
pub fn home_folder_of(v: View) -> &'static str {
    match v {
        View::Pictures => "Pictures",
        View::Videos => "Videos",
        View::Audio => "Audio",
        View::Documents => "Documents",
    }
}

/// F-SDK-9940: what an app uses a standard folder for. The core says which folder is the default of each, so no app names `Pictures` or `Audio` by hand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StandardUse {
    /// Media: the folder its video player opens first.
    MediaVideo,
    /// Media: the folder its music player opens first.
    MediaMusic,
    /// Camera: where a snapshot goes.
    CameraPhoto,
    /// Camera: where a clip goes.
    CameraClip,
    /// Browser: where a download goes.
    BrowserDownload,
    /// Recording (the voice recorder): where a recording goes (it was `Recordings` before F-SDK-9940).
    Recording,
    /// LAB: where a saved picture goes, and where its picture chooser starts (F-SDK-9574).
    LabPicture,
    /// LAB: where its video chooser starts (F-SDK-9574).
    LabVideo,
}

/// The standard folder that is the default for `u`; always one of [`standard_folders_in_order`].
pub fn default_folder_of(u: StandardUse) -> &'static str {
    match u {
        StandardUse::MediaVideo | StandardUse::CameraClip | StandardUse::LabVideo => "Videos",
        StandardUse::MediaMusic | StandardUse::Recording => "Audio",
        StandardUse::CameraPhoto | StandardUse::LabPicture => "Pictures",
        StandardUse::BrowserDownload => "Downloads",
    }
}
