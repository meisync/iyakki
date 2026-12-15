// The clipboard list of the IYAKKI client page (EXPERIMENTAL, F-MOB-10): the computer's five most recent copies next to this device's own clipboard,
// pick one on either side and send it across, and an optional "keep in sync" switch that is OFF until the person turns it on.
// Hand-written, no libraries, no DOM of its own beyond the elements it is given, so a node test drives it with fakes.
//
// Rules (docs/development/MOBILE-CLIENT-PLAN.md section 7): nothing is sent without a press, except while the switch is on (and then only while the page is
// in front: a phone lets an app read its clipboard only then); the computer asks its person once at the first use; text only, up to 64 KB; the control
// messages are JSON texts (`clip_list`, `clip_offer`, `clip_get`, `clip_set`) that this module sends itself, the computer answers with `clip_*` texts.

export const MAX_TEXT = 64 * 1024;
export const POLL_MS = 3000;
export const CONSENT = "Keep in sync copies what you copy on this phone to the computer's clipboard list and puts what is copied on the computer on this phone, every few seconds while this page is open and in front. Anything you copy, a password too, can travel. The computer asked its person once; you can turn this off at any time. Text only.";
const WORDS = {
  not_granted: "This device is not allowed to use the clipboard list. Turn it on in the computer's Settings, Remote access, or ask the assistant (mobile_clipboard_set).",
  revoked: "The computer took the clipboard switch away from this device.",
  card_declined: "The person at the computer said no.",
  no_card: "Nobody at the computer can be asked, so nothing was sent. Try again when someone is at the screen.",
  capability_missing: "This computer is too old for the clipboard list. Update it.",
  unsupported: "This computer does not serve the clipboard list.",
  role_denied: "Your sign-in is not allowed to use the clipboard list.",
  too_big: "That text is too big (the most is 64 KB).",
  empty: "There is nothing to send: the clipboard is empty.",
  not_text: "That is not plain text, so it is not sent.",
  not_found: "That item is not in the computer's list any more. Refresh the list.",
  bad_request: "The computer did not understand the request.",
};
export const sentence = (m) => WORDS[m && m.code] || ("The computer refused: " + ((m && (m.message || m.code)) || "unknown reason"));
const bytesOf = (t) => new TextEncoder().encode(t).length;

