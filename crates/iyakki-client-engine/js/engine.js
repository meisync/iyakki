// The glue between a host (a page, or node in the tests) and the client engine module (iyakki-client-engine.wasm). EXPERIMENTAL.
// Plain WebAssembly calls, no generated bindings: strings go in and out of the module's memory as UTF-8, records come back as JSON lines.
// Nothing here touches the network, the DOM or storage; the page does that and hands messages in.

const enc = new TextEncoder();
const dec = new TextDecoder();

export class IyakkiEngine {
  constructor(instance) {
    this.x = instance.exports;
    this.mem = () => this.x.memory.buffer;
  }

  /** Compile and start the module from its bytes (an ArrayBuffer or a Uint8Array). */
  static async load(bytes) {
    const { instance } = await WebAssembly.instantiate(bytes, {});
    return new IyakkiEngine(instance);
  }

  // text in: write into a fresh buffer, call, wipe the buffer (it may hold a password or a seed), free it
  _with(text, f) {
    const b = enc.encode(text);
    const p = this.x.iy_alloc(b.length);
    new Uint8Array(this.mem(), p, b.length).set(b);
    try { return f(p, b.length); } finally { new Uint8Array(this.mem(), p, b.length).fill(0); this.x.iy_free(p, b.length); }
  }

  _reply(n) { return n > 0 ? dec.decode(new Uint8Array(this.mem(), this.x.iy_reply_ptr(), n)) : ""; }

  /** cfg: { token, public, name, device, client }. Returns false when the public key is not 64 hex digits. */
  init(cfg) { return this._with(JSON.stringify(cfg), (p, n) => this.x.iy_init(p, n)) === 1; }

  /** One command object, for example { c: "pointer", kind: "down", x: 1, y: 2 }. Returns the parsed reply, true when there is none, false when refused. */
  cmd(o) {
    const n = this._with(JSON.stringify(o), (p, l) => this.x.iy_cmd(p, l));
    if (n < 0) return false;
    return n === 0 ? true : JSON.parse(this._reply(n));
  }

  onText(s) { this._with(s, (p, n) => this.x.iy_on_text(p, n)); }

  onBinary(buf) {
    const u = buf instanceof Uint8Array ? buf : new Uint8Array(buf);
    const p = this.x.iy_alloc(u.length);
    new Uint8Array(this.mem(), p, u.length).set(u);
    try { this.x.iy_on_binary(p, u.length); } finally { this.x.iy_free(p, u.length); }
  }

  /** The records the engine wants acted on, in order: { k: "send", text } and so on. */
  drain() {
    const out = [];
    for (let n = this.x.iy_next_out(); n > 0; n = this.x.iy_next_out()) out.push(JSON.parse(this._reply(n)));
    return out;
  }

  /** The picture as { data: Uint8ClampedArray (a view of the module's memory: draw it before the next call), w, h, version }. */
  framebuffer() {
    const w = this.x.iy_fb_w(), h = this.x.iy_fb_h();
    if (!w || !h) return null;
    return { data: new Uint8ClampedArray(this.mem(), this.x.iy_fb_ptr(), w * h * 4), w, h, version: this.x.iy_fb_version() };
  }

  // ---- the UI SDK's display list (F-SDK-22): draw a list, find the action at a place, make an input line ----

  /**
   * Read a display list (text) and draw its shapes at `scale` pixels per unit. Returns { w, h, version, lw, lh, scale, a11y, texts }:
   * the picture size, the accessibility tree (name, role, action, place in pixels) and the text runs the page draws with its own fonts
   * (the module has none). Returns { error } when the list is refused (newer, unknown operation, damaged); the old picture stays.
   */
  uiLoad(text, scale = 1) {
    const n = this._with(JSON.stringify({ c: "ui_load", text, scale }), (p, l) => this.x.iy_cmd(p, l));
    const r = JSON.parse(this._reply(Math.abs(n)));
    return n < 0 ? { error: r.error || "refused" } : r;
  }

  /** Draw the list again after glyphs were handed in; the same reply as uiLoad. */
  uiRedraw() {
    const n = this._with(JSON.stringify({ c: "ui_redraw" }), (p, l) => this.x.iy_cmd(p, l));
    const r = JSON.parse(this._reply(Math.abs(n)));
    return n < 0 ? { error: r.error || "refused" } : r;
  }

