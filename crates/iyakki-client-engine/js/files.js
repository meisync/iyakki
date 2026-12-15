// File transfer of the IYAKKI client page (EXPERIMENTAL, F-CLIENT-01): browse the person's home folder on the machine, download a file, upload a file.
// Hand-written, no libraries, no DOM of its own beyond the elements it is given, so a node test drives it with fakes.
//
// Rules (docs/development/CLIENT-SPLIT-DESIGN.md 7d): nothing starts without a click; the machine asks on its own screen (one card for browsing, one
// for every file that goes either way) and a no is shown in words; at most 8 MB; a transfer stops when the connection ends. The control messages are
// JSON texts (`file_list`, `file_get`, `file_put`, `file_end`, `file_cancel`) that this module sends itself; the machine answers with `file_*` texts and
// the bytes travel as binary chunks: stream 6 to this page and stream 7 from it, each `[id: u32 big endian][bytes]`.

export const TAG_FILE_OUT = 6, TAG_FILE_IN = 7;
export const CHUNK = 32 * 1024, MAX_FILE = 8 * 1024 * 1024;
const SERVER_OFF = "Turn on the file server on the computer. Someone who may change settings there must do it: Settings, SFTP file server.";
const NOT_ON = "Files are not switched on for this phone. Someone who may change settings on the computer must allow it: Settings, Connect a client, this device.";
const READ_ONLY = "This phone may only read files from the computer, not save them. Someone who may change settings there must allow saving: Settings, Connect a client, this device.";
const WORDS = { file_server_off: "", read_only: "",  not_granted: "", no_card: "Nobody at the machine to ask: ", card_declined: "The machine said no: ", too_big: "Too big: ", busy: "Wait: ", unsupported: "This machine does not do that: ", capability_missing: "Not offered: ", role_denied: "Not allowed: " };

const mbText = (n) => Math.max(1, Math.round(n / 1048576)) + " MB";
const sizeText = (n) => (n < 1024 ? n + " B" : n < 1048576 ? (n / 1024).toFixed(1) + " KB" : (n / 1048576).toFixed(1) + " MB");
export const join = (dir, name) => (dir ? dir + "/" + name : name);
export const parent = (dir) => (dir.includes("/") ? dir.slice(0, dir.lastIndexOf("/")) : "");

