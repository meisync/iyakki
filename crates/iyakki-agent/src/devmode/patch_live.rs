//! `iyakki dev push-apps` without a device restart (docs/development/LIVE-RESTART.md, section "Hot push").
//!
//! The patch machinery keeps a PID 1 file for the next start. Here the CORE (which is root, in the one process that can replace itself) takes the
//! pushed program from the staged pack, makes the new file beside the running one (a delta is applied against the program that RUNS, which after a
//! live restart is no longer the file at `/usr/bin/iyakki`), stores it as a patch layer for the next start under a name that is not in use, and asks
//! the host (the core) to run it: the whole program by the in-place re-exec of `liverestart`, or only the UI program by the supervisor. Nothing here
//! can write a request file by itself: the host does, and the host is only the running core, so the request needs the update scope and the patch
//! approval card of the route (api.rs) and root is not granted to any computer.
//!
//! Safety kept from LIVE-RESTART.md: the flag file must exist, no earlier rollback blocks it, no sign-in or vault operation is half done (`busy`), the
//! new file is checked against the sizes and sha256 of the pack, the old program is kept by `liverestart::prepare`, the new program must report
//! healthy within 20 s or the old one is started again, and the stored copy for the next start only becomes THE copy after the health report
//! (`commit_pending`); a rollback drops it (`discard_pending`).

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use serde_json::{json, Value};

use iyakki_shared::layerhistory::{self as lh, LayerEvent, VerRef};
use iyakki_shared::layerpatch::Verdict;

use super::{files, patches_dir, read_active, read_manifest, staged_name, staging_dir, verify_staged, write_active, write_patch_dir, write_state, Action, DeltaSpec, Env, Kind, Manifest, Op, State};

pub const CORE_PROGRAM: &str = "/usr/bin/iyakki";
pub const UI_PROGRAM: &str = "/usr/bin/iyakki-ui";
/// Names the build in `status` (a build may set `IYAKKI_BUILD_NOTE`; the QEMU proof edits this text in the file to make builds that differ).
pub static BUILD_NOTE: &str = "iyakki-build-note=default-0000000000";

/// What the running program offers for a live push. The real one is the core (`iyakki-core::livehost`); tests use a fake.
pub trait Host: Send + Sync {
    /// The flag file `/etc/iyakki/live-restart.enabled` exists.
    fn enabled(&self) -> bool;
    /// A reason a live restart is blocked until the device restarts (the last one did not come up), or `None`.
    fn blocked(&self) -> Option<String>;
    /// A reason not to restart now (a sign-in or a vault operation is half done), or `None`.
    fn busy(&self) -> Option<String> {
        busy_now()
    }
    /// The file of the program that runs (`/proc/self/exe`).
    fn running_program(&self) -> PathBuf;
    /// Where new programs are made (memory: `/run/iyakki/live`), mode 0700.
    fn dir(&self) -> PathBuf;
    /// Ask for the in-place restart of the core with this program (writes the request file; the core carries it out within a moment).
    fn request_core(&self, exe: &Path) -> Result<(), String>;
    /// The UI is the program `iyakki-ui` under the supervisor (and not a thread of the core).
    fn ui_supervised(&self) -> bool;
    /// The file the UI program runs from now.
    fn running_ui(&self) -> Option<PathBuf>;
    /// The pid of the UI program, if it runs.
    fn ui_pid(&self) -> Option<u32>;
    /// Make the supervisor run this UI program from now on (the old one is stopped, the new one started).
    fn restart_ui(&self, exe: &Path) -> Result<(), String>;
    /// The last time the core could not start a requested program (unix seconds, why): the client stops waiting for it.
    fn last_error(&self) -> Option<(u64, String)> {
        None
    }
    /// Where a live restart of the core is (`Exec`, `Starting`, `Healthy`, `RolledBack`), or `None` when none happened since the device started: the client
    /// does not call a new program running until it reported healthy.
    fn live_phase(&self) -> Option<String> {
        None
    }
    /// Seconds since the machine started.
    fn uptime_secs(&self) -> f64;
}

