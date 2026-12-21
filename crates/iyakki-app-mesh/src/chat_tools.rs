//! The chat tools of MESH (row F-SDK-1000): a free read for each page and one asking tool for every change a control of the screen makes. Each tool calls
//! the function the screen's control calls, so the audit lines and the refusals are the screen's own. The app makes no request itself: a tool hands the
//! port an ask and takes the answers that are in by then; if the answer is still on its way the tool says so and the person's assistant asks again.

use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::mesh::{Ask, SaveError};
use iyakki_ui_sdk::toolargs::Args;

use super::{MeshApp, Mode, Tab};

/// The tools the app offers to the person's assistant.
pub fn tool_specs() -> Vec<ToolSpec> {
    let none = "{\"type\":\"object\",\"properties\":{}}";
    let name = "{\"type\":\"object\",\"properties\":{\"name\":{\"type\":\"string\"}},\"required\":[\"name\"]}";
    let key = "{\"type\":\"object\",\"properties\":{\"key\":{\"type\":\"string\"}},\"required\":[\"key\"]}";
    vec![
        ToolSpec::new("mesh_status", "Say which Consul address is saved, whether an ACL token is kept in the vault, and the cluster's datacenter, version and leader", none, false),
        ToolSpec::new("mesh_services", "List the Consul services with their tags", none, false),
        ToolSpec::new("mesh_instances", "List the instances of one service with their health and the failing checks (name of the service)", name, false),
        ToolSpec::new("mesh_nodes", "List the Consul nodes with their addresses", none, false),
        ToolSpec::new("mesh_keys", "List the keys and folders under a folder of the key/value store (prefix, empty for the top; folders end with a slash)", "{\"type\":\"object\",\"properties\":{\"prefix\":{\"type\":\"string\"}}}", false),
        ToolSpec::new("mesh_value", "Read the value of one key of the key/value store (the key; the read is audited as on the screen)", key, false),
        ToolSpec::new("mesh_test", "Check the connection to the saved Consul address again (the host is audited, never the token)", none, false),
        ToolSpec::new("mesh_key_put", "Add or change a key of the key/value store (key, value)", "{\"type\":\"object\",\"properties\":{\"key\":{\"type\":\"string\"},\"value\":{\"type\":\"string\"}},\"required\":[\"key\",\"value\"]}", true),
        ToolSpec::new("mesh_key_delete", "Delete a key of the key/value store for good (the key)", key, true),
        ToolSpec::new("mesh_connection_set", "Save the Consul address (administrators). The ACL token is typed on the Setup page, never in chat; a saved token is kept", "{\"type\":\"object\",\"properties\":{\"address\":{\"type\":\"string\"}},\"required\":[\"address\"]}", true),
    ]
}

const LOADING: &str = "Still loading from Consul; ask again in a moment.";

impl MeshApp {
    /// Show a page's data to a tool: ask, take the answers that are in, and report a refusal or a pending answer.
    fn load_for_tool(&mut self, tab: Tab, mode: Mode) -> Result<(), String> {
        let want = (tab, mode.clone(), self.prefix.clone());
        // KI-23100: the same page asked for again while its answer was on its way collects that answer; asking again would start the wait over every time
        if self.tool_wait.as_ref() == Some(&want) {
            self.poll();
            if let Some((e, false)) = self.status.clone() {
                self.tool_wait = None;
                return Err(e);
            }
            if self.busy > 0 {
                return Err(LOADING.into());
            }
            self.tool_wait = None;
            return Ok(());
        }
        self.tool_wait = None;
        self.tab = tab;
        self.mode = mode;
        self.refresh();
        if let Some((e, false)) = self.status.clone() {
            return Err(e);
        }
        self.poll();
        if let Some((e, false)) = self.status.clone() {
            return Err(e);
        }
        if self.busy > 0 {
            self.tool_wait = Some(want);
            return Err(LOADING.into());
        }
        Ok(())
    }

