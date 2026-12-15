//! The Linux apps sandbox's pure parts: the names of sandboxes, packages and search words, what the kernel probe says is
//! missing, the choice of runtime, the pod manifest of the fallback, and the default mount point. The probe is built from
//! values here (no `/proc` read), and nothing starts a program or touches a folder.

use super::*;
use std::path::Path;

fn full_probe() -> Probe {
    Probe { user_ns: true, mnt_ns: true, pid_ns: true, uts_ns: true, ipc_ns: true, net_ns: true, cgroup_v2: true, controllers: vec!["memory".into(), "cpu".into(), "pids".into()], seccomp_filter: true, ..Default::default() }
}

#[test]
fn a_sandbox_name_starts_with_a_letter_and_has_no_trailing_dash() {
    assert!(valid_name("a-b-2"));
    assert!(valid_name(&"a".repeat(30)));
    assert!(!valid_name(&"a".repeat(31)), "at most 30 characters");
    assert!(!valid_name("1abc"));
    assert!(!valid_name("abc-"));
    assert!(!valid_name("ABC"));
    assert!(!valid_name(""));
}

#[test]
fn a_package_name_follows_the_debian_rules() {
    assert!(valid_package("libc6"));
    assert!(valid_package("g++"));
    assert!(valid_package("python3.11-dev"));
    assert!(!valid_package("-rf"), "a name that starts with a dash would be read as an option");
    assert!(!valid_package("remove-"), "a trailing dash means remove to apt");
    assert!(!valid_package("Upper"));
    assert!(!valid_package(&"a".repeat(101)));
}

#[test]
fn check_packages_asks_for_one_to_forty_valid_names() {
    assert_eq!(check_packages(&[]), Err("name at least one package".to_string()));
    let many: Vec<String> = (0..41).map(|i| format!("p{i}")).collect();
    assert_eq!(check_packages(&many), Err("at most 40 packages at a time".to_string()));
    let bad = check_packages(&["ok".to_string(), "Bad".to_string()]).unwrap_err();
    assert!(bad.starts_with("`Bad` is not a package name"), "{bad}");
    assert_eq!(check_packages(&["curl".to_string(), "git".to_string()]), Ok(()));
}

#[test]
fn check_search_takes_one_to_six_plain_words() {
    assert!(check_search(&[]).is_err());
    assert!(check_search(&vec!["w".to_string(); 7]).is_err());
    assert_eq!(check_search(&["c++".to_string(), "lib.so_1".to_string()]), Ok(()));
    assert_eq!(check_search(&["-rf".to_string()]).unwrap_err(), "`-rf` is not a search word (letters, digits, + . _ - only)");
    assert!(check_search(&["a b".to_string()]).is_err(), "a space is not a plain word");
}

#[test]
fn clean_user_keeps_letters_digits_and_the_three_separators_and_never_starts_with_a_dot() {
    assert_eq!(clean_user("bob!@ x"), "bobx");
    assert_eq!(clean_user("a-b_c.d"), "a-b_c.d");
    assert_eq!(clean_user(".hidden"), "user");
    assert_eq!(clean_user("!!!"), "user");
    assert_eq!(clean_user(&"z".repeat(50)).len(), 40);
}

#[test]
fn a_complete_kernel_can_run_namespaces_and_reports_nothing_missing() {
    let p = full_probe();
    assert!(p.missing().is_empty());
    assert!(p.can_namespace());
    assert!(p.optional_missing().is_empty());
}

#[test]
fn an_empty_probe_names_each_namespace_option_it_lacks() {
    let missing = Probe::default().missing();
    assert_eq!(missing.len(), 6, "{missing:?}");
    assert_eq!(missing[0], "CONFIG_USER_NS");
    assert!(missing.contains(&"CONFIG_NET_NS".to_string()));
    assert!(!Probe::default().can_namespace());
}

#[test]
fn a_zero_user_namespace_limit_and_a_blocked_non_root_user_are_named() {
    let zero = Probe { max_user_ns: Some(0), ..full_probe() };
    assert_eq!(zero.missing(), vec!["sysctl user.max_user_namespaces is 0 (raise it)".to_string()]);
    let blocked = Probe { unprivileged_blocked: true, ..full_probe() };
    assert_eq!(blocked.missing(), vec!["this kernel or AppArmor blocks user namespaces for a user that is not root".to_string()]);
    let blocked_root = Probe { unprivileged_blocked: true, root: true, ..full_probe() };
    assert!(blocked_root.missing().is_empty(), "root is not held back by that switch");
}

