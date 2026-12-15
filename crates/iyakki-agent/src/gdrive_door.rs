//! The core's side of the cloud drive door (F-SDK-9910): [`AgentCloudDrive`] answers `Files::cloud_drive` for the real core. WHAT: one [`DriveClient`] per person (their vault, their state
//! folder under `gdrive/`), the dispatch of a [`DriveReq`] onto it, and the audit: a line per step by NAMES and sizes (the account's file name, a byte count, an outcome), never a token, the
//! client secret, a file's contents, the sign-in address or a raw reply of Google. Only the Files app may use the door. WHY here: the network, the OAuth steps and the vault belong to the
//! core; the UI program and the apps see sentences. The real Google is the default; `IYAKKI_GDRIVE_TEST_BASE` (a loopback address) points the same code at a fake for tests.
//! HOW to remove: delete this file, `gdrive.rs`, `gdrive_oauth.rs` and the `cloud_drive` method of `impl Files for AgentCore`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_core_api::clouddrive::{check_drive_req, DriveReply, DriveReq, GOOGLE_SA, GOOGLE_SA_PREFIX, SWITCH_SHARE};
use iyakki_proxy::https::UreqUpstream;
use iyakki_proxy::Upstream;

use crate::gdrive::{DriveClient, Endpoints, Poll};
use crate::gdrive_sa::{AccountSwitch, ServicesSwitch, SharedSwitch};
use crate::services::Services;

/// The one app that may use the door.
pub const ONLY_APP: &str = "files";

pub struct AgentCloudDrive {
    services: Arc<Services>,
    up: Arc<dyn Upstream>,
    ep: Endpoints,
    clients: Mutex<HashMap<String, Arc<DriveClient>>>,
    /// The on/off flag of each service account, one book per person (F-SDK-9910b).
    switches: Mutex<HashMap<String, SharedSwitch>>,
    /// A vault other than the person's own (tests only: the real vault takes `/` in a name only once the vault-tree work is in).
    secrets_override: Mutex<HashMap<String, Arc<dyn crate::remotefiles::Secrets>>>,
    audit: Mutex<Vec<String>>,
}

impl AgentCloudDrive {
    pub fn new(services: Arc<Services>) -> AgentCloudDrive {
        AgentCloudDrive::with(services, Arc::new(UreqUpstream::with_timeout(Duration::from_secs(60))), Endpoints::from_env())
    }

    pub fn with(services: Arc<Services>, up: Arc<dyn Upstream>, ep: Endpoints) -> AgentCloudDrive {
        AgentCloudDrive { services, up, ep, clients: Mutex::new(HashMap::new()), switches: Mutex::new(HashMap::new()), secrets_override: Mutex::new(HashMap::new()), audit: Mutex::new(Vec::new()) }
    }

