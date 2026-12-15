//! The SDK app and the older DEV TOOLS tile, driven with the same boxes and buttons over the same files, must write the same output for every text tool
//! and every button that does not read the clock or a random number, and give the same sentence for a file the account may not read.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use iyakki_app_devtools::DevToolsApp;
use iyakki_tile_devtools::port::{DevToolsPort, NetJob};
use iyakki_ui_sdk::devtools::MemDevTools;

struct OldPort {
    files: Vec<(String, String)>,
}

impl DevToolsPort for OldPort {
    fn read_text_file(&self, path: &str, max: u64) -> Result<String, String> {
        match self.files.iter().find(|(p, _)| p == path) {
            Some((_, t)) if t.len() as u64 <= max => Ok(t.clone()),
            Some(_) => Err(format!("{path} is too big")),
            None => Err(format!("This account may not read {path}.")),
        }
    }
    fn home_dir(&self) -> PathBuf {
        PathBuf::from("/home/ada")
    }
    fn save_picture(&self, dir: &Path, name: &str, _bytes: &[u8]) -> Result<PathBuf, String> {
        Ok(dir.join(name))
    }
    fn png_with_dpi(&self, _w: u32, _h: u32, _rgba: &[u8], _dpi: f32) -> Result<Vec<u8>, String> {
        Ok(vec![0x89])
    }
    fn stamp(&self) -> String {
        "20261105-143012".into()
    }
    fn audit(&self, _action: &str, _detail: &str) {}
    fn start_ping(&self, _host: &str, _count: usize) -> Result<Arc<dyn NetJob>, String> {
        Err("no network in the parity test".into())
    }
    fn start_ports(&self, _host: &str, _spec: &str) -> Result<Arc<dyn NetJob>, String> {
        Err("no network in the parity test".into())
    }
    fn clipboard_paste(&self) -> Option<String> {
        None
    }
    fn clipboard_copy(&self, _text: &str) {}
}

/// The tools whose buttons are deterministic, with an input and a second box each.
const CASES: [(usize, &str, &str); 11] = [
    (0, "{\"b\":1,\"a\":[1,2,{\"c\":null}]}", ""),
    (1, "{\"items\":[{\"name\":\"a\",\"age\":31},{\"name\":\"b\",\"age\":20}]}", ".items[*].name"),
    (2, "hello world", ""),
    (3, "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIiwibmFtZSI6IkpvaG4gRG9lIiwiaWF0IjoxNTE2MjM5MDIyfQ.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c", "your-256-bit-secret"),
    (4, "https://example.org/a b?x=1&y=two words#top", ""),
    (5, "abc", ""),
    (7, "cat bat rat", "[cbr]at"),
    (8, "one\ntwo\nthree", "one\n2\nthree"),
    (9, "255", ""),
    (9, "a,b\n1,2", ""),
    (0, "not json", ""),
];

#[test]
fn every_deterministic_button_writes_the_same_output_in_both() {
    let old_port = OldPort { files: vec![] };
    let mut compared = 0;
    for (tool, input, aux) in CASES {
        let n = iyakki_ui_sdk::devtools::tools::TOOLS[tool].actions.len();
        for act in 0..n {
            let mut old = iyakki_tile_devtools::DevToolsApp::new();
            old.select(tool);
            old.input.set(input);
            old.aux.set(aux);
            old.run(act, &old_port);
            let mut new = DevToolsApp::new(Box::new(MemDevTools::new()));
            new.select(tool);
            new.set_input(input);
            new.set_aux(aux);
            new.run(act);
            assert_eq!((new.output().text.as_str(), new.output().err), (old.out.text.as_str(), old.out.err), "tool {tool} button {act} on {input:?}");
            compared += 1;
        }
    }
    assert!(compared > 25, "{compared}");
}

#[test]
fn a_file_the_account_may_not_read_gives_the_same_sentence_and_one_it_may_read_the_same_output() {
    let files = vec![("/data/x.json".to_string(), "{\"k\":[1,2]}".to_string())];
    let old_port = OldPort { files: files.clone() };
    let mem = MemDevTools::new();
    mem.add_file("/data/x.json", "{\"k\":[1,2]}");
    for path in ["@/data/x.json", "@/secret/y.json"] {
        let mut old = iyakki_tile_devtools::DevToolsApp::new();
        old.input.set(path);
        old.run(0, &old_port);
        let mut new = DevToolsApp::new(Box::new(mem.clone()));
        new.set_input(path);
        new.run(0);
        assert_eq!((new.output().text.as_str(), new.output().err), (old.out.text.as_str(), old.out.err), "{path}");
    }
}

#[test]
fn the_tools_the_buttons_and_their_order_are_the_same() {
    let old = iyakki_tile_devtools::DevToolsApp::new();
    let new = DevToolsApp::new(Box::new(MemDevTools::new()));
    for t in 0..iyakki_ui_sdk::devtools::tools::TOOLS.len() {
        let mut o = iyakki_tile_devtools::DevToolsApp::new();
        o.select(t);
        let mut n = DevToolsApp::new(Box::new(MemDevTools::new()));
        n.select(t);
        let (ol, nl): (Vec<String>, Vec<String>) = (o.buttons().into_iter().map(|(l, _)| l).collect(), n.buttons().into_iter().map(|(l, _)| l).collect());
        assert_eq!(nl, ol, "the buttons of tool {t} (the older tile's `short` window used one button for the QR kinds; the page here scrolls instead)");
    }
    let _ = (old, new);
}
