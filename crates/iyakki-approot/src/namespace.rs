//! F-SDK-9103: a Linux app gets its root by a bind mount. WHAT: [`BindPlan`] is the ordered list of mount steps a launcher runs INSIDE a new mount namespace of the app's process
//! so that `/` is the app's own root (`<home>/.data/<appid>/`) plus a few read-only system folders, and the person's home, other apps' roots and the retention list are not
//! there at all; [`setup`] runs the plan over a [`NsKernel`]. WHY a plan and a fake: the pure checks (which paths may be bound, in which order, read-only or not) decide the
//! security and are tested here without a device; the real `NsKernel` is a few system calls and a run on a machine (see the row's Manual). HOW to remove: delete this file,
//! its `mod` line and `tests_ns.rs`.
//!
//! Stricter choices (the plan was silent): only the system folders in [`SYSTEM_RO`] are bound and always read-only (`ro,nosuid,nodev`); the app's root is bound `rw,nosuid,nodev`
//! (`noexec` when the caller says so); the new root is a folder in the core's runtime area, never inside the person's home; a root that is a link, or does not exist, is refused;
//! every step is undone in reverse order when a later one fails (the mount namespace dies with the process, so the undo is for a launcher that keeps the namespace).

use super::*;

/// The system folders an app program may read (never written). A folder missing on this machine is skipped, not an error.
pub const SYSTEM_RO: [&str; 6] = ["/usr", "/lib", "/lib64", "/bin", "/sbin", "/etc/ssl"];

/// One mount step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NsStep {
    /// New mount namespace (`unshare(CLONE_NEWNS)`) and every mount made private, so nothing leaks to or from the machine.
    Unshare,
    /// `mount --bind <from> <to>` with these options (`ro`, `nosuid`, `nodev`, `noexec`; a read-only bind is remounted read-only after).
    Bind { from: PathBuf, to: PathBuf, options: String },
    /// A fresh `tmpfs` (the app's `/tmp`) of this many bytes.
    Tmpfs { at: PathBuf, bytes: u64 },
    /// `chroot`/`pivot_root` into the new root, the old root is dropped (no way back).
    EnterRoot { new_root: PathBuf },
}

/// Why a plan was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NsError {
    BadId,
    /// The app has no root folder yet.
    NoRoot,
    /// The root is a link or not a folder.
    NotAFolder,
    /// The place the new root would go is inside the person's home (a bind inside the home could expose it).
    RuntimeInsideHome,
    /// A step failed; the steps before it were undone.
    Step(String),
}

impl std::fmt::Display for NsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NsError::BadId => write!(f, "The app id is not a plain name."),
            NsError::NoRoot => write!(f, "The app has no folder of its own yet."),
            NsError::NotAFolder => write!(f, "The app's folder is not a plain folder."),
            NsError::RuntimeInsideHome => write!(f, "The place for the app's root must be outside the home."),
            NsError::Step(s) => write!(f, "{s}"),
        }
    }
}

/// The steps for one app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BindPlan {
    pub app: String,
    pub new_root: PathBuf,
    pub steps: Vec<NsStep>,
}

/// What a namespace needs from the kernel; each call returns a sentence on failure.
pub trait NsKernel {
    fn unshare(&mut self) -> Result<(), String>;
    fn bind(&mut self, from: &Path, to: &Path, options: &str) -> Result<(), String>;
    fn tmpfs(&mut self, at: &Path, bytes: u64) -> Result<(), String>;
    fn enter_root(&mut self, new_root: &Path) -> Result<(), String>;
    /// Undo one bind or tmpfs (only called for steps before the first failure, newest first).
    fn unmount(&mut self, at: &Path) -> Result<(), String>;
}

impl Roots {
    /// Plan the namespace of `app`: `runtime` is the core's runtime folder (outside the home), `system_present` says which of [`SYSTEM_RO`] exist on this machine, `exec` whether the app may run programs
    /// from its own root (`noexec` is the default and the stricter choice), `tmp_bytes` the size of its `/tmp`.
    pub fn bind_plan(&self, app: &str, runtime: &Path, system_present: &[&str], exec: bool, tmp_bytes: u64) -> Result<BindPlan, NsError> {
        if !id_ok(app) {
            return Err(NsError::BadId);
        }
        let home = self.base.parent().unwrap_or(&self.base);
        if runtime.starts_with(home) || runtime.starts_with(&self.base) {
            return Err(NsError::RuntimeInsideHome);
        }
        let root = self.live(app);
        match std::fs::symlink_metadata(&root) {
            Err(_) => return Err(NsError::NoRoot),
            Ok(m) if !m.is_dir() => return Err(NsError::NotAFolder),
            Ok(_) => {}
        }
        let new_root = runtime.join("approot").join(app);
        let mut steps = vec![NsStep::Unshare];
        // the app's own root is `/` of the new root
        steps.push(NsStep::Bind { from: root, to: new_root.clone(), options: format!("rw,nosuid,nodev{}", if exec { "" } else { ",noexec" }) });
        for sys in SYSTEM_RO.iter().filter(|s| system_present.contains(s)) {
            steps.push(NsStep::Bind { from: PathBuf::from(sys), to: new_root.join(sys.trim_start_matches('/')), options: "ro,nosuid,nodev".into() });
        }
        steps.push(NsStep::Tmpfs { at: new_root.join("tmp"), bytes: tmp_bytes });
        steps.push(NsStep::EnterRoot { new_root: new_root.clone() });
        Ok(BindPlan { app: app.to_string(), new_root, steps })
    }
}

/// Run the plan. A step that fails undoes the binds and tmpfs before it (newest first) and says which step failed.
pub fn setup(plan: &BindPlan, k: &mut dyn NsKernel) -> Result<(), NsError> {
    let mut mounted: Vec<PathBuf> = Vec::new();
    for (n, step) in plan.steps.iter().enumerate() {
        let r = match step {
            NsStep::Unshare => k.unshare(),
            NsStep::Bind { from, to, options } => k.bind(from, to, options).inspect(|_| mounted.push(to.clone())),
            NsStep::Tmpfs { at, bytes } => k.tmpfs(at, *bytes).inspect(|_| mounted.push(at.clone())),
            NsStep::EnterRoot { new_root } => k.enter_root(new_root),
        };
        if let Err(e) = r {
            for at in mounted.iter().rev() {
                let _ = k.unmount(at);
            }
            return Err(NsError::Step(format!("step {} of {} ({}) failed: {e}", n + 1, plan.steps.len(), plan.app)));
        }
    }
    Ok(())
}
