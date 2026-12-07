//! The log of a finished job item, kept on the work master (F-FLEET-39).
//!
//! A job's result names the digest and the size of its log (`ResultRef`); the bytes travel apart, after the `complete` was acknowledged, in chunks
//! of the host (`HostMsg::LogChunk`, resumable: the master's `LogHave` says which chunk it lacks). This file is the master's side and the host's
//! sender.
//!
//! * The master keeps a chunk only when the state machine says this host completed this item with this digest and size
//!   (`Master::log_accepts`), at most [`MAX_PARTIAL`] logs are on their way at once and at most [`MAX_STORED`] are kept (the oldest goes first); a
//!   log is [`iyakki_work_model::MAX_LOG_BYTES`] at most.
//! * When the chunks are whole their SHA-256 must be the digest the result named, the text must be UTF-8, and nothing in it may look like a credential:
//!   such a log is dropped and the audit line names the item, never a word of the log. The host does not send a log that looks like that either
//!   (`JobResult::withheld`).
//! * The log is a file `fleet/work/logs/<sha-256 of the item id>.log`; nothing of it enters the ledger.
//!
//! HOW TO REMOVE: delete this file, its tests, the `log_chunk` / `log_have` messages of `iyakki-work-model` and the two calls in `work_master.rs` and
//! `work_host.rs`.

use iyakki_work_model::transfer::{Assembly, Offer, Put};
use iyakki_work_model::*;
use sha2::{Digest as _, Sha256};

use super::*;

/// Logs on their way to the master at one time.
pub const MAX_PARTIAL: usize = 8;
/// Logs the master keeps; the oldest are removed beyond this.
pub const MAX_STORED: usize = 200;

pub(super) struct Part {
    asm: Assembly,
    bytes: Vec<u8>,
}

fn hex_of(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 || !s.is_ascii() {
        return None;
    }
    s.as_bytes().chunks(2).map(|p| u8::from_str_radix(std::str::from_utf8(p).ok()?, 16).ok()).collect()
}

fn sha_hex(b: &[u8]) -> String {
    hex_of(&Sha256::digest(b))
}

impl Hub {
    fn log_dir(&self) -> PathBuf {
        self.fd().join("work").join("logs")
    }

    fn log_file(&self, work: &str) -> PathBuf {
        self.log_dir().join(format!("{}.log", sha_hex(work.as_bytes())))
    }

    /// The master's answer to one `log_chunk`. Never panics on a bad message; a refusal says why in words and never quotes the log.
    pub(super) fn work_log_take(&self, svc: &WorkMaster, host: &HostId, msg: &HostMsg) -> MasterMsg {
        let term = super::work_master::FIXED_TERM;
        let refuse = |code: ErrorCode, words: &str| MasterMsg::Refused { term, error: WorkError::new(code, words) };
        let HostMsg::LogChunk { work, fence, digest, size, chunk, index, data } = msg else {
            return refuse(ErrorCode::BadRequest, "not a log chunk");
        };
        match svc.run(|m, _| m.log_accepts(host, work, *fence, digest, *size)) {
            Err(e) => return refuse(ErrorCode::WrongState, &e),
            Ok(Err(e)) => return MasterMsg::Refused { term, error: e },
            Ok(Ok(())) => {}
        }
        let have = |next| MasterMsg::LogHave { term, work: work.clone(), digest: digest.clone(), next };
        if self.log_file(&work.0).is_file() {
            return have(None);
        }
        let Some(bytes) = unhex(data).filter(|b| b.len() <= LOG_CHUNK as usize && !b.is_empty()) else {
            return refuse(ErrorCode::BadRequest, "a chunk of the log is not valid hex or is too big");
        };
        let offer = Offer { digest: digest.clone(), size: *size, chunk: *chunk };
        let mut g = lock(&self.wboot.logs);
        if !g.contains_key(&work.0) && g.len() >= MAX_PARTIAL {
            return refuse(ErrorCode::RateLimited, "too many logs are on their way to this master: send again later");
        }
        // a sender that changes its chunk size starts again
        if g.get(&work.0).is_some_and(|p| p.asm.offer != offer) {
            g.remove(&work.0);
        }
        let part = match g.get_mut(&work.0) {
            Some(p) => p,
            None => match Assembly::new(offer, MAX_LOG_BYTES) {
                Ok(asm) => g.entry(work.0.clone()).or_insert(Part { bytes: vec![0; *size as usize], asm }),
                Err(e) => return MasterMsg::Refused { term, error: e },
            },
        };
        match part.asm.put(*index, bytes.len() as u32) {
            Err(e) => return MasterMsg::Refused { term, error: e },
            Ok(Put::Duplicate) => {}
            Ok(Put::Stored) => {
                let at = *index as usize * part.asm.offer.chunk as usize;
                part.bytes[at..at + bytes.len()].copy_from_slice(&bytes);
            }
        }
        if let Some(next) = part.asm.next_missing() {
            return have(Some(next));
        }
        // whole: the digest, the text, and nothing that looks like a credential
        let part = g.remove(&work.0).expect("the part was just there");
        drop(g);
        let id = &work.0[..work.0.len().min(40)];
        if part.asm.finish(&Digest(format!("sha256:{}", sha_hex(&part.bytes)))).is_err() {
            self.audit_line("work.log.refused", &format!("id={id} why=digest"));
            return refuse(ErrorCode::Corrupt, "the bytes are not the log the result named (another digest)");
        }
        let Ok(text) = String::from_utf8(part.bytes) else {
            self.audit_line("work.log.refused", &format!("id={id} why=not-text"));
            return refuse(ErrorCode::BadRequest, "the log is not text");
        };
        if crate::credguard::detect(&text).is_some() || iyakki_shared::fleetview::looks_secret(&text) {
            self.audit_line("work.log.withheld", &format!("id={id} why=looks-like-a-credential"));
            return refuse(ErrorCode::NotAllowed, "the log looks like it holds a credential: it is not kept");
        }
        if let Err(e) = self.log_store(&work.0, &text) {
            return refuse(ErrorCode::WrongState, &e);
        }
        self.audit_line("work.log.kept", &format!("id={id} bytes={}", text.len()));
        have(None)
    }

