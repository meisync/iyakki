//! The plain calls of `HelpersB4` over the UI socket (KI-1097 `helpers_b4`): the plain words of a provider error (`provider_plain_error`), where a server
//! is (`locality_label`), the host of a server as the audit line writes it (`speech_server_of`), the chat's DATA tab line (`data_tab_context`) and the
//! names on the red camera sign (`camera_sign_names`). The object is `CoreHelpersB4`, one per connection.
//!
//! Second batch (KI-1097): the touch calls (`touch_panel_names`, `touch_probe`, `touch_reset_now`), `vault_pending_list`, `voicepack_delete_local_model`,
//! `camera_stop_all_signs`, `uptime_secs`, the media server (`upnp_start_for`, `upnp_subscribers`), casting (`cast_find`, `cast_items`, `cast_play`,
//! `cast_stop`, `cast_move`, `cast_progress`) and the toolkit (`datasci_state`, `datasci_verify`). The screen sends words only: a player name, an item id,
//! a model name, a move word and a number. The core takes the folders (`/sys` for the touch calls, its own data folder), the uptime and the user
//! (the account of the connection) itself.
//!
//! Rights of the second batch: signed in is enough to READ (`touch_panel_names`, `vault_pending_list` of the account's own rows, `uptime_secs`,
//! `cast_items`, `cast_progress`, `datasci_state`, `upnp_subscribers`) and to stop the account's OWN cameras (`camera_stop_all_signs`). An administrator
//! (`manage_settings`, read from the core's accounts) is needed to change the machine or the network: `touch_probe`, `touch_reset_now`,
//! `voicepack_delete_local_model`, `upnp_start_for`, `cast_find`, `cast_play`, `cast_stop`, `cast_move`, `datasci_verify`. Audit lines
//! (`helpers.*`) carry the account and names only (a player, an item id, a model, a count); never a path, a program or an output.
//!
//! Third batch (KI-1097, alpha.13): the six calls that work on a project folder (`autopilot_saved`, `pf_preflight`, `pf_header_hint`,
//! `tile_run_tests`, `workspace_prompt`, `project_pinned_skills`). THE SCREEN SENDS NO PATH. It names a workspace by the id the core gave it (or its
//! name); the core looks the workspace up in the account's OWN registry (`ide-workspaces-<account>.json`, the list the AI IDE keeps), takes the
//! folder from there, makes it a real path and checks it against the account's file rules (read for the reads, write for the two that run the
//! workspace's tests). An id or name that is not in the account's list, or whose folder is outside the scope, is refused in words that do not repeat
//! the folder. `workspace_tags` gives the program (id, name, tag) per workspace: the tag is a one-way label of the folder (`workspace::root_tag`),
//! so the program finds the id of the folder it holds without the core handing out a path. `tile_run_tests` and `pf_preflight` run the tile's JS
//! tests in the core's own sandbox (no process starts); they need the same rights as `CoreExec`: the FULL terminal level and write scope.
//! The cluster profile of `workspace_prompt` is not sent by the screen: the core's answer has no cluster line.
//! Audit `helpers.workspace`: the account, the call and the workspace NAME; a refusal also, with the name the screen gave (cut, no control characters).
//!
//! Fourth batch (lane CA2, 2026-12-02, D-1202-9): the last four, so every method of `HelpersB4` is served. `sound_outputs` and `radio_languages` are plain
//! reads (a wire form was added to `Output`, `Kind`, `SlowOut` and `NetProbe`; the radio list is kept once in the program). `doctor_slow_probe` took a
//! closure and a list of addresses from the screen: now the screen sends NOTHING, the core builds the input from its own provider settings, its own
//! developer mode and its own audit reader (`CoreSide::audit_recent`), runs one probe at a time per connection and audits `helpers.doctor` by count only.
//! `calendar_ring` took a play command (a program) and returned a live player: now the screen's command is dropped, the core plays the alarm on the
//! speaker command of the account's own voice settings (`calendar_ring_start`, `_playing`, `_stop`), the screen holds a handle that asks the core, and
//! the sound stops when the connection lets go of the object. Audit `helpers.calendar-ring` (account and outcome). `settings_entries_a`, `settings_entries_b`, `usage_source` and `voicepack_remove` are not
//! methods of `HelpersB4` (they belong to `ServicesFacetB4`) and are not touched here.
//!
//! The rules, kept in this one file (the screen's own words are not trusted):
//! * Who: every call acts for the account signed in on the connection. Nobody signed in is refused. `data_tab_context` is the line of THAT account:
//!   the screen names no user.
//! * Folders: the screen passes none. The red sign reads the core's own data folder (`svc.dir()`).
//! * Words: a URL is at most 2048 bytes, a provider name 200, a raw provider error 16 KiB; more is refused in words (the program then keeps the raw text, which
//!   is the trait default).
//! * No Option on the wire: the tab line is a list of none or one; the sign is a list of names.
//! * Audit: none; every call here only reads, and none returns a secret (the tab line holds file and column names, never cell values).
//! * The pages ask on every drawn frame, so the program keeps the sign for one second and the place of an address for good (up to 64).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iyakki_agent_api::{ApSaved, AuditLineB4, HelpersB4, ServicesHandle};
use iyakki_shared::store_publishflow::Preflight;
use iyakki_shared::store_tile::TestReport;
use iyakki_shared::workspace::{root_tag, Registry as WsRegistry};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::{acting, administrator};
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreHelpersB4";
const SIGN_KEEP: Duration = Duration::from_secs(1);
const PLACES_MAX: usize = 64;
const MAX_URL: usize = 2048;
const MAX_PROVIDER: usize = 200;
const MAX_RAW: usize = 16 * 1024;
const TOO_LONG: &str = "That text is longer than this core accepts.";
const MAX_NAME: usize = 200;
const BAD_NAME: &str = "That name is empty, too long or has control characters: this core does not accept it.";
/// The one folder the touch calls read: the core's own, never one the screen names.
const SYS: &str = "/sys";
/// The words of `cast_move` the page sends.
const MOVES: [&str; 4] = ["pause", "resume", "by", "to"];

