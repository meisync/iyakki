//! KI-45001: the sharing backend served to the UI program, over a made-up machine (`MemBackend`) and the core's real `UserStore` (a test folder).
//! The same object over the real socket is in `iyakki-compose/tests/sharing_real.rs` (Linux).

use super::*;
use iyakki_accounts::UserStore;
use iyakki_sec::policy::Role;
use iyakki_shared::sharing::control::MemBackend;
use iyakki_shared::sharing::policy::Who;
use iyakki_shared::sharing::LinkKind;
use std::sync::Mutex;

use crate::Host;

struct M {
    host: Host,
    obj: SharingObj,
    mem: Arc<MemBackend>,
    _root: iyakki_testkit::TestRoot,
}

fn machine(tag: &str) -> M {
    let root = iyakki_testkit::TestRoot::new(tag);
    let dir = root.path().to_path_buf();
    let mut users = UserStore::open(&dir.join("users.json")).unwrap();
    users.create_first_admin("ann", "annpass12345").unwrap();
    users.add_local("bob", "bobpass12345", Role::User).unwrap();
    let accounts: Arc<dyn iyakki_agent_api::AccountsApi> = Arc::new(Arc::new(Mutex::new(users)));
    let host = Host::new();
    host.side_for_test(accounts, Arc::new(|_, _| {}));
    let mut eth = IfaceInfo::new("eth0", LinkKind::Ethernet);
    eth.default_route = true;
    eth.cidrs = IfaceInfo::from(IfaceWire { name: "x".into(), kind: LinkKind::Ethernet, carrier: true, up: true, cidrs: vec!["192.0.2.5/24".into()], routed: vec![], default_route: false, rx_bytes: 0, tx_bytes: 0 }).cidrs;
    let mem = Arc::new(MemBackend::new(vec![eth], false));
    let obj = SharingObj { backend: mem.clone() };
    M { host, obj, mem, _root: root }
}

impl M {
    fn call(&self, conn: u64, method: &str, a: Value) -> Result<Value, String> {
        self.obj.serve(&Registry { host: &self.host, conn }, method, a)
    }
}

#[test]
fn the_uplinks_the_status_and_the_policy_are_listed_for_a_signed_in_person() {
    let m = machine("list");
    m.host.bind_for_test(1, "bob");
    let ifs: Vec<IfaceWire> = serde_json::from_value(m.call(1, "interfaces", json!([])).expect("served")).unwrap();
    assert_eq!(ifs.len(), 1);
    assert_eq!((ifs[0].name.as_str(), ifs[0].default_route, ifs[0].cidrs.clone()), ("eth0", true, vec!["192.0.2.5/24".to_string()]));
    let back: IfaceInfo = ifs[0].clone().into();
    assert_eq!(back.cidrs.len(), 1, "the address survives the trip");
    let p: Policy = serde_json::from_value(m.call(1, "policy", json!([])).unwrap()).unwrap();
    assert_eq!(p.wired, Who::Admins);
}

#[test]
fn nobody_signed_in_reads_nothing_and_changes_nothing() {
    let m = machine("anon");
    assert!(m.call(9, "interfaces", json!([])).unwrap_err().contains("sign in"));
    assert!(m.call(9, "submit", json!([Request::default()])).is_err());
}

#[test]
fn a_request_is_stamped_with_the_account_and_what_the_core_says_about_it() {
    let m = machine("stamp");
    m.host.bind_for_test(1, "ann");
    m.host.bind_for_test(2, "bob");
    let lie = Request { on: true, by: "root".into(), by_admin: true, ..Default::default() };
    m.call(2, "submit", json!([lie.clone()])).unwrap();
    let r = m.mem.request();
    assert_eq!((r.by.as_str(), r.by_admin), ("bob", false), "the program's word about who asked is not used");
    m.call(1, "submit", json!([lie])).unwrap();
    let r = m.mem.request();
    assert_eq!((r.by.as_str(), r.by_admin), ("ann", true));
}

#[test]
fn the_policy_is_changed_by_an_administrator_only_and_in_their_own_name() {
    let m = machine("policy");
    m.host.bind_for_test(1, "ann");
    m.host.bind_for_test(2, "bob");
    let p = Policy { wired: Who::Users, ..Default::default() };
    let refused: Result<String, String> = serde_json::from_value(m.call(2, "set_policy", json!([p.clone()])).unwrap()).unwrap();
    assert!(refused.unwrap_err().contains("administrator"));
    assert_eq!(m.mem.policy().wired, Who::Admins);
    let line: Result<String, String> = serde_json::from_value(m.call(1, "set_policy", json!([p])).unwrap()).unwrap();
    assert!(line.clone().unwrap().contains("ann"), "{line:?}");
    assert_eq!(m.mem.policy().wired, Who::Users);
}

#[test]
fn the_hotspot_password_goes_to_administrators_only() {
    let m = machine("hot");
    m.host.bind_for_test(1, "ann");
    m.host.bind_for_test(2, "bob");
    let (ssid, pass): (String, String) = serde_json::from_value::<Option<(String, String)>>(m.call(1, "hotspot", json!([])).unwrap()).unwrap().expect("an administrator reads it");
    assert!(!ssid.is_empty() && !pass.is_empty());
    assert_eq!(serde_json::from_value::<Option<(String, String)>>(m.call(2, "hotspot", json!([])).unwrap()).unwrap(), None);
    let refused: Result<(), String> = serde_json::from_value(m.call(2, "set_hotspot", json!(["NEWNAME", "a-long-enough-pass"])).unwrap()).unwrap();
    assert!(refused.unwrap_err().contains("administrator"));
}
