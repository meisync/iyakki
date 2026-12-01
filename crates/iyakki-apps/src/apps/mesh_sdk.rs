//! MESH on the UI SDK, the shell's side: the app's `MeshPort` over the same readers the usual MESH screen uses (`mesh_port.rs`: the saved address, the account's
//! host policy, the Consul client carrying the vault token and the core's quick upstream, the audit log). The app is the crate `iyakki-app-mesh`; the tile that
//! carries it is `sdk_apps::MeshTile`, the person's choice under the id `mesh` (`display_sdk_apps_set` with app `mesh`); the usual screen (`mesh.rs` over
//! `iyakki-tile-mesh`) stays the default.
//!
//! A request runs on a thread of its own (a cluster can be slow) over the same `ShellClient` the older tile uses, and its answer waits in a channel until the
//! app polls; so the two screens can never disagree about what a cluster said.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use iyakki_shared::consul;
use iyakki_tile_api::mesh::MeshClient;
use iyakki_tile_mesh::TOKEN_NAME;
use iyakki_ui_sdk::mesh::{Ask, Loaded, MeshPort, SaveError};

use super::mesh_port::{load_address, save_address, CxPort, MeshPort as ShellPort, ShellClient};
use super::AppCx;

pub struct CoreMeshPort {
    cx: AppCx,
    tx: Sender<Loaded>,
    rx: Receiver<Loaded>,
}

impl CoreMeshPort {
    pub fn new(cx: &AppCx) -> CoreMeshPort {
        let (tx, rx) = channel();
        CoreMeshPort { cx: cx.clone(), tx, rx }
    }
}

fn run(ask: Ask, c: &dyn MeshClient) -> Loaded {
    match ask {
        Ask::Cluster => Loaded::Cluster(c.cluster()),
        Ask::Services => Loaded::Services(c.services()),
        Ask::Instances(s) => {
            let r = c.instances(&s);
            Loaded::Instances(s, r)
        }
        Ask::Nodes => Loaded::Nodes(c.nodes()),
        Ask::Keys(p) => {
            let r = c.kv_list(&p);
            Loaded::Keys(p, r)
        }
        Ask::Value(k) => {
            let r = c.kv_get(&k);
            Loaded::Value(k, r)
        }
        Ask::Put(k, v) => {
            let r = c.kv_put(&k, &v);
            Loaded::Changed(format!("Saved {k}"), r)
        }
        Ask::Delete(k) => {
            let r = c.kv_delete(&k);
            Loaded::Changed(format!("Deleted {k}"), r)
        }
    }
}

impl MeshPort for CoreMeshPort {
    fn address(&mut self) -> String {
        load_address(&self.cx)
    }

    fn can_configure(&mut self) -> bool {
        CxPort(&self.cx).can_configure()
    }

    fn has_token(&mut self) -> bool {
        CxPort(&self.cx).has_token(TOKEN_NAME)
    }

    fn host_of(&mut self, address: &str) -> String {
        consul::host_of(address)
    }

    fn save_connection(&mut self, address: &str, token: &str) -> Result<String, SaveError> {
        let port = CxPort(&self.cx);
        if !port.can_configure() {
            return Err(SaveError::Other("Only an administrator can change the connection.".into()));
        }
        let addr = consul::valid_address(address).map_err(SaveError::Address)?;
        if !token.is_empty() {
            port.store_token(TOKEN_NAME, token).map_err(|e| SaveError::Other(format!("The token was not saved: {e}")))?;
        }
        save_address(&self.cx, &addr).map_err(|e| SaveError::Other(format!("Could not save: {e}")))?;
        port.audit("mesh.config", &consul::host_of(&addr));
        Ok(addr)
    }

    fn ask(&mut self, ask: Ask) -> Result<(), String> {
        let port = CxPort(&self.cx);
        let address = load_address(&self.cx);
        if address.is_empty() {
            return Err("No Consul address yet. An administrator sets it in Setup.".into());
        }
        let host = consul::host_of(&address);
        if !port.allows_host(&host) {
            return Err(format!("Your account may not reach {host}."));
        }
        let client: Arc<dyn MeshClient> = Arc::new(ShellClient(Arc::new(port.consul(&address, TOKEN_NAME)?)));
        let tx = self.tx.clone();
        crate::tab::spawn(move || {
            let _ = tx.send(run(ask, &*client));
        });
        Ok(())
    }

    fn answers(&mut self) -> Vec<Loaded> {
        self.rx.try_iter().collect()
    }

    fn audit(&mut self, action: &str, subject: &str) {
        CxPort(&self.cx).audit(action, subject);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::sdk_apps::MeshTile;
    use crate::apps::App;

    #[test]
    fn the_port_refuses_in_words_before_it_sends_and_an_administrator_saves_the_connection() {
        let cx = crate::apps::tests::cx_with_admin_store("mesh-sdk-port");
        let mut p = CoreMeshPort::new(&cx);
        assert!(p.can_configure());
        assert!(p.ask(Ask::Services).unwrap_err().contains("No Consul address"));
        assert!(matches!(p.save_connection("consul.local", ""), Err(SaveError::Address(e)) if e.contains("http://")));
        assert_eq!(p.save_connection("http://consul.local:8500", "").unwrap(), "http://consul.local:8500");
        assert_eq!(p.address(), "http://consul.local:8500");
        assert!(!p.has_token());
    }

    #[test]
    fn the_tile_opens_the_mesh_app_and_names_it_like_the_usual_screen() {
        let t = MeshTile::new();
        assert_eq!((t.title(), t.help().is_empty()), ("Mesh", false));
    }
}
