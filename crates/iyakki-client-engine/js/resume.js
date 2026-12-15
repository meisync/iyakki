// "Keep this phone signed in" on the client page (D-CONN-1, EXPERIMENTAL). Hand-written, no libraries, no DOM of its own: a node test drives it with fakes.
//
// What is kept: a RESUME TICKET (64 hex digits the computer made), never the password. It is kept next to the device key, in this origin's storage (the
// phone app's web view keeps it in the app's private storage, one origin per computer), through `keys.loadTicket / saveTicket / forgetTicket`. The window
// program's keys module has none of those: there the box is not shown and nothing is kept. A ticket alone opens nothing: the computer looks it up by the
// device whose key was just proven on the connection, every use makes a new one, and it ends with the device, a sign-out, a password change or time.
//
// The page asks nothing of the person but a checkbox that is OFF until ticked. The ticket secret is never put in a URL, a toast, a status line or a log.

export const WORDS = {
  ticket_unknown: "This phone is not kept signed in any more. Sign in with your password.",
  ticket_expired: "Staying signed in ran out. Sign in with your password.",
  ticket_changed: "Your password changed, so this phone was signed out. Sign in with your password.",
  ticket_replayed: "That sign-in key was used twice, so it was cancelled to be safe. Sign in with your password.",
  ticket_off: "The administrator of this computer turned off staying signed in. Sign in with your password.",
  vault_locked: "The vault on this computer is locked. Sign in with your password to open it.",
  not_by_password: "To keep this phone signed in, sign in with your password this time.",
  unsupported: "This computer is too old to keep a phone signed in. Update it.",
  failed: "This computer could not keep this phone signed in. Sign in with your password next time.",
};
/// What the person is told when a session was opened without the password.
export const VAULT_LOCKED = "Signed in without your password. Your vault stays locked and some things (the passwords and keys in it, and anything that asks for the password again) will not open until you sign in on the computer with your password. This session cannot answer approval cards: answer them on the computer.";
const ENDS = new Set(["ticket_unknown", "ticket_expired", "ticket_changed", "ticket_replayed", "ticket_off"]);
/// The chip beside the toolbar: two words; the long explanation is only its tooltip. Tapping it opens the one small prompt (D no auto sign-in: only a typed password opens the vault).
export const VAULT_CHIP = "Vault locked";
export const VAULT_UNLOCK_WORDS = { wrong_password: "Wrong password", throttled: "Too many tries. Wait a minute.", unsupported: "This computer is too old to unlock from here. Unlock it on the computer.", failed: "The vault did not open. Try on the computer.", vault_locked: "The vault on this computer is locked. Sign in with your password to open it." };
export const sentence = (m) => WORDS[m && m.code] || ("The computer refused: " + ((m && (m.message || m.code)) || "unknown reason"));
const LOOKS_LIKE_A_TICKET = /^[0-9a-f]{64}$/;

export function untilText(until, locale) {
  if (!until) return "";
  try { return new Date(until * 1000).toLocaleDateString(locale || undefined, { year: "numeric", month: "short", day: "numeric" }); } catch { return ""; }
}

/** `keys` is the page's keys module; `send(obj)` sends one JSON message on the open socket and says whether it went; the callbacks tell the page what to show. */
export function createResume({ keys, send, onKept = () => {}, onRefused = () => {}, onUnlocked = () => {}, onUnlockRefused = () => {}, toast = () => {} }) {
  const st = { rec: null, tried: false, until: 0, resumed: false };
  const available = () => typeof keys.loadTicket === "function" && typeof keys.saveTicket === "function" && typeof keys.forgetTicket === "function" && (typeof keys.storageAvailable !== "function" || keys.storageAvailable());

  async function forgetLocal() { st.rec = null; st.until = 0; try { if (available()) await keys.forgetTicket(); } catch { /* nothing to forget */ } }

  return {
    /** Can this host keep a ticket at all? (The checkbox is shown only then.) */
    available,
    /** Read the saved ticket, if any (call once before the first connection). */
    async load() {
      st.rec = null;
      if (!available()) return false;
      try {
        const r = await keys.loadTicket();
        if (r && LOOKS_LIKE_A_TICKET.test(String(r.ticket || ""))) { st.rec = { ticket: r.ticket, until: Number(r.until) || 0 }; st.until = st.rec.until; }
      } catch { st.rec = null; }
      return !!st.rec;
    },
    has: () => !!st.rec,
    until: () => st.until,
    resumed: () => st.resumed,
    /** At the sign-in step of a connection: show the saved ticket instead of asking. True when it was sent (the page then waits). Once per connection. */
    trySignIn() {
      if (!st.rec || st.tried) return false;
      st.tried = true;
      return !!send({ t: "ticket_sign_in", ticket: st.rec.ticket });
    },
    /** A password sign-in just worked: ask to be kept (box ticked) or end what was kept (box not ticked). */
    afterPassword(keep) {
      st.resumed = false;
      if (keep && available()) { send({ t: "keep" }); return; }
      if (st.rec) { send({ t: "keep_off" }); forgetLocal(); }
    },
    /** Unlock the vault with the typed password: sent once, in this one message, and kept nowhere. False when nothing was sent. */
    unlock(password) {
      if (typeof password !== "string" || !password) return false;
      return !!send({ t: "unlock_vault", password });
    },
    /** The person pressed Disconnect: the ticket ends here and on the computer. */
    async signOut() {
      if (st.rec) send({ t: "keep_off" });
      await forgetLocal();
    },
    /** The computer said this session or ticket is over (revoked, signed out): forget what is kept. */
    async ended() { await forgetLocal(); },
    /** A new socket: the ticket may be shown once on it. */
    reset() { st.tried = false; },
    /** Read one text from the computer. True when it was one of ours (the page then passes it nowhere). */
    onText(text) {
      if (typeof text !== "string" || !(text.startsWith('{"t":"ticket_') || text.startsWith('{"t":"vault_'))) return false;
      let m;
      try { m = JSON.parse(text); } catch { return true; }
      if (m.t === "vault_unlocked") { onUnlocked(); return true; }
      if (m.t === "vault_refused") { onUnlockRefused({ code: m.code, text: VAULT_UNLOCK_WORDS[m.code] || m.message || VAULT_UNLOCK_WORDS.failed }); return true; }
      if (m.t === "ticket_kept") {
        st.resumed = !!m.resumed;
        st.until = Number(m.until) || 0;
        if (typeof m.ticket === "string" && LOOKS_LIKE_A_TICKET.test(m.ticket) && available()) {
          st.rec = { ticket: m.ticket, until: st.until };
          Promise.resolve(keys.saveTicket(st.rec)).catch(() => toast("This phone would not keep the sign-in key, so the password is asked next time.", 8000));
        }
        onKept({ until: st.until, resumed: st.resumed });
      } else if (m.t === "ticket_refused") {
        if (ENDS.has(m.code)) forgetLocal();
        onRefused({ code: m.code, text: sentence(m) });
      } else if (m.t === "ticket_off") {
        forgetLocal();
      }
      return true;
    },
  };
}
