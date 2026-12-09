//! `iyakki dev patch build|show|apply|list|remove` (docs/development/REMOTE-PATCH.md): the computer's side of a hot patch. The device
//! decides everything (scope, approval, paths); this only builds and checks the pack locally and sends it in a few signed requests.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::cli::Args;
use super::cli_adb::{ask_grant, CHUNK};
use super::client::DevClient;
use super::patch;

pub const USAGE: &str = "usage: iyakki dev patch <build DIR -o PACK [--delta-from OLD_FILE|PACK|DIR] [--record LAYERS.JSON --for-layer NAME [--base-record IMAGE_LAYERS.JSON]] | show PACK|DIR | apply PACK|DIR [--live|--next-boot] [--shell] [--layer-override WHY] | list | remove ID | rollback LAYER [--version V] [--commit C] | layers [--history] | live-enable | live-status>";

/// Returns `Some(result)` when `cmd` is `patch`.
pub(super) fn run(cmd: &str, args: &Args, connect: &dyn Fn() -> Result<DevClient, String>, out: &mut dyn FnMut(&str)) -> Option<Result<(), String>> {
    if cmd != "patch" {
        return None;
    }
    let arg = |i: usize| args.pos.get(i).map(String::as_str);
    Some(match arg(1) {
        Some("build") => build(args, out),
        Some("show") => arg(2).ok_or_else(|| USAGE.to_string()).and_then(|p| show(Path::new(p), out)),
        Some("apply") => arg(2).ok_or_else(|| USAGE.to_string()).and_then(|p| connect().and_then(|c| apply(&c, Path::new(p), args, out))),
        Some("list") => connect().and_then(|c| list(&c, out)),
        Some("live-enable") => connect().and_then(|c| live_enable(&c, args, out)),
        Some("live-status") => connect().and_then(|c| live_status(&c, out)),
        Some("rollback") => arg(2).ok_or_else(|| USAGE.to_string()).and_then(|l| connect().and_then(|c| rollback(&c, l, args, out))),
        Some("layers") => connect().and_then(|c| super::cli_adb::layers_info(&c, args.has("--history"), out)),
        Some("remove") => arg(2).ok_or_else(|| USAGE.to_string()).and_then(|id| connect().and_then(|c| remove(&c, id, args, out))),
        _ => Err(USAGE.into()),
    })
}

pub(super) fn build(args: &Args, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    let dir = args.pos.get(2).ok_or_else(|| USAGE.to_string())?;
    let to = PathBuf::from(args.get("-o").ok_or("where should the pack go? -o PACK")?);
    let mut bytes = patch::build_with(Path::new(dir), args.get("--delta-from").map(Path::new))?;
    // the layer record the pack belongs to (F-UPD-33): the device checks it before a byte is written
    match (args.get("--record"), args.get("--for-layer")) {
        (None, None) => {}
        (Some(rec), Some(layer)) => {
            let claim = super::cli_push_apps::claim_for_layer(layer, Path::new(rec), args.get("--base-record").map(Path::new))?;
            let mut p = patch::decode(&bytes)?;
            p.manifest.layer = Some(claim);
            bytes = patch::encode(&p.manifest, &p.content);
        }
        (Some(_), None) => return Err("--record needs --for-layer NAME (base, core or ui): which layer of the record this patch belongs to".into()),
        (None, Some(_)) => return Err("--for-layer needs --record FILE (the layers.json the build wrote)".into()),
    }
    std::fs::write(&to, &bytes).map_err(|e| format!("{}: {e}", to.display()))?;
    let p = patch::decode(&bytes)?;
    out(&format!("Built {} ({}): {} file(s), {} KB, in {}", p.manifest.id, p.manifest.title, p.manifest.ops.len(), bytes.len().div_ceil(1024), to.display()));
    for o in &p.manifest.ops {
        if let Some(d) = &o.delta {
            out(&format!("  delta {}: {} KB instead of {} KB", o.path, o.size.div_ceil(1024), d.new_size.div_ceil(1024)));
        }
    }
    Ok(())
}

