//! The sound doctor: a page that says it plays audio while none of the web engine's processes has a playback stream running.
//!
//! Why: on the T2 Mac the browser was sometimes silent on YouTube for a whole session, and closing and opening it again fixed it.
//! The owner read the kernel while it was silent: `/proc/asound/card0/pcm0p/sub0/status` said `closed`, nobody held the speaker, so
//! the engine's GStreamer sink never opened the card (or fell back to another sink, or the pipeline failed before opening) and
//! WebKit does not retry. The helper reports `AudioPlaying` (WebKit `is-playing-audio`); the shell feeds [`Doctor::step`] about
//! twice a second with what the kernel says ([`scan`]) and carries out the [`Action`]s it returns:
//! * playing and a stream of the engine is RUNNING: fine, nothing to do (and a running recovery stops, its note is cleared);
//! * playing and no engine stream RUNNING (closed, PREPARED, open) for [`GRACE`]: attempt 1: if another program holds the card and
//!   is not running (the agent's own prime, an idle leftover) it is ended; a running holder is only named; then the page's
//!   playing media elements are paused and played again ([`RECONNECT_JS`]), which makes GStreamer create its sink again (what
//!   closing and opening the browser achieved);
//! * still silent after [`RETRY_WAIT`]: attempt 2, the same;
//! * still silent after another [`RETRY_WAIT`]: one message, "reload the tab", and no more tries until the page stops playing.
//!
//! The state machine is pure (a clock value and an observation in, actions out); [`scan`] reads `/proc` through given roots, so
//! tests use a fake tree. The lookup of who owns a stream stays here, in the agent (it runs as root; the developer shell does not).

use std::path::Path;

use crate::quiet::{PcmState, playback_streams};
pub use iyakki_shared::sounddoctor::{audio_error_line, through_mixer, Action, Doctor, Engine, GRACE, Holder, NOTE_GIVE_UP, NOTE_RECONNECTING, Obs, Phase, RECONNECT_JS, RETRY_WAIT};











/// The parent of a process (`/proc/<pid>/stat`, the field after the command name, which may hold spaces and brackets).
fn parent_of(proc_root: &Path, pid: u32) -> Option<u32> {
    let t = std::fs::read_to_string(proc_root.join(pid.to_string()).join("stat")).ok()?;
    let rest = &t[t.rfind(')')? + 1..];
    rest.split_whitespace().nth(1)?.parse().ok()
}

/// Is `pid` the engine's helper or one of its descendants? Bounded walk, no `/proc/<pid>/fd` needed.
pub fn is_engine(proc_root: &Path, helper: u32, pid: u32) -> bool {
    let mut p = pid;
    for _ in 0..32 {
        if p == helper {
            return true;
        }
        match parent_of(proc_root, p) {
            Some(q) if q > 1 && q != p => p = q,
            _ => return false,
        }
    }
    false
}

fn comm(proc_root: &Path, pid: u32) -> String {
    let c = std::fs::read_to_string(proc_root.join(pid.to_string()).join("comm")).unwrap_or_default();
    let c = c.trim();
    if c.is_empty() { format!("process {pid}") } else { c.to_string() }
}

/// Look: which playback streams the engine's processes hold, and who else holds one. `asound` is `/proc/asound`, `proc_root` is `/proc`.
pub fn scan(asound: &Path, proc_root: &Path, helper: u32, own_pid: u32, playing: bool) -> Obs {
    let mut engine = Engine::Closed;
    let mut holder: Option<Holder> = None;
    for s in playback_streams(asound) {
        if s.state == PcmState::Closed {
            continue;
        }
        let engine_owned = s.owner.is_some_and(|p| is_engine(proc_root, helper, p));
        if engine_owned {
            engine = match (engine, s.state) {
                (_, PcmState::Running) => Engine::Running,
                (Engine::Running, _) => Engine::Running,
                _ => Engine::Idle,
            };
        } else if holder.is_none() {
            let (pid, name) = match s.owner {
                Some(p) => (p, comm(proc_root, p)),
                None => (0, "another program".to_string()),
            };
            // the agent's own prime is a holder like any other, but it may always be ended
            let name = if pid == own_pid { "the sound agent".to_string() } else { name };
            holder = Some(Holder { pid, name, running: s.state == PcmState::Running });
        }
    }
    Obs { playing, engine, holder }
}