/** `send(obj)` sends a JSON text, `sendBinary(tag, bytes)` a tagged chunk, `save(name, blobParts)` hands a finished download to the person. */
export function createFiles({ send, sendBinary, toast = () => {}, save, doc = globalThis.document, ui = null }) {
  const st = { caps: [], dir: "", entries: [], truncated: false, next: 1, down: null, up: null, busy: "", status: null, queue: [], total: 0, sent: 0 };
  const has = () => st.caps.includes("files.transfer");
  const maxBytes = () => (st.status && st.status.max_bytes) || MAX_FILE;

  /** What the phone may do now, in words (empty until the computer has said). */
  function statusText() {
    const s = st.status;
    if (!s) return "";
    if (!s.server) return SERVER_OFF;
    if (!s.read) return NOT_ON;
    if (!s.write) return "Read only: this phone may browse and download files, not save them. Every file asks on the computer's screen.";
    return "This phone may browse, download and save files. Every file asks on the computer's screen.";
  }
  /** Why a request is not sent at all, or "" (the computer's own answer is shown when it comes). */
  const blocked = (write) => {
    const s = st.status;
    if (!s) return "";
    if (!s.server) return SERVER_OFF;
    if (!s.read) return NOT_ON;
    if (write && !s.write) return READ_ONLY;
    return "";
  };
  function progressText() {
    if (st.up) {
      const pct = st.up.bytes && st.up.bytes.length ? Math.floor((100 * st.up.at) / st.up.bytes.length) : 0;
      return "Sending " + st.up.name + (st.total > 1 ? " (" + st.sent + " of " + st.total + ")" : "") + ", " + pct + "%";
    }
    if (st.down) {
      const pct = st.down.size ? Math.floor((100 * st.down.got) / st.down.size) : 0;
      return "Receiving " + st.down.name + ", " + sizeText(st.down.size) + ", " + pct + "%";
    }
    return "";
  }
  const paint = () => {
    if (!ui) return;
    if (ui.progress) ui.progress.textContent = progressText();
    if (ui.cancel) ui.cancel.hidden = !(st.up || st.down || st.busy);
    if (ui.pick) ui.pick.hidden = !!(st.status && st.status.read && !st.status.write);
  };
  const say = (t) => { st.busy = t; if (ui && ui.state) ui.state.textContent = t || statusText(); paint(); };

  function render() {
    if (!ui) return;
    ui.row.hidden = !has();
    if (!has()) return;
    ui.dir.textContent = "/" + st.dir;
    ui.up.hidden = st.dir === "";
    ui.list.textContent = "";
    for (const e of st.entries) {
      const li = doc.createElement("li"), b = doc.createElement("button");
      b.type = "button";
      b.textContent = e.is_dir ? e.name + "/" : e.name + " (" + sizeText(e.size) + ")";
      b.onclick = () => (e.is_dir ? list(join(st.dir, e.name)) : download(join(st.dir, e.name)));
      li.appendChild(b); ui.list.appendChild(li);
    }
    if (st.truncated) { const li = doc.createElement("li"); li.textContent = "and more files (only the first are shown)"; ui.list.appendChild(li); }
  }

  /** Ask the computer what this phone may do with files (no card is asked). */
  function status() {
    if (!has()) return false;
    send({ t: "file_status" });
    return true;
  }

  function list(dir = st.dir) {
    if (!has()) return false;
    const why = blocked(false);
    if (why) { toast(why, 7000); return false; }
    say("Asking the machine to show your home folder (answer the card on the machine)");
    send({ t: "file_list", dir });
    return true;
  }

  /** Download `path`. `held` (F-MOB-73) is what a stopped try already has, `{ parts: [Uint8Array], got }`: the machine is asked to start at byte `got`
   *  (`file_get_from`), the held parts come first, and the whole size is checked at the end like any download. */
  function download(path, held) {
    if (!has() || st.down) { if (has()) toast("One download at a time."); return false; }
    const why = blocked(false);
    if (why) { toast(why, 7000); return false; }
    const id = st.next++;
    const from = held && Array.isArray(held.parts) && Number.isSafeInteger(held.got) && held.got > 0 ? held.got : 0;
    st.down = { id, name: path.slice(path.lastIndexOf("/") + 1), size: 0, parts: from ? held.parts.slice() : [], got: from };
    say("Asking the machine to send " + st.down.name + (from ? " from where it stopped" : "") + " (answer the card on the machine)");
    send(from ? { t: "file_get_from", id, path, from } : { t: "file_get", id, path });
    return true;
  }

  /** Upload `file` (a File or anything with `name`, `size` and `arrayBuffer()`) into the folder shown. */
  async function upload(file) {
    if (!has() || st.up) { toast("One upload at a time."); return false; }
    const why = blocked(true);
    if (why) { toast(why, 7000); return false; }
    if (file.size > maxBytes()) { toast(file.name + " is bigger than " + mbText(maxBytes()) + " (" + sizeText(file.size) + "), so it is not sent."); return false; }
    if (!st.total) { st.total = 1; st.sent = 1; }
    return begin(file);
  }

  async function begin(file) {
    const id = st.next++;
    st.up = { id, name: file.name, bytes: new Uint8Array(await file.arrayBuffer()), at: 0 };
    say("Asking the computer to save " + file.name + " (answer the card on the computer)");
    send({ t: "file_put", id, path: join(st.dir, file.name), size: file.size });
    return true;
  }

  /** Several files, one after the other (the computer asks about each one). Returns how many were queued. */
  async function uploadMany(files) {
    if (!has()) return 0;
    if (st.up || st.queue.length) { toast("One upload at a time. Wait for it, or cancel it."); return 0; }
    const why = blocked(true);
    if (why) { toast(why, 7000); return 0; }
    const ok = [];
    for (const f of Array.from(files || [])) {
      if (f.size > maxBytes()) toast(f.name + " is bigger than " + mbText(maxBytes()) + " (" + sizeText(f.size) + "), so it is not sent.");
      else ok.push(f);
    }
    if (!ok.length) return 0;
    st.total = ok.length; st.sent = 1;
    st.queue = ok.slice(1);
    await begin(ok[0]);
    return ok.length;
  }

  async function nextInQueue() {
    const f = st.queue.shift();
    st.sent += 1;
    await begin(f);
  }

  /** Stop what is going (a download or an upload) and drop the files that were waiting. */
  function cancel() {
    const was = st.up || st.down;
    if (st.up) { send({ t: "file_cancel", id: st.up.id }); st.up = null; }
    if (st.down) { send({ t: "file_cancel", id: st.down.id }); st.down = null; }
    const waiting = st.queue.length;
    st.queue = []; st.total = 0; st.sent = 0;
    if (was || waiting) toast("Cancelled." + (waiting ? " " + waiting + " waiting " + (waiting === 1 ? "file was" : "files were") + " dropped." : ""));
    say("");
  }

  function sendChunks(u) {
    for (; u.at < u.bytes.length; u.at += CHUNK) {
      const part = u.bytes.subarray(u.at, Math.min(u.at + CHUNK, u.bytes.length));
      const m = new Uint8Array(part.length + 4);
      new DataView(m.buffer).setUint32(0, u.id);
      m.set(part, 4);
      sendBinary(TAG_FILE_IN, m);
    }
    u.at = u.bytes.length;
    send({ t: "file_end", id: u.id });
  }

  const fail = (m) => {
    const rest = st.up && m.id === st.up.id ? st.queue.length : 0;
    if (m.code === "file_server_off") st.status = { ...(st.status || { read: true, write: true, max_bytes: MAX_FILE }), server: false };
    if (st.down && (m.id === st.down.id)) st.down = null;
    if (st.up && (m.id === st.up.id)) { st.up = null; st.queue = []; st.total = 0; st.sent = 0; }
    say("");
    toast((WORDS[m.code] || "") + m.message + (rest ? " " + rest + " more " + (rest === 1 ? "was" : "were") + " not sent." : ""), 7000);
  };

  /** A `file_*` text of the machine (already parsed). Returns true when it was one. */
  function onMessage(m) {
    if (!m || typeof m.t !== "string" || !m.t.startsWith("file_")) return false;
    switch (m.t) {
      case "file_status": st.status = { server: !!m.server, read: !!m.read, write: !!m.write, max_bytes: m.max_bytes || MAX_FILE }; say(st.busy); render(); break;
      case "file_list": st.dir = m.dir; st.entries = m.entries || []; st.truncated = !!m.truncated; say(""); render(); break;
      case "file_get_ok": if (st.down && st.down.id === m.id) { st.down.size = m.size; say("Receiving " + st.down.name); paint(); } break;
      case "file_done": if (st.down && st.down.id === m.id) {
        const d = st.down; st.down = null; say("");
        if (d.got !== d.size) toast("The file came out the wrong size and was not saved.");
        else Promise.resolve(save(d.name, d.parts)).then((r) => toast(r === false ? d.name + " was not saved: nowhere was chosen to put it." : "Saved " + d.name + " on this device."), () => toast(d.name + " was not saved: the device refused to write it."));
      } break;
      case "file_put_ok": if (st.up && st.up.id === m.id) { say("Sending " + st.up.name); sendChunks(st.up); } break;
      case "file_saved": if (st.up && st.up.id === m.id) {
        const n = st.up.name; st.up = null;
        if (st.queue.length) { nextInQueue(); break; }
        const many = st.total > 1, total = st.total;
        st.total = 0; st.sent = 0; say("");
        toast(many ? "Saved " + total + " files on the computer." : "Saved " + n + " on the computer.");
        list(st.dir);
      } break;
      case "file_err": fail(m); break;
      default: break;
    }
    return true;
  }

  /** A binary message; true when it was a chunk of a download (the page then does not hand it to the picture decoder). */
  function onBinary(buf) {
    const u = buf instanceof Uint8Array ? buf : new Uint8Array(buf);
    if (u[0] !== TAG_FILE_OUT) return false;
    if (u.length < 5 || !st.down) return true;
    const id = new DataView(u.buffer, u.byteOffset, u.byteLength).getUint32(1);
    if (id !== st.down.id) return true;
    const part = u.slice(5);
    if (st.down.got + part.length > st.down.size) { send({ t: "file_cancel", id }); st.down = null; toast("More bytes came than announced: the download was stopped."); return true; }
    st.down.parts.push(part); st.down.got += part.length;
    paint();
    return true;
  }

  /** The connection ended: nothing half-done is kept. */
  function reset() {
    st.down = null; st.up = null; st.queue = []; st.total = 0; st.sent = 0; st.entries = []; st.dir = ""; say("");
    render();
  }

  if (ui) {
    ui.up.onclick = () => list(parent(st.dir));
    ui.refresh.onclick = () => list(st.dir);
    ui.pick.onchange = () => { const fs = Array.from(ui.pick.files || []); if (fs.length) uploadMany(fs); ui.pick.value = ""; };
    if (ui.cancel) ui.cancel.onclick = () => cancel();
  }
  return { setCaps(caps) { st.caps = caps || []; render(); }, list, download, upload, uploadMany, cancel, status, statusText, progressText, onMessage, onBinary, reset, state: st };
}