static HOST: OnceLock<Box<dyn Host>> = OnceLock::new();

/// The core says what it offers (once, at start). Without it the routes answer "this program has no live restart".
pub fn set_host(h: Box<dyn Host>) {
    let _ = HOST.set(h);
}

pub fn host() -> Option<&'static dyn Host> {
    HOST.get().map(|b| &**b)
}

/// Held while a sign-in, an account change or a vault operation is half done: a live restart is refused meanwhile (F-SDK-762). The counter is
/// `iyakki_sec::livebusy`, shared with the accounts crate.
pub type BusyGuard = iyakki_sec::livebusy::Guard;

pub fn busy() -> BusyGuard {
    iyakki_sec::livebusy::hold()
}

pub fn busy_now() -> Option<String> {
    iyakki_sec::livebusy::now()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Core,
    Ui,
}

impl Which {
    fn of(path: &str) -> Option<Which> {
        match path {
            CORE_PROGRAM => Some(Which::Core),
            UI_PROGRAM => Some(Which::Ui),
            _ => None,
        }
    }

    fn tag(self) -> &'static str {
        match self {
            Which::Core => "core",
            Which::Ui => "ui",
        }
    }

    /// The names a program's stored copy may take. A name the running system started from (or one that cannot be cleared) is skipped, so
    /// there are three: with two, a start that had both in use, or one stuck folder, left no name to write to.
    fn ids(self) -> [String; 3] {
        [format!("push-apps-{}-a", self.tag()), format!("push-apps-{}-b", self.tag()), format!("push-apps-{}-c", self.tag())]
    }

    fn path(self) -> &'static str {
        match self {
            Which::Core => CORE_PROGRAM,
            Which::Ui => UI_PROGRAM,
        }
    }
}

fn sha_of(p: &Path) -> Option<String> {
    files::sha256_file(p).ok()
}

/// The files a delta against `path` may start from: the file in the root and the program that runs (they differ after a live restart).
fn base_candidates(env: &Env, host: &dyn Host, path: &str) -> Vec<PathBuf> {
    let mut v = vec![env.target(path)];
    match Which::of(path) {
        Some(Which::Core) => v.push(host.running_program()),
        Some(Which::Ui) => v.extend(host.running_ui()),
        None => {}
    }
    v
}

/// Does a delta against `path` start from the program that runs? Used by `plan` so a repeat push is not refused before it is sent. Only when the
/// device has live restart on (the flag): a device without it keeps the plain rule (the file in the root).
pub fn accepts_base(env: &Env, path: &str, d: &DeltaSpec) -> bool {
    host().is_some_and(|h| accepts_base_with(env, h, path, d))
}

/// [`accepts_base`] for a given host.
pub fn accepts_base_with(env: &Env, host: &dyn Host, path: &str, d: &DeltaSpec) -> bool {
    host.enabled() && base_candidates(env, host, path).iter().skip(1).any(|c| c.is_file() && sha_of(c).as_deref() == Some(d.old_sha256.as_str()))
}

fn cap(s: &str) -> String {
    s.chars().take(300).collect()
}

/// What `GET /v1/dev/patch/live/status` says (the client waits for the program sha to change).
pub fn status(host: &dyn Host) -> Value {
    let sha = |p: &Path| program_sha(p);
    json!({
        "enabled": host.enabled(),
        "blocked": host.blocked(),
        "busy": host.busy(),
        "pid": std::process::id(),
        "uptime_secs": host.uptime_secs(),
        "program_sha256": sha(&host.running_program()),
        "build_note": BUILD_NOTE,
        "ui_supervised": host.ui_supervised(),
        "ui_pid": host.ui_pid(),
        "ui_program_sha256": host.running_ui().and_then(|p| sha(&p)),
        "live_phase": host.live_phase(),
        "last_error": host.last_error().map(|(at, why)| json!({"at": at, "text": cap(&why)})),
    })
}

