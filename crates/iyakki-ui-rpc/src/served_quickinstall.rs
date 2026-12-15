//! Quick install and the coding agents' installs over the UI socket (F-SDK-7400, KI-1098). The Store's Setup page and the shell call the installer
//! through the core's `B0Services` object (the program's `services.b0()`), and the Settings > Agents page through the core's `CliApi`. Before this file
//! the generated proxy sent every argument the screen had, and the calls it did not send (`qi_start`, which takes a closure) fell to the trait's
//! default ("unavailable: this core does not install"). The generated proxy is now told (`dist/split/rpc-manual.txt`) to call the functions below.
//!
//! The rules, kept in this one file:
//! * Who: every call acts for the account signed in on the connection. Nobody signed in is refused. A person sees only their own install jobs
//!   (`qi_install_jobs` lists the account of the connection, whatever the screen names).
//! * Administrators: every install, removal, the GPU test prompt and the firmware jobs need the administrator rule of the page (`manage_settings`,
//!   read from the core's accounts by `Registry::admin_of`). Reading the list, the presence of an item, the plan of a removal and the upgrade check
//!   need only a signed-in person.
//! * What the screen names: an item by its word (`Item::parse`; an unknown word is refused in words) and yes/no choices. The screen never names a
//!   program, an argument, an environment, a working folder, a firmware folder, a disk image, a cable interface or a path. The client functions send
//!   none of them, and the server refuses a folder, image or cable choice in words even when a raw call carries one.
//! * The launch is the core's own: `own_launch` names this process (`iyakki`, `current_exe` of the core) on the core's data folder. The composition root
//!   may name another program (a test's fake installer) through `CoreSide::quick_program`; a call never does.
//! * The `present` closure is the core's: it asks the core's own presence for each item.
//! * Licences: the core's start functions refuse a firmware pack or the hardware firmware whose licence is not accepted (`fwpack::accepted`); nothing
//!   here accepts a licence for the screen.
//! * The coding agents' tools (install, remove, roll back) need an administrator with a full terminal, the rule the page shows; the core checks it.
//! * Audit: `quickinstall.start`, `quickinstall.refused`, `quickinstall.cli-install`, `-remove`, `-rollback`, with the account and the item word only (never a path, a URL or a token).
//! * Progress of a removal: the progress text is a shared string of the program and cannot cross the socket; the core runs the removal with no progress
//!   sink, and the page shows the line the removal returns at its end.

// the names `s_<Trait>_<fn>` and `c_<Trait>_<fn>` are the generator's (dist/split/gen_rpc.py), not Rust's snake case
#![allow(non_snake_case)]

use std::path::Path;
use std::sync::Arc;

use iyakki_agent_api::facets_b5::CliApi;
use iyakki_agent_api::B0Services;
use iyakki_shared::jobs::Job;
use iyakki_shared::macfw::Source;
use iyakki_shared::quickinstall::{Facts, HwFirmwareOpts, Item, Latest, Launch, Presence};
use iyakki_shared::quickinstall_uninstall::{Opts, Plan};
use serde_json::{json, Value};

use crate::served::NOT_SERVED;
use crate::{de, ser, Lost, RemoteB0Services, RemoteCliApi, Registry};

const IFACE: &str = "B0Services";
const IFACE_CLI: &str = "CliApi";
/// The licence groups a person may include in the hardware firmware over the screen: the groups of the firmware the core knows.
pub(crate) const LICENCE_GROUPS: [&str; 1] = ["nvidia"];
/// What a refusal of a folder, image or cable choice says.
const NO_PATH: &str = "That cannot be chosen over the screen yet: the files come from the vendor's download or from the store's own steps, not from a folder, an image or a cable named here.";
const NOT_TOOLS_ADMIN: &str = "Only administrators with a full terminal can install or remove tools.";
const NOT_ADMIN: &str = "Only an administrator can install software for the whole machine. Ask an administrator.";

// ---------------------------------------------------------------------------------------------------------------- the core's end

/// The account the connection is signed in as; nobody signed in is refused.
pub(crate) fn acting(reg: &Registry<'_>) -> Result<String, String> {
    reg.host.acting(reg.conn).ok_or_else(|| format!("{NOT_SERVED}: nobody is signed in on this connection: sign in first"))
}

