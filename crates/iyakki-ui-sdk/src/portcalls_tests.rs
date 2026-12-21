//! The ratchet of direct port calls in the SDK apps (owner 2026-12-20: a press that calls a port on the thread that draws holds the mouse until the
//! port answers). Every place in an app's product source that calls its port directly (`self.port.`, `self.desk.`) is counted for each crate
//! `iyakki-app-*`; `docs/development/ui-port-call-sites.txt` keeps the numbers and a crate may never have MORE than its line. A new slow call goes
//! into a job (`jobs.rs`). The count is coarse on purpose (it does not tell a quick call from a slow one, see `docs/development/UI-BLOCKING-AUDIT.md`
//! for that): it makes a new call visible in a review. `dist/features/ui-port-calls.py` counts the same way and writes the list.
use std::collections::BTreeMap;
use std::path::Path;

const NEEDLES: [&str; 2] = ["self.port.", "self.desk."];

fn count_in(dir: &Path, n: &mut usize) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            count_in(&p, n);
        } else if p.extension().is_some_and(|x| x == "rs") && !p.file_name().is_some_and(|f| f.to_string_lossy().ends_with("tests.rs")) {
            let text = String::from_utf8_lossy(&std::fs::read(&p).unwrap_or_default()).into_owned();
            *n += NEEDLES.iter().map(|x| text.matches(x).count()).sum::<usize>();
        }
    }
}

fn counted(crates: &Path) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for e in std::fs::read_dir(crates).unwrap().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let src = e.path().join("src");
        if name.starts_with("iyakki-app-") && src.is_dir() {
            let mut n = 0;
            count_in(&src, &mut n);
            out.insert(name, n);
        }
    }
    out
}

#[test]
fn no_app_gains_a_direct_port_call() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let list = std::fs::read_to_string(root.join("docs/development/ui-port-call-sites.txt")).expect("docs/development/ui-port-call-sites.txt");
    let kept: BTreeMap<String, usize> = list.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).filter_map(|l| l.split_once(' ').map(|(k, v)| (k.to_string(), v.trim().parse().expect("a number")))).collect();
    let now = counted(&root.join("crates"));
    assert!(now.len() > 40 && now.values().sum::<usize>() > 1000, "the app crates were found: {}", now.len());
    let more: Vec<String> = now.iter().filter(|(k, v)| **v > kept.get(*k).copied().unwrap_or(0)).map(|(k, v)| format!("{k}: {v} direct port calls, the list allows {}", kept.get(k).copied().unwrap_or(0))).collect();
    assert!(more.is_empty(), "an app calls its port directly in a new place. A call that can take long belongs in a job (iyakki_ui_sdk::jobs); if it is quick and needed, raise the crate's line in docs/development/ui-port-call-sites.txt and say why:\n{}", more.join("\n"));
}

#[test]
fn the_count_sees_a_call_and_skips_the_tests() {
    let root = iyakki_testkit::TestRoot::new("portc");
    let dir = root.path().to_path_buf();
    let src = dir.join("iyakki-app-made-up/src");
    std::fs::create_dir_all(src.join("deep")).unwrap();
    std::fs::write(src.join("lib.rs"), "fn a(&mut self) { self.port.list(); self.desk.send(); }").unwrap();
    std::fs::write(src.join("deep/more.rs"), "fn b(&mut self) { self.port.save() }").unwrap();
    std::fs::write(src.join("tests.rs"), "fn t() { self.port.list() }").unwrap();
    std::fs::write(src.join("view_tests.rs"), "fn t() { self.port.list() }").unwrap();
    std::fs::create_dir_all(dir.join("iyakki-other/src")).unwrap();
    std::fs::write(dir.join("iyakki-other/src/lib.rs"), "self.port.x()").unwrap();
    let got = counted(&dir);
    assert_eq!(got, BTreeMap::from([("iyakki-app-made-up".to_string(), 3)]));
}
