//! The port of the test bench: where the reports, the marks of the checklists and the summary are kept. The shell's port is over the core's app data (so the
//! person's folder layout and the permissions of the core apply); [`MemReports`] is the in-memory one for tests and the browser preview. Nothing here
//! opens a file or a socket, and nothing is sent anywhere.
//!
//! Names are short paths inside the app's own data folder: `reports/<date>-<n>.json`, `reports/<date>-<n>.md`, `marks.txt`, `summary.md`.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// The folder (inside the app's data folder) the reports are kept in.
pub const REPORTS_DIR: &str = "reports/";
/// The file the marks of the checklists are kept in.
pub const MARKS_FILE: &str = "marks.txt";
/// The file the summary is kept in (it lies beside the reports).
pub const SUMMARY_FILE: &str = "summary.md";

pub trait ReportPort {
    /// Where the app runs, for the report: `device shell`, `client`, `browser preview` or `test`.
    fn host(&mut self) -> String;
    /// Today's date as `2026-11-27` (the date is the port's: the app has no clock of its own).
    fn today(&mut self) -> String;
    /// The names of everything kept, sorted.
    fn list(&mut self) -> Result<Vec<String>, String>;
    /// The text kept under `name`, or none.
    fn read(&mut self, name: &str) -> Result<Option<String>, String>;
    /// Keep `text` under `name` (replaces what was there).
    fn write(&mut self, name: &str, text: &str) -> Result<(), String>;
    /// Take `name` away (nothing kept under it is fine too).
    fn remove(&mut self, name: &str) -> Result<(), String>;
    /// Put text on the copy slot of the shell.
    fn copy(&mut self, text: &str);
    /// Opening a link of a dialog through the core (F-SDK-3904). `None`: this host cannot, and the app keeps the link for itself and opens nothing.
    fn open_address(&mut self) -> Option<&mut dyn iyakki_ui_sdk::openaddress::OpenAddressPort> {
        None
    }
}

#[derive(Default)]
struct Inner {
    files: BTreeMap<String, String>,
    host: String,
    today: String,
    clipboard: Option<String>,
    fail: Option<String>,
    writes: Vec<String>,
    copies: usize,
    /// The most bytes the fake keeps in all (like the core's limit), 0 for no limit.
    limit: usize,
}

/// The in-memory port. A clone shares what is kept, so a test keeps one handle and gives the app another.
#[derive(Clone, Default)]
pub struct MemReports(Rc<RefCell<Inner>>, Option<iyakki_ui_sdk::openaddress::MemOpenAddress>);

impl MemReports {
    /// The same fake with an open-address port (a test keeps a clone of `open` to see what was asked and opened).
    pub fn with_open_address(mut self, open: iyakki_ui_sdk::openaddress::MemOpenAddress) -> MemReports {
        self.1 = Some(open);
        self
    }

    pub fn new() -> MemReports {
        let m = MemReports::default();
        {
            let mut i = m.0.borrow_mut();
            i.host = "test".into();
            i.today = "2026-11-27".into();
        }
        m
    }

    /// The same fake, saying it is the browser preview.
    pub fn for_preview() -> MemReports {
        let m = MemReports::new();
        m.0.borrow_mut().host = "browser preview".into();
        m
    }

    pub fn set_today(&self, d: &str) {
        self.0.borrow_mut().today = d.into();
    }

    pub fn set_host(&self, h: &str) {
        self.0.borrow_mut().host = h.into();
    }

    /// The next call that writes or reads fails with this sentence (once).
    pub fn fail_next(&self, why: &str) {
        self.0.borrow_mut().fail = Some(why.into());
    }

    /// Keep at most this many bytes in all.
    pub fn set_limit(&self, bytes: usize) {
        self.0.borrow_mut().limit = bytes;
    }

    pub fn names(&self) -> Vec<String> {
        self.0.borrow().files.keys().cloned().collect()
    }

    pub fn get(&self, name: &str) -> Option<String> {
        self.0.borrow().files.get(name).cloned()
    }

    pub fn put(&self, name: &str, text: &str) {
        self.0.borrow_mut().files.insert(name.into(), text.into());
    }

    pub fn clipboard(&self) -> Option<String> {
        self.0.borrow().clipboard.clone()
    }

    pub fn copies(&self) -> usize {
        self.0.borrow().copies
    }

    /// Every name written, in the order of the writes.
    pub fn writes(&self) -> Vec<String> {
        self.0.borrow().writes.clone()
    }

    fn failing(&self) -> Result<(), String> {
        match self.0.borrow_mut().fail.take() {
            Some(w) => Err(w),
            None => Ok(()),
        }
    }
}

impl ReportPort for MemReports {
    fn host(&mut self) -> String {
        self.0.borrow().host.clone()
    }
    fn today(&mut self) -> String {
        self.0.borrow().today.clone()
    }
    fn list(&mut self) -> Result<Vec<String>, String> {
        self.failing()?;
        Ok(self.names())
    }
    fn read(&mut self, name: &str) -> Result<Option<String>, String> {
        self.failing()?;
        Ok(self.get(name))
    }
    fn write(&mut self, name: &str, text: &str) -> Result<(), String> {
        self.failing()?;
        let mut i = self.0.borrow_mut();
        if i.limit > 0 {
            let others: usize = i.files.iter().filter(|(k, _)| k.as_str() != name).map(|(k, v)| k.len() + v.len()).sum();
            if others + name.len() + text.len() > i.limit {
                return Err("the app's data folder is full".into());
            }
        }
        i.files.insert(name.into(), text.into());
        i.writes.push(name.into());
        Ok(())
    }
    fn remove(&mut self, name: &str) -> Result<(), String> {
        self.failing()?;
        self.0.borrow_mut().files.remove(name);
        Ok(())
    }
    fn copy(&mut self, text: &str) {
        let mut i = self.0.borrow_mut();
        i.clipboard = Some(text.into());
        i.copies += 1;
    }
    fn open_address(&mut self) -> Option<&mut dyn iyakki_ui_sdk::openaddress::OpenAddressPort> {
        self.1.as_mut().map(|o| o as &mut dyn iyakki_ui_sdk::openaddress::OpenAddressPort)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fake_keeps_lists_removes_fails_once_and_has_a_limit() {
        let mut p = MemReports::new();
        p.write("a", "1").unwrap();
        p.write("b", "22").unwrap();
        assert_eq!(p.list().unwrap(), vec!["a", "b"]);
        assert_eq!(p.read("b").unwrap().as_deref(), Some("22"));
        p.remove("a").unwrap();
        assert_eq!(p.read("a").unwrap(), None);
        p.fail_next("no");
        assert_eq!(p.list(), Err("no".into()));
        assert!(p.list().is_ok(), "a failure is once");
        p.set_limit(10);
        assert!(p.write("c", "123456789012").unwrap_err().contains("full"));
        let h = p.clone();
        p.copy("x");
        assert_eq!((h.clipboard().as_deref(), h.copies()), (Some("x"), 1), "a clone shares the state");
    }
}
