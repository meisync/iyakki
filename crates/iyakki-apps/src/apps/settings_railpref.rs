//! F-SET-60 (D-OWN-20): the Settings host's rail choice kept between sessions in one small file of the person's own `settings` app folder
//! (`<home>/.../settings/rail`, one word). No core call is added: the folder is the person's own and the file holds no secret.

use iyakki_app_settings::RailPref;
use iyakki_approot::Roots;
use std::path::PathBuf;

const APP: &str = "settings";
const FILE: &str = "rail";

pub(crate) struct FileRailPref {
    home: PathBuf,
}

impl FileRailPref {
    pub(crate) fn new(home: PathBuf) -> FileRailPref {
        FileRailPref { home }
    }
}

impl RailPref for FileRailPref {
    fn load(&mut self) -> Option<bool> {
        let root = Roots::new(&self.home).root_of(APP).ok()?;
        match root.read(FILE).ok()?.as_slice() {
            b"rail" => Some(true),
            b"names" => Some(false),
            _ => None,
        }
    }

    fn save(&mut self, rail: bool) {
        // a failed write only means the choice lasts for this session
        if let Ok(root) = Roots::new(&self.home).ensure(APP) {
            let _ = root.write(FILE, if rail { b"rail" } else { b"names" });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("iyakki-railpref-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_choice_survives_a_new_session_and_nothing_chosen_is_none() {
        let h = home("keep");
        assert_eq!(FileRailPref::new(h.clone()).load(), None, "nothing chosen yet, and loading makes no folder");
        assert!(Roots::new(&h).root_of(APP).is_err());
        FileRailPref::new(h.clone()).save(true);
        assert_eq!(FileRailPref::new(h.clone()).load(), Some(true));
        FileRailPref::new(h.clone()).save(false);
        assert_eq!(FileRailPref::new(h.clone()).load(), Some(false));
    }

    #[test]
    fn a_damaged_file_is_no_choice() {
        let h = home("damaged");
        Roots::new(&h).ensure(APP).unwrap().write(FILE, b"\xff\x00garbage").unwrap();
        assert_eq!(FileRailPref::new(h).load(), None);
    }
}
