//! Parity of the SDK MESH app with the older tile (`iyakki-tile-mesh`, F-SDK-2491): both are given the same Consul cluster (the older tile through a client that answers
//! the same canned data and writes one line per request; the new app through `MemMesh`, whose asked lines have the same words) and the same keys; after every key what
//! each asks of the core (the request lines), what each shows (the rows of the open list, the status sentence, the value of a key) and which page each is on are compared.
//! The pictures are compared by eye as the migration template says. This file goes away with the older tile (docs/development/SDK-MIGRATION-TEMPLATE.md).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use iyakki_app_mesh::{MeshApp, Mode, Tab, ID};
use iyakki_tile_api::mesh::{Check, ClusterInfo, Health, Instance, MeshClient, MeshPort as OldPort, NodeInfo, ServiceInfo};
use iyakki_tile_mesh::{MeshTile, Mode as OldMode, Tab as OldTab};
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::event::{Mods, UiEvent, UiKey};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::mesh::MemMesh;
use iyakki_uikit::ui::{Event, Key};

/// The cluster of `MemMesh::new`, written out for the older tile's client; every request is logged in the words `MemMesh` uses.
struct Client {
    kv: Mutex<BTreeMap<String, String>>,
    log: Mutex<Vec<String>>,
    /// The cluster is down: every request fails with this sentence.
    down: Mutex<Option<String>>,
}

impl Client {
    fn new() -> Client {
        let mut kv = BTreeMap::new();
        kv.insert("motd".to_string(), "Welcome to the cluster".to_string());
        kv.insert("app/color".to_string(), "blue".to_string());
        kv.insert("app/size".to_string(), "large".to_string());
        Client { kv: Mutex::new(kv), log: Mutex::new(vec![]), down: Mutex::new(None) }
    }
    /// Write the request down; `Err` when the cluster is down.
    fn note(&self, s: String) -> Result<(), String> {
        self.log.lock().unwrap().push(s);
        match self.down.lock().unwrap().clone() {
            Some(why) => Err(why),
            None => Ok(()),
        }
    }
}

impl MeshClient for Client {
    fn cluster(&self) -> Result<ClusterInfo, String> {
        self.note("cluster".into())?;
        Ok(ClusterInfo { leader: "10.0.0.1:8300".into(), peers: vec!["10.0.0.1:8300".into()], version: "1.19.0".into(), datacenter: "dc1".into() })
    }
    fn services(&self) -> Result<Vec<ServiceInfo>, String> {
        self.note("services".into())?;
        Ok(vec![ServiceInfo { name: "web".into(), tags: vec!["v1".into()] }, ServiceInfo { name: "api".into(), tags: vec![] }])
    }
    fn instances(&self, service: &str) -> Result<Vec<Instance>, String> {
        self.note(format!("instances {service}"))?;
        let bad = Check { name: "http".into(), status: Health::Critical, output: "connection refused".into() };
        let good = Check { name: "http".into(), status: Health::Passing, output: "ok".into() };
        Ok(match service {
            "web" => vec![
                Instance { node: "n1".into(), address: "10.0.0.5".into(), port: 80, status: Health::Critical, checks: vec![bad] },
                Instance { node: "n2".into(), address: "10.0.0.6".into(), port: 80, status: Health::Passing, checks: vec![good] },
            ],
            "api" => vec![Instance { node: "n2".into(), address: "10.0.0.6".into(), port: 8080, status: Health::Passing, checks: vec![good] }],
            _ => vec![],
        })
    }
    fn nodes(&self) -> Result<Vec<NodeInfo>, String> {
        self.note("nodes".into())?;
        Ok(vec![NodeInfo { name: "n1".into(), address: "10.0.0.5".into() }, NodeInfo { name: "n2".into(), address: "10.0.0.6".into() }])
    }
    fn kv_list(&self, prefix: &str) -> Result<Vec<String>, String> {
        self.note(format!("kv_list {prefix}"))?;
        let kv = self.kv.lock().unwrap();
        let mut names: Vec<String> = Vec::new();
        for k in kv.keys().filter(|k| k.starts_with(prefix)) {
            let rest = &k[prefix.len()..];
            let name = match rest.find('/') {
                Some(n) => format!("{prefix}{}", &rest[..=n]),
                None => k.clone(),
            };
            if !names.contains(&name) {
                names.push(name);
            }
        }
        Ok(names)
    }
    fn kv_get(&self, key: &str) -> Result<Option<String>, String> {
        self.note(format!("kv_get {key}"))?;
        Ok(self.kv.lock().unwrap().get(key).cloned())
    }
    fn kv_put(&self, key: &str, value: &str) -> Result<(), String> {
        self.note(format!("kv_put {key}"))?;
        self.kv.lock().unwrap().insert(key.into(), value.into());
        Ok(())
    }
    fn kv_delete(&self, key: &str) -> Result<(), String> {
        self.note(format!("kv_delete {key}"))?;
        self.kv.lock().unwrap().remove(key);
        Ok(())
    }
}

