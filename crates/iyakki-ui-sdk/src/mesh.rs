//! The MESH port: what an SDK app needs to look at and change a Consul cluster, and nothing else. The app never makes an HTTP request, reads the vault or
//! checks a host policy (the core rule): it hands the port an [`Ask`] and later takes the [`Loaded`] answers, and it saves the connection through
//! [`MeshPort::save_connection`], which refuses in words. A real port runs the requests on threads of its own (a cluster can be slow); the app only
//! polls. The cluster, service, node and health shapes are the facade's plain data, shared with the older MESH tile.
//!
//! [`MemMesh`] is the in-memory port for tests and the browser preview. Clones share one state: a test keeps a handle, hands the other to the app and
//! changes what the "cluster" says while the app runs. Every request is written to `asked()`, every audit line to `audit()`; a token is only ever counted
//! (`token_count`), never kept where a log could show it.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

pub use iyakki_tile_api::mesh::{Check, ClusterInfo, Health, Instance, NodeInfo, ServiceInfo};

/// One request to the cluster. The port checks the saved address and the account's host policy first and says why in words when it refuses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    Cluster,
    Services,
    Instances(String),
    Nodes,
    /// The keys under a folder prefix (empty: the top).
    Keys(String),
    Value(String),
    Put(String, String),
    Delete(String),
}

/// An answer to an [`Ask`], taken with [`MeshPort::answers`].
#[derive(Clone, Debug, PartialEq)]
pub enum Loaded {
    Cluster(Result<ClusterInfo, String>),
    Services(Result<Vec<ServiceInfo>, String>),
    Instances(String, Result<Vec<Instance>, String>),
    Nodes(Result<Vec<NodeInfo>, String>),
    Keys(String, Result<Vec<String>, String>),
    Value(String, Result<Option<String>, String>),
    /// A key was written or deleted: what to say, and whether it worked.
    Changed(String, Result<(), String>),
}

/// Why the connection was not saved: the address is wrong (shown in the form) or something else refused (said as a status).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveError {
    Address(String),
    Other(String),
}

pub trait MeshPort {
    /// The saved Consul address (empty until an administrator sets it).
    fn address(&mut self) -> String;
    /// The account may change the connection (administrators).
    fn can_configure(&mut self) -> bool;
    /// An ACL token is kept in the system vault.
    fn has_token(&mut self) -> bool;
    /// The host part of an address, what the policy and the audit lines name.
    fn host_of(&mut self, address: &str) -> String;
    /// Check the address, keep a new token in the vault (an empty one keeps the old), save the address and write the audit line. Returns the cleaned address.
    fn save_connection(&mut self, address: &str, token: &str) -> Result<String, SaveError>;
    /// Start a request. `Err` is the sentence for a refusal before anything is sent (no address, a host the account may not reach).
    fn ask(&mut self, ask: Ask) -> Result<(), String>;
    /// The answers that came in since the last call, oldest first.
    fn answers(&mut self) -> Vec<Loaded>;
    /// A line in the audit log for the signed-in person.
    fn audit(&mut self, action: &str, subject: &str);
}

struct Inner {
    address: String,
    admin: bool,
    allowed: bool,
    token_count: usize,
    token_fails: bool,
    cluster: ClusterInfo,
    services: Vec<ServiceInfo>,
    instances: BTreeMap<String, Vec<Instance>>,
    nodes: Vec<NodeInfo>,
    kv: BTreeMap<String, String>,
    fail: Option<String>,
    asked: Vec<String>,
    audit: Vec<(String, String)>,
    queue: Vec<Loaded>,
}

/// An in-memory cluster and account.
#[derive(Clone)]
pub struct MemMesh(Rc<RefCell<Inner>>);

/// The host of `http://consul.local:8500/x` is `consul.local` (lower case, as the core's own `host_of` says it: the account's host policy compares lower case).
pub fn host_of(address: &str) -> String {
    host_of_raw(address).to_ascii_lowercase()
}

fn host_of_raw(address: &str) -> String {
    let rest = address.split_once("://").map_or(address, |(_, r)| r);
    let host = rest.split(['/', '?']).next().unwrap_or("");
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    match host.rsplit_once(':') {
        Some((h, p)) if p.chars().all(|c| c.is_ascii_digit()) => h.to_string(),
        _ => host.to_string(),
    }
}

