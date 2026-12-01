//! Switching the panel itself: the framebuffer's blank call (`FBIOBLANK`) for the screen saver's screen-off stage (`shell_saver.rs`). The backlight is the
//! core's (`iyakki_core_local::panelhold`, asked for with `HostFacts::panel_hold`, F-SDK-2330); the program owns the framebuffer and blanks it itself.

/// `fb_blank` levels (linux/fb.h).
pub const FB_BLANK_UNBLANK: i32 = 0;
pub const FB_BLANK_POWERDOWN: i32 = 4;
/// The ioctl number.
pub const FBIOBLANK: u64 = 0x4611;

/// Something the blank call can be made on (the real framebuffer, or a recording fake in the tests).
pub trait BlankIoctl {
    fn blank(&mut self, level: i32) -> Result<(), String>;
}

/// Power the screen down (`off`) or bring it back. An error is returned for the log; the caller never depends on it (the scene is
/// black anyway).
pub fn blank_screen(dev: &mut dyn BlankIoctl, off: bool) -> Result<(), String> {
    dev.blank(if off { FB_BLANK_POWERDOWN } else { FB_BLANK_UNBLANK })
}

/// The blank call on an open framebuffer's file descriptor.
pub fn ioctl_blank(fd: std::os::unix::io::RawFd, level: i32) -> Result<(), String> {
    // SAFETY: FBIOBLANK takes the blank level as its integer argument, no pointer is involved.
    let r = unsafe { libc::ioctl(fd, FBIOBLANK as _, level as libc::c_ulong) };
    if r < 0 {
        Err(format!("FBIOBLANK {level}: {}", std::io::Error::last_os_error()))
    } else {
        Ok(())
    }
}

impl BlankIoctl for crate::fb::Framebuffer {
    fn blank(&mut self, level: i32) -> Result<(), String> {
        match self.raw_fd() {
            Some(fd) => ioctl_blank(fd, level),
            None => Err("the screen is not ours right now".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake {
        calls: Vec<i32>,
        fail: bool,
    }
    impl BlankIoctl for Fake {
        fn blank(&mut self, level: i32) -> Result<(), String> {
            self.calls.push(level);
            if self.fail { Err("no".into()) } else { Ok(()) }
        }
    }

    #[test]
    fn the_blank_call_uses_the_kernels_levels_and_reports_failures() {
        let mut f = Fake { calls: vec![], fail: false };
        blank_screen(&mut f, true).expect("off");
        blank_screen(&mut f, false).expect("on");
        assert_eq!(f.calls, vec![FB_BLANK_POWERDOWN, FB_BLANK_UNBLANK]);
        assert_eq!((FB_BLANK_UNBLANK, FB_BLANK_POWERDOWN, FBIOBLANK), (0, 4, 0x4611), "linux/fb.h");
        let mut bad = Fake { calls: vec![], fail: true };
        assert!(blank_screen(&mut bad, true).is_err());
        // a closed descriptor is an error, never a crash
        assert!(ioctl_blank(-1, FB_BLANK_POWERDOWN).is_err());
    }
}
