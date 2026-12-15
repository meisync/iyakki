// Node tests of the page's file transfer (F-CLIENT-01): fake sockets, a fake DOM, no browser.
import { test } from "node:test";
import assert from "node:assert/strict";
import { createFiles, join, parent, CHUNK, MAX_FILE, TAG_FILE_OUT, TAG_FILE_IN } from "../files.js";

function rig(extra = {}) {
  const sent = [], bin = [], toasts = [], saved = [];
  const f = createFiles({ send: (o) => sent.push(o), sendBinary: (t, b) => bin.push([t, b]), toast: (m) => toasts.push(m), save: (n, p) => saved.push([n, p]), ...extra });
  f.setCaps(["picture", "files.transfer"]);
  return { f, sent, bin, toasts, saved };
}
const chunk = (id, bytes) => { const m = new Uint8Array(5 + bytes.length); m[0] = TAG_FILE_OUT; new DataView(m.buffer).setUint32(1, id); m.set(bytes, 5); return m; };

test("nothing is asked of a machine that did not agree to file transfer", async () => {
  const { f, sent, toasts } = rig();
  f.setCaps(["picture"]);
  assert.equal(f.list(""), false); assert.equal(f.download("a.txt"), false);
  assert.equal(await f.upload({ name: "a", size: 1, arrayBuffer: async () => new ArrayBuffer(1) }), false);
  assert.deepEqual(sent, []); assert.ok(toasts.length >= 0);
});

test("a listing is asked for, shown and walked into and out of", () => {
  const { f, sent } = rig();
  f.list("");
  assert.deepEqual(sent[0], { t: "file_list", dir: "" });
  assert.equal(f.onMessage({ t: "file_list", dir: "", entries: [{ name: "Docs", is_dir: true, size: 0 }, { name: "a.txt", is_dir: false, size: 12 }], truncated: false }), true);
  assert.equal(f.state.entries.length, 2);
  f.list(join(f.state.dir, "Docs"));
  assert.deepEqual(sent[1], { t: "file_list", dir: "Docs" });
  assert.equal(parent("Docs/deep"), "Docs"); assert.equal(parent("Docs"), ""); assert.equal(join("", "x"), "x");
  assert.equal(f.onMessage({ t: "pong" }), false, "a message that is not a file one is not taken");
});

test("a download collects its chunks in order, checks the size and hands the file over only when whole", () => {
  const { f, sent, saved, toasts } = rig();
  f.download("Docs/a.txt");
  assert.deepEqual(sent[0], { t: "file_get", id: 1, path: "Docs/a.txt" });
  assert.equal(f.download("b"), false, "a second download while one is going is refused");
  f.onMessage({ t: "file_get_ok", id: 1, size: 6 });
  assert.equal(f.onBinary(chunk(1, new Uint8Array([1, 2, 3]))), true);
  assert.equal(f.onBinary(chunk(9, new Uint8Array([9]))), true, "a chunk of another transfer is swallowed, not mixed in");
  assert.equal(f.onBinary(chunk(1, new Uint8Array([4, 5, 6]))), true);
  f.onMessage({ t: "file_done", id: 1 });
  assert.equal(saved.length, 1); assert.equal(saved[0][0], "a.txt");
  assert.deepEqual(saved[0][1].flatMap((p) => [...p]), [1, 2, 3, 4, 5, 6]);
  assert.equal(f.onBinary(new Uint8Array([1, 2, 3])), false, "another stream is the picture's");
  // a short file is not saved
  f.download("c.txt"); f.onMessage({ t: "file_get_ok", id: 2, size: 5 }); f.onBinary(chunk(2, new Uint8Array([1])));
  f.onMessage({ t: "file_done", id: 2 });
  assert.equal(saved.length, 1); assert.match(toasts.at(-1), /wrong size/);
  // more bytes than announced stops the download
  f.download("d.txt"); f.onMessage({ t: "file_get_ok", id: 3, size: 2 }); f.onBinary(chunk(3, new Uint8Array([1, 2, 3])));
  assert.deepEqual(sent.at(-1), { t: "file_cancel", id: 3 }); assert.equal(f.state.down, null);
});

