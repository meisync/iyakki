//! KI-9830: a line whose command the IYAKKI terminal does not have must not ask the person for a yes and then say "command not found".
use super::*;
use iyakki_proxy::{Upstream, UpstreamResponse};
use iyakki_core_api::terminal::Terminal;

struct Dead;
impl Upstream for Dead {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<UpstreamResponse, String> {
        Err("offline".into())
    }
}

struct Admin;
impl PolicySource for Admin {
    fn policy_of(&self, _: &str) -> Option<Policy> {
        Some(iyakki_sec::policy::Role::Admin.template())
    }
}

fn terms(tag: &str) -> Terminals {
    let d = std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("iyakki-termfacet-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let t = Terminals::new(Services::open(&d.join("svc"), Arc::new(Dead), Arc::new(Dead)).unwrap());
    t.set_policies(Arc::new(Admin));
    t
}

#[test]
fn a_command_the_terminal_does_not_have_is_answered_at_once_and_says_what_it_runs() {
    let t = terms("unknown");
    let id = t.open("admin", "sample").unwrap().id;
    let r = t.run("admin", &id, "uname -r").unwrap();
    assert!(r.approval.is_none(), "no question for a command that cannot run: {r:?}");
    assert!(r.text.contains("uname: command not found"), "{:?}", r.text);
    assert!(r.text.contains("help") && r.text.contains("full terminal"), "the answer says where commands are: {:?}", r.text);
    // a pipe with one unknown stage is the same
    assert!(t.run("admin", &id, "ls | uname").unwrap().approval.is_none());
    // the terminal is not stuck waiting
    assert!(t.run("admin", &id, "pwd").unwrap().approval.is_none());
}

#[test]
fn commands_the_terminal_has_still_ask_or_run_as_before() {
    let t = terms("known");
    let id = t.open("admin", "sample").unwrap().id;
    assert!(t.run("admin", &id, "help").unwrap().approval.is_none());
    let r = t.run("admin", &id, "mkdir x").unwrap();
    assert!(r.approval.is_some(), "a command that changes something still waits for the yes");
    t.decide("admin", &id, &r.approval.unwrap().call, false).unwrap();
    assert!(t.run("admin", &id, "rm nothing").unwrap().approval.is_some());
}
