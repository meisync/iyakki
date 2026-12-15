//! The lead assistant's tools for Settings -> Shared folders (`sharedfolder.rs`): `share_list` reads (no card); `share_create`,
//! `share_start`, `share_stop` and `share_delete` each ask on a card, every time (hard ask: a share makes files reachable from the
//! network).
//!
//! * The folder rule is the manager's own ([`crate::sharedfolder::Scope`]): an administrator any folder of the disks, everyone else only
//!   folders inside their own home. The card is made from the manager's own check, so a folder the manager would refuse never reaches
//!   a card.
//! * The card says what becomes reachable, by whom (this machine only, a link with a secret, a password, anyone on the network) and
//!   the address.
//! * Credentials never pass through the chat: a password share names a vault entry (`password_entry`) that the person stored with
//!   `vault_request`; the password is read from the vault when the share is made, never shown. The secret part of a link is not
//!   printed either: the result says where to copy it (Settings -> Shared folders).

use std::sync::Arc;

use serde_json::{json, Value};

use crate::agent::{Risk, ToolDef, Tools};
use crate::chat::ToolSpec;
use crate::sharedfolder::{Access, Draft, Mode, Scope, ShareCfg, ShareInfo, Shares, EXPIRIES};
pub use iyakki_shared::sharetools::{PROMPT_RULE};


pub const WRITE_TOOLS: [&str; 7] = ["share_folder", "share_create", "share_start", "share_stop", "share_delete", "share_publish", PACKAGE_DROP];
/// F-SDK-3707: open the "Receive a package" drop (administrators; the password is a vault entry the person stored, never shown to the model).
/// To remove: this const, its entry in `WRITE_TOOLS`, `Api::package_drop`, and the arms of `card`, `call`, `defs` marked F-SDK-3707.
pub const PACKAGE_DROP: &str = "share_package_drop";
/// The one-step tool (F-SHARE-07, default of D-SHARE-07): make and start a read-only share in one card. Only `link` or `local` access, never `open`, a password or uploads.
pub const ONE_STEP: &str = "share_folder";
pub const READ_TOOL: &str = "share_list";

pub fn is_share_tool(n: &str) -> bool {
    n == READ_TOOL || WRITE_TOOLS.contains(&n)
}

/// What the tools need from the share manager and the vault (the real one is [`Shares`]; tests wrap it so nothing listens).
pub trait Api: Send + Sync {
    fn scope(&self) -> Scope;
    fn list(&self) -> Vec<ShareInfo>;
    fn check(&self, d: &Draft) -> Result<ShareCfg, String>;
    fn create(&self, d: &Draft) -> Result<String, String>;
    fn start(&self, id: &str) -> Result<(), String>;
    fn stop(&self, id: &str);
    fn delete(&self, id: &str) -> Result<(), String>;
    /// The password stored under this vault entry of the person (never shown to the assistant).
    fn vault_password(&self, entry: &str) -> Result<String, String>;
    /// F-SDK-3707: open the package drop with this password (the caller has checked the entry and the role); returns (the drop's id, its port).
    /// The default refuses, so a wrapper that does not know the drop cannot open one by accident.
    fn package_drop(&self, _password: &str) -> Result<(String, u16), String> {
        Err("the package drop is not offered here".into())
    }
    /// Add a domain route `host` -> this share's port (the domain listener serves it; HTTPS and a `.local` name come from there, D-SHARE-07).
    /// Administrators only; the default refuses.
    fn publish(&self, _port: u16, _host: &str) -> Result<String, String> {
        Err("publishing a share under a name uses the domain listener, which only an administrator manages".into())
    }
}

/// The real manager and the person's vault.
pub struct RealApi {
    pub shares: Arc<Shares>,
    pub svc: Arc<crate::services::Services>,
    pub user: String,
    /// The domain manager, for an administrator (`share_publish`).
    pub domains: Option<Arc<crate::domains::Manager>>,
}