static SHA_CACHE: std::sync::Mutex<Vec<(u64, u64, String)>> = std::sync::Mutex::new(Vec::new());

/// The sha256 of a program file, remembered by inode and size (a program of 150 MB takes a moment to read; a status poll must not).
fn program_sha(p: &Path) -> Option<String> {
    use std::os::unix::fs::MetadataExt;
    let md = std::fs::metadata(p).ok()?;
    let key = (md.ino(), md.len());
    if let Some(s) = SHA_CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().find(|c| (c.0, c.1) == key) {
        return Some(s.2.clone());
    }
    let s = sha_of(p)?;
    let mut c = SHA_CACHE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    c.retain(|e| (e.0, e.1) != key);
    c.push((key.0, key.1, s.clone()));
    if c.len() > 8 {
        c.remove(0);
    }
    Some(s)
}

const OFF: &str = "live restart is off on this device (no flag file /etc/iyakki/live-restart.enabled): nothing was changed. Switch it on with `iyakki dev patch live-enable`, or send the program for the next start";

/// Make the new program from the staged pack, keep it for the next start, and ask the host to run it. Nothing is left half done: on any error the
/// stored copy and the new file are removed again and the old program keeps running.
pub fn push(env: &Env, host: &dyn Host, m: &Manifest, by: &str) -> Result<Value, String> {
    let [op] = m.ops.as_slice() else { return Err("a live push carries exactly one program file".into()) };
    let which = Which::of(&op.path).ok_or_else(|| format!("{} cannot be pushed without a restart: only the core program ({CORE_PROGRAM}) and the UI program ({UI_PROGRAM}); use iyakki dev patch apply", op.path))?;
    if op.kind != Kind::File || op.action == Action::Delete {
        return Err("a live push replaces or adds the program file".into());
    }
    if !host.enabled() {
        return Err(OFF.into());
    }
    if let Some(b) = host.blocked() {
        return Err(format!("{b}: restart the device before trying again"));
    }
    if let Some(b) = host.busy() {
        return Err(b);
    }
    if which == Which::Ui && !host.ui_supervised() {
        return Err("the UI is a thread of the core on this start (iyakki.ui=thread): push the core program instead".into());
    }
    super::check_manifest(m, env.wide)?;
    // the layer check (F-UPD-33) comes before a byte is made: the record the program was built against must be the one on the device
    if let Some(c) = &m.layer {
        if c.record.layer != which.tag() {
            return Err(format!("this program is the {} layer but the record the patch carries is for the layer {}: nothing was changed", which.tag(), c.record.layer));
        }
    }
    let verdict = super::layer_gate(env, m)?;
    let staged = verify_staged(env, m)?;
    let data = env.data().to_path_buf();
    let (new_size, new_sha) = op.delta.as_ref().map_or((op.size, op.sha256.clone()), |d| (d.new_size, d.new_sha256.clone()));
    if (env.data_free)() < new_size * 2 + super::DATA_MARGIN {
        return Err(format!("the data volume has {} MB free; the program for the next start needs about {} MB plus {} MB spare", (env.data_free)() >> 20, (new_size * 2) >> 20, super::DATA_MARGIN >> 20));
    }
    let dir = host.dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let _ = std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o700));
    let tmp = dir.join(".new-program");
    let _ = std::fs::remove_file(&tmp);
    // 1. the new file, beside everything, checked
    let made = match &op.delta {
        Some(d) => {
            let base = base_candidates(env, host, &op.path).into_iter().find(|c| c.is_file() && sha_of(c).as_deref() == Some(d.old_sha256.as_str())).ok_or_else(|| {
                format!("{} on this device is not the version this delta was made against (neither the file in the system nor the program that runs has that SHA-256): nothing was changed. Send the program that runs now with --against FILE", op.path)
            })?;
            let info = crate::bindelta::apply_delta_files(&base, &staged.join(staged_name(0)), &tmp).map_err(|e| format!("{}: {e}", op.path))?;
            (info.new_len, info.new_sha256)
        }
        None => {
            std::fs::copy(staged.join(staged_name(0)), &tmp).map_err(|e| format!("{}: {e}", op.path))?;
            (op.size, op.sha256.clone())
        }
    };
    if made.0 != new_size || made.1 != new_sha {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("{}: the program made from the pack is not the one the patch describes (size or SHA-256): nothing was changed", op.path));
    }
    std::fs::set_permissions(&tmp, std::os::unix::fs::PermissionsExt::from_mode(0o755)).map_err(|e| e.to_string())?;
    // a folder per program, the file keeps its own name: the kernel names the process after the file, and the core finds the UI program by that name
    let run_dir = dir.join(format!("{}-{}", which.tag(), &new_sha[..12]));
    let run = run_dir.join(Path::new(which.path()).file_name().unwrap_or_default());
    std::fs::create_dir_all(&run_dir).map_err(|e| format!("{}: {e}", run_dir.display()))?;
    std::fs::rename(&tmp, &run).map_err(|e| format!("{}: {e}", run.display()))?;
    // 2. kept for the next start (becomes the copy after the health report)
    let before = super::effective_layers(env);
    let stored = match store(env, which, &run, new_size, &new_sha, by, m.layer.as_ref(), &verdict) {
        Ok(s) => s,
        Err(e) => {
            let _ = std::fs::remove_file(&run);
            return Err(e);
        }
    };
    let pending = dir.join("pending.json");
    let from = before.as_ref().and_then(|f| f.layers.iter().find(|l| l.layer == which.tag())).map(VerRef::of);
    let _ = std::fs::write(&pending, json!({"new": stored.0, "drop": stored.1, "which": which.tag(), "from": from}).to_string());
    // 3. ask the host to run it
    let asked = match which {
        Which::Core => host.request_core(&run),
        Which::Ui => host.restart_ui(&run),
    };
    if let Err(e) = asked {
        discard(env, &dir);
        let _ = std::fs::remove_file(&run);
        return Err(format!("not applied (the old program keeps running): {e}"));
    }
    if which == Which::Ui {
        commit(env, &dir);
    }
    // 4. programs made by earlier pushes that nothing runs any more
    let keep: Vec<PathBuf> = [Some(run.clone()), Some(host.running_program()), host.running_ui()].into_iter().flatten().filter_map(|p| std::fs::canonicalize(p).ok()).collect();
    for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        let kept = std::fs::canonicalize(e.path()).is_ok_and(|d| keep.iter().any(|k| k.starts_with(&d)));
        if (n.starts_with("core-") || n.starts_with("ui-")) && e.path().is_dir() && !kept {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
    let _ = std::fs::remove_dir_all(staging_dir(&data, &m.id));
    Ok(json!({
        "id": m.id,
        "mode": format!("live-{}", which.tag()),
        "program_sha256": new_sha,
        "bytes": new_size,
        "stored_as": stored.0,
        "message": match which {
            Which::Core => format!("The core takes {} within a moment: it starts the new program in place (same process id), and goes back to the old one by itself if the new one does not report healthy in {} s.", op.path, 20),
            Which::Ui => format!("The core restarts the UI program from the new {} now.", op.path),
        },
    }))
}