fn show(path: &Path, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    let p = patch::load(path)?;
    let m = &p.manifest;
    out(&format!("{}  {}", m.id, m.title));
    if !m.description.is_empty() {
        out(&m.description);
    }
    out(&format!("for root: {}   obsolete from: {}", m.base, m.obsolete_from.as_deref().unwrap_or("never")));
    match &m.layer {
        Some(c) => out(&format!(
            "layer record: {} {} @ {} ({}); built against {}",
            c.record.layer,
            c.record.version,
            c.record.commit,
            c.record.profile,
            c.base.as_ref().map_or("no record (the device will ask)".to_string(), |b| format!("{} @ {}", b.version, b.commit.chars().take(7).collect::<String>()))
        )),
        None => out("layer record: none (the device cannot check which build this patch belongs to)"),
    }
    for o in &m.ops {
        let what = match (o.action, o.kind) {
            (patch::Action::Delete, _) => "delete".to_string(),
            (_, patch::Kind::File) if o.delta.is_some() => format!("replace delta {} bytes -> file of {} bytes", o.size, o.delta.as_ref().map_or(0, |d| d.new_size)),
            (a, patch::Kind::Symlink) => format!("{a:?} link -> {}", o.link.as_deref().unwrap_or("")).to_lowercase(),
            (a, _) => format!("{a:?} {} bytes", o.size).to_lowercase(),
        };
        let note = match patch::path_reach(&o.path) {
            Ok(patch::Reach::Normal) => "",
            Ok(patch::Reach::Wide) => "  [needs the shell scope and its approval]",
            Ok(patch::Reach::Reboot) => "  [next start only; needs the shell scope and its approval]",
            Err(_) => "  [NEVER allowed]",
        };
        out(&format!("  {:<8} {}{note}", what.split(' ').next().unwrap_or(""), o.path));
    }
    for s in &m.pre {
        out(&format!("  before: {s:?}"));
    }
    for s in &m.post {
        out(&format!("  after:  {s:?}"));
    }
    Ok(())
}

/// A call that may need the approval card: ask for it once and repeat.
pub(super) fn approved(c: &DevClient, method: &str, path: &str, query: &[(&str, &str)], body: &[u8], why: &str, out: &mut dyn FnMut(&str)) -> Result<(u16, Value), String> {
    let (code, v) = c.call_status(method, path, query, body)?;
    if code == 403 && v["error"].as_str().is_some_and(|e| e.starts_with("not approved")) {
        ask_grant(c, "patch", 10, false, why, 125, out)?;
        return c.call_status(method, path, query, body);
    }
    Ok((code, v))
}

pub(super) fn fail(code: u16, v: &Value) -> String {
    v["error"].as_str().map(str::to_string).unwrap_or_else(|| format!("the device answered {code}"))
}

fn apply(c: &DevClient, path: &Path, args: &Args, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    let mut pack = patch::load(path)?;
    set_override(&mut pack.manifest, args.get("--layer-override"))?;
    let mode = if args.has("--next-boot") { "next-boot" } else { "live" };
    if args.has("--live") && args.has("--next-boot") {
        return Err("--live and --next-boot exclude each other".into());
    }
    apply_pack(c, &pack, mode, args.has("--shell") || args.get("--layer-override").is_some(), out)
}

/// `--layer-override WHY`: a developer computer answers the device's question about a different profile or tree (the device honours it only
/// with the shell scope and its approval, and keeps the reason in the layer history).
pub(super) fn set_override(m: &mut patch::Manifest, why: Option<&str>) -> Result<(), String> {
    let Some(why) = why else { return Ok(()) };
    match m.layer.as_mut() {
        Some(c) => {
            c.override_reason = Some(why.to_string());
            Ok(())
        }
        None => Err("--layer-override needs a patch that carries a layer record (there is nothing to override)".into()),
    }
}

