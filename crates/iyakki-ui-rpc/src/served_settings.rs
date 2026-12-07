//! The plain calls of `AgentSettings` over the UI socket (KI-1097): the time server rules of Settings > Time, the sign-out reset of the browser data timer,
//! and the file rules the Data page, the file pickers and the disks pages use (`scope_home_root`, `scope_resolve_for_write`, `scope_ensure_parent`,
//! `scope_explain_io`). Before this file the UI program answered the trait defaults: no time server was ever named valid, a home folder was the empty path
//! and an export or an error sentence came out empty. The object is `CoreSettings`, one per connection, made by the root call `core_settings`.
//!
//! Served (all 11 methods; the last three, `profilepolicy_clean_site`, `profilepolicy_reader_data_path` and `profilestore_holder_id`, on 2026-12-02 by lane K4; older text below says 7 of the 11): `ntp_servers_for`, `ntp_valid_server`, `profilepolicy_timer_reset`, `scope_home_root`, `scope_resolve_for_write`,
//! `scope_ensure_parent`, `scope_explain_io`. NOT served, named in `agent_facets_quiet.rs` with the reason: `installstartup_report` (writes into the
//! program's own live start-up registry), `profilepolicy_clean_site`, `profilepolicy_reader_data_path` and `profilestore_holder_id` (no page calls them).
//!
//! The rules, kept in this one file (the screen's own words are not trusted):
//! * Who: every call acts for the account signed in on the connection. Nobody signed in is refused in words.
//! * Folders: the screen names the data folder in none of them: the core uses its own (`svc.dir()`). A path the screen sends (`cwd`, a file to make the
//!   folder of) must be a full path without `..` or NUL, at most 4096 characters.
//! * Accounts: a user name the screen sends (`scope_home_root`, `profilepolicy_timer_reset`) must be a valid name and the account of the connection;
//!   an administrator (`manage_settings`, read from the core's accounts) may name another.
//! * Writing: the resolved file of `scope_resolve_for_write` and the file whose folder `scope_ensure_parent` makes must pass the core's own write rule
//!   for the account (`FileScope::check_write`), so a folder is never made in the core's own folders or in another account's home.
//! * Explaining an error: the core looks at the path (does it exist, is a part of it a file) only when the account may read or write it; otherwise it
//!   says the plain sentence without looking. The error crosses as its number and its text only.
//! * Audit: `settings.ensure-parent` and `settings.timer-reset` with the account and the outcome in words; never a path or a user the screen named.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use iyakki_agent_api::{AgentSettings, ServicesHandle};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreSettings";
const MAX_PATH: usize = 4096;
const MAX_WORD: usize = 256;
const MAX_ACTION: usize = 64;
const MAX_ERROR_TEXT: usize = 300;
const BAD_PATH: &str = "that is not a full path (it must start with / and have no .. in it)";
const BAD_WORD: &str = "that text is empty, too long or has control characters: this core does not accept it";
const NOT_YOU: &str = "that is another person's account: only an administrator may ask for it";

/// A full path from the screen: absolute, no `..`, no NUL, at most 4096 characters.
pub(crate) fn path_ok(text: &str) -> Result<PathBuf, String> {
    let p = Path::new(text);
    if text.len() > MAX_PATH || text.contains('\0') || !p.is_absolute() || p.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return Err(BAD_PATH.into());
    }
    Ok(p.to_path_buf())
}

/// A word from the screen (a server name, a verb): at most `max` bytes, no control character.
fn word_ok(text: &str, max: usize) -> bool {
    text.len() <= max && !text.chars().any(|c| c.is_control())
}

/// The error the screen had, rebuilt from its number and its text (the kind is the number's own when there is one).
pub(crate) fn error_from(code: Option<i32>, text: &str) -> std::io::Error {
    match code {
        Some(c) => std::io::Error::from_raw_os_error(c),
        None => std::io::Error::other(text.chars().filter(|c| !c.is_control()).take(MAX_ERROR_TEXT).collect::<String>()),
    }
}