/// Store the program as a patch layer under a name that is not in use by the running system (two names per program: a layer in use cannot be
/// replaced). Active at once, in front of the older ones; the older ones are dropped by [`commit`]. Returns (new id, ids to drop).
fn store(env: &Env, which: Which, file: &Path, size: u64, sha: &str, by: &str, claim: Option<&iyakki_shared::layerpatch::PatchClaim>, verdict: &Option<Verdict>) -> Result<(String, Vec<String>), String> {
    let data = env.data();
    let booted: Vec<String> = iyakki_stage1::parse_active(&std::fs::read_to_string(patches_dir(data).join("booted")).unwrap_or_default());
    let names = which.ids();
    // the first name that the running system does not use and whose earlier copy (a push that was never committed) can be taken away
    // completely: renaming a new folder onto an old one that still holds files fails with "Directory not empty" (ENOTEMPTY)
    let mut stuck: Vec<String> = Vec::new();
    let mut chosen: Option<String> = None;
    for n in &names {
        if booted.contains(n) {
            continue;
        }
        let dir = patches_dir(data).join(n);
        if dir.exists() {
            let _ = super::remove_inner(env, n, "live-push", false);
            if dir.exists() {
                if let Err(e) = std::fs::remove_dir_all(&dir) {
                    stuck.push(format!("{}: {e}", dir.display()));
                }
            }
            if dir.exists() {
                continue;
            }
        }
        chosen = Some(n.clone());
        break;
    }
    let id = chosen.ok_or_else(|| format!("no name is free for the copy for the next start (in use by the running system or not removable: {})", if stuck.is_empty() { names.join(", ") } else { stuck.join("; ") }))?;
    // the older copies this one replaces: the other names, and the plain `push-apps` patch when it holds this program
    let mut drop: Vec<String> = names.iter().filter(|i| **i != id).cloned().collect();
    if read_manifest(&patches_dir(data).join(super::super::cli_push_apps::PATCH_ID)).is_some_and(|m| m.ops.iter().any(|o| o.path == which.path())) {
        drop.push(super::super::cli_push_apps::PATCH_ID.to_string());
    }
    drop.retain(|i| patches_dir(data).join(i).exists());
    let m = Manifest {
        format: super::FORMAT,
        id: id.clone(),
        title: format!("{} program (iyakki dev push-apps, live)", which.tag()),
        description: "The program of the last live push, kept for the next start.".into(),
        created: String::new(),
        base: "*".into(),
        obsolete_from: None,
        ops: vec![Op { path: which.path().into(), action: Action::Add, kind: Kind::File, mode: Some("0755".into()), uid: 0, gid: 0, size, sha256: sha.into(), link: None, delta: None }],
        pre: vec![],
        post: vec![],
        layer: None,
    };
    // the record this program replaces: what is in force without the copies this push makes pointless
    let before = super::effective_layers_skipping(env, &drop);
    let st = staging_dir(data, &id);
    let _ = std::fs::remove_dir_all(&st);
    std::fs::create_dir_all(&st).map_err(|e| e.to_string())?;
    let cleanup = || {
        let _ = std::fs::remove_dir_all(&st);
    };
    if let Err(e) = std::fs::copy(file, st.join(staged_name(0))) {
        cleanup();
        return Err(format!("keeping the program for the next start: {e}"));
    }
    // the target is looked for in an empty root, so the copy of "what is there now" (for an undo that a next-start layer never needs) is not made
    let scratch = st.join("empty-root");
    let _ = std::fs::create_dir_all(&scratch);
    let scratch_env = Env { dm: env.dm, live: env.live, root: scratch, release: env.release.clone(), wide: env.wide, data_free: env.data_free };
    let root = patches_dir(data);
    let tmp = root.join(format!(".new-{id}"));
    let _ = std::fs::remove_dir_all(&tmp);
    let base = "*";
    let r = write_patch_dir(&scratch_env, &m, &st, &tmp, base).and_then(|_| std::fs::rename(&tmp, root.join(&id)).map_err(|e| e.to_string()));
    cleanup();
    if let Err(e) = r {
        let _ = std::fs::remove_dir_all(&tmp);
        return Err(e);
    }
    let state = State { state: "active".into(), applied_at: env.dm.now(), by: by.into(), stored_boot: env.live.boot_id(), ..State::default() };
    let mut ids = read_active(data);
    ids.retain(|i| *i != id);
    ids.insert(0, id.clone());
    // the record this program brings is kept with the stored patch (via names this patch, previous the record it replaces)
    let record = claim.map(|c| super::new_record_of(before.as_ref(), c, &id));
    let written = write_state(&root.join(&id), &state)
        .and_then(|_| match &record {
            Some(r) => super::write_atomic(&root.join(&id).join(super::RECORD_FILE), &serde_json::to_vec_pretty(r).unwrap_or_default()),
            None => Ok(()),
        })
        .and_then(|_| write_active(data, &ids));
    if let Err(e) = written {
        let _ = std::fs::remove_dir_all(root.join(&id));
        return Err(format!("keeping the program for the next start: {e}"));
    }
    super::clear_guard(data);
    if let Some(r) = &record {
        let mut ev = super::change_event(env, by, lh::Kind::Changed, &r.layer, super::layer_of(&before, &r.layer), Some(r), &id);
        if let Some(Verdict::Overridden { asked, reason }) = verdict {
            ev.overridden = asked.clone();
            ev.reason = Some(reason.clone());
        }
        if let Some(w) = super::log_event(env, ev) {
            crate::qeprintln!("iyakki: {w}");
        }
    }
    Ok((id, drop))
}

