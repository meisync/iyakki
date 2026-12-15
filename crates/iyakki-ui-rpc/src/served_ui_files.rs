//! The person's own files as an app embeds them, over the core's socket (F-SDK-723, F-SPLIT-03, D-SPLIT-10-FACETS): the `Core` facets `files` and
//! `home_files` as the objects `CoreFiles` and `CoreHomeFiles`.
//!
//! * Who: argument 0 is the account, held to the one signed in on the connection (`served_auth::RULES`). Nobody else's home is reachable.
//! * Where: every path is checked in the core before the facet sees it (`check_rel`: plain names, no `..`, no `.`, no leading `/`, no control
//!   characters, bounded depth); the facet then walks the person's home without following a link or showing a hidden name (the same rule as in the
//!   thread way). The program never learns where the home really is.
//! * What changes: a change is only ASKED here (`change`), nothing runs; the person's answer comes through `decide`, and each ask and each answer
//!   is a line of the core's audit log by names (never the text of a save). `apply`, which does the change, is not served: only `decide` runs it.
//! * Sizes: a listing, a text and bytes bigger than a line cross as downloads (`Rpc::call` spools them); bytes travel as base64 text.

use std::sync::Arc;

use iyakki_core_api::files::{check_change, check_rel, describe, ChangeAsk, FileChange, Files, Listing, NO_FILES};
use iyakki_core_api::portfiles::{FileStat, NO_PORT_FILES};
use iyakki_core_api::hostfacet::NO_HOST_FILES;
use iyakki_core_api::{Core, HfCopy, HfListing, HfMount, HfOnExists, HfPlan, HfStats, HomeFiles, HostFilesCore, PortFiles};
use iyakki_shared::b64::{b64_decode, base64_encode};
use iyakki_shared::gitkeys::AuditFn;
use serde_json::{json, Value};

use crate::served::Served;
use crate::served_ui_state::Link;
use crate::{de, ser, Obj, Registry, Rpc};

// ---------------------------------------------------------------------------------------------------------------- the core's end

/// The core's file browser as the object `CoreFiles`; `audit` gets a line for each question and answer about a change.
pub fn serve_core_files(core: Arc<dyn Core>, audit: AuditFn) -> Obj {
    Obj::Served(Arc::new(FilesObj { core, audit }))
}

struct FilesObj {
    core: Arc<dyn Core>,
    audit: AuditFn,
}