/// A player, an item or a model name from the screen: at most 200 bytes, no control character, not empty.
fn name_ok(n: &str) -> bool {
    !n.is_empty() && n.len() <= MAX_NAME && !n.chars().any(|c| c.is_control())
}

fn move_ok(action: &str, secs: i64) -> bool {
    MOVES.contains(&action) && (-86_400..=86_400).contains(&secs)
}

fn audit(reg: &Registry<'_>, event: &str, who: &str, what: &str) {
    if let Some(f) = reg.side().audit {
        f(event, &format!("{who} via the UI program: {what}"));
    }
}

fn done<T>(r: &Result<T, String>) -> &'static str {
    if r.is_ok() {
        "done"
    } else {
        "refused"
    }
}

/// The core's audit line as the media server wants it: every line carries the account that switched it on.
fn line_for(reg: &Registry<'_>, who: &str) -> AuditLineB4 {
    let f = reg.side().audit;
    let who = who.to_string();
    Arc::new(move |e: &str, d: &str| {
        if let Some(f) = &f {
            f(e, &format!("{who} via the UI program: {d}"));
        }
    })
}

/// The three words `locality_label` answers; any other word from the wire is the least private one.
const PLACES: [&str; 3] = ["on this computer", "on the network", "on the internet"];

fn place_word(w: &str) -> &'static str {
    PLACES.iter().find(|p| **p == w).copied().unwrap_or("on the internet")
}

/// The state file of a saved Autopilot run, below the workspace folder.
const AUTOPILOT_REL: &str = ".iyakki/autopilot.json";
const MAX_REQUEST: usize = 4000;
const MAX_STACK: usize = 100;
const NEEDS_FULL: &str = "running the workspace's tests needs a full terminal: ask an administrator to give this account the full terminal level";
const NO_WORKSPACE: &str = "that workspace is not in your list of workspaces";
const TAGS_KEEP: Duration = Duration::from_secs(5);

/// What `pf_preflight` answers (a `Preflight` has no wire form; the option is a list of none or one).
#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
pub struct WirePreflight {
    pub kind: String,
    pub name: String,
    pub version: String,
    pub problems: Vec<String>,
    pub warnings: Vec<String>,
    pub tests: Vec<bool>,
    pub changelog_has_version: bool,
}

impl From<Preflight> for WirePreflight {
    fn from(p: Preflight) -> Self {
        WirePreflight { kind: p.kind, name: p.name, version: p.version, problems: p.problems, warnings: p.warnings, tests: p.tests.into_iter().collect(), changelog_has_version: p.changelog_has_version }
    }
}

impl From<WirePreflight> for Preflight {
    fn from(p: WirePreflight) -> Self {
        Preflight { kind: p.kind, name: p.name, version: p.version, problems: p.problems, warnings: p.warnings, tests: p.tests.first().copied(), changelog_has_version: p.changelog_has_version }
    }
}

/// What `tile_run_tests` answers.
#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
pub struct WireTestReport {
    pub passed: usize,
    pub failed: usize,
    pub lines: Vec<String>,
}

/// A workspace id or name from the screen: at most 64 characters, no control character, not empty.
pub fn ws_word_ok(w: &str) -> bool {
    !w.is_empty() && w.chars().count() <= 64 && !w.chars().any(char::is_control)
}

/// The word of the screen as it goes into an audit line: cut and without control characters.
fn audit_word(w: &str) -> String {
    w.chars().filter(|c| !c.is_control()).take(40).collect()
}

/// A feature file name is a plain file name.
pub fn features_ok(f: &str) -> bool {
    !f.is_empty() && f.len() <= 100 && !f.contains(['/', '\\', '\0']) && f != "." && f != ".." && !f.chars().any(char::is_control)
}

/// The workspace the screen names (an id the core gave, or a name) in the account's own registry: the real folder and the workspace's name, refused when it is not in
/// the list, when the folder is gone, when it is a folder no workspace may be, or when it is outside what the account may read (or, for `write`, write). Shared by
/// `CoreHelpersB4` and the board runner (`served_runner.rs`, F-SDK-6201). No sentence repeats a folder.
pub(crate) fn resolve_workspace(svc: &dyn ServicesHandle, scope: &Option<Arc<dyn iyakki_core_api::FileScope>>, me: &str, reg: &Registry<'_>, word: &str, write: bool) -> Result<(PathBuf, String), String> {
    if !ws_word_ok(word) {
        return Err("a workspace is named by the id or the name this core gave: at most 64 characters, no control character".into());
    }
    let list = WsRegistry::load(svc.dir(), me);
    let w = list.items.iter().find(|w| w.id == word).or_else(|| list.items.iter().find(|w| w.name.eq_ignore_ascii_case(word))).ok_or(NO_WORKSPACE)?;
    let root = std::fs::canonicalize(w.root_path()).map_err(|_| "that workspace folder is not there any more".to_string())?;
    crate::served_workspace_locks::root_ok(&root)?;
    let scope = ServedParts::need(scope, "file rules")?;
    let policy = reg.policy_of(me)?;
    if write {
        scope.check_write(&policy, me, &root).map_err(|_| "that workspace is outside the folders your account may write".to_string())?;
    } else {
        scope.check_read(&policy, me, &root).map_err(|_| "that workspace is outside the folders your account may read".to_string())?;
    }
    Ok((root, w.name.clone()))
}

/// The core's end: the real helpers as the root object `CoreHelpersB4`.
pub(crate) fn serve_helpers_b4_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_helpers_b4" => ServedParts::need(&root.parts.helpers_b4, "helpers of the camera, voice and chat pages").and_then(|facet| ser(&reg.add(Obj::Served(Arc::new(HelpersObj { facet, svc: root.svc.clone(), scope: root.parts.file_scope.clone(), ring: Mutex::new(None), probing: AtomicBool::new(false) }))))),
        _ => return None,
    })
}

