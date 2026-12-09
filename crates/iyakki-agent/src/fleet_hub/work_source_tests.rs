//! The source bundle of a fleet job travels from the work master to the worker over the fleet channel (F-FLEET-47, D-FLEET-5). The rig is the one
//! of `work_wire_tests`: a master and hosts over real loopback sockets; a real Git repository makes the bundle; the runner is a probe that asks
//! for the source the way the cluster runner does.

use std::sync::{Arc, Mutex};

use iyakki_work_model::*;

use super::*;
use crate::fleet_hub::work_wire_tests::{job_item, offered, rig_with, start_host, Rig};
use crate::fleet_job::{Caps as JobCaps, JobRunner, JobSpec, Quota, RunState};
use crate::fleet_job_source::{BundleSource, ChannelBundles};

fn git(dir: &Path, args: &[&str]) -> String {
    let o = std::process::Command::new("git").current_dir(dir).args(["-c", "user.name=T", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

/// A repository with two commits; the commit the job names is the first.
fn repo(tag: &str) -> (PathBuf, String) {
    let dir = crate::testdir::outside_project("fleetsrc", tag);
    std::fs::create_dir_all(&dir).unwrap();
    git(&dir, &["init", "-q", "-b", "main"]);
    std::fs::write(dir.join("hello.txt"), "the source of the job\n").unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "first"]);
    let first = git(&dir, &["rev-parse", "HEAD"]);
    std::fs::write(dir.join("later.txt"), "not in the job\n").unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "second"]);
    (dir, first)
}

fn sha_of(b: &[u8]) -> String {
    use sha2::{Digest as _, Sha256};
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

/// A runner that, when started, asks the channel for the source of its job as the cluster runner does, and keeps the answer.
struct Probe {
    bundles: ChannelBundles,
    got: Mutex<Vec<Result<Vec<u8>, String>>>,
}

impl JobRunner for Probe {
    fn caps(&self) -> JobCaps {
        JobCaps { cpu_free_m: 4000, mem_free_mb: 8000, gpu: false, images: vec!["rust:1.99".into()] }
    }
    fn start(&self, spec: &JobSpec, _from: &str) -> Result<String, String> {
        let r = self.bundles.fetch(&spec.id, &spec.source, &spec.source_sha256);
        let ok = r.is_ok();
        self.got.lock().unwrap().push(r.clone());
        if ok { Ok(format!("pod-{}", &spec.id[..6])) } else { Err(r.unwrap_err()) }
    }
    fn poll(&self, _h: &str) -> RunState {
        RunState::Running
    }
    fn log(&self, _h: &str) -> String {
        String::new()
    }
    fn stop(&self, _h: &str) {}
}

fn probe_rig(tag: &str) -> (Rig, Arc<Probe>) {
    let r = rig_with(tag, false);
    let probe = Arc::new(Probe { bundles: ChannelBundles::of(&r.h1), got: Mutex::new(vec![]) });
    let exec: Arc<dyn WorkExecutor> = Arc::new(crate::fleet_work_exec::InboxExecutor::new(&r.h1, &r.fid, &r.master.my_id()).with_jobs(probe.clone(), Quota::default()));
    r.h1.work_host_start(&r.fid, "alpha", crate::fleet_hub::work_wire_tests::caps(2), exec, Arc::new(|| WorkGate::Direct), crate::fleet_hub::work_wire_tests::clock(&r.c1)).unwrap();
    r.h1.work_host_tick().unwrap();
    (r, probe)
}

fn item_with_source(r: &Rig, id: &str, commit: &str, sha: &str) -> WorkSpec {
    let mut s = job_item(id, &r.h1, 2000);
    let p = s.job.as_mut().unwrap();
    p.source = commit.to_string();
    p.source_sha256 = sha.to_string();
    s
}

fn lease_of(r: &Rig, id: &str) -> Fence {
    let (_, svc) = r.master.master_svc().unwrap();
    svc.run(|m, _| m.state().items[&WorkId::new(id)].lease.as_ref().unwrap().fence).unwrap()
}

#[test]
fn the_master_makes_the_bundle_of_a_commit_once_gives_its_digest_and_the_bundle_clones_to_that_commit_only() {
    let r = rig_with("srcmake", false);
    let (dir, first) = repo("make");
    let sha = r.master.work_make_source(&dir, &first).unwrap();
    assert_eq!(sha.len(), 64);
    let path = r.master.source_file(&sha).expect("kept under its digest");
    assert_eq!(sha_of(&std::fs::read(&path).unwrap()), sha, "the digest is the digest of the bytes kept");
    // the same commit again: the same bundle, the same digest (a bundle made twice need not be byte equal, so it is made once)
    assert_eq!(r.master.work_make_source(&dir, &first).unwrap(), sha);
    // the bundle holds that commit and a working tree can be cloned from it, and nothing after it
    let out = crate::testdir::outside_project("fleetsrc", "make-clone");
    git(&out.parent().unwrap().to_path_buf(), &["clone", "-q", path.to_str().unwrap(), out.to_str().unwrap()]);
    assert_eq!(std::fs::read_to_string(out.join("hello.txt")).unwrap(), "the source of the job\n");
    assert!(!out.join("later.txt").exists(), "the later commit is not in the bundle");
    // words for what is not a commit, and for a commit the repository does not have
    assert!(r.master.work_make_source(&dir, "main; rm -rf /").unwrap_err().contains("commit"));
    assert!(r.master.work_make_source(&dir, &"0".repeat(40)).unwrap_err().contains("not in"));
}

#[test]
fn a_worker_pulls_the_bundle_of_its_lease_over_the_channel_and_it_is_the_bundle_the_item_names() {
    let (r, probe) = probe_rig("srcpull");
    let (dir, first) = repo("pull");
    let sha = r.master.work_make_source(&dir, &first).unwrap();
    offered(&r, item_with_source(&r, "j1", &first, &sha));
    r.h1.work_card_answer("j1", true).unwrap();
    let got = probe.got.lock().unwrap().clone();
    assert_eq!(got.len(), 1, "the runner asked once: {got:?}");
    let bytes = got[0].clone().expect("the bundle came");
    assert_eq!(sha_of(&bytes), sha, "checked against the digest in the item");
    assert_eq!(r.master.work_status("j1").unwrap().state, ItemState::Running);
    assert!(r.lines.lock().unwrap().iter().any(|l| l.contains("work.source.out")), "the master wrote that it sent a source: {:?}", r.lines.lock().unwrap());
    assert!(!r.lines.lock().unwrap().iter().any(|l| l.contains("the source of the job")), "no byte of the bundle is in the audit log");
}

#[test]
fn a_bundle_bigger_than_one_chunk_arrives_whole_in_several_calls() {
    let (r, probe) = probe_rig("srcbig");
    let (dir, _) = repo("big");
    // a commit with a file that does not compress, so the bundle is several chunks
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    let noise: Vec<u8> = (0..300_000).map(|_| {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x >> 24) as u8
    }).collect();
    std::fs::write(dir.join("noise.bin"), &noise).unwrap();
    git(&dir, &["add", "-A"]);
    git(&dir, &["commit", "-q", "-m", "noise"]);
    let head = git(&dir, &["rev-parse", "HEAD"]);
    let sha = r.master.work_make_source(&dir, &head).unwrap();
    let len = std::fs::metadata(r.master.source_file(&sha).unwrap()).unwrap().len();
    assert!(len > 2 * crate::fleet_hub::work_source::SOURCE_CHUNK as u64, "the test bundle is several chunks: {len}");
    offered(&r, item_with_source(&r, "j1", &head, &sha));
    r.h1.work_card_answer("j1", true).unwrap();
    let bytes = probe.got.lock().unwrap()[0].clone().unwrap();
    assert_eq!(bytes.len() as u64, len);
    assert_eq!(sha_of(&bytes), sha);
}

