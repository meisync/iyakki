//! The builder pod's Job and run plan (F-K8S-36): the Job is made for the restricted level (no root, no host folder, no
//! privilege), the image must be pinned by digest, the command is an argument list, and the plan always ends by removing the
//! pod's Job (and the copy when asked) even when the build is the thing that failed. No cluster is involved.

use serde_json::json;

use super::kubebuild::{job, plan, validate, BuildSpec, Step};

const DIGEST: &str = "docker.io/library/rust@sha256:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn spec() -> BuildSpec {
    BuildSpec {
        name: "build-agent".into(),
        pvc: "src".into(),
        image: DIGEST.into(),
        command: vec!["cargo".into(), "build".into(), "--locked".into(), "-p".into(), "iyakki-agent".into()],
        cpu: "8".into(),
        memory: "8Gi".into(),
        timeout_secs: 1800,
    }
}

#[test]
fn the_job_runs_as_the_pods_own_user_with_no_privilege_and_no_host_folder() {
    let j = job(&spec()).unwrap();
    assert_eq!(j["kind"], "Job");
    assert_eq!(j["apiVersion"], "batch/v1");
    assert_eq!(j["metadata"]["name"], "build-agent");
    let pod = &j["spec"]["template"]["spec"];
    assert_eq!(pod["securityContext"]["runAsNonRoot"], true);
    assert_eq!(pod["securityContext"]["runAsUser"], 10001);
    assert_eq!(pod["securityContext"]["fsGroup"], 10001);
    assert_eq!(pod["securityContext"]["seccompProfile"]["type"], "RuntimeDefault");
    let c = &pod["containers"][0];
    assert_eq!(c["securityContext"]["allowPrivilegeEscalation"], false);
    assert_eq!(c["securityContext"]["capabilities"]["drop"], json!(["ALL"]));
    assert_eq!(c["image"], DIGEST);
    assert_eq!(c["command"], json!(["cargo", "build", "--locked", "-p", "iyakki-agent"]));
    assert_eq!(c["resources"]["limits"]["cpu"], "8");
    assert_eq!(c["resources"]["limits"]["memory"], "8Gi");
    assert_eq!(pod["restartPolicy"], "Never");
    assert_eq!(j["spec"]["backoffLimit"], 0);
    assert_eq!(j["spec"]["activeDeadlineSeconds"], 1800);
    let vols = pod["volumes"].as_array().unwrap();
    assert_eq!(vols.len(), 1);
    assert_eq!(vols[0]["persistentVolumeClaim"]["claimName"], "src");
    assert!(!j.to_string().contains("hostPath"), "a developer namespace refuses a host folder");
}

#[test]
fn a_tag_without_a_digest_is_refused_because_the_image_must_be_pinned() {
    for img in ["rust:1.80", "docker.io/library/rust:latest", "rust", "rust@sha256:abc", "rust@sha256:", ""] {
        let mut s = spec();
        s.image = img.into();
        let e = validate(&s).unwrap_err();
        assert!(e.contains("digest"), "{img}: {e}");
        assert!(job(&s).is_err());
    }
}

#[test]
fn odd_names_commands_and_sizes_are_refused_in_words() {
    let bad: Vec<(&str, Box<dyn Fn(&mut BuildSpec)>)> = vec![
        ("name", Box::new(|s| s.name = "Bad_Name".into())),
        ("name", Box::new(|s| s.name = "".into())),
        ("claim", Box::new(|s| s.pvc = "../x".into())),
        ("command", Box::new(|s| s.command.clear())),
        ("command", Box::new(|s| s.command = vec!["cargo\0".into()])),
        ("command", Box::new(|s| s.command = vec!["".into()])),
        ("command", Box::new(|s| s.command = vec!["x".into(); 65])),
        ("cpu", Box::new(|s| s.cpu = "lots".into())),
        ("memory", Box::new(|s| s.memory = "8 GB".into())),
        ("time", Box::new(|s| s.timeout_secs = 0)),
        ("time", Box::new(|s| s.timeout_secs = 86_401)),
    ];
    for (word, f) in bad {
        let mut s = spec();
        f(&mut s);
        let e = validate(&s).unwrap_err();
        assert!(e.contains(word), "{word}: {e}");
    }
    assert!(validate(&spec()).is_ok());
}

#[test]
fn the_plan_applies_waits_reads_the_log_and_always_removes_the_job() {
    let p = plan(&spec(), true).unwrap();
    assert!(matches!(&p[0], Step::Apply(v) if v["kind"] == "Job"));
    assert_eq!(p[1], Step::Wait { kind: "job".into(), name: "build-agent".into(), condition: "complete".into(), timeout_secs: 1800 });
    assert_eq!(p[2], Step::Logs { target: "job/build-agent".into() });
    assert_eq!(p[3], Step::Delete { kind: "Job".into(), name: "build-agent".into() });
    assert_eq!(p.len(), 4, "the copy stays when the cache is kept");
}

#[test]
fn dropping_the_copy_also_removes_the_claim_last() {
    let p = plan(&spec(), false).unwrap();
    assert_eq!(p.len(), 5);
    assert_eq!(p[3], Step::Delete { kind: "Job".into(), name: "build-agent".into() });
    assert_eq!(p[4], Step::Delete { kind: "PersistentVolumeClaim".into(), name: "src".into() });
}

#[test]
fn a_refused_spec_gives_no_plan_at_all() {
    let mut s = spec();
    s.image = "rust:1".into();
    assert!(plan(&s, true).is_err());
}