    /// Run one of the app's tools (what the person's assistant asked); every change goes through the function the screen's control uses.
    pub fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        let text = |k: &str| args.str(k).unwrap_or("").to_string();
        self.status = None;
        match tool {
            "mesh_status" => {
                let addr = self.port.address();
                if addr.is_empty() {
                    return Ok("No Consul address is saved yet. An administrator sets it in Setup.".into());
                }
                let token = if self.port.has_token() { "an ACL token is kept in the vault" } else { "no ACL token" };
                let mut out = format!("Address {addr}; {token}.");
                if self.load_for_tool(Tab::Setup, Mode::Browse).is_ok() {
                    if let Some(c) = &self.cluster {
                        out.push_str(&format!("\n{} · Consul {} · leader {}", c.datacenter, c.version, c.leader));
                    }
                }
                Ok(out)
            }
            "mesh_services" => {
                self.load_for_tool(Tab::Services, Mode::Browse)?;
                if self.services.is_empty() {
                    return Ok("No services.".into());
                }
                Ok(self.services.iter().map(|s| format!("{}: {}", s.name, if s.tags.is_empty() { "no tags".to_string() } else { s.tags.join(", ") })).collect::<Vec<_>>().join("\n"))
            }
            "mesh_instances" => {
                let name = text("name");
                if name.trim().is_empty() {
                    return Err("Name the service.".into());
                }
                self.load_for_tool(Tab::Services, Mode::Instances(name.clone()))?;
                let rows = self.rows();
                self.mode = Mode::Browse;
                if rows.is_empty() {
                    return Ok(format!("{name} has no instances."));
                }
                Ok(rows.iter().map(|r| format!("{}: {}", r.title, r.sub)).collect::<Vec<_>>().join("\n"))
            }
            "mesh_nodes" => {
                self.load_for_tool(Tab::Nodes, Mode::Browse)?;
                if self.nodes.is_empty() {
                    return Ok("No nodes.".into());
                }
                Ok(self.nodes.iter().map(|n| format!("{}: {}", n.name, n.address)).collect::<Vec<_>>().join("\n"))
            }
            "mesh_keys" => {
                self.prefix = text("prefix");
                self.load_for_tool(Tab::Kv, Mode::Browse)?;
                if self.keys.is_empty() {
                    return Ok("No keys here.".into());
                }
                Ok(self.keys.join("\n"))
            }
            "mesh_value" => {
                let key = text("key");
                if key.trim().is_empty() {
                    return Err("Type the key.".into());
                }
                let want = (Tab::Kv, Mode::Browse, key.clone());
                if self.tool_wait.as_ref() != Some(&want) {
                    self.tool_wait = None;
                    self.tab = Tab::Kv;
                    self.mode = Mode::Browse;
                    self.port.audit("mesh.kv.get", &key);
                    self.ask(Ask::Value(key.clone()));
                }
                if let Some((e, false)) = self.status.clone() {
                    self.tool_wait = None;
                    return Err(e);
                }
                self.poll();
                if let Some((e, false)) = self.status.clone() {
                    self.tool_wait = None;
                    return Err(e);
                }
                match &self.mode {
                    Mode::Value(k, v) if *k == key => {
                        self.tool_wait = None;
                        Ok(v.clone())
                    }
                    _ => {
                        self.tool_wait = Some(want);
                        Err(LOADING.into())
                    }
                }
            }
            "mesh_test" => {
                if self.address.is_empty() {
                    return Err("No Consul address yet.".into());
                }
                let want = (Tab::Setup, Mode::Browse, "\u{0}test".to_string());
                if self.tool_wait.as_ref() != Some(&want) {
                    self.tool_wait = None;
                    // the check asks the cluster only on the Setup page (KI-23100): a tool called from another page must go there first
                    self.tab = Tab::Setup;
                    self.mode = Mode::Browse;
                    self.cluster = None;
                    self.test_connection();
                }
                self.poll();
                if let Some((e, false)) = self.status.clone() {
                    self.tool_wait = None;
                    return Err(e);
                }
                match &self.cluster {
                    Some(c) => {
                        self.tool_wait = None;
                        Ok(format!("Connected: {} · Consul {} · leader {}", c.datacenter, c.version, c.leader))
                    }
                    None => {
                        self.tool_wait = Some(want);
                        Err(LOADING.into())
                    }
                }
            }
            "mesh_key_put" => {
                let key = text("key");
                if key.trim().is_empty() {
                    return Err("Type the key.".into());
                }
                self.port.audit("mesh.kv.put", &key);
                self.mode = Mode::Browse;
                self.ask(Ask::Put(key.clone(), text("value")));
                self.settle(&format!("Sent the change of {key}."))
            }
            "mesh_key_delete" => {
                let key = text("key");
                if key.trim().is_empty() {
                    return Err("Type the key.".into());
                }
                self.port.audit("mesh.kv.delete", &key);
                self.mode = Mode::Browse;
                self.ask(Ask::Delete(key.clone()));
                self.settle(&format!("Sent the delete of {key}."))
            }
            "mesh_connection_set" => {
                if !self.port.can_configure() {
                    return Err("Only an administrator can change the connection.".into());
                }
                match self.port.save_connection(&text("address"), "") {
                    Ok(addr) => {
                        self.address = addr.clone();
                        self.cluster = None;
                        Ok(format!("Saved {addr}."))
                    }
                    Err(SaveError::Address(e)) | Err(SaveError::Other(e)) => Err(e),
                }
            }
            _ => Err(format!("MESH has no tool named {tool}.")),
        }
    }

    /// The answer of a change: the port's refusal, the line the screen would say, or the sentence for "sent".
    fn settle(&mut self, sent: &str) -> Result<String, String> {
        if let Some((e, false)) = self.status.clone() {
            return Err(e);
        }
        self.poll();
        match self.status.clone() {
            Some((e, false)) => Err(e),
            Some((t, true)) => Ok(t),
            None => Ok(sent.to_string()),
        }
    }
}
