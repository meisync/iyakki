// The page behind a client's one-time link (EXPERIMENTAL). It holds no policy: the machine decides what this device and this person may do.
// It talks to nothing but the machine that served it (strict CSP: connect-src 'self'), and it never writes a token, a password or a message to
// the console. The engine (WebAssembly) speaks the protocol, decodes the picture and builds the input messages; this file is the host:
// socket, keys, forms, canvas, touch.

import { IyakkiEngine, randomHex, fitSize, defaultFitMode, pictureLayout, unionRect, clipRect, zoomAt } from "/connect/engine.js";
import * as keys from "/connect/keys.js";

const $ = (id) => document.getElementById(id);

// The link token travels in the fragment, so it never reaches a server log. Take it out of the address bar and the history at once.
let token = null;
try { token = decodeURIComponent(location.hash.slice(1)) || null; } catch { token = null; }
if (location.hash) { try { history.replaceState(null, "", location.pathname + location.search); } catch { /* the token is in memory anyway */ } }

const CLIENT = "iyakki-web-client/0.1";
let engine = null, rec = null, ws = null, creds = null;
let retryTimer = null, backoff = 1000, delayOverride = 0, opened = 0, everHello = false, stopped = false, lastVersion = -1, drawQueued = false;
let toastTimer = null;
// the media half (sound, clipboard, devices) is a separate file; a page whose host does not serve it simply has no media buttons
let media = null, agreed = null, files = null, clipsync = null;
// D-CONN-1: "keep this device signed in" (a resume ticket kept beside the device key, never the password); null where the host cannot keep one
let resume = null, pendingKeep = null;
// the Mobile view (F-MOB-49): SDK apps that run ON this device as a module the machine serves, asking the machine through port calls. The phone
// app opens this page with ?view=mobile when the person chose the Mobile view for this computer; the Mobile view button switches at any time.
// the phone app's notification service (F-MOB-122) opens this page hidden with ?watch=1 and hands it `IyakkiWatch`: the page then only signs in by the kept
// ticket, asks the computer to tell it when an agent waits for the person, and passes that on; it shows nothing and keeps no picture
let watch = null;
const watchMode = /[?&]watch=1(&|$)/.test(location.search) && typeof window.IyakkiWatch === "object" && window.IyakkiWatch !== null;
let mobile = null, mobileOn = false, mobileAsked = /[?&]view=mobile(&|$)/.test(location.search);
// `tiles=1` (EXPERIMENTAL, F-MOB-181, F-MOB-188): the phone app, whose setting for this computer is on, asks for the menu of the phone's tiles
const mobileTiles = /[?&]tiles=1(&|$)/.test(location.search);
// the phone app's Clipboard tile opens this page with ?panel=clip: show the devices panel with the clipboard list once the machine agreed to it
function openClipPanel() {
  if (!/[?&]panel=clip(&|$)/.test(location.search) || !agreed || !agreed.includes("clipboard.sync")) return;
  $("panel").hidden = false;
  const row = $("clipsync-row");
  if (row && row.scrollIntoView) row.scrollIntoView();
}
// the phone app's Files tile opens this page with ?panel=files: show the panel at the files row and ask the machine (no card) what this device may do
function openFilesPanel() {
  if (!/[?&]panel=files(&|$)/.test(location.search) || !agreed || !agreed.includes("files.transfer")) return;
  $("panel").hidden = false;
  const row = $("files-row");
  if (row && row.scrollIntoView) row.scrollIntoView();
}
// a download is handed to the person through the phone app's own save (the system file picker: the person chooses where, every time) when the app
// gives the page that one function; any other browser downloads a file the usual way
function saveFile(name, parts) {
  const app = window.IyakkiSave;
  if (app && typeof app.begin === "function") {
    return new Promise((resolve) => {
      window.__iyakkiSaveReply = (ok) => {
        window.__iyakkiSaveReply = null;
        if (!ok) return resolve(false);
        try {
          for (const p of parts) {
            for (let at = 0; at < p.length; at += 49152) {
              let bin = ""; const end = Math.min(at + 49152, p.length);
              for (let i = at; i < end; i++) bin += String.fromCharCode(p[i]);
              if (!app.part(btoa(bin))) return resolve(false);
            }
          }
          resolve(!!app.finish());
        } catch { try { app.cancel(); } catch { /* nothing to cancel */ } resolve(false); }
      };
      if (!app.begin(name)) { window.__iyakkiSaveReply = null; resolve(false); }
    });
  }
  const u = URL.createObjectURL(new Blob(parts)), a = document.createElement("a");
  a.href = u; a.download = name; document.body.appendChild(a); a.click(); a.remove(); setTimeout(() => URL.revokeObjectURL(u), 10000);
  return true;
}
// the display-list module (`uidisplay.js`) and the view it drew, when a session handed it a list
let uiDisplay = null, appView = null, appLink = null, appTick = null;
const sendBinary = (tag, bytes) => { if (!ws || ws.readyState !== 1) return; const m = new Uint8Array(bytes.length + 1); m[0] = tag; m.set(bytes, 1); ws.send(m); };

// ------------------------------------------------------------------------------------------------------------------ small helpers

function status(text) { $("status").textContent = text; }
// a shown password closes again whenever the page changes (the eye, secreteye.js)
function hideSecrets() { if (window.IyakkiSecretEye) window.IyakkiSecretEye.hideAll(); }
function show(...ids) { hideSecrets(); for (const id of ["enrol", "signin", "problem"]) $(id).hidden = !ids.includes(id); }
function toast(text, ms = 4000) {
  const t = $("toast");
  t.textContent = text; t.hidden = false;
  clearTimeout(toastTimer); toastTimer = setTimeout(() => { t.hidden = true; }, ms);
}
function problem(title, message, { retry = false, forget = false } = {}) {
  if (watch) watch.problem(title);
  $("ptitle").textContent = title; $("pmsg").textContent = message;
  $("retry").hidden = !retry; $("forget").hidden = !forget;
  $("card").hidden = false; $("stage").hidden = true;
  show("problem");
}
function showCard() { $("card").hidden = false; $("stage").hidden = true; }
function showStage() { $("card").hidden = true; $("stage").hidden = false; fit(); $("screen").focus({ preventScroll: true }); }
function keyLine(el) { if (rec) el.textContent = keys.describeKey(rec); }

