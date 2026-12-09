// Draws an app's display list with the engine module and makes its input lines (F-SDK-29). One module for every page that shows an app of
// the UI SDK: the preview page (`?engine=wasm`) and the page behind a client's one-time link (`/connect`). It holds no DOM of its own: the
// canvas, the accessibility host, the element maker and the transport are handed in, so a node test drives it with fakes.
//
//   const ui = mountDisplayList({ engine, canvas, ariaHost, io, scale, doc, canvasFor, onError, settle });
//   settle (optional): { clock: () => ms, count, every } - the app's clock (the one `tick` is told) and how many heartbeats follow a lift
//   ui.show(await io.frame());   // the first frame; every answer of `io.send` is shown the same way
//
// `io.send(lines)` posts input lines and resolves with the next display list text. Nothing here reads a cookie, opens a socket or loads a file.

const ROLES = { item: "listitem", field: "textbox", image: "img" };
/** The key the page sends for the context-menu key and Shift+F10: a private-use character the SDK's Home reads as "the menu of the tile I am on". */
export const MENU_CHAR = "\ue000";
const KEYS = { Enter: "enter", Backspace: "backspace", Delete: "delete", Escape: "esc", Tab: "tab", ArrowUp: "up", ArrowDown: "down", ArrowLeft: "left", ArrowRight: "right" };

/** The role the page gives an accessibility element: the SDK's word mapped to the ARIA one, others kept as they are. */
export const ariaRole = (role) => ROLES[role] || role;

/** The input line a key makes, or null for a key the app does not take (modifier chords and unknown names). */
export function keyLine(engine, ev) {
  if (ev.key === "ContextMenu" || (ev.key === "F10" && ev.shiftKey)) return engine.uiLine({ kind: "key", name: "char", char: MENU_CHAR });
  if (KEYS[ev.key]) return engine.uiLine({ kind: "key", name: KEYS[ev.key] });
  if (ev.key && ev.key.length === 1 && !ev.ctrlKey && !ev.metaKey) return engine.uiLine({ kind: "key", name: "char", char: ev.key });
  return null;
}

