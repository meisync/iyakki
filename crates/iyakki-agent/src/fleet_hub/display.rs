//! Switching between mini PCs (F-FLEET-19, 20, 21; docs/development/MULTI-MACHINE-SWITCH-PLAN.md): the role, the approval, the frame link and
//! the input link, over the same signed and group-sealed member channel as everything else of the fleet.
//!
//! * **Role.** A pair-group member takes the role `display-host` (`display_host_set`, the person's call; the ask is made by `fleettools.rs`).
//!   Only a member of the group can ask to see the screen (the channel already refuses anyone else), and each master is **approved once on
//!   the host** (`display_approve`; a card with its name and fingerprint). Unpairing, leaving or switching the role off ends the view and
//!   drops the approval at once (`display_prune`).
//! * **Frames.** The viewer pulls: `display_pull` carries the number of the last tile it holds, the host answers with the next tiles
//!   (damage rectangles cut to `TILE_BYTES`). The answer is sealed with the group key and bound to the request's nonce, so the picture is
//!   never on the wire in the clear even on the plain LAN channel, and an old answer cannot be replayed. One viewer at a time; a view nobody
//!   pulls for `IDLE_SECS` stops. A failed pull makes the master's link say so in words (`fleet_display::LinkMonitor`): never a frozen picture.
//! * **Input.** `display_input` carries key, text, pointer and wheel events; they reach the host's `InputSink` only from the viewer that is
//!   approved and shown. Content is never written to an audit line (not even a count); the host blanks protected rectangles in every
//!   preview (`display_peek`).
//!
//! The screen and the input of the host come in through `ScreenSource` and `InputSink` (the core gives them; nothing here reads a device).

use std::collections::BTreeSet;
use std::sync::MutexGuard;

use super::*;
use crate::fleet_display::{self as fd, check_events, FrameBatch, Framebuffer, InputEvent, InputSink, LinkMonitor, LinkState, Rect, ScreenSource, TileQueue, IDLE_SECS};

/// A master that asked to see this computer's screen and waits for the person here.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewRequest {
    /// `fleet/member`: what `display_approve` takes.
    pub id: String,
    pub name: String,
    pub fingerprint: String,
}

/// An approved master.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ViewerView {
    pub id: String,
    pub name: String,
    pub fingerprint: String,
}

#[derive(Serialize, Deserialize, Default)]
struct Saved {
    #[serde(default)]
    host_on: bool,
    #[serde(default)]
    approved: BTreeSet<String>,
}

struct Active {
    key: String,
    name: String,
    last: u64,
    queue: TileQueue,
    /// How many input events this viewer sent in this view (for the one audit line when it ends: a number, never what was typed).
    inputs: u64,
}

struct Viewing {
    fleet: String,
    member: String,
    name: String,
    fb: Framebuffer,
    after: u64,
    link: LinkMonitor,
    secret_focus: bool,
    /// What the person typed and clicked that has not left yet (F-FLEET-21): sent by a thread of its own so a dead link never holds the
    /// keyboard, dropped when the link fails or the person goes back, never kept after it was delivered.
    outbox: Vec<InputEvent>,
    sending: bool,
    /// How many input events went to the shown computer in this view (a number for the audit line, never the content).
    sent: u64,
    /// The view ended on the other computer while this one still looked (it restarted, or dropped an idle view): opened again by itself, once
    /// per failure, and only when the other computer says the approval still stands.
    reopened: bool,
    /// The view was live at least once (its start is in the audit log): opening it again is not a second start.
    started: bool,
}

/// The most input events waiting to leave for the shown computer.
const MAX_OUTBOX: usize = 1024;
/// How long a small preview of a computer is good for before a new one is fetched (a low rate: the switcher's previews are not a video).
pub const PEEK_TTL_SECS: u64 = 2;

struct PeekSlot {
    at: u64,
    pic: Option<Framebuffer>,
    fetching: bool,
}

#[derive(Default)]
pub(super) struct DisplayState {
    host_on: bool,
    approved: BTreeSet<String>,
    requests: Vec<ViewRequest>,
    active: Option<Active>,
    source: Option<Arc<dyn ScreenSource>>,
    sink: Option<Arc<dyn InputSink>>,
    viewing: Option<Viewing>,
    tiles: usize,
    /// The poll thread pulls frames until this second (set by [`Hub::display_lease`]); `poller` says a thread is running.
    lease_until: u64,
    poller: bool,
    /// Counts every [`Hub::display_back`]: a retry the poll thread started before the person went back must not open the view again.
    back_epoch: u64,
    /// The display (from 1) the person named for the shown computer (F-FLEET-49); cleared by [`Hub::display_back`].
    wanted_display: Option<u32>,
    /// The small previews of the switcher, by `fleet/member`: fetched in the background so a computer that does not answer never holds the screen.
    peeks: std::collections::BTreeMap<String, PeekSlot>,
}