impl Api for RealApi {
    fn scope(&self) -> Scope {
        self.shares.scope()
    }
    fn list(&self) -> Vec<ShareInfo> {
        self.shares.tick();
        self.shares.list()
    }
    fn check(&self, d: &Draft) -> Result<ShareCfg, String> {
        self.shares.check(d)
    }
    fn create(&self, d: &Draft) -> Result<String, String> {
        self.shares.create(d)
    }
    fn start(&self, id: &str) -> Result<(), String> {
        self.shares.start(id)
    }
    fn stop(&self, id: &str) {
        self.shares.stop(id)
    }
    fn delete(&self, id: &str) -> Result<(), String> {
        self.shares.delete(id)
    }
    fn publish(&self, port: u16, host: &str) -> Result<String, String> {
        let m = self.domains.as_ref().ok_or("publishing a share under a name uses the domain listener, which only an administrator manages")?;
        publish_route(m.as_ref(), port, host)
    }
    fn package_drop(&self, password: &str) -> Result<(String, u16), String> {
        // the same steps as the Settings button: the local packages folder (0750), a drop of 10 minutes, started now
        let folder = self.svc.dir().join("local").join("packages");
        std::fs::create_dir_all(&folder).map_err(|e| format!("could not make the packages folder: {e}"))?;
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o750));
        }
        let id = self.shares.create_package_drop(&folder, password)?;
        self.shares.start(&id)?;
        let port = self.shares.list().into_iter().find(|i| i.cfg.id == id).map(|i| i.cfg.port).unwrap_or(0);
        Ok((id, port))
    }
    fn vault_password(&self, entry: &str) -> Result<String, String> {
        self.svc.user_get(&self.user, entry).map(|z| z.to_string()).map_err(|_| format!("there is no usable vault entry \"{entry}\" (the vault may be locked). Ask the person to store the password with vault_request, then pass its name as password_entry."))
    }
}

/// The route `host` -> `127.0.0.1:port` over plain http. The share keeps its own secret link or password: the route is public because
/// the share is what asks, not because the route lets anyone in a second time.
pub fn publish_route(m: &crate::domains::Manager, port: u16, host: &str) -> Result<String, String> {
    use crate::cloudroute::{Access as RAccess, Route, RouteTable, Scheme, Target};
    let route = Route { host: host.to_ascii_lowercase(), path_prefix: "/".into(), target: Target::Local { port }, scheme: Scheme::Http, listen: None, websocket: false, redirect_http: false, cert: None, access: RAccess::Public, client_ca: None };
    RouteTable { routes: vec![route.clone()], ingress_class: None }.check(&[])?;
    m.save_route(None, route, None)?;
    let st = m.status();
    Ok(if st.running { format!("The domain listener is on: {host} reaches the share through it.") } else { format!("The domain listener is OFF, so {host} does not answer yet: turn it on in Settings -> Domains (domains_listener_set); opening the firewall is a separate step.") })
}

/// `docs` for “My Docs!”: a name that is one DNS label, for the default host of `share_publish`.
fn label_of(name: &str) -> String {
    let mut s: String = name.to_ascii_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    while s.contains("--") {
        s = s.replace("--", "-");
    }
    s.trim_matches('-').chars().take(40).collect()
}

pub struct ShareTools {
    inner: Arc<dyn Tools>,
    api: Arc<dyn Api>,
}

fn text(args: &Value, k: &str) -> String {
    args.get(k).and_then(Value::as_str).unwrap_or("").trim().to_string()
}

/// The secret part of a link is never printed.
fn masked(url: &str, token: &str) -> String {
    if token.is_empty() { url.to_string() } else { url.replace(token, "…") }
}

/// Who can open a share with this access, in the words of the card.
fn reach(c: &ShareCfg) -> String {
    match c.access {
        Access::Local => "ONLY THIS COMPUTER (127.0.0.1) can open it.".into(),
        Access::Token => "Anyone who has the secret link can open it, from any computer that can reach this one. The link is a secret: send it only to people you trust. You can change it later to cut off the old one.".into(),
        Access::Password => "Anyone who knows the password can open it, from any computer that can reach this one. The password travels unencrypted on a plain network (http).".into(),
        Access::Open => "EVERYONE ON THIS NETWORK can see and open these files, no secret needed.".into(),
    }
}

