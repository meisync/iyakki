// SPDX-License-Identifier: Apache-2.0
// Copyright IYAKKI contributors. Licensed under the Apache License, Version 2.0 (see LICENSE at the root of the repository).

//! F-SDK-1800 and F-SDK-3203 against the real thing: a real sound card of this computer (`/proc/asound`), a real playing program (`aplay`
//! writing SILENCE, zero samples, so nothing is heard and no mixer or volume is touched) and the core's real reading and real stop
//! (`CoreSound` over `LocalAudioRoute::system()` and the real `quiet::stop_owner` with SIGTERM). Not covered: a web engine helper that plays a
//! page, a speaker a person listens to, the dialog on a screen. Needs Linux with a playback card that opens and no other program holding it:
//! it fails loudly when there is none (`require_or_skip`; a skip needs IYAKKI_ALLOW_SKIP=1).

use iyakki_webview::view::SoundAccess;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// `hw:CARD,DEV` of every playback pcm the kernel lists (`/proc/asound/pcm`: `00-03: name : name : playback 1`).
fn playback_devices() -> Vec<String> {
    let text = std::fs::read_to_string("/proc/asound/pcm").unwrap_or_default();
    text.lines()
        .filter(|l| l.contains("playback"))
        .filter_map(|l| {
            let (c, d) = l.split(':').next()?.split_once('-')?;
            Some(format!("hw:{},{}", c.trim().parse::<u32>().ok()?, d.trim().parse::<u32>().ok()?))
        })
        .collect()
}

fn any_stream_open() -> bool {
    iyakki_agent::quiet::playback_streams_via(&iyakki_core_local::audioroute::LocalAudioRoute::system()).iter().any(|s| s.state != iyakki_agent::quiet::PcmState::Closed)
}

/// Start `aplay` of silence on the first device that opens and shows RUNNING with this process as its owner.
fn silent_player() -> Option<Child> {
    for dev in playback_devices() {
        let mut child = Command::new("aplay").args(["-q", "-D", &dev, "-t", "raw", "-f", "S16_LE", "-r", "48000", "-c", "2", "/dev/zero"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().ok()?;
        let until = Instant::now() + Duration::from_secs(3);
        // true when the player shows RUNNING with this process as owner; false when it ended or the three seconds are over
        let running = iyakki_testkit::wait_for_state(Duration::from_secs(30), || {
            if child.try_wait().ok().flatten().is_some() || Instant::now() >= until {
                return Ok(false);
            }
            let route = iyakki_core_local::audioroute::LocalAudioRoute::system();
            if iyakki_agent::quiet::playback_streams_via(&route).iter().any(|s| s.owner == Some(child.id()) && s.state == iyakki_agent::quiet::PcmState::Running) {
                return Ok(true);
            }
            Err("the player is not RUNNING yet".to_string())
        });
        if running {
            return Some(child);
        }
        let _ = child.kill();
        let _ = child.wait();
    }
    None
}

#[test]
fn a_real_program_playing_on_a_real_card_is_read_by_name_and_stop_it_ends_only_that_program_by_its_name() {
    let have = std::path::Path::new("/proc/asound/pcm").exists() && Command::new("aplay").arg("--version").output().map(|o| o.status.success()).unwrap_or(false) && !any_stream_open();
    if !iyakki_testkit::require_or_skip("a free playback sound card and aplay", have) {
        return;
    }
    // the "helper" of the session: any process of ours that is not the player (the player is outside its tree)
    let mut helper = Command::new("sleep").arg("60").spawn().unwrap();
    let Some(mut player) = silent_player() else {
        let _ = helper.kill();
        let _ = helper.wait();
        panic!("no playback device of this computer opened for aplay");
    };
    let core = iyakki_agent::sounddoctor::CoreSound;
    // 1800: the core reads the real stream, finds the program by its real name and says it plays; no process id comes out
    let look = core.look(helper.id(), true);
    let holder = look.holder.clone().expect("the player is seen as the holder of the speaker");
    assert_eq!((holder.name.as_str(), holder.running), ("aplay", true), "{look:?}");
    // 3203: a wrong name ends nothing
    assert!(core.stop_playing_holder(helper.id(), "mpv").is_err());
    assert!(player.try_wait().unwrap().is_none(), "a program with another name was not touched");
    // the right name ends the program that plays, with the real SIGTERM, and the card is free again
    let said = core.stop_playing_holder(helper.id(), "aplay").expect("the stop answered");
    assert_eq!(said, "aplay was ended.");
    // aplay answers SIGTERM by closing the card and exiting 0, so the proof of the stop is that it ended (it plays /dev/zero without end)
    player.wait().unwrap();
    assert!(!any_stream_open(), "the card is free after the stop");
    // and nothing is left to stop
    assert!(core.stop_playing_holder(helper.id(), "aplay").is_err());
    assert!(!core.look(helper.id(), true).holder.is_some());
    let _ = helper.kill();
    let _ = helper.wait();
}
