//! The MEDIA tile's player over the UI socket (KI-1094): `MediaPlay` (one thing plays, the queue goes on when the tile is left) as the object `CorePlayer`.
//! Before this the program asked `agent().b0().media().player()`, the quiet default of the facade, and every Play answered "this core does not play media".
//!
//! The rules, kept in this one file:
//! * Who: the calls that name a person (`play`, `set_queue`) carry the name as argument 0, held by `served_auth::RULES` to the account signed in on the
//!   connection (and checked again here); every other call acts for the account signed in on the connection. Nobody signed in: refused.
//! * What: a track is a file of this machine. The core resolves the path itself (symbolic links followed) and plays it only when the account may read it
//!   (the account's own read scope, the built-in samples, or the account's own playlist folder). An address, a path with `..`, or a file the account may
//!   not read is refused in words and never reaches the player; a queue holding one such item is refused whole.
//! * One player: the machine has one (as the shell always had); every signed-in account may read what plays and stop it.
//! * Audit: every `play`, `set_queue`, `skip` and `stop` is one audit line of the core (`media.ui.<call>`: who, the file's name only, done or the reason).

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use iyakki_agent_api::MediaPlay;
use iyakki_shared::media::{Check, QueueState};
use serde_json::{json, Value};

use crate::served::{Served, NOT_SERVED};
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CorePlayer";

/// What the core makes the player's object from: the shared player, the data folder (the person's playlist folder lives in it) and where the
/// built-in samples are (they may be played by everybody, whatever the read scope says).
#[derive(Clone)]
pub struct PlayerOf {
    pub player: Arc<dyn MediaPlay>,
    pub data: PathBuf,
    pub samples: Arc<dyn Fn() -> Option<PathBuf> + Send + Sync>,
}

/// Every call of `MediaPlay` that is served (the golden guard compares it with the trait).
#[cfg(test)]
pub(crate) const SERVED: &[&str] = &["plays_mp3_in_process", "play", "set_queue", "queue_state", "skip", "stop", "check", "now_target", "elapsed", "now_playing"];

// ---------------------------------------------------------------------------------------------------------------- the core's end

/// The core's player as the object `CorePlayer`.
pub fn serve_core_player(of: PlayerOf) -> Obj {
    Obj::Served(Arc::new(PlayerObj { of }))
}

pub(crate) fn serve_player_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_player" => crate::served::ServedParts::need(&root.parts.player, "media player").and_then(|of| ser(&reg.add(serve_core_player(of)))),
        _ => return None,
    })
}

struct PlayerObj {
    of: PlayerOf,
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or("")
}

fn audit_line(reg: &Registry<'_>, call: &str, who: &str, what: &str, outcome: &Result<(), String>) {
    if let Some(f) = reg.side().audit {
        let end = match outcome {
            Ok(()) => "done".to_string(),
            Err(e) => format!("refused: {e}"),
        };
        f(&format!("media.ui.{call}"), &format!("{who} via the UI program: {what} {end}"));
    }
}

impl PlayerObj {
    /// The person signed in on this connection, and `user` when the call names one: it must be that person.
    fn acting(&self, reg: &Registry<'_>, user: Option<&str>) -> Result<String, String> {
        let me = reg.host.acting(reg.conn).ok_or_else(|| format!("{NOT_SERVED}: nobody is signed in on this connection"))?;
        match user {
            Some(u) if u != me => Err(format!("{me} is signed in on this connection and may not act as {u}")),
            _ => Ok(me),
        }
    }

    /// The real path of `target` when `user` may play it.
    fn playable(&self, reg: &Registry<'_>, user: &str, target: &str) -> Result<String, String> {
        if target.contains("://") {
            return Err("only a file of this computer can be played here".into());
        }
        let p = Path::new(target);
        if p.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
            return Err("that path is not allowed".into());
        }
        let real = std::fs::canonicalize(p).map_err(|_| "not found, or not allowed".to_string())?;
        let text = real.to_string_lossy().to_string();
        let policy = reg.policy_of(user)?;
        let canon = |d: PathBuf| std::fs::canonicalize(&d).unwrap_or(d);
        let sample = (self.of.samples)().map(canon).is_some_and(|d| iyakki_shared::media::is_sample_in(&d, &text));
        let who: String = user.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')).collect();
        let playlists = real.starts_with(canon(self.of.data.join(format!("media-{who}"))));
        if sample || playlists || policy.allows_read(user, &text) {
            Ok(text)
        } else {
            Err("outside the folders your account may read".into())
        }
    }
}