struct HelpersObj {
    facet: Arc<dyn HelpersB4>,
    svc: Arc<dyn ServicesHandle>,
    scope: Option<Arc<dyn iyakki_core_api::FileScope>>,
    /// The alarm sound this connection started (`calendar_ring_*`): one at a time, stopped when the connection lets go of the object.
    ring: Mutex<Option<Box<dyn iyakki_shared::voicedesk::Playback>>>,
    /// The Doctor's slow reads run one at a time per connection (they open sockets); a second call while one runs is refused in words.
    probing: AtomicBool,
}

impl Drop for HelpersObj {
    /// The alarm sound stops with the connection or the sign-out (how to remove: delete this impl and the `ring` field).
    fn drop(&mut self) {
        if let Some(mut p) = lock(&self.ring).take() {
            p.stop();
        }
    }
}

/// Sets `probing` back to false when the slow reads end, however they end.
struct ProbeGuard<'a>(&'a AtomicBool);
impl Drop for ProbeGuard<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// The wire form of the radio languages: (name, [(station, address)]).
type WireLanguage = (String, Vec<(String, String)>);

impl HelpersObj {
    /// The workspace the screen names (an id the core gave, or a name) in the registry of the account of the connection: the real folder and the
    /// workspace's name. Refused when it is not in the account's list, when the folder is gone, or when it is outside what the account may read (or,
    /// for `write`, write). No sentence repeats a folder.
    fn workspace(&self, reg: &Registry<'_>, me: &str, word: &str, write: bool, call: &str) -> Result<(PathBuf, String), String> {
        let r = self.workspace_inner(me, reg, word, write);
        if r.is_err() {
            audit(reg, "helpers.workspace", me, &format!("{call} refused for the workspace \"{}\"", audit_word(word)));
        }
        r
    }

    fn workspace_inner(&self, me: &str, reg: &Registry<'_>, word: &str, write: bool) -> Result<(PathBuf, String), String> {
        resolve_workspace(&*self.svc, &self.scope, me, reg, word, write)
    }

    /// Running the workspace's tests: the full terminal level, as `CoreExec`.
    fn full_terminal(reg: &Registry<'_>, me: &str) -> Result<(), String> {
        if reg.policy_of(me)?.cli == iyakki_sec::policy::CliLevel::Full {
            Ok(())
        } else {
            Err(NEEDS_FULL.into())
        }
    }
}

