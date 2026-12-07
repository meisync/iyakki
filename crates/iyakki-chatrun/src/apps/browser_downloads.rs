//! The person's Downloads folder for the browser and the assistant's tools (moved with F-SDK-1483).

use super::chat_port::UserData;

/// The person's Downloads folder: `/home/<name>/Downloads` when their account may write there (the other apps can then
/// open what was saved), otherwise a private one next to their other browser data.
pub fn downloads_dir(cx: &dyn UserData) -> Result<std::path::PathBuf, String> {
        // F-SDK-9574: the standard folder the core names for a download, never a name given by hand
        let home = std::path::PathBuf::from(format!("/home/{}/{}", cx.acting_user(), iyakki_approot::default_folder_of(iyakki_approot::StandardUse::BrowserDownload)));
        if cx.core_handle().file_scope().check_write(&cx.acting_policy(), &cx.acting_user(), &home).is_ok() && std::fs::create_dir_all(&home).is_ok() {
            return Ok(home);
        }
        let own = cx.data_root().join("downloads").join(super::browser_config::who(cx));
        std::fs::create_dir_all(&own).map_err(|e| format!("{}: {e}", own.display()))?;
        Ok(own)
    }
