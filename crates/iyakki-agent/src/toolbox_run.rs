//! The real runner behind the chat tool `toolbox_run` (F-IDE-154, D-TOOLBOX-MAP-1, owner 2026-12-08: the agent's commands run in the workspace's
//! toolbox pod on the dev k3s, in the computer's own developer namespace `dev-<computer>`, and nowhere else).
//!
//! WHAT: [`Toolbox`] implements `devmode::toolboxmap::Runner`. One call = one short-lived Job:
//! 1. the cluster and the developer namespace are checked first; without them the answer is ONE plain line and nothing was created;
//! 2. the core fences the pod BEFORE it exists (core-made objects through `apply_core`): a deny-all NetworkPolicy for pods labelled `iyakki.dev/toolbox`
//!    (the namespace's own default rules leave those pods out, [`devmode::kubedev::bootstrap`]) and, only when the person allowed package mirrors for
//!    this workspace, one egress policy for exactly those address blocks;
//! 3. COPY IN: the tracked and unignored files of the workspace (never `.git`, never an ignored file, never a symbolic link) are copied into the
//!    workspace's own claim through the volume folder the core already knows (`KubeRunner::pvc_dir`, the way `kube load` does), under `runs/<id>/ws`;
//!    no hostPath, no bind mount, no `kubectl exec`;
//! 4. the Job runs the line with `bash` in that copy (pinned image, non-root, read-only root, caps dropped, no token, no secret, no host mount);
//! 5. PATCH OUT: the Job records the output, the exit code and a git patch of what changed under `runs/<id>/out`; the core reads them from the claim
//!    after the pod ended, checks every path of the patch ([`patch_problems`]: no `..`, no absolute path, nothing in `.git` or `.toolbox`, no link
//!    to the outside) and applies it with `git apply` (checked whole first); a refused patch is kept as `.toolbox/rejected-<n>.patch` and nothing changes;
//! 6. the Job and the run folder are removed whatever happened; the claim stays (its caches make the next run quick).
//!
//! LIMITS (honest): one run at a time per workspace; commits made inside are not brought back (only the file changes); a command gets no input; the
//! image is the pinned `rust` image of the build hosts, so Node and Python lines work only where the image has them (a later image of its own).
//! Not yet run against a real cluster by the tests of this file (they run the Job's script with the real bash and git on a folder that stands for
//! the claim); the one real run is its own row.
//!
//! HOW TO REMOVE: delete this file and `toolbox_run_tests.rs`, the `mod` line, the one line in `devmode/restarttools.rs` and the `set_access` line in
//! `fleet_wire.rs`; `toolbox_run` then answers as before (NoRunner).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde_json::{json, Value};

use crate::devmode::kubedev::{dns_label, KubeErr, KubeRunner};
use crate::devmode::toolboxmap::{RunOut, Runner};
use crate::fleet_job_kube::KubeAccess;

/// The pinned image of the build hosts (git, bash, cargo); a toolbox image of its own comes later.
pub const IMAGE: &str = "rust:1.99";
/// The label that puts a pod under the deny-all policy.
pub const LABEL: &str = "iyakki.dev/toolbox";
const POD_USER: u32 = 10001;
const DEADLINE_SECS: u64 = 1800;
/// The most output returned (the last part of it).
const OUT_CAP: usize = 160 * 1024;
const WORK_DIR: &str = ".toolbox";

type Pause = Arc<dyn Fn(Duration) + Send + Sync>;
type Mirrors = Arc<dyn Fn(&Path) -> Vec<String> + Send + Sync>;

pub struct Toolbox {
    access: Arc<dyn KubeAccess>,
    ns: Arc<dyn Fn() -> Result<String, String> + Send + Sync>,
    mirrors: Mirrors,
    pause: Pause,
    work_cap: u64,
    patch_cap: u64,
    busy: Arc<Mutex<BTreeSet<PathBuf>>>,
}

