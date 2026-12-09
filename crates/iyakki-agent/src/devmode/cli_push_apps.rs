//! `iyakki dev push-apps` (docs/development/UI-BOUNDARY.md, section 7): ship ONE program file (the one that holds the apps) to a paired device as a hot patch,
//! as a binary delta against the program that is there, without an image build and without the layers rebuild.
//!
//! Only the computer's side is here. The device decides everything: its scope check, its approval card (the person at the device answers it; this side only
//! waits) and where the file goes. Nothing here reboots or restarts anything itself. On a device that has live restart on (the flag file) and runs a
//! program that carries it, the CORE is asked (`POST /v1/dev/patch/live`, scope update and the patch card) to run the pushed program without a device
//! restart: the core program by the in-place restart, the UI program by the supervisor. Otherwise the program is stored for the next start and the
//! output says so.

use std::path::{Path, PathBuf};

use super::cli::Args;
use super::cli_patch::{apply_staged, approved, fail, send_pack};
use super::client::{DevClient, Home};
use super::patch::{self, Action, Kind, Manifest, Op};

pub const USAGE: &str = "usage: iyakki dev push-apps --bin FILE [--target /usr/bin/iyakki|/usr/bin/iyakki-ui] [--against OLDFILE] [--add] [--shell] [--next-boot] [--layer live-ui|live-core|reboot] [--record FILE [--base-record FILE] [--layer-override WHY]]";
/// The program that holds the shell and the apps today.
pub const CORE_PROGRAM: &str = "/usr/bin/iyakki";
/// The UI program (the image default): a change of it only needs the core to restart that program.
pub const UI_PROGRAM: &str = "/usr/bin/iyakki-ui";
/// The id of the patch: pushing again replaces the earlier one instead of piling up patches.
pub const PATCH_ID: &str = "push-apps";

/// What a push is going to do, before anything is sent.
#[derive(Debug, PartialEq, Eq)]
pub struct Plan {
    pub target: String,
    pub mode: &'static str,
    pub delta: bool,
    pub bytes: usize,
    pub new_size: u64,
    /// SHA-256 of the program that results (what the device must run afterwards).
    pub new_sha: String,
}

/// `live` for a separate UI program, `next-boot` for the core program (a running program keeps its inode, and the shell is a thread of it).
pub fn mode_for(target: &str) -> &'static str {
    if target.rsplit('/').next() == Some("iyakki-ui") {
        "live"
    } else {
        "next-boot"
    }
}

/// What the layer the change touched means for applying it (the fast loop passes `--layer`). `reboot` (kernel, modules, boot files, image recipe) is not a
/// program push at all: it refuses and names the staged update. The live words say what is true today, not what is planned.
pub fn layer_note(layer: &str) -> Result<&'static str, String> {
    match layer {
        "live-ui" | "live-core" => Ok("This change is live-capable (no device restart) when the device has live restart on (iyakki dev patch live-enable, docs/development/LIVE-RESTART.md); without it the program is stored and runs at the next start."),
        "reboot" => Err("The device layer changed (kernel, modules, boot files, image recipe): a program push cannot carry it. Build an update pack (dist/buildroot/quick-push.sh or nightly-push.sh), `iyakki dev update`, then `iyakki dev reboot`.".into()),
        other => Err(format!("unknown --layer {other}: live-ui, live-core or reboot")),
    }
}