impl DisplayState {
    pub(super) fn load(fd: &Path) -> DisplayState {
        let s: Saved = std::fs::read_to_string(fd.join("display.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        DisplayState { host_on: s.host_on, approved: s.approved, ..Default::default() }
    }
}

fn full_read(src: &Arc<dyn ScreenSource>) -> impl FnMut(Rect) -> Vec<u8> + '_ {
    move |r| src.read(r)
}

impl Hub {
    fn dsave(&self, d: &DisplayState) {
        let s = Saved { host_on: d.host_on, approved: d.approved.clone() };
        let _ = write_private(&self.fd().join("display.json"), &serde_json::to_string(&s).unwrap_or_default());
    }

    /// End the running view (the audit line says why).
    fn dend(&self, d: &mut DisplayState, reason: &str) {
        if let Some(a) = d.active.take() {
            if a.inputs > 0 {
                // names and a number only: what was typed is in no line
                self.audit("display.input.stop", &format!("viewer={} events={}", a.name, a.inputs));
            }
            self.audit("display.view.stop", &format!("viewer={} reason={reason}", a.name));
            // nobody is shown this screen now: no key or button of the viewer stays held here (its link may have died before it could
            // let go), and the source may stop what it only did for the viewer
            if let Some(sink) = d.sink.clone() {
                sink.release_all();
            }
            if let Some(src) = d.source.clone() {
                src.rest();
            }
        }
    }

    // ------------------------------------------------------------------------------------------ the host: role and approvals

    /// The screen and the input of this computer's session, from the core.
    pub fn display_attach(&self, source: Arc<dyn ScreenSource>, sink: Arc<dyn InputSink>) {
        let mut d = lock(&self.display);
        d.source = Some(source);
        d.sink = Some(sink);
    }

    pub fn display_host_on(&self) -> bool {
        lock(&self.display).host_on
    }

    /// Take or leave the role `display-host`. Leaving ends a running view and drops the waiting requests (approvals are kept).
    pub fn display_host_set(&self, on: bool) -> Result<(), String> {
        let mut d = lock(&self.display);
        if on && (d.source.is_none() || d.sink.is_none()) {
            return Err("this computer has no session screen to share yet".into());
        }
        d.host_on = on;
        if !on {
            self.dend(&mut d, "role off");
            d.requests.clear();
            // nothing of this screen is kept ready for a viewer any more
            if let Some(src) = d.source.clone() {
                src.stop();
            }
        }
        self.dsave(&d);
        drop(d);
        self.audit(if on { "display.host.on" } else { "display.host.off" }, "");
        Ok(())
    }

    pub fn display_requests(&self) -> Vec<ViewRequest> {
        lock(&self.display).requests.clone()
    }

    fn name_of(&self, key: &str) -> (String, String) {
        let i = lock(&self.inner);
        let (fid, mid) = key.split_once('/').unwrap_or((key, ""));
        let name = i.fleets.get(fid).and_then(|f| f.rec.member(mid)).map(|m| m.name.clone()).unwrap_or_else(|| "a computer that is no longer paired".into());
        (name, fingerprint(mid))
    }

    pub fn display_approved(&self) -> Vec<ViewerView> {
        let keys: Vec<String> = lock(&self.display).approved.iter().cloned().collect();
        keys.into_iter()
            .map(|k| {
                let (name, fp) = self.name_of(&k);
                ViewerView { id: k, name, fingerprint: fp }
            })
            .collect()
    }

    /// The running view's viewer name (an idle one is ended first).
    pub fn display_active(&self) -> Option<String> {
        self.display_expire(self.now());
        lock(&self.display).active.as_ref().map(|a| a.name.clone())
    }

    /// Stop a view nobody has pulled for `IDLE_SECS` (called on every request and by the heartbeat).
    pub fn display_expire(&self, now: u64) {
        let mut d = lock(&self.display);
        if d.active.as_ref().is_some_and(|a| now.saturating_sub(a.last) > IDLE_SECS) {
            self.dend(&mut d, "idle");
        }
    }

    /// The person at this computer lets the master see and drive this screen. Takes a request id, or a name or fingerprint among the requests.
    pub fn display_approve(&self, what: &str) -> Result<String, String> {
        // an idle view is ended first, so the rule below never holds on to a master that already left
        self.display_expire(self.now());
        let mut d = lock(&self.display);
        // who may see this screen is decided by the person AT this computer: while a master is shown it (and types on it), no further master is
        // approved, so a computer that watches can never widen who watches (F-FLEET-19)
        if let Some(a) = d.active.as_ref() {
            return Err(format!("this screen is shown to {} right now: end that view first (it goes back, or you withdraw it), then approve here at this computer", a.name));
        }
        let w = what.trim().to_lowercase();
        let idx = d.requests.iter().position(|r| r.id == what || r.name.to_lowercase() == w || r.fingerprint == w).ok_or("no such request: nobody waits to see this screen")?;
        let r = d.requests.remove(idx);
        d.approved.insert(r.id.clone());
        self.dsave(&d);
        drop(d);
        self.audit("display.view.approved", &format!("viewer={} fingerprint={}", r.name, r.fingerprint));
        Ok(r.name)
    }

