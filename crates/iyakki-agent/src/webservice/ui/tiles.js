/*
  SPDX-License-Identifier: Apache-2.0
  Copyright IYAKKI contributors. Licensed under the Apache License, Version 2.0 (see LICENSE at the root of the repository).

  Page "Tiles": a WASM tile that runs on the machine that serves this page, drawn here. The page sends input events
  (POST /api/v1/tiles/<id>/events, JSON) and draws the display list the service answers with (tilerender.js). The tile, its state
  and its permissions stay on the server: this page only draws and forwards input, and holds no authority of its own.

  Input: Pointer Events (mouse, touch, pen), the keyboard, text through a hidden text box (so input methods and composition work: the
  text is sent when the composition ends), the wheel (as the ABI's up/down arrow keys; version 1 has no wheel event). Moves are sent only
  while a button or finger is down, and only the newest one. One request is in flight at a time; what happens meanwhile is queued
  and sent together. A lost connection is retried with a growing pause; a refused or crashed tile shows the service's plain sentence
  and a Reload button (the state is lost, as with a hot reload on the device). Loads under node for the tests (module.exports).
*/
"use strict";
(function (root) {
  const MAX_DIM = 4096;
  const RETRY = [1000, 2000, 4000, 8000, 15000];
  const MOUSE_BUTTONS = 255;
  const KEYS = { Backspace: 8, Tab: 9, Enter: 13, Escape: 27, ArrowLeft: 0x100, ArrowRight: 0x101, ArrowUp: 0x102, ArrowDown: 0x103, Home: 0x104, End: 0x105, PageUp: 0x106, PageDown: 0x107, Delete: 0x108 };

  function retryDelay(n) { return RETRY[Math.max(0, Math.min(RETRY.length - 1, n | 0))]; }

  // The ABI key code of a keyboard event: named keys from the table, a printable ASCII key by its character, else null.
  function keyCode(key) {
    if (Object.prototype.hasOwnProperty.call(KEYS, key)) return KEYS[key];
    if (typeof key === "string" && key.length === 1 && key.charCodeAt(0) >= 32 && key.charCodeAt(0) < 127) return key.charCodeAt(0);
    if (/^F([1-9]|1[0-2])$/.test(String(key))) return 0x110 + Number(String(key).slice(1));
    return null;
  }
  const modBits = (e) => (e.shiftKey ? 1 : 0) | (e.ctrlKey ? 2 : 0) | (e.altKey ? 4 : 0) | (e.metaKey ? 8 : 0);

  // A point of the page -> a whole-number point of the tile's surface (logical pixels), clamped to a sane range.
  function toSurface(clientX, clientY, rect, w, h) {
    const sx = rect.width > 0 ? w / rect.width : 1, sy = rect.height > 0 ? h / rect.height : 1;
    const c = (v) => Math.max(-32768, Math.min(32768, Math.round(v)));
    return { x: c((clientX - rect.left) * sx), y: c((clientY - rect.top) * sy) };
  }

  // Whole wheel steps -> arrow key presses (down for positive deltas). The remainder carries to the next wheel event.
  function wheelKeys(acc, deltaY) {
    let total = (acc || 0) + (Number(deltaY) || 0);
    const events = [];
    while (Math.abs(total) >= 100 && events.length < 8) {
      const code = total > 0 ? 0x103 : 0x102;
      events.push({ type: "key", code, mods: 0, down: true }, { type: "key", code, mods: 0, down: false });
      total += total > 0 ? -100 : 100;
    }
    return { events, rest: Math.abs(total) >= 100 ? 0 : total };
  }

  // The events waiting to be sent. Pointer moves keep only the newest one; everything else keeps its order.
  function newQueue() {
    const q = [];
    return {
      push(e) {
        if (e.type === "pointer_move" && q.length && q[q.length - 1].type === "pointer_move") { q[q.length - 1] = e; return; }
        if (e.type === "resize") {
          const i = q.findIndex((x) => x.type === "resize");
          if (i >= 0) q.splice(i, 1);
        }
        if (q.length < 100) q.push(e);
      },
      take() { return q.splice(0, q.length); },
      // events that could not be delivered go back in front of what came meanwhile, in their order
      front(list) { q.unshift(...list.slice(0, 100)); if (q.length > 100) q.length = 100; },
      size: () => q.length,
    };
  }

  function themeFor(env) {
    const dark = !!(env.matchMedia && env.matchMedia("(prefers-color-scheme: dark)").matches);
    return { dark, bg: dark ? "#181818" : "#f5f5f5" };
  }

  // The roles of the ABI's `Access` node, by number (iyakki-tile-abi `Role`), with the ARIA role and whether the node can be pressed.
  const ACCESS_ROLES = { 1: ["button", true], 2: ["textbox", false], 3: ["listitem", true], 4: ["switch", true], 5: ["tab", true], 6: ["heading", false], 7: ["slider", false], 8: ["link", true], 9: ["text", false] };
  const ACCESS_CHECKED = 2, ACCESS_SELECTED = 1, ACCESS_DISABLED = 4, ACCESS_EXPANDED = 8, ACCESS_SECRET = 16;

  // The nodes of the access tree in a frame the service sent: what each control is called, what it is, its state, and where it is.
  // Anything that is not a well formed node is left out; a secret field carries no value; at most 256, names and values cut.
  function accessNodes(frame) {
    const out = [];
    const ops = frame && Array.isArray(frame.ops) ? frame.ops : [];
    for (const o of ops) {
      if (!o || o.op !== "access" || out.length >= 256) continue;
      const role = ACCESS_ROLES[o.role | 0];
      if (!role) continue;
      const flags = o.flags | 0;
      out.push({ id: o.id | 0, role: role[0], pressable: role[1], name: String(o.name || "").slice(0, 120), value: flags & ACCESS_SECRET ? "" : String(o.value || "").slice(0, 120), secret: !!(flags & ACCESS_SECRET), checked: !!(flags & ACCESS_CHECKED), selected: !!(flags & ACCESS_SELECTED), disabled: !!(flags & ACCESS_DISABLED), expanded: !!(flags & ACCESS_EXPANDED), x: o.x | 0, y: o.y | 0, w: o.w | 0, h: o.h | 0 });
    }
    return out;
  }

  // The hidden list beside the canvas for a screen reader: one element per node, in the tile's own order. `press(x, y)` presses the
  // middle of a node's rectangle as a pointer would. Returns the number of nodes shown.
  function showAccess(doc, host, nodes, press) {
    host.textContent = "";
    for (const n of nodes) {
      const li = doc.createElement("li");
      const el = n.pressable ? doc.createElement("button") : doc.createElement("span");
      if (n.pressable) { el.type = "button"; el.addEventListener("click", () => press(n.x + (n.w >> 1), n.y + (n.h >> 1))); }
      el.setAttribute("aria-label", n.name + (n.value ? ", " + n.value : n.secret ? ", hidden" : ""));
      el.textContent = n.name;
      if (n.role !== "button" && n.role !== "text") el.setAttribute("role", n.role);
      if (n.role === "switch") el.setAttribute("aria-checked", n.checked ? "true" : "false");
      if (n.selected) el.setAttribute("aria-selected", "true");
      if (n.disabled) { el.setAttribute("aria-disabled", "true"); }
      if (n.expanded) el.setAttribute("aria-expanded", "true");
      li.appendChild(el);
      host.appendChild(li);
    }
    return nodes.length;
  }

  // The controller of one open tile: queue, request loop, drawing, messages. `env`: {api, canvas, tile, say, setTimeout, clearTimeout,
  // devicePixelRatio, matchMedia, onState}. `onState(state, text)` is told "starting", "live", "reconnecting" or "stopped".
  function openTile(env) {
    const R = env.renderer || root.IyakkiTileRender;
    const queue = newQueue();
    const theme = themeFor(env);
    const state = { size: { w: Math.min(MAX_DIM, Math.max(1, env.width | 0)), h: Math.min(MAX_DIM, Math.max(1, env.height | 0)) }, inflight: false, started: false, stopped: false, failures: 0, reset: false, timer: null, frame: null };
    const dpr = () => Math.max(1, Math.min(4, Number(env.devicePixelRatio) || 1));
    const tell = (s, t) => { if (env.onState) env.onState(s, t || ""); };

    // a tile that reads a service (it has capabilities) is given the passage of time, once a `tickMs`, so that it can read again
    function tickLoop() {
      if (state.stopped || !(env.tickMs > 0)) return;
      state.ticker = env.setTimeout(() => {
        state.ticker = null;
        if (state.started && !state.inflight && !state.stopped && queue.size() === 0) { queue.push({ type: "tick", dt_ms: env.tickMs }); schedule(0); }
        tickLoop();
      }, env.tickMs);
    }

    function schedule(ms) {
      if (state.timer !== null || state.stopped) return;
      state.timer = env.setTimeout(() => { state.timer = null; pump(); }, ms);
    }

    async function pump() {
      if (state.inflight || state.stopped) return;
      const events = queue.take();
      if (state.started && !events.length && !state.retrying && !state.reset) return;
      state.inflight = true;
      // the size and theme go with every request: the service uses them only when it has to (re)start the tile (first call, Reload,
      // or after it dropped an idle one)
      const body = { events, width: state.size.w, height: state.size.h, scale_pct: Math.round(dpr() * 100), dark: theme.dark };
      if (state.reset) body.reset = true;
      // text read from the browser's clipboard on the person's own paste goes to the person's slot with this call (kept if the call fails)
      const clipIn = state.clipIn;
      if (clipIn !== null && clipIn !== undefined) { body.clipboard_in = clipIn; state.clipIn = null; }
      // a picture read on the person's own paste (F-SDK-9402a): base64, sent once, kept if the call fails
      const clipImg = state.clipImg;
      if (clipImg !== null && clipImg !== undefined) { body.clipboard_image_in = clipImg; state.clipImg = null; }
      let r;
      try { r = await env.api.post("/api/v1/tiles/" + encodeURIComponent(env.tile) + "/events", body); } catch (e) { r = { ok: false, status: 0, message: "" }; }
      state.inflight = false;
      if (state.stopped) return;
      if (!r.ok && clipIn !== null && clipIn !== undefined && state.clipIn == null) state.clipIn = clipIn;
      if (!r.ok && clipImg !== null && clipImg !== undefined && state.clipImg == null) state.clipImg = clipImg;
      if (r.ok && r.data && r.data.frame) {
        // what the tile copied: the page puts it on the browser's clipboard (needs the person's recent click or key; a refusal is only a note)
        if (typeof r.data.clipboard_out === "string" && env.onClipboard) env.onClipboard(r.data.clipboard_out);
        // F-SDK-8300: the service says another tile should open (the CHAT tile asked the editor to open a file and the core said yes): the page follows the answer, once per request
        if (r.data.follow && typeof r.data.follow.tile === "string" && env.onFollow) env.onFollow(r.data.follow);
        // a request of the tile to open another app (F-SDK-3800): the service kept it to apps the person may open that have a tile here; the page opens the first
        if (Array.isArray(r.data.open) && r.data.open.length && env.onOpen) env.onOpen(r.data.open);
        state.started = true; state.reset = false; state.retrying = false; state.failures = 0;
        state.frame = r.data.frame;
        const sz = R.draw(env.canvas, r.data.frame, dpr(), R.parseColor(theme.bg));
        if (env.onFrame) env.onFrame(r.data.frame);
        state.size = { w: sz.w, h: sz.h };
        tell("live");
        if (queue.size()) schedule(0);
        return;
      }
      // the events that were taken are not lost on a broken connection: put them back in front
      if (r.status === 0 || r.status === 429 || r.status === 503) {
        queue.front(events);
        state.failures += 1;
        state.retrying = true;
        tell("reconnecting", r.status === 429 ? "Too many requests. Waiting a moment." : "The connection to the service was lost. Trying again.");
        schedule(r.status === 429 ? 2000 : retryDelay(state.failures - 1));
        return;
      }
      if (r.status === 401) { state.stopped = true; return; } // the shell signs the person out
      state.stopped = true;
      tell("stopped", r.message || "This tile stopped.");
    }

    return {
      send(e) { if (!state.stopped) { queue.push(e); schedule(0); } },
      // the browser's clipboard text (the person's own paste), sent with the next request; at most 64 KiB
      setClipboard(text) { if (typeof text === "string") state.clipIn = text.slice(0, 65536); },
      // a picture from the person's own paste (base64 of a PNG or JPEG); more than 4 MiB of picture is never sent
      setClipboardImage(b64) { if (typeof b64 === "string" && b64.length <= 5592405) state.clipImg = b64; },
      start() { state.stopped = false; tell("starting"); schedule(0); tickLoop(); },
      // a new surface size, in logical pixels
      resize(w, h) {
        w = Math.min(MAX_DIM, Math.max(1, Math.round(w))); h = Math.min(MAX_DIM, Math.max(1, Math.round(h)));
        if (state.started) this.send({ type: "resize", w, h, scale_pct: Math.round(dpr() * 100) });
        else state.size = { w, h };
      },
      // Reload after a stop: the service throws the state away and starts the tile again
      reload() {
        if (state.timer !== null) { env.clearTimeout(state.timer); state.timer = null; }
        state.stopped = false; state.reset = true; state.failures = 0; state.retrying = false;
        tell("starting");
        schedule(0);
      },
      stop() { state.stopped = true; if (state.timer !== null) { env.clearTimeout(state.timer); state.timer = null; } if (state.ticker) { env.clearTimeout(state.ticker); state.ticker = null; } },
      size: () => state.size,
      frame: () => state.frame,
      queued: () => queue.size(),
      theme: () => theme,
    };
  }

  function page() {
    return { id: "tiles", title: "Tiles", available: (me) => !!me, render: renderPage };
  }

  // The renderer files are big (about 210 KB): the sign-in page does not carry them, the Tiles page loads them the first time it needs them (KI-993).
  const LAZY = [["/ui/displaylist.js", "IyakkiDisplayList"], ["/ui/tilerender.js", "IyakkiTileRender"]];
  function loadScript(doc, src) {
    return new Promise((resolve, reject) => {
      const s = doc.createElement("script");
      s.src = src;
      s.addEventListener("load", () => resolve());
      s.addEventListener("error", () => reject(new Error("could not load " + src)));
      (doc.head || doc.documentElement).appendChild(s);
    });
  }
  async function ensureRenderer(doc) {
    for (const [src, name] of LAZY) {
      if (!root[name]) await loadScript(doc, src);
    }
  }

  async function renderPage(ctx, host) {
    const { api, el, say, doc } = ctx;
    const body = el("div");
    host.appendChild(body);
    const r = await api.get("/api/v1/tiles");
    if (!r.ok) { body.appendChild(el("p", { class: "card", text: r.message })); return; }
    const tiles = (r.data && r.data.tiles) || [];
    body.appendChild(el("p", { class: "muted", text: "These apps run on the machine you signed in to and are drawn here. What an app may do is decided there, by your permissions: this page adds none." }));
    if (!tiles.length) { body.appendChild(el("p", { class: "card", text: "No tiles are installed on this machine." })); return; }
    try { await ensureRenderer(doc); } catch (e) { body.appendChild(el("p", { class: "card", text: "The tile drawing code could not be loaded. Reload the page." })); return; }
    const tabs = el("div", { class: "inline" });
    const stage = el("div", { class: "card tile-stage" });
    body.appendChild(tabs);
    body.appendChild(stage);
    let live = null;
    let lastFollow = "";

    function open(tile) {
      if (live) live.stop(); // (the previous tile's window listener ends with the page; a new tile replaces the stage)
      stage.textContent = "";
      const win = doc.defaultView || root;
      const canvas = el("canvas", { class: "tile-canvas tile-off", tabindex: "0", role: "application", "aria-label": tile.title });
      let off = true, hot = false;
      const paintClass = () => { canvas.className = "tile-canvas" + (off ? " tile-off" : "") + (hot ? " tile-hot" : ""); };
      const note = el("p", { class: "muted", role: "status", "aria-live": "polite" });
      const reloadBtn = el("button", { type: "button", text: "Reload", hidden: true });
      const input = el("textarea", { class: "tile-input", "aria-label": "Text for " + tile.title, autocomplete: "off", autocapitalize: "none", spellcheck: "false", rows: "1" });
      const access = el("ul", { class: "tile-access", "aria-label": "Controls of " + tile.title });
      stage.appendChild(canvas);
      stage.appendChild(access);
      stage.appendChild(input);
      stage.appendChild(note);
      stage.appendChild(reloadBtn);
      const width = Math.min(1200, Math.max(200, Math.floor((stage.clientWidth || tile.width) - 24)));
      const t = openTile({
        api, canvas, tile: tile.id, width: Math.min(tile.width || 320, width), height: tile.height || 200, tickMs: tile.ticks ? 1000 : 0,
        setTimeout: win.setTimeout.bind(win), clearTimeout: win.clearTimeout.bind(win), devicePixelRatio: win.devicePixelRatio, matchMedia: win.matchMedia ? win.matchMedia.bind(win) : null,
        onClipboard(text) {
          const nav = win.navigator;
          if (nav && nav.clipboard && nav.clipboard.writeText) nav.clipboard.writeText(text).catch(() => { note.textContent = "Copied inside the app only: the browser did not allow its clipboard."; });
        },
        onFollow(f) {
          // only a tile of this page, only a new request (the service repeats it until the other tile has taken it), never the tile that is open
          const to = tiles.find((x) => x.id === f.tile);
          const key = f.tile + "|" + String(f.item || "");
          if (!to || to.id === tile.id || key === lastFollow) return;
          lastFollow = key;
          open(to);
        },
        onOpen(list) {
          // the service already checked the person's policy; the tile named must be one of the page's own tiles, anything else is ignored
          const want = list.find((o) => o && typeof o.app === "string" && tiles.some((t) => t.id === o.app));
          if (want) { const target = tiles.find((t) => t.id === want.app); if (target && target.id !== tile.id) open(target); }
        },
        onFrame(frame) { showAccess(doc, access, accessNodes(frame), (x, y) => { t.send({ type: "pointer_down", x, y, button: 0 }); t.send({ type: "pointer_up", x, y, button: 0 }); }); },
        onState(s, text) {
          note.textContent = s === "live" || s === "starting" ? "" : text;
          reloadBtn.hidden = s !== "stopped";
          off = s !== "live";
          paintClass();
        },
      });
      live = t;
      reloadBtn.addEventListener("click", () => t.reload());

      let down = false, composing = false, acc = 0;
      const at = (e) => toSurface(e.clientX, e.clientY, canvas.getBoundingClientRect(), t.size().w, t.size().h);
      canvas.addEventListener("pointerdown", (e) => {
        input.focus({ preventScroll: true });
        down = true;
        if (canvas.setPointerCapture) { try { canvas.setPointerCapture(e.pointerId); } catch (x) { /* a touch that already ended */ } }
        t.send(Object.assign({ type: "pointer_down", button: Math.min(MOUSE_BUTTONS, e.button | 0) }, at(e)));
        e.preventDefault();
      });
      canvas.addEventListener("pointerup", (e) => {
        if (!down) return;
        down = false;
        t.send(Object.assign({ type: "pointer_up", button: Math.min(MOUSE_BUTTONS, e.button | 0) }, at(e)));
      });
      canvas.addEventListener("pointercancel", () => { down = false; });
      canvas.addEventListener("pointermove", (e) => {
        if (down) t.send(Object.assign({ type: "pointer_move" }, at(e)));
        else if (t.frame()) {
          const over = root.IyakkiTileRender.hitAt(t.frame().ops, at(e).x, at(e).y) !== null;
          if (over !== hot) { hot = over; paintClass(); }
        }
      });
      canvas.addEventListener("wheel", (e) => {
        const w = wheelKeys(acc, e.deltaMode === 1 ? e.deltaY * 40 : e.deltaY);
        acc = w.rest;
        for (const k of w.events) t.send(k);
        if (w.events.length) e.preventDefault();
      }, { passive: false });
      // Ctrl+V (Command+V): the key waits for the browser's paste event so that the text it carries is in the person's slot first
      let heldPaste = null;
      const isPasteKey = (e) => (e.ctrlKey || e.metaKey) && !e.altKey && String(e.key).toLowerCase() === "v";
      const releasePaste = (withText) => {
        if (!heldPaste) return;
        const h = heldPaste; heldPaste = null;
        if (withText !== null) t.setClipboard(withText);
        t.send(h);
      };
      input.addEventListener("paste", (e) => {
        // a picture on the clipboard (F-SDK-9402a): read it on this paste and hand it over as base64
        const items = e.clipboardData && e.clipboardData.items ? Array.from(e.clipboardData.items) : [];
        const img = items.find((it) => it && it.kind === "file" && /^image\/(png|jpeg)$/.test(it.type));
        const file = img && img.getAsFile ? img.getAsFile() : null;
        if (file && typeof FileReader !== "undefined") {
          const fr = new FileReader();
          fr.onload = () => { const m = /^data:[^,]*,(.*)$/.exec(String(fr.result)); if (m) t.setClipboardImage(m[1]); };
          fr.readAsDataURL(file);
        }
        const text = e.clipboardData && e.clipboardData.getData ? e.clipboardData.getData("text/plain") : "";
        if (heldPaste) { e.preventDefault(); releasePaste(text); }
      });
      const keyEvent = (down_) => (e) => {
        if (composing || e.isComposing || e.keyCode === 229) return;
        if (!down_) releasePaste(null); // the paste event never came (blocked): the tile gets the key and its own slot
        const code = keyCode(e.key);
        if (code === null) return;
        if (down_ && isPasteKey(e)) { heldPaste = { type: "key", code, mods: modBits(e), down: true }; return; }
        t.send({ type: "key", code, mods: modBits(e), down: down_ });
        // keys the tile uses are not also page shortcuts (Tab stays with the page so the keyboard can leave the tile)
        if (e.key !== "Tab" && (code < 32 || code >= 0x100)) e.preventDefault();
      };
      input.addEventListener("keydown", keyEvent(true));
      input.addEventListener("keyup", keyEvent(false));
      // Tab is not a typed key: moving the focus to the text box on Tab made Shift+Tab bounce between the two (a keyboard trap)
      canvas.addEventListener("keydown", (e) => { if (e.key !== "Tab") input.focus({ preventScroll: true }); });
      input.addEventListener("compositionstart", () => { composing = true; });
      input.addEventListener("compositionend", (e) => {
        composing = false;
        if (e.data) t.send({ type: "text", text: String(e.data).slice(0, 256) });
        input.value = "";
      });
      input.addEventListener("input", (e) => {
        if (composing || e.isComposing) return;
        if (input.value) t.send({ type: "text", text: input.value.slice(0, 256) });
        input.value = "";
      });
      const onResize = () => {
        const w = Math.min(1200, Math.max(200, Math.floor(stage.clientWidth - 24)));
        if (stage.clientWidth && Math.abs(w - t.size().w) > 4) t.resize(w, t.size().h);
      };
      win.addEventListener("resize", onResize);
      ctx.onLeave(() => { t.stop(); win.removeEventListener("resize", onResize); });
      t.start();
    }

    for (const tile of tiles) {
      tabs.appendChild(el("button", { type: "button", text: tile.title, onclick: () => open(tile) }));
    }
    open(tiles[0]);
    say("");
  }

  const exported = { page, openTile, accessNodes, showAccess, keyCode, modBits, toSurface, wheelKeys, newQueue, retryDelay, themeFor, KEYS };
  if (typeof module !== "undefined" && module.exports) module.exports = exported;
  else (root.IyakkiPages = root.IyakkiPages || []).push(page());
})(typeof window !== "undefined" ? window : globalThis);