#[test]
fn optional_limits_list_the_cgroup_controllers_and_the_filter_that_are_not_there() {
    let none = Probe { seccomp_filter: false, ..Default::default() };
    let v = none.optional_missing();
    assert_eq!(v.len(), 2);
    assert!(v[0].starts_with("cgroup v2 at /sys/fs/cgroup"));
    assert!(v[1].starts_with("CONFIG_SECCOMP_FILTER:"));
    let partial = Probe { controllers: vec!["memory".into(), "cpu".into()], ..full_probe() };
    let p = partial.optional_missing();
    assert_eq!(p, vec!["the pids cgroup controller (CONFIG_CGROUP_PIDS): that limit is not enforced".to_string()]);
}

#[test]
fn the_runtime_is_namespaced_when_the_kernel_can_do_it_and_a_pod_otherwise() {
    assert_eq!(choose_runtime(&full_probe(), false), Ok(Runtime::Namespaced));
    let no_user = Probe { user_ns: false, ..full_probe() };
    assert_eq!(choose_runtime(&no_user, true), Ok(Runtime::K3sPod));
    let err = choose_runtime(&no_user, false).unwrap_err();
    assert!(err.starts_with("this kernel cannot run a sandbox. Missing: CONFIG_USER_NS. "), "{err}");
}

#[test]
fn the_fallback_pod_has_no_privilege_no_service_account_and_its_limits() {
    let pod = pod_manifest("Bob_Smith", "dev", "registry.example/debian@sha256:abc");
    assert_eq!(pod["metadata"]["name"], "linuxapp-bob-smith-dev");
    assert_eq!(pod["metadata"]["namespace"], "iyakki-apps");
    assert_eq!(pod["spec"]["automountServiceAccountToken"], false);
    let c = &pod["spec"]["containers"][0];
    assert_eq!(c["image"], "registry.example/debian@sha256:abc");
    assert_eq!(c["securityContext"]["privileged"], false);
    assert_eq!(c["securityContext"]["allowPrivilegeEscalation"], false);
    assert_eq!(c["resources"]["limits"]["memory"], "2Gi");
    assert_eq!(c["resources"]["limits"]["cpu"], "2");
}

#[test]
fn the_pod_exec_command_runs_inside_the_apps_namespace() {
    let argv = pod_exec_argv("pod1", &["ls".to_string(), "-la".to_string()]);
    assert_eq!(argv, vec!["kubectl", "exec", "-n", "iyakki-apps", "pod1", "--", "ls", "-la"]);
}

#[test]
fn a_mount_point_is_the_folder_name_under_mnt_and_cleaned() {
    assert_eq!(default_dst(Path::new("/x/My Photos")), "/mnt/my-photos");
    assert_eq!(default_dst(Path::new("/x/Work_2026")), "/mnt/work_2026");
    assert_eq!(default_dst(Path::new("/")), "/mnt/folder", "a root with no name gets a plain name");
}

#[test]
fn the_default_sandbox_user_and_the_mount_point_constants_are_fixed() {
    assert_eq!(WORKSPACE_MOUNT, "/mnt/workspace");
    assert_eq!((MAX_MOUNTS, MAX_PACKAGES), (8, 40));
    assert_eq!(ExecOpts::default().timeout, Duration::from_secs(300));
    assert!(!ExecOpts::default().root);
}

/// KI-10703: a kernel without namespaces is said up front, in words that name what is missing and that nothing was downloaded.
#[test]
fn a_kernel_without_namespaces_is_refused_in_words_and_a_kernel_with_them_is_not() {
    assert_eq!(kernel_refusal(&full_probe()), None);
    let s = kernel_refusal(&Probe::default()).expect("a kernel with no namespaces is refused");
    assert!(s.contains("kernel") && s.contains("CONFIG_USER_NS") && s.contains("Nothing was downloaded"), "{s}");
    let zero = Probe { max_user_ns: Some(0), ..full_probe() };
    assert!(kernel_refusal(&zero).unwrap().contains("max_user_namespaces"));
}