    pub fn display_refuse(&self, what: &str) -> Result<String, String> {
        let mut d = lock(&self.display);
        let w = what.trim().to_lowercase();
        let idx = d.requests.iter().position(|r| r.id == what || r.name.to_lowercase() == w || r.fingerprint == w).ok_or("no such request")?;
        let r = d.requests.remove(idx);
        drop(d);
        self.audit("display.view.refused", &format!("viewer={} fingerprint={}", r.name, r.fingerprint));
        Ok(r.name)
    }

    /// Withdraw an approval (by name, fingerprint or id); a running view of that master ends.
    pub fn display_revoke(&self, what: &str) -> Result<String, String> {
        let w = what.trim().to_lowercase();
        let hit = self.display_approved().into_iter().find(|v| v.id == what || v.name.to_lowercase() == w || v.fingerprint == w).ok_or("that computer is not approved to view this screen")?;
        let mut d = lock(&self.display);
        d.approved.remove(&hit.id);
        if d.active.as_ref().is_some_and(|a| a.key == hit.id) {
            self.dend(&mut d, "approval withdrawn");
        }
        self.dsave(&d);
        drop(d);
        self.audit("display.view.revoked", &format!("viewer={} fingerprint={}", hit.name, hit.fingerprint));
        Ok(hit.name)
    }

    /// Unpairing ends the role: a view, an approval or a request of a computer that is no longer a member of its fleet is dropped (host side),
    /// and a view of a computer that is no longer paired says so (master side). Called wherever a record changes.
    pub fn display_prune(&self) {
        let valid: BTreeSet<String> = {
            let i = lock(&self.inner);
            i.fleets.values().flat_map(|f| f.rec.members.iter().map(|m| format!("{}/{}", f.rec.fleet, m.id))).collect()
        };
        let mut d = lock(&self.display);
        let before = d.approved.len();
        d.approved.retain(|k| valid.contains(k));
        d.requests.retain(|r| valid.contains(&r.id));
        if d.active.as_ref().is_some_and(|a| !valid.contains(&a.key)) {
            self.dend(&mut d, "unpaired");
        }
        if let Some(v) = d.viewing.as_mut() {
            if !valid.contains(&format!("{}/{}", v.fleet, v.member)) {
                let why = format!("this computer is no longer paired with {}: the view ended", v.name);
                v.link.failed(&why, 0);
            }
        }
        if d.approved.len() != before {
            self.dsave(&d);
        }
    }

    // ------------------------------------------------------------------------------------------ the host: what arrives

    fn reply_sealed(&self, key: &ScopeKey, fid: &str, generation: u64, nonce: &str, kind: &str, mut body: Value) -> Reply {
        body["re"] = json!(nonce);
        match key.seal(fid, "display_reply", generation, body.to_string().as_bytes()) {
            Ok(s) => Reply::ok(kind, json!({"sealed": s})),
            Err(e) => Reply::err(&e),
        }
    }

