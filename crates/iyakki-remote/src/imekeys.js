// The on-screen keyboard of a phone, as a pure function of the events of the hidden typing box: events in, a list of actions out
// ({ k: "text", s } types characters; { k: "key", key, ctrl, alt, shift } presses a named key). No page, no DOM: tests replay recorded
// event sequences (tests/imekeys_js.test.mjs). Shared by the computer's own remote page and the client page.
const ImeKeys = (function () {
  function create() {
    // sent: what the current composition has already typed on the computer; echo: a key sent from keydown whose input event may follow
    let sent = "", composing = false, echo = null, echoAt = -1e9;
    const ECHO_MS = 80;
    const NAMED = { Enter: 1, Backspace: 1, Delete: 1 };
    // the composed word grows ("a", "ab", "abc") or is replaced (auto-correct): type only what changed
    function compose(data) {
      const out = [];
      let c = 0;
      while (c < sent.length && c < data.length && sent[c] === data[c]) c++;
      for (let i = sent.length - c; i > 0; i--) out.push({ k: "key", key: "Backspace" });
      if (data.length > c) out.push({ k: "text", s: data.slice(c) });
      sent = data;
      return out;
    }
    function fresh(ev) { return echo !== null && ((ev.t === undefined) || (ev.t - echoAt >= 0 && ev.t - echoAt < ECHO_MS)); }
    // how many characters have been typed since the last Enter (a person can check it before pressing Enter at a sign-in screen)
    let n = 0;
    const count = (r) => { for (const a of r.actions) { if (a.k === "text") n += [...a.s].length; else if (a.key === "Backspace") n = Math.max(0, n - 1); else if (a.key === "Enter") n = 0; } return r; };
    const raw = {
      keydown(ev) {
        // a letter or a space arrives as input; a key the IME handles reports 229 / Unidentified / Process
        const k = ev.key;
        if (ev.keyCode === 229 || k === "Unidentified" || k === "Process" || k === "Dead" || k === "Control" || k === "Shift" || k === "Alt" || k === "Meta") return { cancel: false, actions: [] };
        if (k.length > 1) {
          echo = NAMED[k] ? k : null; echoAt = ev.t === undefined ? 0 : ev.t;
          if (k === "Enter") sent = "";
          return { cancel: true, actions: [{ k: "key", key: k, ctrl: !!ev.ctrlKey, alt: !!ev.altKey, shift: !!ev.shiftKey }] };
        }
        if (ev.ctrlKey || ev.altKey || ev.metaKey) return { cancel: true, actions: [{ k: "key", key: k, ctrl: !!(ev.ctrlKey || ev.metaKey), alt: !!ev.altKey, shift: !!ev.shiftKey }] };
        return { cancel: false, actions: [] };
      },
      beforeinput(ev) {
        const t = ev.inputType, none = { cancel: true, actions: [] };
        if (t === "insertCompositionText") return { cancel: true, actions: compose(ev.data || "") };
        if (t === "deleteCompositionText") return { cancel: true, actions: compose("") };
        if (t === "insertText" || t === "insertFromComposition" || t === "insertReplacementText") {
          // a commit repeats the word the composition already typed: nothing more to type for it
          const s = ev.data || "";
          if (sent !== "" ) { const a = compose(s); sent = ""; return { cancel: true, actions: a }; }
          return { cancel: true, actions: s ? [{ k: "text", s }] : [] };
        }
        const name = t === "insertLineBreak" || t === "insertParagraph" ? "Enter" : t === "deleteContentBackward" ? "Backspace" : t === "deleteContentForward" ? "Delete" : "";
        if (!name) return none;
        if (echo === name && fresh(ev)) { echo = null; return none; } // the keydown already sent this key
        echo = null;
        if (name === "Backspace" && sent !== "") { sent = sent.slice(0, -1); }
        if (name === "Enter") sent = "";
        return { cancel: true, actions: [{ k: "key", key: name }] };
      },
      compositionstart() { composing = true; sent = ""; },
      compositionend() { composing = false; sent = ""; },
    };
    return {
      keydown: (ev) => count(raw.keydown(ev)), beforeinput: (ev) => count(raw.beforeinput(ev)),
      compositionstart: () => raw.compositionstart(), compositionend: () => raw.compositionend(), typed: () => n,
    };
  }
  return { create };
})();
if (typeof module !== "undefined" && module.exports) module.exports = ImeKeys;