/// Held while a run of one workspace is going; dropping it frees the workspace.
pub struct Hold {
    busy: Arc<Mutex<BTreeSet<PathBuf>>>,
    key: PathBuf,
}

impl Drop for Hold {
    fn drop(&mut self) {
        self.busy.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&self.key);
    }
}

fn one_line(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(300).collect()
}

fn hex(n: u64) -> String {
    format!("{n:016x}")
}

impl Toolbox {
    /// `ns` names the computer's own developer namespace (or why there is none).
    pub fn new(access: Arc<dyn KubeAccess>, ns: Arc<dyn Fn() -> Result<String, String> + Send + Sync>) -> Toolbox {
        Toolbox { access, ns, mirrors: Arc::new(|_| Vec::new()), pause: Arc::new(std::thread::sleep), work_cap: 600 << 20, patch_cap: 2 << 20, busy: Arc::new(Mutex::new(BTreeSet::new())) }
    }

    /// The package mirrors (address blocks) the person allowed for a workspace; none by default.
    pub fn with_mirrors(mut self, f: Mirrors) -> Toolbox {
        self.mirrors = f;
        self
    }

    pub fn with_pause(mut self, f: Pause) -> Toolbox {
        self.pause = f;
        self
    }

    /// The most bytes of workspace files sent in and of patch brought back.
    pub fn with_caps(mut self, work: u64, patch: u64) -> Toolbox {
        self.work_cap = work;
        self.patch_cap = patch;
        self
    }

    /// Take the workspace for one run; a second run of the same folder is refused until this is dropped.
    pub fn hold(&self, ws: &Path) -> Result<Hold, String> {
        let key = std::fs::canonicalize(ws).unwrap_or_else(|_| ws.to_path_buf());
        if !self.busy.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(key.clone()) {
            return Err("a toolbox run of this workspace is already running: wait for it to end".into());
        }
        Ok(Hold { busy: self.busy.clone(), key })
    }

    fn kube<T>(&self, f: impl FnOnce(&dyn KubeRunner) -> T) -> Result<T, String> {
        let mut f = Some(f);
        let mut out = None;
        self.access.with(&mut |k| {
            if let Some(f) = f.take() {
                out = Some(f(k));
            }
        });
        out.ok_or_else(|| "no developer cluster can be reached from here, so nothing was run".to_string())
    }

    fn cluster<T>(&self, f: impl FnOnce(&dyn KubeRunner) -> Result<T, KubeErr>) -> Result<T, String> {
        self.kube(f)?.map_err(|e| one_line(&e.text()))
    }
}

// ------------------------------------------------------------------------------------------------------------------------ what goes in

/// The files of the workspace that go in: tracked and untracked files that git does not ignore (a plain folder: every file), never `.git`, `.toolbox`,
/// a link or a folder. Refused over `cap` bytes.
pub fn select_files(ws: &Path, cap: u64) -> Result<Vec<String>, String> {
    let git = std::process::Command::new("git").arg("-C").arg(ws).args(["ls-files", "-co", "--exclude-standard", "-z"]).output();
    let mut names: Vec<String> = match git {
        Ok(o) if o.status.success() => String::from_utf8_lossy(&o.stdout).split('\0').filter(|n| !n.is_empty()).map(str::to_string).collect(),
        _ => {
            let mut v = Vec::new();
            walk(ws, ws, &mut v);
            v
        }
    };
    names.sort();
    names.dedup();
    let mut total = 0u64;
    let mut out = Vec::new();
    for n in names {
        if n == WORK_DIR || n.starts_with(".toolbox/") || n == ".git" || n.starts_with(".git/") || crate::devmode::kubeload::safe_rel(&n).is_err() {
            continue;
        }
        let Ok(meta) = std::fs::symlink_metadata(ws.join(&n)) else { continue };
        if !meta.is_file() {
            continue;
        }
        total += meta.len();
        if total > cap {
            return Err(format!("the workspace files are too big to send ({} MiB, the cap is {} MiB): nothing was started", total >> 20, cap >> 20));
        }
        out.push(n);
    }
    Ok(out)
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let Ok(t) = e.file_type() else { continue };
        let name = e.file_name().to_string_lossy().into_owned();
        if t.is_dir() {
            if name != ".git" && name != WORK_DIR && name != "target" && name != "node_modules" {
                walk(root, &p, out);
            }
        } else if t.is_file() {
            if let Ok(r) = p.strip_prefix(root) {
                out.push(r.to_string_lossy().into_owned());
            }
        }
    }
}

