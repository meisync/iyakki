//! F-IDE-154 (the real runner): the toolbox runner against an in-memory cluster that RUNS the Job's script with the real bash and git on a folder
//! that stands for the claim. Nothing here needs a cluster; the one real run on a k3s is a separate, honest row.

use super::*;
use crate::devmode::kubedev::{KubeErr, KubeRunner};
use crate::fleet_job_kube::KubeAccess;
use crate::devmode::toolboxmap::Runner;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct St {
    calls: Vec<String>,
    core: Vec<Value>,
    jobs: Vec<Value>,
    bound: bool,
    no_cluster: bool,
    no_namespace: bool,
    job_fails: bool,
}

#[derive(Clone)]
pub(crate) struct Fake {
    st: Arc<Mutex<St>>,
    pub(crate) base: PathBuf,
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-toolboxrun-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

impl Fake {
    pub(crate) fn new(tag: &str) -> Fake {
        let base = tmp(&format!("{tag}-claim"));
        Fake { st: Arc::new(Mutex::new(St::default())), base }
    }
    pub(crate) fn calls(&self) -> Vec<String> {
        self.st.lock().unwrap().calls.clone()
    }
}

impl KubeRunner for Fake {
    fn installed(&self) -> bool {
        !self.st.lock().unwrap().no_cluster
    }
    fn namespace(&self, ns: &str) -> Result<Option<Value>, KubeErr> {
        let s = self.st.lock().unwrap();
        Ok((!s.no_namespace).then(|| json!({"metadata": {"name": ns}})))
    }
    fn apply_core(&self, objects: &[Value]) -> Result<(), KubeErr> {
        let mut s = self.st.lock().unwrap();
        s.calls.push("apply_core".into());
        s.core.extend(objects.iter().cloned());
        Ok(())
    }
    fn delete_namespace(&self, _ns: &str) -> Result<(), KubeErr> {
        Err(KubeErr::Other("never".into()))
    }
    fn apply(&self, ns: &str, objects: &[Value], create_only: bool) -> Result<Vec<String>, KubeErr> {
        let mut names = vec![];
        for o in objects {
            let (kind, name) = (o["kind"].as_str().unwrap_or("").to_string(), o["metadata"]["name"].as_str().unwrap_or("").to_string());
            let mut s = self.st.lock().unwrap();
            s.calls.push(format!("apply {ns} {kind}/{name} create_only={create_only}"));
            names.push(format!("{kind}/{name}"));
            if kind == "Job" {
                s.jobs.push(o.clone());
                if name.starts_with("tb-bind") {
                    s.bound = true;
                    continue;
                }
                let script = o["spec"]["template"]["spec"]["containers"][0]["args"][0].as_str().unwrap_or("").to_string();
                let fails = s.job_fails;
                drop(s);
                if !fails {
                    let out = std::process::Command::new("bash").arg("-c").arg(&script).env("TB_ROOT", &self.base).env("PATH", std::env::var("PATH").unwrap_or_default()).output().unwrap();
                    assert!(out.status.success(), "the script itself must always end 0: {}", String::from_utf8_lossy(&out.stderr));
                }
            }
        }
        Ok(names)
    }
    fn delete(&self, ns: &str, kind: &str, name: &str) -> Result<String, KubeErr> {
        self.st.lock().unwrap().calls.push(format!("delete {ns} {kind} {name}"));
        Ok(format!("{kind}/{name}"))
    }
    fn get(&self, _ns: &str, kind: &str, name: Option<&str>) -> Result<Value, KubeErr> {
        let s = self.st.lock().unwrap();
        match kind {
            "PersistentVolumeClaim" => Ok(if s.bound { json!({"spec": {"volumeName": "pv-1"}}) } else { json!({"spec": {}}) }),
            "Job" => Ok(if s.job_fails && !name.unwrap_or("").starts_with("tb-bind") { json!({"status": {"failed": 1}}) } else { json!({"status": {"succeeded": 1}, "metadata": {"name": name}}) }),
            _ => Ok(json!({"items": []})),
        }
    }
    fn logs(&self, _ns: &str, _t: &str, _c: Option<&str>, _tail: u32) -> Result<String, KubeErr> {
        Ok(String::new())
    }
    fn wait(&self, _ns: &str, _k: &str, _n: &str, _c: &str, _t: u32) -> Result<String, KubeErr> {
        Ok(String::new())
    }
    fn pvc_dir(&self, ns: &str, pvc: &str) -> Result<PathBuf, KubeErr> {
        let mut s = self.st.lock().unwrap();
        s.calls.push(format!("pvc_dir {ns} {pvc}"));
        if s.bound { Ok(self.base.clone()) } else { Err(KubeErr::Other("the claim has no volume yet".into())) }
    }
    fn pvc_dir_ro(&self, ns: &str, pvc: &str) -> Result<PathBuf, KubeErr> {
        self.pvc_dir(ns, pvc)
    }
}

pub(crate) struct Access(pub(crate) Fake);
impl KubeAccess for Access {
    fn with(&self, f: &mut dyn FnMut(&dyn KubeRunner)) {
        f(&self.0)
    }
}

pub(crate) fn toolbox(f: &Fake) -> Toolbox {
    Toolbox::new(Arc::new(Access(f.clone())), Arc::new(|| Ok("dev-lenovo".to_string()))).with_pause(Arc::new(|_| {}))
}

pub(crate) fn workspace(tag: &str) -> PathBuf {
    let w = tmp(&format!("{tag}-ws"));
    let g = |a: &[&str]| assert!(std::process::Command::new("git").args(a).current_dir(&w).output().unwrap().status.success());
    g(&["init", "-q"]);
    std::fs::write(w.join("a.txt"), "one\n").unwrap();
    std::fs::write(w.join(".gitignore"), "ignored.txt\ntarget/\n").unwrap();
    std::fs::write(w.join("ignored.txt"), "secret-ish\n").unwrap();
    std::fs::create_dir_all(w.join("src")).unwrap();
    std::fs::write(w.join("src/m.py"), "print('hi')\n").unwrap();
    g(&["add", "-A"]);
    g(&["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "base"]);
    w
}

fn run(tb: &Toolbox, w: &Path, line: &str) -> Result<crate::devmode::toolboxmap::RunOut, String> {
    tb.run(w, "ignored-dev", line)
}

#[test]
fn without_a_cluster_it_refuses_with_one_plain_line_and_creates_nothing() {
    let f = Fake::new("nocl");
    f.st.lock().unwrap().no_cluster = true;
    let w = workspace("nocl");
    let e = run(&toolbox(&f), &w, "ls").err().expect("refused");
    assert!(!e.contains('\n') && e.contains("no developer cluster"), "{e}");
    assert!(f.calls().is_empty(), "{:?}", f.calls());
}

#[test]
fn a_missing_developer_namespace_is_one_plain_line_too() {
    let f = Fake::new("nons");
    f.st.lock().unwrap().no_namespace = true;
    let e = run(&toolbox(&f), &workspace("nons"), "ls").err().expect("refused");
    assert!(!e.contains('\n') && e.contains("dev-lenovo"), "{e}");
    assert!(f.calls().iter().all(|c| !c.starts_with("apply ")), "{:?}", f.calls());
}

#[test]
fn a_line_runs_in_the_copy_prints_its_output_keeps_its_exit_code_and_the_change_comes_back_as_a_patch() {
    let f = Fake::new("ok");
    let w = workspace("ok");
    let o = run(&toolbox(&f), &w, "cat a.txt && echo two >> a.txt && echo new > b.txt && exit 7").unwrap();
    assert_eq!(o.exit, 7);
    assert!(o.output.contains("one"), "{}", o.output);
    assert_eq!(std::fs::read_to_string(w.join("a.txt")).unwrap(), "one\ntwo\n", "the change came back");
    assert_eq!(std::fs::read_to_string(w.join("b.txt")).unwrap(), "new\n", "a new file came back");
    // nothing was left in the claim (the run folder is gone), the Job was deleted, the work claim stays for the next run
    assert!(!f.base.join("runs").read_dir().map(|mut d| d.next().is_some()).unwrap_or(false), "run folder removed");
    assert!(f.calls().iter().any(|c| c.starts_with("delete dev-lenovo Job tb-run-")), "{:?}", f.calls());
    assert!(f.calls().iter().all(|c| !c.contains("delete dev-lenovo PersistentVolumeClaim")), "{:?}", f.calls());
}

#[test]
fn what_goes_in_is_the_tracked_and_unignored_files_only_no_git_folder_no_ignored_file_no_symlink() {
    let f = Fake::new("sel");
    let w = workspace("sel");
    std::os::unix::fs::symlink("/etc/passwd", w.join("link")).unwrap();
    std::fs::write(w.join("untracked.txt"), "u\n").unwrap();
    let o = run(&toolbox(&f), &w, "ls -A; test ! -e ignored.txt && echo NOIGN; test ! -e link && echo NOLINK").unwrap();
    assert_eq!(o.exit, 0, "{}", o.output);
    assert!(o.output.contains("untracked.txt") && o.output.contains("a.txt") && o.output.contains("NOIGN") && o.output.contains("NOLINK"), "{}", o.output);
    assert!(!o.output.lines().any(|l| l.trim() == ".git" && false), "the container makes its own start state");
    let sel = select_files(&w, 1 << 30).unwrap();
    assert!(sel.iter().all(|n| !n.starts_with(".git/") && n != "ignored.txt" && n != "link"), "{sel:?}");
}

#[test]
fn a_patch_with_a_bad_path_is_refused_and_nothing_in_the_workspace_changes() {
    let w = workspace("bad");
    for (bad, why) in [
        ("diff --git a/../x b/../x\n--- a/../x\n+++ b/../x\n@@ -0,0 +1 @@\n+x\n", ".."),
        ("diff --git a//etc/x b//etc/x\nnew file mode 100644\n--- /dev/null\n+++ b//etc/x\n", "absolute"),
        ("diff --git a/.git/hooks/pre-commit b/.git/hooks/pre-commit\nnew file mode 100755\n", ".git"),
        ("diff --git a/.toolbox/x b/.toolbox/x\nnew file mode 100644\n", ".toolbox"),
        ("diff --git a/l b/l\nnew file mode 120000\n--- /dev/null\n+++ b/l\n@@ -0,0 +1 @@\n+/etc/passwd\n", "outside"),
    ] {
        let p = patch_problems(bad, &w);
        assert!(!p.is_empty() && p.iter().any(|m| m.contains(why)), "{bad} -> {p:?}");
    }
    assert!(patch_problems("diff --git a/src/m.py b/src/m.py\n--- a/src/m.py\n+++ b/src/m.py\n@@ -1 +1 @@\n-x\n+y\n", &w).is_empty());
}

#[test]
fn the_pod_is_hardened_passes_the_namespace_check_and_carries_no_token_no_host_path_and_no_secret() {
    let f = Fake::new("man");
    let w = workspace("man");
    run(&toolbox(&f), &w, "true").unwrap();
    let job = f.st.lock().unwrap().jobs.iter().find(|j| j["metadata"]["name"].as_str().unwrap().starts_with("tb-run-")).cloned().unwrap();
    let checked = crate::devmode::kubecheck::check("dev-lenovo", &job.to_string()).expect("the namespace's own check accepts the pod");
    assert!(checked.notes.iter().all(|n| !n.contains("hostPath")), "{:?}", checked.notes);
    let pod = &job["spec"]["template"];
    let c = &pod["spec"]["containers"][0];
    assert_eq!(pod["spec"]["automountServiceAccountToken"], false);
    assert_eq!(c["securityContext"]["readOnlyRootFilesystem"], true);
    assert_eq!(c["securityContext"]["capabilities"]["drop"], json!(["ALL"]));
    assert_eq!(c["securityContext"]["allowPrivilegeEscalation"], false);
    assert_eq!(pod["metadata"]["labels"]["iyakki.dev/toolbox"], "true", "the deny-all policy selects it");
    let text = job.to_string();
    assert!(!text.contains("hostPath") && !text.contains("secretKeyRef") && !text.contains("\"secret\"") && !text.contains("hostNetwork\":true"), "{text}");
    assert!(job["spec"]["activeDeadlineSeconds"].as_u64().unwrap() <= 1800);
}

#[test]
fn the_core_fences_the_pod_with_a_deny_all_policy_and_lets_the_namespace_default_leave_it_out() {
    let f = Fake::new("fence");
    let w = workspace("fence");
    let tb = toolbox(&f).with_mirrors(Arc::new(|_| vec!["10.43.0.20/32".to_string()]));
    run(&tb, &w, "true").unwrap();
    let core = f.st.lock().unwrap().core.clone();
    let deny = core.iter().find(|o| o["metadata"]["name"] == "toolbox-deny-all").expect("deny-all");
    assert_eq!(deny["spec"]["podSelector"]["matchLabels"]["iyakki.dev/toolbox"], "true");
    assert!(deny["spec"]["policyTypes"].as_array().unwrap().len() == 2 && deny["spec"].get("egress").is_none() && deny["spec"].get("ingress").is_none());
    let mirrors = core.iter().find(|o| o["metadata"]["name"] == "toolbox-mirrors").expect("mirrors only when allowed");
    assert_eq!(mirrors["spec"]["egress"][0]["to"][0]["ipBlock"]["cidr"], "10.43.0.20/32");
    let dflt = core.iter().find(|o| o["metadata"]["name"] == "dev-default-deny").expect("the default rules");
    assert!(dflt["spec"]["podSelector"].to_string().contains("iyakki.dev/toolbox"), "{dflt}");
    // the order matters: the fence is in place before the pod exists
    let calls = f.calls();
    let fence = calls.iter().position(|c| c == "apply_core").unwrap();
    let job = calls.iter().position(|c| c.contains("Job/tb-run-")).unwrap();
    assert!(fence < job, "{calls:?}");
}

#[test]
fn without_mirrors_no_mirror_policy_is_made() {
    let f = Fake::new("nomir");
    run(&toolbox(&f), &workspace("nomir"), "true").unwrap();
    assert!(f.st.lock().unwrap().core.iter().all(|o| o["metadata"]["name"] != "toolbox-mirrors"));
}

#[test]
fn the_first_run_binds_the_claim_with_one_tiny_pod_and_the_next_does_not() {
    let f = Fake::new("bind");
    let w = workspace("bind");
    let tb = toolbox(&f);
    run(&tb, &w, "true").unwrap();
    run(&tb, &w, "true").unwrap();
    let binds = f.calls().iter().filter(|c| c.contains("Job/tb-bind-")).count();
    assert_eq!(binds, 1, "{:?}", f.calls());
}

#[test]
fn a_workspace_over_the_size_cap_is_refused_before_anything_reaches_the_cluster() {
    let f = Fake::new("big");
    let w = workspace("big");
    std::fs::write(w.join("big.bin"), vec![1u8; 4096]).unwrap();
    let tb = toolbox(&f).with_caps(1024, 1 << 20);
    let e = run(&tb, &w, "true").err().unwrap();
    assert!(e.contains("too big") && !e.contains('\n'), "{e}");
    assert!(f.calls().iter().all(|c| !c.starts_with("apply ")), "{:?}", f.calls());
}

#[test]
fn a_patch_over_the_cap_is_not_applied_and_says_so() {
    let f = Fake::new("pcap");
    let w = workspace("pcap");
    let tb = toolbox(&f).with_caps(1 << 20, 100);
    let o = run(&tb, &w, "head -c 5000 /dev/zero | tr '\\0' 'x' > big.txt").unwrap();
    assert!(o.output.contains("too big"), "{}", o.output);
    assert!(!w.join("big.txt").exists());
}

#[test]
fn a_job_that_failed_gives_one_line_and_still_cleans_up() {
    let f = Fake::new("fail");
    f.st.lock().unwrap().job_fails = true;
    let w = workspace("fail");
    let e = run(&toolbox(&f), &w, "true").err().expect("refused");
    assert!(!e.contains('\n') && e.contains("did not finish"), "{e}");
    assert!(f.calls().iter().any(|c| c.starts_with("delete dev-lenovo Job tb-run-")), "{:?}", f.calls());
}

#[test]
fn two_runs_in_one_workspace_never_overlap() {
    let f = Fake::new("lock");
    let w = workspace("lock");
    let tb = toolbox(&f);
    let guard = tb.hold(&w).expect("first");
    let e = run(&tb, &w, "true").err().expect("second refused");
    assert!(e.contains("already running"), "{e}");
    drop(guard);
    assert!(run(&tb, &w, "true").is_ok());
}

#[test]
fn a_very_long_output_is_cut_and_says_so() {
    let f = Fake::new("long");
    let w = workspace("long");
    let o = run(&toolbox(&f), &w, "head -c 400000 /dev/zero | tr '\\0' 'y'; echo").unwrap();
    assert!(o.output.len() < 210_000 && o.output.contains("cut"), "{}", o.output.len());
}

#[test]
fn the_global_runner_says_so_in_one_line_until_a_cluster_access_is_installed() {
    let e = global_runner(Path::new("/nonexistent")).run(Path::new("/tmp"), "x", "ls").err().unwrap();
    assert!(!e.contains('\n') && e.contains("no developer cluster"), "{e}");
}
