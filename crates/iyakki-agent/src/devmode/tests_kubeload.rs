//! `kube load` (F-K8S-36): the tar unpacker (what it refuses and what it never creates), the route (checks before anything is
//! touched) and the real adapter's choice of the volume folder (against a scripted `kubectl`). No real cluster is involved.

use std::cell::RefCell;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use super::kube::{KubeOut, Kubectl};
use super::kubedev::{KubeErr, KubeRunner};
use super::kubeload::{self, extract, load_into, safe_rel};
use super::kubereal::KubectlRunner;

// ------------------------------------------------------------------------------------------------ a tar writer

fn header(name: &str, kind: u8, size: usize, mode: u32) -> [u8; 512] {
    let mut h = [0u8; 512];
    h[..name.len()].copy_from_slice(name.as_bytes());
    h[100..108].copy_from_slice(format!("{mode:07o}\0").as_bytes());
    h[124..136].copy_from_slice(format!("{size:011o}\0").as_bytes());
    h[156] = kind;
    h[257..263].copy_from_slice(b"ustar\0");
    h[148..156].copy_from_slice(b"        ");
    let sum: u32 = h.iter().map(|c| *c as u32).sum();
    h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    h
}

fn member(out: &mut Vec<u8>, name: &str, kind: u8, data: &[u8], mode: u32) {
    out.extend_from_slice(&header(name, kind, data.len(), mode));
    out.extend_from_slice(data);
    out.resize(out.len().div_ceil(512) * 512, 0);
}

fn finish(mut out: Vec<u8>) -> Vec<u8> {
    out.extend_from_slice(&[0u8; 1024]);
    out
}

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-kubeload-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn unpack(bytes: &[u8], tag: &str) -> (PathBuf, Result<kubeload::Stats, String>) {
    let d = tmp(tag);
    let r = extract(&mut &bytes[..], &d, None);
    (d, r)
}

// ------------------------------------------------------------------------------------------------ the unpacker

#[test]
fn a_source_tar_is_unpacked_with_files_folders_and_modes_and_counted() {
    let mut t = Vec::new();
    member(&mut t, "src/", b'5', b"", 0o755);
    member(&mut t, "src/main.rs", b'0', b"fn main() {}\n", 0o644);
    member(&mut t, "run.sh", b'0', b"#!/bin/sh\n", 0o755);
    member(&mut t, "big.bin", b'0', &vec![7u8; 1500], 0o600);
    let (d, r) = unpack(&finish(t), "ok");
    let st = r.unwrap();
    assert_eq!((st.files, st.dirs, st.skipped, st.bytes), (3, 1, 0, 13 + 10 + 1500));
    assert_eq!(std::fs::read_to_string(d.join("src/main.rs")).unwrap(), "fn main() {}\n");
    assert_eq!(std::fs::read(d.join("big.bin")).unwrap().len(), 1500);
    assert_eq!(std::fs::metadata(d.join("run.sh")).unwrap().permissions().mode() & 0o777, 0o755);
    // a file that was 0600 in the archive is 0644 here: the pod's user owns it anyway and the mode carries no secret
    assert_eq!(std::fs::metadata(d.join("big.bin")).unwrap().permissions().mode() & 0o777, 0o644);
}

#[test]
fn a_member_that_climbs_out_or_is_absolute_stops_the_whole_load() {
    for bad in ["../evil", "a/../../evil", "/etc/passwd", "a\\b"] {
        let mut t = Vec::new();
        member(&mut t, "ok.txt", b'0', b"x", 0o644);
        member(&mut t, bad, b'0', b"x", 0o644);
        let (d, r) = unpack(&finish(t), "bad");
        assert!(r.is_err(), "{bad} must be refused");
        assert!(!d.parent().unwrap().join("evil").exists() && !Path::new("/etc/passwd.evil").exists());
    }
    assert!(safe_rel("a/./b//c").unwrap() == PathBuf::from("a/b/c"));
    assert!(safe_rel("").is_err() && safe_rel(".").is_err() && safe_rel("a\0b").is_err());
}

#[test]
fn links_devices_and_fifos_are_skipped_and_counted_never_created() {
    let mut t = Vec::new();
    member(&mut t, "link", b'2', b"", 0o777);
    member(&mut t, "hard", b'1', b"", 0o644);
    member(&mut t, "dev", b'3', b"", 0o644);
    member(&mut t, "fifo", b'6', b"", 0o644);
    member(&mut t, "real", b'0', b"data", 0o644);
    let (d, r) = unpack(&finish(t), "links");
    let st = r.unwrap();
    assert_eq!((st.files, st.skipped), (1, 4));
    for n in ["link", "hard", "dev", "fifo"] {
        assert!(std::fs::symlink_metadata(d.join(n)).is_err(), "{n} must not exist");
    }
    assert!(st.text().contains("4 links or special entries skipped"));
}

