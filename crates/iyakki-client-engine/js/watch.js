// The phone's background watcher (EXPERIMENTAL, F-MOB-122, F-MOB-123): the page the phone app's notification service keeps open, hidden, for each
// computer the person switched "Watching" on for. It signs in by the resume ticket (D-CONN-1; never a password), asks the computer `mobile.watch on
// quiet` (no picture is sent to it), and hands what the computer pushes (`port_event`: a summary of the agents that wait for the person) to the app
// through the narrow interface `IyakkiWatch`, which raises the Android notification. Hand-written, no libraries, no DOM, so a node test drives it.
//
// Rules (docs/development/MOBILE-CLIENT-PLAN.md section 17): the notification carries workspace and title only, never a conversation line; Reply is an
// `agents.tell` (the computer checks the device's work.answer scope) and never an approval; Snooze is the inbox's own `set_prefs`; nothing here is a
// permission (the computer checks every call); nothing of a call or an answer is logged.

export const MAX_REPLY = 2000;
export const SNOOZE_SECONDS = 3600;
const WORDS = {
  off: "The Mobile view is not switched on for this phone on the computer, so it cannot watch. Switch it on in the computer's Settings, Remote access, or ask the assistant (mobile_view).",
  scope: "This phone may not read your work on this computer.",
  capability_missing: "This computer is too old to tell this phone when an agent waits. Update it.",
  unknown: "This computer is too old to tell this phone when an agent waits. Update it.",
};
export const sentence = (code, message) => WORDS[code] || ("The computer refused: " + (message || code || "unknown reason"));
const esc = (s) => String(s).replace(/\\/g, "\\\\").replace(/\t/g, "\\t").replace(/\n/g, "\\n");
const unesc = (s) => s.replace(/\\(.)/g, (_, c) => (c === "t" ? "\t" : c === "n" ? "\n" : c));

/** Read a `mobile.waiting` answer text into the small object the app takes: `{ now, count, items: [{ id, ws, title, kind }] }`, or null. */
export function readWaiting(text) {
  const lines = String(text || "").split("\n");
  if (!/^ok \d+ mobile\.waiting$/.test(lines[0] || "")) return null;
  const head = (lines[1] || "").split("\t");
  const items = lines.slice(2, 22).map((l) => l.split("\t").map(unesc)).filter((c) => c[0]).map((c) => ({ id: c[0], ws: c[1] || "", title: c[2] || "", kind: c[3] || "question" }));
  return { now: Number(head[1]) || 0, count: Number(head[2]) || 0, items };
}

/** Read a `mobile.work_digest` answer (F-MOB-14): one row of counts (running, queued, waiting, blocked, failed, cost in cents, kill switch), then the kept
 *  workspaces' names. Counts and names only. Null for any other answer, a refusal or a row that is not numbers. */
export function readDigest(text) {
  const lines = String(text || "").split("\n");
  if (!/^ok \d+ mobile\.work_digest$/.test(lines[0] || "")) return null;
  const c = (lines[1] || "").split("\t");
  const n = (i) => Math.max(0, Math.floor(Number(c[i]) || 0));
  if (c.length < 7) return null;
  return { running: n(0), queued: n(1), waiting: n(2), blocked: n(3), failed: n(4), cents: n(5), killed: c[6] === "1", kept: lines.slice(2, 22).map((l) => unesc(l.split("\t")[0])).filter(Boolean) };
}

/** The one line a paired computer gets on the phone's home screen, worded like the core's `home_digest_line` (iyakki-mobile-apps wire.rs). */
export function digestLine(name, d) {
  const who = Array.from(String(name || "")).map((ch) => (ch.charCodeAt(0) < 32 || ch.charCodeAt(0) === 127 ? " " : ch)).slice(0, 40).join("");
  if (d.killed) return `${who}: the kill switch is on, nothing runs`;
  const parts = [[d.waiting, "waiting for you"], [d.blocked, "blocked"], [d.running, "running"], [d.queued, "queued"], [d.failed, "failed"]].filter(([k]) => k > 0).map(([k, w]) => `${k} ${w}`);
  return parts.length ? `${who}: ${parts.join(", ")}` : `${who}: nothing in the background`;
}

/** What the app takes (plain lines, no JSON: the Java side reads it with a few lines): `NOW<TAB>COUNT`, then one agent a line `ID<TAB>WORKSPACE<TAB>TITLE<TAB>KIND`,
 *  a tab, a line break and a backslash inside a value written `\\t`, `\\n` and `\\\\`. */
export function writeWaiting(w) {
  return [`${w.now}\t${w.count}`, ...w.items.map((i) => [i.id, i.ws, i.title, i.kind].map(esc).join("\t"))].join("\n");
}