impl Served for PlayerObj {
    fn iface(&self) -> &'static str {
        "CorePlayer"
    }
    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        let p = &self.of.player;
        match method {
            "play" => de::<(String, String, String)>(a).and_then(|(user, label, target)| {
                let r = self.acting(reg, Some(&user)).and_then(|_| self.playable(reg, &user, &target)).and_then(|real| p.play(&user, &label, &real));
                audit_line(reg, "play", &user, &format!("track {:?}", file_name(&target)), &r);
                r.and_then(|()| ser(&true))
            }),
            "set_queue" => de::<(String, Vec<String>, usize, bool)>(a).and_then(|(user, items, pos, active)| {
                let checked = self.acting(reg, Some(&user)).and_then(|_| items.iter().map(|i| self.playable(reg, &user, i).map_err(|e| format!("{}: {e}", file_name(i)))).collect::<Result<Vec<String>, String>>());
                let r = checked.as_ref().map(|_| ()).map_err(Clone::clone);
                audit_line(reg, "set_queue", &user, &format!("queue of {} track(s)", items.len()), &r);
                checked.and_then(|real| ser(&p.set_queue(&user, real, pos, active)))
            }),
            "skip" => de::<(i64,)>(a).and_then(|(delta,)| {
                let me = self.acting(reg, None)?;
                let r = p.skip(delta);
                audit_line(reg, "skip", &me, "next track", &Ok(()));
                ser(&r)
            }),
            "stop" => {
                let me = self.acting(reg, None)?;
                p.stop();
                audit_line(reg, "stop", &me, "the player", &Ok(()));
                ser(&true)
            }
            "plays_mp3_in_process" => self.acting(reg, None).and_then(|_| ser(&p.plays_mp3_in_process())),
            "queue_state" => self.acting(reg, None).and_then(|_| ser(&p.queue_state())),
            "check" => self.acting(reg, None).and_then(|_| ser(&p.check())),
            "now_target" => self.acting(reg, None).and_then(|_| ser(&p.now_target())),
            "elapsed" => self.acting(reg, None).and_then(|_| ser(&p.elapsed())),
            "now_playing" => self.acting(reg, None).and_then(|_| ser(&p.now_playing())),
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the UI's end

/// `MediaPlay` over the connection. A call the core did not answer is told in words (`play`, `set_queue` answer with the reason) and written once to the
/// program's log (the trait's other calls cannot carry an error); it is never turned into "nothing plays".
pub struct RemotePlayer {
    rpc: Rpc,
    obj: u64,
    last: Mutex<Option<String>>,
}

impl Drop for RemotePlayer {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

impl RemotePlayer {
    /// Ask the core for its player object.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemotePlayer>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_player", json!([]))?;
        Ok(Arc::new(RemotePlayer { rpc: rpc.clone(), obj, last: Mutex::new(None) }))
    }

    /// One call; a failure is logged once per distinct sentence (the tile asks every beat).
    fn ask<T: serde::de::DeserializeOwned>(&self, method: &str, args: Value) -> Result<T, String> {
        let r = self.rpc.call::<T>(IFACE, self.obj, method, args);
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        match &r {
            Ok(_) => *last = None,
            Err(e) if last.as_deref() != Some(e.as_str()) => {
                eprintln!("iyakki-ui: media player {method}: the core did not answer: {e}");
                *last = Some(e.clone());
            }
            Err(_) => {}
        }
        r
    }
}

impl MediaPlay for RemotePlayer {
    fn plays_mp3_in_process(&self) -> bool {
        self.ask("plays_mp3_in_process", json!([])).unwrap_or(false)
    }
    fn play(&self, user: &str, label: &str, target: &str) -> Result<(), String> {
        self.ask::<bool>("play", json!([user, label, target])).map(|_| ())
    }
    fn set_queue(&self, user: &str, items: Vec<String>, pos: usize, active: bool) -> u64 {
        // a refused queue keeps the one the core holds: its revision is the answer
        self.ask::<u64>("set_queue", json!([user, items, pos, active])).unwrap_or_else(|_| self.queue_state().rev)
    }
    fn queue_state(&self) -> QueueState {
        self.ask("queue_state", json!([])).unwrap_or_default()
    }
    fn skip(&self, delta: i64) -> Option<String> {
        self.ask::<Option<String>>("skip", json!([delta])).unwrap_or(None)
    }
    fn stop(&self) {
        let _ = self.ask::<bool>("stop", json!([]));
    }
    fn check(&self) -> Check {
        self.ask("check", json!([])).unwrap_or(Check::Idle)
    }
    fn now_target(&self) -> Option<String> {
        self.ask::<Option<String>>("now_target", json!([])).unwrap_or(None)
    }
    fn elapsed(&self) -> Option<u64> {
        self.ask::<Option<u64>>("elapsed", json!([])).unwrap_or(None)
    }
    fn now_playing(&self) -> Option<String> {
        self.ask::<Option<String>>("now_playing", json!([])).unwrap_or(None)
    }
}

/// The player of a program whose core did not give one: every Play is refused with the reason (the call's own error), nothing plays.
pub struct RefusingPlayer(pub String);

impl MediaPlay for RefusingPlayer {
    fn play(&self, _user: &str, _label: &str, _target: &str) -> Result<(), String> {
        Err(format!("unavailable: the core did not give the media player ({})", self.0))
    }
}

#[cfg(test)]
mod guard {
    #[test]
    fn every_call_of_the_player_is_served_with_an_arm_and_the_named_calls_have_a_rule() {
        let methods = crate::served_firewall::guard_methods(include_str!("../../iyakki-agent-api/src/facets_b0.rs"), "MediaPlay");
        let mut have: Vec<&str> = super::SERVED.to_vec();
        let mut want: Vec<&str> = methods.iter().map(String::as_str).collect();
        have.sort_unstable();
        want.sort_unstable();
        assert_eq!(have, want, "a call of MediaPlay that is not served would answer the quiet default unnoticed");
        let this = include_str!("served_player.rs");
        for m in super::SERVED {
            assert!(this.contains(&format!("\"{m}\" =>")), "{m} has no arm in the core's object");
        }
        for m in ["play", "set_queue"] {
            assert!(crate::served_auth::RULES.iter().any(|r| r.iface == "CorePlayer" && r.method == m && r.user == Some(0)), "CorePlayer::{m} has no rule");
        }
    }
}