// ------------------------------------------------------------------------------------------------------------------ the engine's records

function pump() {
  if (!engine) return;
  for (const o of engine.drain()) onOut(o);
}

function onOut(o) {
  switch (o.k) {
    case "send": if (ws && ws.readyState === 1) ws.send(o.text); break;
    case "sign": sign(); break;
    case "device":
      if (rec) {
        rec.device = o.id;
        keys.saveDevice(rec).catch(() => toast("This browser would not keep the device key, so a new link is needed each time.", 9000));
      }
      break;
    case "phase": onPhase(o.phase, o.text); break;
    case "caps": agreed = o.caps; if (media) media.setCaps(agreed); if (files) { files.setCaps(agreed); files.status(); } if (clipsync) clipsync.setCaps(agreed); if (mobile) mobile.setCaps(agreed); if (watch) watch.setCaps(agreed); openClipPanel(); openFilesPanel(); refreshApps(); startMobile(); startOnHome(); break;
    case "app": if (files && files.onMessage(o.body)) break; if (clipsync && clipsync.onMessage(o.body)) break; if (watch && watch.onMessage(o.body)) break; if (mobile && mobile.onMessage(o.body)) break; if (appLink) appLink.onRecord(o); break;
    case "media": if (media) media.onMedia(o); break;
    case "frame": dirty = unionRect(dirty, o.dw > 0 && o.dh > 0 ? { x: o.dx, y: o.dy, w: o.dw, h: o.dh } : null, o.w, o.h); queueDraw(); break;
    case "event": toast(o.topic + ": " + o.body); break;
    case "notice": toast(o.text); break;
    case "pong": break;
    case "fail": onFail(o); break;
    case "bye": onBye(o); break;
    default: break; // call results: this page makes no calls yet
  }
}

function onPhase(phase, text) {
  status(text);
  const inStage = !$("stage").hidden;
  if (phase === "sign_in") {
    // a ticket kept on this device (D-CONN-1) is shown instead of asking; if the computer refuses it, the form comes back with the reason in words
    if (resume && resume.trySignIn()) { status("Signing in with the key kept on this device"); return; }
    if (watch) { watch.signInNeeded(); stopped = true; return; } // no kept ticket (or it was refused): the app says "Sign in again"; a hidden page never asks for a password
    if (creds) { engine.cmd({ c: "sign_in", user: creds.user, password: creds.password }); pump(); return; } // a dropped connection: no new question
    showCard(); show("signin"); keyLine($("keyinfo2")); $("pass").value = "";
    ($("user").value ? $("pass") : $("user")).focus();
  } else if (phase === "live") {
    backoff = 1000; delayOverride = 0; everHello = true;
    $("live").textContent = "Connected";
    if (watch) { watch.onLive(); return; }
    showStage(); sendSize();
    if (mobile && mobileOn && mobile.isOpen) mobile.watch(true); // a reconnect: ask the computer again to tell us when something moves
    startMobile();
    startOnHome();
  } else if (phase === "opening" && resume && pendingKeep !== null) {
    // the person signed in with the password just now: keep this device signed in (box ticked), or end what was kept (not ticked)
    everHello = true; const keep = pendingKeep; pendingKeep = null; resume.afterPassword(keep);
  } else if (phase === "connecting" || phase === "enrolling" || phase === "proving" || phase === "opening") {
    everHello = true;
    // while the picture is on screen a reconnect keeps it there, dimmed by the label, instead of blanking it
    if (inStage) $("live").textContent = "Reconnecting";
    else if (phase !== "opening") { showCard(); show(); }
  } else if (phase === "closed") {
    $("live").textContent = "Reconnecting";
  }
}

function onFail(o) {
  delayOverride = o.retry_s ? o.retry_s * 1000 : 0;
  if (o.code === "sign_in_refused") {
    creds = null; pendingKeep = null; show("signin"); $("card").hidden = false; $("stage").hidden = true;
    status(o.title + ". " + o.message); $("pass").value = ""; $("pass").focus();
    return;
  }
  if (o.code === "not_signed_in") { show("signin"); status(o.message); return; }
  const forget = o.action === "forget_device";
  if (forget) { keys.forgetDevice(); rec = null; }
  if (o.fatal || forget) { stopped = true; problem(o.title, o.message, { retry: o.action === "reload", forget: false }); return; }
  // a refusal that trying again can fix: say it and let the reconnect run
  if ($("stage").hidden) status(o.title + ". " + o.message); else toast(o.title + ": " + o.message, 7000);
}

function onBye(o) {
  creds = null;
  if (watch && (o.reason === "revoked" || o.reason === "signed_out" || o.reason === "disabled")) watch.ended(o.reason);
  if (o.action === "forget_device") { keys.forgetDevice(); rec = null; }
  // removed or signed out on the computer: the kept sign-in is over (a disabled endpoint ends nothing of the person's)
  if (resume && (o.reason === "revoked" || o.reason === "signed_out")) resume.ended();
  if (o.reason === "revoked" || o.reason === "disabled" || o.reason === "signed_out") {
    stopped = true;
    problem(o.title, o.message + (o.reason === "signed_out" ? " Press Try again to sign in." : ""), { retry: o.reason === "signed_out" });
  }
  // any other reason: the socket closes and the reconnect runs
}

// ------------------------------------------------------------------------------------------------------------------ the device proof

async function sign() {
  try {
    const ts = Math.floor(Date.now() / 1000), nonce = randomHex(16);
    if (rec.mode === "webcrypto") {
      const t = engine.cmd({ c: "begin_sign", ts, nonce });
      if (!t) throw new Error("no text");
      engine.cmd({ c: "finish_sign", sig: await keys.signText(rec, t.text) });
    } else if (!engine.cmd({ c: "sign_seed", seed: rec.seed, ts, nonce })) throw new Error("no signature");
  } catch {
    stopped = true;
    problem("This device could not sign", "The browser would not sign with this device's key. Forget this device and connect with a new link.", { forget: true });
    try { ws && ws.close(); } catch { /* closing */ }
  }
  pump();
}

// ------------------------------------------------------------------------------------------------------------------ the socket

