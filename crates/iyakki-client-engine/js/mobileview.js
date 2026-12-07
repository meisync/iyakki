// The Mobile view of the IYAKKI client page (EXPERIMENTAL, F-MOB-49, D-MOBILE-60): the SDK apps run ON this device as a WebAssembly module
// the computer serves (`mobile-apps.wasm`, crates/iyakki-mobile-apps), are drawn here by the client engine's renderer, and ask the computer
// through small text calls that ride the session the page already has (`port_call`; the computer answers `port_answer` or `port_err`).
// Hand-written, no libraries, no DOM of its own, so a node test drives it with the real module and a fake socket.
//
// Rules (docs/development/MOBILE-CLIENT-PLAN.md section 16): the module has no imports and reaches nothing; only call lines and answers
// cross the network; the computer checks every call against what the person allowed for THIS device, so nothing here is a permission;
// a read that repeats (the list of runs every heartbeat) is held back to one every REFRESH_MS; nothing of a call or an answer is logged.

export const REFRESH_MS = 3000;
export const MODULE_PATH = "/connect/mobile-apps.wasm";
const WORDS = {
  off: "The Mobile view is not switched on for this device. On the computer: ask the assistant to switch the Mobile view on for this device (mobile_view). The Remote screen works without it.",
  capability_missing: "This computer is too old for the Mobile view. Update it, or use the Remote screen.",
  unsupported: "This computer's screen answers no calls of the Mobile view. Use the Remote screen.",
  bad_request: "The computer did not understand the request.",
  too_big: "The computer's answer was too big to send.",
  failed: "The computer could not answer. Try again.",
};
export const sentence = (m) => WORDS[m && m.code] || ("The computer refused: " + ((m && (m.message || m.code)) || "unknown reason"));
/** The calls that only read: a repeat of one of these is held back, a write never is. */
const isRead = (name) => ["agents.agents", "agents.workspaces", "agents.talk", "agents.prefs", "agents.subtasks", "agents.templates", "agents.search_talk", "mobile.scopes"].includes(name);

/** `send(obj)` sends a JSON text on the session; `now()` is a clock in ms; `later(fn, ms)` runs fn later; `onFrame(text)` is given a frame that an
 *  answer made (the page draws it); `onAsked(key)` what the person asked for that the page does (`remote:`, `remote:FOLDER`, `app:leave`,
 *  `bar:settings`, `bar:sound`); `onSaid(sentence)` the computer's own sentence for a write. */