impl Served for FilesObj {
    fn iface(&self) -> &'static str {
        "CoreFiles"
    }
    fn serve(&self, _reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let f = self.core.files();
        match method {
            "list" => de::<(String, String)>(a).and_then(|(user, dir)| ser(&check_rel(&dir).and_then(|_| f.list(&user, &dir)))),
            "read_text" => de::<(String, String, usize)>(a).and_then(|(user, path, max)| ser(&check_rel(&path).and_then(|_| f.read_text(&user, &path, max)))),
            "read_bytes" => de::<(String, String, usize)>(a).and_then(|(user, path, max)| ser(&check_rel(&path).and_then(|_| f.read_bytes(&user, &path, max)).map(|b| base64_encode(&b)))),
            "change" => de::<(String, FileChange)>(a).and_then(|(user, change)| {
                let r = check_change(&change).and_then(|_| f.change(&user, &change));
                (self.audit)("files.change.asked", &format!("{user} {} via the UI program: {}", describe(&change), if r.is_ok() { "waiting" } else { "refused" }));
                ser(&r)
            }),
            "decide" => de::<(String, String, bool)>(a).and_then(|(user, call, approve)| {
                let r = f.decide(&user, &call, approve);
                (self.audit)("files.change.answered", &format!("{user} {call} {} via the UI program: {}", if approve { "yes" } else { "no" }, if r.is_ok() { "done" } else { "refused" }));
                ser(&r)
            }),
            // F-SDK-9904: an SDK app's files. The app is named in each call; the core keeps its own folder and its permission for the home, asks the person and audits by names.
            "app_list" => de::<(String, String, String)>(a).and_then(|(user, app, dir)| ser(&check_rel(&dir).and_then(|_| f.app_list(&user, &app, &dir)))),
            "app_read_text" => de::<(String, String, String, usize)>(a).and_then(|(user, app, path, max)| ser(&check_rel(&path).and_then(|_| f.app_read_text(&user, &app, &path, max)))),
            "app_files_state" => de::<(String, String)>(a).and_then(|(user, app)| ser(&f.app_files_state(&user, &app))),
            "app_change" => de::<(String, String, FileChange)>(a).and_then(|(user, app, change)| {
                let r = check_change(&change).and_then(|_| f.app_change(&user, &app, &change));
                (self.audit)("app.files.asked", &format!("{user} {app}: {} via the UI program: {}", describe(&change), if r.is_ok() { "waiting" } else { "refused" }));
                ser(&r)
            }),
            "app_home_ask" => de::<(String, String, String)>(a).and_then(|(user, app, folder)| {
                let r = check_rel(&folder).and_then(|_| f.app_home_ask(&user, &app, &folder));
                (self.audit)("app.files.asked", &format!("{user} {app} asks for {} via the UI program: {}", if folder.is_empty() { "all the files".to_string() } else { format!("the folder {folder}") }, if r.is_ok() { "waiting" } else { "refused" }));
                ser(&r)
            }),
            "app_decide" => de::<(String, String, String, bool)>(a).and_then(|(user, app, call, approve)| {
                let r = f.app_decide(&user, &app, &call, approve);
                (self.audit)("app.files.answered", &format!("{user} {app} {call} {} via the UI program: {}", if approve { "yes" } else { "no" }, if r.is_ok() { "done" } else { "refused" }));
                ser(&r)
            }),
            // F-SDK-9965: the picked-file door. The shell's chooser grants after the person's choice; the app takes once. The path is in the core and never goes back out; the audit names the app and the file.
            "pick_grant" => de::<(String, String, String)>(a).and_then(|(user, app, path)| {
                let r = f.pick_grant(&user, &app, &path);
                if r.is_err() {
                    (self.audit)("pick.refused", &format!("{user} {app} via the UI program"));
                }
                ser(&r)
            }),
            "pick_info" => de::<(String, String)>(a).and_then(|(user, app)| ser(&f.pick_info(&user, &app))),
            "pick_take_text" => de::<(String, String, usize)>(a).and_then(|(user, app, max)| ser(&f.pick_take_text(&user, &app, max))),
            "pick_take_bytes" => de::<(String, String, usize)>(a).and_then(|(user, app, max)| ser(&f.pick_take_bytes(&user, &app, max).map(|p| (p.name, base64_encode(&p.bytes))))),
            // F-SDK-9966: the network share of one folder. Argument 0 is the signed-in person (held by the connection); the core names the folder and the address in its own audit lines.
            "net_share_ask" => de::<(String, String, iyakki_core_api::files::NetShareRequest)>(a).and_then(|(user, app, req)| ser(&f.net_share_ask(&user, &app, &req))),
            "net_share_answer" => de::<(String, String, bool)>(a).and_then(|(user, call, approve)| ser(&f.net_share_answer(&user, &call, approve))),
            "net_share_list" => de::<(String,)>(a).and_then(|(user,)| ser(&f.net_share_list(&user))),
            "net_share_stop" => de::<(String, String)>(a).and_then(|(user, id)| ser(&f.net_share_stop(&user, &id))),
            // F-SDK-9910: the cloud drive door. Argument 0 is the signed-in person (held by the connection); the core checks the request again and writes its own audit lines (names only).
            "cloud_drive" => de::<(String, String, iyakki_core_api::clouddrive::DriveReq)>(a).and_then(|(user, app, req)| ser(&f.cloud_drive(&user, &app, &req))),
            // F-SDK-9580: the object storage door. Argument 0 is the signed-in person; the core checks the request again and writes its own audit lines (labels, keys and sizes only, never a key of the person).
            "object_store" => de::<(String, String, iyakki_core_api::objectdoor::ObjectReq)>(a).and_then(|(user, app, req)| ser(&f.object_store(&user, &app, &req))),
            // F-SDK-9900: the host door of the window's own computer. Argument 0 is the signed-in person; the core checks the request again and writes its own audit lines (names and sizes only).
            "host_door" => de::<(String, String, iyakki_core_api::hostdoor::DoorReq)>(a).and_then(|(user, app, req)| ser(&f.host_door(&user, &app, &req))),
            // F-SDK-9571: the app-data rows (reads only). Argument 0 is the signed-in person; the word and the row count are checked again before the core is asked.
            "app_data_usage" => de::<(String,)>(a).and_then(|(user,)| ser(&f.app_data_usage(&user))),
            "app_data_view" => de::<(String, String, usize)>(a).and_then(|(user, word, max)| ser(&iyakki_core_api::files::check_app_data_view(&word, max).and_then(|_| f.app_data_view(&user, &word, max)))),
            other => Err(format!("CoreFiles has no call {other}")),
        }
    }
}

