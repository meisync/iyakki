//! The shared-folder chat tools over the real manager (nothing listens: start and stop are recorded by a wrapper): every write asks, the
//! card says what becomes reachable and by whom, the folder rule of the person's scope holds, and no password or link secret passes.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::json;

use crate::agent::{Risk, Tools};
use crate::sharedfolder::{Draft, Scope, ShareCfg, ShareInfo, Shares};
use crate::sharedsite::Env;
use crate::sharetools::*;

struct Rig {
    shares: Shares,
    running: Mutex<Vec<String>>,
    log: Mutex<Vec<String>>,
    vault: Vec<(String, String)>,
    scope: Scope,
    /// F-SDK-3707: the sentence the share manager gives when it cannot open the drop (None: the drop opens).
    drop_error: Option<String>,
}

impl Api for Rig {
    fn scope(&self) -> Scope {
        self.scope.clone()
    }
    fn list(&self) -> Vec<ShareInfo> {
        let run = self.running.lock().unwrap().clone();
        self.shares.list().into_iter().map(|mut i| { i.running = run.contains(&i.cfg.id); i }).collect()
    }
    fn check(&self, d: &Draft) -> Result<ShareCfg, String> {
        self.shares.check(d)
    }
    fn create(&self, d: &Draft) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("create {} pw={}", d.name, !d.password.is_empty()));
        self.shares.create(d)
    }
    fn start(&self, id: &str) -> Result<(), String> {
        self.log.lock().unwrap().push(format!("start {id}"));
        self.running.lock().unwrap().push(id.into());
        Ok(())
    }
    fn stop(&self, id: &str) {
        self.log.lock().unwrap().push(format!("stop {id}"));
        self.running.lock().unwrap().retain(|x| x != id);
    }
    fn delete(&self, id: &str) -> Result<(), String> {
        self.log.lock().unwrap().push(format!("delete {id}"));
        self.shares.delete(id)
    }
    fn publish(&self, port: u16, host: &str) -> Result<String, String> {
        self.log.lock().unwrap().push(format!("publish {host} -> {port}"));
        Ok("The domain listener is on.".into())
    }
    fn package_drop(&self, password: &str) -> Result<(String, u16), String> {
        self.log.lock().unwrap().push(format!("package_drop pw={}", !password.is_empty()));
        match &self.drop_error {
            Some(e) => Err(e.clone()),
            None => Ok(("drop1".into(), 7777)),
        }
    }
    fn vault_password(&self, entry: &str) -> Result<String, String> {
        self.vault.iter().find(|(n, _)| n == entry).map(|(_, v)| v.clone()).ok_or_else(|| format!("no vault entry {entry}"))
    }
}

const PW: &str = "correct-horse-battery";

fn rig(tag: &str, admin: bool) -> (ShareTools, Arc<Rig>, PathBuf, PathBuf) {
    rig_with(tag, admin, None)
}

/// F-SDK-3707: the rig, with the share manager either opening the drop (None) or refusing it with this sentence.
fn rig_with(tag: &str, admin: bool, drop_error: Option<String>) -> (ShareTools, Arc<Rig>, PathBuf, PathBuf) {
    let root = crate::testdir::unique("sharetools", tag);
    let home = root.join("home/amy");
    let other = root.join("disk/photos");
    std::fs::create_dir_all(home.join("docs")).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    let home = std::fs::canonicalize(&home).unwrap();
    let other = std::fs::canonicalize(&other).unwrap();
    let scope = if admin { Scope::Admin } else { Scope::Home(home.clone()) };
    let env = Env { clock: Arc::new(|| 1_000), audit: Arc::new(|_, _| {}), deny: vec![], free_space: Arc::new(|_| Some(1 << 30)) };
    let shares = Shares::open(&root.join("cfg/shares.json"), "amy", env, Arc::new(|_| true), scope.clone(), Arc::new(|| vec!["192.168.7.20".to_string()]));
    let r = Arc::new(Rig { shares, running: Mutex::new(vec![]), log: Mutex::new(vec![]), vault: vec![("svc.share-pw".into(), PW.into())], scope, drop_error });
    (ShareTools::new(Arc::new(crate::assign::tests_support::NoTools), r.clone()), r, home, other)
}


