// SPDX-License-Identifier: Apache-2.0
// Copyright IYAKKI contributors. Licensed under the Apache License, Version 2.0 (see LICENSE at the root of the repository).

//! The keys of the browser renderer (`displaylist.js`, F-SDK-342) under node: a plain key is the line it always was, Ctrl or Alt with a key and Shift
//! with a named key are `keym` lines, Home, End, Page Up, Page Down and F1 to F12 are named, Meta stays the browser's, AltGr is a typed character, and
//! every line the page writes is read by the Rust wire reader in the same test. Fails when `node` is not installed (`require_or_skip`; a skip needs IYAKKI_ALLOW_SKIP=1).

const SCRIPT: &str = r#"
const assert = require("assert");
const dl = require(process.argv[2]);
const ctx = new Proxy({}, { get: () => () => ({ addColorStop() {} }), set: () => true });
const listeners = {};
const canvas = { width: 0, height: 0, style: {}, getContext: () => ctx, getBoundingClientRect: () => ({ left: 0, top: 0 }), addEventListener: (t, f) => { listeners[t] = f; } };
const sent = [];
const io = { frame: () => Promise.resolve("iyakki-display-list 1 100 100\n"), send: (lines) => { sent.push(...lines); return Promise.resolve("iyakki-display-list 1 100 100\n"); } };
dl.connect({ canvas, io, scale: 1 });
const out = [];
function press(ev) {
  let prevented = false;
  const before = sent.length;
  listeners.keydown(Object.assign({ ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, getModifierState: () => false, preventDefault() { prevented = true; } }, ev));
  const line = sent.length > before ? sent[sent.length - 1] : null;
  return { line, prevented };
}
const expect = (ev, line, prevented) => {
  const r = press(ev);
  assert.strictEqual(r.line, line, JSON.stringify(ev));
  if (line !== null) assert.strictEqual(r.prevented, prevented, "preventDefault " + JSON.stringify(ev));
  if (line) out.push(line);
};
(async () => {
  // what the page always wrote
  expect({ key: "a" }, "key char a", true);
  expect({ key: "A", shiftKey: true }, "key char A", true);
  expect({ key: "Enter" }, "key enter", true);
  expect({ key: "ArrowUp" }, "key up", true);
  expect({ key: "Escape" }, "key esc", true);
  expect({ key: "Tab" }, "key tab", true);
  expect({ key: " " }, "key char %20", true);
  // the new names
  expect({ key: "Home" }, "key home", true);
  expect({ key: "End" }, "key end", true);
  expect({ key: "PageUp" }, "key pageup", true);
  expect({ key: "PageDown" }, "key pagedown", true);
  expect({ key: "F5" }, "key f5", true);
  expect({ key: "F12" }, "key f12", true);
  expect({ key: "F13" }, null);
  expect({ key: "Shift" }, null);
  expect({ key: "constructor" }, null);
  // modifiers
  expect({ key: "ArrowUp", shiftKey: true }, "keym shift up", true);
  expect({ key: "Tab", shiftKey: true }, "keym shift tab", true);
  expect({ key: "c", ctrlKey: true }, "keym ctrl char c", false);
  expect({ key: "C", ctrlKey: true, shiftKey: true }, "keym ctrl+shift char c", false);
  expect({ key: "x", altKey: true }, "keym alt char x", false);
  expect({ key: "Home", ctrlKey: true }, "keym ctrl home", false);
  expect({ key: "Enter", ctrlKey: true }, "keym ctrl enter", false);
  expect({ key: "F5", altKey: true, ctrlKey: true }, "keym ctrl+alt f5", false);
  // meta is the browser's; AltGr is a typed character
  expect({ key: "c", metaKey: true }, null);
  expect({ key: "@", ctrlKey: true, altKey: true, getModifierState: (n) => n === "AltGraph" }, "key char %40", true);
  expect({ key: "Home", ctrlKey: true, altKey: true, getModifierState: (n) => n === "AltGraph" }, null);
  // the line builder on its own
  assert.strictEqual(dl.input.key("q"), "key char q");
  assert.strictEqual(dl.input.key("q", { shift: true }), "key char q", "shift with a character is the character");
  assert.strictEqual(dl.input.key("Left"), null);
  console.log(JSON.stringify(out));
})().catch((e) => { console.error(e && e.stack || e); process.exit(1); });
"#;

#[test]
fn the_browser_writes_the_old_key_lines_unchanged_and_the_new_ones_the_rust_reader_takes() {
    let have_node = std::process::Command::new("node").arg("--version").output().map(|o| o.status.success()).unwrap_or(false);
    if !iyakki_testkit::require_or_skip("node", have_node) {
        return;
    }
    let dir = std::env::temp_dir().join(format!("iyakki-dl-keys-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (js, script) = (dir.join("displaylist.js"), dir.join("run.js"));
    std::fs::write(&js, iyakki_ui_preview::RENDERER).unwrap();
    std::fs::write(&script, SCRIPT).unwrap();
    let o = std::process::Command::new("node").arg(&script).arg(&js).output().unwrap();
    assert!(o.status.success(), "{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    let out = String::from_utf8_lossy(&o.stdout);
    let lines: Vec<String> = out.trim().trim_start_matches('[').trim_end_matches(']').split("\",\"").map(|s| s.trim_matches('"').to_string()).collect();
    assert!(lines.len() > 20, "{out}");
    for l in &lines {
        assert!(iyakki_ui_sdk::wire::parse_line(l, 1).is_ok(), "the Rust reader refuses '{l}'");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
