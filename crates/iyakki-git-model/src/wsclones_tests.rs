use super::*;

fn temp(tag: &str) -> std::path::PathBuf {
    let base = std::env::var("TMPDIR").unwrap_or_else(|_| "/tmp".into());
    let mut r = [0u8; 3];
    iyakki_sec::random_fill(&mut r).unwrap();
    let d = Path::new(&base).join(format!("wc-{tag}-{:02x}{:02x}{:02x}", r[0], r[1], r[2]));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn entry(path: &str) -> RepoEntry {
    RepoEntry { url: format!("https://git.example.org/o/{path}.git"), path: path.into(), state: "cloned".into(), ..Default::default() }
}

fn req(url: &str) -> AddRequest {
    AddRequest { url: url.into(), ..Default::default() }
}

#[test]
fn a_workspace_without_a_clones_list_is_one_clone_at_the_root() {
    let v = effective(&[], false);
    assert_eq!(v.len(), 1);
    assert_eq!(v[0].path, ROOT);
    let v = effective(&[], true);
    assert_eq!(v.len(), 1);
}

#[test]
fn a_listed_workspace_gets_the_root_clone_only_when_the_root_is_a_repository_and_not_listed() {
    let list = vec![entry("api"), entry("web")];
    assert_eq!(effective(&list, false).iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), ["api", "web"]);
    assert_eq!(effective(&list, true).iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), [".", "api", "web"]);
    let mut with_root = list.clone();
    with_root.insert(0, entry("."));
    assert_eq!(effective(&with_root, true).len(), 3, "a listed root is not added twice");
}

#[test]
fn a_path_belongs_to_the_clone_with_the_longest_matching_folder() {
    let clones = vec![entry("."), entry("api"), entry("api/vendor/x")];
    let of = |p: &str| clone_of(&clones, p).map(|c| c.path.clone());
    assert_eq!(of("api/src/main.rs").as_deref(), Some("api"));
    assert_eq!(of("api").as_deref(), Some("api"));
    assert_eq!(of("api/vendor/x/lib.rs").as_deref(), Some("api/vendor/x"));
    assert_eq!(of("README.md").as_deref(), Some("."));
    assert_eq!(of("./api/a.rs").as_deref(), Some("api"));
    assert_eq!(of("apiary/a.rs").as_deref(), Some("."), "`apiary` is not inside `api`");
    assert_eq!(of("../etc/passwd"), None);
    assert_eq!(of("/etc/passwd"), None);
    let no_root = vec![entry("api")];
    assert_eq!(clone_of(&no_root, "notes.txt").map(|c| c.path.clone()), None);
}

#[test]
fn paths_are_normalised_and_traversal_is_refused() {
    assert_eq!(normalize_rel("a//b/").as_deref(), Some("a/b"));
    assert_eq!(normalize_rel("./a").as_deref(), Some("a"));
    assert_eq!(normalize_rel(".").as_deref(), Some("."));
    assert_eq!(normalize_rel("").as_deref(), Some("."));
    assert_eq!(normalize_rel("a/../b"), None);
    assert_eq!(normalize_rel("/a"), None);
    assert_eq!(normalize_rel("a\\b"), None);
}

#[test]
fn the_same_remote_twice_gets_two_folders_for_two_branches() {
    let root = temp("twice");
    let mut repos = vec![];
    let mut a = req("https://git.example.org/team/app.git");
    a.branch = "main".into();
    let p1 = plan_add(&root, &repos, &a, false).unwrap();
    assert_eq!((p1.entry.path.as_str(), p1.entry.branch.as_str(), p1.entry.state.as_str()), ("app", "main", "pending"));
    repos.push(p1.entry);
    a.branch = "release".into();
    let p2 = plan_add(&root, &repos, &a, false).unwrap();
    assert_eq!(p2.entry.path, "app-2");
    assert_eq!(p2.entry.url, repos[0].url, "the same remote");
    // two different remotes
    repos.push(p2.entry);
    let p3 = plan_add(&root, &repos, &req("git@github.com:other/lib.git"), false).unwrap();
    assert_eq!(p3.entry.path, "lib");
    // an explicit folder that is taken is refused
    let mut c = req("https://git.example.org/team/app.git");
    c.folder = "App".into();
    assert!(plan_add(&root, &repos, &c, false).unwrap_err().contains("already exists"));
}

