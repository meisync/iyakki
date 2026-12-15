//! The DOCTOR port: what an SDK app needs of the computer's self-check, and nothing else. The app never reads a fact of the machine, a log, a
//! network port or a folder (the core rule): it is handed a [`DoctorPort`], and the port is the core's. The data types are the facade's own
//! (`Finding`, `Fix`, `FixAction`, `Severity`), so the SDK app and the older DOCTOR tile share one model.
//!
//! The older tile's port lends a job for a thread; this one is plain calls an app can make from `event` and `view` without threads: the slow
//! reads (a connection to each local model server, the audit log) are *started* with one call and *asked for* with another
//! ([`DoctorPort::slow_start`], [`DoctorPort::slow_answer`]), so the same port works behind a tile's single `call` door and in a browser.
//!
//! [`MemDoctor`] is the in-memory port for tests and the browser preview. Clones share one state, so a test keeps a handle, hands the other to
//! the app, and changes what the "machine" says while the app runs. Every call is written to its log (`calls()`), every audit line to `audit()`.

use std::cell::RefCell;
use std::rc::Rc;

pub use iyakki_tile_api::doctor::{Dest, Finding, Fix, FixAction, Severity};

/// What the DOCTOR app asks of the rest of the system. The port knows who is signed in; the app never names a person.
pub trait DoctorPort {
    /// The signed-in person may change settings (administrators): they see the technical detail and may extend developer mode.
    fn admin(&mut self) -> bool;
    /// Read the cheap facts of this machine and judge them: the findings, worst first (the slow ones are not in yet).
    fn gather(&mut self) -> Vec<Finding>;
    /// Start the slow reads (a connection to each local model server, the audit log); they never block.
    fn slow_start(&mut self);
    /// The slow reads came back: all findings again (cheap and slow), once; `None` while they run or when none were started.
    fn slow_answer(&mut self) -> Option<Vec<Finding>>;
    /// The exact text of the redacted support bundle for the findings last given (what the preview shows and what is saved).
    fn build_share(&mut self) -> String;
    /// The places the bundle can be saved: the home folder first, then the sticks DISKS opened.
    fn share_dests(&mut self) -> Vec<Dest>;
    /// Save the bundle built last in place `dest` of [`DoctorPort::share_dests`]; the path of the file, or why not.
    fn save_share(&mut self, dest: usize) -> Result<String, String>;
    /// Push developer mode's switch-off time `hours` on; the sentence that says when it now switches off, or why not.
    fn extend_devmode(&mut self, hours: u32) -> Result<String, String>;
    /// One audit line of the signed-in person.
    fn audit(&mut self, action: &str, subject: &str);
    /// Put a text on the person's clipboard.
    fn copy(&mut self, text: &str);
    /// The manual tests' checklists and the person's answers (the Manual tests tab); none when this computer has none (the tab then says so).
    fn manual(&mut self) -> Option<&mut dyn crate::manual::ManualPort> {
        None
    }
}

/// The word of a severity (the tests and the screen reader use it).
pub fn severity_word(s: Severity) -> &'static str {
    match s {
        Severity::Problem => "problem",
        Severity::Warning => "warning",
        Severity::Note => "note",
    }
}

/// The summary line of a list of findings: "1 thing to look at", "3 things to look at".
pub fn summary(found: &[Finding]) -> String {
    match found.len() {
        0 => "Everything checked is fine.".to_string(),
        1 => "1 thing to look at".to_string(),
        n => format!("{n} things to look at"),
    }
}

/// The worst severity among the findings (`None` when there are none).
pub fn worst(found: &[Finding]) -> Option<Severity> {
    found.iter().map(|f| f.severity).min()
}

/// What DOCTOR looks at, for the calm "all fine" screen.
pub const CHECKED: &str = "Checked: the dev cluster and its address, services open to the network, developer mode and the firewall, the vault, the web engine, sound, disk space, the clock, model servers and every service that failed to start.";

struct Mem {
    admin: bool,
    cheap: Vec<Finding>,
    /// What the slow reads add; `None` until the test sets it (the slow answer then has nothing to add).
    slow: Vec<Finding>,
    slow_running: bool,
    slow_held: bool,
    slow_done: Option<Vec<Finding>>,
    share: String,
    dests: Vec<Dest>,
    save_error: Option<String>,
    extend: Result<String, String>,
    log: Vec<String>,
    audit: Vec<(String, String)>,
    saved: Vec<(usize, String)>,
    clip: Option<String>,
    reads: u32,
}

/// The in-memory DOCTOR port (see the module text).
#[derive(Clone)]
pub struct MemDoctor(Rc<RefCell<Mem>>, Option<crate::manual::MemManual>);