    /// The audit lines kept in memory (tests and the doctor).
    pub fn audit_lines(&self) -> Vec<String> {
        self.audit.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    fn log(&self, user: &str, pre: &str, line: String) {
        let line = format!("{pre}{line}");
        self.services.browser.audit(user, "cloud_drive", &line);
        let mut a = self.audit.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        a.push(line);
        if a.len() > 300 {
            a.remove(0);
        }
    }

    /// Use another book for the flags of this person's service accounts (the vault's own flag, once it has one). Clients made before keep the old one: call it before the first request.
    pub fn use_account_switch(&self, user: &str, sw: Box<dyn AccountSwitch>) {
        let safe: String = user.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')).collect();
        self.switches.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(safe, Arc::new(Mutex::new(sw)));
        self.clients.lock().unwrap_or_else(std::sync::PoisonError::into_inner).retain(|k, _| !k.contains('\u{1}'));
    }

    /// Use another vault for this person's service account keys. For tests, and for the day the vault is not the services' own.
    pub fn use_secrets(&self, user: &str, s: Arc<dyn crate::remotefiles::Secrets>) {
        self.secrets_override.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(user.to_string(), s);
        self.clients.lock().unwrap_or_else(std::sync::PoisonError::into_inner).retain(|k, _| !k.contains('\u{1}'));
    }

    fn secrets_of(&self, user: &str) -> Arc<dyn crate::remotefiles::Secrets> {
        match self.secrets_override.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(user) {
            Some(s) => s.clone(),
            None => Arc::new(crate::remotefiles::VaultSecrets { svc: self.services.clone(), user: user.to_string() }),
        }
    }

    fn switch_of(&self, user: &str) -> SharedSwitch {
        let safe: String = user.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')).collect();
        let mut m = self.switches.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let made_up_vault = self.secrets_override.lock().unwrap_or_else(std::sync::PoisonError::into_inner).contains_key(user);
        m.entry(safe.clone())
            .or_insert_with(|| {
                // the flag lives with the keys: the person's own vault flag, or the made-up flags of a made-up vault (tests)
                let sw: Box<dyn AccountSwitch> = if made_up_vault { Box::new(crate::gdrive_sa::MemAccountSwitch::default()) } else { Box::new(ServicesSwitch::new(self.services.clone(), user)) };
                Arc::new(Mutex::new(sw))
            })
            .clone()
    }

    fn sa_client(&self, user: &str, label: &str) -> Arc<DriveClient> {
        let safe: String = user.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')).collect();
        let key = format!("{safe}\u{1}{label}");
        let sw = self.switch_of(user);
        let mut m = self.clients.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        m.entry(key)
            .or_insert_with(|| {
                let secrets = self.secrets_of(user);
                Arc::new(DriveClient::service_account(self.up.clone(), secrets, self.ep.clone(), self.services.dir().join("gdrive-sa").join(&safe).join(label), Arc::new(|| crate::clock::now_unix().max(0) as u64), Arc::new(|ms| std::thread::sleep(Duration::from_millis(ms))), label, sw))
            })
            .clone()
    }

    /// The service accounts of the person: from the vault's names, with what each key says (never the key).
    fn accounts(&self, user: &str) -> Vec<iyakki_core_api::clouddrive::DriveAccount> {
        let secrets = self.secrets_of(user);
        crate::gdrive_sa::labels_of(&secrets.names()).iter().map(|l| self.sa_client(user, l).sa_account()).collect()
    }

    fn client(&self, user: &str, provider: &str) -> Arc<DriveClient> {
        if let Some(label) = provider.strip_prefix(GOOGLE_SA_PREFIX) {
            return self.sa_client(user, label);
        }
        let safe: String = user.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')).collect();
        let mut m = self.clients.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        m.entry(safe.clone())
            .or_insert_with(|| {
                let secrets = Arc::new(crate::remotefiles::VaultSecrets { svc: self.services.clone(), user: user.to_string() });
                Arc::new(DriveClient::new(self.up.clone(), secrets, self.ep.clone(), self.services.dir().join("gdrive").join(&safe), Arc::new(|| crate::clock::now_unix().max(0) as u64), Arc::new(|ms| std::thread::sleep(Duration::from_millis(ms)))))
            })
            .clone()
    }

    pub fn call(&self, user: &str, app: &str, req: &DriveReq) -> Result<DriveReply, String> {
        if app != ONLY_APP {
            self.log(user, "", format!("refuse {app}: only the Files app uses Google Drive"));
            return Err("Only the Files app can use Google Drive.".into());
        }
        check_drive_req(req)?;
        let sa = req.provider().starts_with(GOOGLE_SA_PREFIX);
        let pre = req.provider().strip_prefix(GOOGLE_SA_PREFIX).map(|l| format!("service account {l}: ")).unwrap_or_default();
        if req.provider() == GOOGLE_SA {
            return Ok(DriveReply::Accounts { accounts: self.accounts(user) });
        }
        let c = self.client(user, req.provider());
        let b64 = |s: &str| iyakki_core_api::clouddrive::b64_decode(s).ok_or_else(|| "the bytes are not valid base64".to_string());
        let done = |w: String| DriveReply::Done { words: w };
        let r = match req {
            DriveReq::Status { .. } => return Ok(DriveReply::Status(c.status())),
            DriveReq::Switch { which, on, .. } => {
                let w = c.set_switch(which, *on)?;
                self.log(user, &pre, format!("switch {which} {}", if *on { "on" } else { "off" }));
                done(w)
            }
            DriveReq::ConnectBegin { .. } if sa => match c.sa_connect() {
                Ok(email) => {
                    self.log(user, &pre, "connected (a token was obtained)".into());
                    done(format!("Connected as {email}."))
                }
                Err(w) => {
                    self.log(user, &pre, "connect failed".into());
                    return Err(w);
                }
            },
            DriveReq::ConnectBegin { .. } => {
                let (address, card) = c.connect_begin()?;
                self.log(user, &pre, "sign-in started".into());
                DriveReply::Connect { address, card }
            }
            DriveReq::ConnectPoll { .. } if sa => DriveReply::Poll { state: "idle".into(), account: String::new(), words: String::new() },
            DriveReq::ConnectPoll { .. } => {
                let (state, account, words) = match c.connect_poll() {
                    Poll::Idle => ("idle", String::new(), String::new()),
                    Poll::Waiting => return Ok(DriveReply::Poll { state: "waiting".into(), account: String::new(), words: String::new() }),
                    Poll::Done(a) => {
                        self.log(user, &pre, "signed in".into());
                        ("done", a, String::new())
                    }
                    Poll::Failed(w) => {
                        self.log(user, &pre, "sign-in failed".into());
                        ("failed", String::new(), w)
                    }
                };
                DriveReply::Poll { state: state.into(), account, words }
            }
            DriveReq::ConnectCancel { .. } => {
                c.connect_cancel();
                self.log(user, &pre, "sign-in cancelled".into());
                done("The sign-in was cancelled.".into())
            }
            DriveReq::SignOut { .. } => {
                let w = c.sign_out()?;
                self.log(user, &pre, "removed this drive: grant revoked and vault entries deleted".into());
                done(w)
            }
            DriveReq::List { dir, .. } => {
                let (entries, truncated) = c.list(dir)?;
                return Ok(DriveReply::Listing { dir: dir.clone(), entries, truncated });
            }
            DriveReq::Read { path, max, .. } => {
                let (bytes, note) = c.read(path, *max)?;
                self.log(user, &pre, format!("read {path} {} bytes", bytes.len()));
                return Ok(DriveReply::Data { b64: iyakki_core_api::clouddrive::b64_encode(&bytes), note });
            }
            DriveReq::Write { path, b64: data, replace, .. } => {
                let bytes = b64(data)?;
                let w = c.write(path, &bytes, *replace)?;
                self.log(user, &pre, format!("write {path} {} bytes{}", bytes.len(), if *replace { " (replace)" } else { "" }));
                done(w)
            }
            DriveReq::MakeDir { path, .. } => {
                let w = c.make_dir(path)?;
                self.log(user, &pre, format!("make folder {path}"));
                done(w)
            }
            DriveReq::Delete { path, .. } => {
                let w = c.delete(path)?;
                self.log(user, &pre, format!("trash {path}"));
                done(w)
            }
            DriveReq::Move { from, to, .. } => {
                let w = c.move_to(from, to)?;
                // a rename keeps the folder: say which it was (names only, never content)
                let rename = from.rsplit_once('/').map(|x| x.0) == to.rsplit_once('/').map(|x| x.0);
                self.log(user, &pre, format!("{} {from} to {to}", if rename { "rename" } else { "move" }));
                done(w)
            }
            DriveReq::ReadOpen { path, resume_at, .. } => {
                let o = c.read_open(path, *resume_at)?;
                self.log(user, &pre, format!("read {path} {} bytes in ranges{}", o.size, if *resume_at > 0 { format!(" (continued from byte {resume_at})") } else { String::new() }));
                return Ok(DriveReply::ReadInfo { session: o.session, size: o.size, md5: o.md5.unwrap_or_default(), note: o.note });
            }
            DriveReq::ReadRange { session, offset, len, .. } => {
                let bytes = c.read_range(session, *offset, *len)?;
                return Ok(DriveReply::Data { b64: iyakki_core_api::clouddrive::b64_encode(&bytes), note: String::new() });
            }
            DriveReq::Copy { from, to, .. } => {
                let w = c.copy(from, to)?;
                self.log(user, &pre, format!("copy {from} to {to}"));
                done(w)
            }
            DriveReq::ShareAsk { path, .. } => {
                let (call, words) = c.share_ask(path)?;
                self.log(user, &pre, format!("share link asked for {path} ({SWITCH_SHARE} switch on)"));
                return Ok(DriveReply::Card { call, words });
            }
            DriveReq::ShareAnswer { call: id, approve, .. } => {
                let link = c.share_answer(id, *approve)?;
                self.log(user, &pre, if link.is_some() { "share link made (anyone with the link can read)".into() } else { "share link declined".into() });
                return Ok(match link {
                    Some(url) => DriveReply::Link { url },
                    None => done("Nothing was shared.".into()),
                });
            }
            DriveReq::UploadBegin { path, total, replace, .. } => {
                let id = c.upload_begin(path, *total, *replace)?;
                self.log(user, &pre, format!("upload started {path} {total} bytes"));
                return Ok(DriveReply::Session { id });
            }
            DriveReq::UploadChunk { session, offset, b64: data, .. } => {
                let bytes = b64(data)?;
                return Ok(DriveReply::Next { offset: c.upload_chunk(session, *offset, &bytes)? });
            }
            DriveReq::UploadNext { session, .. } => return Ok(DriveReply::Next { offset: c.upload_next(session)? }),
            DriveReq::Accounts { .. } => return Err("the list of service accounts is asked with the provider google-sa".into()),
            DriveReq::UploadFinish { session, .. } => {
                let w = c.upload_finish(session)?;
                self.log(user, &pre, "upload finished".into());
                done(w)
            }
        };
        Ok(r)
    }
}