fn chown_tree(p: &Path) {
    // a device's core is root and hands the tree to the pod's user; a test run is not root and cannot
    if unsafe { libc::geteuid() } != 0 {
        return;
    }
    let c = std::ffi::CString::new(p.as_os_str().to_string_lossy().as_bytes()).unwrap_or_default();
    unsafe { libc::lchown(c.as_ptr(), POD_USER, POD_USER) };
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            if e.file_type().is_ok_and(|t| t.is_dir()) {
                chown_tree(&e.path());
            } else {
                let c = std::ffi::CString::new(e.path().as_os_str().to_string_lossy().as_bytes()).unwrap_or_default();
                unsafe { libc::lchown(c.as_ptr(), POD_USER, POD_USER) };
            }
        }
    }
}

fn copy_in(ws: &Path, files: &[String], dest: &Path) -> Result<(), String> {
    for n in files {
        let rel = crate::devmode::kubeload::safe_rel(n)?;
        let to = dest.join(&rel);
        if let Some(d) = to.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("cannot make room in the claim: {e}"))?;
        }
        std::fs::copy(ws.join(&rel), &to).map_err(|e| format!("cannot copy {n} into the claim: {e}"))?;
    }
    Ok(())
}

// ------------------------------------------------------------------------------------------------------------------------ the objects

fn claim_name(ws: &Path) -> String {
    use std::hash::{Hash, Hasher};
    let canon = std::fs::canonicalize(ws).unwrap_or_else(|_| ws.to_path_buf());
    let mut h = std::collections::hash_map::DefaultHasher::new();
    canon.hash(&mut h);
    let stem: String = canon.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect::<String>().trim_matches('-').chars().take(30).collect();
    let stem = stem.trim_matches('-');
    format!("toolbox-{}{}{}", stem, if stem.is_empty() { "" } else { "-" }, &hex(h.finish())[..8])
}

/// The script of the Job. `run` is plain hex. The root of the claim is `/w` in the pod; a test sets `TB_ROOT`.
pub fn job_script(run: &str) -> String {
    format!(
        r#"set -u
ROOT="${{TB_ROOT:-/w}}"
R="$ROOT/runs/{run}"
export HOME="$ROOT/home"
mkdir -p "$HOME" "$R/out"
export GIT_AUTHOR_NAME=toolbox GIT_AUTHOR_EMAIL=toolbox@localhost GIT_COMMITTER_NAME=toolbox GIT_COMMITTER_EMAIL=toolbox@localhost
git config --global --add safe.directory '*' 2>/dev/null
cd "$R/ws" || {{ echo "the workspace copy is missing in the claim" > "$R/out/err"; exit 0; }}
git init -q . >/dev/null 2>&1
git add -A >/dev/null 2>&1
git commit -q --allow-empty -m 'toolbox start state' >/dev/null 2>&1
bash "$R/cmd.sh" > "$R/out/log" 2>&1 < /dev/null
echo $? > "$R/out/exit"
git add -A -- . ':(exclude){WORK_DIR}' >/dev/null 2>&1
git diff --cached --binary --no-renames --no-color --no-ext-diff HEAD > "$R/out/patch" 2>/dev/null
exit 0
"#
    )
}