#[test]
fn listing_is_free_and_every_write_asks_every_time_and_is_never_remembered() {
    let (t, _, _, _) = rig("risk", true);
    let defs = t.defs();
    let risk = |n: &str| defs.iter().find(|d| d.spec.name == n).map(|d| d.risk);
    assert_eq!(risk(READ_TOOL), Some(Risk::Safe));
    for n in WRITE_TOOLS {
        assert_eq!(risk(n), Some(Risk::Ask), "{n}");
        assert!(!t.pre_approved(n) && !t.approved_always(n));
        assert!(t.grant_blocker(n, &json!({})).is_some());
        assert!(crate::agent::hard_ask(n, &json!({})).is_some(), "{n} is on the hard-ask list");
    }
    assert!(crate::agent::hard_ask(READ_TOOL, &json!({})).is_none());
}

#[test]
fn an_administrator_may_share_a_folder_of_a_disk_and_everyone_else_only_a_folder_of_their_own_home() {
    let (t, r, home, other) = rig("scope", false);
    let own = home.join("docs");
    let ok = t.preview("share_create", &json!({"name": "Docs", "folder": own, "access": "local"})).unwrap();
    assert!(ok.contains("inside your own home") && ok.contains("ONLY THIS COMPUTER"), "{ok}");
    let no = t.refusal("share_create", &json!({"name": "Photos", "folder": other})).unwrap();
    assert!(no.contains("own home folder") && no.contains("An administrator can share other folders"), "{no}");
    assert!(t.call("share_create", &json!({"name": "Photos", "folder": other})).is_err());
    assert!(r.log.lock().unwrap().is_empty(), "nothing was made");
    let (ta, ra, _, other_a) = rig("scope-admin", true);
    let c = ta.preview("share_create", &json!({"name": "Photos", "folder": other_a, "access": "local"})).unwrap();
    assert!(c.contains("any folder of the disks"), "{c}");
    ta.call("share_create", &json!({"name": "Photos", "folder": other_a, "access": "local"})).unwrap();
    assert_eq!(ra.shares.list().len(), 1);
    // the system stays out of reach even for an administrator
    assert!(ta.refusal("share_create", &json!({"name": "Sys", "folder": "/proc"})).is_some());
}

#[test]
fn the_card_says_what_becomes_reachable_by_whom_for_each_kind_of_access() {
    let (t, _, home, _) = rig("cards", true);
    let f = home.join("docs");
    let card = |access: &str, extra: serde_json::Value| {
        let mut a = json!({"name": "Docs", "folder": f, "access": access});
        for (k, v) in extra.as_object().unwrap() {
            a[k] = v.clone();
        }
        t.preview("share_create", &a).unwrap_or_else(|| t.refusal("share_create", &a).unwrap())
    };
    assert!(card("local", json!({})).contains("ONLY THIS COMPUTER"));
    let l = card("link", json!({"upload": true, "expires": "7 days"}));
    assert!(l.contains("secret link") && l.contains("UPLOAD") && l.contains("after 7 days") && l.contains("NOT started"), "{l}");
    let p = card("password", json!({"password_entry": "svc.share-pw"}));
    assert!(p.contains("knows the password") && p.contains("vault entry svc.share-pw") && p.contains("never sees it") && !p.contains(PW), "{p}");
    assert!(card("password", json!({})).contains("vault_request"), "a password share without an entry says how to get one");
    let o = card("open", json!({}));
    assert!(o.contains("EVERYONE ON THIS NETWORK"), "{o}");
    assert!(card("nonsense", json!({})).contains("access is"));
    assert!(card("link", json!({"password": PW})).contains("never send a password"));
}

#[test]
fn a_password_share_takes_the_password_from_the_vault_and_it_never_appears_in_a_result() {
    let (t, r, home, _) = rig("pw", true);
    let out = t.call("share_create", &json!({"name": "Docs", "folder": home.join("docs"), "access": "password", "password_entry": "svc.share-pw"})).unwrap();
    assert!(!out.contains(PW) && out.contains("not started"), "{out}");
    assert!(r.log.lock().unwrap().iter().any(|l| l == "create Docs pw=true"));
    let cfg = r.shares.list().remove(0).cfg;
    assert!(!cfg.pass_hash.is_empty() && !cfg.pass_hash.contains(PW));
    // a missing entry is refused without a share being made
    let e = t.call("share_create", &json!({"name": "Two", "folder": home.join("docs"), "access": "password", "password_entry": "svc.nope"})).unwrap_err();
    assert!(e.contains("no vault entry"), "{e}");
    assert_eq!(r.shares.list().len(), 1);
}