fn what(c: &ShareCfg) -> String {
    match c.mode {
        Mode::Website => "as a website (index.html is shown; no list, no uploads)".into(),
        Mode::Files => if c.upload { format!("as a list of files; visitors can download and UPLOAD{} (largest {} MB)", if c.overwrite { ", and replace files" } else if c.mkdir { ", and make folders" } else { "" }, c.max_upload_mb) } else { "as a list of files, read only (downloads)".into() },
    }
}

fn expiry(c: &ShareCfg) -> String {
    EXPIRIES.iter().find(|(_, s)| *s == c.expiry_secs).map_or("until stopped".into(), |(l, s)| if *s == 0 { "until stopped".into() } else { format!("stops by itself after {l}") })
}

impl ShareTools {
    pub fn new(inner: Arc<dyn Tools>, api: Arc<dyn Api>) -> ShareTools {
        ShareTools { inner, api }
    }

    fn find(&self, args: &Value) -> Result<ShareInfo, String> {
        let w = text(args, "share");
        if w.is_empty() {
            return Err("name the share (its id or its name; share_list shows them)".into());
        }
        self.api.list().into_iter().find(|i| i.cfg.id == w || i.cfg.name.eq_ignore_ascii_case(&w)).ok_or_else(|| "there is no such share (share_list shows them)".into())
    }

    /// The draft of a `share_create` call, with the password read from the vault only when the call really runs.
    fn draft(&self, args: &Value, with_password: bool) -> Result<Draft, String> {
        for (k, v) in args.as_object().into_iter().flatten() {
            if let Some(s) = v.as_str() {
                if k != "folder" && (s.len() > 300 || s.contains('\n') || s.contains("-----BEGIN")) {
                    return Err("a value is not a plain short setting. Never send secrets through a tool.".into());
                }
            }
        }
        if args.get("password").is_some() {
            return Err("never send a password through a tool: store it with vault_request and pass the entry name as password_entry".into());
        }
        let access = match text(args, "access").as_str() {
            "" | "link" | "token" => Access::Token,
            "password" => Access::Password,
            "open" => Access::Open,
            "local" => Access::Local,
            _ => return Err("access is `link` (secret link), `password`, `open` (anyone on the network) or `local` (this computer only)".into()),
        };
        let mode = match text(args, "mode").as_str() {
            "" | "files" => Mode::Files,
            "website" => Mode::Website,
            _ => return Err("mode is `files` or `website`".into()),
        };
        let expiry_secs = match text(args, "expires").as_str() {
            "" => 86400,
            w => EXPIRIES.iter().find(|(l, _)| l.replace(' ', "") == w.replace(' ', "")).map(|(_, s)| *s).ok_or("expires is `1 hour`, `1 day`, `7 days` or `never`")?,
        };
        let entry = text(args, "password_entry");
        if access == Access::Password && entry.is_empty() {
            return Err("a password share needs password_entry: the NAME of a vault entry. Call vault_request first so the person types the password into their vault.".into());
        }
        let password = if access == Access::Password && with_password { self.api.vault_password(&entry)? } else if access == Access::Password { "placeholder-checked-later".into() } else { String::new() };
        let upload = args.get("upload").and_then(Value::as_bool).unwrap_or(false);
        Ok(Draft {
            name: text(args, "name"),
            folder: text(args, "folder"),
            mode,
            access,
            upload: upload && mode == Mode::Files,
            max_upload_mb: 25,
            bind: "all".into(),
            password,
            expiry_secs,
            confirm_open: access == Access::Open,
            ..Default::default()
        })
    }

