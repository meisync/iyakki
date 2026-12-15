//! `iyakki sdk`: init for each kind, the refusals, the typings file, doctor with no device / an unreachable one / a working one, docs.

use std::path::PathBuf;

use serde_json::json;

use super::*;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-sdkcli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn dev(name: &str) -> Device {
    Device { name: name.into(), host: "192.0.2.7".into(), addr: String::new(), port: 7979, fingerprint: "ab:cd".into(), account: "admin".into(), paired_at: 0, seen_at: 0 }
}

#[test]
fn each_kind_makes_its_files_and_the_agent_files() {
    let cases: [(&str, &[&str]); 4] = [
        ("tile", &["index.html", "app.js", "app.json", "iyakki-app.json", "tests/app.test.js"]),
        ("skill", &["skill.md", "iyakki-app.json", "tests/test_skill.py"]),
        ("mcp", &["server.py", "iyakki-app.json", "tests/test_server.py"]),
        ("service", &["server.py", "Dockerfile", ".dockerignore", "deploy/app.yaml", "tests/test_server.py", "README.md"]),
    ];
    for (kind, files) in cases {
        let cwd = tmp(kind);
        let msg = init("meeting-notes", kind, None, &cwd).unwrap();
        let p = cwd.join("meeting-notes");
        for f in files.iter().chain(["CLAUDE.md", "AGENTS.md", "iyakki.d.ts", ".gitignore"].iter()) {
            assert!(p.join(f).is_file(), "{kind}: missing {f}");
        }
        assert!(msg.contains("Next:"), "{msg}");
        for md in ["CLAUDE.md", "AGENTS.md"] {
            let t = std::fs::read_to_string(p.join(md)).unwrap();
            assert!(t.contains("meeting-notes") && !t.contains("__") && !t.contains("<!--"), "{kind} {md}: {t}");
            for must in ["iyakki dev logs", "iyakki dev screenshot", "iyakki pkg validate", "ask the person", "Permissions"] {
                assert!(t.contains(must), "{kind} {md} lacks {must}");
            }
            assert!(t.contains("iyakki dev push . --watch"), "{kind} {md}");
        }
        // only the section of this kind is kept
        let t = std::fs::read_to_string(p.join("CLAUDE.md")).unwrap();
        assert_eq!(t.contains("This is a tile app"), kind == "tile");
        assert_eq!(t.contains("This is a service for k3s"), kind == "service");
        assert_eq!(t.contains("tile_test"), kind == "tile", "tile_test is named for tile apps");
        if kind == "service" {
            assert!(!std::fs::read_to_string(p.join("deploy/app.yaml")).unwrap().contains("__NAME__"));
        }
    }
}

#[test]
fn tile_instructions_name_tile_test() {
    let cwd = tmp("tilet");
    init("clock", "tile", None, &cwd).unwrap();
    assert!(std::fs::read_to_string(cwd.join("clock/AGENTS.md")).unwrap().contains("tile_test"));
}

#[test]
fn it_refuses_a_folder_with_files_a_bad_name_and_an_unknown_kind_and_writes_nothing() {
    let cwd = tmp("refuse");
    std::fs::create_dir_all(cwd.join("busy")).unwrap();
    std::fs::write(cwd.join("busy/mine.txt"), "keep").unwrap();
    for kind in KINDS {
        let e = init("busy", kind, None, &cwd).unwrap_err();
        assert!(e.contains("already has files"), "{kind}: {e}");
    }
    assert_eq!(std::fs::read_dir(cwd.join("busy")).unwrap().count(), 1);
    assert_eq!(std::fs::read_to_string(cwd.join("busy/mine.txt")).unwrap(), "keep");
    assert!(init("Bad Name", "tile", None, &cwd).unwrap_err().contains("lowercase"));
    assert!(init("ok", "game", None, &cwd).unwrap_err().contains("unknown kind"));
    assert!(!cwd.join("ok").exists() && !cwd.join("Bad Name").exists());
    // an existing but empty folder is fine, and --dir chooses the place
    std::fs::create_dir_all(cwd.join("empty")).unwrap();
    init("ok", "skill", Some("empty"), &cwd).unwrap();
    assert!(cwd.join("empty/skill.md").is_file());
    init("deep", "tile", Some("a/b/c"), &cwd).unwrap();
    assert!(cwd.join("a/b/c/index.html").is_file());
}