/// Send a loaded pack and apply it (`mode`: `live` or `next-boot`). The approval cards are answered on the device by the person there.
pub(super) fn apply_pack(c: &DevClient, pack: &patch::Pack, mode: &str, shell: bool, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    send_pack(c, pack, shell, out)?;
    apply_staged(c, &pack.manifest, mode, out)
}

/// The first half of [`apply_pack`]: the plan (the device checks everything it can) and the staged content. Nothing is changed on the device yet.
pub(super) fn send_pack(c: &DevClient, pack: &patch::Pack, shell: bool, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    let m = &pack.manifest;
    if shell {
        ask_grant(c, "shell", 10, false, &format!("patch {}", m.id), 125, out)?;
    }
    let body = serde_json::to_vec(m).map_err(|e| e.to_string())?;
    let why = format!("patch {}", m.id);
    let (code, plan) = approved(c, "POST", "/v1/dev/patch/plan", &[], &body, &why, out)?;
    if code != 200 {
        return Err(fail(code, &plan));
    }
    for n in plan["notes"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        out(&format!("  note: {n}"));
    }
    out(&format!("Patch {}: {} file(s), {} bytes. Sending...", m.id, m.ops.len(), plan["bytes"]));
    for (i, bytes) in &pack.content {
        let mut offset = 0usize;
        loop {
            let end = (offset + CHUNK).min(bytes.len());
            let (code, v) = c.call_status("POST", "/v1/dev/patch/stage", &[("id", &m.id), ("file", &i.to_string()), ("offset", &offset.to_string())], &bytes[offset..end])?;
            if code != 200 {
                return Err(fail(code, &v));
            }
            offset = end;
            if v["done"].as_bool() == Some(true) || offset >= bytes.len() {
                break;
            }
        }
    }
    Ok(())
}

/// The second half: apply what [`send_pack`] staged.
pub(super) fn apply_staged(c: &DevClient, m: &patch::Manifest, mode: &str, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    let why = format!("patch {}", m.id);
    let (code, v) = approved(c, "POST", "/v1/dev/patch/apply", &[("id", &m.id), ("mode", mode)], b"", &why, out)?;
    if code != 200 {
        return Err(fail(code, &v));
    }
    out(v["message"].as_str().unwrap_or("done"));
    for w in v["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        out(&format!("  warning: {w}"));
    }
    if v["needs_reboot"] == true {
        out("Restart the device for the rest to take effect (iyakki dev reboot).");
    }
    Ok(())
}

fn list(c: &DevClient, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    let (code, v) = c.call_status("GET", "/v1/dev/patch/list", &[], b"")?;
    if code != 200 {
        return Err(fail(code, &v));
    }
    let items = v["patches"].as_array().cloned().unwrap_or_default();
    if items.is_empty() {
        out("No patches.");
    }
    for i in items {
        out(&format!("{:<24} {:<20} {:>3} file(s)  by {:<12} {}{}", i["id"].as_str().unwrap_or(""), i["state"].as_str().or(i["status"].as_str()).unwrap_or(""), i["files"], i["by"].as_str().unwrap_or(""), i["title"].as_str().unwrap_or(""), i["reason"].as_str().filter(|r| !r.is_empty()).map(|r| format!("  ({r})")).unwrap_or_default()));
        if let Some(w) = i["why"].as_str().filter(|w| !w.is_empty()) {
            out(&format!("    {w}"));
        }
        if let Some(r) = i["record"].as_object() {
            out(&format!("    record: {} {} @ {}", r["layer"].as_str().unwrap_or(""), r["version"].as_str().unwrap_or(""), r["commit"].as_str().unwrap_or("")));
        }
    }
    if let Some(d) = v["guard"]["disabled"].as_str() {
        out(&format!("GUARD: patches are switched off at start. {}", d.trim()));
    }
    if let Some(s) = v["skipped_at_boot"].as_str().filter(|s| !s.trim().is_empty()) {
        out(&format!("Skipped at the last start:\n{}", s.trim_end()));
    }
    Ok(())
}