    /// The draft of a `share_folder` call: read only, a secret link or this computer only, a day at most by default.
    fn one_step_draft(&self, args: &Value) -> Result<Draft, String> {
        if args.get("upload").and_then(Value::as_bool).unwrap_or(false) {
            return Err("share_folder shares read only; for uploads use share_create (it asks separately)".into());
        }
        match text(args, "access").as_str() {
            "" | "link" | "token" | "local" => {}
            _ => return Err("share_folder offers only access `link` (secret link) or `local` (this computer only); for a password or an open share use share_create".into()),
        }
        let mut d = self.draft(args, false)?;
        if d.name.is_empty() {
            d.name = std::path::Path::new(&d.folder).file_name().map(|n| n.to_string_lossy().chars().take(40).collect()).unwrap_or_default();
        }
        Ok(d)
    }

    /// The share and the host name a `share_publish` call means. A share for this computer only is refused: the domain listener
    /// would hand it to the network.
    fn publish_target(&self, args: &Value) -> Result<(ShareInfo, String), String> {
        let i = self.find(args)?;
        if i.cfg.access == Access::Local {
            return Err(format!("“{}” is for this computer only; publishing it under a name would make it reachable from the network. Change it to a secret link or a password first.", i.cfg.name));
        }
        let host = match text(args, "host") {
            h if h.is_empty() => format!("{}.local", label_of(&i.cfg.name)),
            h => h.to_ascii_lowercase(),
        };
        if label_of(&i.cfg.name).is_empty() && text(args, "host").is_empty() {
            return Err("give a host name, for example docs.local".into());
        }
        Ok((i, host))
    }

    /// F-SDK-3707: the checks of the package drop, in the order of the card: no password in the arguments, an administrator, a named vault entry.
    fn drop_checks(&self, args: &Value) -> Result<(), String> {
        if args.get("password").is_some() {
            return Err("never send a password through a tool: store it with vault_request and pass the entry name as password_entry".into());
        }
        if self.api.scope() != Scope::Admin {
            return Err("only an administrator can open the package drop".into());
        }
        if text(args, "password_entry").is_empty() {
            return Err("the drop needs password_entry: the NAME of a vault entry. Call vault_request first so the person types the password into their vault (at least 8 characters).".into());
        }
        Ok(())
    }

    fn address_lines(&self, info: &ShareInfo) -> String {
        let c = &info.cfg;
        let urls: Vec<String> = info.urls.iter().map(|u| masked(u, &c.token)).collect();
        let mut s = urls.join(", ");
        if c.access == Access::Token {
            s.push_str(" (the part shown as … is the secret: copy the link from Settings -> Shared folders)");
        }
        s
    }