/// [`is_engine`] over an [`AudioRoute`]: the parent chain comes from the route's process facts.
pub fn is_engine_via(route: &dyn iyakki_core_api::AudioRoute, helper: u32, pid: u32) -> bool {
    let mut p = pid;
    for _ in 0..32 {
        if p == helper {
            return true;
        }
        match route.process_parent(p) {
            Some(q) if q > 1 && q != p => p = q,
            _ => return false,
        }
    }
    false
}

/// [`scan`] over an [`AudioRoute`]: the streams, their owners and the owners' names are the route's facts; the decision is this file's.
pub fn scan_via(route: &dyn iyakki_core_api::AudioRoute, helper: u32, own_pid: u32, playing: bool) -> Obs {
    let mut engine = Engine::Closed;
    let mut holder: Option<Holder> = None;
    for s in crate::quiet::playback_streams_via(route) {
        if s.state == PcmState::Closed {
            continue;
        }
        let engine_owned = s.owner.is_some_and(|p| is_engine_via(route, helper, p));
        if engine_owned {
            engine = match (engine, s.state) {
                (_, PcmState::Running) => Engine::Running,
                (Engine::Running, _) => Engine::Running,
                _ => Engine::Idle,
            };
        } else if holder.is_none() {
            let (pid, name) = match s.owner {
                Some(p) => (p, route.process_name(p).unwrap_or_else(|| format!("process {p}"))),
                None => (0, "another program".to_string()),
            };
            let name = if pid == own_pid { "the sound agent".to_string() } else { name };
            holder = Some(Holder { pid, name, running: s.state == PcmState::Running });
        }
    }
    Obs { playing, engine, holder }
}

/// What the web engine sessions of the core give the program of the sound streams of their helper (F-SDK-1800): the core reads its own `/proc/asound`
/// and its own helper's process tree, and says what it saw in words (no process id leaves it); the program never signals a process.
pub struct CoreSound;

fn look_of(obs: &Obs) -> iyakki_webview::view::SoundLook {
    use iyakki_webview::view::{SoundEngine, SoundHolder, SoundLook};
    SoundLook {
        engine: match obs.engine {
            Engine::Running => SoundEngine::Running,
            Engine::Idle => SoundEngine::Idle,
            Engine::Closed => SoundEngine::Closed,
        },
        holder: obs.holder.as_ref().map(|h| SoundHolder { name: h.name.clone(), running: h.running }),
    }
}

impl iyakki_webview::view::SoundAccess for CoreSound {
    fn look(&self, helper: u32, playing: bool) -> iyakki_webview::view::SoundLook {
        let route = iyakki_core_local::audioroute::LocalAudioRoute::system();
        look_of(&scan_via(&route, helper, std::process::id(), playing))
    }
    fn end_holder(&self, helper: u32) -> bool {
        let route = iyakki_core_local::audioroute::LocalAudioRoute::system();
        let own = std::process::id();
        // found again here, a moment ago or now: only a program that does not play is ended (the doctor's own rule), never one the caller named
        match scan_via(&route, helper, own, true).holder {
            Some(h) if !h.running => close_holder(h.pid, own),
            _ => false,
        }
    }
    fn stop_playing_holder(&self, helper: u32, name: &str) -> Result<String, String> {
        let route = iyakki_core_local::audioroute::LocalAudioRoute::system();
        let shown = name.to_string();
        // the same stop the dialog of a program that owns its helper uses: only the owner of an open playback stream, SIGTERM then SIGKILL
        CoreSound::stop_playing(helper, name, std::process::id(), &route, &move |pid| match crate::quiet::stop_owner(&crate::quiet::System, &crate::quiet::asound(), pid)? {
            crate::quiet::Stopped::Ended => Ok(format!("{shown} was ended.")),
            crate::quiet::Stopped::Killed => Ok(format!("{shown} was ended by force: it did not answer.")),
        })
    }
}

impl CoreSound {
    /// The program the person said "Stop it" to: found again now, ended only while it still plays and still has the name that was asked about.
    fn stop_playing(helper: u32, name: &str, own: u32, route: &dyn iyakki_core_api::AudioRoute, end: &dyn Fn(u32) -> Result<String, String>) -> Result<String, String> {
        match scan_via(route, helper, own, true).holder {
            Some(h) if h.running && h.pid > 1 && h.pid != own && h.name == name => end(h.pid),
            Some(_) | None => Err("that program is not playing on the speaker any more".into()),
        }
    }
}

/// End an idle holder. Never this process, init, or pid 0 (unknown owner).
pub fn close_holder(pid: u32, own_pid: u32) -> bool {
    if pid <= 1 || pid == own_pid {
        return false;
    }
    // SAFETY: a plain signal to a process found a moment ago
    unsafe { libc::kill(pid as libc::pid_t, libc::SIGTERM) == 0 }
}