fn pod_spec(script: &str, claim: &str) -> Value {
    json!({
        "restartPolicy": "Never", "automountServiceAccountToken": false,
        "securityContext": {"runAsNonRoot": true, "runAsUser": POD_USER, "runAsGroup": POD_USER, "fsGroup": POD_USER, "seccompProfile": {"type": "RuntimeDefault"}},
        "containers": [{
            "name": "tool", "image": IMAGE, "workingDir": "/w", "command": ["/bin/bash", "-c"], "args": [script],
            "env": [{"name": "HOME", "value": "/w/home"}, {"name": "npm_config_cache", "value": "/w/caches/npm"}, {"name": "PIP_CACHE_DIR", "value": "/w/caches/pip"},
                    {"name": "CARGO_HOME", "value": "/w/caches/cargo"}, {"name": "CARGO_TARGET_DIR", "value": "/w/caches/target"}, {"name": "CARGO_TERM_COLOR", "value": "never"},
                    {"name": "CARGO_INCREMENTAL", "value": "0"}, {"name": "TMPDIR", "value": "/tmp"}],
            "resources": {"requests": {"cpu": "500m", "memory": "512Mi"}, "limits": {"cpu": "4", "memory": "8Gi", "ephemeral-storage": "10Gi"}},
            "securityContext": {"allowPrivilegeEscalation": false, "readOnlyRootFilesystem": true, "capabilities": {"drop": ["ALL"]}, "seccompProfile": {"type": "RuntimeDefault"}},
            "volumeMounts": [{"name": "work", "mountPath": "/w"}, {"name": "tmp", "mountPath": "/tmp"}]
        }],
        "volumes": [{"name": "work", "persistentVolumeClaim": {"claimName": claim}}, {"name": "tmp", "emptyDir": {}}]
    })
}

fn job(ns: &str, name: &str, script: &str, claim: &str, deadline: u64) -> Value {
    json!({"apiVersion": "batch/v1", "kind": "Job", "metadata": {"name": name, "namespace": ns, "labels": {LABEL: "true"}},
        "spec": {"backoffLimit": 0, "ttlSecondsAfterFinished": 120, "activeDeadlineSeconds": deadline,
                 "template": {"metadata": {"labels": {LABEL: "true"}}, "spec": pod_spec(script, claim)}}})
}

/// The Job that runs one line. `script` is [`job_script`].
pub fn run_job(ns: &str, name: &str, script: &str, claim: &str) -> Value {
    job(ns, name, script, claim, DEADLINE_SECS)
}

fn claim_object(ns: &str, claim: &str) -> Value {
    json!({"apiVersion": "v1", "kind": "PersistentVolumeClaim", "metadata": {"name": claim, "namespace": ns, "labels": {LABEL: "true"}},
        "spec": {"accessModes": ["ReadWriteOnce"], "resources": {"requests": {"storage": "10Gi"}}}})
}

/// The objects the CORE makes before the pod exists: the namespace's default rules leaving toolbox pods out (the same object the namespace was
/// made with), the deny-all policy for toolbox pods, and one egress policy per allowed mirror list.
pub fn fence(ns: &str, mirrors: &[String]) -> Vec<Value> {
    let mut v: Vec<Value> = crate::devmode::kubedev::bootstrap(ns, "", "").into_iter().filter(|o| o["metadata"]["name"] == "dev-default-deny").collect();
    v.push(json!({"apiVersion": "networking.k8s.io/v1", "kind": "NetworkPolicy", "metadata": {"name": "toolbox-deny-all", "namespace": ns, "labels": {"iyakki.dev/managed": "true"}},
        "spec": {"podSelector": {"matchLabels": {LABEL: "true"}}, "policyTypes": ["Ingress", "Egress"]}}));
    if !mirrors.is_empty() {
        v.push(json!({"apiVersion": "networking.k8s.io/v1", "kind": "NetworkPolicy", "metadata": {"name": "toolbox-mirrors", "namespace": ns, "labels": {"iyakki.dev/managed": "true"}},
            "spec": {"podSelector": {"matchLabels": {LABEL: "true"}}, "policyTypes": ["Egress"], "egress": [{"to": mirrors.iter().map(|m| json!({"ipBlock": {"cidr": m}})).collect::<Vec<_>>()}]}}));
    }
    v
}