impl Served for HelpersObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "provider_plain_error" => {
                let (provider, raw): (String, String) = de(a)?;
                acting(reg)?;
                if provider.len() > MAX_PROVIDER || raw.len() > MAX_RAW {
                    return Err(TOO_LONG.into());
                }
                ser(&self.facet.provider_plain_error(&provider, &raw))
            }
            "locality_label" => {
                let (url,): (String,) = de(a)?;
                acting(reg)?;
                if url.len() > MAX_URL {
                    return Err(TOO_LONG.into());
                }
                ser(&self.facet.locality_label(&url))
            }
            "speech_server_of" => {
                let (url,): (String,) = de(a)?;
                acting(reg)?;
                if url.len() > MAX_URL {
                    return Err(TOO_LONG.into());
                }
                ser(&self.facet.speech_server_of(&url))
            }
            "data_tab_context" => {
                // the account of the connection, never a name the screen sends
                let me = acting(reg)?;
                ser(&self.facet.data_tab_context(&me).into_iter().collect::<Vec<String>>())
            }
            "camera_sign_names" => {
                acting(reg)?;
                ser(&self.facet.camera_sign_names(self.svc.dir()))
            }
            "touch_panel_names" => {
                acting(reg)?;
                ser(&self.facet.touch_panel_names(Path::new(SYS)))
            }
            "touch_probe" => {
                let (level,): (u8,) = de(a)?;
                let me = acting(reg)?;
                administrator(reg, &me)?;
                let said = self.facet.touch_probe(Path::new(SYS), level);
                audit(reg, "helpers.touch", &me, &format!("probe at step {level}"));
                ser(&said)
            }
            "touch_reset_now" => {
                let me = acting(reg)?;
                administrator(reg, &me)?;
                // the uptime is the core's own, never the screen's
                let said = self.facet.touch_reset_now(self.facet.uptime_secs());
                audit(reg, "helpers.touch", &me, "reset the touch screen");
                ser(&said)
            }
            "vault_pending_list" => {
                // only the rows of this account: names of what waits, never where the secret is
                let me = acting(reg)?;
                ser(&self.facet.vault_pending_list(self.svc.dir()).into_iter().filter(|p| p.0 == me).collect::<Vec<_>>())
            }
            "voicepack_delete_local_model" => {
                let (model,): (String,) = de(a)?;
                let me = acting(reg)?;
                administrator(reg, &me)?;
                if !name_ok(&model) {
                    return Err(BAD_NAME.into());
                }
                let r = self.facet.voicepack_delete_local_model(&model);
                audit(reg, "helpers.voicepack", &me, &format!("delete model {model}: {}", done(&r)));
                r?;
                ser(&())
            }
            "camera_stop_all_signs" => {
                // the cameras of the account of the connection, never of a user the screen names
                let me = acting(reg)?;
                let n = self.facet.camera_stop_all_signs(self.svc.dir(), &me);
                audit(reg, "helpers.camera", &me, &format!("stopped {n} recordings and watches"));
                ser(&n)
            }
            "uptime_secs" => {
                acting(reg)?;
                ser(&self.facet.uptime_secs())
            }
            "upnp_start_for" => {
                let me = acting(reg)?;
                administrator(reg, &me)?;
                let r = self.facet.upnp_start_for(self.svc.dir(), &me, line_for(reg, &me));
                audit(reg, "helpers.media_server", &me, &format!("switch on: {}", done(&r)));
                ser(&r?)
            }
            "upnp_serve_share_folders" => {
                // read only, of the account of the connection and the core's own data folder: never of a user or folder the screen names
                let me = acting(reg)?;
                ser(&self.facet.upnp_serve_share_folders(self.svc.dir(), &me))
            }
            "upnp_subscribers" => {
                let me = acting(reg)?;
                ser(&self.facet.upnp_subscribers(&me))
            }
            "cast_find" => {
                let me = acting(reg)?;
                administrator(reg, &me)?;
                let r = self.facet.cast_find();
                audit(reg, "helpers.cast", &me, &format!("look for players: {}", done(&r)));
                ser(&r?)
            }
            "cast_items" => {
                let me = acting(reg)?;
                ser(&self.facet.cast_items(&me))
            }
            "cast_play" => {
                let (name, item): (String, String) = de(a)?;
                let me = acting(reg)?;
                administrator(reg, &me)?;
                if !name_ok(&name) || !name_ok(&item) {
                    return Err(BAD_NAME.into());
                }
                let r = self.facet.cast_play(&me, &name, &item);
                audit(reg, "helpers.cast", &me, &format!("play {item} on {name}: {}", done(&r)));
                ser(&r?)
            }
            "cast_stop" => {
                let (name,): (String,) = de(a)?;
                let me = acting(reg)?;
                administrator(reg, &me)?;
                if !name_ok(&name) {
                    return Err(BAD_NAME.into());
                }
                let r = self.facet.cast_stop(&name);
                audit(reg, "helpers.cast", &me, &format!("stop {name}: {}", done(&r)));
                ser(&r?)
            }
            "cast_move" => {
                let (name, action, secs): (String, String, i64) = de(a)?;
                let me = acting(reg)?;
                administrator(reg, &me)?;
                if !name_ok(&name) {
                    return Err(BAD_NAME.into());
                }
                if !move_ok(&action, secs) {
                    return Err("The move is pause, resume, by or to, with at most a day of seconds.".into());
                }
                let r = self.facet.cast_move(&name, &action, secs);
                audit(reg, "helpers.cast", &me, &format!("{action} on {name}: {}", done(&r)));
                ser(&r?)
            }
            "cast_progress" => {
                let (name,): (String,) = de(a)?;
                acting(reg)?;
                if !name_ok(&name) {
                    return Err(BAD_NAME.into());
                }
                // no Option on the wire: the position is a list of none or one
                ser(&self.facet.cast_progress(&name).map(|(line, at)| (line, at.into_iter().collect::<Vec<u64>>()))?)
            }
            "datasci_state" => {
                acting(reg)?;
                ser(&self.facet.datasci_state(self.svc.dir()))
            }
            "datasci_verify" => {
                let me = acting(reg)?;
                administrator(reg, &me)?;
                let r = self.facet.datasci_verify(self.svc.dir(), &me);
                audit(reg, "helpers.datasci", &me, &format!("verify the toolkit: {}", done(&r)));
                ser(&r?)
            }
            "workspace_tags" => {
                // the account's own list: id, name and a one-way tag of the folder, never the folder
                let me = acting(reg)?;
                let list = WsRegistry::load(self.svc.dir(), &me);
                ser(&list.items.iter().map(|w| (w.id.clone(), w.name.clone(), root_tag(&w.root_path()))).collect::<Vec<_>>())
            }
            "autopilot_saved" => {
                let (ws,): (String,) = de(a)?;
                let me = acting(reg)?;
                let (root, _) = self.workspace(reg, &me, &ws, false, "autopilot_saved")?;
                // the state file is the one place below the workspace; a link that leads out of it is not followed
                let file = root.join(AUTOPILOT_REL);
                let inside = std::fs::canonicalize(&file).map(|f| f.starts_with(&root)).unwrap_or(false);
                let saved = if inside { self.facet.autopilot_saved(&file) } else { None };
                ser(&saved.map(|s| (s.status, s.goal, s.step, s.reason)).into_iter().collect::<Vec<_>>())
            }
            "pf_preflight" => {
                let (ws,): (String,) = de(a)?;
                let me = acting(reg)?;
                Self::full_terminal(reg, &me)?;
                let (root, name) = self.workspace(reg, &me, &ws, true, "pf_preflight")?;
                let p = self.facet.pf_preflight(&root);
                audit(reg, "helpers.workspace", &me, &format!("publish check of {name}: {} problems", p.problems.len()));
                ser(&WirePreflight::from(p))
            }
            "pf_header_hint" => {
                let (ws,): (String,) = de(a)?;
                let me = acting(reg)?;
                let (root, _) = self.workspace(reg, &me, &ws, false, "pf_header_hint")?;
                ser(&self.facet.pf_header_hint(&root).into_iter().collect::<Vec<String>>())
            }
            "tile_run_tests" => {
                let (ws,): (String,) = de(a)?;
                let me = acting(reg)?;
                Self::full_terminal(reg, &me)?;
                let (root, name) = self.workspace(reg, &me, &ws, true, "tile_run_tests")?;
                let r = self.facet.tile_run_tests(&root);
                let said = match &r {
                    Ok(t) => format!("{} passed, {} failed", t.passed, t.failed),
                    Err(_) => "could not run".to_string(),
                };
                audit(reg, "helpers.workspace", &me, &format!("tests of {name}: {said}"));
                let t = r?;
                ser(&WireTestReport { passed: t.passed, failed: t.failed, lines: t.lines })
            }
            "workspace_prompt" => {
                let (ws, features): (String, String) = de(a)?;
                let me = acting(reg)?;
                if !features_ok(&features) {
                    return Err("the features file is a plain file name".into());
                }
                let (root, name) = self.workspace(reg, &me, &ws, false, "workspace_prompt")?;
                // the name is the registry's, and no cluster profile comes from the screen
                ser(&self.facet.workspace_prompt(&name, &root, &features, None))
            }
            "project_pinned_skills" => {
                let (ws, stack, request): (String, String, String) = de(a)?;
                let me = acting(reg)?;
                if stack.len() > MAX_STACK || request.len() > MAX_REQUEST {
                    return Err(TOO_LONG.into());
                }
                let (root, _) = self.workspace(reg, &me, &ws, false, "project_pinned_skills")?;
                ser(&self.facet.project_pinned_skills(&root, &stack, &request))
            }
            // ---- lane CA2 (2026-12-02, D-1202-9): the last four calls of HelpersB4, each as a named call
            "sound_outputs" => {
                // a read of what the kernel lists; no name, folder or device command from the screen
                acting(reg)?;
                ser(&self.facet.sound_outputs())
            }
            "radio_languages" => {
                acting(reg)?;
                let list: Vec<WireLanguage> = self.facet.radio_languages().iter().map(|l| (l.name.to_string(), l.stations.iter().map(|(n, u)| (n.to_string(), u.to_string())).collect())).collect();
                ser(&list)
            }
            "doctor_slow_probe" => {
                // The screen sends nothing: the servers come from the core's own provider settings, the developer port from the core's own developer
                // mode and the audit lines from the core's own audit (the old call took all three from the caller; the stricter choice is to drop them).
                let me = acting(reg)?;
                if self.probing.swap(true, Ordering::SeqCst) {
                    return Err("a check of the network and the model servers is already running: wait for it".into());
                }
                let _guard = ProbeGuard(&self.probing);
                let recent: Arc<dyn Fn(usize) -> Vec<String> + Send + Sync> = match reg.side().audit_recent {
                    Some(f) => f,
                    None => Arc::new(|_| Vec::new()),
                };
                let input = self.svc.b5().doctor_slow_input(recent);
                let out = self.facet.doctor_slow_probe(input);
                audit(reg, "helpers.doctor", &me, &format!("slow reads: {} model servers did not answer", out.models_unreachable.len()));
                ser(&out)
            }
            "calendar_ring" => {
                // the sound of an alarm on the core's own speaker command (the account's voice settings); the screen names no program
                let me = acting(reg)?;
                let mut held = lock(&self.ring);
                if let Some(p) = held.as_mut() {
                    if p.is_playing() {
                        return ser(&true);
                    }
                }
                let cmd = self.svc.voice_settings().play_cmd;
                let r = self.facet.calendar_ring(&cmd);
                audit(reg, "helpers.calendar-ring", &me, &format!("alarm sound: {}", done(&r)));
                *held = Some(r?);
                ser(&true)
            }
            "calendar_ring_playing" => {
                acting(reg)?;
                ser(&lock(&self.ring).as_mut().is_some_and(|p| p.is_playing()))
            }
            "calendar_ring_stop" => {
                acting(reg)?;
                if let Some(mut p) = lock(&self.ring).take() {
                    p.stop();
                }
                ser(&true)
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The helpers as the program has them: asked from the core. Every other method of `HelpersB4` stays the trait default.
pub struct RemoteHelpersB4 {
    rpc: Rpc,
    obj: u64,
    sign: Mutex<Option<(Instant, Vec<String>)>>,
    places: Mutex<HashMap<String, &'static str>>,
    /// The (id, tag) of the account's workspaces, kept for a few seconds.
    tags: Mutex<Option<(Instant, Vec<(String, String)>)>>,
    /// The radio languages of the core, kept once per connection (the trait wants a `'static` list; a few kilobytes, never changed).
    languages: std::sync::OnceLock<&'static [iyakki_tile_api::radio::Language]>,
}

impl RemoteHelpersB4 {
    /// Ask the core for its object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteHelpersB4>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_helpers_b4", json!([]))?;
        Ok(Arc::new(RemoteHelpersB4 { rpc: rpc.clone(), obj, sign: Mutex::new(None), places: Mutex::new(HashMap::new()), tags: Mutex::new(None), languages: std::sync::OnceLock::new() }))
    }
}