#[test]
fn credentials_in_an_address_are_refused_and_never_echoed() {
    let root = temp("cred");
    let token = "ghp_abcdefghijklmnopqrstuvwxyz0123456789";
    for u in [
        format!("https://user:{token}@github.com/o/r.git"),
        format!("https://{token}@github.com/o/r.git"),
        format!("https://github.com/o/r.git?access_token={token}"),
        format!("https://github.com/o/r.git#{token}"),
    ] {
        let e = plan_add(&root, &[], &req(&u), false).unwrap_err();
        assert!(!e.contains(token), "{e}");
        assert!(!e.is_empty());
    }
    // an ssh address keeps its `git@` user
    assert!(plan_add(&root, &[], &req("ssh://git@git.example.org:2222/team/app"), false).is_ok());
}

#[test]
fn only_https_and_ssh_are_allowed_and_local_paths_only_where_the_caller_allows_them() {
    let root = temp("scheme");
    for u in ["http://git.example.org/o/r.git", "git://git.example.org/o/r.git", "file:///srv/repo.git", "/srv/repo.git", "ext::sh -c id", "../x"] {
        assert!(plan_add(&root, &[], &req(u), false).is_err(), "{u}");
    }
    let p = plan_add(&root, &[], &req("file:///srv/repo.git"), true).unwrap();
    assert_eq!(p.entry.path, "repo");
}

#[test]
fn a_folder_outside_the_workspace_or_with_files_in_it_is_refused() {
    let root = temp("folder");
    for f in ["../x", "a/b", "/abs", ".hidden", ".", "..", "x y"] {
        let mut r = req("https://git.example.org/o/r.git");
        r.folder = f.into();
        assert!(plan_add(&root, &[], &r, false).is_err(), "{f}");
    }
    std::fs::create_dir_all(root.join("full")).unwrap();
    std::fs::write(root.join("full/a.txt"), "x").unwrap();
    let mut r = req("https://git.example.org/o/r.git");
    r.folder = "full".into();
    assert!(plan_add(&root, &[], &r, false).unwrap_err().contains("files in it"));
    std::fs::create_dir_all(root.join("empty")).unwrap();
    r.folder = "empty".into();
    assert_eq!(plan_add(&root, &[], &r, false).unwrap().entry.path, "empty");
    // a link is never used
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("/", root.join("lnk")).unwrap();
        r.folder = "lnk".into();
        assert!(plan_add(&root, &[], &r, false).is_err());
    }
}

#[test]
fn the_number_of_clones_is_capped_and_a_bad_branch_or_depth_is_refused() {
    let root = temp("cap");
    let full: Vec<RepoEntry> = (0..MAX_CLONES).map(|i| entry(&format!("r{i}"))).collect();
    let e = plan_add(&root, &full, &req("https://git.example.org/o/new.git"), false).unwrap_err();
    assert!(e.contains(&MAX_CLONES.to_string()), "{e}");
    assert!(plan_add(&root, &full[..MAX_CLONES - 1], &req("https://git.example.org/o/new.git"), false).is_ok());
    let mut r = req("https://git.example.org/o/new.git");
    r.branch = "bad..name".into();
    assert!(plan_add(&root, &[], &r, false).is_err());
    r.branch = "-x".into();
    assert!(plan_add(&root, &[], &r, false).is_err());
    r.branch = String::new();
    r.depth = 5_000_000;
    assert!(plan_add(&root, &[], &r, false).is_err());
}

#[test]
fn a_remove_forgets_or_deletes_a_listed_clone_and_never_the_root_or_an_unknown_one() {
    let repos = vec![entry("api"), entry("web")];
    assert_eq!(plan_remove(&repos, "api", false).unwrap(), RemovePlan { path: "api".into(), delete_files: false });
    assert!(plan_remove(&repos, "./web/", true).unwrap().delete_files);
    assert!(plan_remove(&repos, "nope", false).unwrap_err().contains("api, web"));
    assert!(plan_remove(&repos, ".", true).unwrap_err().contains("workspace"));
    assert!(plan_remove(&repos, "", false).is_err());
    assert!(plan_remove(&repos, "../x", true).is_err());
}
