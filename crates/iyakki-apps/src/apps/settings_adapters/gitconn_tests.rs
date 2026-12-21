//! Tests of the real Git connections of the Settings page Git and SSH keys (row F-SDK-460, lane U2, 2026-12-02): a connection is saved, edited, made the default,
//! removed and tested through the person's own connection store (`GitKeys::conns()`), over the one fake machine (`FakeDevicePort`, its fake Git network and its
//! made-up network policy). Before this these calls answered with the classic Settings sentence. The token goes to the vault and is in no sentence, row or
//! audit line; the test runs on a worker and is read once; a host the account may not reach is refused before any request goes out. Nothing sleeps.

use std::sync::atomic::Ordering;
use std::time::Duration;

use iyakki_app_settings_developer::ports::{ConnSpec, GitRow};
use iyakki_testkit::wait_until;

use super::developer;
use super::tests::world;

const WAIT: Duration = Duration::from_secs(10);
const TOKEN: &str = "tok-CANARY-9f3a1c";

fn spec(name: &str, url: &str) -> ConnSpec {
    ConnSpec { id: None, name: name.into(), kind: 2, url: url.into(), account: String::new(), method: 0, token: TOKEN.into(), key: String::new(), pin: None }
}

fn conns(rows: &[GitRow]) -> Vec<(String, String, bool)> {
    rows.iter().filter_map(|r| if let GitRow::Conn { id, name, default, .. } = r { Some((id.clone(), name.clone(), *default)) } else { None }).collect()
}

#[test]
fn a_connection_is_saved_with_its_token_in_the_vault_the_first_is_the_default_and_a_name_is_not_taken_twice() {
    let (env, f) = world("gc-save", true);
    let (_d, git, _u) = developer::ports(&env);
    let said = git.save_connection(&spec("home", "https://git.example.org/")).unwrap();
    assert!(said.contains("home") && !said.contains(TOKEN), "{said}");
    let list = conns(&git.rows());
    assert_eq!(list.len(), 1);
    assert!(list[0].2, "the first connection is the default");
    assert!(git.save_connection(&spec("Home", "https://other.example.org")).unwrap_err().contains("already a connection called"));
    assert!(git.save_connection(&spec("", "https://x.example.org")).is_err(), "a connection has a name");
    assert!(git.save_connection(&spec("bad", "ftp://x.example.org")).is_err(), "only a web address");
    let mut no_token = spec("work", "https://git.work.example.org");
    no_token.token.clear();
    assert!(git.save_connection(&no_token).unwrap_err().contains("token"), "a token connection with no token is refused");
    assert_eq!(conns(&git.rows()).len(), 1, "a refused save stores nothing");
    let mut bad_kind = spec("odd", "https://git.odd.example.org");
    bad_kind.kind = 9;
    assert!(git.save_connection(&bad_kind).is_err());
    let all = format!("{:?}{:?}", git.rows(), f.audit_lines.lock().unwrap());
    assert!(!all.contains(TOKEN), "the token is in no row and no audit line");
    assert!(f.audit_lines.lock().unwrap().iter().any(|(a, _)| a.contains("connect.add")), "the connection store audits the add as it always did");
}

#[test]
fn a_second_connection_becomes_the_default_only_when_asked_and_an_edit_keeps_the_token_it_is_not_given_again() {
    let (env, _f) = world("gc-default", true);
    let (_d, git, _u) = developer::ports(&env);
    git.save_connection(&spec("home", "https://git.example.org")).unwrap();
    git.save_connection(&spec("work", "https://git.work.example.org")).unwrap();
    let list = conns(&git.rows());
    let (home, work) = (list.iter().find(|c| c.1 == "home").unwrap().clone(), list.iter().find(|c| c.1 == "work").unwrap().clone());
    assert!(home.2 && !work.2);
    assert!(git.set_default(&work.0).unwrap().contains("work"));
    let list = conns(&git.rows());
    assert!(list.iter().find(|c| c.1 == "work").unwrap().2 && !list.iter().find(|c| c.1 == "home").unwrap().2, "one default at a time");
    assert!(git.set_default("nothing").is_err());
    // edit: the name and address change; no token typed: the stored one stays
    let mut e = spec("work2", "https://git.work2.example.org");
    e.id = Some(work.0.clone());
    e.token.clear();
    assert!(git.save_connection(&e).unwrap().contains("work2"));
    let rows = git.rows();
    assert!(rows.iter().any(|r| matches!(r, GitRow::Conn { name, detail, .. } if name == "work2" && detail.contains("git.work2.example.org"))));
    assert_eq!(conns(&rows).len(), 2, "an edit does not add a second row");
    let mut gone = spec("x", "https://git.example.org");
    gone.id = Some("missing".into());
    assert!(git.save_connection(&gone).unwrap_err().contains("gone"));
}

