// cdp_window_drive.js CDP_PORT OUTDIR USER PASSWORD DEVNAME [KEY [END_MS]] : drive the page that `iyakki-connect window` opened in a (headless) Chrome through the DevTools
// protocol: add the device (enrol form), sign in, wait for the machine's picture on the canvas, press a key, take screenshots, print one JSON line of facts.
// Used by lean_connect_window_proof.py (F-SDK-1847). Needs node >= 22 (global WebSocket and fetch). Never types anything but the scratch account's values it is given.
const fs = require("fs");
const [port, out, user, pass, devname, key, endMs] = process.argv.slice(2);
// KEY (one printable letter or digit, optional): pressed on the canvas once the picture is there (F-SDK-9969); facts.key_sent. END_MS (optional, with KEY): wait that long for the window
// to say the session ended (the closing message of the page, for example after the UI program was killed in the guest) and record it in facts.ended and facts.ended_text.
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
(async () => {
  let tgt;
  for (let i = 0; i < 60 && !tgt; i++) {
    try { tgt = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((t) => t.type === "page" && /127\.0\.0\.1/.test(t.url)); } catch {}
    if (!tgt) await sleep(500);
  }
  if (!tgt) { console.log(JSON.stringify({ ok: false, why: "no page target on the debugging port" })); process.exit(1); }
  const ws = new WebSocket(tgt.webSocketDebuggerUrl); await new Promise((r) => (ws.onopen = r));
  let id = 0; const pend = new Map();
  ws.onmessage = (m) => { const j = JSON.parse(m.data); if (j.id && pend.has(j.id)) { pend.get(j.id)(j); pend.delete(j.id); } };
  const call = (method, params = {}) => new Promise((r) => { const i = ++id; pend.set(i, r); ws.send(JSON.stringify({ id: i, method, params })); });
  const ev = async (expr) => { const r = await call("Runtime.evaluate", { expression: expr, returnByValue: true, awaitPromise: true }); return r.result && r.result.result ? r.result.result.value : undefined; };
  const shot = async (n) => { const r = await call("Page.captureScreenshot", { format: "png" }); fs.writeFileSync(`${out}/${n}.png`, Buffer.from(r.result.data, "base64")); };
  const facts = { ok: false };
  const until = async (expr, ms) => { const end = Date.now() + ms; while (Date.now() < end) { if (await ev(expr)) return true; await sleep(500); } return false; };
  facts.enrol_form = await until(`!document.getElementById("enrol").hidden`, 30000);
  await shot("window-1-enrol");
  if (facts.enrol_form) {
    await ev(`(()=>{const i=document.getElementById("devname"); i.value=${JSON.stringify(devname)}; document.getElementById("enrol").requestSubmit();})()`);
  }
  facts.signin_form = await until(`!document.getElementById("signin").hidden`, 40000);
  await shot("window-2-signin");
  if (facts.signin_form) {
    await ev(`(()=>{document.getElementById("user").value=${JSON.stringify(user)}; document.getElementById("pass").value=${JSON.stringify(pass)}; document.getElementById("signin").requestSubmit();})()`);
    await sleep(15000);
  }
  await shot("window-3-after-signin");
  facts.status = await ev(`document.getElementById("status") && document.getElementById("status").textContent`);
  facts.problem_visible = await ev(`!!(document.getElementById("problem") && !document.getElementById("problem").hidden)`);
  facts.problem_text = await ev(`document.getElementById("problem") ? document.getElementById("problem").textContent.slice(0,200) : ""`);
  facts.canvas = await ev(`(()=>{const c=document.getElementById("screen"); if(!c||c.hidden) return null; const x=c.getContext("2d"); let n=0,seen=new Set(); try{const d=x.getImageData(0,0,c.width,c.height).data; for(let i=0;i<d.length;i+=4*97){seen.add(d[i]<<16|d[i+1]<<8|d[i+2]); n++;}}catch(e){return {err:String(e)}} return {w:c.width,h:c.height,colours:seen.size,samples:n};})()`);
  if (key && /^[A-Za-z0-9]$/.test(key)) {
    await ev(`document.getElementById("screen").focus(); true`);
    const code = /[0-9]/.test(key) ? `Digit${key}` : `Key${key.toUpperCase()}`;
    await call("Input.dispatchKeyEvent", { type: "keyDown", key, code, text: key });
    await call("Input.dispatchKeyEvent", { type: "keyUp", key, code });
    facts.key_sent = true;
    if (endMs) {
      facts.ended = await until(`!!(document.getElementById("problem") && !document.getElementById("problem").hidden)`, Number(endMs));
      facts.ended_text = await ev(`document.getElementById("ptitle") ? document.getElementById("ptitle").textContent + " | " + document.getElementById("pmsg").textContent.slice(0, 200) : ""`);
      await shot("window-4-ended");
    }
  }
  facts.ok = !!(facts.canvas && facts.canvas.colours > 8);
  fs.writeFileSync(`${out}/window-facts.json`, JSON.stringify(facts, null, 1));
  console.log(JSON.stringify(facts));
  ws.close(); process.exit(facts.ok ? 0 : 1);
})();