function connect() {
  clearTimeout(retryTimer);
  if (stopped || !engine) return;
  const url = (location.protocol === "https:" ? "wss://" : "ws://") + location.host + "/client/ws";
  let sock;
  try { sock = new WebSocket(url); } catch { return later(); }
  ws = sock; sock.binaryType = "arraybuffer"; opened = 0;
  sock.onopen = () => { opened = 1; engine.cmd({ c: "connected" }); pump(); };
  sock.onmessage = (m) => {
    if (sock !== ws) return;
    if (typeof m.data === "string") { if (resume && resume.onText(m.data)) return; engine.onText(m.data); } else if (!(files && files.onBinary(m.data)) && !(media && media.onBinary(m.data))) engine.onBinary(m.data);
    pump();
  };
  sock.onclose = () => {
    if (sock !== ws) return;
    ws = null;
    if (resume) resume.reset();
    if (media) media.reset(); // nothing keeps running without the connection: sound stops, the camera and microphone lights go off
    if (files) files.reset(); // a half-done transfer is thrown away
    if (clipsync) clipsync.reset();
    if (mobile) mobile.reset();
    if (appLink) appLink.reset();
    hideApp(); // the machine closes the app with the session; the page shows the machine's picture again
    if (engine) { engine.cmd({ c: "closed" }); pump(); }
    const st = engine && engine.cmd({ c: "state" });
    if (stopped || (st && !st.reconnect)) return;
    if (!opened && !everHello) status("The machine does not answer. Check that Connect a client is switched on in Settings and that you are on the same network. Trying again.");
    else if (!$("stage").hidden) $("live").textContent = "Reconnecting";
    later();
  };
  sock.onerror = () => { /* onclose follows */ };
}

function later() {
  const d = delayOverride || backoff;
  delayOverride = 0; backoff = Math.min(backoff * 2, 15000);
  clearTimeout(retryTimer); retryTimer = setTimeout(connect, d);
}

function reconnectNow() {
  if (stopped || ws || !engine) return;
  clearTimeout(retryTimer); backoff = 1000; connect();
}
window.addEventListener("online", reconnectNow);
document.addEventListener("visibilitychange", () => { if (!document.hidden) { reconnectNow(); if (engine && ws) queueDraw(true); } });

// ------------------------------------------------------------------------------------------------------------------ the picture

const cv = $("screen"), ctx = cv.getContext("2d", { alpha: false });
let zoom = 1, tx = 0, ty = 0, fitMode = null;

let barHidden = false, shown = null;
// the bar's buttons are icons: the text is the accessible name and tooltip, and (on a wide window) the label beside the icon
function setBarLabel(id, text) { const b = $(id); b.setAttribute("aria-label", text); b.title = text; const l = b.querySelector(".lbl"); if (l) l.textContent = text; }
// a long press on a touch screen shows the name of the button (the tooltip does not appear there)
for (const b of document.querySelectorAll("#bar button")) {
  let t = null, held = false;
  b.addEventListener("pointerdown", (e) => { held = false; if (e.pointerType === "mouse") return; t = setTimeout(() => { held = true; toast(b.title, 1500); }, 500); });
  for (const ev of ["pointerup", "pointercancel", "pointerleave"]) b.addEventListener(ev, () => clearTimeout(t));
  b.addEventListener("click", (e) => { if (held) { e.preventDefault(); e.stopImmediatePropagation(); held = false; } }, true);
}
const barHeight = () => (barHidden || $("stage").hidden ? 0 : Math.ceil($("bar").getBoundingClientRect().height));
function fit() {
  const st = engine && engine.cmd({ c: "state" }), [sw, sh] = st ? st.screen : [0, 0];
  const bh = barHeight();
  $("stage").style.setProperty("--bar-h", bh + "px");
  if (!sw || !sh) return;
  if (!fitMode) fitMode = defaultFitMode(window.innerWidth, window.innerHeight, sw, sh);
  setBarLabel("fit", fitMode === "fill" ? "100%" : fitMode === "actual" ? "Whole picture" : "Fill height"); $("fit").setAttribute("aria-pressed", String(fitMode !== "whole"));
  applyZoom(bh, sw, sh);
}
// The picture goes in the area under the bar (pictureLayout in engine.js is the tested arithmetic); the pointer is mapped from the canvas's own
// shown rectangle, so the bar, the page's zoom and the person's pinch all stay right.
function applyZoom(bh = barHeight(), sw, sh) {
  if (!sw || !sh) { const st = engine && engine.cmd({ c: "state" }); [sw, sh] = st ? st.screen : [0, 0]; }
  if (!sw || !sh) return;
  if (zoom === 1 && fitMode !== "fill" && fitMode !== "actual") { tx = 0; ty = 0; }
  const l = pictureLayout({ vw: window.innerWidth, vh: window.innerHeight, barH: bh, sw, sh, mode: fitMode, zoom, tx, ty });
  zoom = l.zoom; tx = l.tx; ty = l.ty; shown = l;
  cv.style.width = l.w + "px"; cv.style.height = l.h + "px";
  cv.style.transform = "translate(" + l.rect.left + "px," + l.rect.top + "px) scale(" + zoom + ")";
}
function setBarHidden(h) { barHidden = h; $("bar").hidden = h; $("bar-tab").hidden = !h; fit(); }
if (typeof ResizeObserver !== "undefined") new ResizeObserver(() => { if (!$("stage").hidden) { fit(); } }).observe($("bar"));

// The picture is drawn when the browser is ready for a frame (many messages arrive between two frames: one draw), and only the rectangle that the
// messages changed is copied to the canvas (KI-5480); a forced draw, a size change or a message from an engine that names no rectangle draws it all.
let dirty = null;
function queueDraw(force) {
  if (force) { lastVersion = -1; dirty = null; }
  if (drawQueued) return;
  drawQueued = true;
  requestAnimationFrame(() => {
    drawQueued = false;
    const fb = engine && engine.framebuffer();
    if (!fb || fb.version === lastVersion) return;
    lastVersion = fb.version;
    let r = clipRect(dirty, fb.w, fb.h);
    dirty = null;
    if (cv.width !== fb.w || cv.height !== fb.h) { cv.width = fb.w; cv.height = fb.h; fit(); r = null; }
    const img = new ImageData(fb.data, fb.w, fb.h), hold = media && media.lipDelay ? media.lipDelay() : 0;
    const draw = () => (r ? ctx.putImageData(img, 0, 0, r.x, r.y, r.w, r.h) : ctx.putImageData(img, 0, 0));
    // lip-sync: while the machine's sound plays here, the picture waits as long as the sound does (never more than 150 ms)
    if (hold > 0) setTimeout(draw, hold); else draw();
  });
}

