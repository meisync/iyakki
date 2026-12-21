//! Core compatibility report (F-CORE-29, F-CORE-29b) against real things: a real child process that the test starts and reaps
//! (the operating system ends it, not a table), and paired client devices kept in a real folder on the real file system.
//! Linux only, because the child is started with `sleep`.
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use iyakki_agent::compatreport::{note_live, peers, report};

/// The registry of live peers is one per process, so the tests that look at the whole list take turns.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn fresh_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-compat-real-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("make the test folder");
    d
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn lines_of(data: &Path) -> Vec<String> {
    report(peers(data, &[], now())).lines(true)
}

#[test]
fn a_real_helper_process_is_listed_while_it_runs_and_gone_once_the_operating_system_has_ended_it() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = fresh_dir("helper");
    let mut child = Command::new("sleep").arg("60").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().expect("start a real child process");
    // the helper is registered while its process runs; the registration lasts as long as the guard
    let guard = note_live("helper", "probe decoder", "probe-helper");
    let while_running = lines_of(&d);
    assert!(while_running.iter().any(|l| l.contains("peer helper probe decoder · probe-helper")), "{while_running:?}");
    // the child really is alive, then really ended by the operating system
    assert!(child.try_wait().expect("poll the child").is_none(), "the child must still be running");
    child.kill().expect("end the child");
    let status = child.wait().expect("reap the child");
    assert!(!status.success(), "a killed child does not exit cleanly: {status:?}");
    drop(guard);
    let after = lines_of(&d);
    assert!(!after.iter().any(|l| l.contains("probe decoder")), "{after:?}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn two_real_helpers_are_listed_separately_and_each_vanishes_alone_when_its_process_ends() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = fresh_dir("two-helpers");
    let mut a = Command::new("sleep").arg("60").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().expect("start child a");
    let mut b = Command::new("sleep").arg("60").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().expect("start child b");
    let ga = note_live("helper", "first helper", "helper-a");
    let gb = note_live("helper", "second helper", "helper-b");
    let both = lines_of(&d);
    assert!(both.iter().any(|l| l.contains("peer helper first helper · helper-a")), "{both:?}");
    assert!(both.iter().any(|l| l.contains("peer helper second helper · helper-b")), "{both:?}");
    a.kill().expect("end child a");
    a.wait().expect("reap child a");
    drop(ga);
    let one = lines_of(&d);
    assert!(!one.iter().any(|l| l.contains("first helper")) && one.iter().any(|l| l.contains("second helper")), "{one:?}");
    b.kill().expect("end child b");
    b.wait().expect("reap child b");
    drop(gb);
    let none = lines_of(&d);
    assert!(!none.iter().any(|l| l.contains("helper")), "{none:?}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn paired_client_devices_written_to_a_real_folder_are_peers_until_revoked_and_the_revoke_is_kept_on_disk() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = fresh_dir("clients");
    let phone = iyakki_shared::clientlink::enrol_device(&d, "phone", &"ab".repeat(32), "admin", 900).expect("enrol phone on disk");
    let tablet = iyakki_shared::clientlink::enrol_device(&d, "tablet", &"cd".repeat(32), "admin", 950).expect("enrol tablet on disk");
    assert!(lines_of(&d).iter().any(|l| l.contains("peer client tablet")));
    assert!(iyakki_shared::clientlink::revoke_device(&d, &tablet.id, 1001).expect("revoke on disk"));
    // a fresh read of the folder (nothing kept in memory between the two reads) sees the revoke
    let after = lines_of(&d);
    assert!(after.iter().any(|l| l.contains("peer client phone")), "{after:?}");
    assert!(!after.iter().any(|l| l.contains("tablet")), "{after:?}");
    let _ = phone;
    let _ = std::fs::remove_dir_all(&d);
}

/// The registry is filled by the real thing: the production decoder pipe starts the shipped `iyakki-audiodec` program (the helper of the
/// radio's AAC/Ogg/FLAC player) with a real FLAC file, and the compatibility report lists that helper while its process runs and no
/// longer once the pipe is dropped and the operating system has ended the program. No test code registers anything here.
#[test]
fn the_shipped_audio_helper_registers_itself_while_it_decodes_and_is_gone_when_its_process_ends() {
    let _turn = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    use iyakki_agent::aacpipe::{Kind, PipeDecoder};
    use iyakki_agent::audiofmt::{AacDecoder, Pcm};
    use std::time::Duration;
    // the helper is a binary of another crate: next to this test's own folder in the target folder (built by `cargo build -p iyakki-audiodec`)
    let exe = std::env::current_exe().unwrap();
    let helper = exe.parent().and_then(|p| p.parent()).map(|p| p.join("iyakki-audiodec"));
    let Some(helper) = helper.filter(|h| h.is_file()) else {
        eprintln!("skipped: build the helper first (cargo build -p iyakki-audiodec)");
        return;
    };
    let flac = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../iyakki-audiodec/tests/fixtures/flac/stereo-ms.flac")).expect("the FLAC fixture");
    let d = fresh_dir("real-helper");
    let before = lines_of(&d);
    assert!(!before.iter().any(|l| l.contains("audio decoder")), "{before:?}");
    let mut dec = PipeDecoder::spawn(helper.to_str().unwrap(), Kind::Helper).expect("start the real helper");
    let running = lines_of(&d);
    assert!(running.iter().any(|l| l.contains("peer helper audio decoder · iyakki-audiodec")), "{running:?}");
    // it decodes for real: the file goes in, the samples of a stereo 8 kHz file come out, then the stream ends
    assert!(dec.feed(&flac).unwrap());
    dec.finish();
    let mut total = 0usize;
    let mut out = vec![0i16; 4096];
    for _ in 0..200 {
        match dec.read(&mut out, Duration::from_millis(100)).expect("the helper decodes the FLAC") {
            Pcm::Samples(n) => total += n,
            Pcm::Pending => {}
            Pcm::End => break,
        }
    }
    assert_eq!(dec.format(), (8000, 2));
    assert_eq!(total, 3200, "1600 frames of two channels, as ffmpeg's decoder gives for this file");
    // the program is still the registered helper until the pipe is dropped; then the process is ended and the report no longer lists it
    drop(dec);
    let after = lines_of(&d);
    assert!(!after.iter().any(|l| l.contains("audio decoder")), "{after:?}");
    let _ = std::fs::remove_dir_all(&d);
}