// ------------------------------------------------------------------------------------------------------------------------ what comes back

fn unquote(tok: &str) -> String {
    let b = tok.as_bytes();
    if b.len() < 2 || b[0] != b'"' || b[b.len() - 1] != b'"' {
        return tok.to_string();
    }
    let s = &tok[1..tok.len() - 1];
    let mut out: Vec<u8> = Vec::new();
    let mut it = s.bytes().peekable();
    while let Some(c) = it.next() {
        if c != b'\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some(d @ b'0'..=b'7') => {
                let mut n = u32::from(d - b'0');
                for _ in 0..2 {
                    if let Some(&e @ b'0'..=b'7') = it.peek() {
                        n = n * 8 + u32::from(e - b'0');
                        it.next();
                    } else {
                        break;
                    }
                }
                out.push((n & 255) as u8);
            }
            Some(b'n') => out.push(b'\n'),
            Some(b't') => out.push(b'\t'),
            Some(x) => out.push(x),
            None => {}
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn strip_ab(tok: &str) -> String {
    let t = unquote(tok);
    t.strip_prefix("a/").or_else(|| t.strip_prefix("b/")).map(str::to_string).unwrap_or(t)
}

fn path_problem(name: &str, ws: &Path) -> Option<String> {
    if name.is_empty() {
        return Some("an empty path".into());
    }
    if name.contains('\0') || name.contains('\\') {
        return Some(format!("a path with a backslash or NUL ({name:?})"));
    }
    if name.starts_with('/') {
        return Some(format!("an absolute path ({name})"));
    }
    let parts: Vec<&str> = name.split('/').collect();
    if parts.contains(&"..") {
        return Some(format!("a path with `..` ({name})"));
    }
    if parts.iter().any(|p| p.eq_ignore_ascii_case(".git") || p.eq_ignore_ascii_case(WORK_DIR)) {
        return Some(format!("a path inside .git or {WORK_DIR} ({name})"));
    }
    let mut cur = ws.to_path_buf();
    for p in parts {
        cur.push(p);
        if std::fs::symlink_metadata(&cur).is_ok_and(|m| m.file_type().is_symlink()) {
            return Some(format!("a path through a symbolic link of the workspace ({name})"));
        }
    }
    None
}

/// Every reason this patch must not be applied to `ws` (empty: the paths are fine). It reads every line that looks like a header, in a hunk or not, so
/// a header hidden in a hunk cannot slip past; `git apply` is a second line of defence.
pub fn patch_problems(patch: &str, ws: &Path) -> Vec<String> {
    let mut problems: Vec<String> = Vec::new();
    let mut link_section = false;
    let mut check = |n: &str, problems: &mut Vec<String>| {
        if let Some(w) = path_problem(n, ws) {
            problems.push(w);
        }
    };
    for line in patch.split('\n') {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            link_section = false;
            if rest.contains('"') {
                let toks: Vec<&str> = split_quoted(rest);
                if toks.len() != 2 {
                    problems.push(format!("a diff header that cannot be read: {}", line.chars().take(80).collect::<String>()));
                }
                for t in toks {
                    check(&strip_ab(t), &mut problems);
                }
            } else {
                let cands: Vec<usize> = rest.match_indices(" b/").map(|(i, _)| i).collect();
                if cands.is_empty() || !rest.starts_with("a/") {
                    problems.push(format!("a diff header that cannot be read: {}", line.chars().take(80).collect::<String>()));
                }
                for i in cands {
                    check(&rest[2..i], &mut problems);
                    check(&rest[i + 3..], &mut problems);
                }
            }
        } else if (line.starts_with("--- ") || line.starts_with("+++ ")) && !line.starts_with("--- /dev/null") && !line.starts_with("+++ /dev/null") {
            let tok = line[4..].split('\t').next().unwrap_or("");
            check(&strip_ab(tok), &mut problems);
        } else if let Some(r) = ["rename from ", "rename to ", "copy from ", "copy to "].iter().find_map(|p| line.strip_prefix(p)) {
            check(&unquote(r), &mut problems);
        } else if line.starts_with("new file mode 120000") || line.starts_with("new mode 120000") || line.starts_with("old mode 120000") {
            link_section = true;
        } else if link_section && line.starts_with('+') && !line.starts_with("+++") {
            let t = &line[1..];
            if t.starts_with('/') || t.split('/').any(|p| p == "..") {
                problems.push(format!("a symbolic link that points outside the workspace ({t})"));
            }
        }
    }
    problems.dedup();
    let mut seen = BTreeSet::new();
    problems.retain(|p| seen.insert(p.clone()));
    problems
}