function sendSize() {
  if (!engine) return;
  engine.cmd({ c: "size", w: window.innerWidth, h: window.innerHeight }); pump();
}
let rs = null;
window.addEventListener("resize", () => { clearTimeout(rs); rs = setTimeout(() => { if (!$("stage").hidden) { sendSize(); fit(); resizeApp(); } }, 200); });

// ------------------------------------------------------------------------------------------------------------------ input

const pos = (e) => {
  const r = cv.getBoundingClientRect();
  return engine.cmd({ c: "map", x: e.clientX - r.left, y: e.clientY - r.top, w: r.width, h: r.height });
};
// the position of a touch point (a record of the fingers map holds x and y, a pointer event holds clientX and clientY)
const posOf = (f) => pos({ clientX: f.x, clientY: f.y });
const put = (kind, p) => { if (p) { engine.cmd({ c: "pointer", kind, x: p.x, y: p.y }); pump(); } };
let pending = null, lastTouch = -1e9; // not 0: performance.now() is small just after the page opened, and a click then would count as a touch echo
const fromTouch = () => performance.now() - lastTouch < 800;

cv.addEventListener("mousemove", (e) => {
  if (fromTouch() || !engine) return;
  const first = !pending; pending = pos(e);
  if (first) requestAnimationFrame(() => { put("move", pending); pending = null; });
});
cv.addEventListener("mousedown", (e) => {
  if (fromTouch() || !engine) return;
  cv.focus(); e.preventDefault();
  engine.cmd({ c: "shift", on: e.shiftKey });
  put(e.button === 2 ? "right" : "down", pos(e));
});
window.addEventListener("mouseup", (e) => { if (fromTouch() || !engine || $("stage").hidden) return; if (e.button === 0) put("up", pos(e)); });
cv.addEventListener("contextmenu", (e) => e.preventDefault());
cv.addEventListener("wheel", (e) => {
  if (!engine) return;
  e.preventDefault();
  engine.cmd({ c: "wheel", d: -Math.sign(e.deltaY) * Math.max(1, Math.min(10, Math.round(Math.abs(e.deltaY) / 40))) }); pump();
}, { passive: false });

cv.addEventListener("keydown", (e) => {
  if (!engine) return;
  if (e.key === "Control" || e.key === "Shift" || e.key === "Alt" || e.key === "Meta") return;
  e.preventDefault();
  engine.cmd({ c: "key", key: e.key, code: e.code, ctrl: e.ctrlKey || e.metaKey, alt: e.altKey, shift: e.shiftKey }); pump();
});

// touch: tap = click, long press = right click, drag = drag, two fingers = scroll, pinch = zoom (and pan while zoomed)
const fingers = new Map();
let g = null;
const mid = () => { const a = [...fingers.values()]; return { x: (a[0].x + a[1].x) / 2, y: (a[0].y + a[1].y) / 2, d: Math.hypot(a[0].x - a[1].x, a[0].y - a[1].y) }; };
cv.addEventListener("pointerdown", (e) => {
  if (e.pointerType === "mouse" || !engine) return;
  e.preventDefault(); lastTouch = performance.now();
  try { cv.setPointerCapture(e.pointerId); } catch { /* not capturable */ }
  fingers.set(e.pointerId, { x0: e.clientX, y0: e.clientY, x: e.clientX, y: e.clientY });
  if (fingers.size === 1) {
    const f = fingers.get(e.pointerId);
    g = { mode: "wait", lp: setTimeout(() => { if (g && g.mode === "wait") { g.mode = "long"; put("move", posOf(f)); put("right", posOf(f)); } }, 550) };
  } else if (g && fingers.size === 2) {
    clearTimeout(g.lp);
    if (g.mode === "drag") put("up", posOf([...fingers.values()][0]));
    const m = mid();
    g = { mode: "two", sub: null, d0: m.d, z0: zoom, ly: m.y, lx: m.x, y0: m.y, acc: 0 };
  }
});
cv.addEventListener("pointermove", (e) => {
  if (e.pointerType === "mouse" || !engine) return;
  const f = fingers.get(e.pointerId); if (!f || !g) return;
  e.preventDefault(); lastTouch = performance.now();
  f.x = e.clientX; f.y = e.clientY;
  if (g.mode === "wait" && fingers.size === 1 && Math.hypot(f.x - f.x0, f.y - f.y0) > 10) {
    clearTimeout(g.lp); g.mode = "drag";
    engine.cmd({ c: "shift", on: false });
    const p0 = pos({ clientX: f.x0, clientY: f.y0 });
    put("move", p0); put("down", p0);
  }
  if (g.mode === "drag") { const first = !pending; pending = posOf(f); if (first) requestAnimationFrame(() => { put("move", pending); pending = null; }); }
  else if (g.mode === "two" && fingers.size === 2) {
    const m = mid();
    if (!g.sub) {
      if (Math.abs(m.d - g.d0) > 24 && Math.abs(m.d - g.d0) > Math.abs(m.y - g.y0)) g.sub = "pinch";
      else if (Math.abs(m.y - g.y0) > 12 || zoom > 1 || fitMode === "fill") g.sub = "scroll";
    }
    if (g.sub === "pinch") { const z = zoomAt(shown, m.x, m.y, g.z0 * m.d / g.d0, barHeight()); zoom = z.zoom; tx = z.tx; ty = z.ty; applyZoom(); }
    else if (g.sub === "scroll") {
      if (zoom > 1 || fitMode === "fill") { tx += m.x - g.lx; ty += m.y - g.ly; applyZoom(); }
      else { g.acc += m.y - g.ly; while (Math.abs(g.acc) >= 40) { engine.cmd({ c: "wheel", d: g.acc > 0 ? 1 : -1 }); pump(); g.acc -= Math.sign(g.acc) * 40; } }
    }
    g.lx = m.x; g.ly = m.y;
  }
});
function touchEnd(e) {
  if (e.pointerType === "mouse" || !engine) return;
  const f = fingers.get(e.pointerId); if (!f) return;
  e.preventDefault(); lastTouch = performance.now();
  fingers.delete(e.pointerId);
  if (g && g.mode === "wait" && fingers.size === 0) {
    clearTimeout(g.lp);
    if (e.type === "pointerup") { const p = posOf(f); put("move", p); engine.cmd({ c: "shift", on: false }); put("down", p); put("up", p); }
  } else if (g && g.mode === "drag") put("up", posOf(f));
  if (fingers.size === 0) { if (g) clearTimeout(g.lp); g = null; }
}
cv.addEventListener("pointerup", touchEnd);
cv.addEventListener("pointercancel", touchEnd);