#[test]
fn something_that_is_not_a_tar_or_ends_early_is_refused_with_words() {
    let (_, r) = unpack(&vec![b'x'; 2048], "junk");
    assert!(r.unwrap_err().contains("not a tar"));
    let mut t = Vec::new();
    member(&mut t, "f", b'0', &vec![1u8; 4000], 0o644);
    t.truncate(512 + 1000);
    let (_, r) = unpack(&t, "cut");
    assert!(r.unwrap_err().contains("ends inside"), "a cut archive says so");
    let (_, r) = unpack(&[], "empty");
    assert_eq!(r.unwrap(), kubeload::Stats::default());
}

#[test]
fn long_names_from_pax_and_gnu_headers_and_a_ustar_prefix_are_kept() {
    let long = format!("dir/{}/file.rs", "x".repeat(150));
    let rec = {
        let body = format!("path={long}\n");
        let mut len = body.len() + 4;
        loop {
            let s = format!("{len} {body}");
            if s.len() == len {
                break s;
            }
            len = s.len();
        }
    };
    let mut t = Vec::new();
    member(&mut t, "PaxHeader", b'x', rec.as_bytes(), 0o644);
    member(&mut t, "short", b'0', b"pax", 0o644);
    let long2 = long.replace("file.rs", "file2.rs");
    let mut gnu = long2.clone().into_bytes();
    gnu.push(0);
    member(&mut t, "././@LongLink", b'L', &gnu, 0o644);
    member(&mut t, "short2", b'0', b"gnu", 0o644);
    let mut h = header("tail.txt", b'0', 3, 0o644);
    h[345..345 + 6].copy_from_slice(b"prefix");
    h[148..156].copy_from_slice(b"        ");
    let sum: u32 = h.iter().map(|c| *c as u32).sum();
    h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    t.extend_from_slice(&h);
    t.extend_from_slice(b"pre");
    t.resize(t.len().div_ceil(512) * 512, 0);
    let (d, r) = unpack(&finish(t), "long");
    assert_eq!(r.unwrap().files, 3);
    // the pax record and the GNU long name both named the same path; the second file replaced the name of "short2"
    assert!(d.join(&long).is_file() && d.join(&long2).is_file());
    assert_eq!(std::fs::read_to_string(d.join("prefix/tail.txt")).unwrap(), "pre");
}

#[test]
fn a_load_empties_the_target_first_and_never_follows_a_link_left_there() {
    let vol = tmp("vol");
    let outside = tmp("outside");
    std::fs::write(outside.join("keep.txt"), "mine").unwrap();
    // the pod's folder holds old files and a link to somewhere else
    std::fs::create_dir_all(vol.join("src/old")).unwrap();
    std::fs::write(vol.join("src/old/stale.rs"), "old").unwrap();
    std::os::unix::fs::symlink(&outside, vol.join("src/escape")).unwrap();
    let mut t = Vec::new();
    member(&mut t, "new.rs", b'0', b"new", 0o644);
    let tar = vol.join("..").join(format!("iyakki-kubeload-{}-src.tar", std::process::id()));
    std::fs::write(&tar, finish(t)).unwrap();
    let st = load_into(&vol, "src", &tar, None).unwrap();
    assert_eq!(st.files, 1);
    assert!(!vol.join("src/old").exists() && std::fs::symlink_metadata(vol.join("src/escape")).is_err());
    assert_eq!(std::fs::read_to_string(outside.join("keep.txt")).unwrap(), "mine", "what the link pointed at is untouched");
    // the target itself a link: the link is removed, the place it pointed at is not entered
    std::fs::remove_dir_all(vol.join("src")).unwrap();
    std::os::unix::fs::symlink(&outside, vol.join("src")).unwrap();
    load_into(&vol, "src", &tar, None).unwrap();
    assert!(vol.join("src/new.rs").is_file() && !outside.join("new.rs").exists());
    // a failed load leaves nothing behind
    let bad = vol.join("..").join(format!("iyakki-kubeload-{}-bad.tar", std::process::id()));
    std::fs::write(&bad, vec![b'z'; 1024]).unwrap();
    assert!(load_into(&vol, "src", &bad, None).is_err());
    assert!(!vol.join("src").exists());
    // odd folder names are refused
    for n in ["", ".hidden", "a/b", "a b", &"x".repeat(64)] {
        assert!(load_into(&vol, n, &tar, None).is_err(), "{n:?}");
    }
}

