//! F-SDK-9949: the lock (here in `iyakki-shared` so the core's agent and the screen program's apps use the very same one) of the one microphone. WHAT: [`take`] gives a [`MicHold`] to the first of the two kinds of user that asks (a [`Holder::Recorder`], a
//! recording that is made for a time, or a [`Holder::Dictation`], a listening that goes on until stopped) and refuses the second in one sentence that says who has the microphone;
//! the hold is let go when the value is dropped. WHY: the shell has its own `MicLock` for the apps it draws; a browser tile's dictation and a router recording live in the agent and
//! never passed through it, so the two could open the microphone together (the T2 microphone is a single-use device). The wake listener is not a holder: it listens all the time and
//! gives way by design. HOW to remove: delete this file, its `mod` line, `MicGated` in `webservice/tiledictation.rs` and the `take` in `router::services_recorder`.

use std::sync::atomic::{AtomicU8, Ordering};

/// Who may hold the microphone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holder {
    Recorder,
    Dictation,
}

/// 0 nobody, 1 a recording, 2 a dictation.
static MIC: AtomicU8 = AtomicU8::new(0);

/// Tests that hold the microphone take turns (the lock is global to the process); every such test takes this first.
#[doc(hidden)]
pub static TEST_TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The microphone, held until this value is dropped.
#[derive(Debug)]
pub struct MicHold(u8, #[allow(dead_code)] Option<std::fs::File>);

fn code(h: Holder) -> u8 {
    match h {
        Holder::Recorder => 1,
        Holder::Dictation => 2,
    }
}

/// Where the cross-program lock file lives (`IYAKKI_MIC_DIR` for a test or a machine with another runtime folder).
fn default_dir() -> std::path::PathBuf {
    std::env::var_os("IYAKKI_MIC_DIR").map(std::path::PathBuf::from).unwrap_or_else(|| "/run/iyakki-mic".into())
}

fn sentence(held_by: u8) -> String {
    if held_by == 1 { "A recording is using the microphone. Stop it first.".into() } else { "Dictation is using the microphone. Stop it first.".into() }
}

/// The cross-program lock: an exclusive `flock` on `<dir>/mic.lock` that the kernel lets go when the holder ends or dies (a file left behind is no lock). `Err` says who holds it
/// (the holder writes its kind into the file). A folder that cannot be made or opened is not an error: then only this program is guarded (the in-process lock).
fn file_lock(dir: &std::path::Path, who: Holder) -> Result<Option<std::fs::File>, String> {
    use std::io::{Read, Seek, Write};
    use std::os::unix::fs::OpenOptionsExt;
    use std::os::unix::io::AsRawFd;
    if std::fs::create_dir_all(dir).is_err() {
        return Ok(None);
    }
    let Ok(mut f) = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o666).open(dir.join("mic.lock")) else { return Ok(None) };
    // SAFETY: flock on a file descriptor this function owns; no memory is touched.
    if unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        if std::io::Error::last_os_error().kind() != std::io::ErrorKind::WouldBlock {
            return Ok(None);
        }
        let mut text = String::new();
        let _ = f.read_to_string(&mut text);
        return Err(sentence(if text.trim() == "recorder" { 1 } else { 2 }));
    }
    let _ = f.set_len(0);
    let _ = f.rewind();
    let _ = f.write_all(if who == Holder::Recorder { b"recorder" } else { b"dictation" });
    Ok(Some(f))
}

/// Take the microphone for `who`. `Err` is the sentence that says who has it.
pub fn take(who: Holder) -> Result<MicHold, String> {
    take_in(None, who)
}

/// [`take`] with the lock folder named (`None`: the default one).
fn take_in(dir: Option<&std::path::Path>, who: Holder) -> Result<MicHold, String> {
    let me = code(who);
    match MIC.compare_exchange(0, me, Ordering::SeqCst, Ordering::SeqCst) {
        Ok(_) => {}
        Err(held) => return Err(sentence(held)),
    }
    let d = dir.map(std::path::Path::to_path_buf).unwrap_or_else(default_dir);
    match file_lock(&d, who) {
        Ok(f) => Ok(MicHold(me, f)),
        Err(e) => {
            let _ = MIC.compare_exchange(me, 0, Ordering::SeqCst, Ordering::SeqCst);
            Err(e)
        }
    }
}