impl MemMesh {
    /// A cluster of two services, two nodes and a few keys; `address` empty means the connection is not set yet.
    pub fn new(address: &str) -> MemMesh {
        let bad = Check { name: "http".into(), status: Health::Critical, output: "connection refused".into() };
        let good = Check { name: "http".into(), status: Health::Passing, output: "ok".into() };
        let mut instances = BTreeMap::new();
        instances.insert(
            "web".to_string(),
            vec![
                Instance { node: "n1".into(), address: "10.0.0.5".into(), port: 80, status: Health::Critical, checks: vec![bad] },
                Instance { node: "n2".into(), address: "10.0.0.6".into(), port: 80, status: Health::Passing, checks: vec![good.clone()] },
            ],
        );
        instances.insert("api".to_string(), vec![Instance { node: "n2".into(), address: "10.0.0.6".into(), port: 8080, status: Health::Passing, checks: vec![good] }]);
        let mut kv = BTreeMap::new();
        kv.insert("motd".to_string(), "Welcome to the cluster".to_string());
        kv.insert("app/color".to_string(), "blue".to_string());
        kv.insert("app/size".to_string(), "large".to_string());
        MemMesh(Rc::new(RefCell::new(Inner {
            address: address.into(),
            admin: true,
            allowed: true,
            token_count: 0,
            token_fails: false,
            cluster: ClusterInfo { leader: "10.0.0.1:8300".into(), peers: vec!["10.0.0.1:8300".into()], version: "1.19.0".into(), datacenter: "dc1".into() },
            services: vec![ServiceInfo { name: "web".into(), tags: vec!["v1".into()] }, ServiceInfo { name: "api".into(), tags: vec![] }],
            instances,
            nodes: vec![NodeInfo { name: "n1".into(), address: "10.0.0.5".into() }, NodeInfo { name: "n2".into(), address: "10.0.0.6".into() }],
            kv,
            fail: None,
            asked: Vec::new(),
            audit: Vec::new(),
            queue: Vec::new(),
        })))
    }

    /// An account that is not an administrator.
    pub fn ordinary(address: &str) -> MemMesh {
        let m = MemMesh::new(address);
        m.0.borrow_mut().admin = false;
        m
    }

    pub fn set_allowed(&self, on: bool) {
        self.0.borrow_mut().allowed = on;
    }

    /// The next token save is refused (the vault is locked).
    pub fn set_token_fails(&self, on: bool) {
        self.0.borrow_mut().token_fails = on;
    }

    /// Every request fails with this sentence (the cluster is down); `None` makes it answer again.
    pub fn fail_with(&self, why: Option<&str>) {
        self.0.borrow_mut().fail = why.map(str::to_string);
    }

    /// Change what the cluster holds.
    pub fn change(&self, f: impl FnOnce(&mut Vec<ServiceInfo>, &mut Vec<NodeInfo>, &mut BTreeMap<String, String>)) {
        let mut i = self.0.borrow_mut();
        let i = &mut *i;
        f(&mut i.services, &mut i.nodes, &mut i.kv);
    }

    pub fn kv(&self) -> BTreeMap<String, String> {
        self.0.borrow().kv.clone()
    }

    /// How many tokens were handed to the vault (the tokens themselves are not kept).
    pub fn token_count(&self) -> usize {
        self.0.borrow().token_count
    }

    pub fn address_now(&self) -> String {
        self.0.borrow().address.clone()
    }

    /// Every request, as a line.
    pub fn asked(&self) -> Vec<String> {
        self.0.borrow().asked.clone()
    }

    pub fn audit_lines(&self) -> Vec<String> {
        self.0.borrow().audit.iter().map(|(a, s)| format!("{a} {s}")).collect()
    }
}

fn describe(a: &Ask) -> String {
    match a {
        Ask::Cluster => "cluster".into(),
        Ask::Services => "services".into(),
        Ask::Instances(s) => format!("instances {s}"),
        Ask::Nodes => "nodes".into(),
        Ask::Keys(p) => format!("kv_list {p}"),
        Ask::Value(k) => format!("kv_get {k}"),
        Ask::Put(k, _) => format!("kv_put {k}"),
        Ask::Delete(k) => format!("kv_delete {k}"),
    }
}

/// The words for an address that is not one.
pub fn address_problem() -> String {
    "The address must start with http:// or https://, for example http://consul.local:8500.".to_string()
}

impl MeshPort for MemMesh {
    fn address(&mut self) -> String {
        self.0.borrow().address.clone()
    }

    fn can_configure(&mut self) -> bool {
        self.0.borrow().admin
    }

    fn has_token(&mut self) -> bool {
        self.0.borrow().token_count > 0
    }

    fn host_of(&mut self, address: &str) -> String {
        host_of(address)
    }

    fn save_connection(&mut self, address: &str, token: &str) -> Result<String, SaveError> {
        let mut i = self.0.borrow_mut();
        if !i.admin {
            return Err(SaveError::Other("Only an administrator can change the connection.".into()));
        }
        // what the core accepts (found by the conformance harness: the fake once saved addresses with a path, a login or a bad port): a scheme, a plain host and a valid port
        let a = address.trim().trim_end_matches('/').to_string();
        let rest = a.strip_prefix("https://").or_else(|| a.strip_prefix("http://")).unwrap_or("");
        let (host, port) = match rest.rsplit_once(':') {
            Some((h, p)) => (h, Some(p)),
            None => (rest, None),
        };
        let host_ok = !host.is_empty() && host.len() < 254 && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.'));
        if rest.is_empty() || !host_ok || rest.contains(['/', '?', '#', '@', ' ']) || port.is_some_and(|p| p.parse::<u16>().is_err()) {
            return Err(SaveError::Address(address_problem()));
        }
        if !token.is_empty() {
            if i.token_fails {
                return Err(SaveError::Other("The token was not saved: the vault is locked".into()));
            }
            i.token_count += 1;
        }
        i.address = a.clone();
        let host = host_of(&a);
        i.audit.push(("mesh.config".into(), host));
        Ok(a)
    }

