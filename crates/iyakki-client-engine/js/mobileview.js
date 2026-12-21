// The Mobile view of the IYAKKI client page (EXPERIMENTAL, F-MOB-49, D-MOBILE-60): the SDK apps run ON this device as a WebAssembly module
// the computer serves (`mobile-apps.wasm`, crates/iyakki-mobile-apps), are drawn here by the client engine's renderer, and ask the computer
// through small text calls that ride the session the page already has (`port_call`; the computer answers `port_answer` or `port_err`).
// Hand-written, no libraries, no DOM of its own, so a node test drives it with the real module and a fake socket.
//
// Rules (docs/development/MOBILE-CLIENT-PLAN.md section 16): the module has no imports and reaches nothing; only call lines and answers
// cross the network; the computer checks every call against what the person allowed for THIS device, so nothing here is a permission;
// a read that repeats (the list of runs every heartbeat) is held back to one every REFRESH_MS; nothing of a call or an answer is logged.

export const REFRESH_MS = 3000;
/** While the computer pushes `port_event` (F-MOB-121) the heartbeat is only a safety net. */
export const WATCHED_MS = 20000;
const unescTab = (s) => String(s).replace(/\\(.)/g, (_, c) => (c === "t" ? "\t" : c === "n" ? "\n" : c));
const WATCH_ID0 = 1000000000; // call numbers of the watch call: apart from the module's own, so its answers never reach the module
export const MODULE_PATH = "/connect/mobile-apps.wasm";
const WORDS = {
  off: "Mobile view is off.",
  capability_missing: "This computer is too old for the Mobile view. Update it, or use the Remote screen.",
  unsupported: "This computer's screen answers no calls of the Mobile view. Use the Remote screen.",
  bad_request: "The computer did not understand the request.",
  too_big: "The computer's answer was too big to send.",
  failed: "The computer could not answer. Try again.",
};
/** The way to switch it on, shown only as a tooltip on the card (owner rule 2026-12-07: little text, one action). */
export const HOW_OFF = "On the computer: Settings, Remote access, Connect a client, tap this phone's tile and switch on Mobile view. The Remote screen works without it.";
export const sentence = (m) => WORDS[m && m.code] || ("The computer refused: " + ((m && (m.message || m.code)) || "unknown reason"));
/** The calls that only read: a repeat of one of these is held back, a write never is. */
const isRead = (name) => ["agents.agents", "agents.workspaces", "agents.talk", "agents.prefs", "agents.subtasks", "agents.templates", "agents.search_talk", "mobile.scopes", "browse.dir", "browse.file", "browse.runs", "features.page", "features.row"].includes(name);

/** `send(obj)` sends a JSON text on the session; `now()` is a clock in ms; `later(fn, ms)` runs fn later; `onFrame(text)` is given a frame that an
 *  answer made (the page draws it); `onAsked(key)` what the person asked for that the page does (`remote:`, `remote:FOLDER`, `app:leave`,
 *  `bar:settings`, `bar:sound`); `onSaid(sentence)` the computer's own sentence for a write. */