// the on-screen keyboard of a phone: text typed into a hidden box becomes key presses
const ime = $("ime");
const ik = ImeKeys.create();
const showTyped = () => { const n = ik.typed(), el = $("typed"); if (el) el.textContent = n ? "Typed " + n : ""; };
const imePress = (r) => { showTyped(); for (const a of r.actions) engine.cmd(a.k === "text" ? { c: "text", s: a.s } : { c: "key", key: a.key, ctrl: !!a.ctrl, alt: !!a.alt, shift: !!a.shift }); pump(); };
ime.addEventListener("compositionstart", () => ik.compositionstart());
ime.addEventListener("compositionend", () => ik.compositionend());
ime.addEventListener("beforeinput", (e) => { const r = ik.beforeinput({ inputType: e.inputType, data: e.data, t: e.timeStamp }); if (r.cancel) e.preventDefault(); if (engine) imePress(r); });
ime.addEventListener("keydown", (e) => { const r = ik.keydown({ key: e.key, keyCode: e.keyCode, ctrlKey: e.ctrlKey, altKey: e.altKey, metaKey: e.metaKey, shiftKey: e.shiftKey, t: e.timeStamp }); if (r.cancel) e.preventDefault(); if (engine) imePress(r); });
$("kbd").addEventListener("click", () => { ime.tabIndex = 0; ime.focus(); });
ime.addEventListener("focus", () => $("kbd").setAttribute("aria-pressed", "true"));
ime.addEventListener("blur", () => $("kbd").setAttribute("aria-pressed", "false"));
// Whole picture, then fill the height, then 100 percent (one pixel of the machine's screen for one pixel of this page: a phone reads small text, and
// pans with two fingers), then the whole picture again.
$("fit").addEventListener("click", () => {
  fitMode = fitMode === "whole" ? "fill" : fitMode === "fill" ? "actual" : "whole";
  tx = 0; ty = 0; zoom = 1;
  if (fitMode === "actual") {
    const st = engine && engine.cmd({ c: "state" }), [sw, sh] = st ? st.screen : [0, 0];
    if (sw && sh) { const l = pictureLayout({ vw: window.innerWidth, vh: window.innerHeight, barH: barHeight(), sw, sh, mode: "whole" }); zoom = Math.max(1, sw / Math.max(1, l.w)); }
  }
  fit();
});
// Full screen: the bar goes behind a small tab ("Menu") that brings it back; where the browser has real full screen it is used as well, and leaving
// it (Esc, the back gesture) shows the bar again.
$("full").addEventListener("click", () => {
  const el = document.documentElement;
  if (document.fullscreenElement) { document.exitFullscreen().catch(() => {}); setBarHidden(false); return; }
  setBarHidden(true);
  if (el.requestFullscreen) el.requestFullscreen().catch(() => {});
});
$("bar-tab").addEventListener("click", () => { if (document.fullscreenElement) document.exitFullscreen().catch(() => {}); setBarHidden(false); });
document.addEventListener("fullscreenchange", () => { $("full").setAttribute("aria-pressed", String(!!document.fullscreenElement)); if (!document.fullscreenElement && barHidden) setBarHidden(false); });
$("bye").addEventListener("click", () => {
  if (resume) resume.signOut(); // Disconnect also ends the kept sign-in, here and on the computer
  creds = null; pendingKeep = null; stopped = true; clearTimeout(retryTimer);
  if (media) media.reset();
  engine.cmd({ c: "bye" }); pump();
  try { ws && ws.close(); } catch { /* closing */ }
  problem("Disconnected", "You disconnected this browser. The device stays added; press Try again to sign in again.", { retry: true });
});
$("bar").addEventListener("pointerdown", () => { $("bar").classList.add("on"); setTimeout(() => $("bar").classList.remove("on"), 4000); });

// ------------------------------------------------------------------------------------------------------------------ forms

function start() {
  stopped = false; backoff = 1000; everHello = false;
  engine.init({ token, public: rec.public, name: rec.name, device: rec.device, client: CLIENT });
  token = null; // the engine holds it until it is sent; this page keeps nothing
  status("Connecting"); show(); showCard();
  connect();
}

$("enrol").addEventListener("submit", async (e) => {
  e.preventDefault();
  const name = $("devname").value.trim().slice(0, 40);
  if (!name) return;
  try { rec = await keys.newKey(engine, name); } catch { problem("No key", "This browser could not make a device key.", {}); return; }
  start();
});

$("signin").addEventListener("submit", (e) => {
  e.preventDefault();
  const user = $("user").value.trim(), password = $("pass").value;
  $("pass").value = "";
  if (!user || !password) return;
  // D-CONN-1: a device that keeps a ticket does not also keep the password in this tab's memory (the ticket covers a dropped connection)
  const keepDevice = !!(resume && resume.available() && $("keep-device").checked);
  creds = !keepDevice && $("keep").checked ? { user, password } : null;
  pendingKeep = resume && resume.available() ? keepDevice : null;
  if (!engine.cmd({ c: "sign_in", user, password })) status("Not ready to sign in yet.");
  pump();
});

$("retry").addEventListener("click", () => {
  if (!rec) { location.reload(); return; }
  start();
});
$("forget").addEventListener("click", async () => { await keys.forgetDevice(); rec = null; problem("Device forgotten", "This browser no longer has a device key. Open a new link from Settings on the IYAKKI machine to add it again."); });

// ------------------------------------------------------------------------------------------------------------------ an app's display list