    fn ask(&mut self, ask: Ask) -> Result<(), String> {
        let mut i = self.0.borrow_mut();
        if i.address.is_empty() {
            return Err("No Consul address yet. An administrator sets it in Setup.".into());
        }
        let host = host_of(&i.address);
        if !i.allowed {
            return Err(format!("Your account may not reach {host}."));
        }
        i.asked.push(describe(&ask));
        let down = i.fail.clone();
        let out = |ok: Loaded, bad: Loaded| if down.is_some() { bad } else { ok };
        let d = down.clone().unwrap_or_default();
        let answer = match ask {
            Ask::Cluster => out(Loaded::Cluster(Ok(i.cluster.clone())), Loaded::Cluster(Err(d))),
            Ask::Services => out(Loaded::Services(Ok(i.services.clone())), Loaded::Services(Err(d))),
            Ask::Instances(s) => {
                let rows = i.instances.get(&s).cloned().unwrap_or_default();
                out(Loaded::Instances(s.clone(), Ok(rows)), Loaded::Instances(s, Err(d)))
            }
            Ask::Nodes => out(Loaded::Nodes(Ok(i.nodes.clone())), Loaded::Nodes(Err(d))),
            Ask::Keys(p) => {
                // the keys under the prefix, folders collapsed to `folder/`
                let mut names: Vec<String> = Vec::new();
                for k in i.kv.keys().filter(|k| k.starts_with(p.as_str())) {
                    let rest = &k[p.len()..];
                    let name = match rest.find('/') {
                        Some(n) => format!("{p}{}", &rest[..=n]),
                        None => k.clone(),
                    };
                    if !names.contains(&name) {
                        names.push(name);
                    }
                }
                out(Loaded::Keys(p.clone(), Ok(names)), Loaded::Keys(p, Err(d)))
            }
            Ask::Value(k) => {
                let v = i.kv.get(&k).cloned();
                out(Loaded::Value(k.clone(), Ok(v)), Loaded::Value(k, Err(d)))
            }
            Ask::Put(k, v) => {
                if down.is_none() {
                    i.kv.insert(k.clone(), v);
                }
                out(Loaded::Changed(format!("Saved {k}"), Ok(())), Loaded::Changed(String::new(), Err(d)))
            }
            Ask::Delete(k) => {
                if down.is_none() {
                    i.kv.remove(&k);
                }
                out(Loaded::Changed(format!("Deleted {k}"), Ok(())), Loaded::Changed(String::new(), Err(d)))
            }
        };
        i.queue.push(answer);
        Ok(())
    }

    fn answers(&mut self) -> Vec<Loaded> {
        std::mem::take(&mut self.0.borrow_mut().queue)
    }

    fn audit(&mut self, action: &str, subject: &str) {
        self.0.borrow_mut().audit.push((action.to_string(), subject.to_string()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_of_an_address_drops_the_scheme_port_path_and_login() {
        assert_eq!(host_of("http://consul.local:8500"), "consul.local");
        assert_eq!(host_of("https://user@consul.example.org/ui"), "consul.example.org");
        assert_eq!(host_of("10.0.0.1:8500"), "10.0.0.1");
    }

    #[test]
    fn the_memory_cluster_answers_what_it_is_asked_and_refuses_before_sending() {
        let mut m = MemMesh::new("");
        assert!(m.ask(Ask::Services).unwrap_err().contains("No Consul address"));
        assert_eq!(m.save_connection("consul.local", ""), Err(SaveError::Address(address_problem())));
        assert_eq!(m.save_connection("http://consul.local:8500/", "tok"), Ok("http://consul.local:8500".to_string()));
        assert_eq!((m.token_count(), m.audit_lines()), (1, vec!["mesh.config consul.local".to_string()]));
        m.ask(Ask::Keys(String::new())).unwrap();
        m.ask(Ask::Keys("app/".into())).unwrap();
        let a = m.answers();
        assert_eq!(a[0], Loaded::Keys(String::new(), Ok(vec!["app/".into(), "motd".into()])));
        assert_eq!(a[1], Loaded::Keys("app/".into(), Ok(vec!["app/color".into(), "app/size".into()])));
        m.ask(Ask::Put("app/x".into(), "1".into())).unwrap();
        assert_eq!(m.kv().get("app/x").map(String::as_str), Some("1"));
        m.set_allowed(false);
        assert_eq!(m.ask(Ask::Nodes).unwrap_err(), "Your account may not reach consul.local.");
        m.set_allowed(true);
        m.fail_with(Some("connection refused"));
        m.ask(Ask::Nodes).unwrap();
        assert_eq!(m.answers().last(), Some(&Loaded::Nodes(Err("connection refused".into()))));
        let mut o = MemMesh::ordinary("");
        assert_eq!(o.save_connection("http://a:1", ""), Err(SaveError::Other("Only an administrator can change the connection.".into())));
    }
}
