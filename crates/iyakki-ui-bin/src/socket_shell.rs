//! The whole shell over the core's UI socket (F-SPLIT-03, feature `socket-shell`): `iyakki-ui --socket PATH` runs the launcher and every app against
//! remote objects of the core. What is installed here is what `iyakki_compose::wire()` installs for the in-process program, built from the socket:
//!
//! * the services of the shell (`RemoteServicesHandle`), the accounts (`UsersSrc` over the served `AccountsApi`) and the audit log (`AuditApi` root),
//! * the process-wide agent facade (`RemoteAgentApi`: the traits the core serves are remote, the rest answer their quiet defaults),
//! * the core handle (`SocketCore`: settings, vault status, flows, the assistant, the cameras, the sound (mixer, outputs, cues, sound route) and the app statuses are served),
//! * the host of the shell (`RemoteHost`: the core's own, asked over the socket: name, network, power, sleep and WebAssembly runs).
//!
//! The in-process agent never comes in: this module and the crates it uses are checked by `tests/no_agent.rs` to contain neither the agent nor the
//! core. A part the core does not serve answers quietly (D-SPLIT-03-QUIET); nothing answers with a made-up success.

use std::path::Path;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use iyakki_agent_api::ServicesHandle;
use iyakki_core_api::{Core, HostApi};
use iyakki_shell::shell::{RemoteParts, ShellEnv};
use iyakki_shell::wiring::CoreInputs;
use iyakki_ui_rpc::{RemoteAgentApi, RemoteServicesHandle};

use crate::{connect, NotReady};

/// The program's own resident memory in kB, from the kernel's line about this process (its own numbers, no device); 0 when it cannot be read.
fn own_memory_kb() -> u64 {
    // SAFETY: `sysconf` only reads a constant of the system.
    let page_kb = (unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(1024) as u64) / 1024;
    std::fs::read_to_string("/proc/self/statm").map_or(0, |t| iyakki_apps::nowait::resident_kb(&t, page_kb))
}

/// The host of a UI program is the core's own, asked over the socket (`RemoteServicesHandle::host`): the machine's name, network status, power,
/// sleep and WebAssembly runs. A core that has no host to serve answers like a machine that cannot (`can_power` is false) and the power cards say so;
/// nothing here switches the machine or runs a program by itself.
fn host_of(services: &RemoteServicesHandle) -> Arc<dyn HostApi> {
    services.host()
}

/// The file scope of the core (what a person's files, pickers and tools may reach) asked of the core: every question is a call of the services over the
/// socket, so the program never reads the machine's mounts or home folders to decide (the rules, the symlink handling and the audit are the core's).
pub struct ServicesFileScope(pub Arc<dyn ServicesHandle>);

impl iyakki_core_api::FileScope for ServicesFileScope {
    fn check_read(&self, policy: &iyakki_sec::policy::Policy, user: &str, p: &Path) -> Result<(), String> {
        self.0.scope_check_read(policy, user, p)
    }
    fn check_write(&self, policy: &iyakki_sec::policy::Policy, user: &str, p: &Path) -> Result<(), String> {
        self.0.scope_check_write(policy, user, p)
    }
    fn home_root(&self, user: &str, data_dir: &Path) -> std::path::PathBuf {
        self.0.scope_home_root(user, data_dir)
    }
    fn home_root_for_writes(&self, user: &str, data_dir: &Path) -> std::path::PathBuf {
        self.0.scope_home_root_for_writes(user, data_dir)
    }
    fn system_home(&self, user: &str) -> Option<std::path::PathBuf> {
        self.0.scope_system_home(user)
    }
    fn roots(&self, policy: &iyakki_sec::policy::Policy, user: &str, data_dir: &Path) -> iyakki_core_api::FileRoots {
        self.0.scope_roots(policy, user, data_dir)
    }
    fn roots_with_home(&self, policy: &iyakki_sec::policy::Policy, user: &str, data_dir: &Path, home: std::path::PathBuf) -> iyakki_core_api::FileRoots {
        self.0.scope_roots_with_home(policy, user, data_dir, home)
    }
    fn resolve(&self, cwd: &Path, input: &str) -> Result<std::path::PathBuf, String> {
        self.0.scope_resolve(cwd, input)
    }
    fn resolve_for_write(&self, cwd: &Path, input: &str) -> Result<std::path::PathBuf, String> {
        self.0.scope_resolve_for_write(cwd, input)
    }
    fn ensure_parent(&self, path: &Path) -> Result<(), String> {
        self.0.scope_ensure_parent(path)
    }
}