/// The older tile's port: the address, whether the account is an administrator, and the one client.
struct Old {
    address: Mutex<String>,
    admin: bool,
    client: Arc<Client>,
    audit: Mutex<Vec<String>>,
}

impl OldPort for Old {
    fn load_address(&self) -> String {
        self.address.lock().unwrap().clone()
    }
    fn save_address(&self, address: &str) -> Result<(), String> {
        *self.address.lock().unwrap() = address.into();
        Ok(())
    }
    fn can_configure(&self) -> bool {
        self.admin
    }
    fn allows_host(&self, _host: &str) -> bool {
        true
    }
    fn client(&self, _address: &str, _token: &str) -> Result<Arc<dyn MeshClient>, String> {
        Ok(self.client.clone())
    }
    fn valid_address(&self, address: &str) -> Result<String, String> {
        Ok(address.trim().trim_end_matches('/').to_string())
    }
    fn host_of(&self, address: &str) -> String {
        iyakki_ui_sdk::mesh::host_of(address)
    }
    fn store_token(&self, _n: &str, _t: &str) -> Result<(), String> {
        Ok(())
    }
    fn has_token(&self, _n: &str) -> bool {
        false
    }
    fn audit(&self, action: &str, subject: &str) {
        self.audit.lock().unwrap().push(format!("{action} {subject}"));
    }
}

#[derive(Clone, Copy, Debug)]
enum K {
    Ch(char),
    Enter,
    Esc,
    Up,
    Down,
    Back,
}

struct Pair {
    old_port: Old,
    old: MeshTile,
    mem: MemMesh,
    new: Host<MeshApp>,
}

fn pair(address: &str, admin: bool) -> Pair {
    let old_port = Old { address: Mutex::new(address.into()), admin, client: Arc::new(Client::new()), audit: Mutex::new(vec![]) };
    let mem = if admin { MemMesh::new(address) } else { MemMesh::ordinary(address) };
    let old = MeshTile::new(&old_port);
    let new = Host::new(MeshApp::new(Box::new(mem.clone())), Look::default(), Arrangement::single(1200, 800), Box::new(MemDock::knowing(&[ID])), Box::new(MemWallpaper::default()));
    let mut p = Pair { old_port, old, mem, new };
    p.settle();
    p
}

impl Pair {
    /// Let both take the answers that were asked for (each answers on a thread or at once).
    fn settle(&mut self) {
        iyakki_testkit::wait_until(iyakki_testkit::BUDGET, || {
            self.old.handle(&Event::Tick, &self.old_port);
            self.new.event(&UiEvent::Tick);
            self.old.busy == 0 && self.new.app.busy() == 0
        });
    }

    fn press(&mut self, k: K) {
        let (ok, uk) = match k {
            K::Ch(c) => (Key::Char(c), UiKey::Char(c)),
            K::Enter => (Key::Enter, UiKey::Enter),
            K::Esc => (Key::Esc, UiKey::Esc),
            K::Up => (Key::Up, UiKey::Up),
            K::Down => (Key::Down, UiKey::Down),
            K::Back => (Key::Backspace, UiKey::Backspace),
        };
        self.old.handle(&Event::Key(ok), &self.old_port);
        self.new.key(uk, Mods::NONE);
        self.settle();
    }