#[test]
fn start_stop_and_delete_have_their_cards_and_a_link_secret_is_never_printed() {
    let (t, r, home, _) = rig("life", true);
    t.call("share_create", &json!({"name": "Docs", "folder": home.join("docs")})).unwrap();
    let cfg = r.shares.list().remove(0).cfg;
    assert_eq!(cfg.token.len(), 32);
    let start = t.preview("share_start", &json!({"share": "docs"})).unwrap();
    assert!(start.contains("secret link") && start.contains("http://192.168.7.20:") && start.contains("/s/…/") && !start.contains(&cfg.token), "{start}");
    let out = t.call("share_start", &json!({"share": cfg.id})).unwrap();
    assert!(!out.contains(&cfg.token) && out.contains("Address:"), "{out}");
    let list = t.call("share_list", &json!({})).unwrap();
    assert!(list.contains("RUNNING") && list.contains("Docs") && !list.contains(&cfg.token), "{list}");
    assert!(list.contains("?zip"), "the list says how to get a folder as one zip: {list}");
    assert!(t.refusal("share_start", &json!({"share": "Docs"})).unwrap().contains("already running"));
    assert!(t.preview("share_stop", &json!({"share": "Docs"})).unwrap().contains("kept"));
    t.call("share_stop", &json!({"share": "Docs"})).unwrap();
    assert!(t.call("share_list", &json!({})).unwrap().contains("stopped"));
    let del = t.preview("share_delete", &json!({"share": "Docs"})).unwrap();
    assert!(del.contains("DELETE") && del.contains("files are not touched"), "{del}");
    t.call("share_delete", &json!({"share": "Docs"})).unwrap();
    assert_eq!(t.call("share_list", &json!({})).unwrap(), "No shared folders yet.");
    assert!(t.refusal("share_stop", &json!({"share": "Docs"})).unwrap().contains("no such share"));
    assert!(t.refusal("share_stop", &json!({})).is_some());
}

#[test]
fn share_folder_makes_and_starts_in_one_card_and_offers_only_a_link_or_this_computer_read_only() {
    let (t, r, home, _) = rig("onestep", false);
    let own = home.join("docs");
    let d = t.defs().into_iter().find(|d| d.spec.name == ONE_STEP).unwrap();
    assert_eq!(d.risk, Risk::Ask);
    assert!(crate::agent::hard_ask(ONE_STEP, &json!({})).is_some() && !t.approved_always(ONE_STEP) && t.grant_blocker(ONE_STEP, &json!({})).is_some());
    let card = t.preview(ONE_STEP, &json!({"folder": own})).unwrap();
    assert!(card.contains("STARTED") && card.contains("read only") && card.contains("“docs”"), "{card}");
    for bad in [json!({"folder": own, "access": "open"}), json!({"folder": own, "access": "password"}), json!({"folder": own, "upload": true}), json!({"folder": own, "password": "x"})] {
        assert!(t.refusal(ONE_STEP, &bad).is_some(), "{bad}");
    }
    assert!(r.log.lock().unwrap().is_empty());
    let said = t.call(ONE_STEP, &json!({"folder": own, "access": "local"})).unwrap();
    assert!(said.contains("started"), "{said}");
    let log = r.log.lock().unwrap().clone();
    assert!(log.len() == 2 && log[0].starts_with("create docs") && log[1].starts_with("start "), "{log:?}");
}

#[test]
fn a_share_is_published_under_a_name_in_one_card_and_a_share_for_this_computer_only_is_refused() {
    let (t, r, home, _) = rig("publish", true);
    let f = home.join("docs");
    t.call("share_create", &json!({"name": "My Docs", "folder": f, "access": "link"})).unwrap();
    t.call("share_create", &json!({"name": "Mine", "folder": f, "access": "local"})).unwrap();
    // the card names the route and says the share still decides who gets in
    let card = t.preview("share_publish", &json!({"share": "My Docs"})).unwrap();
    assert!(card.contains("my-docs.local") && card.contains("secret link still decides"), "{card}");
    assert!(card.contains("domain_route_remove"), "{card}");
    // a share for this computer only would be handed to the network: refused, nothing added
    let no = t.refusal("share_publish", &json!({"share": "Mine"})).unwrap();
    assert!(no.contains("this computer only"), "{no}");
    assert!(t.call("share_publish", &json!({"share": "Mine"})).is_err());
    assert!(t.call("share_publish", &json!({"share": "nobody"})).is_err());
    assert!(!r.log.lock().unwrap().iter().any(|l| l.starts_with("publish")));
    let port = r.shares.list().into_iter().find(|i| i.cfg.name == "My Docs").unwrap().cfg.port;
    let said = t.call("share_publish", &json!({"share": "My Docs"})).unwrap();
    assert!(said.contains("published as my-docs.local"), "{said}");
    assert!(r.log.lock().unwrap().iter().any(|l| *l == format!("publish my-docs.local -> {port}")));
    t.call("share_publish", &json!({"share": "My Docs", "host": "Files.Home.local"})).unwrap();
    assert!(r.log.lock().unwrap().iter().any(|l| l.starts_with("publish files.home.local")));
}