/// Build the pack for one program file. `against` is the program the device runs now (a delta is made against it); without it the whole file goes, which the
/// patch limits allow only for a small file.
pub fn make_pack(bin: &Path, target: &str, against: Option<&Path>, add: bool, work: &Path) -> Result<(Vec<u8>, Plan), String> {
    patch::path_reach(target)?;
    let meta = std::fs::metadata(bin).map_err(|e| format!("{}: {e}", bin.display()))?;
    if !meta.is_file() || meta.len() == 0 {
        return Err(format!("{} is not a program file", bin.display()));
    }
    let dest = work.join("files").join(target.trim_start_matches('/'));
    std::fs::create_dir_all(dest.parent().ok_or("bad target")?).map_err(|e| e.to_string())?;
    std::fs::copy(bin, &dest).map_err(|e| format!("{}: {e}", bin.display()))?;
    let m = Manifest {
        format: patch::FORMAT,
        id: PATCH_ID.into(),
        title: "Apps program (iyakki dev push-apps)".into(),
        description: "One program file pushed as a delta by iyakki dev push-apps.".into(),
        created: String::new(),
        // bound to the image it was made on: a patch for "any image" stayed active after an image update and put an old program on top of the new system
        // (found 2026-12-01 on a computer whose startup froze after the update); a patch for the current image is skipped, as obsolete, once another image runs
        base: "current".into(),
        obsolete_from: None,
        ops: vec![Op { path: target.into(), action: if add { Action::Add } else { Action::Replace }, kind: Kind::File, mode: Some("0755".into()), uid: 0, gid: 0, size: 0, sha256: String::new(), link: None, delta: None }],
        pre: vec![],
        post: vec![],
        layer: None,
    };
    std::fs::write(work.join(patch::MANIFEST), serde_json::to_vec(&m).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let bytes = patch::build_with(work, against).map_err(|e| {
        if against.is_none() {
            format!("{e}\nThe first push needs the program that is on the device (--against FILE, the `iyakki` of the image that is installed); later pushes remember the last one.")
        } else {
            e
        }
    })?;
    let p = patch::decode(&bytes)?;
    let o = &p.manifest.ops[0];
    let plan = Plan { target: target.into(), mode: mode_for(target), delta: o.delta.is_some(), bytes: bytes.len(), new_size: o.delta.as_ref().map_or(o.size, |d| d.new_size), new_sha: o.delta.as_ref().map_or_else(|| o.sha256.clone(), |d| d.new_sha256.clone()) };
    Ok((bytes, plan))
}

/// The layer record a push carries (F-UPD-33): the layer's record from the `layers.json` the build wrote (`--record`), and the record it was built
/// against from the layers.json of the image it was built onto (`--base-record`; without it the patch says nothing about its base and the device asks).
pub fn claim_from_files(target: &str, record: &Path, base: Option<&Path>) -> Result<iyakki_shared::layerpatch::PatchClaim, String> {
    claim_for_layer(if target == UI_PROGRAM { "ui" } else { "core" }, record, base)
}

/// The same claim for a layer named by the caller (`iyakki dev patch build --record FILE --for-layer NAME`, F-UPD-33): the layer's record from the
/// `layers.json` the build wrote, and, when `base` is given, the record of that layer in the image it was built onto.
pub fn claim_for_layer(layer: &str, record: &Path, base: Option<&Path>) -> Result<iyakki_shared::layerpatch::PatchClaim, String> {
    let read = |p: &Path| -> Result<iyakki_shared::layerrecord::LayerFile, String> { iyakki_shared::layerrecord::parse(&std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?) };
    let pick = |f: &iyakki_shared::layerrecord::LayerFile, what: &str| f.layers.iter().find(|l| l.layer == layer).cloned().ok_or_else(|| format!("{what} has no record of the layer {layer}"));
    let new = pick(&read(record)?, &record.display().to_string())?;
    let base = match base {
        Some(b) => {
            let r = pick(&read(b)?, &b.display().to_string())?;
            Some(iyakki_shared::layerrecord::PreviousRecord { version: r.version, commit: r.commit_full, sha256: r.sha256 })
        }
        None => None,
    };
    Ok(iyakki_shared::layerpatch::PatchClaim { record: new, base, override_reason: None })
}

fn last_path(home: &Home, target: &str) -> PathBuf {
    home.dir().join("push-apps").join(format!("{}.last", target.rsplit('/').next().unwrap_or("program")))
}

/// Returns `Some(result)` when `cmd` is `push-apps`.
pub(super) fn run(cmd: &str, args: &Args, home: &Home, connect: &dyn Fn() -> Result<DevClient, String>, out: &mut dyn FnMut(&str)) -> Option<Result<(), String>> {
    (cmd == "push-apps").then(|| push(args, home, connect, out))
}

fn push(args: &Args, home: &Home, connect: &dyn Fn() -> Result<DevClient, String>, out: &mut dyn FnMut(&str)) -> Result<(), String> {
    let bin = PathBuf::from(args.get("--bin").ok_or_else(|| USAGE.to_string())?);
    if let Some(l) = args.get("--layer") {
        out(layer_note(l)?);
    }
    let target = args.get("--target").unwrap_or(CORE_PROGRAM).to_string();
    let last = last_path(home, &target);
    let against = args.get("--against").map(PathBuf::from).or_else(|| last.is_file().then(|| last.clone()));
    let work = std::env::temp_dir().join(format!("iyakki-push-apps-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    let made = make_pack(&bin, &target, against.as_deref(), args.has("--add"), &work);
    let _ = std::fs::remove_dir_all(&work);
    let (bytes, plan) = made?;
    out(&format!("{}: {} KB {} for a program of {} KB", plan.target, bytes.len().div_ceil(1024), if plan.delta { "as a delta" } else { "whole" }, plan.new_size.div_ceil(1024)));
    let mut pack = patch::decode(&bytes)?;
    if let Some(rec) = args.get("--record") {
        pack.manifest.layer = Some(claim_from_files(&target, Path::new(rec), args.get("--base-record").map(Path::new))?);
    }
    super::cli_patch::set_override(&mut pack.manifest, args.get("--layer-override"))?;
    let mut c = connect()?;
    out("Sending. The approval card is on the device's screen: the person there answers it.");
    let started = std::time::Instant::now();
    send_pack(&c, &pack, args.has("--shell") || args.get("--layer-override").is_some(), out).map_err(|e| explain(e))?;
    let live_target = target == CORE_PROGRAM || target == UI_PROGRAM;
    let mut done_live = false;
    if live_target && !args.has("--next-boot") {
        match live(&mut c, &pack, &target, &plan, started, out)? {
            Live::Done => done_live = true,
            Live::NotThere(why) => out(&format!("Not applied without a restart: {why}")),
        }
    }
    if !done_live {
        apply_staged(&c, &pack.manifest, plan.mode, out).map_err(explain)?;
    }
    if let Some(d) = last.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::copy(&bin, &last);
    if done_live {
        // said by `live`
    } else if plan.mode == "next-boot" {
        out("Stored for the next start: the shell is a thread of the core program, so the device must restart to run it (iyakki dev reboot; it is not done for you). Switch live restart on once (iyakki dev patch live-enable) and the pushes after the next start need no restart.");
    } else {
        out("Applied live. The core restarts the UI program.");
    }
    Ok(())
}

fn explain(e: String) -> String {
    if e.contains("delta") || e.contains("sha") {
        format!("{e}\nThe device holds a different program than the one this delta is against: give the program that is on it with --against FILE.")
    } else {
        e
    }
}

enum Live {
    Done,
    /// The device cannot do it (an older program without the route, or live restart off): the caller stores the program for the next start.
    NotThere(String),
}

/// How long the client waits for the core to answer again with the new program (the core goes back to the old program by itself after 20 s).
const WAIT_SECONDS: u64 = 150;

/// Ask the core for the restart and wait until it answers with the new program. Prints the time from the push to the answer.
fn live(c: &mut DevClient, pack: &patch::Pack, target: &str, plan: &Plan, started: std::time::Instant, out: &mut dyn FnMut(&str)) -> Result<Live, String> {
    let m = &pack.manifest;
    let before = c.call_status("GET", "/v1/dev/patch/live/status", &[], b"").ok().filter(|(code, _)| *code == 200).map(|(_, v)| v);
    let Some(before) = before else { return Ok(Live::NotThere("this device runs a program without live restart (the first push after such an image is stored for the next start)".into())) };
    let (code, v) = approved(c, "POST", "/v1/dev/patch/live", &[("id", &m.id)], b"", &format!("patch {}", m.id), out)?;
    match code {
        200 => {}
        404 => return Ok(Live::NotThere("this device runs a program without live restart".into())),
        409 if v["error"].as_str().is_some_and(|e| e.contains("live restart is off")) => return Ok(Live::NotThere("live restart is off on this device: switch it on with `iyakki dev patch live-enable`".into())),
        _ => return Err(fail(code, &v)),
    }
    out(v["message"].as_str().unwrap_or("The core is restarting the program."));
    // a poll that finds the core in the middle of its restart must not wait for the long request timeout of a push
    c.timeout = std::time::Duration::from_secs(8);
    let asked = std::time::Instant::now();
    let ui = target == UI_PROGRAM;
    let mut last_err = String::new();
    while asked.elapsed().as_secs() < WAIT_SECONDS {
        std::thread::sleep(std::time::Duration::from_millis(250));
        match c.call_status("GET", "/v1/dev/patch/live/status", &[], b"") {
            Ok((200, s)) => {
                // the core says it could not start the program, or went back to the old one: stop waiting
                if s["last_error"]["at"].as_u64() > before["last_error"]["at"].as_u64() {
                    return Err(format!("the core could not start the new program: {}. The old program keeps running and nothing was kept for the next start.", s["last_error"]["text"].as_str().unwrap_or("")));
                }
                if s["blocked"].as_str().is_some() && before["blocked"].as_str().is_none() {
                    return Err(format!("the new program did not report healthy in time: the core is running the old program again ({}). Restart the device before the next live push.", s["blocked"].as_str().unwrap_or("")));
                }
                let (sha, was) = if ui { (&s["ui_program_sha256"], &before["ui_pid"]) } else { (&s["program_sha256"], &before["pid"]) };
                // the new core answers while it starts: it counts as running once it reported healthy (the old program starts again if it never does)
                let settled = ui || !matches!(s["live_phase"].as_str(), Some("Exec" | "Starting"));
                let up = settled && sha.as_str() == Some(plan.new_sha.as_str()) && (if ui { s["ui_pid"].is_u64() && s["ui_pid"] != *was } else { true });
                if up {
                    out(&format!("Live: the {} answers with the new program {} s after the request ({} s after the push began), {}.", if ui { "UI program" } else { "core" }, secs(asked), secs(started), if ui { format!("UI process id {} (was {})", s["ui_pid"], was) } else { format!("process id {} (was {}), up {:.0} s without a restart", s["pid"], was, s["uptime_secs"].as_f64().unwrap_or(0.0)) }));
                    return Ok(Live::Done);
                }
            }
            Ok((code, s)) => last_err = fail(code, &s),
            Err(e) => last_err = e,
        }
    }
    Err(format!("the device did not answer with the new program within {WAIT_SECONDS} s ({last_err}). The core goes back to the old program by itself when the new one is not healthy after 20 s; look with `iyakki dev patch live-status`."))
}

fn secs(t: std::time::Instant) -> String {
    format!("{:.1}", t.elapsed().as_secs_f64())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("iyakki-push-apps-test-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn program(seed: u8, patch_at: Option<usize>) -> Vec<u8> {
        let mut v: Vec<u8> = (0..400_000u32).map(|i| (i.wrapping_mul(2654435761) >> 13) as u8 ^ seed).collect();
        if let Some(p) = patch_at {
            for b in &mut v[p..p + 64] {
                *b ^= 0xff;
            }
        }
        v
    }

    #[test]
    fn a_small_edit_ships_as_a_small_delta_against_the_old_program() {
        let d = tmp("delta");
        let (old, new) = (d.join("old"), d.join("new"));
        std::fs::write(&old, program(1, None)).unwrap();
        std::fs::write(&new, program(1, Some(200_000))).unwrap();
        let (bytes, plan) = make_pack(&new, CORE_PROGRAM, Some(&old), false, &d.join("w")).unwrap();
        assert!(plan.delta && plan.bytes < 20_000, "the pack was {} bytes", plan.bytes);
        assert_eq!(plan.new_size, 400_000);
        assert_eq!(plan.new_sha, patch::sha256_hex(&std::fs::read(&new).unwrap()), "the sha256 the device must run afterwards: the client waits for it");
        assert_eq!(plan.mode, "next-boot");
        let p = patch::decode(&bytes).unwrap();
        assert_eq!(p.manifest.id, PATCH_ID);
        assert_eq!(p.manifest.ops[0].mode.as_deref(), Some("0755"));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn without_an_old_program_a_small_file_goes_whole_and_the_ui_program_is_applied_live() {
        let d = tmp("whole");
        let new = d.join("new");
        std::fs::write(&new, program(2, None)).unwrap();
        let (_, plan) = make_pack(&new, "/usr/bin/iyakki-ui", None, true, &d.join("w")).unwrap();
        assert!(!plan.delta);
        assert_eq!(plan.mode, "live");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn the_layer_decides_before_anything_is_sent() {
        assert!(layer_note("live-ui").is_ok() && layer_note("live-core").unwrap().contains("live-enable"));
        assert!(layer_note("reboot").unwrap_err().contains("iyakki dev update"));
        assert!(layer_note("kernel").is_err());
    }

    #[test]
    fn a_missing_file_and_a_target_a_patch_may_never_touch_are_refused_before_anything_is_built() {
        let d = tmp("refuse");
        assert!(make_pack(&d.join("nothing"), CORE_PROGRAM, None, false, &d.join("w")).is_err());
        let f = d.join("f");
        std::fs::write(&f, b"x").unwrap();
        assert!(make_pack(&f, "/boot/iyakki", None, false, &d.join("w")).is_err());
        assert!(make_pack(&f, "usr/bin/iyakki", None, false, &d.join("w")).is_err());
        let _ = std::fs::remove_dir_all(d);
    }

    /// Timing of the pack step on a program-sized file (synthetic bytes, an insertion that shifts everything after it plus a few changed spans). Run by hand:
    /// `cargo test -p iyakki-agent --lib cli_push_apps -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn measure_the_pack_of_a_forty_megabyte_program() {
        let d = tmp("measure");
        let n = 40usize << 20;
        let old: Vec<u8> = (0..n as u64).map(|i| ((i.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 29) as u8) ^ ((i >> 12) as u8)).collect();
        let mut new = old.clone();
        new.splice(20 << 20..20 << 20, [7u8; 48]);
        for k in 0..40 {
            let at = (k * 997_003) % (n - 100);
            new[at] ^= 0x55;
        }
        std::fs::write(d.join("old"), &old).unwrap();
        std::fs::write(d.join("new"), &new).unwrap();
        let t = std::time::Instant::now();
        let (_, plan) = make_pack(&d.join("new"), CORE_PROGRAM, Some(&d.join("old")), false, &d.join("w")).unwrap();
        println!("MEASURE pack of a {} MB program: {} KB as {} in {} ms (dev test profile)", plan.new_size >> 20, plan.bytes >> 10, if plan.delta { "delta" } else { "whole" }, t.elapsed().as_millis());
        let _ = std::fs::remove_dir_all(d);
    }
}