    /// What each asks of the core, shows and is on, written the same way.
    fn same(&mut self, step: &str) {
        let old_tab = match self.old.tab() {
            OldTab::Services => Tab::Services,
            OldTab::Nodes => Tab::Nodes,
            OldTab::Kv => Tab::Kv,
            OldTab::Setup => Tab::Setup,
        };
        assert_eq!(old_tab, self.new.app.tab(), "{step}: the page");
        let old_rows: Vec<(String, String)> = self.old.rows().into_iter().map(|r| (r.title, r.sub)).collect();
        let new_rows: Vec<(String, String)> = self.new.app.rows().into_iter().map(|r| (r.title, r.sub)).collect();
        assert_eq!(old_rows, new_rows, "{step}: the rows");
        assert_eq!(self.old.status_text(), self.new.app.status().map(|s| s.0.as_str()), "{step}: the sentence");
        let old_value = match &self.old.mode {
            OldMode::Value(k, v) => Some((k.clone(), v.clone())),
            _ => None,
        };
        let new_value = match self.new.app.mode() {
            Mode::Value(k, v) => Some((k.clone(), v.clone())),
            _ => None,
        };
        assert_eq!(old_value, new_value, "{step}: the value on show");
        // the older tile asks on threads of its own (two requests of one refresh may arrive in either order), so the requests are compared as a sorted list
        let (mut old_asked, mut new_asked) = (self.old_port.client.log.lock().unwrap().clone(), self.mem.asked());
        old_asked.sort();
        new_asked.sort();
        assert_eq!(old_asked, new_asked, "{step}: what was asked of the cluster");
    }
}

#[test]
fn the_services_their_instances_and_the_nodes_are_asked_for_and_shown_the_same() {
    let mut p = pair("http://consul.local:8500", true);
    p.same("opened");
    assert_eq!(p.old.service_names(), vec!["web", "api"], "the cluster answered");
    p.press(K::Enter);
    p.same("the instances of the first service");
    p.press(K::Esc);
    p.same("back to the services");
    p.press(K::Down);
    p.press(K::Enter);
    p.same("the instances of the second service");
    p.press(K::Esc);
    p.press(K::Ch('2'));
    p.same("the nodes");
    p.press(K::Down);
    p.press(K::Ch('r'));
    p.same("refreshed");
}

#[test]
fn the_key_value_store_opens_folders_shows_a_value_and_goes_up_the_same_way() {
    let mut p = pair("http://consul.local:8500", true);
    p.press(K::Ch('3'));
    p.same("the keys");
    assert_eq!(p.old.key_names().len(), 2, "the app/ folder and motd");
    p.press(K::Down);
    p.press(K::Enter);
    p.same("the first key or folder opened");
    p.press(K::Back);
    p.same("up a folder");
    p.press(K::Up);
    p.press(K::Enter);
    p.same("the other entry opened");
    p.press(K::Esc);
    p.same("closed");
}

#[test]
fn a_value_is_deleted_only_after_a_yes_and_the_keys_follow_in_both() {
    let mut p = pair("http://consul.local:8500", true);
    p.press(K::Ch('3'));
    // find the plain key (motd) and open it
    let at = p.old.key_names().iter().position(|k| k == "motd").expect("motd is a key");
    for _ in 0..at {
        p.press(K::Down);
    }
    p.press(K::Enter);
    p.same("the value of motd");
    p.press(K::Ch('d'));
    p.press(K::Ch('n'));
    // a no keeps the key in both stores. One difference on purpose: the older tile goes back to the list of keys after a no, the new app stays on the value it was showing
    assert_eq!(p.mem.kv().len(), 3);
    assert_eq!(p.old_port.client.kv.lock().unwrap().len(), 3);
    assert!(matches!(p.old.mode, OldMode::Browse), "older: back to the list");
    assert!(matches!(p.new.app.mode(), Mode::Value(..)), "new: still on the value");
    p.press(K::Esc);
    p.press(K::Enter);
    p.same("the value of motd opened again");
    p.press(K::Ch('d'));
    p.press(K::Ch('y'));
    p.same("deleted after a yes");
    assert_eq!(p.mem.kv().len(), 2);
    assert_eq!(p.old_port.client.kv.lock().unwrap().len(), 2, "the older tile deleted it too");
}

#[test]
fn without_an_address_both_start_on_setup_and_only_an_administrator_may_change_it() {
    let mut p = pair("", false);
    p.same("opened without an address");
    p.press(K::Ch('c'));
    p.same("an ordinary account asks to change the connection");
    assert_eq!(p.old.status_text(), Some("Only an administrator can change the connection."));
    let mut a = pair("", true);
    a.press(K::Ch('c'));
    a.same("an administrator opens the form");
    assert!(a.new.app.in_form(), "the form is open in the new app");
    assert!(matches!(a.old.mode, OldMode::Form(..)), "and in the older tile");
}

#[test]
fn a_cluster_that_is_down_is_said_in_the_same_words() {
    let mut p = pair("http://consul.local:8500", true);
    p.mem.fail_with(Some("connection refused"));
    *p.old_port.client.down.lock().unwrap() = Some("connection refused".into());
    p.press(K::Ch('r'));
    p.same("the cluster is down");
    assert_eq!(p.new.app.status().map(|s| s.0.as_str()), Some("connection refused"));
}
