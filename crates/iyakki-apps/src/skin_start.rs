//! The call at start for the person's skin file (F-SDK-3900): the shell calls [`install`] each time it reads the person's Look (sign-in, and when
//! Settings or the chat tool says the Look or the skin changed). It lives here, not in the shell, because the shell does not depend on the SDK and
//! this crate does; the rules are the SDK's (`iyakki_ui_sdk::skinfile`) and the folder work is the toolkit's (`iyakki_uikit::skinstore`).
//!
//! To remove: this file, its line in lib.rs and the call in `iyakki-shell/src/shell_look.rs` (`apply_look_colours`).

use std::path::Path;

use iyakki_ui_sdk::skinfile::{self, DirSkinStore};

/// Put the person's skin file in force (or let go of the one before). Returns the sentence Settings and the assistant say about it.
/// High contrast overrules the file. Call it after the person's saved theme was applied: that call lets go of any custom theme.
pub fn install(data: &Path, user: &str, high_contrast: bool) -> String {
    skinfile::install_at_start(&DirSkinStore::new(data), user, high_contrast)
}

/// What the skin file in force is, in words (the shell compares it to say a refusal once).
pub fn status() -> String {
    skinfile::status()
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_ui_sdk::skin::Skin;
    use iyakki_uikit::look::Look;

    #[test]
    fn a_file_in_the_profile_folder_is_in_force_after_the_call_and_gone_after_it_is_taken_away() {
        let d = std::env::temp_dir().join(format!("iyakki-skin-start-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("themes/ana")).unwrap();
        let plain = Skin::of(&Look::default()).to_text();
        assert!(install(&d, "ana", false).contains("no skin file"));
        std::fs::write(d.join("themes/ana/skin-ana.css"), iyakki_ui_sdk::stylesheet::SAMPLE_SHEET).unwrap();
        assert!(install(&d, "ana", false).contains("in use"));
        assert_ne!(Skin::of(&Look::default()).to_text(), plain);
        std::fs::remove_file(d.join("themes/ana/skin-ana.css")).unwrap();
        install(&d, "ana", false);
        assert_eq!(Skin::of(&Look::default()).to_text(), plain);
        let _ = std::fs::remove_dir_all(&d);
    }
}
