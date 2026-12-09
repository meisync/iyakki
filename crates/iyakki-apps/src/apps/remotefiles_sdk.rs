//! REMOTE FILES on the UI SDK, the shell's side: the Remote files app's `RemoteFilesPort` over the person's manager (`manager_for` in `remotefiles.rs`:
//! their sessions, pinned server identities, vault for passwords and keys, file rules and transfer queue, shared with the assistant's `remote_*` tools),
//! and their own files (`CoreFilesPort`, for choosing what an upload sends and where a download lands). The app is the crate `iyakki-app-remotefiles`; the
//! tile that carries it is `sdk_apps::RemoteFilesTile`, the person's choice under the id `remote` (like EDIT, CLI, CALENDAR and RADIO). The older screen
//! (`remotefiles.rs` over `iyakki-tile-remotefiles`) stays the default until the two are the same (docs/development/SDK-MIGRATION-REMOTEFILES-SCAN-NOTES.md).
//! Every call is the old adapter's own, so the two screens connect, pin, browse and transfer the same way, and every rule (the person's file rules, the
//! vault, the pinned identity) is the manager's.

use std::sync::Arc;

use iyakki_agent_api::RemoteKit;
use iyakki_tile_api::remote::{Conn, Job, JobResult, TransferInfo, TransferReq};
use iyakki_ui_sdk::files::FilesPort;
use iyakki_ui_sdk::remotefiles::RemoteFilesPort;

use super::sample::CoreFilesPort;
use super::AppCx;

/// The remote files of the signed-in person.
pub struct CoreRemoteFilesPort {
    kit: Arc<dyn RemoteKit>,
    files: CoreFilesPort,
}

impl CoreRemoteFilesPort {
    pub fn new(cx: &AppCx) -> CoreRemoteFilesPort {
        CoreRemoteFilesPort::over(super::remotefiles::manager_for(cx), CoreFilesPort { core: cx.core.clone(), user: cx.session.user.clone() })
    }

    /// Over a manager and files made by hand (the tests').
    pub fn over(kit: Arc<dyn RemoteKit>, files: CoreFilesPort) -> CoreRemoteFilesPort {
        CoreRemoteFilesPort { kit, files }
    }
}

