//! The REAL core on a test-kit fixture (docs/development/TEST-FRAMEWORK.md, rule 4): the agent's services (settings, vaults, the stores
//! under the data folder) and the core handle the UI talks to, booted in-process on the private root of the test, reading the test's
//! virtual clock and a boot id of the test's own for the session resume. Nothing here is a mock of the core: the only stand-in is the
//! network to the outside ([`Offline`]: every request fails as on a machine with no cable), which is the true edge.
//!
//! What it does NOT boot yet (rows F-TESTKIT-12 and -13): the firewall engine, the UI RPC server with a real screen client, and the
//! core's own ticking threads on the virtual clock (they still read the system clock).

use crate::corehandle::{AgentCore, ResumeEnv};
use crate::services::Services;
use iyakki_testkit::fixture::{Boot, FixtureEnv};
use std::sync::Arc;

/// The outside network of a fixture: there is none.
pub struct Offline;

impl iyakki_proxy::Upstream for Offline {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline (a test fixture has no outside network)".into())
    }
}

/// The booted core: the handle the UI uses, the services behind it and the resume files as this boot reads them.
pub struct RealCore {
    pub core: AgentCore,
    pub services: Arc<Services>,
    pub resume: iyakki_core_local::resume::Resume,
    env: ResumeEnv,
}

impl RealCore {
    /// What a live restart of the core is for the UI: a new core handle on the same services, clock and boot.
    pub fn restarted_handle(&self) -> AgentCore {
        AgentCore::new(self.services.clone()).with_resume_env(self.env.clone())
    }

    /// A real test account signs in through the core's own sign-in call (`Services::on_login`): the personal vault is made on the first
    /// sign-in and opened with the password. The password is a made-up test word, never a person's.
    pub fn sign_in(&self, user: &str, password: &str) -> Result<(), String> {
        // the real sign-in call of the core (it makes the personal vault at the first sign-in)
        let _report = self.services.on_login(user, password, false);
        if self.services.user_vault_unlocked(user) {
            Ok(())
        } else {
            Err(format!("the vault of {user} is not open after the sign-in"))
        }
    }

    /// Puts the lines the core wrote to its audit log on the test's tape (the tape is in every failure report).
    pub fn audit_to(&self, tape: &iyakki_testkit::AuditTape) -> usize {
        tape.ingest_log(&self.services.dir().join("audit.log"))
    }
}

/// `iyakki_testkit::fixture::boot::<Real>(cx)` boots the real core.
pub struct Real;

impl Boot for Real {
    type Core = RealCore;
    fn boot(env: &FixtureEnv) -> Result<RealCore, String> {
        let services = Services::open(&env.data.join("svc"), Arc::new(Offline), Arc::new(Offline))?;
        let clock = env.clock.clone();
        let renv = ResumeEnv::named(Arc::new(move || clock.now_unix()), &env.boot_id);
        Ok(RealCore { core: AgentCore::new(services.clone()).with_resume_env(renv.clone()), resume: renv.resume(services.dir()), services, env: renv })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iyakki_core_api::SessionResume;
    use std::time::Duration;

    /// The fixture itself: a real core boots on the private root, a real account signs in (its vault is made and opened), the vault keeps a
    /// value, and a second boot on the same data finds the account's vault file and opens it only with the right password.
    #[test]
    fn the_real_core_boots_on_a_private_root_a_test_account_signs_in_and_a_second_boot_finds_its_vault() {
        iyakki_testkit::run("real-core-fixture", |cx| {
            let fx = iyakki_testkit::fixture::boot::<Real>(cx);
            assert!(fx.core.services.dir().starts_with(cx.root().path()), "the core's data is below the private root");
            fx.core.sign_in("kit-ann", "kit-ann-pass-1").unwrap();
            fx.core.services.user_set("kit-ann", "note", "kept").unwrap();
            assert!(!fx.core.core.allowed(), "no developer switch and no hand-over: nothing may be resumed");
            cx.clock().advance(Duration::from_secs(30));
            let fx = fx.restart::<Real>();
            assert!(!fx.core.services.user_vault_unlocked("kit-ann"), "a new boot starts with the vault closed");
            assert!(fx.core.sign_in("kit-ann", "a-wrong-word-9").is_err(), "the wrong password opens nothing");
            fx.core.sign_in("kit-ann", "kit-ann-pass-1").unwrap();
            assert_eq!(fx.core.services.user_get("kit-ann", "note").unwrap().as_str(), "kept");
            fx.core.audit_to(cx.audit());
        });
    }
}

/// A loopback model server on a real socket that speaks the OpenAI-compatible chat call: answers `answer` with 11 and 4 tokens, or a 500 for a
/// prompt that holds `fail`. Every request is kept as `(request line, body)`.
pub(crate) fn loopback_model(answer: &str) -> (String, std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>>) {
    use std::io::{Read, Write};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let seen: std::sync::Arc<std::sync::Mutex<Vec<(String, String)>>> = Default::default();
    let s2 = seen.clone();
    let answer = answer.to_string();
    std::thread::spawn(move || {
        for mut c in l.incoming().flatten() {
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            let (head_end, len) = loop {
                let n = c.read(&mut chunk).unwrap_or(0);
                if n == 0 {
                    break (0, 0);
                }
                buf.extend_from_slice(&chunk[..n]);
                if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&buf[..i]).to_lowercase();
                    let len = head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
                    break (i + 4, len);
                }
            };
            while buf.len() < head_end + len {
                let n = c.read(&mut chunk).unwrap_or(0);
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
            }
            let text = String::from_utf8_lossy(&buf).to_string();
            let line = text.lines().next().unwrap_or("").to_string();
            let body = text.get(head_end..).unwrap_or("").to_string();
            s2.lock().unwrap().push((line, body.clone()));
            let (status, out) = if body.contains("fail") { ("500 Internal Server Error", "boom".to_string()) } else { ("200 OK", format!(r#"{{"choices":[{{"message":{{"content":{}}}}}],"usage":{{"prompt_tokens":11,"completion_tokens":4}}}}"#, serde_json::Value::String(answer.clone()))) };
            let _ = write!(c, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{out}", out.len());
        }
    });
    (format!("http://127.0.0.1:{port}/v1"), seen)
}