test("an upload waits for the machine's yes, then sends 32 KB chunks with the id and ends with file_end", async () => {
  const { f, sent, bin, toasts } = rig();
  const body = new Uint8Array(CHUNK * 2 + 10).map((_, i) => i % 251);
  f.state.dir = "Docs";
  assert.equal(await f.upload({ name: "big.bin", size: body.length, arrayBuffer: async () => body.buffer }), true);
  assert.deepEqual(sent[0], { t: "file_put", id: 1, path: "Docs/big.bin", size: body.length });
  assert.equal(bin.length, 0, "nothing is sent before the machine said yes");
  assert.equal(await f.upload({ name: "x", size: 1, arrayBuffer: async () => new ArrayBuffer(1) }), false, "one upload at a time");
  f.onMessage({ t: "file_put_ok", id: 1 });
  assert.equal(bin.length, 3);
  assert.ok(bin.every(([t]) => t === TAG_FILE_IN));
  assert.equal(new DataView(bin[0][1].buffer).getUint32(0), 1);
  assert.deepEqual([...bin.flatMap(([, b]) => [...b.subarray(4)])], [...body]);
  assert.deepEqual(sent.at(-1), { t: "file_end", id: 1 });
  f.onMessage({ t: "file_saved", id: 1, path: "Docs/big.bin" });
  assert.match(toasts.at(-1), /Saved big.bin on the computer/);
  assert.deepEqual(sent.at(-1), { t: "file_list", dir: "Docs" }, "the folder is shown again");
  assert.equal(await f.upload({ name: "huge", size: MAX_FILE + 1, arrayBuffer: async () => new ArrayBuffer(0) }), false);
  assert.match(toasts.at(-1), /8 MB/);
});

test("a no from the machine is shown in words and ends that transfer; a dropped connection throws half-done work away", async () => {
  const { f, toasts } = rig();
  f.download("a.txt");
  f.onMessage({ t: "file_err", id: 1, code: "card_declined", message: "the person said no" });
  assert.match(toasts.at(-1), /^The machine said no: /); assert.equal(f.state.down, null);
  await f.upload({ name: "u", size: 2, arrayBuffer: async () => new ArrayBuffer(2) });
  assert.ok(f.state.up);
  f.reset();
  assert.equal(f.state.up, null); assert.deepEqual(f.state.entries, []);
});

test("the folder is drawn as buttons: a folder opens, a file downloads, Up goes to the parent, a pick starts an upload", async () => {
  const mk = (tag) => ({ tag, hidden: false, textContent: "", children: [], style: {}, appendChild(c) { this.children.push(c); }, set textContentSet(v) {} });
  const els = { row: mk("div"), dir: mk("p"), up: mk("button"), refresh: mk("button"), list: mk("ul"), pick: { files: [{ name: "n.txt", size: 3, arrayBuffer: async () => new ArrayBuffer(3) }], value: "x" }, state: mk("p") };
  Object.defineProperty(els.list, "textContent", { set(v) { this.children = []; }, get() { return ""; } });
  const doc = { createElement: (tag) => ({ tag, children: [], appendChild(c) { this.children.push(c); } }) };
  const { f, sent } = rig({ ui: els, doc });
  f.setCaps(["files.transfer"]);
  assert.equal(els.row.hidden, false);
  f.onMessage({ t: "file_list", dir: "Docs", entries: [{ name: "deep", is_dir: true, size: 0 }, { name: "a.txt", is_dir: false, size: 2048 }], truncated: true });
  assert.equal(els.dir.textContent, "/Docs"); assert.equal(els.up.hidden, false);
  const items = els.list.children; // two entries and the "and more" line
  assert.equal(items.length, 3);
  assert.equal(items[0].children[0].textContent, "deep/"); assert.equal(items[1].children[0].textContent, "a.txt (2.0 KB)");
  items[0].children[0].onclick(); assert.deepEqual(sent.at(-1), { t: "file_list", dir: "Docs/deep" });
  items[1].children[0].onclick(); assert.deepEqual(sent.at(-1), { t: "file_get", id: 1, path: "Docs/a.txt" });
  els.up.onclick(); assert.deepEqual(sent.at(-1), { t: "file_list", dir: "" });
  els.pick.onchange(); await new Promise((r) => setImmediate(r));
  assert.deepEqual(sent.at(-1), { t: "file_put", id: 2, path: "Docs/n.txt", size: 3 }); assert.equal(els.pick.value, "");
  f.setCaps([]); assert.equal(els.row.hidden, true, "no row on a machine that does not serve files");
});

// ---- the phone's Files (F-MOB-70): the file server switch, read and write levels, several uploads, progress and cancel

const file = (name, size) => ({ name, size, arrayBuffer: async () => new Uint8Array(size).buffer });
const tick = () => new Promise((r) => setImmediate(r));