impl MemDoctor {
    /// A machine with the given findings, for an administrator or an ordinary account.
    pub fn new(admin: bool, found: Vec<Finding>) -> MemDoctor {
        MemDoctor(Rc::new(RefCell::new(Mem {
            admin,
            cheap: found,
            slow: Vec::new(),
            slow_running: false,
            slow_held: false,
            slow_done: None,
            share: "=== IYAKKI support bundle ===\nfindings: none\n".to_string(),
            dests: vec![Dest { label: "my home folder".into(), dir: "my-home".into() }],
            save_error: None,
            extend: Ok("Developer mode now switches off at 18:30.".into()),
            log: Vec::new(),
            audit: Vec::new(),
            saved: Vec::new(),
            clip: None,
            reads: 0,
        })), None)
    }

    /// The same machine with the manual tests' checklists behind the port (the Manual tests tab); a handle to `manual` stays with the test.
    pub fn with_manual(mut self, manual: crate::manual::MemManual) -> MemDoctor {
        self.1 = Some(manual);
        self
    }

    /// A healthy machine: nothing to say.
    pub fn healthy() -> MemDoctor {
        MemDoctor::new(true, Vec::new())
    }

    /// A machine with five things to say (two problems, two warnings, a note), the data of the browser preview and of the pictures.
    pub fn demo() -> MemDoctor {
        let f = |id: &'static str, severity, text: &str, detail: &str, fix: Option<(&'static str, FixAction)>| Finding { id, severity, text: text.into(), detail: detail.into(), fix: fix.map(|(label, action)| Fix { label, action }) };
        let d = MemDoctor::new(
            true,
            vec![
                f("firewall.off", Severity::Problem, "The firewall is off, so other computers on this network can reach services on this one.", "nft table inet iyakki missing; 3 listeners on 0.0.0.0", Some(("Open the firewall page", FixAction::Settings("tab:firewall")))),
                f("vault.locked", Severity::Problem, "The vault is locked, so saved passwords and keys are not available.", "vault: sealed since boot", Some(("Open the vault page", FixAction::Settings("tab:vault")))),
                f("devmode.soon", Severity::Warning, "Developer mode switches off in 20 minutes.", "until 1700003600", Some(("Keep it on for 4 more hours", FixAction::ExtendDeveloperMode))),
                f("disk.low", Severity::Warning, "The disk has 6 percent free.", "/ 94% of 58 GB", Some(("Open the disks page", FixAction::Settings("tab:disks")))),
                f("clock.note", Severity::Note, "The clock was last set from the network 3 days ago.", "ntp last sync -259200 s", None),
            ],
        );
        d.set_share("=== IYAKKI support bundle ===\nfindings: 5\n=== findings ===\nfirewall.off problem\nvault.locked problem\ndevmode.soon warning\ndisk.low warning\nclock.note note\n=== machine ===\nmemory 8 GB\ndisk 58 GB\n");
        d
    }

    // ---- what a test sets
    pub fn set_admin(&self, on: bool) {
        self.0.borrow_mut().admin = on;
    }
    pub fn set_findings(&self, v: Vec<Finding>) {
        self.0.borrow_mut().cheap = v;
    }
    /// What the slow reads add (a model server that does not answer, the audit log's warning).
    pub fn set_slow(&self, v: Vec<Finding>) {
        self.0.borrow_mut().slow = v;
    }
    /// The slow reads do not finish until [`MemDoctor::release_slow`].
    pub fn hold_slow(&self, on: bool) {
        self.0.borrow_mut().slow_held = on;
    }
    pub fn release_slow(&self) {
        let mut m = self.0.borrow_mut();
        m.slow_held = false;
        if m.slow_running {
            m.slow_running = false;
            let all: Vec<Finding> = m.cheap.iter().chain(m.slow.iter()).cloned().collect();
            m.slow_done = Some(sorted(all));
        }
    }
    pub fn set_share(&self, text: &str) {
        self.0.borrow_mut().share = text.to_string();
    }
    pub fn set_dests(&self, v: Vec<Dest>) {
        self.0.borrow_mut().dests = v;
    }
    /// The next save is refused with this sentence (`None` clears it).
    pub fn set_save_error(&self, e: Option<&str>) {
        self.0.borrow_mut().save_error = e.map(str::to_string);
    }
    pub fn set_extend(&self, r: Result<&str, &str>) {
        self.0.borrow_mut().extend = r.map(str::to_string).map_err(str::to_string);
    }

    // ---- what a test reads
    /// Every call that reached the port, in order (`gather`, `slow_start`, `build_share`, `save_share 0`, `extend 4`, `copy`).
    pub fn calls(&self) -> Vec<String> {
        self.0.borrow().log.clone()
    }
    /// How many times the cheap facts were read.
    pub fn reads(&self) -> u32 {
        self.0.borrow().reads
    }
    pub fn audit(&self) -> Vec<(String, String)> {
        self.0.borrow().audit.clone()
    }
    /// The saves that happened: the place and the bundle's text.
    pub fn saved(&self) -> Vec<(usize, String)> {
        self.0.borrow().saved.clone()
    }
    pub fn clipboard(&self) -> Option<String> {
        self.0.borrow().clip.clone()
    }
}

