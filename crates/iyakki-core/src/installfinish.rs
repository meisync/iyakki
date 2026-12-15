//! The end of an install from a stick: the person is told "Remove the installation USB stick, then press Enter to restart", so the stick
//! may be gone before Enter. The system root of a lean image is a squashfs loop file ON the stick's ext4, paged in lazily: once the stick
//! is pulled, the first touch of a page that is not cached is a SIGBUS, and a fatal signal in any thread of PID 1 is a kernel panic
//! ("Attempted to kill init", seen on a MacBookPro14,1 as the `iyakki-hotplug` thread, KI-8600).
//!
//! So before the prompt the process pins everything it has mapped in RAM (`mlockall`), tells the helper threads that touch devices to
//! stand still, and after Enter restarts with only a bounded `sync` and the `reboot` call: no exec, no path opened on the stick, no
//! FIFREEZE of a device that is gone. Every step that fails or is skipped is written to the console. The logic is platform neutral
//! behind [`FinishSteps`]; the real steps are Linux only.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

static QUIET: AtomicBool = AtomicBool::new(false);

/// True from the moment the installer has finished: helper threads (hotplug) must not act on events any more.
pub fn is_quiet() -> bool {
    QUIET.load(Ordering::SeqCst)
}

pub(crate) fn set_quiet(on: bool) {
    QUIET.store(on, Ordering::SeqCst);
}

/// How the installer ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// A disk was written and its self-check passed: restart by itself.
    Installed,
    /// Failed, cancelled, refused (already installed): wait for Enter so the messages can be read.
    NotInstalled,
}

impl Outcome {
    /// `code` is the installer's exit code, `wrote` whether it wrote a disk and the self-check passed.
    pub fn from(code: i32, wrote: bool) -> Outcome {
        if code == 0 && wrote { Outcome::Installed } else { Outcome::NotInstalled }
    }
}

/// What the end of an install does to the machine; a test records the order and can make any step fail or hang.
pub trait FinishSteps {
    /// Pin all mapped memory (code, libraries, stacks, later allocations) in RAM.
    fn pin_memory(&mut self) -> Result<(), String>;
    /// Tell the threads that touch devices to stand still.
    fn quiet_helpers(&mut self);
    /// The text for the person.
    fn say(&mut self, line: &str);
    /// Wait for Enter (only after a failed install).
    fn wait_enter(&mut self);
    /// Let the person read the line before the screen goes dark.
    fn pause(&mut self, d: Duration);
    /// Flush writes to the target disk, giving up after `limit` (a removed stick may never answer).
    fn sync_bounded(&mut self, limit: Duration) -> Result<(), String>;
    /// The restart call.
    fn restart(&mut self);
}

/// After a successful install: no prompt, no keyboard.
pub const AUTO_LINE: &str = "\nInstalled. Restarting in 5 seconds; remove the stick when the screen goes dark.\n";
/// After a failed or refused install the person reads the messages first.
pub const FAILED_PROMPT: &str = "\nThe installation did not finish. Read the messages above, then press Enter to restart.\n";
/// How long the final flush may take.
pub const SYNC_LIMIT: Duration = Duration::from_secs(3);
/// The pause before an automatic restart.
pub const AUTO_PAUSE: Duration = Duration::from_secs(5);

/// Everything after the installer's own work: pin, quiet, then (installed) say and restart by itself, or (not installed) wait for Enter;
/// flush (bounded), restart. A failed step is said and the sequence goes on: the restart is never held back by the stick.
pub fn finish_and_restart(s: &mut dyn FinishSteps, outcome: Outcome) {
    match s.pin_memory() {
        Ok(()) => s.say("install: memory pinned, the restart does not need the stick\n"),
        Err(e) => s.say(&format!("install: could not pin memory ({e}); restarting may fail if the stick is pulled first\n")),
    }
    s.quiet_helpers();
    match outcome {
        Outcome::Installed => {
            s.say(AUTO_LINE);
            s.pause(AUTO_PAUSE);
        }
        Outcome::NotInstalled => {
            s.say(FAILED_PROMPT);
            s.wait_enter();
        }
    }
    if let Err(e) = s.sync_bounded(SYNC_LIMIT) {
        s.say(&format!("install: flush skipped ({e}); the target was verified before this step\n"));
    }
    s.say("install: restarting\n");
    s.restart();
}

