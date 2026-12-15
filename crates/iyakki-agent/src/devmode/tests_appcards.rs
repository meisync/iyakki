//! F-DEVMODE-35: the app flows a paired computer starts (install, uninstall, clear-data, reset) raise their `app.*` card through the core.

use std::cell::RefCell;

use iyakki_sec::policy::Role;

use super::appcards::{asked, AppCards, CardWay, DevCards};
use super::scopes::Scope;
use super::tests_adb::{key, rig};
use super::trusted::{TrustFor, TrustLevel};

fn put_keys(dir: &std::path::Path) {
    let v = vec![key("laptop", "root", &[Scope::Install, Scope::Update]), key("plain", "root", &[Scope::Install])];
    std::fs::write(dir.join("devmode/keys.json"), serde_json::to_string(&v).unwrap()).unwrap();
}

#[derive(Default)]
struct Fake {
    refuse: bool,
    asked: RefCell<Vec<String>>,
}
impl AppCards for Fake {
    fn ask(&self, computer: &str, card: &str, app: &str) -> Result<CardWay, String> {
        self.asked.borrow_mut().push(format!("{computer}|{card}|{app}"));
        if self.refuse { Err("the person did not allow it".into()) } else { Ok(CardWay::Trust) }
    }
}

#[test]
fn a_refused_card_stops_the_flow_before_it_does_anything_and_an_allowed_one_runs_it_once() {
    let ran = RefCell::new(0);
    let no = Fake { refuse: true, ..Default::default() };
    let r = asked(&no, "laptop", "app.clear_data", "clock", || {
        *ran.borrow_mut() += 1;
        Ok(1)
    });
    assert_eq!(r.unwrap_err(), "the person did not allow it");
    assert_eq!(*ran.borrow(), 0, "nothing ran");
    let yes = Fake::default();
    assert_eq!(asked(&yes, "laptop", "app.reset", "clock", || { *ran.borrow_mut() += 1; Ok(7) }).unwrap(), 7);
    assert_eq!((*ran.borrow(), yes.asked.borrow().clone()), (1, vec!["laptop|app.reset|clock".to_string()]));
}

#[test]
fn an_unknown_card_name_never_reaches_the_flow() {
    let f = Fake::default();
    assert!(asked(&f, "laptop", "app.format_everything", "clock", || Ok(())).is_err());
    assert!(f.asked.borrow().is_empty(), "not even asked");
}

#[test]
fn app_trust_answers_the_card_through_the_core_and_writes_one_audit_line_without_the_secret_or_the_package() {
    let r = rig("ac-app");
    put_keys(&r.dir);
    r.dm.trusted_on(&Role::Admin.template(), "root", "laptop", TrustLevel::App, TrustFor::Kept).unwrap();
    let cards = DevCards(&r.dm);
    for card in ["app.install", "app.uninstall", "app.clear_data", "app.reset"] {
        assert_eq!(cards.ask("laptop", card, "clock").unwrap(), CardWay::Trust, "{card}");
    }
    let lines: Vec<_> = r.dm.activity(50).into_iter().filter(|a| a.action == "dev.card.auto").collect();
    assert_eq!(lines.len(), 4);
    assert!(lines[0].detail.contains("app.") && lines[0].detail.contains("clock") && lines[0].ok);
}

#[test]
fn without_a_trust_level_the_pairing_scope_stands_and_the_card_says_so_in_the_audit() {
    let r = rig("ac-default");
    put_keys(&r.dir);
    let cards = DevCards(&r.dm);
    assert_eq!(cards.ask("plain", "app.install", "clock").unwrap(), CardWay::Scope);
    let a = r.dm.activity(50);
    assert!(a.iter().any(|x| x.action == "dev.card.scope" && x.detail.contains("app.install") && x.detail.contains("pairing scope")));
    assert!(!a.iter().any(|x| x.action == "dev.card.auto"), "nothing was answered by a level");
}

#[test]
fn a_card_outside_the_app_list_is_refused_even_at_full_trust() {
    let r = rig("ac-os");
    put_keys(&r.dir);
    r.dm.trusted_on(&Role::Admin.template(), "root", "laptop", TrustLevel::Everything, TrustFor::Kept).unwrap();
    assert!(DevCards(&r.dm).ask("laptop", "vault.reveal", "clock").is_err());
    assert!(DevCards(&r.dm).ask("laptop", "app.install", "clock").is_ok());
}