fn sorted(mut v: Vec<Finding>) -> Vec<Finding> {
    v.sort_by_key(|f| f.severity);
    v
}

impl DoctorPort for MemDoctor {
    fn admin(&mut self) -> bool {
        self.0.borrow().admin
    }

    fn gather(&mut self) -> Vec<Finding> {
        let mut m = self.0.borrow_mut();
        m.log.push("gather".into());
        m.reads += 1;
        sorted(m.cheap.clone())
    }

    fn slow_start(&mut self) {
        let mut m = self.0.borrow_mut();
        m.log.push("slow_start".into());
        m.slow_done = None;
        if m.slow_held {
            m.slow_running = true;
        } else {
            let all: Vec<Finding> = m.cheap.iter().chain(m.slow.iter()).cloned().collect();
            m.slow_done = Some(sorted(all));
        }
    }

    fn slow_answer(&mut self) -> Option<Vec<Finding>> {
        self.0.borrow_mut().slow_done.take()
    }

    fn build_share(&mut self) -> String {
        let mut m = self.0.borrow_mut();
        m.log.push("build_share".into());
        m.share.clone()
    }

    fn share_dests(&mut self) -> Vec<Dest> {
        self.0.borrow().dests.clone()
    }

    fn save_share(&mut self, dest: usize) -> Result<String, String> {
        let mut m = self.0.borrow_mut();
        m.log.push(format!("save_share {dest}"));
        if let Some(e) = m.save_error.clone() {
            return Err(e);
        }
        let Some(d) = m.dests.get(dest).cloned() else { return Err("that place is not there any more".into()) };
        let text = m.share.clone();
        m.saved.push((dest, text));
        Ok(format!("{}/iyakki-diagnostics.txt", d.dir.display()))
    }

    fn extend_devmode(&mut self, hours: u32) -> Result<String, String> {
        let mut m = self.0.borrow_mut();
        m.log.push(format!("extend {hours}"));
        m.extend.clone()
    }

    fn audit(&mut self, action: &str, subject: &str) {
        self.0.borrow_mut().audit.push((action.to_string(), subject.to_string()));
    }

    fn copy(&mut self, text: &str) {
        let mut m = self.0.borrow_mut();
        m.log.push("copy".into());
        m.clip = Some(text.to_string());
    }

    fn manual(&mut self) -> Option<&mut dyn crate::manual::ManualPort> {
        self.1.as_mut().map(|m| m as &mut dyn crate::manual::ManualPort)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_summary_and_the_worst_severity_follow_the_findings() {
        assert_eq!(summary(&[]), "Everything checked is fine.");
        let d = MemDoctor::demo().gather();
        assert_eq!(summary(&d), "5 things to look at");
        assert_eq!(worst(&d), Some(Severity::Problem));
        assert_eq!(worst(&[]), None);
        assert_eq!(severity_word(Severity::Warning), "warning");
    }

    #[test]
    fn the_slow_reads_are_started_then_asked_for_and_can_be_held() {
        let mut m = MemDoctor::demo();
        m.set_slow(vec![Finding { id: "model.down", severity: Severity::Warning, text: "x".into(), detail: String::new(), fix: None }]);
        m.hold_slow(true);
        m.slow_start();
        assert!(m.slow_answer().is_none(), "held");
        m.release_slow();
        assert_eq!(m.slow_answer().map(|v| v.len()), Some(6));
        assert!(m.slow_answer().is_none(), "once");
    }

    #[test]
    fn a_save_goes_to_a_place_that_exists_and_a_missing_place_is_refused() {
        let mut m = MemDoctor::healthy();
        assert!(m.save_share(0).is_ok());
        assert!(m.save_share(3).is_err());
        m.set_save_error(Some("the stick is read only"));
        assert_eq!(m.save_share(0), Err("the stick is read only".into()));
        assert_eq!(m.saved().len(), 1);
    }
}