  /**
   * The text of the module's own pictures (F-SDK-28): the module has no fonts, so the page draws the glyphs it lacks, once each, with its
   * own fonts and hands them in as alpha bitmaps; the module then composes every run whose glyphs it has. `fonts` is { sans, mono } (CSS
   * font families). Returns the last reply (uiRedraw's) or null when nothing was missing; `r.texts` holds the runs still left to the page.
   * `canvasFor(w, h)` makes a 2D canvas (an OffscreenCanvas by default).
   */
  uiGlyphs(fonts = { sans: "system-ui, sans-serif", mono: "ui-monospace, monospace" }, canvasFor = (w, h) => new OffscreenCanvas(w, h)) {
    let last = null;
    for (let round = 0; round < 4; round++) {
      const need = this.cmd({ c: "ui_needs" });
      if (!need || !need.glyphs || !need.glyphs.length) break;
      for (const g of need.glyphs) {
        const pad = Math.ceil(g.size * 0.35);
        const font = (g.style === "bold" ? "bold " : g.style === "italic" ? "italic " : "") + g.size + "px " + (g.style === "mono" ? fonts.mono : fonts.sans);
        const probe = canvasFor(8, 8).getContext("2d");
        probe.font = font;
        const adv = probe.measureText(g.ch).width;
        const w = Math.max(1, Math.min(512, Math.ceil(adv) + 2 * pad)), h = Math.max(1, Math.min(512, Math.ceil(g.size * 1.4) + 2 * pad));
        const c = canvasFor(w, h), x = c.getContext("2d", { willReadFrequently: true });
        x.font = font; x.fillStyle = "#fff";
        // the same place the page draws a run: the baseline at 0.8 of the size under the run's top
        x.fillText(g.ch, pad, pad + g.size * 0.8);
        const px = x.getImageData(0, 0, w, h).data, a = new Uint8Array(w * h);
        for (let i = 0; i < a.length; i++) a[i] = px[i * 4 + 3];
        this.cmd({ c: "ui_glyph", ch: g.ch, size: g.size, style: g.style, adv, w, h, ox: -pad, oy: -pad, alpha: hex(a) });
      }
      last = this.uiRedraw();
      if (last.error) break;
    }
    return last;
  }

  /** The action of the hit region at a place in pixels, or null. Returns { action, line } with the SDK's `action N` line. */
  uiHit(x, y) { return this.cmd({ c: "ui_hit", x, y }); }

  /** An input line for the SDK's session (`ptr ...`, `key ...`, `text ...`, `action N`, `wheel N`, `resize W H`, `tick T`), or null when refused. */
  uiLine(o) { const r = this.cmd({ c: "ui_line", ...o }); return r ? r.line : null; }

  /** The display-list picture, like framebuffer(): { data, w, h, version }. */
  uiFramebuffer() {
    const w = this.x.iy_ui_fb_w(), h = this.x.iy_ui_fb_h();
    if (!w || !h) return null;
    return { data: new Uint8ClampedArray(this.mem(), this.x.iy_ui_fb_ptr(), w * h * 4), w, h, version: this.x.iy_ui_fb_version() };
  }

  /** The public key (hex) of a 32-byte seed (hex): the fallback key of a browser without Ed25519 in WebCrypto. */
  publicFromSeed(seedHex) { const r = this.cmd({ c: "public_from_seed", seed: seedHex }); return r ? r.public : null; }
}

export const hex = (u8) => [...u8].map((b) => b.toString(16).padStart(2, "0")).join("");
export const unhex = (s) => Uint8Array.from(s.match(/../g) || [], (h) => parseInt(h, 16));
export const randomHex = (n) => hex(crypto.getRandomValues(new Uint8Array(n)));

// How big the picture is drawn in a window of vw x vh for a machine screen of sw x sh. "whole" shows all of it (letter-boxed). "fill" (for a
// phone held upright, where the whole picture is small) scales the picture to the window's height and lets the person pan sideways; it is
// never smaller than "whole". Returns whole pixels.
export function fitSize(vw, vh, sw, sh, mode) {
  if (!(vw > 0 && vh > 0 && sw > 0 && sh > 0)) return [0, 0];
  const whole = Math.min(vw / sw, vh / sh), fill = Math.max(whole, vh / sh);
  const f = mode === "fill" ? fill : whole;
  return [Math.floor(sw * f), Math.floor(sh * f)];
}

// The picture starts "whole": fitted to the width of an upright phone and to the height of a page held sideways. "Fill height" is the person's
// toggle (it needs panning sideways), so it is never the default.
export function defaultFitMode(vw, vh, sw, sh) {
  void vw; void vh; void sw; void sh;
  return "whole";
}

const clampN = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
export const MAX_ZOOM = 8;

/**
 * Where the machine's picture goes on the client page under the menu bar (pure arithmetic, tested in node). The page is vw by vh CSS pixels,
 * the bar takes barH at the top (0 when the bar is hidden), the picture fits the area below it (`mode` as for fitSize), is scaled by `zoom`
 * (1 to 8: a phone reads a 1920 pixel screen at its own pixels from about 5) and panned by tx, ty (0 or negative, relative to the top-left of the area, clamped so the picture always covers the area when it
 * is bigger). A narrow page (up to 820) anchors the picture right under the bar; a wide one centres it. Returns the unzoomed size `w`, `h`,
 * the shown rectangle `rect` ({ left, top, width, height } in page pixels) and the clamped pan `tx`, `ty`.
 */