    fn log_store(&self, work: &str, text: &str) -> Result<(), String> {
        let dir = self.log_dir();
        std::fs::create_dir_all(&dir).map_err(|e| format!("could not make the folder for logs: {e}"))?;
        let path = self.log_file(work);
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, text).and_then(|_| std::fs::rename(&tmp, &path)).map_err(|e| format!("could not keep the log: {e}"))?;
        // the oldest beyond the limit go
        let mut files: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(&dir).into_iter().flatten().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "log")).filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
        files.sort();
        let extra = files.len().saturating_sub(MAX_STORED);
        for (_, p) in files.into_iter().take(extra) {
            let _ = std::fs::remove_file(p);
        }
        Ok(())
    }

    /// The log of a finished job item as the master kept it: `Ok(None)` when none was sent (or it was refused). Only on the work master.
    pub fn work_log(&self, work: &str) -> Result<Option<String>, String> {
        let _ = self.master_svc()?;
        match std::fs::read_to_string(self.log_file(work)) {
            Ok(t) => Ok(Some(t)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("could not read the log: {e}")),
        }
    }

    /// Host side: send the log of a finished job to the master after its `complete` was acknowledged, from the chunk the master says it lacks.
    /// Failures are said in the audit log once and never stop anything: the result is already the master's.
    pub(super) fn work_send_log(&self, svc: &WorkHostSvc, work: &WorkId, fence: Fence) {
        let Some(text) = svc.log_of(work) else { return };
        let bytes = text.as_bytes();
        let digest = Digest(format!("sha256:{}", sha_hex(bytes)));
        let total = bytes.len().div_ceil(LOG_CHUNK as usize).max(1);
        let id = &work.0[..work.0.len().min(40)];
        let mut next = Some(0u32);
        // at most one pass per chunk, plus a few for a master that asks again
        for _ in 0..total + 4 {
            let Some(i) = next else { break };
            let at = (i as usize * LOG_CHUNK as usize).min(bytes.len());
            let part = &bytes[at..(at + LOG_CHUNK as usize).min(bytes.len())];
            let msg = svc.say(HostMsg::LogChunk { work: work.clone(), fence, digest: digest.clone(), size: bytes.len() as u64, chunk: LOG_CHUNK, index: i, data: hex_of(part) });
            match self.work_call(svc, &msg) {
                Ok(answers) => {
                    let mut got = None;
                    for a in answers {
                        match a {
                            MasterMsg::LogHave { next, .. } => got = Some(next),
                            MasterMsg::Refused { error, .. } => {
                                self.audit_line("work.log.not_sent", &format!("id={id} why={}", error.words.chars().take(120).collect::<String>()));
                                return;
                            }
                            _ => {}
                        }
                    }
                    match got {
                        Some(n) => next = n,
                        None => return,
                    }
                }
                Err(e) => {
                    self.audit_line("work.log.not_sent", &format!("id={id} why={}", e.chars().take(120).collect::<String>()));
                    return;
                }
            }
        }
        if next.is_none() {
            svc.log_sent(work);
            self.audit_line("work.log.sent", &format!("id={id} bytes={}", bytes.len()));
        }
    }
}

#[cfg(test)]
#[path = "work_logs_tests.rs"]
mod tests;
