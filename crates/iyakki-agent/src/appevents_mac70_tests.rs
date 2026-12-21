//! Lane mac70 (2026-12-16): more of the app events of the REAL core on a Mac build host, in one process: `Services::app_events` on the private test root, the core's own
//! scope table, the real readers of the data folder (the wake phrase counter, the staged update folder, the download note, the app's own storage files) through
//! `real_inputs`, and the hub's own wake timer. The only stand-in is the outside network (`testfix::Offline`). What a Mac has no hardware or kernel files for (USB bus,
//! battery, pressure file) is not claimed.

use crate::appevent_sources::{real_inputs, SourcedEvents};
use crate::testfix::Real;
use iyakki_core_api::appevents::{AppEvent, AppEvents, Val};

fn show(e: &AppEvent) -> String {
    let f: Vec<String> = e.payload.iter().map(|(k, v)| format!("{k}={}", match v { Val::Text(t) => t.clone(), Val::Int(n) => n.to_string(), Val::Bool(b) => b.to_string() })).collect();
    format!("{} {}", e.name, f.join(" ")).trim().to_string()
}

fn heard(evs: Vec<AppEvent>) -> Vec<String> {
    evs.iter().filter(|e| !e.is_missed()).map(show).collect()
}

/// F-SDK-207 over the real readers: a staged update folder of the update centre, the update centre page's download note
/// and a pushed failed install reach an app that listens, as words (the fixed name `system update`, a component, a phase); the wake phrase is refused to an app the person did not grant it, once each; nothing is told when nothing changed.
#[test]
fn a_staged_update_the_download_note_and_a_failed_install_reach_an_app_through_the_real_readers() {
    iyakki_testkit::run("appev-mac70-207", |cx| {
        let fx = iyakki_testkit::fixture::boot::<Real>(cx);
        let dir = fx.core.services.dir().to_path_buf();
        let hub = fx.core.services.app_events.clone();
        let src = SourcedEvents::new(hub.clone(), real_inputs(&fx.core.services));
        // the wake phrase is the person's grant, not the built-in table's: the core refuses it in words, and the two update events are heard
        let no = src.register("kit-ann", "sample", "voice.wake_heard", "").unwrap_err();
        assert!(no.contains("does not hold events.voice") && no.contains("the person grants it first"), "{no}");
        for e in ["updates.changed", "transfer.finished"] {
            src.register("kit-ann", "sample", e, "").unwrap();
        }
        src.start("kit-ann", "sample");
        src.look();
        assert!(heard(src.poll("kit-ann", "sample", 10)).is_empty(), "the first look only remembers");
        std::fs::create_dir_all(crate::sysupdate::staged_root(&dir).join("v2")).unwrap();
        crate::appevent_more::note_download_made(&dir, "system update", true);
        crate::appevent_more::transfer_finished(&*hub, "kit-ann", "install", "Notes", false);
        src.look();
        src.look();
        let got = heard(src.poll("kit-ann", "sample", 20));
        for want in ["updates.changed component=system phase=downloaded", "transfer.finished kind=install name=Notes outcome=failed", "transfer.finished kind=download name=system update outcome=finished"] {
            assert_eq!(got.iter().filter(|g| g.as_str() == want).count(), 1, "{want} once: {got:?}");
        }
        src.look();
        assert!(heard(src.poll("kit-ann", "sample", 10)).is_empty(), "nothing changed, nothing told");
        // another person who listens hears the machine's news (the counter, the staged update) but never this person's install
        src.register("kit-bob", "sample", "transfer.finished", "").unwrap();
        src.start("kit-bob", "sample");
        crate::appevent_more::transfer_finished(&*hub, "kit-ann", "install", "Tea", true);
        assert!(heard(src.poll("kit-bob", "sample", 10)).iter().all(|g| !g.contains("Tea")), "an install is its person's own news");
    });
}

/// F-SDK-203 over the real core: an app asks to be woken at a time, the hub's own timer fires it once when the time has come (late when the app was away), and the
/// app's own storage files, read by the real reader from the data folder, tell it near full and full and ok again (words only, never a path), for that person only.
#[test]
fn a_wake_time_fires_once_from_the_real_hubs_timer_and_the_apps_own_storage_files_tell_near_full_and_full() {
    iyakki_testkit::run("appev-mac70-203", |cx| {
        let fx = iyakki_testkit::fixture::boot::<Real>(cx);
        let dir = fx.core.services.dir().to_path_buf();
        let hub = fx.core.services.app_events.clone();
        // the wake: nothing is due yet, then it is due and fires once
        hub.register("kit-ann", "sample", "app.wake", "").ok();
        hub.start("kit-ann", "sample");
        let _ = hub.poll("kit-ann", "sample", 10);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
        hub.wake_at("kit-ann", "sample", now + 400, "tea").unwrap();
        assert_eq!(hub.fire_wakes(), 0, "not due yet");
        // the timer fires once its time has come: ask until it does (bounded), instead of sleeping past it
        let fired = iyakki_testkit::wait_for_state(iyakki_testkit::BUDGET, || match hub.fire_wakes() {
            0 => Err("not due yet".to_string()),
            n => Ok(n),
        });
        assert_eq!(fired, 1, "due now: the timer fires it");
        assert_eq!(hub.fire_wakes(), 0, "once");
        let got = heard(hub.poll("kit-ann", "sample", 10));
        assert!(got.iter().any(|g| g.starts_with("app.wake") && g.contains("tea")), "{got:?}");
        assert!(hub.wakes("kit-ann", "sample").is_empty(), "a fired wake is gone from the list");
        // the storage: the real reader counts the app's own files in the person's folder of the tile storage
        let folder = dir.join("appdata").join("tile-sdk").join("kit-ann");
        std::fs::create_dir_all(&folder).unwrap();
        let src = SourcedEvents::new(hub.clone(), real_inputs(&fx.core.services));
        src.register("kit-ann", "sample", "storage.quota", "").unwrap();
        src.register("kit-bob", "sample", "storage.quota", "").unwrap();
        src.start("kit-ann", "sample");
        src.start("kit-bob", "sample");
        std::fs::write(folder.join("sample.json"), vec![b'x'; 1024]).unwrap();
        src.look();
        assert!(heard(src.poll("kit-ann", "sample", 10)).is_empty(), "plenty of room: nothing to say");
        std::fs::write(folder.join("sample.json"), vec![b'x'; 15 * 1024 * 1024 + 512 * 1024]).unwrap();
        src.look();
        let near = heard(src.poll("kit-ann", "sample", 10));
        assert!(near.iter().any(|g| g.starts_with("storage.quota") && g.contains("near_full")), "{near:?}");
        assert!(near.iter().all(|g| !g.contains("appdata") && !g.contains(&dir.display().to_string())), "words only, no path: {near:?}");
        std::fs::write(folder.join("sample.json"), vec![b'x'; 17 * 1024 * 1024]).unwrap();
        src.look();
        assert!(heard(src.poll("kit-ann", "sample", 10)).iter().any(|g| g.starts_with("storage.quota") && g.contains("full") && !g.contains("near_full")));
        std::fs::write(folder.join("sample.json"), vec![b'x'; 1024]).unwrap();
        src.look();
        assert!(heard(src.poll("kit-ann", "sample", 10)).iter().any(|g| g.starts_with("storage.quota") && g.contains("state=ok")));
        assert!(heard(src.poll("kit-bob", "sample", 10)).is_empty(), "another person's app storage is not this person's news");
    });
}
