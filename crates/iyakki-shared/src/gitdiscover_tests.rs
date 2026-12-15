use super::*;

fn dep(ns: &str, name: &str, ready: u64, host: Option<u16>, label: Option<&str>) -> String {
    let ports = host.map(|p| format!(r#","ports":[{{"containerPort":3000,"hostPort":{p},"hostIP":"127.0.0.1"}}]"#)).unwrap_or_default();
    let labels = label.map(|l| format!(r#","labels":{{"app.kubernetes.io/name":"{l}"}}"#)).unwrap_or_default();
    format!(r#"{{"metadata":{{"namespace":"{ns}","name":"{name}"{labels}}},"spec":{{"replicas":1,"template":{{"spec":{{"containers":[{{"name":"c"{ports}}}]}}}}}},"status":{{"readyReplicas":{ready}}}}}"#)
}

fn list(items: &[String]) -> String {
    format!(r#"{{"items":[{}]}}"#, items.join(","))
}

fn ok(s: String) -> KOut {
    KOut { ok: true, stdout: s.clone(), text: s }
}

#[test]
fn a_ready_gitea_deployment_is_found_with_its_namespace() {
    let j = list(&[dep("kube-system", "coredns", 1, None, None), dep("iyakki-gitea", "gitea", 1, None, None)]);
    let f = parse(&j);
    assert_eq!(f, vec![Found { namespace: "iyakki-gitea".into(), name: "gitea".into(), ready: true, loopback: None }]);
    let m = merge(vec![], &f);
    assert_eq!(m.len(), 1);
    assert!(m[0].found && m[0].title.contains("found on your cluster") && m[0].namespace == "iyakki-gitea");
    assert!(m[0].problem.contains("no address on this computer") && m[0].problem.contains("no token"), "{}", m[0].problem);
}

#[test]
fn a_label_is_enough_and_a_loopback_port_is_read() {
    let f = parse(&list(&[dep("code", "forge", 1, Some(3300), Some("gitea"))]));
    assert_eq!(f[0].loopback, Some(3300));
    let m = merge(vec![], &f);
    assert_eq!(m[0].url, "http://127.0.0.1:3300");
    assert!(!m[0].problem.contains("no address") && m[0].problem.contains("no token"));
}

#[test]
fn a_gitea_that_is_not_ready_is_not_offered() {
    let f = parse(&list(&[dep("iyakki-gitea", "gitea", 0, None, None)]));
    assert_eq!(f.len(), 1);
    assert!(!f[0].ready);
    assert!(merge(vec![], &f).is_empty());
}

#[test]
fn nothing_found_and_two_instances() {
    assert!(parse(&list(&[dep("a", "web", 1, None, None)])).is_empty());
    assert!(parse("not json").is_empty());
    let f = parse(&list(&[dep("b", "gitea", 1, None, None), dep("a", "gitea", 1, None, None), dep("a", "gitea-runner", 1, None, None)]));
    assert_eq!(f.iter().map(|x| x.namespace.as_str()).collect::<Vec<_>>(), ["a", "b"], "one per namespace, runners are not a Gitea");
    assert_eq!(merge(vec![], &f).len(), 2);
}

#[test]
fn a_record_for_the_same_namespace_wins() {
    let rec = ClusterGitea { instance: "gitea-iyakki-gitea".into(), title: "Local Gitea".into(), url: "http://127.0.0.1:3300".into(), token_vault: "svc.x.token".into(), problem: String::new(), namespace: "iyakki-gitea".into(), found: false };
    let f = parse(&list(&[dep("iyakki-gitea", "gitea", 1, None, None), dep("other", "gitea", 1, None, None)]));
    let m = merge(vec![rec], &f);
    assert_eq!(m.len(), 2);
    assert_eq!((m[0].instance.as_str(), m[0].found), ("gitea-iyakki-gitea", false));
    assert_eq!(m[1].namespace, "other");
}

#[test]
fn a_kubectl_error_is_an_empty_list() {
    let fail = |_: &[&str]| KOut { ok: false, stdout: String::new(), text: "The connection to the server was refused".into() };
    assert!(discover(&fail).is_empty());
    let seen = std::sync::Mutex::new(Vec::new());
    let good = |a: &[&str]| {
        seen.lock().unwrap().push(a.join(" "));
        ok(list(&[dep("iyakki-gitea", "gitea", 1, None, None)]))
    };
    assert_eq!(discover(&good).len(), 1);
    assert_eq!(seen.lock().unwrap()[0], "get deployments -A -o json", "read-only");
}

// ---- lane H (2026-12-11): the same discovery over a REAL child process (a `kubectl` stand-in script that is really started, really exits) ----

fn script(dir: &std::path::Path, body: &str) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let p = dir.join("kubectl");
    std::fs::write(&p, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

/// A `Kube` that starts the script as a child process, the way the caller starts kubectl: exit code decides `ok`, stdout is the answer.
fn real_kube(bin: std::path::PathBuf) -> impl Fn(&[&str]) -> KOut {
    move |args: &[&str]| {
        // a program written an instant ago can be "text file busy" while another test's fork lets go; ask again
        for _ in 0..50 {
            match std::process::Command::new(&bin).args(args).stdin(std::process::Stdio::null()).output() {
                Ok(o) => {
                    let (out, err) = (String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned());
                    return KOut { ok: o.status.success(), stdout: out.clone(), text: format!("{out}{err}") };
                }
                Err(e) if e.raw_os_error() == Some(26) => std::thread::sleep(std::time::Duration::from_millis(20)),
                Err(e) => return KOut { ok: false, stdout: String::new(), text: e.to_string() },
            }
        }
        KOut::default()
    }
}

fn tmpdir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-gitdisc-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn a_real_child_process_answering_the_one_read_only_call_gives_the_found_gitea_and_the_call_is_exactly_that_read() {
    let d = tmpdir("ok");
    let json = list(&[dep("kube-system", "coredns", 1, None, None), dep("iyakki-gitea", "gitea", 1, Some(3300), None)]);
    std::fs::write(d.join("answer.json"), &json).unwrap();
    let bin = script(&d, &format!("echo \"$@\" > '{0}/args.txt'\ncat '{0}/answer.json'", d.display()));
    let found = discover(&real_kube(bin));
    assert_eq!(found, vec![Found { namespace: "iyakki-gitea".into(), name: "gitea".into(), ready: true, loopback: Some(3300) }]);
    assert_eq!(std::fs::read_to_string(d.join("args.txt")).unwrap().trim(), "get deployments -A -o json", "one read-only call and nothing else");
    let m = merge(vec![], &found);
    assert_eq!(m[0].url, "http://127.0.0.1:3300");
    let _ = std::fs::remove_dir_all(d);
}

#[test]
fn a_real_child_process_that_fails_or_prints_rubbish_leaves_the_wizard_as_before() {
    let d = tmpdir("bad");
    // the cluster is not running: kubectl exits 1 with a message on stderr (and a half answer on stdout that must not be used)
    let bin = script(&d, "echo '{\"items\":[' ; echo 'The connection to the server was refused' >&2; exit 1");
    assert!(discover(&real_kube(bin)).is_empty());
    // kubectl missing: the child cannot even start
    assert!(discover(&real_kube(d.join("no-such-kubectl"))).is_empty());
    // an answer that is not JSON
    let bin = script(&d, "echo 'this is not json'");
    assert!(discover(&real_kube(bin)).is_empty());
    let _ = std::fs::remove_dir_all(d);
}