    pub(super) fn handle_display(&self, i: MutexGuard<'_, Inner>, env: &Env, fid: &str, sender: &Member, plain: Value) -> Reply {
        let (key, generation) = (i.fleets[fid].key.clone(), i.fleets[fid].rec.generation);
        drop(i);
        let now = self.now();
        self.display_expire(now);
        let vkey = format!("{fid}/{}", env.from);
        let fp = fingerprint(&env.from);
        let mut d = lock(&self.display);
        if env.kind == "display_close" {
            if d.active.as_ref().is_some_and(|a| a.key == vkey) {
                self.dend(&mut d, "closed by the viewer");
            }
            drop(d);
            return self.reply_sealed(&key, fid, generation, &env.nonce, "closed", json!({}));
        }
        if !d.host_on {
            return Reply::err("this computer does not share its screen (it has not taken the role display-host)");
        }
        let approved = d.approved.contains(&vkey);
        let (Some(src), Some(sink)) = (d.source.clone(), d.sink.clone()) else { return Reply::err("this computer has no session screen to share") };
        // a screen nobody draws (the screen program stopped, nobody is signed in and no sign-in screen is drawn) is said, never served as black or frozen
        if matches!(env.kind.as_str(), "display_open" | "display_pull" | "display_peek") && approved && src.size() == (0, 0) {
            return Reply::err("this computer has no picture to show right now (its screen program is not drawing)");
        }
        match env.kind.as_str() {
            "display_open" => {
                if !approved {
                    let first = !d.requests.iter().any(|r| r.id == vkey);
                    if first {
                        d.requests.push(ViewRequest { id: vkey.clone(), name: sender.name.clone(), fingerprint: fp.clone() });
                    }
                    drop(d);
                    if first {
                        self.audit("display.view.request", &format!("viewer={} fingerprint={fp}", sender.name));
                    }
                    return self.reply_sealed(&key, fid, generation, &env.nonce, "waiting", json!({"state": "waiting"}));
                }
                if let Some(a) = d.active.as_ref().filter(|a| a.key != vkey) {
                    return Reply::err(&format!("this computer's screen is already shown to {}: one viewer at a time", a.name));
                }
                let (w, h) = src.size();
                let mut q = TileQueue::default();
                q.push_full(w, h, &mut full_read(&src));
                // the whole screen is queued: only what changes after it travels next
                src.mark_sent();
                let fresh = d.active.is_none();
                let inputs = d.active.as_ref().map(|a| a.inputs).unwrap_or(0);
                d.active = Some(Active { key: vkey, name: sender.name.clone(), last: now, queue: q, inputs });
                drop(d);
                if fresh {
                    self.audit("display.view.start", &format!("viewer={} fingerprint={fp}", sender.name));
                }
                self.reply_sealed(&key, fid, generation, &env.nonce, "open", json!({"state": "open", "w": w, "h": h}))
            }
            "display_pull" => {
                let after = plain["after"].as_u64().unwrap_or(0);
                let (w, h) = src.size();
                let focus = src.secret_focus();
                let Some(a) = d.active.as_mut().filter(|a| a.key == vkey) else {
                    return Reply::err(if approved { "no view is open for you on this computer: ask to show it again" } else { "this computer is not approved to view this screen" });
                };
                a.last = now;
                for r in src.take_damage() {
                    a.queue.push_rect(r, &mut full_read(&src));
                }
                if a.queue.needs_full() {
                    a.queue.push_full(w, h, &mut full_read(&src));
                    src.mark_sent();
                }
                let mut b = a.queue.batch(after);
                b.w = w;
                b.h = h;
                b.secret_focus = focus;
                drop(d);
                self.reply_sealed(&key, fid, generation, &env.nonce, "batch", json!({"batch": b}))
            }
            "display_input" => {
                if !approved {
                    return Reply::err("this computer is not approved to view or type on this screen");
                }
                let Some(a) = d.active.as_mut().filter(|a| a.key == vkey) else { return Reply::err("no view is open for you on this computer: ask to show it again") };
                a.last = now;
                let events: Vec<InputEvent> = match serde_json::from_value(plain["events"].clone()) {
                    Ok(e) => e,
                    Err(_) => return Reply::err("the input could not be read"),
                };
                if let Err(e) = check_events(&events) {
                    return Reply::err(&e);
                }
                // the audit holds that input began and, when the view ends, how many events came: names and a number, never a key or a text
                let first = a.inputs == 0 && !events.is_empty();
                a.inputs += events.len() as u64;
                let viewer = a.name.clone();
                drop(d);
                if first {
                    self.audit("display.input.start", &format!("viewer={viewer}"));
                }
                for ev in &events {
                    if let Err(e) = sink.apply(ev) {
                        return Reply::err(&e);
                    }
                }
                // what was typed is never written down: no content and no count
                self.reply_sealed(&key, fid, generation, &env.nonce, "ok", json!({}))
            }
            "display_peek" => {
                if !approved {
                    return Reply::err("this computer is not approved to view this screen: ask to show it first");
                }
                drop(d);
                let (sw, sh) = src.size();
                let (w, h) = (plain["w"].as_u64().unwrap_or(80).clamp(1, 160) as u32, plain["h"].as_u64().unwrap_or(50).clamp(1, 100) as u32);
                let mut rgba = src.read(Rect { x: 0, y: 0, w: sw, h: sh });
                fd::blank(&mut rgba, sw, sh, &src.secret_rects());
                let small = Framebuffer { w: sw, h: sh, rgba }.downscale(w, h);
                self.reply_sealed(&key, fid, generation, &env.nonce, "peek", json!({"w": small.w, "h": small.h, "rgba": fd::encode(&small.rgba)}))
            }
            _ => Reply::err("a message kind this system does not know"),
        }
    }

    // ------------------------------------------------------------------------------------------ the master

    /// One request to a member and its sealed answer opened (it must carry this request's nonce).
    fn display_call(&self, fleet: &str, member: &str, kind: &str, plain: &Value) -> Result<Value, String> {
        let (addr, env, key, generation, fid) = {
            let i = lock(&self.inner);
            let f = Self::pick(&i, fleet)?;
            let m = f.rec.find(member)?.clone();
            let addr = f.peers.get(&m.id).and_then(|p| p.addr.clone()).ok_or("this computer does not know where that member is yet")?;
            (addr, self.sealed(&i, &f.rec.fleet, kind, plain)?, f.key.clone(), f.rec.generation, f.rec.fleet.clone())
        };
        let r = self.send_to(&addr, &env)?;
        if !r.ok {
            return Err(r.error);
        }
        let sealed = r.body["sealed"].as_str().ok_or("the answer was not sealed")?;
        let v: Value = key.open(&fid, "display_reply", generation, sealed).ok().and_then(|b| serde_json::from_slice(&b).ok()).ok_or("the answer does not open with the group key")?;
        if v["re"].as_str() != Some(env.nonce.as_str()) {
            return Err("the answer does not belong to this request".into());
        }
        Ok(v)
    }

