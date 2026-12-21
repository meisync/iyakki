//! F-SDK-721: the core program without the shell and the apps. What is built is locked in here so it cannot slip back, and what is not built yet is
//! counted so it can only shrink (docs/development/UI-OS-SPLIT-PLAN.md).
//!
//! * the UI-socket serving part of `iyakki-compose` (`--no-default-features`) holds neither `iyakki-shell` nor `iyakki-apps` (built);
//! * the image's feature set (`device`) does not enable the shell thread (`ui-thread`) and the image scripts build the core with it (built);
//! * the browser front end of the core (`iyakki-remote`) links no shell unless the cargo feature `inprocess-shell` asks for it, and the image's
//!   feature set does not (F-SDK-1361, F-SDK-1420: a browser tab is drawn by the supervised program `iyakki-ui`);
//! * the places where the core's own code names `iyakki_shell::` only shrink, and every one of them sits in an item of the shell thread build
//!   (`ui-thread`, dev builds): the image's core does not name the shell crate at all (F-SDK-1480);
//! * the image's tree holds NO `iyakki-shell` and NO `iyakki-apps`: the chat run starter the UI socket serves is built over `iyakki-chatrun`, a crate below the
//!   apps (F-SDK-1483), and `apps-wiring` of the composition root is for the dev and in-process paths only.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The crate names of a `cargo tree` (normal edges, no dev-dependencies). A failing `cargo tree` is a failing test, never an empty answer.
fn tree(args: &[&str]) -> BTreeSet<String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let out = Command::new(cargo).current_dir(root()).arg("tree").args(["--offline", "--locked", "-e", "normal", "--prefix", "none"]).args(args).output().expect("cargo tree could not be started");
    assert!(out.status.success(), "cargo tree {args:?} failed: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.split_whitespace().next()).map(str::to_string).collect()
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(root().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

#[test]
fn the_ui_socket_serving_part_of_the_composition_root_holds_neither_the_shell_nor_the_apps() {
    let serving = tree(&["-p", "iyakki-compose", "--no-default-features"]);
    for banned in ["iyakki-shell", "iyakki-apps"] {
        assert!(!serving.contains(banned), "{banned} is in the tree of iyakki-compose without `shell-wiring`");
    }
    for needed in ["iyakki-ui-rpc", "iyakki-ui-client", "iyakki-agent"] {
        assert!(serving.contains(needed), "{needed} must stay: it is what serves the socket");
    }
    // the check means something: with the feature on (the default) both are there
    let wired = tree(&["-p", "iyakki-compose"]);
    assert!(wired.contains("iyakki-shell") && wired.contains("iyakki-apps"), "the default tree of iyakki-compose lost the shell: this test needs a new reference");
}

#[test]
fn the_image_feature_set_has_no_shell_thread_and_a_dev_build_keeps_it() {
    let toml = read("crates/iyakki-core/Cargo.toml");
    let feature = |name: &str| -> String { toml.lines().find(|l| l.trim_start().starts_with(&format!("{name} = "))).unwrap_or_else(|| panic!("feature {name} missing")).to_string() };
    assert!(feature("default").contains("\"ui-thread\""), "a dev build keeps the shell thread");
    assert!(!feature("device").contains("ui-thread"), "the image's program must not enable the shell thread");
    assert!(feature("ui-thread").contains("\"shell\""), "the thread needs the shell");
    // the image's own build commands use the device feature set
    for script in ["dist/buildroot/build.sh", "dist/buildroot/repack.sh", "dist/buildroot/quick-push.sh", "dist/devtest/qemu-current.sh"] {
        let text = read(script);
        let core_builds: Vec<&str> = text.lines().filter(|l| l.contains("cargo build") && l.contains("-p iyakki-core") && !l.contains("--features headless")).collect();
        assert!(!core_builds.is_empty(), "{script}: no build of the core found");
        for l in core_builds {
            assert!(l.contains("--no-default-features") && l.contains("iyakki-core/device"), "{script}: the image builds the core with the default features: {l}");
        }
    }
}

/// The lines of a core source file that name `iyakki_shell::` outside tests and comments (a test module closes a file in this code base).
fn shell_uses(text: &str) -> usize {
    let mut n = 0;
    for l in text.lines() {
        if l.starts_with("#[cfg(test)]") || l.starts_with("#[cfg(all(test") {
            break;
        }
        if l.trim_start().starts_with("//") {
            continue;
        }
        if l.contains("iyakki_shell::") {
            n += 1;
        }
    }
    n
}

/// The core's own code names the shell crate in these files, this many lines, ALL of them in items of the shell thread build (`ui-thread`, see
/// [`ungated_shell_uses`]). The numbers may only shrink; when a file reaches zero its line goes.
const CORE_SHELL_USES: [(&str, usize); 2] = [("boot.rs", 1), ("main.rs", 4)];

/// The lines of a core source file that name `iyakki_shell::` outside tests and comments in an item that is NOT gated on the feature `ui-thread`: the item is
/// the nearest `fn` that starts a line, and its attributes are the lines of column 0 right above it. Zero is the rule: the image's core names no shell.
fn ungated_shell_uses(text: &str) -> Vec<usize> {
    let lines: Vec<&str> = text.lines().collect();
    let mut bad = Vec::new();
    for (i, l) in lines.iter().enumerate() {
        if l.starts_with("#[cfg(test)]") || l.starts_with("#[cfg(all(test") {
            break;
        }
        if l.trim_start().starts_with("//") || !l.contains("iyakki_shell::") {
            continue;
        }
        let item = (0..=i).rev().find(|j| lines[*j].starts_with("fn ") || lines[*j].starts_with("pub fn ") || lines[*j].starts_with("static ") || lines[*j].starts_with("const "));
        let gated = item.is_some_and(|j| lines[..j].iter().rev().take_while(|a| a.starts_with("#[") || a.starts_with("///")).any(|a| a.starts_with("#[cfg") && a.contains("feature = \"ui-thread\"") && !a.contains("not(feature = \"ui-thread\")")));
        if !gated {
            bad.push(i + 1);
        }
    }
    bad
}

#[test]
fn the_core_naming_the_shell_crate_only_shrinks() {
    let dir = root().join("crates/iyakki-core/src");
    let mut seen: Vec<(String, usize)> = Vec::new();
    for e in std::fs::read_dir(&dir).expect("core src").flatten() {
        let p = e.path();
        if p.extension().is_some_and(|x| x == "rs") {
            let n = shell_uses(&std::fs::read_to_string(&p).expect("read"));
            if n > 0 {
                seen.push((p.file_name().unwrap().to_string_lossy().into_owned(), n));
            }
        }
    }
    seen.sort();
    for file in ["boot.rs", "main.rs", "svc.rs", "web.rs", "helpers.rs", "lib.rs"] {
        let bad = ungated_shell_uses(&std::fs::read_to_string(dir.join(file)).expect("read"));
        assert!(bad.is_empty(), "{file}: lines {bad:?} name iyakki_shell:: outside the shell thread build (`ui-thread`): the image's core must not link the shell");
    }
    for (file, n) in &seen {
        let allowed = CORE_SHELL_USES.iter().find(|(f, _)| f == file).map(|(_, c)| *c);
        match allowed {
            None => panic!("{file} names iyakki_shell:: {n} time(s) and is not on the list: the core must not gain uses of the shell crate"),
            Some(c) if *n > c => panic!("{file} names iyakki_shell:: {n} times, the list allows {c}"),
            Some(c) if *n < c => panic!("{file} names iyakki_shell:: {n} times, fewer than the {c} on the list: lower the number in CORE_SHELL_USES"),
            _ => {}
        }
    }
    for (file, c) in CORE_SHELL_USES {
        assert!(seen.iter().any(|(f, _)| f == file), "{file} no longer names iyakki_shell:: (the list says {c}): remove its line");
    }
}

#[test]
fn the_gate_counter_reads_what_it_says() {
    let text = "#[cfg(feature = \"ui-thread\")]\n/// doc\nfn a() {\n    iyakki_shell::x();\n}\n\n#[cfg(feature = \"shell\")]\nfn b() {\n    iyakki_shell::y();\n}\n\n#[cfg(all(feature = \"shell\", not(feature = \"ui-thread\")))]\nfn c() {\n    iyakki_shell::z();\n}\n";
    assert_eq!(ungated_shell_uses(text), vec![9, 14], "only the item gated on ui-thread passes; `not(ui-thread)` and `shell` do not");
}

#[test]
fn the_counter_reads_what_it_says() {
    let text = "use a;\n// iyakki_shell::x\n/// iyakki_shell::y\nlet z = iyakki_shell::splash::note();\nfn f() { iyakki_shell::a(); }\n#[cfg(test)]\nmod t { fn g() { iyakki_shell::b(); } }\n";
    assert_eq!(shell_uses(text), 2, "comments and the test module do not count");
}

/// The crates that depend on `krate` directly in the core's tree for `features`: from `cargo tree -i` (normal edges), the lines one level below it.
fn dependents(krate: &str, features: &[&str]) -> BTreeSet<String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let mut args = vec!["tree", "--offline", "--locked", "-e", "normal", "--depth", "1", "-i", krate, "-p", "iyakki-core", "--no-default-features"];
    args.extend_from_slice(features);
    let out = Command::new(cargo).current_dir(root()).args(&args).output().expect("cargo tree could not be started");
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        // a crate that is not in the tree at all is the answer "nobody", not a failure
        assert!(err.contains("did not match any packages"), "cargo tree {args:?} failed: {err}");
        return BTreeSet::new();
    }
    String::from_utf8_lossy(&out.stdout).lines().skip(1).filter_map(|l| l.trim_start_matches(['├', '└', '─', ' ', '│']).split_whitespace().next()).map(str::to_string).collect()
}