impl Drop for MicHold {
    fn drop(&mut self) {
        let _ = MIC.compare_exchange(self.0, 0, Ordering::SeqCst, Ordering::SeqCst);
        // the file (if any) closes after this and the kernel lets the cross-program lock go
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// F-SDK-9949 (test first): one holder at a time, the refusal says who, and a dropped hold lets the microphone go.
    #[test]
    fn only_one_of_a_recording_and_a_dictation_holds_the_microphone_and_a_dropped_hold_lets_it_go() {
        let _t = TEST_TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let rec = take(Holder::Recorder).unwrap();
        assert!(take(Holder::Dictation).unwrap_err().contains("recording"));
        assert!(take(Holder::Recorder).is_err(), "not even a second recording");
        drop(rec);
        let dict = take(Holder::Dictation).unwrap();
        assert!(take(Holder::Recorder).unwrap_err().contains("Dictation"));
        drop(dict);
        assert!(take(Holder::Recorder).is_ok());
    }

    /// F-SDK-9949 (test first): the lock also holds ACROSS PROCESSES through a lock file the kernel frees when the holder ends: a second opener (another program, here a second
    /// open of the file) is refused with the sentence that says who holds it, and a lock file left by a dead holder is no lock.
    #[test]
    fn a_second_program_is_refused_through_the_lock_file_and_a_left_over_file_is_no_lock() {
        let _t = TEST_TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let d = { let d = std::env::temp_dir().join(format!("iyakki-micgate-{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); d };
        let a = take_in(Some(&d), Holder::Recorder).unwrap();
        let e = file_lock(&d, Holder::Dictation).unwrap_err();
        assert!(e.contains("recording"), "{e}");
        assert!(take_in(Some(&d), Holder::Dictation).is_err(), "the in-process side refuses too, and gives the microphone back");
        drop(a);
        let b = file_lock(&d, Holder::Dictation).unwrap();
        assert!(file_lock(&d, Holder::Recorder).unwrap_err().contains("Dictation"));
        drop(b);
        // a file that says "recorder" but is not locked (the holder died) is no lock
        std::fs::write(d.join("mic.lock"), "recorder").unwrap();
        assert!(take_in(Some(&d), Holder::Dictation).is_ok());
    }

    /// F-SDK-9949: a folder that cannot be used leaves the in-process lock alone (stated limit: then only this program is guarded).
    #[test]
    fn without_a_usable_lock_folder_the_in_process_lock_still_holds() {
        let _t = TEST_TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let nowhere = std::path::Path::new("/proc/no/such/folder");
        let a = take_in(Some(nowhere), Holder::Recorder).unwrap();
        assert!(take_in(Some(nowhere), Holder::Dictation).is_err());
        drop(a);
        assert!(take_in(Some(nowhere), Holder::Dictation).is_ok());
    }

    /// F-SDK-9949: the other program of the cross-program lock. A test that starts this same test binary with `IYAKKI_MICGATE_CHILD_DIR` set runs it as a real second process that
    /// takes the recording hold, says `HELD` and keeps it until its standard input ends; started without the variable (the normal run) it does nothing.
    #[test]
    fn the_second_program_of_the_microphone_lock_test() {
        let Ok(dir) = std::env::var("IYAKKI_MICGATE_CHILD_DIR") else { return };
        let _hold = take_in(Some(std::path::Path::new(&dir)), Holder::Recorder).unwrap();
        println!("HELD");
        let mut rest = Vec::new();
        let _ = std::io::Read::read_to_end(&mut std::io::stdin(), &mut rest);
    }

    /// Ends and waits for the second program when the test ends, however it ends.
    struct Child(std::process::Child);
    impl Drop for Child {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// F-SDK-9949 (real second process): a REAL other process holds the recording hold; this process is refused through the lock file with the sentence that says who holds it,
    /// and when that process ends the kernel lets the lock go. No sleep: the child says `HELD` on its standard output before anything is asked.
    #[test]
    fn a_real_second_process_holding_the_microphone_refuses_this_one_until_it_ends() {
        use std::io::BufRead;
        let _t = TEST_TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let d = std::env::temp_dir().join(format!("iyakki-micgate-proc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
        cmd.args(["--exact", "micgate::tests::the_second_program_of_the_microphone_lock_test", "--nocapture", "--test-threads=1"])
            .env("IYAKKI_MICGATE_CHILD_DIR", &d)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null());
        let mut child = Child(cmd.spawn().unwrap());
        let mut out = std::io::BufReader::new(child.0.stdout.take().unwrap());
        let mut line = String::new();
        loop {
            line.clear();
            assert!(out.read_line(&mut line).unwrap() > 0, "the second program ended before it held the microphone");
            if line.trim_end().ends_with("HELD") {  // the harness prints `test <name> ... ` first on the same line
                break;
            }
        }
        let refused = file_lock(&d, Holder::Dictation).unwrap_err();
        assert!(refused.contains("recording"), "{refused}");
        let refused = take_in(Some(&d), Holder::Dictation).unwrap_err();
        assert!(refused.contains("recording"), "{refused}");
        // the process ends (its input is closed and it is killed): the kernel frees the lock and this process may take the microphone
        drop(child);
        assert!(take_in(Some(&d), Holder::Dictation).is_ok(), "the lock is free after the other program ended");
        let _ = std::fs::remove_dir_all(&d);
    }
}