/// The row of the start-up page that says what Quick install is doing (the same id as `iyakki_agent::installstartup::ID`; a test in iyakki-compose keeps the two equal).
pub const INSTALL_ROW: &str = "install";

/// A start-up state as two words for the wire: the kind and its text (the step, or the reason). The text is cut and has no control character.
pub(crate) fn startup_words(s: &iyakki_shared::startup::StartupState) -> (String, String) {
    use iyakki_shared::startup::StartupState as S;
    let clean = |t: &str| t.chars().filter(|c| !c.is_control()).take(MAX_ERROR_TEXT).collect::<String>();
    match s {
        S::Pending => ("pending".into(), String::new()),
        S::Starting { step } => ("starting".into(), clean(step)),
        S::Ready => ("ready".into(), String::new()),
        S::Failed(why) => ("failed".into(), clean(why)),
        S::Stopped => ("stopped".into(), String::new()),
        S::Disabled => ("disabled".into(), String::new()),
    }
}

/// The state of two wire words; a word nobody knows is the quiet row (`Disabled`), never a failure.
pub(crate) fn startup_of(word: &str, text: &str) -> iyakki_shared::startup::StartupState {
    use iyakki_shared::startup::StartupState as S;
    let text: String = text.chars().filter(|c| !c.is_control()).take(MAX_ERROR_TEXT).collect();
    match word {
        "pending" => S::Pending,
        "starting" => S::Starting { step: text },
        "ready" => S::Ready,
        "failed" => S::Failed(text),
        "stopped" => S::Stopped,
        _ => S::Disabled,
    }
}

/// The sentence for a path the account may not look at: no stat, no guess about what is there.
pub(crate) fn plain_sentence(e: &std::io::Error, path: &Path, action: &str) -> String {
    format!("cannot {action} {}: {e}", path.display())
}

/// The core's end: the real functions as the root object `CoreSettings`.
pub(crate) fn serve_settings_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_settings" => ServedParts::need(&root.parts.settings, "settings helpers").and_then(|facet| {
            let svc = root.svc.clone();
            let scope = root.parts.file_scope.clone();
            ser(&reg.add(Obj::Served(Arc::new(SettingsObj { facet, svc, scope }))))
        }),
        _ => return None,
    })
}

struct SettingsObj {
    facet: Arc<dyn AgentSettings>,
    svc: Arc<dyn ServicesHandle>,
    scope: Option<Arc<dyn iyakki_core_api::FileScope>>,
}

fn audit(reg: &Registry<'_>, call: &str, me: &str, outcome: &str) {
    if let Some(f) = reg.side().audit {
        f(&format!("settings.{call}"), &format!("{me} via the UI program: {outcome}"));
    }
}

impl SettingsObj {
    /// The user name the screen sent: valid, and the account of the connection unless that account is an administrator.
    fn user_for(reg: &Registry<'_>, me: &str, user: &str) -> Result<String, String> {
        if !iyakki_sec::policy::valid_username(user) {
            return Err("that is not a valid account name".into());
        }
        if user != me && !reg.admin_of(me)? {
            return Err(NOT_YOU.into());
        }
        Ok(user.to_string())
    }

    fn scope(&self) -> Result<Arc<dyn iyakki_core_api::FileScope>, String> {
        ServedParts::need(&self.scope, "file rules")
    }

    /// May the account write `path` by the core's rules?
    fn may_write(&self, reg: &Registry<'_>, me: &str, path: &Path) -> Result<(), String> {
        let policy = reg.policy_of(me)?;
        self.scope()?.check_write(&policy, me, path)
    }
}