export function pictureLayout({ vw, vh, barH = 0, sw, sh, mode = "whole", zoom = 1, tx = 0, ty = 0 }) {
  const ah = Math.max(0, vh - barH), [w, h] = fitSize(vw, ah, sw, sh, mode), z = clampN(zoom || 1, 1, MAX_ZOOM);
  const zw = w * z, zh = h * z;
  const left = zw <= vw ? (vw - zw) / 2 : clampN(tx, vw - zw, 0);
  const rel = zh <= ah ? (vw <= 820 ? 0 : (ah - zh) / 2) : clampN(ty, ah - zh, 0);
  return { w, h, zoom: z, tx: zw > vw ? left : 0, ty: zh > ah ? rel : 0, rect: { left, top: barH + rel, width: zw, height: zh } };
}

/** A point of the page (clientX, clientY) as a point of the machine's screen (sw by sh), by the shown rectangle: the same arithmetic as the
 *  engine's "map" command. `strict` gives null for a point outside the picture (on the bar, say) instead of the nearest edge. */
export function pictureToScreen(layout, px, py, sw, sh, strict = false) {
  const r = layout.rect;
  if (!(r.width > 0 && r.height > 0)) return null;
  const fx = (px - r.left) / r.width, fy = (py - r.top) / r.height;
  if (strict && (fx < 0 || fx > 1 || fy < 0 || fy > 1)) return null;
  return [Math.round(clampN(fx, 0, 1) * sw), Math.round(clampN(fy, 0, 1) * sh)];
}

/** How tall the bar is: `need` is the width all the buttons want in one row, `rowH` the height of one row (it grows with the text size).
 *  The buttons wrap; the bar never takes more than 45 percent of the page and scrolls inside itself beyond that. */
export function barRows({ vw, vh, need, gap = 4, rowH = 44 }) {
  const rows = Math.max(1, Math.ceil(need / Math.max(1, vw))), full = rows * rowH + (rows - 1) * gap, cap = Math.floor(vh * 0.45);
  return { rows, height: Math.min(full, cap), scrolls: full > cap };
}

/** The side of an icon button: 44 px (a finger), growing with the person's text size but never past 55 px, so the one-row bar stays one row. */
export function iconBarSize(textScale = 1) {
  return Math.round(44 * clampN(textScale || 1, 1, 1.25));
}
/** The width the icon bar wants in one row: `buttons` of `size`, the badge dot, the gaps and the side padding. With `labels` (a wide window) each button
 *  also carries its text, about 76 px wide. Tested with `barRows`. */
export function iconBarNeed({ buttons, size = 44, gap = 2, pad = 12, dot = 12, labels = false }) {
  const each = size + (labels ? 76 : 0);
  return pad + dot + buttons * each + buttons * gap;
}

/** Join the rectangle one message changed (`b`: { x, y, w, h } in picture pixels, or null when the message names none) to the one waiting to be
 *  drawn (`a`, or null for none waiting). No rectangle means "all": the answer is the whole picture of `w` by `h`. */
export function unionRect(a, b, w, h) {
  if (!b || !(b.w > 0 && b.h > 0)) return { x: 0, y: 0, w, h };
  if (!a) return { x: b.x, y: b.y, w: b.w, h: b.h };
  const x0 = Math.min(a.x, b.x), y0 = Math.min(a.y, b.y), x1 = Math.max(a.x + a.w, b.x + b.w), y1 = Math.max(a.y + a.h, b.y + b.h);
  return { x: x0, y: y0, w: x1 - x0, h: y1 - y0 };
}

/** The rectangle cut to a picture of `w` by `h`. `null` (nothing waiting, or nothing of it inside) means "draw the whole picture", which is
 *  always safe. */
export function clipRect(r, w, h) {
  if (!r) return null;
  const x0 = Math.max(0, r.x), y0 = Math.max(0, r.y), x1 = Math.min(w, r.x + r.w), y1 = Math.min(h, r.y + r.h);
  return x1 > x0 && y1 > y0 ? { x: x0, y: y0, w: x1 - x0, h: y1 - y0 } : null;
}

/** The pan that keeps the point of the page (px, py) where it is while the zoom goes to `zoom` (a pinch, a double tap). `layout` is the
 *  current pictureLayout, `barH` the height of the bar over the picture. Returns { zoom, tx, ty } for the next pictureLayout. */
export function zoomAt(layout, px, py, zoom, barH = 0) {
  const z1 = clampN(zoom || 1, 1, MAX_ZOOM), z0 = layout.zoom || 1, r = layout.rect;
  const u = (px - r.left) / z0, v = (py - r.top) / z0;
  return { zoom: z1, tx: px - u * z1, ty: py - barH - v * z1 };
}