/** `bridge` is the app's `IyakkiWatch` (state, waiting, said); `send(obj)` sends one JSON message on the session and says whether it went. */
export function createWatch({ bridge, send }) {
  const st = { caps: [], next: 0, pending: new Map(), wid: 0, on: false, prefs: null };
  const tell = (kind, text) => { try { bridge.state(kind, text || ""); } catch { /* the app is gone */ } };
  const post = (name, args, then) => {
    const id = ++st.next;
    if (then) st.pending.set(id, then);
    send({ t: "port_call", line: `call ${id} ${name}` + args.map((a) => "\t" + esc(a)).join("") });
    return id;
  };

  return {
    setCaps(c) { st.caps = c || []; if (!st.caps.includes("port.calls")) tell("unsupported", sentence("capability_missing")); },
    has: () => st.caps.includes("port.calls"),
    /** The session is signed in: ask to be told. Quiet: no picture stream for a session nobody looks at. */
    onLive() {
      if (!st.caps.includes("port.calls")) return false;
      st.wid = post("mobile.watch", ["on", "quiet"]);
      return true;
    },
    /** The sign-in step wants a password and no ticket could answer it: the app shows "Sign in again". */
    signInNeeded(why) { st.on = false; tell("signin", why || ""); },
    problem(title) { st.on = false; tell("problem", title || ""); },
    ended(reason) { st.on = false; tell("ended", reason || ""); },
    /** A message of the computer. True when it was a port message (it is not for any other part of the page). */
    onMessage(m) {
      if (!m || typeof m.t !== "string" || !m.t.startsWith("port_")) return false;
      if (m.t === "port_event" && typeof m.text === "string") {
        const w = readWaiting(m.text);
        if (w) { try { bridge.waiting(writeWaiting(w)); } catch { /* the app is gone */ } }
      } else if (m.t === "port_answer" && typeof m.text === "string") {
        const r = /^(ok|no) (\d+) (\S+)(?: (\S+))?\t?(.*)$/s.exec(m.text.split("\n")[0] + "\n");
        const id = r ? Number(r[2]) : 0;
        if (id === st.wid && r) {
          st.on = r[1] === "ok";
          tell(st.on ? "watching" : "refused", st.on ? "" : sentence(r[4], unesc(r[5].trim())));
        }
        const then = st.pending.get(id);
        if (then) { st.pending.delete(id); then(m.text); }
      } else if (m.t === "port_err") {
        st.on = false;
        tell(m.code === "off" ? "off" : "refused", sentence(m.code, m.message));
      }
      return true;
    },
    /** The home screen's line for this computer (F-MOB-14): one `mobile.work_digest` call; `done(line, error)` gets the line or, for a refusal, the words. */
    digest(name, done) {
      if (!st.caps.includes("port.calls")) return false;
      post("mobile.work_digest", [], (a) => {
        const d = readDigest(a);
        if (d) return done(digestLine(name, d), "");
        const r = /^(?:ok|no) \d+ \S+(?: (\S+))?\t?(.*)$/s.exec(String(a).split("\n")[0] + "\n");
        done("", sentence(r && r[1], r ? unesc(r[2].trim()) : ""));
      });
      return true;
    },
    /** Reply to an agent's question from the notification: one `agents.tell` (the computer needs work.answer for this phone). Never an approval. */
    reply(id, text) {
      const t = String(text || "").trim().slice(0, MAX_REPLY);
      if (!/^[A-Za-z0-9_-]{1,64}$/.test(String(id)) || !t) return false;
      post("agents.tell", [id, t], (a) => { try { bridge.said(/^ok /.test(a) ? "Sent." : "The computer did not take the reply."); } catch { /* gone */ } });
      return true;
    },
    /** Snooze one agent for an hour from the notification: read the inbox's own keeping, add the run until the core's clock plus the hour, write it back. */
    snooze(id, now) {
      if (!/^[A-Za-z0-9_-]{1,64}$/.test(String(id))) return false;
      post("agents.prefs", [], (a) => {
        const rows = a.split("\n").slice(1);
        const cells = (i) => (rows[i] || "").split("\t").filter(Boolean);
        const until = Math.floor(Number(now) || 0) + SNOOZE_SECONDS;
        const snoozed = cells(1).filter((s) => !s.startsWith(id + "=")).concat(`${id}=${until}`).slice(-50);
        post("agents.set_prefs", [cells(0).join("\t"), snoozed.join("\t"), cells(2).join("\t")], (b) => { try { bridge.said(/^ok /.test(b) ? "Snoozed for an hour." : "The computer did not take that."); } catch { /* gone */ } });
      });
      return true;
    },
    get watching() { return st.on; },
  };
}