static CORE: OnceLock<Arc<dyn Core>> = OnceLock::new();
static SERVICES: OnceLock<Arc<dyn ServicesHandle>> = OnceLock::new();

/// The `CoreFactory` of the socket program: the shell gets the one core handle of this connection.
fn core_of_the_socket(_env: &ShellEnv, _inputs: CoreInputs) -> Arc<dyn Core> {
    // a browser tab's shell gets the core handle of the tab's own connection (F-SDK-1443)
    if let Some(c) = iyakki_apps::tab::current().and_then(|t| t.core.clone()) {
        return c;
    }
    CORE.get().expect("the core handle is installed before the first shell").clone()
}

fn services_of_the_socket(_dir: &Path, _quick: Arc<dyn iyakki_proxy::Upstream>, _slow: Arc<dyn iyakki_proxy::Upstream>) -> Result<Arc<dyn ServicesHandle>, String> {
    if let Some(s) = iyakki_apps::tab::current().and_then(|t| t.services.clone()) {
        return Ok(s);
    }
    SERVICES.get().cloned().ok_or_else(|| "no services of the socket installed".to_string())
}

/// Why the program cannot show the screen: said in one sentence; `main` turns each into its exit status.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// The core does not serve the object calls (the `rpc` switch of the socket is off, or an older core).
    NoObjectCalls,
    /// The core did not answer, or answered something the shell cannot start on.
    Core(String),
}

/// Connect, install what the shell is given and build its environment. `tries` connection attempts, `pause` between them (the core opens its socket
/// as it starts: a program the core starts first waits for it instead of giving up).
pub fn environment(path: &Path, hwcheck: bool, tries: u32, pause: &dyn Fn()) -> Result<ShellEnv, Refused> {
    // owner 2026-12-20: the workers of the SDK's jobs never hold the connection the draw thread needs, and the slow-heartbeat line says the memory
    iyakki_apps::nowait::install(iyakki_ui_rpc::mark_background_thread, own_memory_kb);
    let connected = {
        let mut last = String::new();
        let mut got = None;
        for n in 0..tries.max(1) {
            match connect(path) {
                Ok(Ok(c)) => {
                    got = Some(c);
                    break;
                }
                Ok(Err(NotReady::NoObjectCalls)) => return Err(Refused::NoObjectCalls),
                Err(e) => {
                    last = e;
                    if n + 1 < tries {
                        pause();
                    }
                }
            }
        }
        got.ok_or(Refused::Core(last))?
    };
    let machine = connected.info.machine.clone();
    let services = Arc::new(connected.services);
    install(path, &services).map_err(Refused::Core)?;
    let handle: Arc<dyn ServicesHandle> = services.clone();
    let users = iyakki_accounts::UsersRef::new(Arc::new(iyakki_agent_api::UsersSrc(services.accounts())));
    let audit = services.audit();
    ShellEnv::from_remote(RemoteParts { services: handle, audit, users, host: host_of(&services), ai_conf: "/etc/iyakki/ai.conf".into(), hostname: machine, hwcheck }).map_err(|e| Refused::Core(format!("{e:?}")))
}

/// What one browser tab holds: the environment of its shell, the handles its apps ask the core with, and the connection both use.
pub struct SessionTab {
    pub env: ShellEnv,
    pub handles: &'static iyakki_apps::tab::TabHandles,
    /// The tab's own connection to the core: close it when the tab ends (the handles are kept for the rest of the program, the socket is not).
    pub rpc: iyakki_ui_rpc::Rpc,
}