    /// Show another computer of the pair group on this one. `Waiting`: the person there has not approved this view yet (a card is shown on that
    /// computer). `Live`: the screen is open; pull it with [`Hub::display_poll`].
    pub fn display_show(&self, fleet: &str, who: &str) -> Result<LinkState, String> {
        self.display_show_at(fleet, who, None)
    }

    /// `after_epoch`: the retry of a waiting view (made by the poll thread) belongs to the epoch it saw; when the person went back in between,
    /// nothing is opened and the host's half-open view is closed again.
    pub(super) fn display_show_at(&self, fleet: &str, who: &str, after_epoch: Option<u64>) -> Result<LinkState, String> {
        let (fid, member) = {
            let i = lock(&self.inner);
            let f = Self::pick(&i, fleet)?;
            let m = f.rec.find(who)?.clone();
            if m.id == i.keys.public().sign {
                return Err("that is this computer: it is already shown".into());
            }
            (f.rec.fleet.clone(), m)
        };
        if lock(&self.display).viewing.as_ref().is_some_and(|v| v.member != member.id) {
            self.display_back();
        }
        let now = self.now();
        let v = self.display_call(&fid, &member.id, "display_open", &json!({})).map_err(|e| format!("{} did not open its screen: {e}", member.name))?;
        let mut link = LinkMonitor::new(&member.name);
        link.opened(now);
        let (state, fb) = match v["state"].as_str() {
            Some("open") => {
                link.got_frame(now);
                (LinkState::Live, Framebuffer::new(v["w"].as_u64().unwrap_or(0) as u32, v["h"].as_u64().unwrap_or(0) as u32))
            }
            Some("waiting") => {
                link.waiting_for_approval(now);
                (LinkState::Waiting, Framebuffer::new(0, 0))
            }
            _ => return Err("the answer of that computer is not one this system knows".into()),
        };
        {
            let mut d = lock(&self.display);
            if after_epoch.is_some_and(|e| e != d.back_epoch) {
                drop(d);
                let _ = self.display_call(&fid, &member.id, "display_close", &json!({}));
                return Ok(LinkState::Closed);
            }
            // a view of the same computer opened again (it restarted, or dropped an idle view) keeps the picture held until the new one arrives
            let (fb, sent, again, reopened) = match d.viewing.take() {
                Some(old) if old.member == member.id => (if (old.fb.w, old.fb.h) == (fb.w, fb.h) { old.fb } else { fb }, old.sent, old.started, old.reopened),
                _ => (fb, 0, false, false),
            };
            d.viewing = Some(Viewing { fleet: fid.clone(), member: member.id.clone(), name: member.name.clone(), fb, after: 0, link, secret_focus: false, outbox: vec![], sending: false, sent, reopened, started: again || state == LinkState::Live });
            if state == LinkState::Live && !again {
                drop(d);
                self.audit("display.view.start", &format!("host={} fingerprint={}", member.name, fingerprint(&member.id)));
            }
        }
        Ok(state)
    }