/** `send(obj)` sends a JSON text; `readPhone()` and `writePhone(text)` reach this device's clipboard (they may throw or return nothing); `store` keeps the switch. */
export function createClipSync({ send, toast = () => {}, readPhone = async () => "", writePhone = async () => {}, store = null, doc = globalThis.document, ui = null, timer = null }) {
  const st = { caps: [], items: [], phone: "", sync: false, state: "", handled: null, lastSent: null, lastApplied: null, listed: false, ticking: false };
  const has = () => st.caps.includes("clipboard.sync");
  const say = (t) => { st.state = t; if (ui && ui.state) ui.state.textContent = t; };
  const clock = timer || { set: (f, ms) => globalThis.setInterval(f, ms), clear: (h) => globalThis.clearInterval(h) };
  let handle = null;
  try { st.sync = !!(store && store.get() === "1"); } catch { st.sync = false; }

  function render() {
    if (!ui) return;
    ui.row.hidden = !has();
    if (!has()) return;
    if (ui.sync) ui.sync.checked = st.sync;
    if (ui.consent) ui.consent.textContent = CONSENT;
    if (ui.phone) ui.phone.textContent = st.phone ? (st.phone.length > 160 ? st.phone.slice(0, 160) + "..." : st.phone) : "Nothing read yet from this device's clipboard.";
    if (ui.phoneBtns) ui.phoneBtns.hidden = !st.phone;
    ui.list.textContent = "";
    if (st.listed && !st.items.length) { const li = doc.createElement("li"); li.textContent = "The computer's list is empty: nothing was copied there lately."; ui.list.appendChild(li); }
    for (const it of st.items) {
      const li = doc.createElement("li");
      const t = doc.createElement("span"); t.textContent = it.preview + " (" + it.bytes + " bytes, from the " + it.from + ")";
      const take = doc.createElement("button"); take.type = "button"; take.textContent = "Copy to this device"; take.onclick = () => take_(it.id);
      const use = doc.createElement("button"); use.type = "button"; use.textContent = "Use on the computer"; use.onclick = () => setOnComputer(it.id);
      li.append(t, take, use); ui.list.appendChild(li);
    }
  }

  function setCaps(c) { st.caps = c || []; if (has() && st.sync) start(); render(); }
  function refresh() { if (!has()) return false; send({ t: "clip_list" }); return true; }

  /** Read this device's clipboard (a press). */
  async function readNow() {
    let t = "";
    try { t = (await readPhone()) || ""; } catch { say("This device would not let the page read its clipboard. Paste the text into the box below and send it from there."); if (ui && ui.paste) ui.paste.hidden = false; return ""; }
    if (!t) say("This device's clipboard has no text."); else say("");
    st.phone = t; render();
    return t;
  }

  /** Send a text of this device to the computer (`set`: and make it the computer's clipboard too). Returns false when it did not go. */
  function offer(text, set = false) {
    if (!has()) return false;
    if (!text) { say(sentence({ code: "empty" })); return false; }
    if (bytesOf(text) > MAX_TEXT) { say(sentence({ code: "too_big" })); return false; }
    st.lastSent = text;
    say("Sending to the computer (the first time, its person is asked on its screen)");
    send({ t: "clip_offer", text, set: !!set });
    return true;
  }

  function take_(id) { if (!has()) return false; say("Asking the computer for the text"); send({ t: "clip_get", id }); return true; }
  function setOnComputer(id) { if (!has()) return false; say("Asking the computer to use it"); send({ t: "clip_set", id }); return true; }

  function setSync(on) {
    st.sync = !!on;
    try { store && store.set(on ? "1" : "0"); } catch { /* the switch is then only for this visit */ }
    if (on && has()) start(); else stop();
    say(on ? "Keeping in sync while this page is in front." : "Not keeping in sync.");
    render();
  }

  function start() { if (handle === null) { handle = clock.set(() => tick(), POLL_MS); tick(); } }
  function stop() { if (handle !== null) { clock.clear(handle); handle = null; } }

  /** One round of keeping in sync: this device's clipboard to the computer when it changed, then ask for the computer's list. */
  async function tick() {
    if (!has() || !st.sync || st.ticking) return;
    if (doc && doc.visibilityState && doc.visibilityState !== "visible") return;
    st.ticking = true;
    try {
      let t = "";
      try { t = (await readPhone()) || ""; } catch { /* a phone may refuse when the page is not focused: just the other way then */ }
      if (t && t !== st.lastSent && t !== st.lastApplied && bytesOf(t) <= MAX_TEXT) { st.phone = t; offer(t, true); }
      refresh();
    } finally { st.ticking = false; }
  }

  /** The newest item of the computer was not seen on this device yet: put it on the device (only while syncing). */
  async function applyNewest() {
    const it = st.items[0];
    if (!st.sync || !it || it.id === st.handled) return;
    st.handled = it.id;
    if (it.from === "phone") return; // it came from this side
    take_(it.id);
  }

  /** A `clip_*` text of the computer (already parsed). Returns true when it was one. */
  function onMessage(m) {
    if (!m || typeof m.t !== "string" || !m.t.startsWith("clip_")) return false;
    switch (m.t) {
      case "clip_items": st.items = m.items || []; st.listed = true; if (!st.sync) say(""); render(); applyNewest(); break;
      case "clip_item": {
        const text = m.text || "";
        st.lastApplied = text;
        Promise.resolve().then(() => writePhone(text)).then(() => { say("Copied to this device's clipboard."); toast("Copied to this device's clipboard."); }, () => { say("This device would not let the page write its clipboard. Select and copy the text below."); if (ui && ui.shown) { ui.shown.hidden = false; ui.shown.value = text; } });
        break;
      }
      case "clip_ok": say(m.what === "set" ? "The computer uses it now." : m.what === "offered_set" ? "Sent, and the computer uses it now." : "Sent to the computer's list."); refresh(); break;
      case "clip_err": say(sentence(m)); toast(sentence(m), 7000); break;
      default: break;
    }
    return true;
  }

  function reset() { stop(); st.items = []; st.listed = false; st.handled = null; }

  if (ui) {
    if (ui.read) ui.read.addEventListener("click", () => readNow());
    if (ui.refresh) ui.refresh.addEventListener("click", () => refresh());
    if (ui.send) ui.send.addEventListener("click", () => offer(st.phone, false));
    if (ui.sendSet) ui.sendSet.addEventListener("click", () => offer(st.phone, true));
    if (ui.sync) ui.sync.addEventListener("change", () => setSync(ui.sync.checked));
    // a device that will not let the page read its clipboard: the person pastes into the box and sends from there
    if (ui.paste) ui.paste.addEventListener("input", () => { st.phone = ui.paste.value; render(); });
  }

  return { state: st, setCaps, refresh, readNow, offer, take: take_, setOnComputer, setSync, onMessage, tick, reset, render };
}
