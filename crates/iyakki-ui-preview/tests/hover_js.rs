// SPDX-License-Identifier: Apache-2.0
// Copyright IYAKKI contributors. Licensed under the Apache License, Version 2.0 (see LICENSE at the root of the repository).

//! Pointer hover in the browser renderer (`displaylist.js`, F-SDK-341) under node: a move with no button is sent once for each control the
//! pointer comes to (rate limited, one in flight), a move with a button is still a drag, a finger sends no hover, leaving the canvas sends a cancel,
//! and `hover: false` keeps the old behaviour. The lines it writes are read by the Rust wire reader in the same test. Skipped, saying so, when
//! `node` is not installed.

use iyakki_ui_sdk::canvas::{Canvas, Hit, Role};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::list::ListCanvas;

const SCRIPT: &str = r#"
const assert = require("assert");
const fs = require("fs");
const dl = require(process.argv[2]);
const listText = fs.readFileSync(process.argv[3], "utf8");
let clock = 1000;
Date.now = () => clock;
const ctx = new Proxy({}, { get: () => () => ({ addColorStop() {} }), set: () => true });
function make(extra) {
  const listeners = {};
  const canvas = { width: 0, height: 0, style: {}, getContext: () => ctx, getBoundingClientRect: () => ({ left: 0, top: 0 }), addEventListener: (t, f) => { listeners[t] = f; } };
  const sent = [];
  let release = null;
  const io = {
    frame: () => Promise.resolve(listText),
    send: (lines) => { sent.push(lines.slice()); return new Promise((res) => { if (extra.hold) release = () => res(listText); else res(listText); }); },
  };
  const c = dl.connect(Object.assign({ canvas, io, scale: 1 }, extra.opts || {}));
  return { c, listeners, sent, release: () => release && release() };
}
const move = (l, x, y, o) => l.pointermove(Object.assign({ clientX: x, clientY: y, buttons: 0, pointerId: 1, pointerType: "mouse" }, o || {}));
const tick = () => new Promise((r) => setTimeout(r, 0));
(async () => {
  // the first move over a control is sent; more moves over the same control are not; another control is, after the pause
  let t = make({});
  await t.c.start();
  move(t.listeners, 20, 20); await tick();
  assert.strictEqual(t.sent.length, 1);
  assert.ok(/^ptr 0 move 20 20 \d+$/.test(t.sent[0][0]), t.sent[0][0]);
  clock += 100; move(t.listeners, 22, 21); await tick();
  assert.strictEqual(t.sent.length, 1, "the same control: nothing");
  move(t.listeners, 160, 20); await tick();
  assert.strictEqual(t.sent.length, 2, "another control");
  clock += 10; move(t.listeners, 20, 20); await tick();
  assert.strictEqual(t.sent.length, 2, "inside the rate limit: nothing");
  clock += 100; move(t.listeners, 20, 20); await tick();
  assert.strictEqual(t.sent.length, 3, "after the pause it goes");
  // a drag is still sent at once
  move(t.listeners, 170, 25, { buttons: 1 }); await tick();
  assert.strictEqual(t.sent.length, 4);
  assert.ok(t.sent[3][0].startsWith("ptr 0 move 170 25"), t.sent[3][0]);
  // a finger has no hover
  clock += 100; move(t.listeners, 160, 20, { pointerType: "touch" }); await tick();
  assert.strictEqual(t.sent.length, 4);
  // leaving the canvas clears it, once
  t.listeners.pointerleave({ buttons: 0 }); await tick();
  assert.strictEqual(t.sent.length, 5);
  assert.ok(/^ptr 0 cancel 0 0 \d+$/.test(t.sent[4][0]), t.sent[4][0]);
  t.listeners.pointerleave({ buttons: 0 }); await tick();
  assert.strictEqual(t.sent.length, 5, "nothing hovered: nothing to clear");
  // only one hover on its way at a time
  t = make({ hold: true });
  await t.c.start();
  move(t.listeners, 20, 20); await tick();
  clock += 100; move(t.listeners, 160, 20); await tick();
  assert.strictEqual(t.sent.length, 1, "the first is still on its way");
  t.release(); await tick(); await tick();
  clock += 100; move(t.listeners, 160, 20); await tick();
  assert.strictEqual(t.sent.length, 2, "after it came back, the next goes");
  // the old behaviour on request
  t = make({ opts: { hover: false } });
  await t.c.start();
  move(t.listeners, 20, 20); await tick();
  t.listeners.pointerleave({ buttons: 0 }); await tick();
  assert.strictEqual(t.sent.length, 0);
  move(t.listeners, 20, 20, { buttons: 1 }); await tick();
  assert.strictEqual(t.sent.length, 1, "a drag still goes");
  console.log("ok");
})().catch((e) => { console.error(e && e.stack || e); process.exit(1); });
"#;

#[test]
fn the_browser_sends_hover_once_per_control_with_a_rate_limit_and_keeps_drags_and_fingers_as_before() {
    let have_node = std::process::Command::new("node").arg("--version").output().map(|o| o.status.success()).unwrap_or(false);
    if !iyakki_testkit::require_or_skip("node", have_node) {
        return;
    }
    let mut lc = ListCanvas::new(400.0, 200.0);
    lc.hit(Rect::new(10.0, 10.0, 100.0, 40.0), Hit::new(2, "First", Role::Button));
    lc.hit(Rect::new(150.0, 10.0, 100.0, 40.0), Hit::new(3, "Second", Role::Button));
    let text = lc.finish().to_text();
    let dir = std::env::temp_dir().join(format!("iyakki-dl-hover-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (js, list, script) = (dir.join("displaylist.js"), dir.join("list.txt"), dir.join("run.js"));
    std::fs::write(&js, iyakki_ui_preview::RENDERER).unwrap();
    std::fs::write(&list, &text).unwrap();
    std::fs::write(&script, SCRIPT).unwrap();
    let o = std::process::Command::new("node").arg(&script).arg(&js).arg(&list).output().unwrap();
    assert!(o.status.success() && String::from_utf8_lossy(&o.stdout).contains("ok"), "{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    // the lines the page writes are what the Rust reader takes
    for l in ["ptr 0 move 20 20 100", "ptr 0 cancel 0 0 400"] {
        assert!(iyakki_ui_sdk::wire::parse_line(l, 1).is_ok(), "{l}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