fn split_quoted(s: &str) -> Vec<&str> {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < b.len() {
        if b[i] == b' ' {
            i += 1;
            continue;
        }
        let start = i;
        if b[i] == b'"' {
            i += 1;
            while i < b.len() && b[i] != b'"' {
                i += if b[i] == b'\\' { 2 } else { 1 };
            }
            i += 1;
        } else {
            while i < b.len() && b[i] != b' ' {
                i += 1;
            }
        }
        out.push(&s[start..i.min(b.len())]);
    }
    out
}

/// Apply the patch to the workspace; `[]` when it was applied (or empty), else the sentences. A refused patch is kept in `.toolbox/` and nothing changes.
fn apply_patch(patch: &[u8], ws: &Path, stamp: &str) -> Vec<String> {
    if patch.iter().all(u8::is_ascii_whitespace) {
        return vec![];
    }
    let keep = || -> String {
        let _ = std::fs::create_dir_all(ws.join(WORK_DIR));
        let rel = format!("{WORK_DIR}/rejected-{stamp}.patch");
        let _ = std::fs::write(ws.join(&rel), patch);
        rel
    };
    let problems = patch_problems(&String::from_utf8_lossy(patch), ws);
    if !problems.is_empty() {
        let mut p = problems;
        p.push(format!("the patch is saved as {} and nothing was changed", keep()));
        return p;
    }
    let prefix = std::process::Command::new("git").arg("-C").arg(ws).args(["rev-parse", "--show-prefix"]).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
    let git = |extra: &[&str]| -> Result<std::process::Output, String> {
        use std::io::Write;
        let mut c = std::process::Command::new("git");
        c.arg("-C").arg(ws).args(["apply", "--whitespace=nowarn"]);
        if !prefix.is_empty() {
            c.arg(format!("--directory={}", prefix.trim_end_matches('/')));
        }
        let mut child = c.args(extra).arg("-").stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn().map_err(|e| format!("git could not be run: {e}"))?;
        let mut stdin = child.stdin.take().ok_or("no input for git")?;
        let data = patch.to_vec();
        let w = std::thread::spawn(move || {
            let _ = stdin.write_all(&data);
        });
        let out = child.wait_with_output().map_err(|e| e.to_string())?;
        let _ = w.join();
        Ok(out)
    };
    match git(&["--check"]) {
        Ok(o) if o.status.success() => {}
        Ok(o) => return vec![format!("git apply refused the patch: {} (the workspace changed meanwhile?)", one_line(&String::from_utf8_lossy(&o.stderr))), format!("the patch is saved as {} and nothing was changed", keep())],
        Err(e) => return vec![e],
    }
    match git(&[]) {
        Ok(o) if o.status.success() => vec![],
        Ok(o) => vec![format!("git apply failed: {}", one_line(&String::from_utf8_lossy(&o.stderr))), format!("the patch is saved as {}", keep())],
        Err(e) => vec![e],
    }
}

// ------------------------------------------------------------------------------------------------------------------------ the run

fn new_run_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    let mut h = std::collections::hash_map::DefaultHasher::new();
    use std::hash::{Hash, Hasher};
    (t, std::process::id(), N.fetch_add(1, Ordering::SeqCst)).hash(&mut h);
    hex(h.finish())[..12].to_string()
}