/// The image's tree holds the shell through NO crate any more (F-SDK-1480 with lane S9's F-SDK-1361): the list is empty and stays empty; a crate that
/// pulls the shell into `cargo tree -p iyakki-core --no-default-features --features device` fails this test.
const DEVICE_SHELL_DEPENDENTS: [&str; 0] = [];

#[test]
fn the_image_tree_holds_the_shell_only_through_the_named_crates() {
    let now = dependents("iyakki-shell", &["--features", "device"]);
    let allowed: BTreeSet<String> = DEVICE_SHELL_DEPENDENTS.iter().map(|s| s.to_string()).collect();
    let gained: Vec<_> = now.difference(&allowed).collect();
    assert!(gained.is_empty(), "new crates pull the shell into the core's image tree: {gained:?}");
    let gone: Vec<_> = allowed.difference(&now).collect();
    assert!(gone.is_empty(), "no longer pulling the shell: {gone:?}; remove them from DEVICE_SHELL_DEPENDENTS");
    assert!(!now.contains("iyakki-core"), "the core program itself must not depend on the shell crate in the image's feature set");
}

#[test]
fn the_image_has_no_shell_in_its_tree_with_or_without_the_browser_front_end() {
    // `device` and `device` minus `web`: the core's own part (UI socket, early-boot indicator, shell environment, chat run starter, browser front end) names no shell
    for features in [["--features", "device"], ["--features", "swarm,egress,shell"]] {
        assert!(dependents("iyakki-shell", &features).is_empty(), "iyakki-shell is in the tree of the core for {features:?}");
        // the apps are out of the image's tree too: the chat run starter lives in `iyakki-chatrun` (F-SDK-1483)
        let apps = dependents("iyakki-apps", &features);
        assert!(apps.is_empty(), "iyakki-apps is in the tree of the core for {features:?}, pulled in by {apps:?}");
    }
    // and the dev build keeps the shell thread: with `ui-thread` the core itself depends on the shell
    assert!(dependents("iyakki-shell", &["--features", "ui-thread"]).contains("iyakki-core"), "the dev build lost its shell thread");
}