impl Served for SettingsObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "ntp_servers_for" => {
                acting(reg)?;
                let (custom,): (String,) = de(a)?;
                if !word_ok(&custom, MAX_WORD) {
                    return Err(BAD_WORD.into());
                }
                ser(&self.facet.ntp_servers_for(&custom))
            }
            "ntp_valid_server" => {
                acting(reg)?;
                let (name,): (String,) = de(a)?;
                if !word_ok(&name, MAX_WORD) {
                    return ser(&false);
                }
                ser(&self.facet.ntp_valid_server(&name))
            }
            "profilepolicy_timer_reset" => {
                let me = acting(reg)?;
                let (user,): (String,) = de(a)?;
                let user = Self::user_for(reg, &me, &user)?;
                self.facet.profilepolicy_timer_reset(self.svc.dir(), &user);
                audit(reg, "timer-reset", &me, "the browser data timer was forgotten");
                ser(&true)
            }
            // F-SDK-7415 (lane K4): the last three. No page calls them yet, so each is the smallest safe form: the signed-in account only, the core's own data
            // folder (the screen's is dropped), names held to a valid account name that is the account of the connection unless it is an administrator.
            "profilepolicy_clean_site" => {
                acting(reg)?;
                let (site,): (String,) = de(a)?;
                if !word_ok(&site, MAX_WORD) {
                    return Err(BAD_WORD.into());
                }
                ser(&self.facet.profilepolicy_clean_site(&site))
            }
            "profilepolicy_reader_data_path" => {
                let me = acting(reg)?;
                let (user, file_user): (String, String) = de(a)?;
                // both names are account names (the file name carries `file_user`, so a path in it would leave the data folder); both are held to the same rule
                let user = Self::user_for(reg, &me, &user)?;
                let file_user = Self::user_for(reg, &me, &file_user)?;
                ser(&self.facet.profilepolicy_reader_data_path(self.svc.dir(), &user, &file_user))
            }
            "profilestore_holder_id" => {
                // the machine's own name for the sealed browser data claim: any signed-in account may read it (it is the host name the person already sees), the
                // data folder is the core's
                acting(reg)?;
                ser(&self.facet.profilestore_holder_id(self.svc.dir()))
            }
            "scope_home_root" => {
                let me = acting(reg)?;
                let (user,): (String,) = de(a)?;
                let user = Self::user_for(reg, &me, &user)?;
                ser(&self.facet.scope_home_root(&user, self.svc.dir()))
            }
            "scope_resolve_for_write" => {
                let me = acting(reg)?;
                let (cwd, input): (String, String) = de(a)?;
                let cwd = path_ok(&cwd)?;
                if input.len() > MAX_PATH || input.contains('\0') {
                    return Err(BAD_PATH.into());
                }
                let resolved = self.facet.scope_resolve_for_write(&cwd, &input)?;
                self.may_write(reg, &me, &resolved)?;
                ser(&Ok::<PathBuf, String>(resolved))
            }
            "scope_ensure_parent" => {
                let me = acting(reg)?;
                let (path,): (String,) = de(a)?;
                let path = path_ok(&path)?;
                if let Err(why) = self.may_write(reg, &me, &path) {
                    audit(reg, "ensure-parent", &me, "refused: the account may not write there");
                    return Err(why);
                }
                let r = self.facet.scope_ensure_parent(&path);
                audit(reg, "ensure-parent", &me, if r.is_ok() { "the folder is there" } else { "the folder could not be made" });
                ser(&r)
            }
            "scope_explain_io" => {
                let me = acting(reg)?;
                let (code, text, path, action): (Option<i32>, String, String, String) = de(a)?;
                let path = path_ok(&path)?;
                if action.is_empty() || !word_ok(&action, MAX_ACTION) {
                    return Err(BAD_WORD.into());
                }
                let e = error_from(code, &text);
                let policy = reg.policy_of(&me)?;
                let scope = self.scope()?;
                let may_look = scope.check_read(&policy, &me, &path).is_ok() || scope.check_write(&policy, &me, &path).is_ok();
                ser(&if may_look { self.facet.scope_explain_io(&e, &path, &action) } else { plain_sentence(&e, &path, &action) })
            }
            "installstartup_report" => {
                // The old call took the program's live start-up registry and the Quick install jobs from the caller. Now the screen sends nothing: the
                // core reads the installer jobs of the ACCOUNT OF THE CONNECTION (never of a name from the screen), works out the row on a scratch
                // registry of its own with the same function and answers the row's state as two words; the program puts it into its own registry.
                let me = acting(reg)?;
                let jobs = self.svc.b0().qi_install_jobs(&me);
                let scratch = iyakki_shared::startup::Registry::new(|| 0);
                self.facet.installstartup_report(&scratch, &jobs);
                ser(&startup_words(&scratch.state(INSTALL_ROW).unwrap_or(iyakki_shared::startup::StartupState::Disabled)))
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The settings helpers as the program has them: asks the core for the seven calls it serves; the other four keep the trait's defaults.
pub struct RemoteSettings {
    rpc: Rpc,
    obj: u64,
}

impl RemoteSettings {
    /// Ask the core for its settings object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteSettings>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_settings", json!([]))?;
        Ok(Arc::new(RemoteSettings { rpc: rpc.clone(), obj }))
    }

    fn ask<T: serde::de::DeserializeOwned>(&self, method: &str, args: Value) -> Result<T, String> {
        self.rpc.call::<T>(IFACE, self.obj, method, args)
    }
}