impl RemoteFilesPort for CoreRemoteFilesPort {
    fn connections(&mut self) -> Vec<Conn> {
        self.kit.connections()
    }
    fn save(&mut self, conn: &Conn, password: Option<&str>, replacing: Option<&str>) -> Result<(), String> {
        self.kit.save(conn, password, replacing)
    }
    fn remove(&mut self, name: &str) -> Result<(), String> {
        self.kit.remove(name)
    }
    fn key_names(&mut self) -> Vec<String> {
        self.kit.key_names()
    }
    fn submit(&mut self, job: Job) -> u64 {
        self.kit.submit(job)
    }
    fn take(&mut self, ticket: u64) -> Option<JobResult> {
        self.kit.take(ticket)
    }
    fn trust(&mut self, name: &str, fingerprint: &str) -> Result<(), String> {
        self.kit.trust(name, fingerprint)
    }
    fn forget_host(&mut self, name: &str) -> Result<(), String> {
        self.kit.forget_host(name)
    }
    fn close(&mut self, session: u64) {
        self.kit.close(session)
    }
    fn start_transfer(&mut self, req: &TransferReq) -> Result<u64, String> {
        self.kit.start_transfer(req)
    }
    fn transfers(&mut self) -> Vec<TransferInfo> {
        self.kit.transfers()
    }
    fn cancel_transfer(&mut self, id: u64) {
        self.kit.cancel_transfer(id)
    }
    fn retry_transfer(&mut self, id: u64) -> Result<u64, String> {
        self.kit.retry_transfer(id)
    }
    fn clear_finished(&mut self) {
        self.kit.clear_finished()
    }
    fn download_dir(&mut self) -> String {
        self.kit.download_dir()
    }
    fn files(&mut self) -> &mut dyn FilesPort {
        &mut self.files
    }
    fn audit(&mut self, line: &str) {
        self.kit.audit("remotefiles.copy", line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_agent_api::NoRemoteKit;
    use iyakki_ui_sdk::remotefiles::UNAVAILABLE_SENTENCE;

    fn nothing() -> CoreRemoteFilesPort {
        CoreRemoteFilesPort::over(Arc::new(NoRemoteKit), CoreFilesPort { core: Arc::new(iyakki_core_fake::FakeCore::new()), user: "amy".into() })
    }

    /// A manager that only remembers the audit lines it was given.
    struct Logging(NoRemoteKit, std::sync::Mutex<Vec<(String, String)>>);
    impl iyakki_tile_api::remote::RemoteSource for Logging {
        fn connections(&self) -> Vec<Conn> { self.0.connections() }
        fn save(&self, c: &Conn, p: Option<&str>, r: Option<&str>) -> Result<(), String> { self.0.save(c, p, r) }
        fn remove(&self, n: &str) -> Result<(), String> { self.0.remove(n) }
        fn key_names(&self) -> Vec<String> { self.0.key_names() }
        fn submit(&self, j: Job) -> u64 { self.0.submit(j) }
        fn take(&self, t: u64) -> Option<JobResult> { self.0.take(t) }
        fn trust(&self, n: &str, f: &str) -> Result<(), String> { self.0.trust(n, f) }
        fn forget_host(&self, n: &str) -> Result<(), String> { self.0.forget_host(n) }
        fn close(&self, s: u64) { self.0.close(s) }
        fn start_transfer(&self, r: &TransferReq) -> Result<u64, String> { self.0.start_transfer(r) }
        fn transfers(&self) -> Vec<TransferInfo> { self.0.transfers() }
        fn cancel_transfer(&self, id: u64) { self.0.cancel_transfer(id) }
        fn retry_transfer(&self, id: u64) -> Result<u64, String> { self.0.retry_transfer(id) }
        fn clear_finished(&self) {}
        fn download_dir(&self) -> String { String::new() }
    }
    impl RemoteKit for Logging {
        fn audit(&self, action: &str, subject: &str) {
            self.1.lock().unwrap().push((action.into(), subject.into()));
        }
    }

    #[test]
    fn the_approval_and_the_result_of_a_bulk_copy_reach_the_cores_audit() {
        let kit = Arc::new(Logging(NoRemoteKit, Default::default()));
        let mut p = CoreRemoteFilesPort::over(kit.clone(), CoreFilesPort { core: Arc::new(iyakki_core_fake::FakeCore::new()), user: "amy".into() });
        p.audit("remote copy to nas /in: approved 2 files, 10 bytes; files of the same name are replaced");
        p.audit("remote copy to nas /in: sent a.txt");
        let got = kit.1.lock().unwrap().clone();
        assert_eq!(got.len(), 2, "{got:?}");
        assert_eq!(got[0].0, "remotefiles.copy");
        assert!(got[0].1.contains("approved 2 files") && got[1].1.contains("sent a.txt"), "{got:?}");
        nothing().audit("x"); // a program with no manager drops the line without failing
    }

    #[test]
    fn a_program_with_no_manager_lists_nothing_and_every_change_says_why() {
        let mut p = nothing();
        assert!(p.connections().is_empty() && p.key_names().is_empty() && p.transfers().is_empty());
        assert!(p.save(&Conn::default(), None, None).is_err());
        assert!(p.start_transfer(&TransferReq { session: 1, download: true, remote: "/a".into(), local: "a".into(), overwrite: false }).is_err());
        let t = p.submit(Job::Open("x".into()));
        let r = p.take(t);
        assert!(matches!(r, Some(JobResult::Failed(ref e)) if e.contains("not available")), "{r:?}");
        let _ = UNAVAILABLE_SENTENCE;
    }
}