#[test]
fn the_core_features_say_which_build_links_the_shell() {
    let toml = read("crates/iyakki-core/Cargo.toml");
    let feature = |name: &str| -> String { toml.lines().find(|l| l.trim_start().starts_with(&format!("{name} = "))).unwrap_or_else(|| panic!("feature {name} missing")).to_string() };
    assert!(!feature("shell").contains("\"dep:iyakki-shell\""), "the `shell` feature must not link the shell crate");
    assert!(!feature("shell").contains("apps-wiring"), "the image's `shell` feature must not wire the apps: the chat run starter is built below them (F-SDK-1483)");
    assert!(dependents("iyakki-apps", &["--features", "ui-thread"]).contains("iyakki-compose"), "the dev build still wires the apps through the composition root");
    assert!(feature("ui-thread").contains("dep:iyakki-shell") && feature("ui-thread").contains("iyakki-compose/shell-wiring"), "the shell thread build links the shell");
    assert!(!feature("web").contains("shell-wiring"), "the image's browser front end needs no shell wiring");
    assert!(feature("web-inprocess").contains("iyakki-compose/shell-wiring"), "the in-process browser screen needs the shell's core factory");
    assert!(toml.lines().any(|l| l.starts_with("iyakki-compose") && l.contains("default-features = false")), "the core takes the composition root without its default features");
}