/// Run `f` on its own thread and wait at most `limit`; a hang or a panic is an error and the thread is left behind.
pub fn run_bounded<F: FnOnce() -> Result<(), String> + Send + 'static>(f: F, limit: Duration) -> Result<(), String> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("iyakki-finish".into())
        .spawn(move || {
            let _ = tx.send(f());
        })
        .map_err(|e| format!("no thread: {e}"))?;
    match rx.recv_timeout(limit) {
        Ok(r) => r,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => Err(format!("no answer within {} s", limit.as_secs_f32())),
        Err(_) => Err("the step ended without an answer".to_string()),
    }
}

#[cfg(target_os = "linux")]
pub(crate) struct RealFinish;

#[cfg(target_os = "linux")]
impl FinishSteps for RealFinish {
    fn pin_memory(&mut self) -> Result<(), String> {
        // SAFETY: mlockall takes only flags.
        if unsafe { libc::mlockall(libc::MCL_CURRENT | libc::MCL_FUTURE) } == 0 { Ok(()) } else { Err(std::io::Error::last_os_error().to_string()) }
    }
    fn quiet_helpers(&mut self) {
        set_quiet(true);
    }
    fn say(&mut self, line: &str) {
        crate::console::out_write(line);
    }
    fn wait_enter(&mut self) {
        let mut l = String::new();
        let _ = std::io::stdin().read_line(&mut l);
    }
    fn pause(&mut self, d: Duration) {
        std::thread::sleep(d);
    }
    fn sync_bounded(&mut self, limit: Duration) -> Result<(), String> {
        // SAFETY: sync takes no arguments.
        run_bounded(|| { unsafe { libc::sync() }; Ok(()) }, limit)
    }
    fn restart(&mut self) {
        // SAFETY: reboot(2) with this command takes no pointers.
        unsafe { libc::reboot(libc::LINUX_REBOOT_CMD_RESTART) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Fake {
        log: Vec<String>,
        pin_fails: bool,
        sync_hangs: bool,
        enter_reads: usize,
    }
    impl FinishSteps for Fake {
        fn pin_memory(&mut self) -> Result<(), String> {
            self.log.push("pin".into());
            if self.pin_fails { Err("ENOMEM".into()) } else { Ok(()) }
        }
        fn quiet_helpers(&mut self) {
            self.log.push("quiet".into());
        }
        fn say(&mut self, line: &str) {
            self.log.push(format!("say:{}", line.trim()));
        }
        fn wait_enter(&mut self) {
            self.enter_reads += 1;
            self.log.push("enter".into());
        }
        fn pause(&mut self, d: Duration) {
            self.log.push(format!("pause:{}", d.as_secs()));
        }
        fn sync_bounded(&mut self, limit: Duration) -> Result<(), String> {
            self.log.push("sync".into());
            if self.sync_hangs { run_bounded(|| { std::thread::sleep(Duration::from_secs(30)); Ok(()) }, limit.min(Duration::from_millis(100))) } else { Ok(()) }
        }
        fn restart(&mut self) {
            self.log.push("restart".into());
        }
    }

    fn pos(f: &Fake, p: &str) -> usize {
        f.log.iter().position(|l| l == p || l.starts_with(p)).unwrap_or_else(|| panic!("{p} missing in {:?}", f.log))
    }

    #[test]
    fn a_successful_install_restarts_by_itself_without_reading_the_keyboard() {
        let mut f = Fake::default();
        finish_and_restart(&mut f, Outcome::Installed);
        assert_eq!(f.enter_reads, 0, "success must not wait for Enter");
        assert!(!f.log.iter().any(|l| l.contains("press Enter")), "{:?}", f.log);
        assert!(pos(&f, "pin") < pos(&f, "quiet"));
        assert!(pos(&f, "quiet") < pos(&f, "say:Installed. Restarting in 5 seconds"));
        assert!(pos(&f, "say:Installed. Restarting in 5 seconds") < pos(&f, "pause:5"));
        assert!(pos(&f, "pause:5") < pos(&f, "sync"));
        assert_eq!(f.log.last().unwrap(), "restart");
    }

    #[test]
    fn a_failed_install_still_waits_for_enter_before_it_restarts() {
        let mut f = Fake::default();
        finish_and_restart(&mut f, Outcome::NotInstalled);
        assert_eq!(f.enter_reads, 1);
        assert!(pos(&f, "say:The installation did not finish") < pos(&f, "enter"));
        assert!(pos(&f, "enter") < pos(&f, "sync"));
        assert_eq!(f.log.last().unwrap(), "restart");
    }

    #[test]
    fn a_stick_whose_operations_fail_or_hang_does_not_delay_or_stop_the_restart() {
        let mut f = Fake { sync_hangs: true, ..Default::default() };
        let t = std::time::Instant::now();
        finish_and_restart(&mut f, Outcome::Installed);
        assert!(t.elapsed() < Duration::from_secs(5), "the restart waited for the dead stick");
        assert!(f.log.iter().any(|l| l.starts_with("say:install: flush skipped")), "{:?}", f.log);
        assert_eq!(f.log.last().unwrap(), "restart");
    }

    #[test]
    fn a_failed_pin_is_said_and_the_sequence_goes_on() {
        let mut f = Fake { pin_fails: true, ..Default::default() };
        finish_and_restart(&mut f, Outcome::Installed);
        assert!(f.log.iter().any(|l| l.starts_with("say:install: could not pin memory (ENOMEM)")));
        assert_eq!(f.log.last().unwrap(), "restart");
    }

    #[test]
    fn the_outcome_comes_from_the_exit_code_and_the_write_flag() {
        assert_eq!(Outcome::from(0, true), Outcome::Installed);
        assert_eq!(Outcome::from(0, false), Outcome::NotInstalled, "a clean exit that wrote nothing (cancel) is not an install");
        assert_eq!(Outcome::from(1, true), Outcome::NotInstalled);
    }

    #[test]
    fn the_texts_are_honest() {
        assert!(AUTO_LINE.contains("Restarting in 5 seconds") && AUTO_LINE.contains("remove the stick"));
        assert!(FAILED_PROMPT.contains("press Enter to restart"));
    }

    #[test]
    fn run_bounded_returns_at_the_limit_and_passes_errors() {
        let t = std::time::Instant::now();
        assert!(run_bounded(|| { std::thread::sleep(Duration::from_secs(20)); Ok(()) }, Duration::from_millis(50)).is_err());
        assert!(t.elapsed() < Duration::from_secs(5));
        assert_eq!(run_bounded(|| Err("x".into()), Duration::from_secs(1)), Err("x".to_string()));
        assert_eq!(run_bounded(|| Ok(()), Duration::from_secs(1)), Ok(()));
    }

    #[test]
    fn helpers_are_quiet_once_told() {
        set_quiet(false);
        assert!(!is_quiet());
        set_quiet(true);
        assert!(is_quiet());
        set_quiet(false);
    }

    #[test]
    fn hotplug_stands_still_when_quiet() {
        let src = include_str!("hotplug.rs");
        assert!(src.contains("crate::installfinish::is_quiet()"), "the hotplug flush must check the quiet flag");
    }

    #[test]
    fn the_install_console_uses_the_finish_path_and_main_does_not_run_the_full_halt_after_it() {
        let boot = include_str!("boot.rs");
        assert!(boot.contains("finish_and_restart(&mut crate::installfinish::RealFinish"));
        let main = include_str!("main.rs");
        let i = main.find("run_install_console();").unwrap();
        assert!(!main[i..i + 120].contains("reboot()"), "main must not run the full halt (journal freeze) on the dead stick");
    }
}