export function mountDisplayList({ engine, canvas, ariaHost, io, scale = 1, doc = globalThis.document, canvasFor, onError = () => {}, now = (ev) => Math.round(ev.timeStamp), settle = null, holdMs = 500 }) {
  const state = { frames: 0, left: null, error: null };
  if (ariaHost && ariaHost.style) ariaHost.style.pointerEvents = "none"; // the picture takes the mouse; the elements are for keyboards and readers
  const ctx = canvas.getContext("2d");
  const fail = (m) => { state.error = m; onError(m); };
  const send = (lines) => io.send(lines.filter(Boolean)).then(show).catch((err) => fail(String(err)));
  function show(text) {
    const r = engine.uiLoad(text, scale);
    if (r.error) { fail("The display list was refused: " + r.error); return r; }
    const done = (canvasFor ? engine.uiGlyphs(undefined, canvasFor) : engine.uiGlyphs()) || r; // the page hands the module the glyphs it lacks
    const fb = engine.uiFramebuffer();
    if (fb) {
      canvas.width = fb.w; canvas.height = fb.h;
      canvas.style.width = fb.w / scale + "px"; canvas.style.height = fb.h / scale + "px";
      ctx.putImageData(new globalThis.ImageData(new Uint8ClampedArray(fb.data), fb.w, fb.h), 0, 0);
    }
    state.left = done.texts ? done.texts.length : 0; state.frames++; state.error = null;
    onError("");
    if (ariaHost) {
      ariaHost.textContent = "";
      for (const n of r.a11y || []) {
        const d = doc.createElement("div");
        d.setAttribute("role", ariaRole(n.role)); d.setAttribute("aria-label", n.name); d.tabIndex = 0;
        d.style.cssText = "position:absolute;left:" + n.x / scale + "px;top:" + n.y / scale + "px;width:" + n.w / scale + "px;height:" + n.h / scale + "px";
        d.onkeydown = (ev) => { if (ev.key === "Enter" || ev.key === " ") { ev.preventDefault(); send([engine.uiLine({ kind: "action", n: n.action })]); } };
        ariaHost.appendChild(d);
      }
    }
    return r;
  }
  const at = (ev) => { const b = canvas.getBoundingClientRect(); return [(ev.clientX - b.left) * scale, (ev.clientY - b.top) * scale]; };
  const line = (phase, ev) => { const [x, y] = at(ev); return engine.uiLine({ kind: "pointer", phase, x, y, t: now(ev) }); };
  // A finger or the mouse (F-MOB-41). The press and the lift are sent as they happen. While it is down its moves are sent too, so the app
  // sees a drag and a sweep (the SDK makes a sweep only of a finger that moved): at most one move every MOVE_MS and never while the answer
  // to the last one is still on its way, and the lift is always sent with the place the finger ended at, so no sweep is lost on a slow link.
  // After a lift a few heartbeats follow (`settle`), so what the lift set moving (a page that slides in) is drawn while it moves.
  // A finger held still (F-MOB-90): the app tells a long press from the heartbeat's clock, so one heartbeat is sent when the hold time has passed
  // with the finger still down and within HOLD_SLOP of where it landed. The clock is the pointer's own (the press time plus the hold at the least).
  const MOVE_MS = 60, HOLD_SLOP = 10;
  let holdTimer = null, landed = null, landedAt = 0, moved = false, fired = false;
  const stopHold = () => { clearTimeout(holdTimer); holdTimer = null; };
  // The long press: one heartbeat in the pointer's clock, at least the hold time after the press, while the finger is still down and has not
  // moved away. Three things can ask for it, whichever comes first: the page's own timer, the browser's own long-press event (`contextmenu`:
  // a real phone fires it while the finger is down, and may cancel the pointer with it), and that cancel. Never twice for one press.
  const fireHold = () => {
    if (!down || moved || fired) return;
    fired = true; stopHold();
    send([engine.uiLine({ kind: "tick", t: Math.max(settle ? settle.clock() : 0, landedAt + holdMs) })]);
  };
  const startHold = (ev) => {
    stopHold();
    landed = [ev.clientX, ev.clientY]; landedAt = now(ev); moved = false; fired = false;
    holdTimer = setTimeout(() => { holdTimer = null; fireHold(); }, holdMs);
  };
  let down = false, lastMove = -MOVE_MS, moving = false, settleTimer = null;
  if (canvas.style) canvas.style.touchAction = "none"; // the page must not scroll or zoom under a finger that is the app's
  const settleNow = () => {
    if (!settle || !settle.count) return;
    clearInterval(settleTimer);
    let left = settle.count;
    settleTimer = setInterval(() => { if (left-- <= 0 || down) return clearInterval(settleTimer); send([engine.uiLine({ kind: "tick", t: settle.clock() })]); }, settle.every || MOVE_MS);
  };
  canvas.addEventListener("pointerdown", (ev) => {
    down = true; lastMove = now(ev);
    startHold(ev);
    if (canvas.setPointerCapture && ev.pointerId !== undefined) { try { canvas.setPointerCapture(ev.pointerId); } catch { /* a pointer that is gone already */ } }
    send([settle ? engine.uiLine({ kind: "tick", t: settle.clock() }) : null, line("down", ev)]);
  });
  canvas.addEventListener("pointermove", (ev) => {
    if (down && landed && Math.hypot(ev.clientX - landed[0], ev.clientY - landed[1]) > HOLD_SLOP) { moved = true; stopHold(); }
    if (!down || moving || now(ev) - lastMove < MOVE_MS) return;
    lastMove = now(ev); moving = true;
    send([line("move", ev)]).finally(() => { moving = false; });
  });
  canvas.addEventListener("pointerup", (ev) => {
    const was = down; down = false; stopHold();
    send([was ? line("move", ev) : null, line("up", ev)]).finally(settleNow);
  });
  // the browser's own menu for a long press over a picture ("save image") is not wanted: the app has its own sheet
  canvas.addEventListener("contextmenu", (ev) => { if (ev.preventDefault) ev.preventDefault(); fireHold(); });
  canvas.addEventListener("pointercancel", (ev) => { if (down && landed && now(ev) - landedAt >= holdMs * 0.6) fireHold(); stopHold(); if (down) { down = false; send([line("cancel", ev)]); } });
  /** The wheel scrolls the app: positive is towards older content, as the SDK's wheel line says. */
  const onWheel = (ev) => {
    const n = -Math.sign(ev.deltaY) * Math.max(1, Math.min(10, Math.round(Math.abs(ev.deltaY) / 40)));
    if (!n || Number.isNaN(n)) return;
    if (ev.preventDefault) ev.preventDefault();
    send([engine.uiLine({ kind: "wheel", n })]);
  };
  canvas.addEventListener("wheel", onWheel, { passive: false });
  /** Keys go to the app from anywhere on the page except from an accessibility element (it handles Enter and Space itself). */
  const onKey = (ev) => {
    if (ev.target && ev.target.getAttribute && ev.target.getAttribute("role")) return;
    const l = keyLine(engine, ev);
    if (l) { ev.preventDefault(); send([l]); }
  };
  /** The pane changed size (the page was resized or turned): units, not pixels. */
  const resize = (w, h) => send([engine.uiLine({ kind: "resize", w, h })]);
  /** The heartbeat the apps pace themselves by (milliseconds since the app opened). */
  const tick = (t) => send([engine.uiLine({ kind: "tick", t })]);
  return { show, send, onKey, onWheel, resize, tick, state };
}

