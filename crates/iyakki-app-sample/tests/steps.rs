//! The step files of tests/steps/*.json run through the SDK step runner (F-SDK-9999k): the same checks an app-dev agent writes with no Rust.
//! Dumps land in tests/steps/out (not kept), a `golden` step would keep its file in tests/steps/golden (commit it; `IYAKKI_GOLDEN_WRITE=1 cargo test` updates it).

use std::path::Path;

use iyakki_app_sample::SampleApp;
use iyakki_ui_sdk::app::UiApp;
use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
use iyakki_ui_sdk::host::Host;
use iyakki_ui_sdk::look::Look;
use iyakki_ui_sdk::testkit::{run_steps, StepOut};

#[test]
fn every_step_file_passes() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/steps");
    let mut files: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
    files.sort();
    assert!(!files.is_empty());
    for f in &files {
        let app = SampleApp::new();
        let id = app.id();
        let mut h = Host::new(app, Look::default(), Arrangement::single(360, 740), Box::new(MemDock::knowing(&[id])), Box::new(MemWallpaper::default()));
        let r = run_steps(&mut h, &std::fs::read_to_string(f).unwrap(), &mut DirOut::new(&dir));
        assert!(r.passed(), "\n{}\n{}", f.display(), r.render());
    }
}

/// Files in a folder: the part of a test that is allowed to touch the disk (the SDK itself has no machine access).
struct DirOut {
    root: std::path::PathBuf,
}

impl DirOut {
    fn new(root: &std::path::Path) -> DirOut {
        DirOut { root: root.to_path_buf() }
    }
}

impl StepOut for DirOut {
    fn put(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        let p = self.root.join(name);
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
        std::fs::write(&p, bytes).map_err(|e| format!("{}: {e}", p.display()))
    }
    fn get(&self, name: &str) -> Option<Vec<u8>> {
        std::fs::read(self.root.join(name)).ok()
    }
    fn wants_update(&self) -> bool {
        std::env::var("IYAKKI_GOLDEN_WRITE").map(|v| v == "1").unwrap_or(false)
    }
}