/// The environment and the handles of ONE browser tab's shell (F-SDK-1421, F-SDK-1443): a connection of its own to the core, so the core's binding of
/// "who signed in on this connection" is the tab's person and not the person at the machine's screen. Nothing process-wide is installed (the first
/// program start's handles stay as they are): the tab's thread enters the returned handles (`iyakki_apps::tab::enter_tab`), and its shell, its apps' agent
/// facade, host facts, file scope, services and core handle are all over that one connection.
pub fn session_tab(path: &Path, account: &str) -> Result<SessionTab, Refused> {
    let connected = match connect(path) {
        Ok(Ok(c)) => c,
        Ok(Err(NotReady::NoObjectCalls)) => return Err(Refused::NoObjectCalls),
        Err(e) => return Err(Refused::Core(e)),
    };
    let machine = connected.info.machine.clone();
    let services = Arc::new(connected.services);
    let rpc = services.rpc().clone();
    let handle: Arc<dyn ServicesHandle> = services.clone();
    let users = iyakki_accounts::UsersRef::new(Arc::new(iyakki_agent_api::UsersSrc(services.accounts())));
    let audit = services.audit();
    let ui = services.ui_facets();
    let scope: Arc<dyn iyakki_core_api::FileScope> = Arc::new(ServicesFileScope(handle.clone()));
    let sound = services.core_sound();
    let facets = iyakki_ui_client::socketcore::SoundFacets { mixer: sound.clone(), sound: sound.clone(), cues: sound.clone(), route: sound.clone() };
    let conn = iyakki_ui_client::client::Connection::unix(path, Duration::from_secs(5)).map_err(|e| Refused::Core(format!("cannot reach the core at {}: {}", path.display(), e.message)))?;
    let resume: Arc<dyn iyakki_core_api::SessionResume> = match iyakki_ui_rpc::RemoteSessionResume::connect(&rpc) {
        Some(r) => r,
        None => Arc::new(iyakki_core_api::NoUiState),
    };
    let host: Arc<dyn iyakki_core_api::HostFacts> = ui.host.clone().unwrap_or_else(|| Arc::new(iyakki_core_api::NoHostFacts));
    let core: Arc<dyn Core> = Arc::new(iyakki_ui_client::socketcore::SocketCore::new(conn).with_file_scope(scope.clone()).with_sound(facets).with_statuses(sound).with_resume(resume).with_ui_facets(ui));
    let handles = iyakki_apps::tab::TabHandles { agent: Arc::new(RemoteAgentApi::new(rpc.clone())), host, file_scope: scope, services: Some(handle.clone()), core: Some(core), chat_runs: Some(services.chat_runs()), account: account.to_string() }.leak();
    let env = ShellEnv::from_remote(RemoteParts { services: handle, audit, users, host: host_of(&services), ai_conf: "/etc/iyakki/ai.conf".into(), hostname: machine, hwcheck: false }).map_err(|e| Refused::Core(format!("{e:?}")))?;
    Ok(SessionTab { env, handles, rpc })
}

/// The core's board runner for the shell's boards (F-SDK-6201): the board port calls `plan` (the core answers the exact line and a one-time token), shows the
/// card, and only after the person's yes calls `run` with the token and the line; a no is `deny`. The object is made on the first call (the person is signed
/// in by then, and a core that serves no runner says why in words on the card). No call here starts a program: the core does, after the token.
pub struct RunnerLink {
    rpc: iyakki_ui_rpc::Rpc,
    made: std::sync::Mutex<Option<Arc<iyakki_ui_rpc::RemoteBoardRunner>>>,
}

impl RunnerLink {
    pub fn new(rpc: iyakki_ui_rpc::Rpc) -> RunnerLink {
        RunnerLink { rpc, made: std::sync::Mutex::new(None) }
    }

    fn remote(&self) -> Result<Arc<iyakki_ui_rpc::RemoteBoardRunner>, String> {
        let mut made = self.made.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(r) = made.as_ref() {
            return Ok(r.clone());
        }
        let r = Arc::new(iyakki_ui_rpc::RemoteBoardRunner::connect(&self.rpc)?);
        *made = Some(r.clone());
        Ok(r)
    }
}

impl iyakki_apps::apps::board_sdk::BoardRunnerLink for RunnerLink {
    fn plan(&self, workspace: &str, kind: &str) -> Result<(String, String), String> {
        self.remote()?.plan(workspace, kind).map(|p| (p.line, p.token))
    }
    fn run(&self, workspace: &str, kind: &str, line: &str, token: &str) -> Result<(i32, String), String> {
        let plan = iyakki_ui_rpc::WirePlan { line: line.to_string(), token: token.to_string() };
        self.remote()?.run(workspace, kind, &plan).map(|r| (r.code, r.text))
    }
    fn deny(&self, workspace: &str, kind: &str, line: &str, token: &str) -> Result<(), String> {
        let plan = iyakki_ui_rpc::WirePlan { line: line.to_string(), token: token.to_string() };
        self.remote()?.deny(workspace, kind, &plan)
    }
}