export function createMobileView({ send, now = () => performance.now(), later = (f, ms) => setTimeout(f, ms), onFrame = () => {}, onAsked = () => {}, onSaid = () => {}, toast = () => {} }) {
  const st = { caps: [], w: null, open: false, bytes: 0, loadMs: null, firstPaintMs: null, sentAt: new Map(), lastSent: new Map(), held: new Set(), trips: [], refused: null };
  const enc = new TextEncoder(), dec = new TextDecoder();
  const has = () => st.caps.includes("port.calls");
  const result = () => dec.decode(new Uint8Array(st.w.memory.buffer, st.w.ma_result(), st.w.ma_result_len()).slice());
  function call(name, text, ...nums) {
    const d = enc.encode(text), p = st.w.ma_alloc(d.length);
    new Uint8Array(st.w.memory.buffer, p, d.length).set(d);
    st.w[name](p, d.length, ...nums);
    st.w.ma_free(p, d.length);
    return result();
  }

  function setCaps(c) { st.caps = c || []; }

  /** Load the module from its bytes (the page fetches them from the computer). It must have no imports. */
  async function load(bytes) {
    const t0 = now();
    const module = await WebAssembly.compile(bytes);
    if (WebAssembly.Module.imports(module).length) throw new Error("the apps module asks for imports; it is not loaded");
    st.w = (await WebAssembly.instantiate(module, {})).exports;
    st.bytes = bytes.byteLength; st.loadMs = Math.round(now() - t0);
    return true;
  }

  function post(line) {
    const m = /^call (\d+) (\S+)/.exec(line);
    if (!m) return;
    st.sentAt.set(m[1], now());
    st.lastSent.set(line.slice(line.indexOf(" ", 5) + 1), now());
    send({ t: "port_call", line });
  }

  /** Send what the module wants to ask. A read that was sent less than REFRESH_MS ago is sent when that time has passed (the module asks it
   *  only once meanwhile). */
  function flush() {
    if (!st.w || !st.open || !st.w.ma_take_out()) return;
    for (const line of result().split("\n")) {
      const m = /^call \d+ (\S+)/.exec(line);
      if (!m) continue;
      const key = line.slice(line.indexOf(" ", 5) + 1);
      const wait = isRead(m[1]) && st.lastSent.has(key) ? REFRESH_MS - (now() - st.lastSent.get(key)) : 0;
      if (wait > 0) { st.held.add(line); later(() => { if (st.held.delete(line) && st.open) post(line); }, wait); } else post(line);
    }
  }

  function tell() {
    if (st.w.ma_take_asked()) for (const k of result().split("\n")) onAsked(k);
    if (st.w.ma_take_said()) for (const s of result().split("\n")) onSaid(s);
  }

  /** Open the view for a pane of `w` by `h` units at the text size `text`; `title` is the computer's name. Gives the first frame. */
  function open({ title = "Computer", scopes = "work.read work.answer", clock = "", w, h, text = 1 }) {
    if (!st.w) throw new Error("the apps module is not loaded");
    if (!has()) throw new Error(WORDS.capability_missing);
    const t0 = now();
    const frame = call("ma_open", [title.replace(/[\r\n]/g, " "), scopes, clock].join("\n"), w, h, text);
    st.open = true; st.refused = null; st.sentAt.clear(); st.lastSent.clear(); st.held.clear();
    st.firstPaintMs = Math.round(now() - t0);
    flush();
    return frame;
  }

  /** The SDK's input lines (a finger, a key, a heartbeat, a new size): the next frame. Throws the module's sentence for a batch it cannot read. */
  function input(lines) {
    if (!st.w || !st.open) throw new Error("the Mobile view is not open");
    const out = call("ma_input", Array.isArray(lines) ? lines.join("\n") : String(lines));
    if (out.startsWith("error ")) throw new Error(out.slice(6));
    flush(); tell();
    return out;
  }

  function clock(text) { if (st.w && st.open) { const f = call("ma_clock", text); if (f) onFrame(f); } }

  /** A message of the computer that the engine passed on. Returns true when it was one of the Mobile view's. */
  function onMessage(m) {
    if (!m || typeof m.t !== "string" || !m.t.startsWith("port_")) return false;
    if (!st.w || !st.open) return true;
    if (m.t === "port_answer" && typeof m.text === "string") {
      const id = (/^(?:ok|no) (\d+) /.exec(m.text) || [])[1];
      if (id && st.sentAt.has(id)) { st.trips.push(Math.round(now() - st.sentAt.get(id))); st.sentAt.delete(id); if (st.trips.length > 200) st.trips.shift(); }
      call("ma_put", m.text);
      try { onFrame(input("tick " + Math.round(now()))); } catch { /* the next input draws it */ }
    } else if (m.t === "port_err") {
      // said once per kind: the list asks again every few seconds
      if (st.refused !== m.code) { st.refused = m.code; toast(sentence(m)); }
      if (m.code === "off" || m.code === "capability_missing" || m.code === "unsupported") onAsked("remote:");
    }
    return true;
  }

  /** The session dropped: nothing that waits will be answered; what is on the screen stays, and the list is asked again when it is back. */
  function reset() { if (st.w && st.open) st.w.ma_dropped(); st.sentAt.clear(); st.lastSent.clear(); st.held.clear(); }
  function close() { reset(); st.open = false; }

  /** The measurements: the module's size, how long it took to load, the first frame, and the round trips so far (ms). */
  function stats() {
    const t = [...st.trips].sort((a, b) => a - b);
    return { moduleBytes: st.bytes, loadMs: st.loadMs, firstPaintMs: st.firstPaintMs, roundTrips: t.length, medianMs: t.length ? t[Math.floor(t.length / 2)] : null, maxMs: t.length ? t[t.length - 1] : null, answered: st.w && st.open ? st.w.ma_answered() : 0 };
  }

  return { setCaps, has, load, open, input, clock, onMessage, reset, close, stats, get isOpen() { return st.open; }, get loaded() { return !!st.w; } };
}