/// The administrator rule of the page, read from the core's accounts.
pub(crate) fn administrator(reg: &Registry<'_>, me: &str) -> Result<(), String> {
    if reg.admin_of(me)? {
        Ok(())
    } else {
        Err(NOT_ADMIN.into())
    }
}

/// The rule of the coding agents' tools, the one the page shows ("Only administrators with a full terminal can install or remove tools"):
/// `manage_settings` and the full terminal, read from the core's accounts. The screen's own check is not trusted.
fn tools_administrator(reg: &Registry<'_>, me: &str) -> Result<(), String> {
    let p = reg.policy_of(me)?;
    if p.manage_settings && p.cli == iyakki_sec::policy::CliLevel::Full {
        Ok(())
    } else {
        Err(NOT_TOOLS_ADMIN.into())
    }
}

/// The item the screen named, by its word; a word that is no item of the list is refused in words.
fn item_named(word: &str) -> Result<Item, String> {
    Item::parse(word).ok_or_else(|| "that is not an install item this core knows".to_string())
}

/// The core's own launch: this process (the core is `iyakki`) on the core's data folder. The composition root may name another program (tests only).
fn own_launch(reg: &Registry<'_>) -> Result<Launch, String> {
    let side = reg.side();
    let data = side.data_dir.ok_or_else(|| "this core does not say where its data folder is".to_string())?;
    let exe = match side.quick_program {
        Some(p) => p,
        None => std::env::current_exe().map_err(|e| format!("cannot find this program: {e}"))?,
    };
    Ok(Launch { exe, data })
}

/// One audit line: the event, the account and the names; never a path, an address or a token.
fn audit(reg: &Registry<'_>, call: &str, me: &str, what: &str) {
    if let Some(f) = reg.side().audit {
        f(&format!("quickinstall.{call}"), &format!("{me} via the UI program: {what}"));
    }
}

fn outcome(ok: bool) -> &'static str {
    if ok {
        "start"
    } else {
        "refused"
    }
}

pub(crate) fn s_B0Services_qi_presence(t: &Arc<dyn B0Services>, reg: &Registry<'_>, a: Value) -> Result<Value, String> {
    acting(reg)?;
    let (word,): (String,) = de(a)?;
    ser(&t.qi_presence(item_named(&word)?))
}

pub(crate) fn s_B0Services_qi_install_jobs(t: &Arc<dyn B0Services>, reg: &Registry<'_>, _a: Value) -> Result<Value, String> {
    let me = acting(reg)?;
    ser(&t.qi_install_jobs(&me))
}

pub(crate) fn s_B0Services_qi_start(t: &Arc<dyn B0Services>, reg: &Registry<'_>, a: Value) -> Result<Value, String> {
    let me = acting(reg)?;
    administrator(reg, &me)?;
    let (word,): (String,) = de(a)?;
    let item = item_named(&word)?;
    let launch = own_launch(reg)?;
    let r = t.qi_start(&me, item, &|i| t.qi_presence(i).present(), &launch);
    audit(reg, outcome(r.is_ok()), &me, item.id());
    ser(&r)
}

pub(crate) fn s_B0Services_qi_start_firmware_pack(t: &Arc<dyn B0Services>, reg: &Registry<'_>, a: Value) -> Result<Value, String> {
    let me = acting(reg)?;
    administrator(reg, &me)?;
    let (word, folder): (String, bool) = de(a)?;
    let item = item_named(&word)?;
    if folder {
        return Err(NO_PATH.into());
    }
    let launch = own_launch(reg)?;
    let r = t.qi_start_firmware_pack(&me, item, None, &launch);
    audit(reg, outcome(r.is_ok()), &me, item.id());
    ser(&r)
}

pub(crate) fn s_B0Services_qi_check_upgrades(t: &Arc<dyn B0Services>, reg: &Registry<'_>, _a: Value) -> Result<Value, String> {
    acting(reg)?;
    ser(&t.qi_check_upgrades())
}

pub(crate) fn s_B0Services_qi_gather_facts(t: &Arc<dyn B0Services>, reg: &Registry<'_>, _a: Value) -> Result<Value, String> {
    acting(reg)?;
    ser(&t.qi_gather_facts())
}

pub(crate) fn s_B0Services_qi_service_requests(t: &Arc<dyn B0Services>, reg: &Registry<'_>, _a: Value) -> Result<Value, String> {
    acting(reg)?;
    ser(&t.qi_service_requests())
}