#[test]
fn the_master_refuses_another_fence_another_digest_another_host_and_an_item_nobody_holds_each_in_words() {
    let (r, _probe) = probe_rig("srcref");
    let (dir, first) = repo("ref");
    let sha = r.master.work_make_source(&dir, &first).unwrap();
    offered(&r, item_with_source(&r, "j1", &first, &sha));
    let fence = lease_of(&r, "j1");
    let w = WorkId::new("j1");
    // the right asker, the right fence: it is served
    assert_eq!(sha_of(&r.h1.work_pull_source(&w, fence, &sha).unwrap()), sha);
    // an older or newer fence is not the lease
    let stale = Fence { term: fence.term, n: fence.n + 1 };
    assert!(r.h1.work_pull_source(&w, stale, &sha).unwrap_err().contains("lease"));
    // a digest the item does not name
    let other = sha_of(b"something else");
    assert!(r.h1.work_pull_source(&w, fence, &other).unwrap_err().contains("not the source"));
    // an item nobody holds
    assert!(r.h1.work_pull_source(&WorkId::new("nobody"), fence, &sha).unwrap_err().contains("lease"));
    // another member of the fleet that holds no lease of that item
    start_host(&r, 2);
    r.h2.work_host_tick().unwrap();
    assert!(r.h2.work_pull_source(&w, fence, &sha).unwrap_err().contains("lease"));
}

#[test]
fn a_digest_the_master_holds_no_bundle_for_ends_in_words_and_the_job_does_not_start() {
    let (r, probe) = probe_rig("srcnone");
    let (_, first) = repo("none");
    let nothing = sha_of(b"never made");
    offered(&r, item_with_source(&r, "j1", &first, &nothing));
    r.h1.work_card_answer("j1", true).unwrap();
    let got = probe.got.lock().unwrap().clone();
    assert!(got[0].as_ref().unwrap_err().contains("no source with that digest"), "{got:?}");
    assert_ne!(r.master.work_status("j1").unwrap().state, ItemState::Running, "a job whose source did not come does not run");
}

#[test]
fn a_job_the_executor_never_started_has_no_lease_to_pull_with() {
    let r = rig_with("srclease", false);
    let b = ChannelBundles::of(&r.h1);
    let e = b.fetch(&"a".repeat(32), &"1".repeat(40), &sha_of(b"x")).unwrap_err();
    assert!(e.contains("no lease"), "{e}");
}

#[test]
fn the_setting_of_the_fetch_image_and_the_address_is_kept_checked_and_read_back() {
    let r = rig_with("srcset", false);
    assert!(r.h1.work_source_net().unwrap_err().contains("not set"), "nothing is invented");
    assert!(r.h1.work_source_set("-bad image", "10.0.0.5").unwrap_err().contains("image"));
    assert!(r.h1.work_source_set("alpine/git:2.45", "not an address; rm").unwrap_err().contains("address"));
    r.h1.work_source_set("registry.example/git-tools:1", "10.0.0.5").unwrap();
    let n = r.h1.work_source_net().unwrap();
    assert_eq!((n.fetch_image.as_str(), n.advertise.as_str(), n.bind.as_str()), ("registry.example/git-tools:1", "10.0.0.5", "0.0.0.0:0"));
    // kept on disk: a hub opened on the same folder reads it
    let again = Hub::load(&r.h1.dir).unwrap();
    assert_eq!(again.work_source_net().unwrap().fetch_image, "registry.example/git-tools:1");
    r.h1.work_source_set("", "").unwrap();
    assert!(r.h1.work_source_net().is_err(), "cleared");
}