#[test]
fn gitignore_covers_keys_and_build_output() {
    let cwd = tmp("gi");
    init("x1", "tile", None, &cwd).unwrap();
    let g = std::fs::read_to_string(cwd.join("x1/.gitignore")).unwrap();
    for w in ["*.key", "*.iyp", "build/"] {
        assert!(g.lines().any(|l| l == w), "{w}");
    }
}

#[test]
fn the_typings_are_there_and_cover_every_namespace_of_the_bridge() {
    let cwd = tmp("dts");
    init("x2", "tile", None, &cwd).unwrap();
    let t = std::fs::read_to_string(cwd.join("x2/iyakki.d.ts")).unwrap();
    assert_eq!(t, D_TS);
    for w in ["declare const iyakki", "interface Window", "info(): AppInfo", "openFile()", "saveFile(", "ask(question: string)", "show(title: string, body: string)", "toast(text: string)"] {
        assert!(t.contains(w), "{w}");
    }
    for ns in ["app", "storage", "ui", "host", "clipboard", "notify", "agent"] {
        assert!(t.contains(&format!("readonly {ns}: ")) && t.contains(&format!("// ---- {ns} ----")), "{ns}");
    }
    for cap in ["storage", "files", "clipboard", "notifications", "agent"] {
        assert!(t.contains(&format!("\"{cap}\"")), "{cap}");
    }
    // braces are balanced (a cheap parse check)
    assert_eq!(t.matches('{').count(), t.matches('}').count());
    assert_eq!(t.matches('(').count(), t.matches(')').count());
}

#[test]
fn the_templates_and_the_mcp_note_are_marked() {
    let m = include_str!("../../../dist/sdk/templates/.mcp.json");
    assert!(m.contains("WHEN AVAILABLE") && m.contains("NOT BUILT"));
    assert!(serde_json::from_str::<Value>(m).is_ok());
    assert!(include_str!("../../../dist/sdk/EMULATOR.md").contains("NOT BUILT"));
}

#[test]
fn doctor_with_no_device_is_plain_and_does_not_probe() {
    let dir = tmp("doc0");
    let out = doctor(&Home::at(&dir), &|_| panic!("no device to ask"));
    assert!(out.contains("iyakki ") && out.contains("Paired device: none"), "{out}");
    assert!(out.contains("Next step") && out.contains("iyakki dev pair"), "{out}");
    assert!(out.contains("iyakki pkg validate"), "still useful offline: {out}");
}

#[test]
fn doctor_with_a_paired_but_unreachable_device_says_what_to_check() {
    let dir = tmp("doc1");
    let h = Home::at(&dir);
    h.add(dev("mini")).unwrap();
    let out = doctor(&h, &|_| Err("cannot reach 192.0.2.7:7979: timed out".into()));
    assert!(out.contains("Paired device: mini (default)") && out.contains("192.0.2.7:7979"), "{out}");
    assert!(out.contains("mini does not answer: cannot reach") && out.contains("Next step") && out.contains("Developer mode"), "{out}");
}

#[test]
fn doctor_with_an_answering_device_reports_scopes_and_the_next_step() {
    let dir = tmp("doc2");
    let h = Home::at(&dir);
    h.add(dev("mini")).unwrap();
    let ok = |scopes: serde_json::Value| move |_: &Device| Ok(json!({"computer": "laptop", "role": "admin", "status": "on", "scopes": scopes}));
    let out = doctor(&h, &ok(json!(["install", "debug"])));
    assert!(out.contains("mini answers") && out.contains("Scopes held: install, debug") && out.contains("iyakki dev push . --watch"), "{out}");
    let out = doctor(&h, &ok(json!([])));
    assert!(out.contains("Scopes held: none") && out.contains("scope `install`"), "{out}");
}