/** Draw an SDK app's display list in place of the machine's screen. `io.send(lines)` posts input lines and resolves with the next list; `io.frame()`
 *  resolves with the first one. Returns the view, or null while the module or the engine is not loaded. The session carries the list in the
 *  additive messages `app_open`, `app_input` and `app_close` (D-CLIENT-PROTO-DISPLAYLIST); `openApp` below is what the Apps menu calls. */
async function showApp(io, scale = window.devicePixelRatio || 1) {
  if (!uiDisplay || !engine) return null;
  const form = $("stage").dataset.appform; // set by layoutApp just before: hideApp() below clears it, and the window's shadow and the hidden bar depend on it
  hideApp();
  if (form) $("stage").dataset.appform = form;
  const canvas = $("app");
  appView = uiDisplay.mountDisplayList({ engine, canvas, ariaHost: $("app-aria"), io, scale, onError: (m) => { if (m) toast(m); } });
  document.addEventListener("keydown", appView.onKey);
  $("screen").hidden = true; canvas.hidden = false; $("app-aria").hidden = false; $("app-title").hidden = false;
  try {
    appView.show(await io.frame());
  } catch (e) { hideApp(); throw e; }
  const t0 = performance.now(), view = appView;
  appTick = setInterval(() => { if (!document.hidden && appView === view) view.tick(Math.round(performance.now() - t0)); }, 500);
  canvas.focus({ preventScroll: true });
  return appView;
}

/** Back to the machine's screen. */
function hideApp() {
  if (appView) document.removeEventListener("keydown", appView.onKey);
  clearInterval(appTick); appTick = null;
  const was = appView; appView = null;
  if (mobileOn) { mobileOn = false; if (mobile) mobile.close(); refreshApps(); }
  if (was && appLink && appLink.open) appLink.close(); // the person pressed Close (or the page went): the machine lets the app go
  $("app").hidden = true; $("app-aria").hidden = true; $("app-title").hidden = true; $("screen").hidden = false;
  delete $("stage").dataset.appform;
}

/** Where the pane goes for this window: the window form or the phone form (`panePlan` of the shared module). */
function layoutApp(plan) {
  const place = (el, left, top) => { el.style.left = left + "px"; el.style.top = top + "px"; };
  place($("app"), plan.left, plan.top); place($("app-aria"), plan.left, plan.top);
  $("app-aria").style.width = plan.w + "px"; $("app-aria").style.height = plan.h + "px";
  place($("app-title"), plan.left, plan.winTop); $("app-title").style.width = plan.w + "px";
  $("stage").dataset.appform = plan.form;
}
const planNow = () => uiDisplay.panePlan({ width: window.innerWidth, height: window.innerHeight, touch: (navigator.maxTouchPoints || 0) > 0 });

/** The window was resized or turned while an app is open: the pane follows, and the app is told its new size in units. */
function resizeApp() {
  if (!appView || !uiDisplay) return;
  const plan = mobileOn ? mobilePlan() : planNow();
  layoutApp(plan);
  appView.resize(plan.w, plan.h);
}

/** Open an app of the machine in the window form or the phone form. The machine answers with the first frame or says why not. */
async function openApp(id) {
  if (!appLink || !uiDisplay || !engine) return toast("This page cannot show apps.");
  const plan = planNow();
  layoutApp(plan);
  $("app-name").textContent = (uiDisplay.LIST_APPS.find((a) => a.id === id) || { label: id }).label;
  $("apps-menu").hidden = true;
  try {
    await showApp({ frame: () => appLink.openApp(id, plan.w, plan.h), send: (l) => appLink.io.send(l) });
  } catch (e) { toast(String((e && e.message) || e), 7000); }
}

// ------------------------------------------------------------------------------------------------------------------ the Mobile view (F-MOB-49)

// the Mobile view draws the OS top bar itself, so a phone-shaped page gives it the whole page (`bare`); a window keeps its title bar and Close
const mobilePlan = () => uiDisplay.panePlan({ width: window.innerWidth, height: window.innerHeight, touch: (navigator.maxTouchPoints || 0) > 0, bare: true });
const mobileOffered = () => !!mobile && !!uiDisplay && !!engine && !!agreed && agreed.includes("port.calls");
const clockNow = () => { const d = new Date(); return String(d.getHours()).padStart(2, "0") + ":" + String(d.getMinutes()).padStart(2, "0"); };

/** Show the Mobile view in place of the machine's screen: the apps run here and ask the machine. The machine checks every call against what
 *  its person allowed for THIS device; a device it is not switched on for is told so in words and stays on the Remote screen. */