    /// Pull what the host has queued (up to a few batches) and update the picture. Returns the state of the link; a failure is kept in words.
    pub fn display_poll(&self) -> LinkState {
        let (snap, epoch) = { let d = lock(&self.display); (d.viewing.as_ref().map(|v| (v.fleet.clone(), v.member.clone(), v.name.clone(), v.link.state(self.now()))), d.back_epoch) };
        let Some((fid, mid, name, state)) = snap else { return LinkState::Closed };
        if state == LinkState::Waiting {
            return self.display_show_at(&fid, &mid, Some(epoch)).unwrap_or_else(LinkState::Lost);
        }
        for _ in 0..16 {
            let after = lock(&self.display).viewing.as_ref().map(|v| v.after).unwrap_or(0);
            let r = self.display_call(&fid, &mid, "display_pull", &json!({"after": after}));
            let now = self.now();
            let mut d = lock(&self.display);
            let Some(v) = d.viewing.as_mut() else { return LinkState::Closed };
            match r {
                // the other computer dropped the view (it was idle, or it restarted) but still approves this one: open it again, once
                Err(e) if e.contains("no view is open") && !v.reopened => {
                    v.reopened = true;
                    drop(d);
                    return match self.display_show_at(&fid, &mid, Some(epoch)) {
                        Ok(s) => s,
                        Err(e) => {
                            let now = self.now();
                            let mut d = lock(&self.display);
                            let Some(v) = d.viewing.as_mut() else { return LinkState::Closed };
                            v.link.failed(&format!("the view of {name} ended on that computer and could not be opened again ({e})"), now);
                            v.link.state(now)
                        }
                    };
                }
                Err(e) => {
                    let why = if e.contains("no view is open") {
                        format!("the view of {name} ended on that computer (it was idle or closed)")
                    } else if e.contains("not approved") || e.contains("does not share") {
                        format!("{name} no longer lets this computer view it ({e})")
                    } else {
                        format!("{name} could not be reached ({e})")
                    };
                    v.link.failed(&why, now);
                    // what was typed and has not left is not kept for a link that failed
                    v.outbox.clear();
                    return v.link.state(now);
                }
                Ok(body) => {
                    let Ok(b) = serde_json::from_value::<FrameBatch>(body["batch"].clone()) else {
                        v.link.failed(&format!("{name} sent a picture this system could not read"), now);
                        return v.link.state(now);
                    };
                    if (b.w, b.h) != (v.fb.w, v.fb.h) {
                        v.fb = Framebuffer::new(b.w, b.h);
                    }
                    for t in &b.tiles {
                        if let Err(e) = v.fb.apply(t) {
                            v.link.failed(&format!("{name} sent a bad picture piece ({e})"), now);
                            return v.link.state(now);
                        }
                        v.after = t.seq;
                    }
                    v.secret_focus = b.secret_focus;
                    v.link.got_frame(now);
                    v.reopened = false;
                    let (n, more) = (b.tiles.len(), b.more);
                    d.tiles += n;
                    if !more {
                        break;
                    }
                }
            }
        }
        let now = self.now();
        lock(&self.display).viewing.as_ref().map(|v| v.link.state(now)).unwrap_or(LinkState::Closed)
    }

    /// Somebody looks at the shown computer (the switcher or a view is open) for `secs` more seconds: a thread pulls the frames by itself, every
    /// `tick`, until the lease runs out. Each call renews it; `0` ends it now. Nothing runs when no computer is shown, and a closed switcher costs the
    /// network nothing (F-FLEET-22).
    pub fn display_lease(self: &Arc<Self>, secs: u64, tick: std::time::Duration) {
        let now = self.now();
        let start = {
            let mut d = lock(&self.display);
            d.lease_until = now.saturating_add(secs);
            let start = d.viewing.is_some() && secs > 0 && !d.poller;
            if start {
                d.poller = true;
            }
            start
        };
        if !start {
            return;
        }
        let weak = Arc::downgrade(self);
        let spawned = std::thread::Builder::new().name("fleet-display-poll".into()).spawn(move || loop {
            std::thread::sleep(tick);
            let Some(h) = weak.upgrade() else { return };
            let alive = {
                let mut d = lock(&h.display);
                let alive = d.viewing.is_some() && h.now() < d.lease_until;
                if !alive {
                    d.poller = false;
                }
                alive
            };
            if !alive {
                return;
            }
            h.display_poll();
        });
        if spawned.is_err() {
            lock(&self.display).poller = false;
        }
    }

    /// A poll thread is running (see [`Hub::display_lease`]).
    pub fn display_poller_running(&self) -> bool {
        lock(&self.display).poller
    }

    /// Back to this computer's own screen: the view of the other one is closed (best effort: an unreachable host drops it by itself when idle).
    pub fn display_back(&self) {
        let v = {
            let mut d = lock(&self.display);
            d.back_epoch += 1;
            d.wanted_display = None;
            d.viewing.take()
        };
        if let Some(v) = v {
            if v.sent > 0 {
                self.audit("display.input.stop", &format!("host={} events={}", v.name, v.sent));
            }
            self.audit("display.view.stop", &format!("host={} reason=back", v.name));
            // telling the other computer is best effort and never holds the person: a link that is dead would keep this call for seconds, so
            // the message is built now and sent by a thread of its own (the host drops an idle view by itself anyway)
            // what was typed and has not left yet (the key-ups of the keys still held, above all) goes first, so no key stays down there
            let left = v.outbox;
            let job = {
                let i = lock(&self.inner);
                Self::pick(&i, &v.fleet).ok().and_then(|f| {
                    let addr = f.peers.get(&v.member).and_then(|p| p.addr.clone())?;
                    let last = if left.is_empty() { None } else { self.sealed(&i, &f.rec.fleet, "display_input", &json!({"events": left})).ok() };
                    let env = self.sealed(&i, &f.rec.fleet, "display_close", &json!({})).ok()?;
                    Some((addr, last, env))
                })
            };
            if let Some((addr, last, env)) = job {
                let relay = self.relay_link();
                let _ = std::thread::Builder::new().name("fleet-display-close".into()).spawn(move || {
                    // the answers are not needed (and a relayed one could not be opened here): the host acts when the messages arrive
                    let none = |_: &str, _: u64, _: &str| Err("not read".to_string());
                    if let Some(last) = last {
                        let _ = exchange_via(relay.as_ref(), &addr, &last, &none);
                    }
                    let _ = exchange_via(relay.as_ref(), &addr, &env, &none);
                });
            }
        }
    }

