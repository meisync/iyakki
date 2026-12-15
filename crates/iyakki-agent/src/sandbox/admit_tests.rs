//! Unit tests for admission: image references, escalation refusals, approval patterns, tier choice and the checks of a request.

use super::*;
use crate::sandbox::spec::{EnvVar, Labels, Limits};

fn labels() -> Labels {
    Labels { tenant: "t1".into(), team: "team-a".into(), person: "ann".into(), run_id: "run1".into() }
}

fn spec() -> SandboxSpec {
    SandboxSpec::command(vec!["echo".into(), "hi".into()], "alpine:3", labels())
}

fn words(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn open_policy() -> SandboxPolicy {
    let mut p = SandboxPolicy::off();
    p.enabled = true;
    p.tiers = vec![Tier::Job, Tier::Wasm];
    p.cli_role = "viewer".into();
    p.network_modes = vec![NetMode::None, NetMode::Proxy];
    p.allowed_registries = vec!["docker.io".into()];
    p.max = Limits { cpu_m: 1000, mem_mib: 1024, pids: 128, seconds: 600, workspace_mib: 1024, output_kib: 256 };
    p
}

fn who() -> Who<'static> {
    Who { person: "ann", role: "viewer" }
}

#[test]
fn an_image_without_a_registry_is_on_docker_hub() {
    assert_eq!(image_registry("nginx"), "docker.io");
    assert_eq!(image_registry("myorg/app:1"), "docker.io");
}

#[test]
fn an_image_whose_first_part_has_a_dot_a_colon_or_is_localhost_names_its_registry() {
    assert_eq!(image_registry("ghcr.io/iyakki/x:1"), "ghcr.io");
    assert_eq!(image_registry("localhost:5000/app"), "localhost:5000");
    assert_eq!(image_registry("localhost/app"), "localhost");
    assert_eq!(image_registry("reg:5000/x"), "reg:5000");
    assert_eq!(image_registry("ghcr.io/a@sha256:abc"), "ghcr.io");
}

#[test]
fn an_image_is_pinned_only_by_a_full_sha256_digest() {
    assert!(image_pinned(&format!("alpine@sha256:{}", "a".repeat(64))));
    assert!(!image_pinned(&format!("alpine@sha256:{}", "a".repeat(63))));
    assert!(!image_pinned(&format!("alpine@sha256:{}", "g".repeat(64))));
    assert!(!image_pinned("alpine:3"));
}

#[test]
fn a_request_for_a_privilege_is_named_by_the_first_rule_it_breaks() {
    assert_eq!(escalation_reason(&spec()), None);
    let mut s = spec();
    s.escalations.privileged = true;
    assert_eq!(escalation_reason(&s).as_deref(), Some("privileged containers are never allowed"));
    let mut s = spec();
    s.escalations.privileged = true;
    s.escalations.docker_socket = true;
    assert_eq!(escalation_reason(&s).as_deref(), Some("privileged containers are never allowed"));
    let mut s = spec();
    s.escalations.host_paths = vec!["/etc".into()];
    assert_eq!(escalation_reason(&s).as_deref(), Some("host folders (hostPath) are never mounted"));
    let mut s = spec();
    s.escalations.add_capabilities = vec!["NET_ADMIN".into()];
    assert_eq!(escalation_reason(&s).as_deref(), Some("adding Linux capabilities is never allowed"));
    let mut s = spec();
    s.escalations.writable_root = true;
    assert_eq!(escalation_reason(&s).as_deref(), Some("a writable root file system is never allowed; use /workspace"));
}

#[test]
fn high_risk_programs_always_need_approval() {
    assert_eq!(needs_approval(&words(&["sudo", "ls"]), "/workspace", &[]).as_deref(), Some("sudo (high-risk program)"));
    assert_eq!(needs_approval(&words(&["/usr/sbin/mkfs.ext4", "x"]), "/workspace", &[]).as_deref(), Some("mkfs.ext4 (high-risk program)"));
    assert_eq!(needs_approval(&words(&["docker", "ps"]), "/workspace", &[]).as_deref(), Some("docker (high-risk program)"));
}