#[test]
fn a_connection_test_runs_on_a_worker_is_read_once_names_the_account_and_never_the_token() {
    let (env, f) = world("gc-test", true);
    let (_d, git, _u) = developer::ports(&env);
    f.git_http.answer("/api/v1/user/repos", 200, &[], "[]").answer("/api/v1/user", 200, &[], r#"{"login":"octo","name":"Octo","email":"o@example.org"}"#);
    git.save_connection(&spec("home", "https://git.example.org")).unwrap();
    let id = conns(&git.rows())[0].0.clone();
    assert!(git.poll_test().is_none(), "nothing yet");
    let started = git.start_test(&id).unwrap();
    assert!(started.contains("Testing home"), "{started}");
    let mut got = None;
    wait_until(WAIT, || {
        got = git.poll_test();
        got.is_some()
    });
    let (tid, r) = got.unwrap();
    let said = r.unwrap();
    assert_eq!(tid, id);
    assert!(said.contains("octo") && !said.contains(TOKEN), "{said}");
    assert!(git.poll_test().is_none(), "the answer is read once");
    assert!(git.rows().iter().any(|r| matches!(r, GitRow::Conn { tested: Some(true), .. })), "the store keeps the result");
    assert!(f.git_http.requests().iter().all(|r| r.url.starts_with("https://git.example.org")), "only the connection's own host was asked");
    assert!(git.start_test("missing").unwrap_err().contains("gone"));
}

#[test]
fn a_host_the_account_may_not_reach_is_refused_before_any_request_and_a_failed_test_is_a_sentence() {
    let (env, f) = world("gc-blocked", true);
    let (_d, git, _u) = developer::ports(&env);
    git.save_connection(&spec("home", "https://git.example.org")).unwrap();
    let id = conns(&git.rows())[0].0.clone();
    f.hosts_blocked.store(true, Ordering::SeqCst);
    git.start_test(&id).unwrap();
    let mut got = None;
    wait_until(WAIT, || {
        got = git.poll_test();
        got.is_some()
    });
    let err = got.unwrap().1.unwrap_err();
    assert!(err.contains("may not reach git.example.org"), "{err}");
    assert!(f.git_http.lines().is_empty(), "nothing went out to the network");
    assert!(git.rows().iter().any(|r| matches!(r, GitRow::Conn { tested: Some(false), .. })), "the refusal is the connection's last test, as the old page kept it");
    f.hosts_blocked.store(false, Ordering::SeqCst);
    f.git_http.answer("/api/v1/user", 401, &[], "{}");
    git.start_test(&id).unwrap();
    let mut got = None;
    wait_until(WAIT, || {
        got = git.poll_test();
        got.is_some()
    });
    let e = got.unwrap().1.unwrap_err();
    assert!(!e.is_empty() && !e.contains(TOKEN), "{e}");
}

#[test]
fn a_connection_is_removed_by_the_port_and_its_token_goes_with_it() {
    let (env, _f) = world("gc-remove", true);
    let (_d, git, _u) = developer::ports(&env);
    git.save_connection(&spec("home", "https://git.example.org")).unwrap();
    let id = conns(&git.rows())[0].0.clone();
    assert!(git.remove_connection(&id).unwrap().contains("Removed the connection home"));
    assert!(conns(&git.rows()).is_empty());
    assert!(git.remove_connection(&id).is_err());
}

// ---- the Developer page's firewall hint (F-SDK-390, lane U2) -----------------------------------------------------------------------------------

#[test]
fn the_developer_snapshot_carries_the_firewalls_own_hint_only_while_developer_mode_is_on() {
    let (env, f) = world("gc-fwhint", true);
    let fw = crate::apps::firewall_sdk::tests::handle();
    let (dev, _g, _u) = developer::ports_with_firewall(&env, fw, iyakki_fw::blocked::BlockLog::new());
    assert!(dev.snapshot().fw_hint.is_none(), "developer mode is off: nothing to say");
    f.dev.on.store(true, Ordering::SeqCst);
    let hint = dev.snapshot().fw_hint.expect("the firewall is in force and nothing lets the developer port in");
    assert!(hint.contains("the firewall blocks the developer port") && hint.ends_with("Allow"), "{hint}");
}

// ---- F-SDK-7804: the wizard's test of a connection that is not saved yet --------------------------------------------------------------------

#[test]
fn a_connection_that_is_not_saved_is_tried_on_a_worker_with_the_token_typed_and_nothing_is_stored() {
    let (env, f) = world("gc-spec", true);
    let (_d, git, _u) = developer::ports(&env);
    f.git_http.answer("/api/v1/user/repos", 200, &[], "[]").answer("/api/v1/user", 200, &[], r#"{"login":"octo","name":"Octo","email":"o@example.org"}"#);
    let started = git.start_test_spec(&spec("lab", "https://git.example.org")).unwrap();
    assert!(started.contains("Testing lab"), "{started}");
    let mut got = None;
    wait_until(WAIT, || {
        got = git.poll_test();
        got.is_some()
    });
    let (id, r) = got.unwrap();
    let said = r.unwrap();
    assert_eq!(id, "", "a connection that is not saved has no id");
    assert!(said.contains("octo") && !said.contains(TOKEN), "{said}");
    assert!(conns(&git.rows()).is_empty(), "nothing was stored: no connection, no token");
    assert!(f.git_http.requests().iter().all(|r| r.url.starts_with("https://git.example.org")));
}

#[test]
fn a_host_the_account_may_not_reach_is_refused_before_any_request_for_an_unsaved_connection_too_and_a_bad_kind_is_refused() {
    let (env, f) = world("gc-spec-blocked", true);
    let (_d, git, _u) = developer::ports(&env);
    f.hosts_blocked.store(true, Ordering::SeqCst);
    git.start_test_spec(&spec("lab", "https://git.example.org")).unwrap();
    let mut got = None;
    wait_until(WAIT, || {
        got = git.poll_test();
        got.is_some()
    });
    let err = got.unwrap().1.unwrap_err();
    assert!(err.contains("may not reach git.example.org"), "{err}");
    assert!(f.git_http.lines().is_empty(), "nothing went out");
    let mut bad = spec("odd", "https://git.example.org");
    bad.kind = 9;
    assert!(git.start_test_spec(&bad).is_err());
}

// ---- F-SDK-7804 (lane L5 2026-12-06, test first): the cluster's Gitea instances in the wizard, over the platform-services records ---------------------------------

fn record(id: &str, url: &str, token_entry: &str) -> iyakki_agent::platform::installed::Installed {
    iyakki_agent::platform::installed::Installed {
        id: id.into(),
        service: "gitea".into(),
        title: "Gitea".into(),
        kind: "git".into(),
        urls: vec![iyakki_agent::platform::UrlInfo { label: "Gitea".into(), url: url.into(), kind: "web".into() }],
        vault: if token_entry.is_empty() { Vec::new() } else { vec![token_entry.into()] },
        ..Default::default()
    }
}

#[test]
fn the_cluster_gitea_is_listed_from_the_platform_records_and_connected_with_its_vault_entry_and_no_token_typed() {
    let (env, f) = world("gc-cluster", true);
    let (_d, git, _u) = developer::ports(&env);
    assert!(git.cluster_instances().is_empty(), "none installed");
    assert!(git.save_cluster_connection("gitea-a", "Home").unwrap_err().contains("no Gitea gitea-a"));
    iyakki_agent::platform::installed::save(&env.dir, &env.user, &[record("gitea-a", "http://10.0.0.5:30300", "svc.gitea-a.token"), record("gitea-b", "http://10.0.0.6:30300", "")]).unwrap();
    let l = git.cluster_instances();
    assert_eq!(l.len(), 2);
    assert_eq!((l[0].instance.as_str(), l[0].url.as_str(), l[0].problem.as_str()), ("gitea-a", "http://10.0.0.5:30300", ""));
    assert!(l[1].problem.contains("no token"), "an instance with no vault token says why: {:?}", l[1]);
    assert!(git.save_cluster_connection("gitea-b", "Lab").unwrap_err().contains("cannot be used yet"));
    assert_eq!(conns(&git.rows()).len(), 0, "a refused connection stores nothing");
    let said = git.save_cluster_connection("gitea-a", "Home").unwrap();
    assert!(said.contains("Home") && said.contains("10.0.0.5"), "{said}");
    let list = conns(&git.rows());
    assert_eq!(list.len(), 1);
    assert!(list[0].2, "the first connection is the default");
    assert!(git.save_cluster_connection("gitea-a", "home").unwrap_err().contains("already a connection called"), "a name is not taken twice");
    let all = format!("{:?}{:?}", git.rows(), f.audit_lines.lock().unwrap());
    assert!(!all.contains("tok_") && !all.contains("CANARY"), "no token is in a row or an audit line: {all}");
}

// ---- D-FABLE-10 (F-SDK-7804): the real port shows the certificate of an untrusted server and keeps a pin for one host and port ----

fn pem(body: &str) -> iyakki_shared::gitconn::CertInfo {
    iyakki_shared::gitconn::cert_info(&format!("-----BEGIN CERTIFICATE-----\n{body}\n-----END CERTIFICATE-----\n")).unwrap()
}

fn tested(git: &dyn iyakki_app_settings_developer::ports::GitKeysPort, s: &ConnSpec) -> Result<String, String> {
    git.start_test_spec(s).unwrap();
    let mut got = None;
    wait_until(WAIT, || {
        got = git.poll_test();
        got.is_some()
    });
    got.unwrap().1
}

#[test]
fn an_untrusted_certificate_is_shown_after_the_test_pinned_for_that_host_and_port_and_a_changed_one_is_refused_with_both_fingerprints() {
    let (env, f) = world("gc-pin", true);
    let (_d, git, _u) = developer::ports(&env);
    let first = pem("AQID");
    let second = pem("BAUG");
    f.git_http.fail("/api/v1/user", iyakki_shared::gitconn::NetErr::Tls("self-signed certificate".into()));
    *f.git_http.cert.lock().unwrap() = Some(Ok(first.clone()));
    let s = spec("lab", "https://git.lab.example:3443");
    // looking at the certificate asks the person nothing and trusts nothing
    let said = tested(&*git, &s).unwrap_err();
    assert!(said.contains(&first.fingerprint), "{said}");
    let shown = git.peer_certificate("https://git.lab.example:3443").unwrap();
    assert_eq!((shown.host.as_str(), shown.port, shown.fingerprint.as_str()), ("git.lab.example", 3443, first.fingerprint.as_str()));
    assert!(git.peer_certificate("https://git.lab.example:8443").is_err(), "another port: not the one that was looked at");
    assert!(f.audit_lines.lock().unwrap().iter().all(|(a, _)| !a.contains("connect.trust")), "looking trusts nothing");
    // a yes for a certificate that was not seen, or for another port, saves nothing
    let wrong = |fp: &str, host: &str, port: u16| ConnSpec { pin: Some(iyakki_app_settings_developer::ports::Pin { host: host.into(), port, fingerprint: fp.into() }), ..s.clone() };
    assert!(git.save_connection(&wrong("SHA256:other", "git.lab.example", 3443)).unwrap_err().contains("was not seen"));
    assert!(git.save_connection(&wrong(&first.fingerprint, "git.lab.example", 8443)).unwrap_err().contains("8443"));
    assert!(conns(&git.rows()).is_empty(), "nothing saved by a refused pin");
    // the right yes is kept with the connection and audited by the store
    git.save_connection(&wrong(&first.fingerprint, "git.lab.example", 3443)).unwrap();
    assert_eq!(conns(&git.rows()).len(), 1);
    assert!(f.audit_lines.lock().unwrap().iter().any(|(a, d)| a.contains("connect.trust") && d.contains(&first.fingerprint)));
    // the server now shows another certificate: refused with both fingerprints
    *f.git_http.cert.lock().unwrap() = Some(Ok(second.clone()));
    let said = tested(&*git, &wrong(&first.fingerprint, "git.lab.example", 3443)).unwrap_err();
    assert!(said.contains(&first.fingerprint) && said.contains(&second.fingerprint) && said.contains("Nothing was replaced"), "{said}");
}