#[test]
fn the_composition_root_wires_the_apps_without_the_shell() {
    let apps_only = tree(&["-p", "iyakki-compose", "--no-default-features", "--features", "apps-wiring"]);
    assert!(apps_only.contains("iyakki-apps") && !apps_only.contains("iyakki-shell"), "apps-wiring holds the apps but not the shell");
    let lib = read("crates/iyakki-compose/src/lib.rs");
    assert!(lib.contains("pub fn wire_apps()") && lib.contains("pub fn wire_core()"));
    assert!(lib.contains("iyakki_shellenv::install_start"), "the shell environment's start-up inputs are installed without the shell");
    assert!(read("crates/iyakki-core/src/main.rs").contains("iyakki_compose::wire_core();"), "the core calls the wiring that fits its features");
}

/// The crates `iyakki-chatrun` (the assistant's run engine, F-SDK-1483) must never depend on: it sits below them.
const CHATRUN_BANNED: [&str; 7] = ["iyakki-apps", "iyakki-shell", "iyakki-compose", "iyakki-agent", "iyakki-core", "iyakki-shellenv", "iyakki-gui"];

#[test]
fn the_run_engine_lives_below_the_apps_and_the_image_tree_holds_no_apps() {
    let below = tree(&["-p", "iyakki-chatrun"]);
    for banned in CHATRUN_BANNED {
        assert!(!below.contains(banned), "{banned} is in the tree of iyakki-chatrun: the run engine must sit below it");
    }
    // no app crate and no tile crate other than the plain tile API sits under the engine either
    let stray: Vec<_> = below.iter().filter(|c| c.starts_with("iyakki-app-") || (c.starts_with("iyakki-tile-") && !["iyakki-tile-api", "iyakki-tile-abi", "iyakki-tile-host"].contains(&c.as_str()))).collect();
    assert!(stray.is_empty(), "app or tile crates under the run engine: {stray:?}");
    // the check means something: the apps do depend on the engine
    let apps = tree(&["-p", "iyakki-apps"]);
    assert!(apps.contains("iyakki-chatrun"), "the apps lost their dependency on the run engine: this test needs a new reference");
    // the image's own tree: the engine is in, the apps and the shell are not (with and without the browser front end)
    for features in [["--features", "device"], ["--features", "swarm,egress,shell"]] {
        let mut args = vec!["-p", "iyakki-core", "--no-default-features"];
        args.extend_from_slice(&features);
        let image = tree(&args);
        assert!(image.contains("iyakki-chatrun"), "the core must build its chat runs over iyakki-chatrun ({features:?})");
        for banned in ["iyakki-apps", "iyakki-shell"] {
            assert!(!image.contains(banned), "{banned} is in the image's tree ({features:?})");
        }
    }
}

#[test]
fn the_engine_pieces_the_apps_used_to_hold_are_in_the_engine_and_the_apps_answer_to_the_old_paths() {
    // the chat run starter and the tool chain it calls
    for m in ["core_run", "tool_chain", "chat_settings", "chat_port", "chat_themes", "browser_config", "browser_data", "browser_forms"] {
        assert!(root().join(format!("crates/iyakki-chatrun/src/apps/{m}.rs")).is_file(), "{m} must live in iyakki-chatrun");
        assert!(!root().join(format!("crates/iyakki-apps/src/apps/{m}.rs")).exists(), "{m} came back into iyakki-apps");
    }
    let apps = read("crates/iyakki-apps/src/apps/mod.rs");
    assert!(apps.contains("pub use iyakki_chatrun::apps::{") && apps.contains("pub struct AppCx(pub RunCx);"), "the apps re-export the engine under the old paths and wrap its context");
    assert!(!apps.contains("pub struct AppCx {"), "the context's fields came back into the apps");
    // the composition root builds the run starter without the apps
    let lib = read("crates/iyakki-compose/src/lib.rs");
    let at = lib.find("pub fn core_run_starter(").expect("core_run_starter");
    let before = &lib[..at];
    assert!(!before.trim_end().ends_with("#[cfg(feature = \"apps-wiring\")]"), "core_run_starter is gated on the apps again");
    assert!(lib.contains("iyakki_chatrun::apps::core_run::CoreRunStarter") && !lib.contains("iyakki_apps::apps::core_run"), "the run starter must be the engine's");
    // the engine's own source never names the apps, the shell or the agent crate
    for entry in std::fs::read_dir(root().join("crates/iyakki-chatrun/src/apps")).unwrap().flatten() {
        let text = std::fs::read_to_string(entry.path()).unwrap();
        for banned in ["iyakki_apps::", "iyakki_shell::", "iyakki_agent::"] {
            let code: String = text.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
            assert!(!code.contains(banned), "{} names {banned}", entry.path().display());
        }
    }
}