    fn card(&self, name: &str, args: &Value) -> Result<String, String> {
        match name {
            ONE_STEP => {
                let d = self.one_step_draft(args)?;
                let c = self.api.check(&d)?;
                Ok(format!(
                    "Share the folder “{}” NOW: it is made and STARTED with this one answer.\n• Folder: {}\n• Shown {}\n• {}\n• {}\n• Port {}.\nThe secret link is not shown to the assistant; you find it in Settings -> Shared folders. Stop or delete it any time.",
                    c.name,
                    c.folder,
                    what(&c),
                    reach(&c),
                    expiry(&c),
                    c.port
                ))
            }
            "share_create" => {
                let d = self.draft(args, false)?;
                let c = self.api.check(&d)?;
                let who = match self.api.scope() {
                    Scope::Admin => "as an administrator you may share any folder of the disks".to_string(),
                    Scope::Home(h) => format!("you may share folders inside your own home ({})", h.display()),
                };
                Ok(format!(
                    "Make the shared folder “{}” (it is NOT started yet; starting is a second question).\n• Folder: {} ({who})\n• Shown {}\n• {}\n• {}\n• Port {}.{}",
                    c.name,
                    c.folder,
                    what(&c),
                    reach(&c),
                    expiry(&c),
                    c.port,
                    if c.access == Access::Password { format!("\n• The password is read from your vault entry {} (the assistant never sees it).", text(args, "password_entry")) } else { String::new() }
                ))
            }
            "share_publish" => {
                let (i, host) = self.publish_target(args)?;
                Ok(format!(
                    "Publish the shared folder “{}” under the name {host}.\n• Adds the domain route {host} -> this share (port {}), plain http.\n• {} still decides who gets in; the name only gives it a shorter address.\n• The name is announced on the local network while the domain listener runs (a `.local` name); the listener and the firewall opening are separate steps this does not change.\n• Remove it later with domain_route_remove.",
                    i.cfg.name,
                    i.cfg.port,
                    match i.cfg.access { Access::Password => "The share's password", Access::Open => "Nothing (the share is open to everyone who reaches it)", _ => "The share's secret link" },
                ))
            }
            PACKAGE_DROP => {
                self.drop_checks(args)?;
                Ok(format!(
                    "Open the package drop \u{201c}Receive a package\u{201d} for 10 minutes.\n\u{2022} Anyone on the network who knows the password can put an add-on package file (the add-on's own file names, at most {} MB, no overwriting, no folders) into this computer's local packages folder; nothing is installed by the upload.\n\u{2022} The password is read from your vault entry {} (the assistant never sees it).\n\u{2022} You find the command to copy in Settings -> Shared folders -> Receive a package.",
                    crate::sharedfolder::PACKAGE_DROP_MB,
                    text(args, "password_entry")
                ))
            }
            "share_start" => {
                let i = self.find(args)?;
                if i.running {
                    return Err(format!("“{}” is already running", i.cfg.name));
                }
                Ok(format!("Start the shared folder “{}”: {}\n• Shown {}\n• {}\n• {}\n• Address: {}", i.cfg.name, i.cfg.folder, what(&i.cfg), reach(&i.cfg), expiry(&i.cfg), self.address_lines(&i)))
            }
            "share_stop" => {
                let i = self.find(args)?;
                Ok(format!("Stop the shared folder “{}”: nobody can open it until it is started again. The share is kept.", i.cfg.name))
            }
            "share_delete" => {
                let i = self.find(args)?;
                Ok(format!("DELETE the shared folder “{}” ({}): it stops now and is removed from the list{}. Your files are not touched. Its link or password stops working for good.", i.cfg.name, i.cfg.folder, if i.running { "" } else { " (it was not running)" }))
            }
            _ => Err("not a share tool".into()),
        }
    }

    fn one_line(&self, i: &ShareInfo) -> String {
        let c = &i.cfg;
        format!(
            "{} · {} · {} · {} · {} · {}{}{}",
            c.id,
            c.name,
            c.folder,
            what(&c.clone()),
            c.access.label(),
            if i.running { "RUNNING" } else { "stopped" },
            if i.running { format!(" at {}{}", self.address_lines(i), if c.mode == Mode::Files { " (a folder's address followed by ?zip downloads it as one zip)" } else { "" }) } else { String::new() },
            i.error.as_ref().map(|e| format!(" · {e}")).unwrap_or_default()
        )
    }
}

impl Tools for ShareTools {

