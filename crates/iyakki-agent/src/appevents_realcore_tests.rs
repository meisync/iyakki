//! The app events engine of the REAL core (F-SDK-189b, F-SDK-203, F-SDK-206, F-SDK-7489): `Services::app_events` with its store on the disk of a private
//! test root, the core's own scope table (`AgentScopes`: the signed table of built-in apps), the real sign-in call as a source, the real `locale` file reader
//! of the machine and the firewall hook the core gives the engine. The only stand-in is the outside network (`testfix::Offline`). A "restart" boots the
//! services again on the same data folder, as a live restart of the core does.

use crate::appevent_sources::{firewall_change_listener, real_inputs, SourcedEvents};
use crate::testfix::Real;
use iyakki_core_api::appevents::{AppEvent, AppEvents, Val};
use iyakki_core_api::Core;

fn show(e: &AppEvent) -> String {
    let f: Vec<String> = e.payload.iter().map(|(k, v)| format!("{k}={}", match v { Val::Text(t) => t.clone(), Val::Int(n) => n.to_string(), Val::Bool(b) => b.to_string() })).collect();
    format!("{} {}", e.name, f.join(" ")).trim().to_string()
}

fn heard(evs: Vec<AppEvent>) -> Vec<String> {
    evs.iter().filter(|e| !e.is_missed()).map(show).collect()
}

/// A real sign-in tells the engine (`session.changed`, `vault.changed`); an app that holds the scope in the core's table hears both through the core
/// handle the screen uses, and an app that does not hold it is refused at registration in words.
#[test]
fn a_real_sign_in_is_heard_through_the_core_handle_and_a_scope_the_app_does_not_hold_is_refused() {
    iyakki_testkit::run("appev-real-signin", |cx| {
        let fx = iyakki_testkit::fixture::boot::<Real>(cx);
        let ev = fx.core.core.app_events();
        assert!(ev.catalogue().iter().any(|e| e.name == "session.changed"), "the core's catalogue is served");
        ev.register("kit-ann", "sample", "session.changed", "").unwrap();
        ev.register("kit-ann", "sample", "vault.changed", "").unwrap();
        let no = ev.register("kit-ann", "not-in-the-table", "session.changed", "").unwrap_err();
        assert!(no.contains("events.session"), "{no}");
        ev.start("kit-ann", "sample");
        fx.core.sign_in("kit-ann", "kit-ann-pass-1").unwrap();
        let got = heard(ev.poll("kit-ann", "sample", 10));
        assert!(got.iter().any(|g| g == "session.changed state=signed_in"), "{got:?}");
        assert!(got.iter().any(|g| g.starts_with("vault.changed state=")), "{got:?}");
        // another person's sign-in is not this person's news
        fx.core.sign_in("kit-bob", "kit-bob-pass-1").unwrap();
        assert!(heard(ev.poll("kit-ann", "sample", 10)).iter().all(|g| !g.contains("signed_in")), "bob's sign-in reached ann");
        fx.core.audit_to(cx.audit());
    });
}

/// What the core keeps on disk survives a restart of the core: the registration, an event that came while the app was away (it arrives late, in order,
/// with a sequence number that never goes back) and the wake times an app asked for.
#[test]
fn registrations_queued_events_and_wake_times_survive_a_restart_of_the_real_core() {
    iyakki_testkit::run("appev-real-restart", |cx| {
        let fx = iyakki_testkit::fixture::boot::<Real>(cx);
        {
            let ev = fx.core.core.app_events();
            ev.register("kit-ann", "sample", "session.changed", "").unwrap();
            ev.start("kit-ann", "sample");
            fx.core.sign_in("kit-ann", "kit-ann-pass-1").unwrap();
            let first = ev.poll("kit-ann", "sample", 10);
            assert!(!first.is_empty());
            ev.stop("kit-ann", "sample");
            // the app is away: a sign-in is queued for it
            fx.core.services.on_logout("kit-ann", false);
            let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64 + 3_600_000;
            ev.wake_at("kit-ann", "sample", at, "tea").unwrap();
            assert_eq!(ev.wakes("kit-ann", "sample").len(), 1);
        }
        let fx = fx.restart::<Real>();
        let ev = fx.core.core.app_events();
        assert_eq!(ev.list("kit-ann", "sample").len(), 1, "the registration is on disk");
        assert_eq!(ev.wakes("kit-ann", "sample").len(), 1, "the wake time is on disk");
        assert!(ev.has_wakes());
        let late = ev.start("kit-ann", "sample");
        let named: Vec<String> = late.iter().filter(|e| !e.is_missed()).map(|e| format!("{}:{}", e.name, e.late)).collect();
        assert!(named.iter().any(|n| n == "session.changed:true"), "the sign-out told while the app was away arrives late: {named:?}");
        assert!(late.windows(2).all(|w| w[0].seq < w[1].seq), "in order");
        // a replay of what was delivered, marked as such
        let again = ev.replay("kit-ann", "sample", 0);
        assert!(!again.is_empty() && again.iter().all(|e| e.replayed), "{again:?}");
    });
}

/// F-SDK-206: the machine's language is read from the `locale` file in the core's own data folder by the real reader and reaches an app that listens;
/// the first look only remembers.
#[test]
fn the_locale_file_of_the_data_folder_reaches_an_app_through_the_real_inputs() {
    iyakki_testkit::run("appev-real-locale", |cx| {
        let fx = iyakki_testkit::fixture::boot::<Real>(cx);
        let dir = fx.core.services.dir().to_path_buf();
        std::fs::write(dir.join("locale"), "de_DE.UTF-8\n").unwrap();
        let src = SourcedEvents::new(fx.core.services.app_events.clone(), real_inputs(&fx.core.services));
        src.register("kit-ann", "sample", "locale.changed", "").unwrap();
        src.start("kit-ann", "sample");
        src.look();
        assert!(heard(src.poll("kit-ann", "sample", 10)).iter().all(|g| !g.starts_with("locale.changed")), "the first look only remembers");
        std::fs::write(dir.join("locale"), "fr_FR.UTF-8\n").unwrap();
        src.look();
        let got = heard(src.poll("kit-ann", "sample", 10));
        assert!(got.iter().any(|g| g.starts_with("locale.changed") && g.contains("fr_FR")), "{got:?}");
    });
}

/// F-SDK-7489: the hook the core gives the firewall engine tells the real engine one word of the catalogue and refuses anything else.
#[test]
fn the_firewall_hook_of_the_core_delivers_one_word_and_refuses_a_sentence_that_names_an_address() {
    iyakki_testkit::run("appev-real-firewall", |cx| {
        let fx = iyakki_testkit::fixture::boot::<Real>(cx);
        let hub: std::sync::Arc<dyn AppEvents> = fx.core.services.app_events.clone();
        hub.register("kit-ann", "sample", "firewall.changed", "").unwrap();
        hub.start("kit-ann", "sample");
        let hook = firewall_change_listener(hub.clone());
        hook("rules");
        hook("kept");
        hook("blocked 203.0.113.9 on port 22");
        let got = heard(hub.poll("kit-ann", "sample", 10));
        assert_eq!(got, ["firewall.changed what=rules", "firewall.changed what=kept"], "only words of the catalogue arrive, never an address");
    });
}