#[test]
fn the_image_draws_its_boot_screen_from_the_program_and_the_core_keeps_an_indicator() {
    let boot = read("crates/iyakki-core/src/boot.rs");
    assert!(boot.contains("iyakki_splash::early::run_indicator") && boot.contains("iyakki_splash::early::STATUS_FILE"), "the core runs the early-boot indicator");
    assert!(boot.contains("write_boot_status(Path::new(iyakki_splash::early::STATUS_FILE), iyakki_splash::early::Phase::Ready)"), "the core says ready when its boot work is done");
    let ui = read("crates/iyakki-ui-bin/src/main.rs");
    let (boot_at, env_at, over_at) = (ui.find("BootScreen::for_start(").expect("the program starts the boot screen"), ui.find("environment(path").unwrap(), ui.find("boot.hand_over(true)").expect("the program hands the display over"));
    assert!(boot_at < env_at && env_at < over_at, "the program draws the boot screen before it waits for the core and lets go after its environment is built");
}

#[test]
fn what_the_core_needs_below_the_shell_lives_below_the_shell() {
    // the boot screen's state and picture, the host name code, the shell paths and the `iyakki top` report no longer come from the shell or the apps
    let below = tree(&["-p", "iyakki-splash"]);
    for banned in ["iyakki-shell", "iyakki-apps", "iyakki-agent"] {
        assert!(!below.contains(banned), "{banned} is in the tree of iyakki-splash");
    }
    let local = tree(&["-p", "iyakki-core-local"]);
    for banned in ["iyakki-shell", "iyakki-apps"] {
        assert!(!local.contains(banned), "{banned} is in the tree of iyakki-core-local");
    }
    // and the apps and the shell still answer to the old paths (re-exports), so no tile changed
    let apps = read("crates/iyakki-apps/src/lib.rs");
    assert!(apps.contains("pub use iyakki_core_local::hostname;") && apps.contains("pub use iyakki_splash as splash;"));
    assert!(read("crates/iyakki-shell/src/shell.rs").contains("pub use iyakki_core_local::shellpaths::ShellPaths;"));
}

#[test]
fn the_shell_environment_and_its_construction_live_below_the_shell() {
    // F-SDK-1360: `ShellEnv`, `from_paths`, `from_remote`, the sound start-up plan, the temp sweep and the browser network are built by a crate that
    // names neither the shell nor the apps nor the agent; the shell and the core's run starter answer to the old paths
    let below = tree(&["-p", "iyakki-shellenv"]);
    for banned in ["iyakki-shell", "iyakki-apps", "iyakki-agent", "iyakki-compose"] {
        assert!(!below.contains(banned), "{banned} is in the tree of iyakki-shellenv");
    }
    let shell = read("crates/iyakki-shell/src/shell.rs");
    assert!(shell.contains("pub use iyakki_shellenv::{RemoteParts, ShellEnv};"), "the shell re-exports the environment");
    assert!(!shell.contains("pub struct ShellEnv") && !shell.contains("pub fn from_paths"), "the environment came back into the shell crate");
    // the core builds the chat run starter in the composition root and the environment from the crate below the shell
    for file in ["main.rs", "svc.rs", "web.rs"] {
        let text = read(&format!("crates/iyakki-core/src/{file}"));
        assert!(!text.contains("iyakki_shell::shell::ShellEnv") && !text.contains("iyakki_shell::shell::core_run_starter"), "{file} names the shell for the environment");
    }
    assert!(read("crates/iyakki-compose/src/lib.rs").contains("pub fn core_run_starter("));
    // the permission layer the starter uses lives below the shell too
    assert!(read("crates/iyakki-core-local/src/lib.rs").contains("pub mod osguard;"));
}

/// The files of `iyakki-remote/src` (recursively) with the lines that name `iyakki_shell::` outside comments.
fn remote_shell_uses() -> Vec<(String, usize)> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in std::fs::read_dir(dir).expect("remote src").flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x == "rs") {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(&root().join("crates/iyakki-remote/src"), &mut files);
    let mut seen = Vec::new();
    for p in files {
        let text = std::fs::read_to_string(&p).expect("read");
        let n = text.lines().filter(|l| !l.trim_start().starts_with("//") && l.contains("iyakki_shell::")).count();
        if n > 0 {
            seen.push((p.strip_prefix(root().join("crates/iyakki-remote/src")).unwrap().display().to_string(), n));
        }
    }
    seen.sort();
    seen
}

