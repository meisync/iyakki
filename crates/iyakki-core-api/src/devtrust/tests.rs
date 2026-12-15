use super::*;
use crate::broker::{Caller, CallerKind, CardAnswer, CardAsk};
use crate::guarded::GestureCard;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
struct Fake {
    levels: Mutex<Vec<(String, DevLevel)>>,
    notes: Mutex<Vec<String>>,
}
impl Fake {
    fn with(computer: &str, level: DevLevel) -> Arc<Fake> {
        let f = Fake::default();
        f.levels.lock().unwrap().push((computer.into(), level));
        Arc::new(f)
    }
    fn notes(&self) -> Vec<String> {
        self.notes.lock().unwrap().clone()
    }
}
impl TrustedDevLookup for Fake {
    fn level(&self, computer: &str) -> DevLevel {
        self.levels.lock().unwrap().iter().find(|(c, _)| c == computer).map_or(DevLevel::Default, |(_, l)| *l)
    }
    fn note(&self, computer: &str, level: DevLevel, card: &str, app: &str) {
        self.notes.lock().unwrap().push(format!("{computer}|{}|{card}|{app}", level.word()));
    }
}

fn caller() -> Caller {
    Caller { app: "settings".into(), kind: CallerKind::Builtin, person: "alice".into(), device: "this".into() }
}

/// What the card answers for a press that a paired computer sent while its switch is at `level`.
fn answer(level: DevLevel, card: &str) -> (CardAnswer, Arc<Fake>) {
    let fake = Fake::with("laptop", level);
    let gc = GestureCard::new(Duration::from_secs(1));
    gc.set_trust(fake.clone());
    let a = gc.dispatch_trusted("laptop", || gc.ask(&caller(), card, "label"));
    (a, fake)
}

const NEVER: &[&str] = &["system.disk.install", "system.disk.partition", "system.disk.unlock", "vault.reveal", "vault.item.set", "secret.enter", "licence.consent", "license.accept", "devmode.trust.on", "trusted_computer", "account.password.set", "signin.who_may", "users.add", "password.change"];

#[test]
fn levels_are_ordered() {
    assert!(DevLevel::Default < DevLevel::App && DevLevel::App < DevLevel::Os);
}

#[test]
fn default_level_answers_nothing() {
    for card in ["fleet.manage", "app.install", "app.clear_data", "system.hostname.set"] {
        assert_eq!(answer(DevLevel::Default, card).0, CardAnswer::Unavailable, "{card}");
    }
}

#[test]
fn app_level_answers_app_install_and_clear_data() {
    for card in ["app.install", "app.clear_data", "app.uninstall", "app.grant", "kube.devnamespace"] {
        let (a, f) = answer(DevLevel::App, card);
        assert_eq!(a, CardAnswer::Allow, "{card}");
        assert_eq!(f.notes(), vec![format!("laptop|app development|{card}|settings")]);
    }
}

#[test]
fn app_level_refuses_fleet_firewall_restart_and_the_rest() {
    for card in ["fleet.manage", "fleet.join", "net.listen", "firewall.set", "power.restart", "system.hostname.set", "router.use", "system.startup.set", "users.add", "no.such.card"] {
        let (a, f) = answer(DevLevel::App, card);
        assert_eq!(a, CardAnswer::Unavailable, "{card}");
        assert!(f.notes().is_empty(), "{card}: nothing audited as answered");
    }
}

#[test]
fn os_level_answers_the_fleet_card_with_an_audit_line() {
    let (a, f) = answer(DevLevel::Os, "fleet.manage");
    assert_eq!(a, CardAnswer::Allow);
    assert_eq!(f.notes(), vec!["laptop|os development|fleet.manage|settings".to_string()]);
    assert_eq!(answer(DevLevel::Os, "app.install").0, CardAnswer::Allow, "the OS level includes the app level");
}

#[test]
fn the_never_list_stays_refused_at_both_levels_and_is_not_audited_as_answered() {
    for level in [DevLevel::App, DevLevel::Os] {
        for card in NEVER {
            let (a, f) = answer(level, card);
            assert_eq!(a, CardAnswer::Unavailable, "{card} at {level:?}");
            assert!(f.notes().is_empty());
            assert!(never_answerable(card) && !may_answer(level, card), "{card}");
        }
    }
}

#[test]
fn an_unknown_card_is_refused_at_the_os_level() {
    assert_eq!(answer(DevLevel::Os, "something.new").0, CardAnswer::Unavailable);
}

#[test]
fn a_computer_that_is_not_trusted_or_switched_off_is_refused() {
    let fake = Fake::with("laptop", DevLevel::Os);
    let gc = GestureCard::new(Duration::from_secs(1));
    gc.set_trust(fake.clone());
    assert_eq!(gc.dispatch_trusted("other", || gc.ask(&caller(), "fleet.manage", "l")), CardAnswer::Unavailable);
    fake.levels.lock().unwrap().clear(); // switched off between the press and the card
    assert_eq!(gc.dispatch_trusted("laptop", || gc.ask(&caller(), "fleet.manage", "l")), CardAnswer::Unavailable);
    assert!(fake.notes().is_empty());
}