// ------------------------------------------------------------------------------------------------ the real adapter

struct Script {
    seen: RefCell<Vec<Vec<String>>>,
    claim: Value,
    pods: Value,
    pv: Value,
}

impl Kubectl for Script {
    fn installed(&self) -> bool {
        true
    }
    fn run(&self, argv: &[String]) -> KubeOut {
        self.seen.borrow_mut().push(argv.to_vec());
        let has = |w: &str| argv.iter().any(|a| a == w);
        let v = if has("pv") {
            &self.pv
        } else if has("persistentvolumeclaim") {
            &self.claim
        } else if has("pod") {
            &self.pods
        } else {
            return KubeOut { code: Some(1), stderr: "unexpected call".into(), ..Default::default() };
        };
        KubeOut { code: Some(0), stdout: v.to_string(), ..Default::default() }
    }
}

fn script(pods: Value, path: &str) -> Script {
    Script {
        seen: RefCell::new(vec![]),
        claim: json!({ "spec": { "volumeName": "pvc-abc" } }),
        pods,
        pv: json!({ "metadata": { "annotations": { "pv.kubernetes.io/provisioned-by": "rancher.io/local-path" } }, "spec": { "claimRef": { "namespace": "dev-m", "name": "src" }, "local": { "path": path } } }),
    }
}

fn pod(name: &str, phase: &str, claim: &str) -> Value {
    json!({ "metadata": { "name": name }, "status": { "phase": phase }, "spec": { "volumes": [{ "name": "v", "persistentVolumeClaim": { "claimName": claim } }] } })
}

fn dir_of(k: &Script) -> Result<PathBuf, KubeErr> {
    KubectlRunner { k, tmp: tmp("real") }.pvc_dir("dev-m", "src")
}

#[test]
fn the_volume_folder_is_found_only_when_no_pod_can_write_it_and_the_volume_is_this_claims() {
    let good = "/var/lib/rancher/k3s/storage/pvc-abc_dev-m_src";
    // a finished pod of the claim does not count, a running one does, so does one that is going away
    let done = script(json!({ "items": [pod("build", "Succeeded", "src"), pod("other", "Running", "other-claim")] }), good);
    assert_eq!(dir_of(&done).unwrap(), PathBuf::from(good));
    let own = "/var/lib/iyakki/k3s-dev/data/storage/pvc-abc_dev-m_src";
    assert_eq!(dir_of(&script(json!({ "items": [] }), own)).unwrap(), PathBuf::from(own), "the folder this device's cluster uses");
    let z = "/var/lib/iyakki/buildvol/storage/pvc-abc_dev-m_src";
    assert_eq!(dir_of(&script(json!({ "items": [] }), z)).unwrap(), PathBuf::from(z), "the compressed build volume's storage folder (KI-3910)");
    let argv = done.seen.borrow();
    assert!(argv.iter().all(|a| a.iter().any(|x| x.starts_with("--as=system:serviceaccount:dev-m:dev")) || a.contains(&"pv".to_string())), "the claim and the pods are read as the namespace's account, the volume as the core");
    drop(argv);
    for (phase, gone) in [("Running", false), ("Pending", false), ("Succeeded", true)] {
        let mut p = pod("holder", phase, "src");
        if gone {
            p["metadata"]["deletionTimestamp"] = json!("2026-11-27T00:00:00Z");
        }
        let e = dir_of(&script(json!({ "items": [p] }), good)).unwrap_err();
        assert!(e.text().contains("still mounts the claim"), "{phase}: {}", e.text());
    }
}