    /// The person at THIS computer signed out (the end-of-session hook `machines-view`): the view of another computer they opened ends, so the
    /// next person who signs in here never finds somebody else's view, and this keyboard drives nothing but this computer. `true` when a view
    /// was ended. Never waits for the network.
    pub fn display_end_for_session(self: &Arc<Self>) -> bool {
        let had = lock(&self.display).viewing.is_some();
        self.display_lease(0, std::time::Duration::from_millis(100));
        self.display_back();
        had
    }

    /// The same as [`Hub::display_back`], waiting until the other computer was told (tests, and callers that want the host's view gone before
    /// they go on). Never use it on the path of a key press.
    pub fn display_back_wait(&self) {
        let v = lock(&self.display).viewing.as_ref().map(|v| (v.fleet.clone(), v.member.clone()));
        self.display_back();
        if let Some((fleet, member)) = v {
            let _ = self.display_call(&fleet, &member, "display_close", &json!({}));
        }
    }

    #[cfg(test)]
    pub(super) fn display_back_epoch(&self) -> u64 {
        lock(&self.display).back_epoch
    }

    pub fn display_state(&self) -> Option<LinkState> {
        let now = self.now();
        lock(&self.display).viewing.as_ref().map(|v| v.link.state(now))
    }

    /// What the person reads about the view: why it waits, why it is lost.
    pub fn display_link_words(&self) -> String {
        let now = self.now();
        lock(&self.display).viewing.as_ref().map(|v| v.link.words(now)).unwrap_or_else(|| "No other computer is shown.".into())
    }

    /// The picture held of the shown computer (the last one received when the link is lost).
    pub fn display_picture(&self) -> Option<Framebuffer> {
        lock(&self.display).viewing.as_ref().map(|v| v.fb.clone())
    }

    /// Keep the display the person named for the computer being shown (`None` forgets it).
    pub fn display_want(&self, display: Option<u32>) {
        lock(&self.display).wanted_display = display;
    }

    /// The display named for the shown computer; `None` when nothing is shown or none was named.
    pub fn display_wanted(&self) -> Option<u32> {
        let d = lock(&self.display);
        d.viewing.as_ref().and(d.wanted_display)
    }

    /// The id of the member shown now, if any.
    pub fn display_shown_member(&self) -> Option<String> {
        lock(&self.display).viewing.as_ref().map(|v| v.member.clone())
    }

    pub fn display_secret_focus(&self) -> bool {
        lock(&self.display).viewing.as_ref().is_some_and(|v| v.secret_focus)
    }

    pub fn display_tiles_received(&self) -> usize {
        lock(&self.display).tiles
    }

    /// Send the master's key, text, pointer and wheel events to the shown computer.
    pub fn display_send(&self, events: Vec<InputEvent>) -> Result<(), String> {
        check_events(&events)?;
        let (fid, mid, name, state) = {
            let d = lock(&self.display);
            let v = d.viewing.as_ref().ok_or("no view is open: show a computer first")?;
            (v.fleet.clone(), v.member.clone(), v.name.clone(), v.link.state(self.now()))
        };
        if state == LinkState::Waiting {
            return Err(format!("{name} has not approved this view yet: nothing was sent"));
        }
        self.display_call(&fid, &mid, "display_input", &json!({"events": events})).map(|_| ()).map_err(|e| format!("{name} did not take the input: {e}"))
    }