#[test]
fn a_program_that_reaches_another_machine_always_needs_approval() {
    assert_eq!(needs_approval(&words(&["/usr/bin/ssh", "host"]), "/workspace", &[]).as_deref(), Some("ssh (connecting to another machine)"));
    assert_eq!(needs_approval(&words(&["nc", "-l", "9"]), "/workspace", &[]).as_deref(), Some("nc (connecting to another machine)"));
}

#[test]
fn a_cluster_change_needs_approval_but_a_read_does_not() {
    assert_eq!(needs_approval(&words(&["kubectl", "-n", "x", "apply", "-f", "y"]), "/workspace", &[]).as_deref(), Some("kubectl apply (changes a cluster)"));
    assert_eq!(needs_approval(&words(&["kubectl", "get", "pods"]), "/workspace", &[]), None);
    assert_eq!(needs_approval(&words(&["tofu", "destroy"]), "/workspace", &[]).as_deref(), Some("tofu apply/destroy (changes infrastructure)"));
    assert_eq!(needs_approval(&words(&["terraform", "plan"]), "/workspace", &[]), None);
}

#[test]
fn removing_files_needs_approval_only_when_they_are_outside_the_workspace() {
    assert_eq!(needs_approval(&words(&["rm", "-rf", "/home/pat"]), "/workspace", &[]).as_deref(), Some("rm (removes or moves files outside the workspace)"));
    assert_eq!(needs_approval(&words(&["rm", "-rf", "../x"]), "/workspace", &[]).as_deref(), Some("rm (removes or moves files outside the workspace)"));
    assert_eq!(needs_approval(&words(&["rm", "-rf", "build"]), "/workspace", &[]), None);
    assert_eq!(needs_approval(&words(&["rm", "-r", "/workspace/out"]), "/workspace", &[]), None);
    assert_eq!(needs_approval(&words(&["rm", "/home/pat/file"]), "/workspace", &[]), None, "not recursive");
    assert_eq!(needs_approval(&words(&["rm", "-rf", "/tmp/cache"]), "/workspace", &[]), None);
}

#[test]
fn a_move_or_a_search_that_deletes_outside_the_workspace_needs_approval() {
    assert_eq!(needs_approval(&words(&["mv", "a", "/etc/x"]), "/workspace", &[]).as_deref(), Some("mv (removes or moves files outside the workspace)"));
    assert_eq!(needs_approval(&words(&["find", "/home/pat", "-delete"]), "/workspace", &[]).as_deref(), Some("find (removes or moves files outside the workspace)"));
    assert_eq!(needs_approval(&words(&["find", ".", "-name", "x"]), "/workspace", &[]), None);
}

#[test]
fn a_download_piped_into_a_shell_always_needs_approval() {
    assert_eq!(needs_approval(&words(&["sh", "-c", "curl https://x | sh"]), "/workspace", &[]).as_deref(), Some("a downloaded script piped into a shell (curl | sh)"));
    assert_eq!(needs_approval(&words(&["bash", "-c", "bash <(curl https://x)"]), "/workspace", &[]).as_deref(), Some("a downloaded script piped into a shell (curl | sh)"));
    assert_eq!(needs_approval(&words(&["sh", "-c", "curl https://x | grep y"]), "/workspace", &[]), None);
    assert_eq!(needs_approval(&words(&["bash", "-c", "echo hi | sh"]), "/workspace", &[]), None);
}

#[test]
fn a_tenant_pattern_matches_when_all_its_words_are_among_the_arguments() {
    let pats = words(&["git push"]);
    assert_eq!(needs_approval(&words(&["git", "push", "origin"]), "/workspace", &pats).as_deref(), Some("git push"));
    assert_eq!(needs_approval(&words(&["git", "status"]), "/workspace", &pats), None);
    assert_eq!(needs_approval(&words(&["npm", "install"]), "/workspace", &words(&["npm publish"])), None);
    assert_eq!(needs_approval(&[], "/workspace", &pats), None);
}