#[test]
fn a_volume_of_another_claim_or_outside_the_cluster_storage_is_never_a_target() {
    let items = json!({ "items": [] });
    for bad in [
        "/etc",
        "/var/lib/rancher/k3s/storage/../../../etc",
        "/var/lib/rancher/k3s/storagex/a",
        "/home/admin",
        "",
        "/var/lib/iyakki/buildvol",
        "/var/lib/iyakki/buildvol/other/pvc-abc",
        "/var/lib/iyakki/buildvolx/storage/a",
        "/var/lib/iyakki/buildvol/storagex/a",
        "/var/lib/iyakki/buildvol/storage/../../../../etc",
    ] {
        let e = dir_of(&script(items.clone(), bad)).unwrap_err();
        assert!(e.text().contains("plain folder"), "{bad}: {}", e.text());
    }
    let mut s = script(items.clone(), "/var/lib/rancher/k3s/storage/pvc-abc_dev-m_src");
    s.pv["metadata"]["annotations"] = json!({});
    assert!(dir_of(&s).unwrap_err().text().contains("plain folder"), "a volume not made by the local-path provisioner is refused");
    let mut s = script(items.clone(), "/var/lib/rancher/k3s/storage/pvc-abc_dev-m_src");
    s.pv["spec"]["claimRef"]["namespace"] = json!("dev-other");
    assert!(matches!(dir_of(&s), Err(KubeErr::Forbidden(_))));
    let mut s = script(items, "/var/lib/rancher/k3s/storage/pvc-abc_dev-m_src");
    s.claim = json!({ "spec": {} });
    assert!(dir_of(&s).unwrap_err().text().contains("no volume yet"));
}

#[test]
fn a_kubectl_runner_names_stay_checked_for_load() {
    let s = script(json!({ "items": [] }), "/var/lib/rancher/k3s/storage/x");
    let r = KubectlRunner { k: &s, tmp: tmp("names") };
    assert!(r.pvc_dir("Dev_M", "src").is_err() && r.pvc_dir("dev-m", "a b").is_err());
    assert!(s.seen.borrow().is_empty(), "a bad name never reaches kubectl");
}

fn ro_dir_of(k: &Script) -> Result<PathBuf, KubeErr> {
    KubectlRunner { k, tmp: tmp("real-ro") }.pvc_dir_ro("dev-m", "src")
}

fn pod_with_mounts(name: &str, phase: &str, claim: &str, claim_read_only: bool, mount_read_only: &[bool]) -> Value {
    let mounts: Vec<Value> = mount_read_only.iter().map(|ro| json!({ "name": "v", "mountPath": "/m", "readOnly": ro })).collect();
    json!({ "metadata": { "name": name }, "status": { "phase": phase },
        "spec": { "volumes": [{ "name": "v", "persistentVolumeClaim": { "claimName": claim, "readOnly": claim_read_only } }], "containers": [{ "name": "c", "volumeMounts": mounts }] } })
}

#[test]
fn a_read_only_share_waits_only_for_pods_that_can_write_the_claim_and_a_load_still_waits_for_every_pod() {
    let good = "/var/lib/rancher/k3s/storage/pvc-abc_dev-m_src";
    // a pod that mounts the claim read-only (on the volume, or on every mount) does not stop a read; a writer does
    let readers = [pod_with_mounts("r1", "Running", "src", true, &[false]), pod_with_mounts("r2", "Running", "src", false, &[true]), pod_with_mounts("r3", "Running", "src", false, &[true, true])];
    for p in readers.iter() {
        assert_eq!(ro_dir_of(&script(json!({ "items": [p] }), good)).unwrap(), PathBuf::from(good), "{p}");
        let e = dir_of(&script(json!({ "items": [p] }), good)).unwrap_err();
        assert!(e.text().contains("still mounts the claim"), "a load waits for any pod: {}", e.text());
    }
    for (p, why) in [
        (pod_with_mounts("w1", "Running", "src", false, &[false]), "plain writer"),
        (pod_with_mounts("w2", "Running", "src", false, &[true, false]), "one writing mount of two"),
        (pod_with_mounts("w3", "Pending", "src", false, &[false]), "not started yet"),
    ] {
        let e = ro_dir_of(&script(json!({ "items": [p] }), good)).unwrap_err();
        assert!(e.text().contains("can write the claim"), "{why}: {}", e.text());
    }
    // an init container that writes counts, a pod of another claim and a finished writer do not
    let mut init = pod_with_mounts("init", "Running", "src", false, &[true]);
    init["spec"]["initContainers"] = json!([{ "name": "i", "volumeMounts": [{ "name": "v", "mountPath": "/m" }] }]);
    assert!(ro_dir_of(&script(json!({ "items": [init] }), good)).unwrap_err().text().contains("can write"));
    let other = pod_with_mounts("o", "Running", "other", false, &[false]);
    let done = pod_with_mounts("d", "Succeeded", "src", false, &[false]);
    assert!(ro_dir_of(&script(json!({ "items": [other, done] }), good)).is_ok());
    // the rules about the volume are the same ones as for a load
    let e = ro_dir_of(&script(json!({ "items": [] }), "/etc")).unwrap_err();
    assert!(e.text().contains("plain folder"), "{}", e.text());
}