// ------------------------------------------------------------------------------------------------------------------ the client page's apps (F-SDK-29, F-CORE-30)
// The page behind a client's one-time link shows an SDK app of the machine in display-list mode (the additive message pair `app_open`,
// `app_input`, `app_close`; answers `app_list`, `app_closed`, `app_err`). Two forms: a window on a desktop browser (a title bar with a Close
// button over a pane, the machine's picture still behind it) and the phone form (the pane fills the page under a title bar). The plan is pure
// arithmetic and the link is a queue; neither touches the DOM, a socket or a clock, so node tests drive them.

/** The apps a client may open (the machine decides which of them this person may have, and refuses the others in words). `home` is the
 *  person's own Home of the machine as an SDK app (F-MOB-24): its tiles open the machine's other SDK apps in the same pane. */
export const LIST_APPS = [{ id: "home", label: "Home" }, { id: "sample", label: "SAMPLE" }, { id: "markdown", label: "Markdown viewer" }];

const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
const TITLE = 44;

/** `phone` for a narrow page, an upright touch page, or a touch page that is low (a phone held sideways: wide but under 500 high), else `window`. */
export function appForm({ width, height, touch = false }) {
  return width <= 600 || (touch && height > width && width <= 820) || (touch && height <= 500) ? "phone" : "window";
}

/** A phone-shaped page starts on the machine's Home (its tiles as an SDK app) instead of the picture of the whole desktop, which is too
 *  small to use there. A window-shaped page starts on the picture as before; Home is in its Apps menu. */
export function startsOnHome(view) {
  return appForm(view) === "phone";
}

/** Where the pane goes and how many logical units it holds: { form, w, h, left, top, winTop, title }. The pane is 100 to 4096 units each way. */
export function panePlan({ width, height, touch = false, bare = false }) {
  const form = appForm({ width, height, touch });
  // `bare` (F-MOB-43): the app draws the OS top bar itself (the machine's Home and what opens from it), so a phone-shaped page gives it the
  // whole page and no title bar of its own
  if (form === "phone" && bare) {
    return { form, w: clamp(Math.floor(width), 100, 4096), h: clamp(Math.floor(height), 100, 4096), left: 0, top: 0, winTop: 0, title: 0 };
  }
  if (form === "phone") {
    return { form, w: clamp(Math.floor(width), 100, 4096), h: clamp(Math.floor(height - TITLE), 100, 4096), left: 0, top: TITLE, winTop: 0, title: TITLE };
  }
  const w = clamp(Math.floor(Math.min(width - 32, 1100)), 100, 4096), h = clamp(Math.floor(Math.min(height - TITLE - 32, 760)), 100, 4096);
  const winTop = Math.max(0, Math.floor((height - (h + TITLE)) / 2));
  return { form, w, h, left: Math.max(0, Math.floor((width - w) / 2)), top: winTop + TITLE, winTop, title: TITLE };
}

/**
 * The link between the page and the engine for one open app. `engine.cmd` makes the messages; the page calls `onRecord` with every `app`
 * record the engine hands out (`o.k === "app"`). Requests wait in order for their frames: a frame resolves the oldest, a refusal rejects it
 * (with the machine's sentence), and the app ending rejects what still waits and calls `onClosed(reason)`.
 */
export function createAppLink({ engine, pump = () => {}, onClosed = () => {}, onRefused = () => {} }) {
  const waiting = [];
  let open = null;
  const ask = (cmd) => new Promise((resolve, reject) => {
    if (!engine.cmd(cmd)) return reject(new Error("The machine did not agree to show apps here."));
    waiting.push({ resolve, reject });
    pump();
  });
  return {
    get open() { return open; },
    /** Open `app` in a pane of w by h units; resolves with the first frame (display list text). */
    openApp(app, w, h) { open = app; return ask({ c: "app_open", app, w, h }).catch((e) => { open = null; throw e; }); },
    /** The `io` of `mountDisplayList`: `send(lines)` posts input lines and resolves with the next frame. */
    io: {
      send(lines) { return open ? ask({ c: "app_input", lines: lines.join("\n") }) : Promise.reject(new Error("No app is open.")); },
    },
    close() {
      if (!open) return false;
      engine.cmd({ c: "app_close" });
      pump();
      return true;
    },
    /** The connection ended: the machine closed the app with the session, and what still waits for a frame never gets one. */
    reset() {
      open = null;
      for (const w of waiting.splice(0)) w.reject(new Error("The connection ended."));
    },
    onRecord(o) {
      if (!o || o.k !== "app") return;
      const b = o.body || {};
      if (o.ev === "app_list") {
        const w = waiting.shift();
        if (w) w.resolve(b.text || "");
      } else if (o.ev === "app_err") {
        const w = waiting.shift();
        if (w) w.reject(new Error(b.message || "The machine refused."));
        else onRefused(b.message || "The machine refused.");
      } else if (o.ev === "app_closed") {
        open = null;
        for (const w of waiting.splice(0)) w.reject(new Error("The app was closed."));
        onClosed(b.reason || "closed");
      }
    },
  };
}