#[test]
fn the_browser_front_end_names_the_shell_only_in_the_file_behind_the_feature() {
    // F-SDK-1361, F-SDK-1420: `iyakki-remote` names `iyakki_shell` in the in-process screen and nowhere else; the file is compiled only with `inprocess-shell`
    let seen = remote_shell_uses();
    let names: Vec<&str> = seen.iter().map(|(f, _)| f.as_str()).collect();
    assert_eq!(names, ["shellscreen.rs"], "iyakki_shell is named outside shellscreen.rs: {seen:?}");
    let lib = read("crates/iyakki-remote/src/lib.rs");
    assert!(lib.contains("#[cfg(feature = \"inprocess-shell\")]\npub mod shellscreen;"), "shellscreen must be behind the feature");
    let screen = read("crates/iyakki-remote/src/screen.rs");
    assert!(screen.contains("#[cfg(feature = \"inprocess-shell\")]\npub use crate::shellscreen::"), "the in-process gate is re-exported behind the feature only");
    // the core builds its browser gate through `default_gate`, never `ShellGate` itself
    for file in ["web.rs", "main.rs"] {
        assert!(!read(&format!("crates/iyakki-core/src/{file}")).contains("ShellGate"), "{file} names the in-process gate");
    }
}

#[test]
fn the_browser_front_end_has_no_shell_in_its_tree_without_the_feature_and_the_image_does_not_ask_for_it() {
    let plain = tree(&["-p", "iyakki-remote"]);
    for banned in ["iyakki-shell", "iyakki-apps", "iyakki-compose"] {
        assert!(!plain.contains(banned), "{banned} is in the tree of iyakki-remote without `inprocess-shell`");
    }
    for needed in ["iyakki-websession", "iyakki-webview", "iyakki-shellenv"] {
        assert!(plain.contains(needed), "{needed} must stay: it is how a tab is drawn without a shell");
    }
    // the check means something: with the feature on, the shell is there
    assert!(tree(&["-p", "iyakki-remote", "--features", "inprocess-shell"]).contains("iyakki-shell"), "the feature no longer brings the shell: this test needs a new reference");
    // the image's feature set and the one of its build commands do not enable it; a dev build (the default) does
    let toml = read("crates/iyakki-core/Cargo.toml");
    let feature = |name: &str| -> String { toml.lines().find(|l| l.trim_start().starts_with(&format!("{name} = "))).unwrap_or_else(|| panic!("feature {name} missing")).to_string() };
    assert!(!feature("device").contains("web-inprocess"), "the image's feature set must not enable the in-process browser screen");
    assert!(feature("default").contains("\"web-inprocess\""), "a dev build keeps the in-process browser screen");
    assert!(toml.lines().any(|l| l.starts_with("web-inprocess = ") && l.contains("iyakki-remote/inprocess-shell")), "web-inprocess is what turns the remote feature on");
    // and the core's own tree with the image's features holds the shell through no browser crate
    let dependents = dependents("iyakki-shell", &["--features", "device"]);
    assert!(!dependents.contains("iyakki-remote"), "iyakki-remote pulls the shell into the image's tree again");
}

#[test]
fn the_screen_program_serves_the_browser_sessions_and_maps_the_keys_the_core_no_longer_understands() {
    // the mapping of browser key names to the shell's events is the shell's; the core's crate carries the names as data
    assert!(read("crates/iyakki-shell/src/webinput.rs").contains("pub fn to_event("));
    assert!(read("crates/iyakki-ui-bin/src/websessions.rs").contains("webinput::to_event"));
    let remote = read("crates/iyakki-remote/src/input.rs");
    assert!(!remote.contains("Key::Ctrl") && !remote.contains("Nav::"), "the key mapping came back into the core's crate");
    // the program asks the core for sessions over the socket: the root object is registered by the composition root
    assert!(read("crates/iyakki-compose/src/rpc.rs").contains("serve_web_sessions"));
    // the shared crate holds no shell, no apps, no agent
    let shared = tree(&["-p", "iyakki-websession"]);
    for banned in ["iyakki-shell", "iyakki-apps", "iyakki-agent", "iyakki-compose", "iyakki-core"] {
        assert!(!shared.contains(banned), "{banned} is in the tree of iyakki-websession");
    }
}