test("file_status is asked for and says whether the server is on and what this phone may do; the words name who must act", () => {
  const { f, sent } = rig();
  assert.equal(f.status(), true);
  assert.deepEqual(sent[0], { t: "file_status" });
  assert.equal(f.onMessage({ t: "file_status", server: false, read: true, write: false, max_bytes: MAX_FILE }), true);
  assert.match(f.statusText(), /Turn on the file server on the computer/);
  assert.match(f.statusText(), /Settings, SFTP file server/);
  f.onMessage({ t: "file_status", server: true, read: false, write: false, max_bytes: MAX_FILE });
  assert.match(f.statusText(), /not switched on for this phone/);
  assert.match(f.statusText(), /Settings, Connect a client/);
  f.onMessage({ t: "file_status", server: true, read: true, write: false, max_bytes: MAX_FILE });
  assert.match(f.statusText(), /read only/i);
  f.onMessage({ t: "file_status", server: true, read: true, write: true, max_bytes: MAX_FILE });
  assert.match(f.statusText(), /browse, download and save/i);
});

test("with the server off or the phone not switched on nothing is sent: the person reads why, in words", async () => {
  const { f, sent, toasts } = rig();
  f.onMessage({ t: "file_status", server: false, read: true, write: true, max_bytes: MAX_FILE });
  assert.equal(f.list(""), false); assert.equal(f.download("a"), false);
  assert.equal(await f.uploadMany([file("a", 1)]), 0);
  assert.deepEqual(sent, []);
  assert.match(toasts.at(-1), /Turn on the file server on the computer/);
  f.onMessage({ t: "file_status", server: true, read: true, write: false, max_bytes: MAX_FILE });
  assert.equal(await f.uploadMany([file("a", 1)]), 0);
  assert.match(toasts.at(-1), /only read files/i);
  assert.deepEqual(sent, []);
  // the computer's own refusal is shown as it came and remembered, so the next try says it at once
  f.onMessage({ t: "file_status", server: true, read: true, write: true, max_bytes: MAX_FILE });
  f.list("");
  f.onMessage({ t: "file_err", id: 0, code: "file_server_off", message: "The file server of this computer is off. Someone who may change settings on the computer must turn it on: Settings, SFTP file server." });
  assert.match(toasts.at(-1), /file server of this computer is off/);
  assert.equal(f.state.status.server, false);
});

test("several files are sent one after the other, a file over the limit is refused by name with the limit, and the total is said at the end", async () => {
  const { f, sent, bin, toasts } = rig();
  f.onMessage({ t: "file_status", server: true, read: true, write: true, max_bytes: MAX_FILE });
  const n = await f.uploadMany([file("a.bin", 10), file("huge.bin", MAX_FILE + 1), file("b.bin", CHUNK + 5)]);
  assert.equal(n, 2, "two were queued");
  assert.ok(toasts.some((m) => /huge\.bin/.test(m) && /8 MB/.test(m)), "the big one is named with the limit");
  assert.deepEqual(sent.filter((m) => m.t === "file_put").map((m) => m.path), ["a.bin"], "only the first is announced; the next waits for the first to finish");
  f.onMessage({ t: "file_put_ok", id: 1 });
  f.onMessage({ t: "file_saved", id: 1, path: "a.bin" });
  await tick();
  assert.deepEqual(sent.filter((m) => m.t === "file_put").map((m) => m.path), ["a.bin", "b.bin"]);
  assert.match(f.progressText(), /2 of 2/, f.progressText());
  f.onMessage({ t: "file_put_ok", id: 2 });
  assert.equal(bin.filter(([, b]) => new DataView(b.buffer).getUint32(0) === 2).length, 2);
  f.onMessage({ t: "file_saved", id: 2, path: "b.bin" });
  assert.match(toasts.at(-1), /Saved 2 files/);
  assert.equal(f.state.up, null); assert.equal(f.progressText(), "");
});

test("a no ends the queue and says how many were not sent; Cancel stops the current transfer and the rest", async () => {
  const { f, sent, toasts } = rig();
  f.onMessage({ t: "file_status", server: true, read: true, write: true, max_bytes: MAX_FILE });
  await f.uploadMany([file("a", 3), file("b", 3), file("c", 3)]);
  f.onMessage({ t: "file_err", id: 1, code: "card_declined", message: "the person at the computer said no" });
  assert.match(toasts.at(-1), /2 more were not sent/);
  assert.equal(sent.filter((m) => m.t === "file_put").length, 1);
  // cancel while waiting for the computer's yes
  await f.uploadMany([file("d", 3), file("e", 3)]);
  const id = f.state.up.id;
  f.cancel();
  assert.deepEqual(sent.at(-1), { t: "file_cancel", id });
  assert.equal(f.state.up, null); assert.match(toasts.at(-1), /Cancelled/);
  await tick();
  assert.equal(sent.filter((m) => m.t === "file_put").length, 2, "the queue was dropped with it");
  // cancel a download in progress
  f.download("x.bin"); f.onMessage({ t: "file_get_ok", id: f.state.down.id, size: 100 });
  const did = f.state.down.id;
  f.cancel();
  assert.deepEqual(sent.at(-1), { t: "file_cancel", id: did }); assert.equal(f.state.down, null);
  assert.equal(f.onBinary(chunk(did, new Uint8Array([1]))), true, "a late chunk is swallowed");
});

