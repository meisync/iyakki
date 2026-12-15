//! F-SDK-9102 / F-SDK-9104 / F-SDK-9905: the store calls the app roots (`iyakki-approot`). WHAT: when an item is removed the app's root folder is kept in the retention list
//! or deleted with the typed name, and "Export its data first" copies the root into `Documents/<app>-data`. WHY a file of its own: the pure steps are tested on a temporary
//! home without a store. A root that does not exist (most items have none yet) is not an error: the store's own removal already succeeded. HOW to remove: delete this
//! file, its `mod` line and the two calls in `store_sdk.rs`.

use std::path::Path;

use iyakki_approot::{RemoveData, RootError, Roots};

/// The sentence added after a removal that touched a root ("" when the app had none).
pub(crate) fn after_remove(home: &Path, app: &str, delete_data: bool, typed: &str) -> String {
    let how = if delete_data { RemoveData::Delete { typed: typed.to_string() } } else { RemoveData::Keep };
    match Roots::new(home).remove(app, &how) {
        Ok(()) if delete_data => " Its folder was deleted.".into(),
        Ok(()) => " Its folder is kept in Settings, Kept app data.".into(),
        Err(RootError::NoRoot | RootError::BadId) => String::new(),
        Err(e) => format!(" Its folder could not be handled: {e}"),
    }
}

/// "Export its data first": a copy of the app's root in `Documents/<app>-data`.
pub(crate) fn export(home: &Path, app: &str) -> Result<String, String> {
    match Roots::new(home).export(app, &home.join("Documents")) {
        Ok(e) => Ok(format!("Copied {} files ({} bytes) to Documents/{}.", e.files, e.bytes, e.folder.file_name().and_then(|n| n.to_str()).unwrap_or(app))),
        Err(RootError::NoRoot) => Err(format!("{app} keeps no folder of its own to copy.")),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("iyakki-store-roots-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_removal_keeps_the_folder_or_deletes_it_on_the_typed_name_and_an_app_without_a_folder_says_nothing() {
        let h = home("remove");
        let roots = Roots::new(&h);
        roots.ensure("notes").unwrap().write("document/a.txt", b"x").unwrap();
        roots.ensure("mail").unwrap();
        assert_eq!(after_remove(&h, "ghost", false, ""), "", "no folder, no sentence");
        assert!(after_remove(&h, "notes", false, "").contains("kept"));
        assert_eq!(roots.retained().len(), 1);
        // a wrong word deletes nothing and says so; the right one deletes
        assert!(after_remove(&h, "mail", true, "wrong").contains("could not be handled"));
        assert!(roots.root_of("mail").is_ok(), "a wrong word deletes nothing");
        assert!(after_remove(&h, "mail", true, "mail").contains("deleted"));
        assert!(roots.root_of("mail").is_err());
    }

    #[test]
    fn the_export_lands_in_documents_and_says_how_much_and_an_app_without_a_folder_is_told() {
        let h = home("export");
        Roots::new(&h).ensure("notes").unwrap().write("photo/p.bin", &[1u8; 7]).unwrap();
        let said = export(&h, "notes").unwrap();
        assert_eq!(said, "Copied 1 files (7 bytes) to Documents/notes-data.");
        assert_eq!(std::fs::read(h.join("Documents/notes-data/photo/p.bin")).unwrap().len(), 7);
        assert!(export(&h, "ghost").unwrap_err().contains("keeps no folder"));
        assert!(export(&h, "../x").is_err());
    }
}