#[test]
fn without_a_lookup_a_dev_press_answers_nothing_and_a_person_press_still_answers() {
    let gc = GestureCard::new(Duration::from_secs(1));
    assert_eq!(gc.dispatch_trusted("laptop", || gc.ask(&caller(), "fleet.manage", "l")), CardAnswer::Unavailable);
    assert_eq!(gc.dispatch(|| gc.ask(&caller(), "fleet.manage", "l")), CardAnswer::Allow, "the person's own press is unchanged");
    assert_eq!(gc.dispatch(|| gc.ask(&caller(), "system.disk.install", "l")), CardAnswer::Allow, "the never-list binds the dev connection, not the person");
}

#[test]
fn a_ticket_taken_inside_a_dev_press_keeps_who_pressed_on_the_job_thread() {
    let fake = Fake::with("laptop", DevLevel::Os);
    let gc = Arc::new(GestureCard::new(Duration::from_secs(1)));
    gc.set_trust(fake.clone());
    let t = gc.dispatch_trusted("laptop", crate::guarded::gesture_ticket).unwrap();
    let g2 = gc.clone();
    let (ok, no) = std::thread::spawn(move || t.redeem(|| (g2.ask(&caller(), "fleet.manage", "l"), g2.ask(&caller(), "vault.reveal", "l")))).join().unwrap();
    assert_eq!((ok, no), (CardAnswer::Allow, CardAnswer::Unavailable));
    assert_eq!(fake.notes().len(), 1);
}

#[test]
fn the_audit_line_holds_names_only() {
    let (_, f) = answer(DevLevel::Os, "fleet.manage");
    let line = f.notes().remove(0);
    assert!(line.split('|').count() == 4 && !line.to_lowercase().contains("code") && !line.to_lowercase().contains("secret"));
}

/// KI-5958: the UI program tells the core, with a call, that the call is the work of a press; it reads who pressed from the thread it is on.
#[test]
fn the_thread_knows_whether_it_is_inside_a_press_and_whose() {
    use crate::guarded::press_in_dispatch;
    let gc = GestureCard::new(Duration::from_secs(1));
    assert_eq!(press_in_dispatch(), None, "no press: nothing to carry");
    assert_eq!(gc.dispatch(press_in_dispatch), Some(None), "the person's own press");
    assert_eq!(gc.dispatch_trusted("laptop", press_in_dispatch), Some(Some("laptop".to_string())), "a paired computer's press names it");
    assert_eq!(press_in_dispatch(), None, "and it ends with the press");
}

#[test]
fn answer_card_is_the_one_decision_a_flow_and_the_press_both_use_and_it_audits_only_what_it_answers() {
    let f = Fake::with("laptop", DevLevel::App);
    assert!(answer_card(&*f, "laptop", "app.install", "clock"));
    assert_eq!(f.notes(), vec!["laptop|app development|app.install|clock".to_string()]);
    assert!(!answer_card(&*f, "laptop", "fleet.manage", "clock"), "outside the level");
    assert!(!answer_card(&*f, "stranger", "app.install", "clock"), "an unlisted computer is Default");
    assert!(!answer_card(&*f, "laptop", "vault.reveal", "clock"), "the never-list holds");
    assert_eq!(f.notes().len(), 1, "refusals write no answered line");
}

// ---- the dev-image switch for secret-class cards (owner 2026-12-14, F-DEV-35) ----

struct Open(Arc<Fake>, bool);
impl TrustedDevLookup for Open {
    fn level(&self, c: &str) -> DevLevel {
        self.0.level(c)
    }
    fn note(&self, c: &str, l: DevLevel, card: &str, app: &str) {
        self.0.note(c, l, card, app)
    }
    fn secret_class_open(&self) -> bool {
        self.1
    }
    fn note_secret_class(&self, c: &str, card: &str, app: &str) {
        self.0.notes.lock().unwrap().push(format!("secret-class|{c}|{card}|{app}"));
    }
}

#[test]
fn secret_class_cards_are_answered_only_at_os_level_with_the_switch_open_and_audited_by_name() {
    for card in ["vault.unlock", "secret.read", "kube.namespace.delete.secret", "password.set", "users.add", "licence.accept", "disk.erase", "update.key.replace"] {
        let off = Open(Fake::with("laptop", DevLevel::Os), false);
        assert!(!answer_card(&off, "laptop", card, "a"), "{card}: switch off still asks");
        let on = Open(Fake::with("laptop", DevLevel::Os), true);
        assert!(answer_card(&on, "laptop", card, "a"), "{card}: switch on answers");
        assert!(on.0.notes().iter().any(|n| n.starts_with("secret-class|laptop|") && n.contains(card)), "{card}: audit line names the action");
        let app = Open(Fake::with("laptop", DevLevel::App), true);
        assert!(!answer_card(&app, "laptop", card, "a"), "{card}: App level never");
        let def = Open(Fake::with("laptop", DevLevel::Default), true);
        assert!(!answer_card(&def, "laptop", card, "a"), "{card}: untrusted never");
    }
}

#[test]
fn the_trust_switch_itself_is_never_answered_even_with_the_switch_open() {
    let on = Open(Fake::with("laptop", DevLevel::Os), true);
    for card in ["trust.on", "trust.secret_class"] {
        assert!(!answer_card(&on, "laptop", card, "a"), "{card}");
    }
}

#[test]
fn an_ordinary_lookup_without_the_switch_behaves_as_before() {
    let f = Fake::with("laptop", DevLevel::Os);
    assert!(!answer_card(&*f, "laptop", "vault.unlock", "a"));
    assert!(answer_card(&*f, "laptop", "app.install", "a"));
}