test("progress shows the size and the percent while a file arrives, and the saved file is reported only when the phone's own save said yes", async () => {
  let ok = true;
  const { f, toasts, saved } = rig({ save: async (n, p) => { saved.push([n, p]); return ok; } });
  f.download("Docs/photo.jpg");
  f.onMessage({ t: "file_get_ok", id: 1, size: 4096 });
  assert.match(f.progressText(), /photo\.jpg/); assert.match(f.progressText(), /4\.0 KB/); assert.match(f.progressText(), /0%/);
  f.onBinary(chunk(1, new Uint8Array(1024)));
  assert.match(f.progressText(), /25%/);
  f.onBinary(chunk(1, new Uint8Array(3072)));
  f.onMessage({ t: "file_done", id: 1 });
  await tick();
  assert.match(toasts.at(-1), /Saved photo\.jpg on this device/);
  f.download("b.txt"); f.onMessage({ t: "file_get_ok", id: 2, size: 1 }); f.onBinary(chunk(2, new Uint8Array(1)));
  ok = false; f.onMessage({ t: "file_done", id: 2 });
  await tick();
  assert.match(toasts.at(-1), /not saved/i);
});

test("a pick of several files starts the queue, and a refused big download is read in words", async () => {
  const mk = () => ({ hidden: false, textContent: "", children: [], style: {}, appendChild(c) { this.children.push(c); } });
  const els = { row: mk(), dir: mk(), up: mk(), refresh: mk(), list: mk(), pick: { files: [file("1", 1), file("2", 1)], value: "x" }, state: mk(), progress: mk(), cancel: mk() };
  Object.defineProperty(els.list, "textContent", { set() { this.children = []; }, get() { return ""; } });
  const { f, sent, toasts } = rig({ ui: els, doc: { createElement: () => ({ children: [], appendChild(c) { this.children.push(c); } }) } });
  f.onMessage({ t: "file_status", server: true, read: true, write: true, max_bytes: MAX_FILE });
  els.pick.onchange(); await tick();
  assert.deepEqual(sent.filter((m) => m.t === "file_put").map((m) => m.path), ["1"]);
  assert.equal(els.cancel.hidden, false, "Cancel shows while something goes");
  assert.match(els.progress.textContent, /1 of 2/);
  f.cancel();
  assert.equal(els.cancel.hidden, true);
  f.download("big");
  f.onMessage({ t: "file_err", id: f.state.next - 1, code: "too_big", message: "That file is bigger than 8 MB, the most that goes over this connection." });
  assert.match(toasts.at(-1), /^Too big: .*8 MB/);
});

// F-MOB-73: a stopped download is taken up at the byte the phone holds; the whole size is still checked at the end.
test("a download can be resumed from the bytes already held: file_get_from with the offset, only the rest is asked for, the whole is checked and saved", () => {
  const { f, sent, saved, toasts } = rig();
  assert.equal(f.download("Docs/a.txt", { parts: [new Uint8Array([1, 2, 3])], got: 3 }), true);
  assert.deepEqual(sent[0], { t: "file_get_from", id: 1, path: "Docs/a.txt", from: 3 });
  f.onMessage({ t: "file_get_ok", id: 1, size: 6 });
  assert.equal(f.progressText && typeof f.progressText(), "string");
  f.onBinary(chunk(1, new Uint8Array([4, 5, 6])));
  f.onMessage({ t: "file_done", id: 1 });
  assert.deepEqual(saved[0][1].flatMap((p) => [...p]), [1, 2, 3, 4, 5, 6]);
  // nothing held (or held 0) is an ordinary download
  f.download("b.txt", { parts: [], got: 0 });
  assert.deepEqual(sent.at(-1), { t: "file_get", id: 2, path: "b.txt" });
  f.cancel();
  // a held part that is longer than the file now announced is not saved: the file changed, the person is told, nothing is mixed
  f.download("c.txt", { parts: [new Uint8Array([9, 9, 9, 9])], got: 4 });
  f.onMessage({ t: "file_get_ok", id: 3, size: 2 });
  f.onMessage({ t: "file_done", id: 3 });
  assert.equal(saved.length, 1);
  assert.match(toasts.at(-1), /wrong size/);
  // the machine refusing the start (the file changed) is said in words by the usual error path
  f.download("d.txt", { parts: [new Uint8Array([1])], got: 1 });
  f.onMessage({ t: "file_err", id: 4, code: "bad_request", message: "The start is past the end of the file: it changed since the first try. Start the download again." });
  assert.equal(f.state.down, null);
  assert.match(toasts.at(-1), /Start the download again/);
});