/// Put the socket's handles where the shell and the apps look for them (each is a one-shot cell: the first program start wins).
fn install(path: &Path, services: &Arc<RemoteServicesHandle>) -> Result<(), String> {
    let rpc = services.rpc().clone();
    let conn = iyakki_ui_client::client::Connection::unix(path, Duration::from_secs(5)).map_err(|e| format!("cannot reach the core at {}: {}", path.display(), e.message))?;
    let svc: Arc<dyn ServicesHandle> = services.clone();
    let scope: Arc<dyn iyakki_core_api::FileScope> = Arc::new(ServicesFileScope(svc.clone()));
    let sound = services.core_sound();
    // the ticket of who to put back after this program restarted is the core's: a core that serves none puts nobody back
    let resume: Arc<dyn iyakki_core_api::SessionResume> = match iyakki_ui_rpc::RemoteSessionResume::connect(&rpc) {
        Some(r) => r,
        None => Arc::new(iyakki_core_api::NoUiState),
    };
    let facets = iyakki_ui_client::socketcore::SoundFacets { mixer: sound.clone(), sound: sound.clone(), cues: sound.clone(), route: sound.clone() };
    let ui = services.ui_facets();
    // the machine facts of pages with no `cx` in reach (`iyakki_apps::host()`) are the core's too: without this they stay the quiet empty answers
    if let Some(h) = ui.host.clone() {
        let _ = iyakki_apps::install_host(h);
    }
    // the sign-in strip, Settings and the doctor read the program's own start-up registry: it mirrors the core's (never an empty one of its own)
    if let Some(core_startup) = ui.startup.clone() {
        let _ = iyakki_shared::startup::spawn_mirror(core_startup, iyakki_shared::startup::global().clone());
    }
    let _ = CORE.set(Arc::new(iyakki_ui_client::socketcore::SocketCore::new(conn).with_file_scope(scope.clone()).with_sound(facets).with_statuses(sound).with_resume(resume).with_ui_facets(ui)));
    let _ = iyakki_apps::install_file_scope(scope);
    // the Bluetooth audio listeners (what a phone connects to) live in the core: every page of this program asks the core's route, never a hub of its own
    iyakki_apps::bluetooth_audio_lives_in_the_core();
    // `iyakki dev state` is answered by the core: the program tells it it is drawing and hands the raw frame over
    let _ = services.install_dev_state();
    // the real firewall engine is the core's: a page of this program must not build a second one that rewrites the kernel's table (KI-1081)
    // a core that serves its firewall is mirrored; one that does not (an older core) leaves the pages a stand-in that says so, never an engine of their own
    match iyakki_ui_rpc::RemoteFirewall::connect(&rpc) {
        Some(fw) => iyakki_apps::firewall_served_by_the_core(fw),
        None => iyakki_apps::firewall_lives_in_the_core(),
    }
    let _ = SERVICES.set(svc);
    // the remote client mode picker (Settings, Remote access) is the core's: the page asks it over this socket, for the person signed in on it
    iyakki_shared::remotemodes::install_client(Arc::new(iyakki_ui_rpc::RemoteClientModes::new(&rpc)));
    // the boards' Run tests / Run coverage buttons ask the core's runner for its card (F-SDK-6201); without this line they say the AI IDE runs the tests
    let _ = iyakki_apps::apps::board_sdk::install_board_runner(Arc::new(RunnerLink::new(rpc.clone())));
    let agent = Arc::new(RemoteAgentApi::new(rpc));
    let _ = iyakki_apps::install_agent(agent.clone());
    // the microphone is the core's (KI-3990): the pages ask `iyakki_apps::recorders()`, which in the shipped program is the empty `NoRecorders` unless this installs
    // the core's recorder; `iyakki_compose::wire()` does it for the in-process program, and this is the only place the socket program can
    if let Some(r) = iyakki_agent_api::AgentFacetsS6B::sound_probe(&*agent).system_recorders() {
        let _ = iyakki_apps::install_recorders(r);
    }
    // the assistant's runs are the core's: the chat sends a request as data and reads the events back (`apps::core_run::remote_run`)
    let _ = iyakki_apps::install_chat_runs(services.chat_runs());
    let _ = iyakki_shell::wiring::install_core_factory(core_of_the_socket);
    let _ = iyakki_shell::wiring::install_services_factory(services_of_the_socket);
    Ok(())
}