impl Drop for RemoteSettings {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

impl AgentSettings for RemoteSettings {
    fn ntp_servers_for(&self, custom: &str) -> Vec<String> {
        self.ask::<Vec<String>>("ntp_servers_for", json!([custom])).unwrap_or_else(|why| {
            eprintln!("iyakki-ui: time servers: {why}");
            Vec::new()
        })
    }

    fn ntp_valid_server(&self, s: &str) -> bool {
        self.ask::<bool>("ntp_valid_server", json!([s])).unwrap_or(false)
    }

    /// The data folder the caller passes is dropped: the core uses its own.
    fn profilepolicy_timer_reset(&self, _data: &Path, user: &str) {
        if let Err(why) = self.ask::<bool>("profilepolicy_timer_reset", json!([user])) {
            eprintln!("iyakki-ui: browser data timer: {why}");
        }
    }

    fn profilepolicy_clean_site(&self, s: &str) -> Result<String, String> {
        self.ask::<Result<String, String>>("profilepolicy_clean_site", json!([s]))?
    }

    /// The data folder the caller passes is dropped: the core uses its own. A refusal is `None` (the reader keeps nothing), the core's words go to the log.
    fn profilepolicy_reader_data_path(&self, _data: &Path, user: &str, file_user: &str) -> Option<PathBuf> {
        match self.ask::<Option<PathBuf>>("profilepolicy_reader_data_path", json!([user, file_user])) {
            Ok(p) => p,
            Err(why) => {
                eprintln!("iyakki-ui: the reader's data file: {why}");
                None
            }
        }
    }

    /// The data folder the caller passes is dropped: the core uses its own. A core that does not answer gives the empty name (no claim is made).
    fn profilestore_holder_id(&self, _data: &Path) -> String {
        self.ask::<String>("profilestore_holder_id", json!([])).unwrap_or_default()
    }

    fn scope_home_root(&self, user: &str, _data_dir: &Path) -> PathBuf {
        self.ask::<PathBuf>("scope_home_root", json!([user])).unwrap_or_else(|why| {
            eprintln!("iyakki-ui: home folder: {why}");
            PathBuf::new()
        })
    }

    fn scope_resolve_for_write(&self, cwd: &Path, input: &str) -> Result<PathBuf, String> {
        self.ask::<Result<PathBuf, String>>("scope_resolve_for_write", json!([cwd.display().to_string(), input]))?
    }

    fn scope_ensure_parent(&self, path: &Path) -> Result<(), String> {
        self.ask::<Result<(), String>>("scope_ensure_parent", json!([path.display().to_string()]))?
    }

    /// The jobs the caller passes are dropped: the core reads the installer jobs of the account of the connection. The state it answers goes into the
    /// registry the caller passes (the program's own); true when the row changed. A refusal or a lost core leaves the row as it was.
    fn installstartup_report(&self, reg: &iyakki_shared::startup::Registry, _jobs: &[iyakki_shared::jobs::Job]) -> bool {
        match self.ask::<(String, String)>("installstartup_report", json!([])) {
            Ok((word, text)) => reg.report(INSTALL_ROW, startup_of(&word, &text)),
            Err(_) => false,
        }
    }

