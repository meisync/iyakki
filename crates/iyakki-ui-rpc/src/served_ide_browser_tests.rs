//! KI-44703: a typed address in the IDE Browser tab reaches the core's rules over the socket, held to the account signed in.
use super::*;
use iyakki_accounts::UserStore;
use iyakki_sec::policy::Role;
use std::sync::Mutex;

use crate::Host;

/// The core's facet at the socket boundary: it records who it was asked for.
#[derive(Default)]
struct Recorder {
    seen: Mutex<Vec<String>>,
}
impl IdeAddressFacet for Recorder {
    fn normalize(&self, user: &str, ws: &str, raw: &str) -> Result<String, String> {
        self.seen.lock().unwrap().push(format!("normalize {user} {ws} {raw}"));
        if raw.starts_with("javascript:") {
            return Err("only http and https addresses can be opened".into());
        }
        Ok(format!("https://{raw}"))
    }
    fn set_trusted(&self, user: &str, ws: &str, hosts: Vec<String>) {
        self.seen.lock().unwrap().push(format!("trusted {user} {ws} {}", hosts.join(",")));
    }
}

fn machine(tag: &str) -> (Host, IdeBrowserObj, Arc<Recorder>, iyakki_testkit::TestRoot) {
    let root = iyakki_testkit::TestRoot::new(tag);
    let dir = root.path().to_path_buf();
    let mut users = UserStore::open(&dir.join("users.json")).unwrap();
    users.create_first_admin("ann", "annpass12345").unwrap();
    users.add_local("bob", "bobpass12345", Role::User).unwrap();
    let accounts: Arc<dyn iyakki_agent_api::AccountsApi> = Arc::new(Arc::new(Mutex::new(users)));
    let host = Host::new();
    host.side_for_test(accounts, Arc::new(|_, _| {}));
    let recorder = Arc::new(Recorder::default());
    (host, IdeBrowserObj { facet: recorder.clone() }, recorder, root)
}

#[test]
fn a_typed_address_is_made_by_the_core_for_the_account_signed_in_whatever_name_the_program_sends() {
    let (host, obj, recorder, dir) = machine("typed");
    host.bind_for_test(1, "bob");
    let r: Result<String, String> = serde_json::from_value(obj.serve(&Registry { host: &host, conn: 1 }, "normalize", json!(["site", "example.com"])).expect("served")).unwrap();
    assert_eq!(r.unwrap(), "https://example.com");
    let bad: Result<String, String> = serde_json::from_value(obj.serve(&Registry { host: &host, conn: 1 }, "normalize", json!(["site", "javascript:alert(1)"])).unwrap()).unwrap();
    assert!(bad.unwrap_err().contains("only http and https"));
    assert_eq!(recorder.seen.lock().unwrap()[0], "normalize bob site example.com", "the core's account, not a name from the program");
}

#[test]
fn nobody_signed_in_gets_a_refusal_and_nothing_is_kept_and_a_flood_of_hosts_is_refused() {
    let (host, obj, recorder, dir) = machine("anon");
    assert!(obj.serve(&Registry { host: &host, conn: 9 }, "normalize", json!(["w", "x.test"])).is_err());
    assert!(obj.serve(&Registry { host: &host, conn: 9 }, "set_trusted", json!(["w", ["a"]])).is_err());
    host.bind_for_test(1, "ann");
    let flood: Vec<String> = (0..MAX_HOSTS + 1).map(|i| format!("h{i}")).collect();
    assert!(obj.serve(&Registry { host: &host, conn: 1 }, "set_trusted", json!(["w", flood])).is_err());
    obj.serve(&Registry { host: &host, conn: 1 }, "set_trusted", json!(["w", ["10.0.0.5"]])).unwrap();
    assert_eq!(*recorder.seen.lock().unwrap(), vec!["trusted ann w 10.0.0.5".to_string()]);
}