impl Drop for RemoteHelpersB4 {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl RemoteHelpersB4 {
    /// The id the core gave to the workspace whose folder this is, found by the folder's tag. No path is sent: a folder that is none of the
    /// account's workspaces has no id and the call keeps its quiet default.
    fn workspace_id(&self, root: &Path) -> Option<String> {
        let tag = root_tag(root);
        for fresh in [false, true] {
            let list = {
                let mut k = lock(&self.tags);
                if fresh || !k.as_ref().is_some_and(|(at, _)| at.elapsed() < TAGS_KEEP) {
                    let got = self.rpc.call::<Vec<(String, String, String)>>(IFACE, self.obj, "workspace_tags", json!([])).ok()?;
                    *k = Some((Instant::now(), got.into_iter().map(|(id, _, t)| (id, t)).collect()));
                }
                k.as_ref().map(|(_, v)| v.clone()).unwrap_or_default()
            };
            if let Some((id, _)) = list.into_iter().find(|(_, t)| *t == tag) {
                return Some(id);
            }
        }
        None
    }

    fn call_in<T: serde::de::DeserializeOwned>(&self, root: &Path, method: &str, more: Vec<Value>) -> Result<T, String> {
        let id = self.workspace_id(root).ok_or_else(|| NO_WORKSPACE.to_string())?;
        let mut args = vec![json!(id)];
        args.extend(more);
        self.rpc.call::<T>(IFACE, self.obj, method, Value::Array(args))
    }
}

impl HelpersB4 for RemoteHelpersB4 {
    /// The workspace folder is the one the state file lies in (`<folder>/.iyakki/autopilot.json`); the file itself is the core's to find.
    fn autopilot_saved(&self, state_path: &Path) -> Option<ApSaved> {
        if !state_path.ends_with(AUTOPILOT_REL) {
            return None;
        }
        let root = state_path.parent()?.parent()?;
        let v = self.call_in::<Vec<(String, String, usize, String)>>(root, "autopilot_saved", vec![]).ok()?;
        v.into_iter().next().map(|(status, goal, step, reason)| ApSaved { status, goal, step, reason })
    }

    fn pf_preflight(&self, dir: &Path) -> Preflight {
        self.call_in::<WirePreflight>(dir, "pf_preflight", vec![]).map(Preflight::from).unwrap_or_default()
    }