pub(crate) fn s_B0Services_qi_uninstall_plan(t: &Arc<dyn B0Services>, reg: &Registry<'_>, a: Value) -> Result<Value, String> {
    let me = acting(reg)?;
    let (word,): (String,) = de(a)?;
    ser(&t.qi_uninstall_plan(item_named(&word)?, &me))
}

pub(crate) fn s_B0Services_qi_uninstall(t: &Arc<dyn B0Services>, reg: &Registry<'_>, a: Value) -> Result<Value, String> {
    let me = acting(reg)?;
    administrator(reg, &me)?;
    let (word, delete_data, with_dependants): (String, bool, bool) = de(a)?;
    let item = item_named(&word)?;
    let r = t.qi_uninstall(item, &me, Opts { delete_data, with_dependants }, None);
    audit(reg, if r.is_ok() { "remove" } else { "refused" }, &me, item.id());
    ser(&r)
}

pub(crate) fn s_B0Services_qi_start_camera_firmware(t: &Arc<dyn B0Services>, reg: &Registry<'_>, _a: Value) -> Result<Value, String> {
    let me = acting(reg)?;
    administrator(reg, &me)?;
    let launch = own_launch(reg)?;
    let r = t.qi_start_camera_firmware(&me, &launch);
    audit(reg, outcome(r.is_ok()), &me, "camera firmware");
    ser(&r)
}

pub(crate) fn s_B0Services_qi_start_mac_firmware(t: &Arc<dyn B0Services>, reg: &Registry<'_>, a: Value) -> Result<Value, String> {
    let me = acting(reg)?;
    administrator(reg, &me)?;
    let (kind,): (String,) = de(a)?;
    // only Apple's download: a disk image or a folder names a path, and paths do not come over the screen
    if kind != "download" {
        return Err(NO_PATH.into());
    }
    let launch = own_launch(reg)?;
    let r = t.qi_start_mac_firmware(&me, &Source::Download, &launch);
    audit(reg, outcome(r.is_ok()), &me, "mac firmware");
    ser(&r)
}

pub(crate) fn s_B0Services_qi_start_gpu_test(t: &Arc<dyn B0Services>, reg: &Registry<'_>, _a: Value) -> Result<Value, String> {
    let me = acting(reg)?;
    administrator(reg, &me)?;
    let launch = own_launch(reg)?;
    let r = t.qi_start_gpu_test(&me, &launch);
    audit(reg, outcome(r.is_ok()), &me, "gpu test prompt");
    ser(&r)
}

pub(crate) fn s_B0Services_qi_start_hardware_firmware(t: &Arc<dyn B0Services>, reg: &Registry<'_>, a: Value) -> Result<Value, String> {
    let me = acting(reg)?;
    administrator(reg, &me)?;
    let (with, folder, link): (Vec<String>, bool, bool) = de(a)?;
    if folder || link {
        return Err(NO_PATH.into());
    }
    // an unknown group is refused without echoing its name (it came from the screen)
    if with.iter().any(|g| !LICENCE_GROUPS.contains(&g.as_str())) {
        return Err("that is not a licence group this core offers".into());
    }
    let opts = HwFirmwareOpts { from: None, with, link: None };
    let launch = own_launch(reg)?;
    let r = t.qi_start_hardware_firmware(&me, &opts, &launch);
    audit(reg, outcome(r.is_ok()), &me, "hardware firmware");
    ser(&r)
}

pub(crate) fn s_CliApi_install(t: &Arc<dyn CliApi>, reg: &Registry<'_>, a: Value) -> Result<Value, String> {
    let me = acting(reg)?;
    tools_administrator(reg, &me)?;
    let (id,): (String,) = de(a)?;
    let r = t.clone().install(&id, &me);
    audit_tool(reg, "cli-install", &me, &id, r.is_ok());
    ser(&r)
}