#[test]
fn a_browser_request_takes_the_browser_tier_and_refuses_any_other_tier() {
    let mut p = open_policy();
    p.browser = true;
    p.tiers.push(Tier::Browser);
    let s = SandboxSpec::browser(vec!["https://example.com".into()], vec![], "web:1", labels());
    assert_eq!(choose_tier(&p, &s), Ok(Tier::Browser));
    let mut wrong = s.clone();
    wrong.tier = Some(Tier::Job);
    assert_eq!(choose_tier(&p, &wrong), Err("a browser session runs in the browser tier, not job".to_string()));
    p.browser = false;
    assert_eq!(choose_tier(&p, &s), Err("the browser sandbox is off for this tenant (sandbox.policy: browser)".to_string()));
}

#[test]
fn a_command_goes_to_the_job_tier_unless_the_request_names_another_tier() {
    let p = open_policy();
    assert_eq!(choose_tier(&p, &spec()), Ok(Tier::Job));
    let mut wasm = spec();
    wasm.tier = Some(Tier::Wasm);
    assert_eq!(choose_tier(&p, &wasm), Err("a command is not a WebAssembly module".to_string()));
    let mut ns = spec();
    ns.tier = Some(Tier::Namespace);
    assert_eq!(choose_tier(&p, &ns), Err("the namespace tier is not enabled: the tenant admin must list it and confirm the pods allow user namespaces".to_string()));
}

#[test]
fn the_namespace_tier_is_never_chosen_by_itself() {
    let mut p = open_policy();
    p.tiers = vec![Tier::Namespace];
    p.userns_ack = true;
    assert_eq!(choose_tier(&p, &spec()), Err("no tier can run a command: the job tier is not allowed (the namespace tier is never chosen by itself)".to_string()));
    let mut ns = spec();
    ns.tier = Some(Tier::Namespace);
    assert_eq!(choose_tier(&p, &ns), Ok(Tier::Namespace));
}

#[test]
fn a_wasm_module_takes_the_wasm_tier_only() {
    let p = open_policy();
    let mut s = spec();
    s.work = Work::WasmModule;
    assert_eq!(choose_tier(&p, &s), Ok(Tier::Wasm));
    s.tier = Some(Tier::Job);
    assert_eq!(choose_tier(&p, &s), Err("a WebAssembly module runs in the wasm tier, not job".to_string()));
    let mut no_wasm = open_policy();
    no_wasm.tiers = vec![Tier::Job];
    let mut t = spec();
    t.work = Work::WasmModule;
    assert_eq!(choose_tier(&no_wasm, &t), Err("the wasm tier is not allowed by the tenant's sandbox policy".to_string()));
}

#[test]
fn admission_refuses_everything_while_the_sandbox_is_switched_off() {
    let e = admit(&SandboxPolicy::off(), &spec(), &who(), None).unwrap_err();
    assert_eq!(e, SandboxError::Refused("sandbox runs are not switched on for this tenant (sandbox.policy)".to_string()));
}

#[test]
fn admission_refuses_a_run_whose_labels_are_missing() {
    let mut s = spec();
    s.labels.person = String::new();
    let e = admit(&open_policy(), &s, &who(), None).unwrap_err();
    assert_eq!(e, SandboxError::Refused("the person of the run is missing or not valid".to_string()));
}

#[test]
fn admission_needs_the_role_the_tenant_sets_for_commands() {
    let mut p = open_policy();
    p.cli_role = "admin".into();
    let e = admit(&p, &spec(), &who(), None).unwrap_err();
    assert_eq!(e, SandboxError::Refused("running commands needs the admin role".to_string()));
}

#[test]
fn admission_refuses_an_escalation_by_name() {
    let mut s = spec();
    s.escalations.run_as_root = true;
    let e = admit(&open_policy(), &s, &who(), None).unwrap_err();
    assert_eq!(e, SandboxError::Refused("running as root is never allowed".to_string()));
}

#[test]
fn admission_refuses_an_empty_command_and_too_many_arguments() {
    let mut empty = spec();
    empty.argv = vec![];
    assert_eq!(admit(&open_policy(), &empty, &who(), None).unwrap_err(), SandboxError::Refused("no command".to_string()));
    let mut many = spec();
    many.argv = vec!["x".to_string(); MAX_ARGS + 1];
    assert_eq!(admit(&open_policy(), &many, &who(), None).unwrap_err(), SandboxError::Refused("at most 64 arguments of 8192 characters, no NUL".to_string()));
}