    fn pf_header_hint(&self, dir: &Path) -> Option<String> {
        self.call_in::<Vec<String>>(dir, "pf_header_hint", vec![]).ok()?.into_iter().next()
    }

    fn tile_run_tests(&self, dir: &Path) -> Result<TestReport, String> {
        self.call_in::<WireTestReport>(dir, "tile_run_tests", vec![]).map(|t| TestReport { passed: t.passed, failed: t.failed, lines: t.lines })
    }

    /// The name and the cluster profile are dropped: the core uses the registry's name and adds no cluster line.
    fn workspace_prompt(&self, _name: &str, root: &Path, features_file: &str, _cluster: Option<(&iyakki_shared::devcluster::ClusterProfile, &str)>) -> String {
        self.call_in::<String>(root, "workspace_prompt", vec![json!(features_file)]).unwrap_or_default()
    }

    fn project_pinned_skills(&self, root: &Path, stack_override: &str, request: &str) -> Vec<String> {
        self.call_in::<Vec<String>>(root, "project_pinned_skills", vec![json!(stack_override), json!(request)]).unwrap_or_default()
    }

    /// An answer that does not come is the raw text, as the trait default.
    fn provider_plain_error(&self, provider: &str, raw: &str) -> String {
        self.rpc.call::<String>(IFACE, self.obj, "provider_plain_error", json!([provider, raw])).unwrap_or_else(|_| raw.to_string())
    }

    /// An answer that does not come is the least private place.
    fn locality_label(&self, url: &str) -> &'static str {
        if let Some(p) = lock(&self.places).get(url) {
            return p;
        }
        match self.rpc.call::<String>(IFACE, self.obj, "locality_label", json!([url])) {
            Ok(w) => {
                let p = place_word(&w);
                let mut places = lock(&self.places);
                if places.len() >= PLACES_MAX {
                    places.clear();
                }
                places.insert(url.to_string(), p);
                p
            }
            Err(_) => "on the internet",
        }
    }

    fn speech_server_of(&self, url: &str) -> String {
        self.rpc.call::<String>(IFACE, self.obj, "speech_server_of", json!([url])).unwrap_or_else(|_| url.to_string())
    }

    /// The user is dropped: the core uses the account of the connection.
    fn data_tab_context(&self, _user: &str) -> Option<String> {
        self.rpc.call::<Vec<String>>(IFACE, self.obj, "data_tab_context", json!([])).ok()?.into_iter().next()
    }

    /// The folder is dropped: the core uses its own.
    fn camera_sign_names(&self, _data: &Path) -> Vec<String> {
        let mut last = lock(&self.sign);
        if let Some((at, v)) = &*last {
            if at.elapsed() < SIGN_KEEP {
                return v.clone();
            }
        }
        let v = self.rpc.call::<Vec<String>>(IFACE, self.obj, "camera_sign_names", json!([])).unwrap_or_default();
        *last = Some((Instant::now(), v.clone()));
        v
    }

    fn touch_panel_names(&self, _sys: &Path) -> Vec<String> {
        self.rpc.call::<Vec<String>>(IFACE, self.obj, "touch_panel_names", json!([])).unwrap_or_default()
    }

    /// The core's own words, a refusal included.
    fn touch_probe(&self, _sys: &Path, level: u8) -> String {
        self.rpc.call::<String>(IFACE, self.obj, "touch_probe", json!([level])).unwrap_or_else(|e| e)
    }

    /// The uptime is dropped: the core uses its own.
    fn touch_reset_now(&self, _uptime_secs: u64) -> String {
        self.rpc.call::<String>(IFACE, self.obj, "touch_reset_now", json!([])).unwrap_or_else(|e| e)
    }

    /// The folder is dropped; the rows are the account's own.
    fn vault_pending_list(&self, _data: &Path) -> Vec<(String, String)> {
        self.rpc.call::<Vec<(String, String)>>(IFACE, self.obj, "vault_pending_list", json!([])).unwrap_or_default()
    }

    fn voicepack_delete_local_model(&self, model: &str) -> Result<(), String> {
        self.rpc.call::<Value>(IFACE, self.obj, "voicepack_delete_local_model", json!([model])).map(|_| ())
    }

    /// The folder and the user are dropped: the core uses its own and the account of the connection.
    fn camera_stop_all_signs(&self, _data: &Path, _user: &str) -> usize {
        *lock(&self.sign) = None;
        self.rpc.call::<usize>(IFACE, self.obj, "camera_stop_all_signs", json!([])).unwrap_or(0)
    }

    fn uptime_secs(&self) -> u64 {
        self.rpc.call::<u64>(IFACE, self.obj, "uptime_secs", json!([])).unwrap_or(u64::MAX / 2)
    }

    /// The folder, the user and the audit closure are dropped: the core uses its own and writes the audit line itself.
    fn upnp_start_for(&self, _data_dir: &Path, _user: &str, _audit: AuditLineB4) -> Result<String, String> {
        self.rpc.call::<String>(IFACE, self.obj, "upnp_start_for", json!([]))
    }

    /// The folder and the user are dropped: the core uses its own and the account of the connection.
    fn upnp_serve_share_folders(&self, _data_dir: &Path, _user: &str) -> Vec<PathBuf> {
        self.rpc.call::<Vec<PathBuf>>(IFACE, self.obj, "upnp_serve_share_folders", json!([])).unwrap_or_default()
    }

    fn upnp_subscribers(&self, _user: &str) -> (String, Vec<(String, String, i64)>) {
        self.rpc.call::<(String, Vec<(String, String, i64)>)>(IFACE, self.obj, "upnp_subscribers", json!([])).unwrap_or_default()
    }

    fn cast_find(&self) -> Result<Vec<String>, String> {
        self.rpc.call::<Vec<String>>(IFACE, self.obj, "cast_find", json!([]))
    }

    fn cast_items(&self, _user: &str) -> Vec<(String, String, bool)> {
        self.rpc.call::<Vec<(String, String, bool)>>(IFACE, self.obj, "cast_items", json!([])).unwrap_or_default()
    }