/// Install from a file the person already has: the person is the account of the connection and the file must be in its home (the core
/// checks, not the screen). The audit line names the program and the checksum, never the path.
pub(crate) fn s_CliApi_install_from_file(t: &Arc<dyn CliApi>, reg: &Registry<'_>, a: Value) -> Result<Value, String> {
    let me = acting(reg)?;
    tools_administrator(reg, &me)?;
    let (id, path, sha): (String, String, String) = de(a)?;
    let r = t.clone().install_from_file(&id, &path, &sha, &me);
    let word = if !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') { id.as_str() } else { "(not a tool name)" };
    let shown = if sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_hexdigit()) { sha.to_ascii_lowercase() } else { "(not a checksum)".to_string() };
    audit(reg, if r.is_ok() { "cli-install-from-file" } else { "refused" }, &me, &format!("{word} sha256={shown}"));
    ser(&r)
}

pub(crate) fn s_CliApi_remove(t: &Arc<dyn CliApi>, reg: &Registry<'_>, a: Value) -> Result<Value, String> {
    let me = acting(reg)?;
    tools_administrator(reg, &me)?;
    let (id,): (String,) = de(a)?;
    let r = t.remove(&id);
    audit_tool(reg, "cli-remove", &me, &id, r.is_ok());
    ser(&r)
}

pub(crate) fn s_CliApi_rollback(t: &Arc<dyn CliApi>, reg: &Registry<'_>, a: Value) -> Result<Value, String> {
    let me = acting(reg)?;
    tools_administrator(reg, &me)?;
    let (id,): (String,) = de(a)?;
    let r = t.rollback(&id);
    audit_tool(reg, "cli-rollback", &me, &id, r.is_ok());
    ser(&r)
}

