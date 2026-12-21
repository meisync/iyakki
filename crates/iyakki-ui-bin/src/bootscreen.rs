//! The animated boot screen of the UI program (F-SDK-1480, F-SDK-1362): the core of the image does not link the shell, so the program shows the boot
//! screen from the moment it starts until the core says ready and its own environment is built, then lets go of the display for the sign-in screen.
//!
//! The drawing is the one the shell thread build always had (`iyakki_shell::backend::run_splash`, the input layer, the log on `L`); what moved is who
//! runs it. The core's early-boot indicator (a status file and a still picture) covers the seconds before this program exists. The rule of when to let go
//! is `iyakki_splash::early::handover`, tested apart from the screen.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use iyakki_shell::splash::{self, early};

/// The boot screen of this program, from [`BootScreen::start`] to [`BootScreen::hand_over`].
pub struct BootScreen {
    started: Instant,
    status: PathBuf,
    /// Whether a drawing thread was started (not with `iyakki.bootscreen=off`).
    drawing: bool,
    /// A start while the display is already up: there is no boot screen and nothing to wait for.
    quiet: bool,
}

impl BootScreen {
    /// Start showing the boot screen on `fb` (a framebuffer path), fed from the core's status file. With `iyakki.bootscreen=off` nothing is drawn
    /// or opened (the status is still read, so [`BootScreen::hand_over`] works the same).
    pub fn start(fb: &str, cmdline: &str) -> BootScreen {
        BootScreen::start_with(fb, cmdline, Path::new(early::STATUS_FILE))
    }

    /// The program was started while the display is already up (a restart of the program, a live push: F-SPLIT-60, KI-50700): NO boot screen. Nothing is
    /// drawn, the framebuffer device is not opened, no pan and no console call is made; the picture of the program before stays until the shell's first frame.
    pub fn quiet() -> BootScreen {
        splash::note("no boot screen: the display was already up when this program started (the last picture stays until the first frame)");
        BootScreen { started: Instant::now(), status: PathBuf::new(), drawing: false, quiet: true }
    }

    /// The boot screen of a real boot, or none for a quiet start.
    pub fn for_start(quiet: bool, fb: &str, cmdline: &str) -> BootScreen {
        if quiet {
            BootScreen::quiet()
        } else {
            BootScreen::start(fb, cmdline)
        }
    }

    /// Whether a drawing thread runs (false with `iyakki.bootscreen=off` and for a quiet start).
    pub fn draws(&self) -> bool {
        self.drawing
    }