fn rollback(c: &DevClient, layer: &str, args: &Args, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    let (v, k) = (args.get("--version").unwrap_or(""), args.get("--commit").unwrap_or(""));
    let (code, r) = approved(c, "POST", "/v1/dev/patch/rollback", &[("layer", layer), ("version", v), ("commit", k)], b"", &format!("roll back layer {layer}"), out)?;
    if code != 200 {
        return Err(fail(code, &r));
    }
    out(r["message"].as_str().unwrap_or("done"));
    for w in r["warnings"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        out(&format!("  warning: {w}"));
    }
    Ok(())
}

fn remove(c: &DevClient, id: &str, _args: &Args, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    let (code, v) = approved(c, "POST", "/v1/dev/patch/remove", &[("id", id)], b"", &format!("remove patch {id}"), out)?;
    if code != 200 {
        return Err(fail(code, &v));
    }
    out(v["message"].as_str().unwrap_or("removed"));
    Ok(())
}

/// The flag file that switches live restart on: one file under `/etc/iyakki/`, a patch like any other (scope update, the approval card).
fn live_enable(c: &DevClient, args: &Args, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    let work = std::env::temp_dir().join(format!("iyakki-live-enable-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    let dest = work.join("files/etc/iyakki");
    std::fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
    std::fs::write(dest.join("live-restart.enabled"), b"on\n").map_err(|e| e.to_string())?;
    let m = patch::Manifest {
        format: patch::FORMAT,
        id: "live-restart-flag".into(),
        title: "Switch live restart on".into(),
        description: "The flag file of docs/development/LIVE-RESTART.md.".into(),
        created: String::new(),
        base: "*".into(),
        obsolete_from: None,
        ops: vec![patch::Op { path: "/etc/iyakki/live-restart.enabled".into(), action: patch::Action::Add, kind: patch::Kind::File, mode: Some("0644".into()), uid: 0, gid: 0, size: 0, sha256: String::new(), link: None, delta: None }],
        pre: vec![],
        post: vec![],
        layer: None,
    };
    let built = std::fs::write(work.join(patch::MANIFEST), serde_json::to_vec(&m).unwrap_or_default()).map_err(|e| e.to_string()).and_then(|_| patch::build_with(&work, None));
    let _ = std::fs::remove_dir_all(&work);
    let pack = patch::decode(&built?)?;
    apply_pack(c, &pack, "live", args.has("--shell"), out)?;
    out("Live restart is on. `iyakki dev push-apps --bin FILE` now replaces the core program without a device restart (the first push after an image that does not carry this code still needs one restart).");
    Ok(())
}

fn live_status(c: &DevClient, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    let (code, v) = c.call_status("GET", "/v1/dev/patch/live/status", &[], b"")?;
    if code != 200 {
        return Err(if code == 404 { "this device runs a program without live restart: the first push-apps stores the program for the next start".into() } else { fail(code, &v) });
    }
    out(&format!("flag: {}   blocked: {}   busy: {}", if v["enabled"] == true { "on" } else { "off" }, v["blocked"].as_str().unwrap_or("no"), v["busy"].as_str().unwrap_or("no")));
    out(&format!("process id {}   up {:.1} s   {}", v["pid"], v["uptime_secs"].as_f64().unwrap_or(0.0), v["build_note"].as_str().unwrap_or("")));
    out(&format!("core program {}   ui program {} (pid {})", short(&v["program_sha256"]), short(&v["ui_program_sha256"]), v["ui_pid"]));
    Ok(())
}

fn short(v: &Value) -> String {
    v.as_str().map_or("none".into(), |s| s.chars().take(12).collect())
}
