//! The core's end of the remote client mode picker (F-SDK-1424, docs/development/REMOTE-CLIENT-MODES-PLAN.md sections 7 and 8): what is ready on this
//! machine ([`CoreModeEnv`]), the book that keeps the choices ([`book`]), and the route `/modes` and the sign-in answer that carry the fallback banner
//! to the page. The rules themselves (the order, the banner words, the codes, the audit lines) are `iyakki_shared::remotemodes`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use iyakki_shared::remotemodes::{Code, Mode, ModeBook, ModeEnv, Readiness};
use iyakki_shellenv::ShellEnv;
use iyakki_websession::{Broker, PER_MACHINE, PER_PERSON};

/// Where the administrator puts the signed connect program (see [`crate::connectdl`]).
pub const DOWNLOAD_DIR: &str = "connect-download";

/// What this core knows about which modes it can serve.
pub struct CoreModeEnv {
    pub dir: PathBuf,
    pub store: iyakki_agent_api::UsersRef,
    pub audit: Arc<dyn iyakki_agent_api::AuditApi>,
    pub broker: Arc<Broker>,
    /// The browser front end is the caller (it is listening, whatever the status file says).
    pub serving: bool,
    /// The frame facet is built into this server.
    pub frame: bool,
    /// A dev build that draws a tab inside the core when the program is not running.
    pub inprocess: bool,
}

impl CoreModeEnv {
    fn remote_on(&self) -> Readiness {
        if self.serving || iyakki_shared::webaccess::read_status(&self.dir).listening {
            return Readiness::ready();
        }
        Readiness::not(Code::RemoteOff, "Serve this desktop to browsers is off, so no browser can reach any mode (Settings, Remote access)")
    }
}

impl ModeEnv for CoreModeEnv {
    fn readiness(&self, mode: Mode, who: &str) -> Readiness {
        let on = self.remote_on();
        if !on.ready {
            return on;
        }
        match mode {
            Mode::Pixel => {
                if !self.inprocess && !self.broker.ui_running() {
                    return Readiness::not(Code::UiProgramDown, "the program that draws the screen (iyakki-ui) is not running, so no picture can be made");
                }
                let open = self.broker.list();
                if !who.is_empty() && open.iter().filter(|(a, _, _)| a == who).count() >= PER_PERSON {
                    return Readiness::not(Code::TooManySessions, format!("you already have {PER_PERSON} browser windows open on this machine (the most); close one"));
                }
                if open.len() >= PER_MACHINE {
                    return Readiness::not(Code::TooManySessions, format!("this machine already serves {PER_MACHINE} browser windows (the most); try again when one has closed"));
                }
                Readiness::ready()
            }
            Mode::Frame => {
                if self.frame {
                    Readiness::ready()
                } else {
                    Readiness::not(Code::NotBuilt, "the frame is not built into this image")
                }
            }
            Mode::Browser => {
                if iyakki_shared::clientlink::enabled(&self.dir) {
                    Readiness::ready()
                } else {
                    Readiness::not(Code::RemoteOff, "client connections (experimental) are off (Settings, Remote access, Connect a client)")
                }
            }
        }
    }

    fn is_admin(&self, who: &str) -> bool {
        let mut s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.refresh();
        s.get(who).is_some_and(|u| u.policy().manage_settings)
    }

    fn audit(&self, who: &str, action: &str, detail: &str) {
        self.audit.record(who, action, detail);
    }
}

/// The book of this machine for the browser front end's routes (the server is listening, so "off" cannot be the answer).
pub fn book(env: &ShellEnv, dir: &Path, frame: bool) -> Arc<ModeBook> {
    Arc::new(ModeBook::open(dir, Arc::new(CoreModeEnv { dir: dir.to_path_buf(), store: env.store.clone(), audit: env.audit.clone(), broker: iyakki_websession::global(), serving: true, frame, inprocess: cfg!(feature = "inprocess-shell") })))
}

/// The book the program `iyakki-ui` reaches over the socket (served as `ClientModes`) and the chat tools read: the same rules, but "off" is read from the
/// listener's status file.
pub fn book_for_socket(env: &ShellEnv, dir: &Path) -> Arc<ModeBook> {
    let e = Arc::new(CoreModeEnv { dir: dir.to_path_buf(), store: env.store.clone(), audit: env.audit.clone(), broker: iyakki_websession::global(), serving: false, frame: true, inprocess: cfg!(feature = "inprocess-shell") });
    let r = e.clone();
    // the chat tools and the Settings page of this process read what is ready through the same answer
    iyakki_shared::remotemodes::install_readiness(Arc::new(move |m, who| r.readiness(m, who)));
    Arc::new(ModeBook::open(dir, e))
}

/// The JSON of `/modes` and of the picker (the status, and nothing that names another person).
pub fn json(book: &ModeBook, who: &str) -> serde_json::Value {
    serde_json::to_value(book.status(who)).unwrap_or(serde_json::Value::Null)
}

/// What a sign-in on the page `/` answers about the mode: the mode asked for (the page's own choice, else the person's, else the machine's), what is
/// served, the banner of a fallback and where the browser goes next.
pub fn sign_in_answer(book: &ModeBook, who: &str, asked: Option<Mode>) -> serde_json::Value {
    let requested = asked.unwrap_or_else(|| book.wanted(who));
    // the page `/` is the screen picture; the person's own browser mode is the connect program's page (`/connect`), so a plain page cannot be it
    let res = if requested == Mode::Browser {
        book.failed(who, Mode::Browser, Code::ConnectMissing, "the IYAKKI connect program is not in use")
    } else {
        book.resolve(who, Some(requested))
    };
    let redirect = (res.served == Some(Mode::Frame)).then_some("/frame/");
    serde_json::json!({
        "requested": requested.name(),
        "served": res.served.map(Mode::name),
        "banner": res.fallback.as_ref().map(|f| serde_json::json!({ "code": f.banner.code.as_str(), "text": f.banner.text, "action": f.banner.action })),
        "redirect": redirect,
        "experimental": iyakki_shared::remotemodes::EXPERIMENTAL,
    })
}