    fn scope_explain_io(&self, e: &std::io::Error, path: &Path, action: &str) -> String {
        let args = json!([e.raw_os_error(), e.to_string().chars().take(MAX_ERROR_TEXT).collect::<String>(), path.display().to_string(), action]);
        self.ask::<String>("scope_explain_io", args).unwrap_or_else(|_| plain_sentence(e, path, action))
    }
}

/// What the program has when the core serves no settings helpers: the calls that can fail say why in words; the others keep the trait's defaults.
pub struct RefusingSettings(pub String);

impl AgentSettings for RefusingSettings {
    fn scope_resolve_for_write(&self, _cwd: &Path, _input: &str) -> Result<PathBuf, String> {
        Err(self.0.clone())
    }
    fn scope_ensure_parent(&self, _path: &Path) -> Result<(), String> {
        Err(self.0.clone())
    }
    fn scope_explain_io(&self, e: &std::io::Error, path: &Path, action: &str) -> String {
        plain_sentence(e, path, action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_from_the_screen_is_full_without_dots_or_nul() {
        assert!(path_ok("/home/ann/out.csv").is_ok());
        for bad in ["", "out.csv", "../x", "/a/../b", "/a/b\0c", &format!("/{}", "x".repeat(MAX_PATH))] {
            assert!(path_ok(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn a_word_has_no_control_character_and_a_limit() {
        assert!(word_ok("pool.ntp.org", MAX_WORD));
        assert!(word_ok("", MAX_WORD));
        assert!(!word_ok("a\nb", MAX_WORD));
        assert!(!word_ok(&"x".repeat(MAX_WORD + 1), MAX_WORD));
    }

    #[test]
    fn an_error_is_rebuilt_from_its_number_or_its_cut_text() {
        let e = error_from(Some(2), "ignored");
        assert_eq!(e.raw_os_error(), Some(2));
        let e = error_from(None, &format!("bad\u{7}{}", "y".repeat(1000)));
        assert!(e.raw_os_error().is_none());
        assert!(e.to_string().len() <= MAX_ERROR_TEXT && !e.to_string().contains('\u{7}'));
    }

    #[test]
    fn the_plain_sentence_names_the_action_and_the_error_and_looks_at_nothing() {
        let e = std::io::Error::from_raw_os_error(13);
        let s = plain_sentence(&e, Path::new("/nonexistent/secret"), "write");
        assert!(s.starts_with("cannot write /nonexistent/secret: "), "{s}");
    }

    #[test]
    fn a_start_up_state_goes_over_as_a_word_and_a_text_and_comes_back_the_same() {
        use iyakki_shared::startup::StartupState as S;
        for s in [S::Pending, S::Starting { step: "installing k3s (42%)".into() }, S::Ready, S::Failed("k3s did not install (exit 1)".into()), S::Stopped, S::Disabled] {
            let (w, t) = startup_words(&s);
            assert_eq!(startup_of(&w, &t), s);
        }
        // a word nobody knows is the quiet row, never a failure the person did not have
        assert_eq!(startup_of("exploded", "x"), S::Disabled);
        // a text from the core is cut and has no control character
        let (_, t) = startup_words(&S::Failed(format!("bad\u{7}{}", "y".repeat(1000))));
        assert!(t.len() <= MAX_ERROR_TEXT && !t.contains('\u{7}'));
    }

    #[test]
    fn the_refusing_end_fails_in_words_and_never_says_it_worked() {
        let r = RefusingSettings("no core".into());
        assert_eq!(r.scope_resolve_for_write(Path::new("/"), "x"), Err("no core".into()));
        assert_eq!(r.scope_ensure_parent(Path::new("/a/b")), Err("no core".into()));
        assert!(r.scope_explain_io(&std::io::Error::from_raw_os_error(2), Path::new("/a"), "read").starts_with("cannot read /a: "));
    }
}