export function createMobileView({ send, now = () => performance.now(), later = (f, ms) => setTimeout(f, ms), onFrame = () => {}, onAsked = () => {}, onSaid = () => {}, toast = () => {}, onOff = () => {}, onAllowed = () => {} }) {
  const st = { caps: [], w: null, open: false, bytes: 0, loadMs: null, firstPaintMs: null, sentAt: new Map(), lastSent: new Map(), held: new Set(), trips: [], refused: null, watching: false, watchWant: 0, wid: WATCH_ID0, events: 0 };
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
      const wait = isRead(m[1]) && st.lastSent.has(key) ? (st.watching ? WATCHED_MS : REFRESH_MS) - (now() - st.lastSent.get(key)) : 0;
      if (wait > 0) { st.held.add(line); later(() => { if (st.held.delete(line) && st.open) post(line); }, wait); } else post(line);
    }
  }

  function tell() {
    if (st.w.ma_take_asked()) for (const k of result().split("\n")) onAsked(k);
    if (st.w.ma_take_said()) for (const s of result().split("\n")) onSaid(s);
  }

  /** Open the view for a pane of `w` by `h` units at the text size `text`; `title` is the computer's name. `tiles` (EXPERIMENTAL, F-MOB-181, F-MOB-188)
   *  opens on the menu of the phone's tiles (AI IDE, Workspaces, Features) instead of the AI IDE. Gives the first frame. */
  function open({ title = "Computer", scopes = "work.read work.answer", clock = "", w, h, text = 1, tiles = false }) {
    if (!st.w) throw new Error("the apps module is not loaded");
    if (!has()) throw new Error(WORDS.capability_missing);
    const t0 = now();
    const frame = call("ma_open", [title.replace(/[\r\n]/g, " "), scopes, clock, ...(tiles ? ["tiles"] : [])].join("\n"), w, h, text);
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

  /** Ask the computer to tell this page when something moves (`mobile.watch`), or to stop. `quiet` also stops the picture stream of this session
   *  (for a session that only watches). The heartbeat slows down once the computer said yes. */
  function watch(on, { quiet = false } = {}) {
    if (!st.w || !st.open || !has()) return false;
    st.watchWant = on ? 1 : 0;
    post(`call ${++st.wid} mobile.watch\t${on ? "on" : "off"}${on && quiet ? "\tquiet" : ""}`);
    if (!on) st.watching = false;
    return true;
  }

  /** Ask the computer to switch the Mobile view on for this phone (`mobile.ask`): a card appears on the computer, and only the person there can allow it. */
  function ask() {
    if (!st.w || !st.open || !has()) return false;
    post(`call ${++st.wid} mobile.ask`);
    return true;
  }

  function clock(text) { if (st.w && st.open) { const f = call("ma_clock", text); if (f) onFrame(f); } }

  /** A message of the computer that the engine passed on. Returns true when it was one of the Mobile view's. */
  function onMessage(m) {
    if (!m || typeof m.t !== "string" || !m.t.startsWith("port_")) return false;
    if (!st.w || !st.open) return true;
    if (m.t === "port_event" && typeof m.text === "string") {
      // something moved on the computer: ask what is on the screen again now (the held reads go out at once), and draw what comes
      st.events++; st.lastSent.clear();
      for (const l of [...st.held]) { st.held.delete(l); post(l); }
      try { onFrame(input("tick " + Math.round(now()))); } catch { /* the next input draws it */ }
    } else if (m.t === "port_answer" && typeof m.text === "string" && /^(?:ok|no) \d+ mobile\.ask/.test(m.text) && Number((/^(?:ok|no) (\d+)/.exec(m.text) || [])[1]) >= WATCH_ID0) {
      if (m.text.startsWith("ok ")) { st.refused = null; onAllowed(); }
      else { const why = unescTab(m.text.split("\n")[0].split("\t").slice(1).join("\t")) || "The computer did not switch the Mobile view on."; toast(why); onOff({ text: why, how: HOW_OFF, ask }); }
    } else if (m.t === "port_answer" && typeof m.text === "string" && /^(?:ok|no) (\d+) mobile\.watch/.test(m.text) && Number((/^(?:ok|no) (\d+)/.exec(m.text) || [])[1]) >= WATCH_ID0) {
      // the answer to the watch call: the module never asked it
      st.watching = st.watchWant === 1 && m.text.startsWith("ok ");
    } else if (m.t === "port_answer" && typeof m.text === "string") {
      const id = (/^(?:ok|no) (\d+) /.exec(m.text) || [])[1];
      if (id && st.sentAt.has(id)) { st.trips.push(Math.round(now() - st.sentAt.get(id))); st.sentAt.delete(id); if (st.trips.length > 200) st.trips.shift(); }
      call("ma_put", m.text);
      try { onFrame(input("tick " + Math.round(now()))); } catch { /* the next input draws it */ }
    } else if (m.t === "port_err") {
      // said once per kind: the list asks again every few seconds
      if (st.refused !== m.code) { st.refused = m.code; toast(sentence(m)); if (m.code === "off") onOff({ text: sentence(m), how: HOW_OFF, ask }); }
      if (m.code === "off" || m.code === "capability_missing" || m.code === "unsupported") onAsked("remote:");
    }
    return true;
  }

  /** The session dropped: nothing that waits will be answered; what is on the screen stays, and the list is asked again when it is back. */
  function reset() { if (st.w && st.open) st.w.ma_dropped(); st.watching = false; st.sentAt.clear(); st.lastSent.clear(); st.held.clear(); }
  function close() { reset(); st.open = false; }

  /** The measurements: the module's size, how long it took to load, the first frame, and the round trips so far (ms). */
  function stats() {
    const t = [...st.trips].sort((a, b) => a - b);
    return { moduleBytes: st.bytes, loadMs: st.loadMs, firstPaintMs: st.firstPaintMs, roundTrips: t.length, events: st.events, medianMs: t.length ? t[Math.floor(t.length / 2)] : null, maxMs: t.length ? t[t.length - 1] : null, answered: st.w && st.open ? st.w.ma_answered() : 0 };
  }

  return { setCaps, has, load, open, input, watch, ask, clock, onMessage, reset, close, stats, get isOpen() { return st.open; }, get watching() { return st.watching; }, get loaded() { return !!st.w; } };
}