    fn inner_tools(&self) -> Option<&dyn Tools> {

        Some(&*self.inner)

    }
    fn defs(&self) -> Vec<ToolDef> {
        let mut v = self.inner.defs();
        v.retain(|d| !is_share_tool(&d.spec.name));
        let share = json!({"type": "object", "properties": {"share": {"type": "string", "description": "The share's id or name (share_list shows them)."}}, "required": ["share"]});
        let ask = |name: &str, desc: &str, schema: Value| ToolDef { spec: ToolSpec { name: name.into(), description: desc.into(), schema }, risk: Risk::Ask, untrusted: false };
        v.push(ToolDef { spec: ToolSpec { name: READ_TOOL.into(), description: "List the person's shared folders: name, folder, how it is shown, who can open it, whether it runs and its address (a link's secret part is left out).".into(), schema: json!({"type": "object", "properties": {}}) }, risk: Risk::Safe, untrusted: false });
        v.push(ask(
            ONE_STEP,
            "Share a folder in one step: make it and start it, read only, with a secret link (default) or this computer only. The person approves one card that says what becomes reachable. For a password, an open or an uploading share use share_create.",
            json!({"type": "object", "properties": {
                "folder": {"type": "string", "description": "Full path of the folder."},
                "name": {"type": "string", "description": "Short name (default: the folder's name)."},
                "mode": {"type": "string", "enum": ["files", "website"]},
                "access": {"type": "string", "enum": ["link", "local"]},
                "expires": {"type": "string", "enum": ["1 hour", "1 day", "7 days", "never"], "description": "How long the share runs (default 1 day)."}
            }, "required": ["folder"]}),
        ));
        v.push(ask(
            "share_create",
            "Make a shared folder (it does not start). The person approves a card that says what becomes reachable and by whom. An administrator may share any folder of the disks, everyone else only folders in their own home. For access `password` call vault_request first and pass the entry name as password_entry; never send a password.",
            json!({"type": "object", "properties": {
                "name": {"type": "string", "description": "Short name (letters, digits, space, - _ .; at most 40)."},
                "folder": {"type": "string", "description": "Full path of the folder."},
                "mode": {"type": "string", "enum": ["files", "website"], "description": "files: a list to browse (default); website: serves index.html."},
                "access": {"type": "string", "enum": ["link", "password", "open", "local"], "description": "link: secret address (default); password: one shared password; open: anyone on the network; local: this computer only."},
                "password_entry": {"type": "string", "description": "access password only: the NAME of the person's vault entry that holds the password."},
                "upload": {"type": "boolean", "description": "Let visitors upload (files mode only; default false)."},
                "expires": {"type": "string", "enum": ["1 hour", "1 day", "7 days", "never"], "description": "How long a start lasts (default 1 day)."}
            }, "required": ["name", "folder"]}),
        ));
        v.push(ask(
            "share_publish",
            "Give a shared folder a name on the network in one step: adds the domain route (for example docs.local) to the share. Administrators only. The share's own secret link or password still decides who gets in; a share for this computer only is refused. The person approves a card.",
            json!({"type": "object", "properties": {"share": {"type": "string", "description": "The share's id or name."}, "host": {"type": "string", "description": "The name to serve, for example docs.local (default: the share's name followed by .local)."}}, "required": ["share"]}),
        ));
        v.push(ask(
            PACKAGE_DROP,
            "Open the \"Receive a package\" drop for 10 minutes so an add-on package file can be put into the local packages folder from another computer. Administrators only. `password_entry` is the NAME of the person's vault entry that holds the drop's password (store it with vault_request first, at least 8 characters). The answer says only that the drop is open and its port; the password and the command stay on the person's screen. The person approves a card.",
            json!({"type": "object", "properties": {"password_entry": {"type": "string", "description": "The NAME of the person's vault entry that holds the password."}}, "required": ["password_entry"]}),
        ));
        v.push(ask("share_start", "Start a shared folder so it can be opened. The person approves a card with who can open it and the address.", share.clone()));
        v.push(ask("share_stop", "Stop a shared folder (it is kept).", share.clone()));
        v.push(ask("share_delete", "Delete a shared folder (stops it; the files are not touched).", share));
        v
    }