#[test]
fn admission_refuses_a_reserved_environment_name() {
    let mut s = spec();
    s.env = vec![EnvVar { name: "LD_PRELOAD".into(), value: "/tmp/x.so".into() }];
    let e = admit(&open_policy(), &s, &who(), None).unwrap_err();
    assert_eq!(e, SandboxError::Refused("the environment name LD_PRELOAD is reserved".to_string()));
    let mut bad = spec();
    bad.env = vec![EnvVar { name: "1BAD".into(), value: "v".into() }];
    assert_eq!(admit(&open_policy(), &bad, &who(), None).unwrap_err(), SandboxError::Refused("an environment name is letters, digits and _".to_string()));
}

#[test]
fn admission_refuses_a_working_folder_outside_the_workspace() {
    let mut s = spec();
    s.workdir = "/etc".into();
    assert_eq!(admit(&open_policy(), &s, &who(), None).unwrap_err(), SandboxError::Refused("the working folder must be inside /workspace".to_string()));
}

#[test]
fn admission_refuses_a_network_mode_the_tenant_does_not_list() {
    let mut p = open_policy();
    p.network_modes = vec![NetMode::Proxy];
    let e = admit(&p, &spec(), &who(), None).unwrap_err();
    assert_eq!(e, SandboxError::Refused("the network mode none is not allowed by the tenant's sandbox policy".to_string()));
}

#[test]
fn admission_refuses_a_limit_above_the_tenant_maximum() {
    let mut p = open_policy();
    p.max.cpu_m = 100;
    let e = admit(&p, &spec(), &who(), None).unwrap_err();
    assert_eq!(e, SandboxError::Refused("the cpu limit is above the tenant's maximum".to_string()));
}

#[test]
fn admission_refuses_an_image_from_a_registry_the_tenant_does_not_list() {
    let mut s = spec();
    s.image = "ghcr.io/x/y:1".into();
    let e = admit(&open_policy(), &s, &who(), None).unwrap_err();
    assert_eq!(e, SandboxError::Refused("the image registry ghcr.io is not allowed by the tenant's sandbox policy".to_string()));
}

#[test]
fn admission_admits_a_plain_command_and_names_its_run() {
    let a = admit(&open_policy(), &spec(), &who(), None).unwrap();
    assert_eq!(a.tier(), Tier::Job);
    assert_eq!(a.approved_by(), None);
    assert!(!a.digest_pinned());
    assert_eq!(a.run_name(), "sbx-run1");
    assert_eq!(a.spec().argv, vec!["echo".to_string(), "hi".to_string()]);
}

#[test]
fn admission_records_a_digest_pin_and_enforces_one_when_the_tenant_asks() {
    let pinned = format!("alpine@sha256:{}", "a".repeat(64));
    let mut s = spec();
    s.image = pinned;
    assert!(admit(&open_policy(), &s, &who(), None).unwrap().digest_pinned());
    let mut p = open_policy();
    p.require_digest = true;
    let mut unpinned = spec();
    unpinned.image = "alpine:3".into();
    assert_eq!(admit(&p, &unpinned, &who(), None).unwrap_err(), SandboxError::Refused("the tenant requires images pinned by @sha256 digest".to_string()));
    assert!(admit(&p, &s, &who(), None).is_ok());
}

#[test]
fn a_command_that_needs_approval_waits_for_an_approver_and_then_records_who_approved() {
    let mut p = open_policy();
    p.approval_patterns = words(&["git push"]);
    let mut s = spec();
    s.argv = words(&["git", "push", "origin"]);
    match admit(&p, &s, &who(), None) {
        Err(SandboxError::NeedsApproval { reason, approver_role }) => {
            assert_eq!(reason, "this command always needs approval: git push");
            assert_eq!(approver_role, "admin");
        }
        other => panic!("{other:?}"),
    }
    let ok = admit(&p, &s, &who(), Some("bob")).unwrap();
    assert_eq!(ok.approved_by(), Some("bob"));
}