    pub fn start_with(fb: &str, cmdline: &str, status: &Path) -> BootScreen {
        let off = cmdline.split_whitespace().any(|w| w == "iyakki.bootscreen=off");
        let me = BootScreen { started: Instant::now(), status: status.to_path_buf(), drawing: !off, quiet: false };
        if off {
            splash::note("the program's boot screen is off (iyakki.bootscreen=off): nothing is drawn before the sign-in screen");
            return me;
        }
        splash::mark_started();
        let follow = status.to_path_buf();
        // the status file feeds the picture: the percent and the stage the core reports
        let _ = std::thread::Builder::new().name("iyakki-ui-bootstatus".into()).spawn(move || {
            while !splash::is_done() {
                early::follow_status(&follow);
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        let fb = fb.to_string();
        let spawn = std::thread::Builder::new().name("iyakki-ui-bootscreen".into()).spawn(move || {
            // a screen that fails (or vanishes while a GPU driver takes over) is tried again until the hand-over, as the core did
            let mut attempt = 0;
            while !splash::is_done() {
                attempt += 1;
                let path = splash::find_framebuffer(Path::new("/dev")).map_or_else(|| fb.clone(), |p| p.to_string_lossy().into_owned());
                let r = std::panic::catch_unwind(|| iyakki_shell::backend::run_splash(&path));
                if matches!(r, Ok(Ok(()))) {
                    return;
                }
                splash::note(&format!("the program's boot screen stopped early (attempt {attempt}): {}", match &r {
                    Ok(Err(e)) => e.clone(),
                    Err(_) => "the drawing code panicked".to_string(),
                    Ok(Ok(())) => String::new(),
                }));
                if attempt >= 20 {
                    break;
                }
                std::thread::sleep(Duration::from_millis(300));
            }
            splash::mark_stopped();
        });
        if spawn.is_err() {
            splash::note("could not start the program's boot screen thread");
            splash::mark_stopped();
        }
        me
    }

    /// The program has its environment (`env_ready`): wait until the core says ready too (never longer than [`early::HANDOVER_LIMIT`]), then stop
    /// drawing and wait until the display is let go of. Returns what ended it, so the caller can log a give-up.
    pub fn hand_over(&self, env_ready: bool) -> early::Handover {
        if self.quiet {
            return early::Handover::Finish;
        }
        let end = loop {
            let status = early::read_status(&self.status);
            match early::handover(status.as_ref(), env_ready, self.started.elapsed()) {
                early::Handover::Keep => std::thread::sleep(Duration::from_millis(100)),
                other => break other,
            }
        };
        self.stop();
        if end == early::Handover::GiveUp {
            splash::note("the core did not say ready in time; the sign-in screen is drawn anyway");
        }
        end
    }

    /// Stop the boot screen now (the environment could not be built, or the hand-over happened) and wait until it has let go of the display.
    pub fn stop(&self) {
        splash::finish();
        if self.drawing {
            splash::wait_until_stopped(3000);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_the_boot_screen_off_nothing_is_started_and_the_hand_over_still_follows_the_rule() {
        let dir = std::env::temp_dir().join(format!("iyakki-uibootscreen-{}", std::process::id()));
        let status = dir.join("boot-status");
        let b = BootScreen::start_with("/dev/fb-none", "quiet iyakki.bootscreen=off", &status);
        assert!(!b.drawing, "no thread, nothing opened");
        // no status file (an older core) and the environment there: finish at once
        assert_eq!(b.hand_over(true), early::Handover::Finish);
        // the core says booting, then ready: a ready status ends the wait
        early::write_status(&status, &early::BootStatus { phase: early::Phase::Ready, percent: 100, stage: "done".into() }).unwrap();
        assert_eq!(b.hand_over(true), early::Handover::Finish);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("iyakki-uibootscreen-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn off(status: &Path) -> BootScreen {
        BootScreen::start_with("/dev/fb-none", "iyakki.bootscreen=off", status)
    }

    #[test]
    fn a_core_that_stays_booting_is_waited_for_only_up_to_the_limit_then_the_screen_is_let_go_of_anyway() {
        let dir = scratch("giveup");
        let status = dir.join("boot-status");
        early::write_status(&status, &early::BootStatus { phase: early::Phase::Booting, percent: 60, stage: "x".into() }).unwrap();
        let mut b = off(&status);
        // the program started a little more than the limit ago (no waiting in the test)
        b.started = Instant::now().checked_sub(early::HANDOVER_LIMIT + Duration::from_secs(1)).expect("an instant that far back");
        assert_eq!(b.hand_over(true), early::Handover::GiveUp, "the core never said ready");
        // and a program whose own environment never came is not held either
        assert_eq!(b.hand_over(false), early::Handover::GiveUp);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_hand_over_waits_for_the_core_to_write_ready_and_ends_when_it_does() {
        let dir = scratch("late-ready");
        let status = dir.join("boot-status");
        early::write_status(&status, &early::BootStatus { phase: early::Phase::Booting, percent: 90, stage: "almost".into() }).unwrap();
        let b = off(&status);
        let writer = status.clone();
        let t = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(350));
            early::write_status(&writer, &early::BootStatus { phase: early::Phase::Ready, percent: 100, stage: "done".into() }).unwrap();
        });
        let began = Instant::now();
        assert_eq!(b.hand_over(true), early::Handover::Finish);
        assert!(began.elapsed() >= Duration::from_millis(300), "it waited while the core said booting: {:?}", began.elapsed());
        assert!(began.elapsed() < Duration::from_secs(20), "and not for the limit");
        t.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_damaged_status_file_is_no_status_so_a_program_with_its_environment_is_not_held() {
        let dir = scratch("damaged");
        let status = dir.join("boot-status");
        std::fs::write(&status, "phase=booting\npercent=lots\n").unwrap();
        let b = off(&status);
        // a damaged file reads as no status, and no status finishes at once, with no time waited
        assert!(early::read_status(&status).is_none(), "a damaged file is no status");
        assert_eq!(early::handover(None, true, Duration::ZERO), early::Handover::Finish, "an older core's missing file and a damaged one are treated alike");
        assert_eq!(b.hand_over(true), early::Handover::Finish);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// F-SPLIT-60 / KI-50700: a restart of the program shows no boot screen and waits for nothing.
    #[test]
    fn a_quiet_start_draws_no_boot_screen_and_hands_over_at_once_whatever_the_core_says() {
        let b = BootScreen::for_start(true, "/dev/fb-none", "quiet");
        assert!(!b.draws(), "no drawing thread: the framebuffer device is never opened, so no pan and no console call");
        assert!(!splash::was_started(), "the boot screen was not started in this program");
        let began = Instant::now();
        assert_eq!(b.hand_over(false), early::Handover::Finish, "not even the core's status is waited for");
        assert!(began.elapsed() < Duration::from_secs(2)); // flaky-ok: a 2 s ceiling on a call that waits for nothing (Duration::ZERO)
        b.stop();
    }

    #[test]
    fn stop_never_waits_when_nothing_was_started() {
        let dir = scratch("words");
        let status = dir.join("boot-status");
        let b = off(&status);
        assert!(!b.drawing);
        b.stop();
        b.stop();
        assert!(!b.drawing, "stop twice, nothing drawn, nothing waited for");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