    fn call(&self, name: &str, args: &Value) -> Result<String, String> {
        match name {
            READ_TOOL => {
                let rows = self.api.list();
                if rows.is_empty() {
                    return Ok("No shared folders yet.".into());
                }
                Ok(rows.iter().map(|i| self.one_line(i)).collect::<Vec<_>>().join("\n"))
            }
            ONE_STEP => {
                self.card(name, args)?;
                let d = self.one_step_draft(args)?;
                let id = self.api.create(&d)?;
                if let Err(e) = self.api.start(&id) {
                    let _ = self.api.delete(&id);
                    return Err(format!("could not start the share, so nothing is left behind: {e}"));
                }
                let now = self.api.list().into_iter().find(|x| x.cfg.id == id);
                Ok(match now {
                    Some(i) => format!("Shared “{}” (id {id}) and started it. {}\nAddress: {}", d.name, reach(&i.cfg), self.address_lines(&i)),
                    None => format!("Shared “{}” (id {id}) and started it.", d.name),
                })
            }
            "share_create" => {
                self.card(name, args)?;
                let d = self.draft(args, true)?;
                let id = self.api.create(&d)?;
                Ok(format!("Made the shared folder “{}” (id {id}). It is not started: share_start asks the person.", d.name))
            }
            PACKAGE_DROP => {
                self.card(name, args)?;
                let (_, port) = self.api.package_drop(&self.api.vault_password(&text(args, "password_entry"))?)?;
                // the answer is the outcome only: the password and the command line stay on the person's screen (D-1202-2)
                Ok(format!("The package drop is open on port {port} for 10 minutes. Tell the person to copy the command from Settings -> Shared folders -> Receive a package; the password is not shown here."))
            }
            "share_start" => {
                let i = self.find(args)?;
                self.api.start(&i.cfg.id)?;
                let now = self.api.list().into_iter().find(|x| x.cfg.id == i.cfg.id).unwrap_or(i);
                Ok(format!("Started “{}”. {}\nAddress: {}", now.cfg.name, reach(&now.cfg), self.address_lines(&now)))
            }
            "share_stop" => {
                let i = self.find(args)?;
                self.api.stop(&i.cfg.id);
                Ok(format!("Stopped “{}”; it is kept.", i.cfg.name))
            }
            "share_publish" => {
                self.card(name, args)?;
                let (i, host) = self.publish_target(args)?;
                let said = self.api.publish(i.cfg.port, &host)?;
                Ok(format!("“{}” is published as {host}. {said}", i.cfg.name))
            }
            "share_delete" => {
                let i = self.find(args)?;
                self.api.delete(&i.cfg.id)?;
                Ok(format!("Deleted the shared folder “{}”. The files were not touched.", i.cfg.name))
            }
            _ => self.inner.call(name, args),
        }
    }

    fn describe(&self, name: &str, args: &Value) -> String {
        if WRITE_TOOLS.contains(&name) {
            return match self.card(name, args) {
                Ok(c) => c.lines().next().unwrap_or("").to_string(),
                Err(e) => format!("{name} (invalid: {e})"),
            };
        }
        if name == READ_TOOL { "List the shared folders".into() } else { self.inner.describe(name, args) }
    }

    fn preview(&self, name: &str, args: &Value) -> Option<String> {
        if WRITE_TOOLS.contains(&name) {
            return self.card(name, args).ok();
        }
        if name == READ_TOOL { None } else { self.inner.preview(name, args) }
    }

    fn refusal(&self, name: &str, args: &Value) -> Option<String> {
        if WRITE_TOOLS.contains(&name) {
            return self.card(name, args).err();
        }
        if name == READ_TOOL { None } else { self.inner.refusal(name, args) }
    }

    fn pre_approved(&self, name: &str) -> bool {
        !is_share_tool(name) && self.inner.pre_approved(name)
    }

    fn approved_always(&self, name: &str) -> bool {
        !WRITE_TOOLS.contains(&name) && self.inner.approved_always(name)
    }

    fn grant_blocker(&self, name: &str, args: &Value) -> Option<String> {
        if WRITE_TOOLS.contains(&name) { Some("sharing folders asks every time".into()) } else { self.inner.grant_blocker(name, args) }
    }
    fn grant_scope(&self, name: &str, args: &Value) -> String {
        self.inner.grant_scope(name, args)
    }
    fn unresolved_work(&self) -> Vec<String> {
        self.inner.unresolved_work()
    }
    fn begin_step(&self) {
        self.inner.begin_step()
    }
    fn should_end_run(&self) -> Option<String> {
        self.inner.should_end_run()
    }
    fn take_diagnosis(&self) -> Option<(String, String)> {
        self.inner.take_diagnosis()
    }
    fn note_external(&self, name: &str, args: &Value, ok: bool) {
        self.inner.note_external(name, args, ok)
    }
}