    fn cast_play(&self, _user: &str, name: &str, item: &str) -> Result<String, String> {
        self.rpc.call::<String>(IFACE, self.obj, "cast_play", json!([name, item]))
    }

    fn cast_stop(&self, name: &str) -> Result<String, String> {
        self.rpc.call::<String>(IFACE, self.obj, "cast_stop", json!([name]))
    }

    fn cast_move(&self, name: &str, action: &str, secs: i64) -> Result<String, String> {
        self.rpc.call::<String>(IFACE, self.obj, "cast_move", json!([name, action, secs]))
    }

    fn cast_progress(&self, name: &str) -> Result<(String, Option<u64>), String> {
        self.rpc.call::<(String, Vec<u64>)>(IFACE, self.obj, "cast_progress", json!([name])).map(|(line, at)| (line, at.first().copied()))
    }

    fn datasci_state(&self, _data_dir: &Path) -> (String, String) {
        self.rpc.call::<(String, String)>(IFACE, self.obj, "datasci_state", json!([])).unwrap_or(("none".into(), String::new()))
    }

    fn datasci_verify(&self, _data_dir: &Path, _user: &str) -> Result<String, String> {
        self.rpc.call::<String>(IFACE, self.obj, "datasci_verify", json!([]))
    }

    /// The list is the core's own. A failed call keeps the trait default (an empty list) and is asked again next time.
    fn sound_outputs(&self) -> Vec<iyakki_shared::audioout::Output> {
        self.rpc.call::<Vec<iyakki_shared::audioout::Output>>(IFACE, self.obj, "sound_outputs", json!([])).unwrap_or_default()
    }

    /// The trait wants a `'static` list: the core's list is kept once per connection.
    fn radio_languages(&self) -> &'static [iyakki_tile_api::radio::Language] {
        let kept = &self.languages;
        if let Some(k) = kept.get() {
            return k;
        }
        match self.rpc.call::<Vec<WireLanguage>>(IFACE, self.obj, "radio_languages", json!([])) {
            Ok(list) if !list.is_empty() => {
                let langs: Vec<iyakki_tile_api::radio::Language> = list
                    .into_iter()
                    .map(|(name, stations)| {
                        let stations: Vec<(&'static str, &'static str)> = stations.into_iter().map(|(n, u)| (&*Box::leak(n.into_boxed_str()), &*Box::leak(u.into_boxed_str()))).collect();
                        iyakki_tile_api::radio::Language { name: Box::leak(name.into_boxed_str()), stations: Box::leak(stations.into_boxed_slice()) }
                    })
                    .collect();
                kept.get_or_init(|| Box::leak(langs.into_boxed_slice()))
            }
            _ => &[],
        }
    }

    /// The input is dropped (the servers, the audit reader and the developer port): the core reads its own. A refusal or a lost core is the quiet default.
    fn doctor_slow_probe(&self, _input: iyakki_shared::doctor_gather::SlowIn) -> iyakki_shared::doctor_gather::SlowOut {
        self.rpc.call::<iyakki_shared::doctor_gather::SlowOut>(IFACE, self.obj, "doctor_slow_probe", json!([])).unwrap_or_default()
    }

    /// The play command is dropped: the core plays the alarm on the speaker command of the account's voice settings. The answer is a handle that asks
    /// the core whether the sound still plays and stops it (and the core stops it when the connection ends).
    fn calendar_ring(&self, _play_cmd: &str) -> Result<Box<dyn iyakki_shared::voicedesk::Playback>, String> {
        self.rpc.call::<bool>(IFACE, self.obj, "calendar_ring", json!([]))?;
        Ok(Box::new(RingHandle { rpc: self.rpc.clone(), obj: self.obj }))
    }
}

/// The alarm sound of the core, as the screen holds it: every question goes to the core, which owns the sound.
struct RingHandle {
    rpc: Rpc,
    obj: u64,
}

impl iyakki_shared::voicedesk::Playback for RingHandle {
    fn is_playing(&mut self) -> bool {
        self.rpc.call::<bool>(IFACE, self.obj, "calendar_ring_playing", json!([])).unwrap_or(false)
    }
    fn wait(&mut self, timeout: Duration) -> bool {
        let end = Instant::now() + timeout;
        while self.is_playing() {
            if Instant::now() >= end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        true
    }
    fn stop(&mut self) {
        let _ = self.rpc.call::<bool>(IFACE, self.obj, "calendar_ring_stop", json!([]));
    }
}

impl Drop for RingHandle {
    /// A handle let go of silences the alarm (the screen dropped the ring: the old in-process player stopped the same way).
    fn drop(&mut self) {
        iyakki_shared::voicedesk::Playback::stop(self);
    }
}

/// What the program has when the core gives no such object: every answer is the trait default.
pub struct RefusingHelpersB4(pub String);

impl HelpersB4 for RefusingHelpersB4 {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_word_is_one_of_three_and_the_rest_is_the_internet() {
        assert_eq!(place_word("on this computer"), "on this computer");
        assert_eq!(place_word("on the network"), "on the network");
        assert_eq!(place_word("on the internet"), "on the internet");
        assert_eq!(place_word("anywhere"), "on the internet");
        assert_eq!(place_word(""), "on the internet");
    }

    #[test]
    fn a_name_from_the_screen_is_short_and_has_no_control_character() {
        assert!(name_ok("Living room TV"));
        assert!(name_ok("uuid:0001/item 7"));
        assert!(!name_ok(""));
        assert!(!name_ok("a\nb"));
        assert!(!name_ok("a\0b"));
        assert!(!name_ok(&"x".repeat(MAX_NAME + 1)));
        assert!(name_ok(&"x".repeat(MAX_NAME)));
    }