fn tail(bytes: &[u8]) -> String {
    if bytes.len() <= OUT_CAP {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    let cut = bytes.len() - OUT_CAP;
    format!("[output cut: the first {cut} bytes are left out]\n{}", String::from_utf8_lossy(&bytes[cut..]))
}

impl Runner for Toolbox {
    fn run(&self, workspace: &Path, _namespace: &str, line: &str) -> Result<RunOut, String> {
        let _hold = self.hold(workspace)?;
        let ns = (self.ns)()?;
        // 1. the cluster and the namespace, before anything is made
        if !self.kube(|k| k.installed())? {
            return Err("no developer cluster is installed on this computer (Settings, Linux / dev cluster), so nothing was run".into());
        }
        let exists = self.cluster(|k| k.namespace(&ns))?.is_some();
        if !exists {
            return Err(format!("the developer namespace {ns} does not exist yet (pair this computer's developer mode first), so nothing was run"));
        }
        let files = select_files(workspace, self.work_cap)?;
        let (claim, run) = (claim_name(workspace), new_run_id());
        if !dns_label(&claim) {
            return Err("this workspace's folder name cannot make a claim name, so nothing was run".into());
        }
        let mirrors = (self.mirrors)(workspace);
        // 2. the fence, then the claim
        let fenced = fence(&ns, &mirrors);
        self.cluster(|k| k.apply_core(&fenced))?;
        self.cluster(|k| k.apply(&ns, &[claim_object(&ns, &claim)], false).map(|_| ()))?;
        let dir = self.bound_dir(&ns, &claim, &run)?;
        let run_dir = dir.join("runs").join(&run);
        let result = self.in_claim(&ns, &claim, &run, &dir, &run_dir, workspace, &files, line);
        // 6. whatever happened: the Job and the run folder go, the claim stays
        let job_name = format!("tb-run-{run}");
        let _ = self.kube(|k| k.delete(&ns, "Job", &job_name));
        let _ = std::fs::remove_dir_all(&run_dir);
        result
    }
}

impl Toolbox {
    /// The folder of the bound claim; the first time a tiny pod binds it (the cluster makes the volume when a pod first mounts the claim).
    fn bound_dir(&self, ns: &str, claim: &str, run: &str) -> Result<PathBuf, String> {
        let bound = |me: &Toolbox| me.cluster(|k| k.get(ns, "PersistentVolumeClaim", Some(claim))).map(|c| c["spec"]["volumeName"].as_str().is_some_and(|v| !v.is_empty()));
        if !bound(self)? {
            let name = format!("tb-bind-{run}");
            let j = job(ns, &name, "true", claim, 300);
            let checked = crate::devmode::kubecheck::check(ns, &j.to_string())?;
            self.cluster(|k| k.apply(ns, &checked.objects, true).map(|_| ()))?;
            let ended = self.await_job(ns, &name, 120);
            let _ = self.kube(|k| k.delete(ns, "Job", &name));
            ended.map_err(|e| format!("the claim of this workspace could not be bound: {e}"))?;
        }
        let dir = self.cluster(|k| k.pvc_dir(ns, claim))?;
        for d in ["runs", "home", "caches"] {
            std::fs::create_dir_all(dir.join(d)).map_err(|e| format!("cannot prepare the claim: {e}"))?;
        }
        chown_tree(&dir.join("home"));
        chown_tree(&dir.join("caches"));
        chown_tree(&dir.join("runs"));
        Ok(dir)
    }

    fn await_job(&self, ns: &str, name: &str, secs: u64) -> Result<(), String> {
        let mut waited = 0u64;
        loop {
            let j = self.cluster(|k| k.get(ns, "Job", Some(name)))?;
            if j["status"]["succeeded"].as_u64().unwrap_or(0) > 0 {
                return Ok(());
            }
            if j["status"]["failed"].as_u64().unwrap_or(0) > 0 {
                return Err("the pod failed".into());
            }
            if waited >= secs {
                return Err(format!("it did not finish in {secs} s"));
            }
            (self.pause)(Duration::from_secs(2));
            waited += 2;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn in_claim(&self, ns: &str, claim: &str, run: &str, dir: &Path, run_dir: &Path, workspace: &Path, files: &[String], line: &str) -> Result<RunOut, String> {
        // 3. copy in
        std::fs::create_dir_all(run_dir.join("ws")).map_err(|e| format!("cannot make room in the claim: {e}"))?;
        copy_in(workspace, files, &run_dir.join("ws"))?;
        std::fs::write(run_dir.join("cmd.sh"), format!("{line}\n")).map_err(|e| format!("cannot write the command: {e}"))?;
        chown_tree(run_dir);
        let _ = dir;
        // 4. the Job
        let name = format!("tb-run-{run}");
        let j = run_job(ns, &name, &job_script(run), claim);
        let checked = crate::devmode::kubecheck::check(ns, &j.to_string())?;
        self.cluster(|k| k.apply(ns, &checked.objects, true).map(|_| ()))?;
        self.await_job(ns, &name, DEADLINE_SECS + 60).map_err(|e| format!("the toolbox pod did not finish ({e}), so the command's result is unknown"))?;
        // 5. patch out (the pod has ended, so the folder may be read)
        let dir = self.cluster(|k| k.pvc_dir(ns, claim))?;
        let out = dir.join("runs").join(run).join("out");
        if let Ok(e) = std::fs::read_to_string(out.join("err")) {
            return Err(one_line(&e));
        }
        let exit: i32 = std::fs::read_to_string(out.join("exit")).ok().and_then(|t| t.trim().parse().ok()).ok_or("the toolbox pod ended without an exit code, so the command's result is unknown")?;
        let mut text = tail(&std::fs::read(out.join("log")).unwrap_or_default());
        let patch = std::fs::read(out.join("patch")).unwrap_or_default();
        if patch.len() as u64 > self.patch_cap {
            text.push_str(&format!("\n[the change is too big to bring back ({} bytes, the cap is {} bytes): nothing was applied]", patch.len(), self.patch_cap));
        } else {
            let stamp = format!("{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()));
            for p in apply_patch(&patch, workspace, &stamp) {
                text.push_str(&format!("\n[{p}]"));
            }
        }
        Ok(RunOut { output: text, exit })
    }
}

// ------------------------------------------------------------------------------------------------------------------------ the core's own seam

fn slot() -> &'static Mutex<Option<Arc<dyn KubeAccess>>> {
    static S: OnceLock<Mutex<Option<Arc<dyn KubeAccess>>>> = OnceLock::new();
    S.get_or_init(|| Mutex::new(None))
}

/// The core hands over this computer's cluster access once its services are up.
pub fn set_access(a: Arc<dyn KubeAccess>) {
    *slot().lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(a);
}

/// The runner of the chat tool: the installed cluster access, this computer's own developer namespace, the mirrors the person allowed for the workspace
/// (read from `dm_dir`). Without an access it says so in one line.
pub fn global_runner(dm_dir: &Path) -> GlobalRunner {
    GlobalRunner { dm_dir: dm_dir.to_path_buf() }
}

pub struct GlobalRunner {
    dm_dir: PathBuf,
}

impl Runner for GlobalRunner {
    fn run(&self, workspace: &Path, namespace: &str, line: &str) -> Result<RunOut, String> {
        let Some(access) = slot().lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone() else {
            return Err("no developer cluster is connected to this computer's core yet, so nothing was run".into());
        };
        let dir = self.dm_dir.clone();
        let tb = Toolbox::new(access, Arc::new(|| crate::devmode::kubedev::namespace_for(&iyakki_core_local::machinefacts::hostname(""))))
            .with_mirrors(Arc::new(move |w| crate::devmode::toolboxmap::ToolboxStore::open(&dir).get(w).map(|c| c.package_mirrors).unwrap_or_default()));
        tb.run(workspace, namespace, line)
    }
}

#[cfg(test)]
#[path = "toolbox_run_tests.rs"]
pub(crate) mod tests;