#[cfg(test)]
mod tests {
    use super::*;

    fn obs(playing: bool, engine: Engine, holder: Option<Holder>) -> Obs {
        Obs { playing, engine, holder }
    }
    fn s(n: u64) -> Duration {
        Duration::from_secs(n)
    }
    fn idle_holder() -> Option<Holder> {
        Some(Holder { pid: 500, name: "aplay".into(), running: false })
    }

    #[test]
    fn the_stop_it_answer_ends_a_program_only_while_it_plays_with_the_name_the_person_was_asked_about() {
        let r = iyakki_core_fake::FakeAudioRoute::default();
        r.put("card0/pcm0p/sub0/status", "closed\n");
        r.set_process(100, 1, "helper");
        let ended = std::cell::RefCell::new(Vec::new());
        let end = |pid: u32| {
            ended.borrow_mut().push(pid);
            Ok("done".to_string())
        };
        // nobody holds the speaker: nothing is ended
        assert!(CoreSound::stop_playing(100, "mpv", 1, &r, &end).is_err());
        assert!(ended.borrow().is_empty());
        r.set_process(500, 1, "mpv");
        // it holds the card but does not play: this question is about a program that plays
        r.put("card0/pcm0p/sub0/status", "state: PREPARED
owner_pid : 500
");
        assert!(CoreSound::stop_playing(100, "mpv", 1, &r, &end).is_err());
        r.put("card0/pcm0p/sub0/status", "state: RUNNING
owner_pid : 500
");
        // another name than the one asked about: not ended
        assert!(CoreSound::stop_playing(100, "aplay", 1, &r, &end).is_err());
        assert!(ended.borrow().is_empty());
        assert_eq!(CoreSound::stop_playing(100, "mpv", 1, &r, &end), Ok("done".to_string()));
        assert_eq!(*ended.borrow(), vec![500], "the core ended the process it found itself");
        // never this process
        assert!(CoreSound::stop_playing(100, "mpv", 500, &r, &end).is_err());
    }

    #[test]
    fn what_the_core_tells_the_program_of_the_speaker_is_words_without_a_process_id() {
        use iyakki_webview::view::{SoundEngine, SoundHolder};
        let l = look_of(&obs(true, Engine::Idle, idle_holder()));
        assert_eq!((l.engine, l.holder), (SoundEngine::Idle, Some(SoundHolder { name: "aplay".into(), running: false })));
        assert_eq!(look_of(&obs(true, Engine::Running, None)).engine, SoundEngine::Running);
        let c = look_of(&obs(false, Engine::Closed, Some(Holder { pid: 77, name: "mpv".into(), running: true })));
        assert_eq!(c.engine, SoundEngine::Closed);
        assert_eq!(c.holder.map(|h| (h.name, h.running)), Some(("mpv".to_string(), true)));
    }

    #[test]
    fn playing_with_a_running_engine_stream_is_fine() {
        let mut d = Doctor::new();
        for t in 0..20 {
            assert!(d.step(s(t), &obs(true, Engine::Running, None)).is_empty());
        }
    }

    #[test]
    fn a_page_that_plays_nothing_is_never_looked_at() {
        let mut d = Doctor::new();
        assert!(!d.wants_look());
        for t in 0..20 {
            assert!(d.step(s(t), &obs(false, Engine::Closed, None)).is_empty());
        }
    }

    #[test]
    fn closed_or_prepared_for_three_seconds_reconnects_then_again_then_says_it_once_and_stops() {
        for state in [Engine::Closed, Engine::Idle] {
            let mut d = Doctor::new();
            assert!(d.step(s(0), &obs(true, state, None)).is_empty());
            assert!(d.step(s(2), &obs(true, state, None)).is_empty(), "inside the grace time");
            let a = d.step(s(3), &obs(true, state, None));
            assert_eq!(a, [Action::Note(NOTE_RECONNECTING.into()), Action::Reconnect], "{state:?}");
            assert!(d.step(s(5), &obs(true, state, None)).is_empty(), "the attempt gets its time");
            let a = d.step(s(6), &obs(true, state, None));
            assert_eq!(a, [Action::Note(NOTE_RECONNECTING.into()), Action::Reconnect], "the second attempt");
            assert!(d.step(s(8), &obs(true, state, None)).is_empty());
            let a = d.step(s(9), &obs(true, state, None));
            assert_eq!(a, [Action::Note(NOTE_GIVE_UP.into())], "one message");
            for t in 10..60 {
                assert!(d.step(s(t), &obs(true, state, None)).is_empty(), "never tries again, never loops");
            }
        }
    }

    #[test]
    fn an_idle_holder_is_ended_first_a_running_one_is_only_named() {
        let mut d = Doctor::new();
        d.step(s(0), &obs(true, Engine::Closed, idle_holder()));
        let a = d.step(s(3), &obs(true, Engine::Closed, idle_holder()));
        assert_eq!(a, [Action::Note(NOTE_RECONNECTING.into()), Action::CloseHolder(500), Action::Reconnect]);
        let busy = Some(Holder { pid: 77, name: "ffplay".into(), running: true });
        let mut d = Doctor::new();
        d.step(s(0), &obs(true, Engine::Closed, busy.clone()));
        let a = d.step(s(3), &obs(true, Engine::Closed, busy));
        assert!(a.contains(&Action::Reconnect) && !a.iter().any(|x| matches!(x, Action::CloseHolder(_))));
        assert!(a.iter().any(|x| matches!(x, Action::Note(n) if n.contains("ffplay") && n.contains("77"))));
    }

    #[test]
    fn recovering_midway_stops_and_clears_the_note() {
        let mut d = Doctor::new();
        d.step(s(0), &obs(true, Engine::Closed, None));
        d.step(s(3), &obs(true, Engine::Closed, None));
        assert_eq!(d.step(s(4), &obs(true, Engine::Running, None)), [Action::Clear]);
        assert!(d.step(s(7), &obs(true, Engine::Running, None)).is_empty());
        // a later silence starts over with the grace time
        assert!(d.step(s(10), &obs(true, Engine::Idle, None)).is_empty());
        assert!(d.step(s(12), &obs(true, Engine::Idle, None)).is_empty());
        assert!(!d.step(s(13), &obs(true, Engine::Idle, None)).is_empty());
    }

    #[test]
    fn the_page_stopping_cancels_and_a_later_play_starts_fresh() {
        let mut d = Doctor::new();
        d.step(s(0), &obs(true, Engine::Closed, None));
        d.step(s(3), &obs(true, Engine::Closed, None));
        assert_eq!(d.step(s(4), &obs(false, Engine::Closed, None)), [Action::Clear]);
        assert!(!d.wants_look());
        assert!(d.step(s(5), &obs(true, Engine::Closed, None)).is_empty());
        assert!(d.step(s(7), &obs(true, Engine::Closed, None)).is_empty());
        assert!(!d.step(s(8), &obs(true, Engine::Closed, None)).is_empty());
        // after giving up, stopping and playing again gets a new set of attempts and the note goes away
        let mut d = Doctor::new();
        for t in [0, 3, 6, 9] {
            d.step(s(t), &obs(true, Engine::Closed, None));
        }
        assert_eq!(d.step(s(10), &obs(false, Engine::Closed, None)), [Action::Clear]);
    }

    fn tree(tag: &str) -> std::path::PathBuf {
        let r = std::env::temp_dir().join(format!("sounddoctor-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&r);
        std::fs::create_dir_all(r.join("asound")).unwrap();
        std::fs::create_dir_all(r.join("proc")).unwrap();
        r
    }
    fn stream(r: &Path, status: &str) {
        let d = r.join("asound/card0/pcm0p/sub0");
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("status"), status).unwrap();
    }
    fn process(r: &Path, pid: u32, ppid: u32, name: &str) {
        let d = r.join("proc").join(pid.to_string());
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("stat"), format!("{pid} ({name} x) S {ppid} 1 1 0 -1\n")).unwrap();
        std::fs::write(d.join("comm"), format!("{name}\n")).unwrap();
    }

    #[test]
    fn the_scan_tells_engine_streams_from_other_programs_by_ancestry() {
        let r = tree("scan");
        process(&r, 100, 1, "iyakki-webview"); // the helper
        process(&r, 110, 100, "WPEWebProcess");
        process(&r, 500, 1, "aplay");
        let (a, p) = (r.join("asound"), r.join("proc"));
        stream(&r, "closed\n");
        assert_eq!(scan(&a, &p, 100, 1, true), obs(true, Engine::Closed, None), "closed: nobody");
        stream(&r, "state: PREPARED\nowner_pid : 110\n");
        assert_eq!(scan(&a, &p, 100, 1, true), obs(true, Engine::Idle, None));
        stream(&r, "state: RUNNING\nowner_pid : 110\n");
        assert_eq!(scan(&a, &p, 100, 1, true).engine, Engine::Running);
        stream(&r, "state: PREPARED\nowner_pid : 500\n");
        assert_eq!(scan(&a, &p, 100, 1, true), obs(true, Engine::Closed, Some(Holder { pid: 500, name: "aplay".into(), running: false })));
        stream(&r, "state: RUNNING\nowner_pid : 500\n");
        assert!(scan(&a, &p, 100, 1, true).holder.unwrap().running);
        stream(&r, "state: PREPARED\nowner_pid : 500\n");
        assert_eq!(scan(&a, &p, 100, 500, true).holder.unwrap().name, "the sound agent", "the agent's own open is named so");
        assert!(!is_engine(&p, 100, 500) && is_engine(&p, 100, 110) && is_engine(&p, 100, 100));
        assert_eq!(scan(&r.join("none"), &p, 100, 1, true), obs(true, Engine::Closed, None));
        let _ = std::fs::remove_dir_all(&r);
    }

    #[test]
    fn a_page_whose_sound_goes_through_the_mixer_is_healthy_and_the_mixers_writer_is_never_ended() {
        let aplay = Some(Holder { pid: 500, name: "aplay".into(), running: false });
        // the engine holds no stream, the mixer's aplay holds the card: with sound carried that is fine and quiet
        let mut d = Doctor::new();
        for t in 0..30 {
            let o = through_mixer(obs(true, Engine::Closed, aplay.clone()), true);
            assert_eq!(o.engine, Engine::Running);
            assert!(d.step(s(t), &o).is_empty(), "no false alarm at {t}");
        }
        // nothing arriving: the doctor may reconnect the page, but never ends the mixer's writer
        let mut d = Doctor::new();
        d.step(s(0), &through_mixer(obs(true, Engine::Closed, aplay.clone()), false));
        let a = d.step(s(3), &through_mixer(obs(true, Engine::Closed, aplay), false));
        assert_eq!(a, [Action::Note(NOTE_RECONNECTING.into()), Action::Reconnect]);
    }

    #[test]
    fn pids_that_must_not_be_ended_are_refused() {
        assert!(!close_holder(0, 9) && !close_holder(1, 9) && !close_holder(9, 9));
    }

    #[test]
    fn audio_error_lines_are_recognised() {
        assert!(audio_error_line("0:00:01 WARN alsasink gstalsasink.c:880:gst_alsasink_open: Could not open audio device for playback."));
        assert!(audio_error_line("ERROR autoaudiosink: Failed to find a usable audio sink"));
        assert!(!audio_error_line("INFO alsasink: opened"));
        assert!(!audio_error_line("WARN webkit: something about fonts"));
    }

    #[test]
    fn the_reconnect_script_touches_only_playing_media_and_restores_the_position() {
        assert!(RECONNECT_JS.contains("querySelectorAll('video,audio')") && RECONNECT_JS.contains("m.paused||m.ended") && RECONNECT_JS.contains("currentTime=t") && RECONNECT_JS.contains("m.play()"));
    }

    #[test]
    fn the_scan_over_a_route_sees_the_engines_stream_by_its_parent_chain_and_names_an_outside_holder() {
        let r = iyakki_core_fake::FakeAudioRoute::default();
        r.put("card0/pcm0p/sub0/status", "state: PREPARED\nowner_pid : 120\n");
        r.put("card0/pcm1p/sub0/status", "state: RUNNING\nowner_pid : 900\n");
        r.put("card0/pcm0c/sub0/status", "state: RUNNING\nowner_pid : 5\n");
        r.set_process(120, 110, "web-child");
        r.set_process(110, 100, "web-helper");
        r.set_process(900, 1, "mpv");
        assert!(is_engine_via(&r, 100, 120) && !is_engine_via(&r, 100, 900));
        let o = scan_via(&r, 100, 1, true);
        assert_eq!(o.engine, Engine::Idle, "the engine's own stream is only prepared");
        assert_eq!(o.holder, Some(Holder { pid: 900, name: "mpv".into(), running: true }));
        assert!(o.playing);
        // an unknown owner and the agent's own prime
        r.put("card0/pcm1p/sub0/status", "state: OPEN\n");
        assert_eq!(scan_via(&r, 100, 1, false).holder, Some(Holder { pid: 0, name: "another program".into(), running: false }));
        r.put("card0/pcm1p/sub0/status", "state: OPEN\nowner_pid : 7\n");
        assert_eq!(scan_via(&r, 100, 7, false).holder.unwrap().name, "the sound agent");
        assert!(r.calls().iter().any(|c| c == "parent:120"), "the chain was asked of the route");
    }
}

#[cfg(test)]
use std::time::Duration;