async function openMobile() {
  if (!mobileOffered()) return toast("This computer does not offer the Mobile view. This is the Remote screen: the computer's own screen and apps.", 7000);
  if (!$("stage") || $("stage").hidden) return;
  try {
    if (!mobile.loaded) await mobile.load(await (await fetch("/connect/mobile-apps.wasm", { cache: "no-store" })).arrayBuffer());
    const plan = mobilePlan();
    layoutApp(plan);
    $("app-name").textContent = "Mobile view";
    $("apps-menu").hidden = true;
    // the name on the bar: what the phone app calls this computer (?name=), else its address
    let name = "";
    try { name = (new URLSearchParams(location.search).get("name") || "").replace(/[^\p{L}\p{N} ._'-]/gu, "").trim().slice(0, 40); } catch { name = ""; }
    name = name || location.hostname || "Computer";
    await showApp({ frame: async () => mobile.open({ title: name, clock: clockNow(), w: plan.w, h: plan.h, tiles: mobileTiles }), send: async (l) => mobile.input(l) });
    mobileOn = true;
    mobile.watch(true); // the computer tells this page when something moves, so the feed is live and the heartbeat is only a safety net
    $("app-title").hidden = plan.title === 0;
    refreshApps();
  } catch (e) { hideApp(); toast(String((e && e.message) || e), 7000); }
}

/** Once per page: the person asked for the Mobile view (?view=mobile) and the machine agreed to port calls. A machine that did not is said so, once. */
let mobileStarted = false;
function startMobile() {
  if (mobileStarted || !mobileAsked || !agreed || !uiDisplay || !engine || !mobile || $("stage").hidden) return;
  mobileStarted = true;
  if (!agreed.includes("port.calls")) return toast("This computer does not offer the Mobile view yet (it is older). This is the Remote screen: the computer's own screen and apps.", 8000);
  homeStarted = true; // the Mobile view is the first screen, not the machine's Home as a display list
  openMobile();
}

/** The Mobile view is off for this device: say so in words and offer to ask the computer (a card appears there; only the person at the computer can allow it). */
let mobileAsk = null;
function mobileOff(o) {
  mobileAsk = o.ask;
  $("mobile-off-text").textContent = o.text; $("mobile-off-text").title = o.how || "";
  $("mobile-off-ask").disabled = false; $("mobile-off-ask").textContent = "Ask the computer";
  $("mobile-off").hidden = false;
}
function mobileAllowed() {
  $("mobile-off").hidden = true;
  toast("The computer switched the Mobile view on for this phone.", 5000);
  openMobile();
}
$("mobile-off-ask").addEventListener("click", () => {
  if (mobileAsk && mobileAsk()) { $("mobile-off-ask").disabled = true; $("mobile-off-ask").textContent = "Asked: answer on the computer"; }
});
$("mobile-off-close").addEventListener("click", () => { $("mobile-off").hidden = true; });

/** The vault chip opens one small prompt; the typed password goes to the computer in the one unlock message (over the sealed session), is cleared at once and is never shown, stored or logged. */
$("resumed").addEventListener("click", () => { $("vault-err").textContent = ""; $("vault-pass").value = ""; $("vault-prompt").hidden = false; $("vault-pass").focus(); });
$("vault-cancel").addEventListener("click", () => { hideSecrets(); $("vault-pass").value = ""; $("vault-err").textContent = ""; $("vault-prompt").hidden = true; });
$("vault-form").addEventListener("submit", (e) => {
  e.preventDefault();
  if (!resume) return;
  hideSecrets();
  const sent = resume.unlock($("vault-pass").value);
  $("vault-pass").value = "";
  if (sent) { $("vault-err").textContent = ""; $("vault-go").disabled = true; } else $("vault-err").textContent = "Not connected";
});

/** What the person asked for in the Mobile view that the page does. */
function mobileAsks(key) {
  if (key.startsWith("remote:")) {
    hideApp();
    const folder = key.slice(7);
    toast(folder ? "Opening a workspace is done on the Remote screen: this is the computer's own screen. Open the AI IDE there." : "This is the Remote screen: the computer's own screen and apps. The Mobile view button brings the phone view back.", 7000);
  } else if (key === "app:leave") hideApp();
  else if (key === "bar:settings" || key === "bar:sound") { if (!$("devices").hidden) $("panel").hidden = false; else toast("Sound and devices are on the Remote screen."); }
}

/** A phone-shaped page opens the machine's Home (the person's own tiles as an SDK app, F-MOB-24) once the person is in, instead of leaving them
 *  on a picture of the whole desktop that is too small to use. Once per page: after that Home is in the Apps menu. A machine that does not
 *  know `home` refuses in words, and the picture stays. */
let homeStarted = false;
function startOnHome() {
  if (homeStarted || !appLink || !uiDisplay || !engine || $("stage").hidden) return;
  if (!agreed || !agreed.includes("display.list") || appLink.open) return;
  if (!uiDisplay.startsOnHome({ width: window.innerWidth, height: window.innerHeight, touch: (navigator.maxTouchPoints || 0) > 0 })) return;
  homeStarted = true;
  openApp("home");
}

/** The Apps button is there only when this machine agreed to the display-list mode. */
function refreshApps() {
  const on = !!agreed && agreed.includes("display.list") && !!uiDisplay;
  $("apps").hidden = !on;
  // the Mobile view button is there only when this machine agreed to port calls
  $("mobile-view").hidden = !mobileOffered();
  setBarLabel("mobile-view", mobileOn ? "Remote screen" : "Mobile view"); $("mobile-view").setAttribute("aria-pressed", String(!!mobileOn));
  const list = $("apps-list");
  if (on && !list.childElementCount) {
    for (const a of uiDisplay.LIST_APPS) {
      const b = document.createElement("button");
      b.type = "button"; b.textContent = a.label;
      b.addEventListener("click", () => openApp(a.id));
      list.appendChild(b);
    }
  }
}
$("apps").addEventListener("click", () => { $("apps-menu").hidden = !$("apps-menu").hidden; });
$("apps-close").addEventListener("click", () => { $("apps-menu").hidden = true; });
$("app-close").addEventListener("click", hideApp);
window.addEventListener("pagehide", hideApp);

// ------------------------------------------------------------------------------------------------------------------ boot

async function boot() {
  if (!window.WebAssembly || !window.indexedDB || !window.crypto || !crypto.getRandomValues) {
    return problem("This browser is too old", "This page needs WebAssembly, IndexedDB and random numbers from the browser.");
  }
  try {
    const r = await fetch("/connect/engine.wasm", { credentials: "omit", cache: "no-store" });
    if (!r.ok) throw new Error("wasm");
    engine = await IyakkiEngine.load(await r.arrayBuffer());
  } catch {
    return problem("The client engine did not load", "The page could not start its engine. Reload; if it keeps failing, this machine's build has no client engine.", { retry: true });
  }
  import("/connect/media.js").then((m) => {
    media = m.createMedia({ engine, pump, toast, send: { binary: sendBinary, buffered: () => (ws ? ws.bufferedAmount : 0) } });
    if (agreed) media.setCaps(agreed);
  }).catch(() => { /* no media in this host: the page works without it */ });
  import("/connect/files.js").then((m) => {
    files = m.createFiles({ send: (o) => { if (ws && ws.readyState === 1) ws.send(JSON.stringify(o)); }, sendBinary, toast, save: saveFile, ui: { progress: $("files-progress"), cancel: $("files-cancel"), row: $("files-row"), dir: $("files-dir"), up: $("files-up"), refresh: $("files-refresh"), list: $("files-list"), pick: $("files-pick"), state: $("files-state") } });
    $("files-open").addEventListener("click", () => files.list(""));
    if (agreed) { files.setCaps(agreed); files.status(); openFilesPanel(); }
  }).catch(() => { /* no file transfer in this host: the page works without it */ });
  if (watchMode) {
    import("/connect/watch.js").then((m) => {
      watch = m.createWatch({ bridge: window.IyakkiWatch, send: (o) => { if (ws && ws.readyState === 1) ws.send(JSON.stringify(o)); } });
      window.IyakkiWatchPage = { reply: (id, text) => watch.reply(id, text), snooze: (id, now) => watch.snooze(id, now) };
      if (agreed) watch.setCaps(agreed);
    }).catch(() => { try { window.IyakkiWatch.state("problem", "The watcher did not load"); } catch { /* the app is gone */ } });
  }
  import("/connect/mobileview.js").then((m) => {
    mobile = m.createMobileView({
      send: (o) => { if (ws && ws.readyState === 1) ws.send(JSON.stringify(o)); }, toast,
      onFrame: (f) => { if (mobileOn && appView) appView.show(f); }, onAsked: mobileAsks, onSaid: (t) => toast(t, 6000), onOff: mobileOff, onAllowed: mobileAllowed,
    });
    if (agreed) mobile.setCaps(agreed);
    $("mobile-view").addEventListener("click", () => { if (mobileOn) hideApp(); else openMobile(); });
    refreshApps();
    startMobile();
  }).catch(() => { /* no Mobile view in this host: the Remote screen is all there is */ });
  import("/connect/clipsync.js").then((m) => {
    const store = { get: () => { try { return localStorage.getItem("iyakki.clipsync"); } catch { return null; } }, set: (v) => { try { localStorage.setItem("iyakki.clipsync", v); } catch { /* only for this visit */ } } };
    clipsync = m.createClipSync({
      send: (o) => { if (ws && ws.readyState === 1) ws.send(JSON.stringify(o)); }, toast, store,
      readPhone: () => navigator.clipboard.readText(), writePhone: (t) => navigator.clipboard.writeText(t),
      ui: { row: $("clipsync-row"), phone: $("clipsync-phone"), phoneBtns: $("clipsync-phone-btns"), list: $("clipsync-list"), shown: $("clipsync-shown"), paste: $("clipsync-paste"), read: $("clipsync-read"), refresh: $("clipsync-refresh"), send: $("clipsync-send"), sendSet: $("clipsync-send-set"), sync: $("clipsync-sync"), consent: $("clipsync-consent"), state: $("clipsync-state") },
    });
    if (agreed) clipsync.setCaps(agreed);
  }).catch(() => { /* no clipboard list in this host: the page works without it */ });
  // the display-list view of an app (F-CORE-30, F-SDK-29): the one shared module, loaded now so that it is ready when a session carries a list
  import("/connect/uidisplay.js").then((m) => {
    uiDisplay = m;
    appLink = m.createAppLink({ engine, pump, onClosed: (why) => { hideApp(); if (why !== "closed") toast(why === "left" ? "You left the app." : "The app ended (" + why + ")."); }, onRefused: (msg) => toast(msg, 7000) });
    refreshApps();
    startMobile();
    startOnHome();
  }).catch(() => { /* no module in this host: only the machine's screen can be shown */ });
  // "keep this device signed in": loaded before the first connection so the sign-in step can show a kept ticket instead of asking
  try {
    const m = await import("/connect/resume.js");
    resume = m.createResume({
      keys, send: (o) => { if (ws && ws.readyState === 1) { ws.send(JSON.stringify(o)); return true; } return false; }, toast,
      onKept: ({ until, resumed }) => {
        const note = $("resumed");
        if (resumed) { note.hidden = false; note.textContent = m.VAULT_CHIP; note.title = m.VAULT_LOCKED; }
        else { note.hidden = true; if (until) toast("This device stays signed in until " + m.untilText(until) + ".", 6000); }
      },
      onUnlocked: () => { hideSecrets(); $("vault-prompt").hidden = true; $("resumed").hidden = true; toast("Vault unlocked", 3000); },
      onUnlockRefused: ({ text }) => { $("vault-err").textContent = text; $("vault-go").disabled = false; $("vault-pass").focus(); },
      onRefused: ({ code, text }) => { if (watch) { watch.signInNeeded(text); stopped = true; return; } if (code === "not_by_password") { toast(text, 7000); return; } showCard(); show("signin"); status(text); $("pass").value = ""; $("pass").focus(); },
    });
    await resume.load();
    $("keep-device-row").hidden = !resume.available();
  } catch { resume = null; /* no module in this host: the password is asked as before */ }
  rec = await keys.loadDevice();
  if (token) {
    // a new link: add this browser as a device (this replaces the device saved here, if any; the old one stays in the machine's list until removed)
    status("Ready to add this device");
    $("devname").value = defaultName();
    const probe = await keys.webCryptoEd25519();
    $("keyinfo").textContent = keys.heldByProgram ? keys.describeKey(null) : probe ? "Key: the browser will keep it so that it cannot be read out of the browser." : "Key: this browser cannot keep a non-extractable key here (it needs a current browser over https), so the key is kept in the page's storage instead. That is weaker: any script of this page could read it.";
    show("enrol");
  } else if (rec && rec.device) {
    start();
  } else {
    stopped = true;
    problem("No link", "This browser has no saved device and the address has no link. Open the link shown in Settings, Remote access, Connect a client on the IYAKKI machine.");
  }
}

function defaultName() {
  const ua = navigator.userAgent || "";
  // the IYAKKI phone app says who it is and which phone it runs on (F-MOB-33): its devices are listed as that, not as a browser
  const app = /\bIYAKKI-App\/[\d.]+ \(([^)]{1,40})\)/.exec(ua);
  if (app) return ("IYAKKI app on " + app[1].replace(/[^\w .-]/g, "").trim()).slice(0, 40);
  const os = /Android/.test(ua) ? "Android" : /iPhone|iPad/.test(ua) ? "iPhone or iPad" : /Windows/.test(ua) ? "Windows" : /Mac/.test(ua) ? "Mac" : /Linux/.test(ua) ? "Linux" : "";
  const br = /Edg\//.test(ua) ? "Edge" : /Firefox\//.test(ua) ? "Firefox" : /Chrome\//.test(ua) ? "Chrome" : /Safari\//.test(ua) ? "Safari" : "Browser";
  return (br + (os ? " on " + os : "")).slice(0, 40);
}

boot();