/// The core's Markdown list of the home as the object `CoreHomeFiles`.
pub fn serve_core_home_files(core: Arc<dyn Core>) -> Obj {
    Obj::Served(Arc::new(HomeObj { core }))
}

struct HomeObj {
    core: Arc<dyn Core>,
}

impl Served for HomeObj {
    fn iface(&self) -> &'static str {
        "CoreHomeFiles"
    }
    fn serve(&self, _reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let h = self.core.home_files();
        match method {
            "list_markdown" => de::<(String,)>(a).and_then(|(user,)| ser(&h.list_markdown(&user))),
            "read_markdown" => de::<(String, String)>(a).and_then(|(user, name)| ser(&check_rel(&name).and_then(|_| h.read_markdown(&user, &name)))),
            other => Err(format!("CoreHomeFiles has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the UI's end

/// `Files` over the connection. A core that does not answer has no file browser (the trait's own sentence).
pub struct RemoteFiles(Link);

/// The UI's end of a served `CoreFiles`.
pub fn remote_files_facet(rpc: &Rpc, obj: u64) -> Arc<RemoteFiles> {
    Arc::new(RemoteFiles(Link { rpc: rpc.clone(), obj }))
}

impl RemoteFiles {
    fn ask<T: serde::de::DeserializeOwned>(&self, m: &str, args: Value) -> Result<T, String> {
        self.0.ask::<Result<T, String>>("CoreFiles", m, args)?
    }
}

impl Files for RemoteFiles {
    fn list(&self, user: &str, dir: &str) -> Result<Listing, String> {
        self.ask("list", json!([user, dir]))
    }
    fn read_text(&self, user: &str, path: &str, max: usize) -> Result<String, String> {
        self.ask("read_text", json!([user, path, max]))
    }
    fn read_bytes(&self, user: &str, path: &str, max: usize) -> Result<Vec<u8>, String> {
        let text: String = self.ask("read_bytes", json!([user, path, max]))?;
        b64_decode(&text).ok_or_else(|| "the core sent bytes that are not valid base64".to_string())
    }
    /// The change is done by `decide` in the core; this end holds no book and cannot do one.
    fn apply(&self, _user: &str, _change: &FileChange) -> Result<String, String> {
        Err(NO_FILES.into())
    }
    fn change(&self, user: &str, change: &FileChange) -> Result<ChangeAsk, String> {
        check_change(change)?;
        self.ask("change", json!([user, change]))
    }
    fn decide(&self, user: &str, call: &str, approve: bool) -> Result<String, String> {
        self.ask("decide", json!([user, call, approve]))
    }
    fn app_list(&self, user: &str, app: &str, dir: &str) -> Result<Listing, String> {
        self.ask("app_list", json!([user, app, dir]))
    }
    fn app_read_text(&self, user: &str, app: &str, path: &str, max: usize) -> Result<String, String> {
        self.ask("app_read_text", json!([user, app, path, max]))
    }
    fn app_change(&self, user: &str, app: &str, change: &FileChange) -> Result<ChangeAsk, String> {
        check_change(change)?;
        self.ask("app_change", json!([user, app, change]))
    }
    fn app_decide(&self, user: &str, app: &str, call: &str, approve: bool) -> Result<String, String> {
        self.ask("app_decide", json!([user, app, call, approve]))
    }
    fn app_files_state(&self, user: &str, app: &str) -> Result<iyakki_core_api::files::AppFilesState, String> {
        self.ask("app_files_state", json!([user, app]))
    }
    fn app_home_ask(&self, user: &str, app: &str, folder: &str) -> Result<ChangeAsk, String> {
        self.ask("app_home_ask", json!([user, app, folder]))
    }
    fn cloud_drive(&self, user: &str, app: &str, req: &iyakki_core_api::clouddrive::DriveReq) -> Result<iyakki_core_api::clouddrive::DriveReply, String> {
        iyakki_core_api::clouddrive::check_drive_req(req)?;
        self.ask("cloud_drive", json!([user, app, req]))
    }
    fn object_store(&self, user: &str, app: &str, req: &iyakki_core_api::objectdoor::ObjectReq) -> Result<iyakki_core_api::objectdoor::ObjectReply, String> {
        iyakki_core_api::objectdoor::check_object_req(req)?;
        self.ask("object_store", json!([user, app, req]))
    }
    fn host_door(&self, user: &str, app: &str, req: &iyakki_core_api::hostdoor::DoorReq) -> Result<iyakki_core_api::hostdoor::DoorReply, String> {
        iyakki_core_api::hostdoor::check_door_req(req)?;
        self.ask("host_door", json!([user, app, req]))
    }
    fn app_data_usage(&self, user: &str) -> Result<Vec<iyakki_core_api::files::AppDataUsage>, String> {
        self.ask("app_data_usage", json!([user]))
    }
    fn app_data_view(&self, user: &str, word: &str, max: usize) -> Result<(Vec<iyakki_core_api::files::AppDataRow>, usize), String> {
        iyakki_core_api::files::check_app_data_view(word, max)?;
        self.ask("app_data_view", json!([user, word, max]))
    }
    fn net_share_ask(&self, user: &str, app: &str, req: &iyakki_core_api::files::NetShareRequest) -> Result<iyakki_core_api::files::NetShareAsk, String> {
        iyakki_core_api::files::check_net_share(req)?;
        self.ask("net_share_ask", json!([user, app, req]))
    }
    fn net_share_answer(&self, user: &str, call: &str, approve: bool) -> Result<Option<iyakki_core_api::files::NetShareInfo>, String> {
        self.ask("net_share_answer", json!([user, call, approve]))
    }
    fn net_share_list(&self, user: &str) -> Result<Vec<iyakki_core_api::files::NetShareInfo>, String> {
        self.ask("net_share_list", json!([user]))
    }
    fn net_share_stop(&self, user: &str, id: &str) -> Result<String, String> {
        self.ask("net_share_stop", json!([user, id]))
    }
    fn pick_grant(&self, user: &str, app: &str, path: &str) -> Result<iyakki_core_api::files::PickedInfo, String> {
        check_rel(path)?;
        self.ask("pick_grant", json!([user, app, path]))
    }
    fn pick_info(&self, user: &str, app: &str) -> Result<Option<iyakki_core_api::files::PickedInfo>, String> {
        self.ask("pick_info", json!([user, app]))
    }
    fn pick_take_text(&self, user: &str, app: &str, max: usize) -> Result<iyakki_core_api::files::PickedText, String> {
        self.ask("pick_take_text", json!([user, app, max]))
    }
    fn pick_take_bytes(&self, user: &str, app: &str, max: usize) -> Result<iyakki_core_api::files::PickedBytes, String> {
        let (name, text): (String, String) = self.ask("pick_take_bytes", json!([user, app, max]))?;
        let bytes = b64_decode(&text).ok_or_else(|| "the core sent bytes that are not valid base64".to_string())?;
        Ok(iyakki_core_api::files::PickedBytes { name, bytes })
    }
}

/// `HomeFiles` over the connection.
pub struct RemoteHomeFiles(Link);

/// The UI's end of a served `CoreHomeFiles`.
pub fn remote_home_files(rpc: &Rpc, obj: u64) -> Arc<RemoteHomeFiles> {
    Arc::new(RemoteHomeFiles(Link { rpc: rpc.clone(), obj }))
}

impl HomeFiles for RemoteHomeFiles {
    fn list_markdown(&self, user: &str) -> Vec<String> {
        self.0.ask::<Vec<String>>("CoreHomeFiles", "list_markdown", json!([user])).unwrap_or_default()
    }
    fn read_markdown(&self, user: &str, name: &str) -> Result<String, String> {
        self.0.ask::<Result<String, String>>("CoreHomeFiles", "read_markdown", json!([user, name]))?
    }
}

// ---------------------------------------------------------------------------------------------------------------- the ports' files

/// The core's files for the ports of SDK apps as the object `CorePortFiles` (F-SDK-1300); `audit` gets a line for each refusal (the core's own
/// implementation writes the line of each read, removal and change).
pub fn serve_core_port_files(core: Arc<dyn Core>, audit: AuditFn) -> Obj {
    Obj::Served(Arc::new(PortFilesObj { core, audit }))
}

struct PortFilesObj {
    core: Arc<dyn Core>,
    audit: AuditFn,
}

impl PortFilesObj {
    /// The answer on the wire; a refusal is also a line of the audit log by names (who, the call, the last name of the path), never a text.
    fn answer<T: serde::Serialize>(&self, user: &str, what: &str, name: &str, r: Result<T, String>) -> Result<Value, String> {
        if r.is_err() {
            (self.audit)("files.port.refused", &format!("{user} {what} {} via the UI program", name.rsplit('/').next().unwrap_or(name)));
        }
        ser(&r)
    }
}

impl Served for PortFilesObj {
    fn iface(&self) -> &'static str {
        "CorePortFiles"
    }
    /// Who: argument 0 is the account, held to the one signed in (`served_auth::RULES`). The person's file rules are the core's (the implementation
    /// reads the account's policy from the accounts); a base folder or a path is only a name the core resolves itself. Bytes travel as base64 text.
    fn serve(&self, _reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let f = self.core.port_files();
        match method {
            "stat" => de::<(String, String)>(a).and_then(|(user, path)| self.answer(&user, "stat", &path, f.stat(&user, &path))),
            "read" => de::<(String, String, u64)>(a).and_then(|(user, path, max)| self.answer(&user, "read", &path, f.read(&user, &path, max).map(|b| base64_encode(&b)))),
            "list_ext" => de::<(String, String, String, usize)>(a).and_then(|(user, dir, ext, max)| self.answer(&user, "list", &dir, f.list_ext(&user, &dir, &ext, max))),
            "list_dirs" => de::<(String, String, usize)>(a).and_then(|(user, dir, max)| self.answer(&user, "list", &dir, f.list_dirs(&user, &dir, max))),
            "remove_inside" => de::<(String, String, String)>(a).and_then(|(user, base, rel)| self.answer(&user, "remove", &rel, f.remove_inside(&user, &base, &rel))),
            "write_copy_beside" => de::<(String, String, String, String)>(a).and_then(|(user, path, tag, b64)| {
                let bytes = b64_decode(&b64).ok_or_else(|| "the bytes are not valid base64".to_string())?;
                self.answer(&user, "write copy", &path, f.write_copy_beside(&user, &path, &tag, &bytes))
            }),
            "config_get" => de::<(String, String)>(a).and_then(|(user, name)| self.answer(&user, "config read", &name, f.config_get(&user, &name))),
            "config_set" => de::<(String, String, String)>(a).and_then(|(user, name, text)| self.answer(&user, "config write", &name, f.config_set(&user, &name, &text))),
            other => Err(format!("CorePortFiles has no call {other}")),
        }
    }
}

/// `PortFiles` over the connection. A core that does not answer serves no files (the trait's own sentence).
pub struct RemotePortFiles(Link);

/// The UI's end of a served `CorePortFiles`.
pub fn remote_port_files(rpc: &Rpc, obj: u64) -> Arc<RemotePortFiles> {
    Arc::new(RemotePortFiles(Link { rpc: rpc.clone(), obj }))
}

impl RemotePortFiles {
    fn ask<T: serde::de::DeserializeOwned>(&self, m: &str, args: Value) -> Result<T, String> {
        self.0.ask::<Result<T, String>>("CorePortFiles", m, args).map_err(|e| if e.is_empty() { NO_PORT_FILES.to_string() } else { e })?
    }
}

impl PortFiles for RemotePortFiles {
    fn stat(&self, user: &str, path: &str) -> Result<FileStat, String> {
        self.ask("stat", json!([user, path]))
    }
    fn read(&self, user: &str, path: &str, max: u64) -> Result<Vec<u8>, String> {
        let text: String = self.ask("read", json!([user, path, max]))?;
        b64_decode(&text).ok_or_else(|| "the core sent bytes that are not valid base64".to_string())
    }
    fn list_ext(&self, user: &str, dir: &str, ext: &str, max: usize) -> Result<Vec<(String, String)>, String> {
        self.ask("list_ext", json!([user, dir, ext, max]))
    }
    fn list_dirs(&self, user: &str, dir: &str, max: usize) -> Result<Vec<(String, String)>, String> {
        self.ask("list_dirs", json!([user, dir, max]))
    }
    fn remove_inside(&self, user: &str, base: &str, rel: &str) -> Result<(), String> {
        self.ask("remove_inside", json!([user, base, rel]))
    }
    fn write_copy_beside(&self, user: &str, path: &str, tag: &str, bytes: &[u8]) -> Result<String, String> {
        self.ask("write_copy_beside", json!([user, path, tag, base64_encode(bytes)]))
    }
    fn config_get(&self, user: &str, name: &str) -> Result<String, String> {
        self.ask("config_get", json!([user, name]))
    }
    fn config_set(&self, user: &str, name: &str, text: &str) -> Result<(), String> {
        self.ask("config_set", json!([user, name, text]))
    }
}

// ---------------------------------------------------------------------------------------------------------------- the host files (F-SDK-1460)

/// The core's host files for the Host files app as the object `CoreHostFiles`; `audit` gets a line for each refusal (the core's own implementation
/// writes the line of each consent, share, import and export).
pub fn serve_core_host_files(core: Arc<dyn Core>, audit: AuditFn) -> Obj {
    Obj::Served(Arc::new(HostFilesObj { core, audit }))
}

struct HostFilesObj {
    core: Arc<dyn Core>,
    audit: AuditFn,
}

impl HostFilesObj {
    /// The answer on the wire; a refusal is also a line of the audit log by names (who, the call, the last name of the path).
    fn answer<T: serde::Serialize>(&self, user: &str, what: &str, name: &str, r: Result<T, String>) -> Result<Value, String> {
        if r.is_err() {
            (self.audit)("host.refused", &format!("{user} {what} {} via the UI program", name.rsplit('/').next().unwrap_or(name)));
        }
        ser(&r)
    }
}

impl Served for HostFilesObj {
    fn iface(&self) -> &'static str {
        "CoreHostFiles"
    }
    /// Who: argument 0 is the account, held to the one signed in (`served_auth::RULES`). Every path is only a name the core resolves itself,
    /// inside the host home; the destination of an import is the person's own `Uploads` folder, which the core names.
    fn serve(&self, _reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let f = self.core.host_files();
        match method {
            "availability" => de::<(String,)>(a).and_then(|(u,)| ser(&f.availability(&u))),
            "consented" => de::<(String,)>(a).and_then(|(u,)| ser(&f.consented(&u))),
            "consent" => de::<(String,)>(a).and_then(|(u,)| self.answer(&u, "consent", "", f.consent(&u))),
            "home" => de::<(String,)>(a).and_then(|(u,)| ser(&f.home(&u))),
            "dest_label" => de::<(String,)>(a).and_then(|(u,)| ser(&f.dest_label(&u))),
            "mounts" => de::<(String,)>(a).and_then(|(u,)| ser(&f.mounts(&u))),
            "listing" => de::<(String, String)>(a).and_then(|(u, d)| self.answer(&u, "list", &d, f.listing(&u, &d))),
            "is_dir" => de::<(String, String)>(a).and_then(|(u, p)| ser(&f.is_dir(&u, &p))),
            "resolve" => de::<(String, String)>(a).and_then(|(u, p)| ser(&f.resolve(&u, &p))),
            "stats_start" => de::<(String, String)>(a).and_then(|(u, d)| self.answer(&u, "count", &d, f.stats_start(&u, &d))),
            "stats_poll" => de::<(String,)>(a).and_then(|(u,)| ser(&f.stats_poll(&u))),
            "remembered" => de::<(String, String)>(a).and_then(|(u, p)| ser(&f.remembered(&u, &p))),
            "remember" => de::<(String, String, bool)>(a).and_then(|(u, p, l)| self.answer(&u, "remember", &p, f.remember(&u, &p, l))),
            "link" => de::<(String, String)>(a).and_then(|(u, p)| self.answer(&u, "share", &p, f.link(&u, &p))),
            "set_write" => de::<(String, String, bool)>(a).and_then(|(u, n, on)| self.answer(&u, "share mode", &n, f.set_write(&u, &n, on))),
            "unlink" => de::<(String, String)>(a).and_then(|(u, n)| self.answer(&u, "unshare", &n, f.unlink(&u, &n))),
            "plan" => de::<(String, Vec<String>)>(a).and_then(|(u, p)| ser(&f.plan(&u, &p))),
            "copy_start" => de::<(String, Vec<String>, HfOnExists, Option<String>)>(a).and_then(|(u, p, on, t)| self.answer(&u, "copy", p.first().map_or("", |s| s.as_str()), f.copy_start(&u, &p, on, t))),
            // F-SDK-2701: the same into a folder of the person's own files (relative; the core checks it again)
            "plan_into" => de::<(String, Vec<String>, String)>(a).and_then(|(u, p, i)| ser(&f.plan_into(&u, &p, &i))),
            "copy_start_into" => de::<(String, Vec<String>, String, HfOnExists, Option<String>)>(a).and_then(|(u, p, i, on, t)| self.answer(&u, "copy", p.first().map_or("", |s| s.as_str()), f.copy_start_into(&u, &p, &i, on, t))),
            "copy_poll" => de::<(String,)>(a).and_then(|(u,)| ser(&f.copy_poll(&u))),
            "export" => de::<(String, String, String, String)>(a).and_then(|(u, d, n, s)| self.answer(&u, "export", &n, f.export(&u, &d, &n, &s))),
            "stage_bytes" => de::<(String, String, String)>(a).and_then(|(u, n, b)| {
                let bytes = b64_decode(&b).ok_or_else(|| "the bytes are not valid base64".to_string())?;
                self.answer(&u, "stage", &n, f.stage_bytes(&u, &n, &bytes))
            }),
            other => Err(format!("CoreHostFiles has no call {other}")),
        }
    }
}

/// `HostFilesCore` over the connection. A core that does not answer serves no host files (the trait's own sentence).
pub struct RemoteHostFiles(Link);

/// The UI's end of a served `CoreHostFiles`.
pub fn remote_host_files(rpc: &Rpc, obj: u64) -> Arc<RemoteHostFiles> {
    Arc::new(RemoteHostFiles(Link { rpc: rpc.clone(), obj }))
}

impl RemoteHostFiles {
    fn ask<T: serde::de::DeserializeOwned>(&self, m: &str, args: Value) -> Result<T, String> {
        self.0.ask::<Result<T, String>>("CoreHostFiles", m, args).map_err(|e| if e.is_empty() { NO_HOST_FILES.to_string() } else { e })?
    }
    fn get<T: serde::de::DeserializeOwned + Default>(&self, m: &str, args: Value) -> T {
        self.0.ask::<T>("CoreHostFiles", m, args).unwrap_or_default()
    }
}

impl HostFilesCore for RemoteHostFiles {
    fn availability(&self, user: &str) -> Result<(), String> {
        self.ask("availability", json!([user]))
    }
    fn consented(&self, user: &str) -> bool {
        self.get("consented", json!([user]))
    }
    fn consent(&self, user: &str) -> Result<(), String> {
        self.ask("consent", json!([user]))
    }
    fn home(&self, user: &str) -> Option<String> {
        self.get("home", json!([user]))
    }
    fn dest_label(&self, user: &str) -> String {
        self.get("dest_label", json!([user]))
    }
    fn mounts(&self, user: &str) -> Vec<HfMount> {
        self.get("mounts", json!([user]))
    }
    fn listing(&self, user: &str, dir: &str) -> Result<HfListing, String> {
        self.ask("listing", json!([user, dir]))
    }
    fn is_dir(&self, user: &str, path: &str) -> bool {
        self.get("is_dir", json!([user, path]))
    }
    fn resolve(&self, user: &str, path: &str) -> Option<String> {
        self.get("resolve", json!([user, path]))
    }
    fn stats_start(&self, user: &str, dir: &str) -> Result<(), String> {
        self.ask("stats_start", json!([user, dir]))
    }
    fn stats_poll(&self, user: &str) -> Option<HfStats> {
        self.get("stats_poll", json!([user]))
    }
    fn remembered(&self, user: &str, folder: &str) -> Option<bool> {
        self.get("remembered", json!([user, folder]))
    }
    fn remember(&self, user: &str, folder: &str, link: bool) -> Result<(), String> {
        self.ask("remember", json!([user, folder, link]))
    }
    fn link(&self, user: &str, folder: &str) -> Result<HfMount, String> {
        self.ask("link", json!([user, folder]))
    }
    fn set_write(&self, user: &str, name: &str, on: bool) -> Result<(), String> {
        self.ask("set_write", json!([user, name, on]))
    }
    fn unlink(&self, user: &str, name: &str) -> Result<(), String> {
        self.ask("unlink", json!([user, name]))
    }
    fn plan(&self, user: &str, paths: &[String]) -> HfPlan {
        self.0.ask::<HfPlan>("CoreHostFiles", "plan", json!([user, paths])).unwrap_or_else(|e| HfPlan { refused: vec![if e.is_empty() { NO_HOST_FILES.to_string() } else { e }], ..HfPlan::default() })
    }
    fn copy_start(&self, user: &str, paths: &[String], on: HfOnExists, then_unlink: Option<String>) -> Result<(), String> {
        self.ask("copy_start", json!([user, paths, on, then_unlink]))
    }
    fn plan_into(&self, user: &str, paths: &[String], into: &str) -> HfPlan {
        self.0.ask::<HfPlan>("CoreHostFiles", "plan_into", json!([user, paths, into])).unwrap_or_else(|e| HfPlan { refused: vec![if e.is_empty() { NO_HOST_FILES.to_string() } else { e }], ..HfPlan::default() })
    }
    fn copy_start_into(&self, user: &str, paths: &[String], into: &str, on: HfOnExists, then_unlink: Option<String>) -> Result<(), String> {
        self.ask("copy_start_into", json!([user, paths, into, on, then_unlink]))
    }
    fn copy_poll(&self, user: &str) -> HfCopy {
        self.0.ask::<HfCopy>("CoreHostFiles", "copy_poll", json!([user])).unwrap_or(HfCopy::Idle)
    }
    fn export(&self, user: &str, dir: &str, name: &str, src: &str) -> Result<String, String> {
        self.ask("export", json!([user, dir, name, src]))
    }
    fn stage_bytes(&self, user: &str, name: &str, bytes: &[u8]) -> Result<String, String> {
        self.ask("stage_bytes", json!([user, name, base64_encode(bytes)]))
    }
}