    /// The master's keyboard and pointer for the shown computer, WITHOUT waiting for the network (the path of every key press, F-FLEET-21): the
    /// events are queued and a thread of this view sends them in order. A link that is lost or waits for approval refuses at once with a
    /// sentence, so a dead link never holds the keyboard; what could not be sent is dropped, never kept and never logged.
    pub fn display_send_queued(self: &Arc<Self>, events: Vec<InputEvent>) -> Result<(), String> {
        check_events(&events)?;
        let now = self.now();
        let (epoch, first, name) = {
            let mut d = lock(&self.display);
            let epoch = d.back_epoch;
            let v = d.viewing.as_mut().ok_or("no view is open: show a computer first")?;
            match v.link.state(now) {
                LinkState::Waiting => return Err(format!("{} has not approved this view yet: nothing was sent", v.name)),
                LinkState::Lost(why) => return Err(format!("{why}: nothing was sent. Press Control + Alt + Home to come back to this computer.")),
                _ => {}
            }
            if v.outbox.len() + events.len() > MAX_OUTBOX {
                return Err(format!("{} is not keeping up: this input was dropped", v.name));
            }
            let first = v.sent == 0 && !events.is_empty();
            v.sent += events.len() as u64;
            v.outbox.extend(events);
            if v.sending {
                (None, first, v.name.clone())
            } else {
                v.sending = true;
                (Some(epoch), first, v.name.clone())
            }
        };
        if first {
            self.audit("display.input.start", &format!("host={name}"));
        }
        let Some(epoch) = epoch else { return Ok(()) };
        let weak = Arc::downgrade(self);
        let spawned = std::thread::Builder::new().name("fleet-display-input".into()).spawn(move || loop {
            let Some(h) = weak.upgrade() else { return };
            let (fid, mid, name, batch) = {
                let mut d = lock(&h.display);
                // the person went back (or showed another computer) meanwhile: this thread's view is gone
                if d.back_epoch != epoch {
                    return;
                }
                let Some(v) = d.viewing.as_mut() else { return };
                if v.outbox.is_empty() {
                    v.sending = false;
                    return;
                }
                let n = v.outbox.len().min(crate::fleet_display::MAX_EVENTS);
                (v.fleet.clone(), v.member.clone(), v.name.clone(), v.outbox.drain(..n).collect::<Vec<_>>())
            };
            // `batch` lives only for this call: after it, nothing of what was typed is held here
            let r = h.display_call(&fid, &mid, "display_input", &json!({"events": batch}));
            if let Err(e) = r {
                let now = h.now();
                let mut d = lock(&h.display);
                if d.back_epoch != epoch {
                    return;
                }
                if let Some(v) = d.viewing.as_mut() {
                    v.outbox.clear();
                    v.sending = false;
                    v.link.failed(&format!("{name} did not take the input ({e})"), now);
                }
                return;
            }
        });
        if spawned.is_err() {
            if let Some(v) = lock(&self.display).viewing.as_mut() {
                v.outbox.clear();
                v.sending = false;
            }
            return Err("this computer could not start sending the input".into());
        }
        Ok(())
    }

    /// Input events that wait to leave for the shown computer (tests).
    pub fn display_outbox_len(&self) -> usize {
        lock(&self.display).viewing.as_ref().map(|v| v.outbox.len()).unwrap_or(0)
    }

    /// The small picture of a computer for the switcher, WITHOUT waiting for the network: the one held (at most [`PEEK_TTL_SECS`] old, else a new
    /// one is fetched by a thread while this returns the old one). `Ok(None)`: none yet, look again in a moment. A refusal of the other
    /// computer is not kept as a picture: the next look asks again.
    pub fn display_peek_cached(self: &Arc<Self>, fleet: &str, who: &str, w: u32, h: u32) -> Result<Option<Framebuffer>, String> {
        let (fid, mid) = {
            let i = lock(&self.inner);
            let f = Self::pick(&i, fleet)?;
            (f.rec.fleet.clone(), f.rec.find(who)?.id.clone())
        };
        let key = format!("{fid}/{mid}");
        let now = self.now();
        let (pic, fetch) = {
            let mut d = lock(&self.display);
            let slot = d.peeks.entry(key.clone()).or_insert(PeekSlot { at: 0, pic: None, fetching: false });
            let stale = now.saturating_sub(slot.at) >= PEEK_TTL_SECS;
            let fetch = stale && !slot.fetching;
            if fetch {
                slot.fetching = true;
            }
            (slot.pic.clone(), fetch)
        };
        if fetch {
            let (weak, slot_key) = (Arc::downgrade(self), key.clone());
            let spawned = std::thread::Builder::new().name("fleet-display-peek".into()).spawn(move || {
                let Some(hub) = weak.upgrade() else { return };
                let got = hub.display_peek(&fid, &mid, w, h);
                let now = hub.now();
                let mut d = lock(&hub.display);
                if let Some(slot) = d.peeks.get_mut(&slot_key) {
                    slot.fetching = false;
                    slot.at = now;
                    // a computer that refuses or does not answer has no preview: never an old one that looks current
                    slot.pic = got.ok();
                }
            });
            if spawned.is_err() {
                if let Some(slot) = lock(&self.display).peeks.get_mut(&key) {
                    slot.fetching = false;
                }
            }
        }
        Ok(pic)
    }

    /// A small picture of a computer for the switcher; the host blanks protected fields in it. Needs the approval of the view.
    pub fn display_peek(&self, fleet: &str, who: &str, w: u32, h: u32) -> Result<Framebuffer, String> {
        let v = self.display_call(fleet, who, "display_peek", &json!({"w": w, "h": h}))?;
        let (pw, ph) = (v["w"].as_u64().unwrap_or(0) as u32, v["h"].as_u64().unwrap_or(0) as u32);
        let rgba = fd::decode(v["rgba"].as_str().unwrap_or("")).ok_or("the preview is not valid picture data")?;
        if pw == 0 || ph == 0 || pw > 160 || ph > 100 || rgba.len() != (pw as usize) * (ph as usize) * 4 {
            return Err("the preview has the wrong size".into());
        }
        Ok(Framebuffer { w: pw, h: ph, rgba })
    }
}

#[cfg(test)]
#[path = "display_tests.rs"]
mod tests;