#[test]
fn publishing_a_share_goes_through_the_domain_checker_and_only_an_administrator_has_the_manager() {
    let rig = crate::domains::domains_tests_support::rig("share-publish");
    let m = &*rig.mgr;
    assert!(publish_route(m, 9000, "bad host").is_err(), "the route checker refuses a bad name");
    assert!(m.routes().is_empty());
    let said = publish_route(m, 9000, "Docs.local").unwrap();
    assert!(said.contains("OFF") || said.contains("on"), "{said}");
    let r = m.routes();
    assert_eq!(r.len(), 1);
    assert_eq!((r[0].host.as_str(), r[0].target.clone()), ("docs.local", crate::cloudroute::Target::Local { port: 9000 }));
    assert!(publish_route(m, 9001, "docs.local").unwrap_err().contains("already"), "a name is not taken twice");
}

// F-SDK-3707 (tests first): the chat tool for the package drop ("Receive a package"). The password is read from the person's vault entry
// for the one call (D-1202-2: the model never sees a drop password) and the answer holds only the outcome.
#[test]
fn the_package_drop_tool_asks_every_time_reads_the_password_from_the_vault_and_answers_with_the_outcome_only() {
    let (t, r, _, _) = rig("drop", true);
    let d = t.defs().into_iter().find(|d| d.spec.name == PACKAGE_DROP).expect("share_package_drop is offered");
    assert_eq!(d.risk, Risk::Ask);
    assert!(crate::agent::hard_ask(PACKAGE_DROP, &json!({})).is_some() && t.grant_blocker(PACKAGE_DROP, &json!({})).is_some());
    // the card says what opens, for how long, what can be put there and where the password comes from, never the password
    let card = t.preview(PACKAGE_DROP, &json!({"password_entry": "svc.share-pw"})).unwrap();
    assert!(card.contains("10 minutes") && card.contains("vault entry svc.share-pw") && card.contains("never sees it") && !card.contains(PW), "{card}");
    // a password in the arguments is refused, a missing entry says how to get one
    assert!(t.call(PACKAGE_DROP, &json!({"password": PW})).unwrap_err().contains("never send a password"));
    assert!(t.call(PACKAGE_DROP, &json!({})).unwrap_err().contains("vault_request"));
    assert!(t.call(PACKAGE_DROP, &json!({"password_entry": "svc.nope"})).unwrap_err().contains("no vault entry"));
    assert!(r.log.lock().unwrap().iter().all(|l| !l.starts_with("package_drop")), "nothing opened by a refused call");
    // the run: the port reaches the model, the password and the command line do not
    let out = t.call(PACKAGE_DROP, &json!({"password_entry": "svc.share-pw"})).unwrap();
    assert!(out.contains("port 7777") && out.contains("10 minutes") && !out.contains(PW) && !out.contains("curl"), "{out}");
    assert!(r.log.lock().unwrap().iter().any(|l| l == "package_drop pw=true"));
}

#[test]
fn the_package_drop_tool_is_for_administrators_only() {
    let (t, r, _, _) = rig("dropuser", false);
    let no = t.refusal(PACKAGE_DROP, &json!({"password_entry": "svc.share-pw"})).unwrap();
    assert!(no.contains("administrator"), "{no}");
    assert!(t.call(PACKAGE_DROP, &json!({"password_entry": "svc.share-pw"})).unwrap_err().contains("administrator"));
    assert!(r.log.lock().unwrap().iter().all(|l| !l.starts_with("package_drop")));
}

/// F-SDK-3707 (error path): when the share manager cannot open the drop, the person and the model get its sentence, the password is never in the answer, and
/// nothing is reported as open.
#[test]
fn a_package_drop_the_manager_cannot_open_says_so_and_never_shows_the_password() {
    let (t, r, _, _) = rig_with("dropfail", true, Some("the share manager could not open the drop".into()));
    let err = t.call(PACKAGE_DROP, &json!({"password_entry": "svc.share-pw"})).unwrap_err();
    assert!(err.contains("could not open the drop") && !err.contains(PW), "{err}");
    assert!(!err.contains("port"), "no port is reported for a drop that is not open: {err}");
    assert!(r.log.lock().unwrap().iter().any(|l| l == "package_drop pw=true"), "the attempt is the one call");
}
