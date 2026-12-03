//! What the Edit tile asks of the rest of the system, as one trait (the app standard, docs/development/APP-DEVELOPMENT-PROCEDURE.md section 10).
//!
//! The tile (`edit.rs`, `edit_preview.rs`) names no `Services`, no session, no audit log and no host: it asks an [`EditPort`] which folders the
//! person may open and save in, whether their command-line permission is full, to run a file (WebAssembly, tests or a script in the container
//! cluster), for the assistant's continuation of a file, for the Settings tools' run switches and for the audit line. The real port
//! ([`CxPort`]) is the only code of the tile that reads the shell's context. Tests drive the tile through the fake port in `edit_fake_tests.rs`.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::Arc;

use iyakki_filescope::FileRoots;
use iyakki_shared::chat::Message;
use iyakki_shared::edittest::TestPlan;

use super::AppCx;

/// One run of the open file (F5): what to run, with what input.
pub enum RunJob {
    /// A `.wasm` or `.wat` file, run in the supervisor's sandbox with this account's limits.
    Wasm { bytes: Vec<u8>, stdin: Vec<u8> },
    /// `cargo test` or `pytest` for the file, on this computer.
    Tests { plan: TestPlan },
    /// A Python, JavaScript or shell script, run in the container cluster with no network.
    Script { lang: &'static str, code: String, stdin: String },
}

pub trait EditPort {
    // ---- the person's folders and what the policy allows
    /// The folders the person may open files from; pickers start at `home`.
    fn file_roots(&self) -> FileRoots;
    /// The real path may be read by this person (the scope and the policy), or the reason it may not.
    fn check_read(&self, real: &Path) -> Result<(), String>;
    /// The real path may be written by this person, or the reason it may not.
    fn check_write(&self, real: &Path) -> Result<(), String>;
    /// The person's policy lets them read `path`.
    fn allows_read(&self, path: &str) -> bool;
    /// The person's policy lets them write `path`.
    fn allows_write(&self, path: &str) -> bool;
    /// The person's command-line permission is the full one (running tests and scripts needs it).
    fn full_terminal(&self) -> bool;
    /// A line in the audit log for the signed-in person.
    fn audit(&self, action: &str, subject: &str);

    // ---- running the open file
    /// The container cluster that runs scripts is up.
    fn cluster_running(&self) -> bool;
    /// Start `job` on a thread; its result `(ok, text)` goes down `tx`. Setting `cancel` stops it.
    fn spawn_run(&self, job: RunJob, cancel: Arc<AtomicBool>, tx: Sender<(bool, String)>);
    /// The assistant asked (through Settings tools) to stop the run: once.
    fn take_run_stop(&self) -> bool;
    /// The input the assistant set for the next run: once.
    fn take_run_input(&self) -> Option<String>;

    // ---- the assistant
    /// Where a continuation request would go ("provider (model) at host"), or why there is nowhere.
    fn assistant_destination(&self) -> Result<String, String>;
    /// Ask the assistant for a continuation on a thread; the answer comes down the channel.
    fn start_completion(&self, history: Vec<Message>) -> Receiver<Result<String, String>>;

    // ---- the shell
    /// Ask the person (in the shell) whether the folder may be shared.
    fn ask_share_folder(&self, dir: &str);
}

/// The real port, over the shell's context: the only place the Edit tile touches it.
pub struct CxPort<'a>(pub &'a AppCx);

impl EditPort for CxPort<'_> {
    fn file_roots(&self) -> FileRoots {
        self.0.core.file_scope().roots(&self.0.session.policy, &self.0.session.user, self.0.data_dir())
    }
    fn check_read(&self, real: &Path) -> Result<(), String> {
        self.0.core.file_scope().check_read(&self.0.session.policy, &self.0.session.user, real)
    }
    fn check_write(&self, real: &Path) -> Result<(), String> {
        self.0.core.file_scope().check_write(&self.0.session.policy, &self.0.session.user, real)
    }
    fn allows_read(&self, path: &str) -> bool {
        self.0.session.policy.allows_read(&self.0.session.user, path)
    }
    fn allows_write(&self, path: &str) -> bool {
        self.0.session.policy.allows_write(&self.0.session.user, path)
    }
    fn full_terminal(&self) -> bool {
        self.0.session.policy.cli == iyakki_sec::policy::CliLevel::Full
    }
    fn audit(&self, action: &str, subject: &str) {
        self.0.audit.record(&self.0.session.user, action, subject);
    }

    fn cluster_running(&self) -> bool {
        self.0.sandbox_cluster().state() == iyakki_shared::cluster::ClusterState::Running
    }
    fn spawn_run(&self, job: RunJob, cancel: Arc<AtomicBool>, tx: Sender<(bool, String)>) {
        match job {
            RunJob::Wasm { bytes, stdin } => {
                let (host, user, policy) = (self.0.host.clone(), self.0.session.user.clone(), self.0.session.policy.clone());
                let io = iyakki_core_api::WasmIo { stdin, cancel };
                let _ = crate::tab::spawn_named("iyakki-edit-run", None, move || {
                    let r = host.run_wasm_io(&user, &policy, &bytes, "_start", &io);
                    let _ = tx.send(match r {
                        Ok(out) => (true, out),
                        Err(e) => (false, e),
                    });
                });
            }
            RunJob::Tests { plan } => {
                let who = self.0.session.user.clone();
                let b5 = self.0.b5();
                let _ = crate::tab::spawn_named("iyakki-edit-run", None, move || {
                    let _ = tx.send(match b5.edit_test_run(&who, &plan, 300, &cancel) {
                        Ok((ok, text)) => (ok, text),
                        Err(e) => (false, e),
                    });
                });
            }
            RunJob::Script { lang, code, stdin } => {
                let svc = self.0.services.clone();
                let _ = crate::tab::spawn_named("iyakki-edit-run", None, move || {
                    let r = svc.cluster().sandbox_run_io(lang, &code, &stdin, 60, false, &cancel);
                    let _ = tx.send(match r {
                        Ok(res) => (res.ok, res.output),
                        Err(e) => (false, e),
                    });
                });
            }
        }
    }
    fn take_run_stop(&self) -> bool {
        self.0.agent.settingstools_backup_take_run_stop(self.0.data_dir(), &self.0.session.user)
    }
    fn take_run_input(&self) -> Option<String> {
        self.0.agent.settingstools_backup_take_run_input(self.0.data_dir(), &self.0.session.user)
    }

    fn assistant_destination(&self) -> Result<String, String> {
        super::browser_assist::destination(self.0)
    }
    fn start_completion(&self, history: Vec<Message>) -> Receiver<Result<String, String>> {
        let chat = self.0.chat.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        crate::tab::spawn(move || {
            let _ = tx.send(chat.complete(&history));
        });
        rx
    }

    fn ask_share_folder(&self, dir: &str) {
        self.0.agent.sharedfolder_ask_share(dir);
    }
}