fn read_pending(dir: &Path) -> Option<(String, Vec<String>)> {
    let v: Value = serde_json::from_slice(&std::fs::read(dir.join("pending.json")).ok()?).ok()?;
    Some((v["new"].as_str()?.to_string(), v["drop"].as_array()?.iter().filter_map(|x| x.as_str().map(String::from)).collect()))
}

/// The new program reported healthy: the copy for the next start is THE copy, the older ones go. Returns the id kept.
pub fn commit(env: &Env, dir: &Path) -> Option<String> {
    let (new, drop) = read_pending(dir)?;
    for id in drop {
        let _ = super::remove_inner(env, &id, "live-push", false);
    }
    let _ = std::fs::remove_file(dir.join("pending.json"));
    Some(new)
}

/// The new program did not come up (the old one is back): the copy made for the next start is taken away, so a restart does not run it.
pub fn discard(env: &Env, dir: &Path) -> Option<String> {
    let (new, _) = read_pending(dir)?;
    let info: Value = std::fs::read(dir.join("pending.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    let record = super::read_record(&patches_dir(env.data()).join(&new));
    let _ = super::remove_inner(env, &new, "watchdog", false);
    let _ = std::fs::remove_file(dir.join("pending.json"));
    // name the version the system went back to (the history says it, `status` and the client repeat it)
    let layer = info["which"].as_str().unwrap_or("core").to_string();
    let mut ev = LayerEvent::new(env.dm.now().max(0) as u64, "watchdog", lh::Kind::RolledBack, &layer, "watchdog");
    ev.from = record.as_ref().map(VerRef::of);
    ev.to = serde_json::from_value::<VerRef>(info["from"].clone()).ok();
    ev.patch = Some(new.clone());
    ev.reason = Some(if ev.to.is_some() { format!("the new {layer} program did not report healthy in {} s", 20) } else { format!("the new {layer} program did not report healthy in {} s; no version was recorded for the program it went back to", 20) });
    if let Some(w) = super::log_event(env, ev) {
        crate::qeprintln!("iyakki: {w}");
    }
    Some(new)
}

/// The same, on the real system (the core calls these from its start).
fn real_env<R>(data: &Path, f: impl FnOnce(&Env) -> R) -> R {
    let dm = super::DevMode::open(data);
    let release = std::fs::read_to_string("/etc/iyakki-release").unwrap_or_default();
    f(&Env { dm: &dm, live: &super::SysLive, root: PathBuf::from("/"), release, wide: false, data_free: &|| u64::MAX })
}

pub fn commit_real(data: &Path, dir: &Path) -> Option<String> {
    if !patches_dir(data).is_dir() {
        return None;
    }
    real_env(data, |e| commit(e, dir))
}

pub fn discard_real(data: &Path, dir: &Path) -> Option<String> {
    if !patches_dir(data).is_dir() {
        return None;
    }
    real_env(data, |e| discard(e, dir))
}

/// Every audit line of a live push says which program, how big, and who asked.
pub fn audit_line(m: &Manifest, v: &Value) -> String {
    cap(&format!("{} {} bytes {}", m.ops.first().map_or("", |o| o.path.as_str()), v["bytes"], v["mode"].as_str().unwrap_or("")))
}