    #[test]
    fn a_workspace_word_longer_than_64_characters_is_refused_by_the_length_rule_and_the_limit_counts_characters() {
        assert!(ws_word_ok(&"x".repeat(64)));
        assert!(!ws_word_ok(&"x".repeat(65)));
        // a folder path with `/../x` after it is a word like any other: 65 characters are refused whatever the characters are
        let long = format!("/mnt/{}/../x", "d".repeat(55));
        assert_eq!(long.chars().count(), 65);
        assert!(!ws_word_ok(&long));
        // characters, not bytes: 64 two-byte letters are fine, 65 are not
        assert!(ws_word_ok(&"\u{e9}".repeat(64)));
        assert!(!ws_word_ok(&"\u{e9}".repeat(65)));
    }

    #[test]
    fn a_move_is_one_of_four_words_and_at_most_a_day() {
        for w in ["pause", "resume", "by", "to"] {
            assert!(move_ok(w, 0), "{w}");
        }
        assert!(move_ok("by", -30) && move_ok("to", 86_399) && move_ok("by", 86_400) && move_ok("by", -86_400));
        assert!(!move_ok("stop", 0));
        assert!(!move_ok("", 0));
        assert!(!move_ok("by", 86_401));
        assert!(!move_ok("by", i64::MIN));
    }

    #[test]
    fn the_touch_calls_read_the_cores_own_folder() {
        assert_eq!(SYS, "/sys");
        assert!(Path::new(SYS).is_absolute());
    }

    #[test]
    fn a_progress_position_is_a_list_of_none_or_one_on_the_wire() {
        let some: Vec<u64> = Some(42u64).into_iter().collect();
        let none: Vec<u64> = None::<u64>.into_iter().collect();
        assert_eq!(some.first().copied(), Some(42));
        assert_eq!(none.first().copied(), None);
        assert_eq!(serde_json::to_string(&("line", some)).unwrap(), r#"["line",[42]]"#);
    }

    #[test]
    fn a_refusal_word_is_the_same_for_every_result() {
        assert_eq!(done::<()>(&Ok(())), "done");
        assert_eq!(done::<()>(&Err("x".into())), "refused");
    }

    #[test]
    fn a_refusing_core_keeps_the_trait_defaults_of_the_second_batch() {
        let r = RefusingHelpersB4("not served".into());
        let p = Path::new("/");
        assert!(r.touch_panel_names(p).is_empty());
        assert!(r.touch_probe(p, 1).starts_with("unavailable"));
        assert!(r.touch_reset_now(5).starts_with("unavailable"));
        assert!(r.vault_pending_list(p).is_empty());
        assert!(r.voicepack_delete_local_model("m").is_err());
        assert_eq!(r.camera_stop_all_signs(p, "u"), 0);
        assert_eq!(r.uptime_secs(), u64::MAX / 2);
        let audit: AuditLineB4 = Arc::new(|_, _| {});
        assert!(r.upnp_start_for(p, "u", audit).is_err());
        assert!(r.upnp_subscribers("u").1.is_empty());
        assert!(r.upnp_serve_share_folders(p, "u").is_empty());
        assert!(r.cast_find().is_err() && r.cast_items("u").is_empty());
        assert!(r.cast_play("u", "n", "i").is_err() && r.cast_stop("n").is_err() && r.cast_move("n", "pause", 0).is_err() && r.cast_progress("n").is_err());
        assert_eq!(r.datasci_state(p).0, "none");
        assert!(r.datasci_verify(p, "u").is_err());
    }

    #[test]
    fn a_workspace_word_from_the_screen_is_short_and_plain() {
        assert!(ws_word_ok("w_0a1b2c3d") && ws_word_ok("My shop"));
        assert!(!ws_word_ok("") && !ws_word_ok("a\nb") && !ws_word_ok(&"x".repeat(65)));
        assert!(ws_word_ok(&"x".repeat(64)));
    }

    #[test]
    fn a_features_file_is_a_plain_file_name() {
        assert!(features_ok("FEATURES.md"));
        for bad in ["", "..", ".", "a/b", "../FEATURES.md", "/etc/passwd", "a\\b", "a\0b", "a\nb"] {
            assert!(!features_ok(bad), "{bad:?}");
        }
        assert!(!features_ok(&"f".repeat(101)));
    }

    #[test]
    fn the_audit_word_is_cut_and_has_no_control_character() {
        assert_eq!(audit_word("a\nb\x1b[31m"), "ab[31m");
        assert_eq!(audit_word(&"x".repeat(100)).len(), 40);
    }

    #[test]
    fn a_preflight_crosses_the_wire_whole_and_the_option_is_a_list() {
        let p = Preflight { kind: "tile".into(), name: "n".into(), version: "1.0".into(), problems: vec!["p".into()], warnings: vec![], tests: Some(false), changelog_has_version: true };
        let w = WirePreflight::from(p.clone());
        assert_eq!(w.tests, vec![false]);
        let json = serde_json::to_string(&w).unwrap();
        let back: WirePreflight = serde_json::from_str(&json).unwrap();
        assert_eq!(Preflight::from(back), p);
        assert_eq!(Preflight::from(WirePreflight::from(Preflight::default())), Preflight::default());
    }

    #[test]
    fn a_refusing_core_keeps_the_trait_defaults_of_the_workspace_calls() {
        let r = RefusingHelpersB4("not served".into());
        let d = Path::new("/nonexistent/ws");
        assert!(r.autopilot_saved(&d.join(".iyakki/autopilot.json")).is_none());
        assert_eq!(r.pf_preflight(d), Preflight::default());
        assert!(r.pf_header_hint(d).is_none() && r.tile_run_tests(d).is_err());
        assert!(r.workspace_prompt("n", d, "FEATURES.md", None).is_empty());
        assert!(r.project_pinned_skills(d, "", "x").is_empty());
    }

    #[test]
    fn a_refusing_core_keeps_the_trait_defaults() {
        let r = RefusingHelpersB4("not served".into());
        assert_eq!(r.provider_plain_error("p", "raw"), "raw");
        assert_eq!(r.locality_label("http://x"), "on the internet");
        assert_eq!(r.speech_server_of("http://x"), "http://x");
        assert!(r.data_tab_context("u").is_none());
        assert!(r.camera_sign_names(Path::new("/")).is_empty());
    }
}