#[test]
fn docs_lists_the_guides_and_every_path_exists() {
    let all = docs(None).unwrap();
    for t in DOCS {
        assert!(all.contains(t.1), "{}", t.1);
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for t in DOCS {
        assert!(root.join(t.1).is_file(), "{} is listed but missing", t.1);
    }
    assert!(docs(Some("tile")).unwrap().contains("docs/APP-AUTHORING.md"));
    let e = docs(Some("nope")).unwrap_err();
    assert!(e.contains("topics:") && e.contains("emulator"), "{e}");
}

#[test]
fn run_dispatches_and_the_emulator_says_it_is_not_built() {
    let mut lines = Vec::new();
    run(&[], &mut |s| lines.push(s.to_string())).unwrap();
    assert!(lines[0].contains("init <name>") && lines[0].contains("doctor") && lines[0].contains("docs"));
    run(&["docs".into()], &mut |s| lines.push(s.to_string())).unwrap();
    assert!(lines[1].contains("Guides"));
    assert!(run(&["emulator".into(), "start".into()], &mut |_| {}).unwrap_err().contains("not built"));
    assert!(run(&["init".into()], &mut |_| {}).unwrap_err().contains("usage"));
    assert!(run(&["nope".into()], &mut |_| {}).is_err());
    assert_eq!(positional(&["init".into(), "a".into(), "--kind".into(), "mcp".into(), "--dir".into(), "d".into()]), ["init", "a"]);
}

#[test]
fn the_emulator_commands_go_to_the_emulator_program() {
    // without a tile folder the program (or, when it is not built here, the message that names it) answers
    for c in ["check", "test", "shot", "emulate"] {
        let e = run(&[c.into()], &mut |_| {}).unwrap_err();
        assert!(e.contains("iyakki-sdk-emulator"), "{c}: {e}");
    }
    assert!(USAGE.contains("check|test|shot|emulate TILE"));
}

#[test]
fn the_typings_cover_every_namespace_call_and_capability_of_the_bridge_manifest() {
    use iyakki_core_api::sdkbridge as bridge;
    let t = D_TS;
    assert!(t.contains(&format!("SDK version {}", bridge::SDK_VERSION)), "the header names the SDK version");
    for n in bridge::NAMESPACES {
        // the discovery calls are members of Bridge itself; every other namespace has a block and a member
        if matches!(n.name, "sdk") {
            for w in ["has(name: string)", "capabilities()", "call(op: string"] {
                assert!(t.contains(w), "{w}");
            }
            continue;
        }
        assert!(t.contains(&format!("readonly {}: ", n.name)) && t.contains(&format!("// ---- {} ----", n.name)), "namespace {}", n.name);
        for o in n.ops {
            // `panel.add` and `queue.add` are members of a nested object: the last part is the member name
            let member = o.name.rsplit('.').next().unwrap();
            let seen = t.contains(&format!("{member}(")) || t.contains(&format!("{member}<"));
            assert!(seen, "{}.{} has no declaration", n.name, o.name);
        }
    }
    for c in bridge::CAPABILITIES {
        assert!(t.contains(&format!("{}?:", c.key)) || t.contains(&format!("\"{}\"", c.key)), "capability {} is not in the typings", c.key);
    }
    for code in ["Unsupported", "BudgetStop"] {
        assert!(t.contains(&format!("\"{code}\"")), "{code}");
    }
}

// ---- `iyakki sdk test APP SCRIPT.json` (F-SDK-9999k): the app's own step runner over one script ------------------------------------------------

fn app_folder(tag: &str, with_runner: bool) -> PathBuf {
    let d = tmp(tag);
    std::fs::write(d.join("Cargo.toml"), "[package]\nname = \"iyakki-app-demo\"\n").unwrap();
    if with_runner {
        std::fs::create_dir_all(d.join("tests")).unwrap();
        std::fs::write(d.join("tests/steps.rs"), "// runner").unwrap();
    }
    d
}

fn script(d: &Path, name: &str, body: &str) -> PathBuf {
    let p = d.join(name);
    std::fs::write(&p, body).unwrap();
    p
}

#[test]
fn a_step_script_for_an_app_becomes_one_cargo_test_of_its_own_runner_with_the_script_named() {
    let d = app_folder("steps-ok", true);
    let s = script(&d, "mine.json", r#"{"steps":[{"tap":"More"},{"expect-text":"Pressed 1 times"}]}"#);
    let plan = steps_plan(&d.to_string_lossy(), &s.to_string_lossy()).unwrap();
    assert_eq!(plan.cwd, d);
    assert_eq!(plan.args, ["test", "--test", "steps", "--", "--nocapture"]);
    assert_eq!(plan.env, vec![("IYAKKI_STEP_FILE".to_string(), s.canonicalize().unwrap().to_string_lossy().to_string())]);
    // the same plan is what the command runs, and its exit code is the answer
    let mut seen = Vec::new();
    let mut said = Vec::new();
    let code = steps_run(&d.to_string_lossy(), &s.to_string_lossy(), &mut |p: &StepsPlan| {
        seen.push(p.args.clone());
        Ok(0)
    }, &mut |l| said.push(l.to_string()));
    assert_eq!((code, seen.len()), (Ok(()), 1));
    assert!(said.iter().any(|l| l.contains("mine.json")), "{said:?}");
    let failed = steps_run(&d.to_string_lossy(), &s.to_string_lossy(), &mut |_| Ok(101), &mut |_| {});
    assert!(failed.unwrap_err().contains("failed"), "a failing run is an error, never silent");
    let cannot = steps_run(&d.to_string_lossy(), &s.to_string_lossy(), &mut |_| Err("cargo was not found".into()), &mut |_| {});
    assert!(cannot.unwrap_err().contains("cargo was not found"));
}

#[test]
fn a_step_script_is_refused_before_anything_runs_when_the_app_or_the_file_is_not_what_it_says() {
    let ok = app_folder("steps-bad-a", true);
    let good = script(&ok, "a.json", r#"{"steps":[]}"#);
    let g = good.to_string_lossy().to_string();
    assert!(steps_plan("/nonexistent/app", &g).unwrap_err().contains("not a folder"));
    let bare = app_folder("steps-bad-b", false);
    assert!(steps_plan(&bare.to_string_lossy(), &g).unwrap_err().contains("tests/steps.rs"), "an app with no step runner says how to get one (iyakki new-app)");
    let nocargo = tmp("steps-bad-c");
    assert!(steps_plan(&nocargo.to_string_lossy(), &g).unwrap_err().contains("Cargo.toml"));
    let o = ok.to_string_lossy().to_string();
    assert!(steps_plan(&o, "/nonexistent/x.json").unwrap_err().contains("not there"));
    let txt = script(&ok, "a.txt", "{}");
    assert!(steps_plan(&o, &txt.to_string_lossy()).unwrap_err().contains(".json"));
    let broken = script(&ok, "b.json", "{not json");
    assert!(steps_plan(&o, &broken.to_string_lossy()).unwrap_err().contains("JSON"));
    let nosteps = script(&ok, "c.json", r#"{"other":1}"#);
    assert!(steps_plan(&o, &nosteps.to_string_lossy()).unwrap_err().contains("steps"));
    // a script is a folder-bound thing: no `..` out of the world, a symlink or a directory called x.json is not a file
    let dir = ok.join("d.json");
    std::fs::create_dir_all(&dir).unwrap();
    assert!(steps_plan(&o, &dir.to_string_lossy()).is_err());
}

#[test]
fn the_sdk_command_routes_test_with_a_json_script_to_the_app_runner_and_a_tile_folder_to_the_emulator() {
    assert!(is_step_script_call(&["test".to_string(), "app".to_string(), "x.json".to_string()]));
    assert!(!is_step_script_call(&["test".to_string(), "tile-folder".to_string()]), "the tile emulator keeps `test FOLDER`");
    assert!(!is_step_script_call(&["check".to_string(), "app".to_string(), "x.json".to_string()]));
    assert!(USAGE.contains("test APP SCRIPT.json"), "the usage text names it");
}