/// The audit of a tool change. The word the screen sent is written only when it is a word of the catalogue's alphabet, so a screen cannot put a
/// path or a token into the log through it.
fn audit_tool(reg: &Registry<'_>, call: &str, me: &str, id: &str, ok: bool) {
    let word = if !id.is_empty() && id.len() <= 40 && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') { id } else { "(not a tool name)" };
    audit(reg, if ok { call } else { "refused" }, me, word);
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

// The screen sends the item's word and the yes/no choices; the screen's own `present`, `launch`, `owner`, `user` and path arguments are not sent
// (the core takes its own). The trait's signature is kept so the generated proxy calls these.

pub(crate) fn c_B0Services_qi_presence(s: &RemoteB0Services, item: Item) -> Presence {
    s.rpc.call::<Presence>(IFACE, s.obj, "qi_presence", json!([item.id()])).unwrap_or_else(|e| <Presence as Lost>::lost(&e))
}

pub(crate) fn c_B0Services_qi_install_jobs(s: &RemoteB0Services, _owner: &str) -> Vec<Job> {
    s.rpc.call::<Vec<Job>>(IFACE, s.obj, "qi_install_jobs", json!([])).unwrap_or_else(|e| <Vec<Job> as Lost>::lost(&e))
}

pub(crate) fn c_B0Services_qi_start(s: &RemoteB0Services, _owner: &str, target: Item, _present: &dyn Fn(Item) -> bool, _launch: &Launch) -> Result<Vec<Job>, String> {
    s.rpc.call::<Result<Vec<Job>, String>>(IFACE, s.obj, "qi_start", json!([target.id()])).unwrap_or_else(|e| <Result<Vec<Job>, String> as Lost>::lost(&e))
}

pub(crate) fn c_B0Services_qi_start_firmware_pack(s: &RemoteB0Services, _owner: &str, item: Item, from: Option<&Path>, _launch: &Launch) -> Result<Job, String> {
    s.rpc.call::<Result<Job, String>>(IFACE, s.obj, "qi_start_firmware_pack", json!([item.id(), from.is_some()])).unwrap_or_else(|e| <Result<Job, String> as Lost>::lost(&e))
}

pub(crate) fn c_B0Services_qi_check_upgrades(s: &RemoteB0Services) -> Vec<(Item, Latest)> {
    s.rpc.call::<Vec<(Item, Latest)>>(IFACE, s.obj, "qi_check_upgrades", json!([])).unwrap_or_else(|e| <Vec<(Item, Latest)> as Lost>::lost(&e))
}

pub(crate) fn c_B0Services_qi_gather_facts(s: &RemoteB0Services) -> Facts {
    s.rpc.call::<Facts>(IFACE, s.obj, "qi_gather_facts", json!([])).unwrap_or_else(|e| <Facts as Lost>::lost(&e))
}

pub(crate) fn c_B0Services_qi_service_requests(s: &RemoteB0Services) -> Vec<Result<String, String>> {
    s.rpc.call::<Vec<Result<String, String>>>(IFACE, s.obj, "qi_service_requests", json!([])).unwrap_or_else(|e| <Vec<Result<String, String>> as Lost>::lost(&e))
}

pub(crate) fn c_B0Services_qi_uninstall_plan(s: &RemoteB0Services, item: Item, _user: &str) -> (Plan, Option<String>) {
    s.rpc.call::<(Plan, Option<String>)>(IFACE, s.obj, "qi_uninstall_plan", json!([item.id()])).unwrap_or_else(|e| <(Plan, Option<String>) as Lost>::lost(&e))
}

pub(crate) fn c_B0Services_qi_uninstall(s: &RemoteB0Services, item: Item, _user: &str, opts: Opts, _progress: Option<Arc<std::sync::Mutex<String>>>) -> Result<String, String> {
    s.rpc.call::<Result<String, String>>(IFACE, s.obj, "qi_uninstall", json!([item.id(), opts.delete_data, opts.with_dependants])).unwrap_or_else(|e| <Result<String, String> as Lost>::lost(&e))
}

pub(crate) fn c_B0Services_qi_start_camera_firmware(s: &RemoteB0Services, _owner: &str, _launch: &Launch) -> Result<Job, String> {
    s.rpc.call::<Result<Job, String>>(IFACE, s.obj, "qi_start_camera_firmware", json!([])).unwrap_or_else(|e| <Result<Job, String> as Lost>::lost(&e))
}

pub(crate) fn c_B0Services_qi_start_mac_firmware(s: &RemoteB0Services, _owner: &str, source: &Source, _launch: &Launch) -> Result<Job, String> {
    // only the word of the kind goes; a disk image or a folder is refused by the core in words
    let kind = if matches!(source, Source::Download) { "download" } else { "path" };
    s.rpc.call::<Result<Job, String>>(IFACE, s.obj, "qi_start_mac_firmware", json!([kind])).unwrap_or_else(|e| <Result<Job, String> as Lost>::lost(&e))
}

pub(crate) fn c_B0Services_qi_start_gpu_test(s: &RemoteB0Services, _owner: &str, _launch: &Launch) -> Result<Job, String> {
    s.rpc.call::<Result<Job, String>>(IFACE, s.obj, "qi_start_gpu_test", json!([])).unwrap_or_else(|e| <Result<Job, String> as Lost>::lost(&e))
}

pub(crate) fn c_B0Services_qi_start_hardware_firmware(s: &RemoteB0Services, _owner: &str, opts: &HwFirmwareOpts, _launch: &Launch) -> Result<Job, String> {
    s.rpc.call::<Result<Job, String>>(IFACE, s.obj, "qi_start_hardware_firmware", json!([opts.with, opts.from.is_some(), opts.link.is_some()])).unwrap_or_else(|e| <Result<Job, String> as Lost>::lost(&e))
}

pub(crate) fn c_CliApi_remove(s: &RemoteCliApi, id: &str) -> Result<(), String> {
    s.rpc.call::<Result<(), String>>(IFACE_CLI, s.obj, "remove", json!([id])).unwrap_or_else(|e| <Result<(), String> as Lost>::lost(&e))
}

/// The person is the account of the connection; the screen's name is not sent.
pub(crate) fn c_CliApi_install_from_file(s: Arc<RemoteCliApi>, id: &str, path: &str, sha256: &str, _by: &str) -> Result<String, String> {
    s.rpc.call::<Result<String, String>>(IFACE_CLI, s.obj, "install_from_file", json!([id, path, sha256])).unwrap_or_else(|e| <Result<String, String> as Lost>::lost(&e))
}

pub(crate) fn c_CliApi_rollback(s: &RemoteCliApi, id: &str) -> Result<String, String> {
    s.rpc.call::<Result<String, String>>(IFACE_CLI, s.obj, "rollback", json!([id])).unwrap_or_else(|e| <Result<String, String> as Lost>::lost(&e))
}

/// The coding agents' installs (Settings > Agents, the CLI tile): the person is the account of the connection; the screen's name is not used.
pub(crate) fn c_CliApi_install(s: Arc<RemoteCliApi>, id: &str, _by: &str) -> Result<(), String> {
    s.rpc.call::<Result<(), String>>(IFACE_CLI, s.obj, "install", json!([id])).unwrap_or_else(|e| <Result<(), String> as Lost>::lost(&e))
}
