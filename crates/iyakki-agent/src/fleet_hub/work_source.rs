//! The source bundle of a fleet job over the fleet channel (F-FLEET-47, D-FLEET-5).
//!
//! * **The master makes the bundle** of the commit an item names ([`Hub::work_make_source`]): in a scratch repository that borrows the objects of the
//!   project, so the project is never touched. It is made once per commit and kept as `fleet/work/sources/<sha-256>.bundle`; the digest it returns is
//!   what the master writes into the item as `source_sha256`.
//! * **The worker pulls it** ([`Hub::work_pull_source`]) with the lease the job runs under: a sealed `source_get` for one chunk at a time. The master
//!   answers only the host that holds the lease with that fence, and only for the digest the item names. The bytes are checked against that digest.
//! * **The setting** ([`Hub::work_source_set`]): the image of the init container and the address a pod reaches this computer by. They are the
//!   person's to set; nothing is invented. Kept in `fleet/work/source.json`.
//!
//! The worker notes the lease of each job it starts ([`Hub::note_source_lease`]) so the runner, which knows only the job id, can ask.
//!
//! HOW TO REMOVE: delete this file and its tests, the `mod` line and the `source_get` arms in `fleet_hub.rs`, the two `wboot` fields, and the
//! `ChannelBundles` in `fleet_job_source.rs`.

use std::sync::MutexGuard;

use iyakki_work_model::{Fence, WorkId};

use super::work::{hexish, sha_file, CHUNK, MAX_BUNDLE};
use super::work_master::host_id_of;
use super::*;
use crate::cloudkeys::unhex;
use crate::fleet_job_source::SourceNet;

/// Bytes of a bundle in one `source_get` answer.
pub const SOURCE_CHUNK: usize = CHUNK;

/// Leases noted at one time (a job that ended is forgotten; this only bounds a runner that never says).
const MAX_LEASES: usize = 256;

fn sources_dir(h: &Hub) -> PathBuf {
    h.fd().join("work").join("sources")
}

impl Hub {
    /// The bundle of `commit` of the repository `repo`, made once and kept under its digest; returns the digest (64 lowercase hex digits).
    pub fn work_make_source(&self, repo: &Path, commit: &str) -> Result<String, String> {
        if !hexish(commit, &[40, 64]) || commit.chars().any(|c| c.is_ascii_uppercase()) {
            return Err("the source of a job is named by a commit id (40 or 64 lowercase hex digits), not by a branch or a word".into());
        }
        let dir = sources_dir(self);
        {
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&dir).map_err(|e| format!("could not make the folder for sources: {e}"))?;
        }
        let note = dir.join(format!("{commit}.sha"));
        if let Ok(t) = std::fs::read_to_string(&note) {
            let t = t.trim();
            if hexish(t, &[64]) && dir.join(format!("{t}.bundle")).is_file() {
                return Ok(t.to_string());
            }
        }
        let git = |d: &Path, a: &[&str]| crate::tasks::git_ok(d, a);
        git(repo, &["cat-file", "-e", &format!("{commit}^{{commit}}")]).map_err(|_| format!("the commit {} is not in that repository", &commit[..12]))?;
        let objects = git(repo, &["rev-parse", "--path-format=absolute", "--git-path", "objects"])?.trim().to_string();
        // a scratch repository that borrows the project's objects: the commit is its only branch, so the bundle holds that commit's history and no other
        let scratch = dir.join(format!("{commit}.making"));
        let _ = std::fs::remove_dir_all(&scratch);
        let made = (|| -> Result<String, String> {
            git(&dir, &["init", "-q", "--bare", scratch.to_str().unwrap_or("")])?;
            std::fs::write(scratch.join("objects").join("info").join("alternates"), format!("{objects}\n")).map_err(|e| e.to_string())?;
            git(&scratch, &["update-ref", "refs/heads/main", commit])?;
            git(&scratch, &["symbolic-ref", "HEAD", "refs/heads/main"])?;
            let part = dir.join(format!("{commit}.part"));
            git(&scratch, &["bundle", "create", part.to_str().unwrap_or(""), "HEAD", "main"])?;
            let size = std::fs::metadata(&part).map_err(|e| e.to_string())?.len();
            if size == 0 || size > MAX_BUNDLE {
                let _ = std::fs::remove_file(&part);
                return Err(format!("the bundle is empty or bigger than the {} MB this system sends", MAX_BUNDLE / 1024 / 1024));
            }
            let sha = sha_file(&part)?;
            std::fs::rename(&part, dir.join(format!("{sha}.bundle"))).map_err(|e| e.to_string())?;
            Ok(sha)
        })();
        let _ = std::fs::remove_dir_all(&scratch);
        let sha = made?;
        std::fs::write(&note, &sha).map_err(|e| format!("could not note the digest: {e}"))?;
        self.audit("work.source.made", &format!("commit={} digest={}", &commit[..12], &sha[..12]));
        Ok(sha)
    }

    /// The kept bundle with this digest.
    pub fn source_file(&self, sha: &str) -> Option<PathBuf> {
        if !hexish(sha, &[64]) {
            return None;
        }
        let p = sources_dir(self).join(format!("{sha}.bundle"));
        p.is_file().then_some(p)
    }

    /// The master's answer to one `source_get`: a chunk of the bundle, only to the host that holds the lease of the item with that fence.
    pub(super) fn handle_source_get(&self, i: MutexGuard<'_, Inner>, env: &Env, fid: &str, sender: &Member, plain: Value) -> Reply {
        let (key, generation) = (i.fleets[fid].key.clone(), i.fleets[fid].rec.generation);
        drop(i);
        let Ok((mfleet, svc)) = self.master_svc() else { return Reply::err("this computer is not the master of this fleet's work") };
        if mfleet != fid {
            return Reply::err("this computer is not the master of this fleet's work");
        }
        let work = WorkId::new(plain["work"].as_str().unwrap_or(""));
        let Ok(fence) = serde_json::from_value::<Fence>(plain["fence"].clone()) else { return Reply::err("the lease is not written the way this version reads it") };
        let (sha, index) = (plain["sha256"].as_str().unwrap_or("").to_string(), plain["index"].as_u64().unwrap_or(0));
        let host = host_id_of(&sender.id);
        // the sender is the channel's word; the lease must be its own and the newest one
        let held = svc.run(|m, _| m.state().items.get(&work).map(|it| (it.lease.as_ref().map(|l| l.host == host && l.fence == fence).unwrap_or(false), it.spec.job.as_ref().map(|j| j.source_sha256.clone()).unwrap_or_default())));
        let named = match held {
            Err(e) => return Reply::err(&e),
            Ok(Some((true, named))) => named,
            Ok(_) => return Reply::err("this host holds no lease of that item with that fence: the source goes only to the host the item is leased to"),
        };
        if named.is_empty() || named != sha {
            return Reply::err("that digest is not the source this item names");
        }
        let Some(path) = self.source_file(&sha) else { return Reply::err("no source with that digest is kept on this master") };
        let read = (|| -> Result<(u64, u32, Vec<u8>), String> {
            use std::io::{Read, Seek, SeekFrom};
            let size = std::fs::metadata(&path).map_err(|e| e.to_string())?.len();
            let total = size.div_ceil(SOURCE_CHUNK as u64) as u32;
            if index >= total as u64 {
                return Err("that chunk is past the end of the source".into());
            }
            let at = index * SOURCE_CHUNK as u64;
            let mut f = std::fs::File::open(&path).map_err(|e| e.to_string())?;
            f.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
            let mut buf = vec![0u8; (size - at).min(SOURCE_CHUNK as u64) as usize];
            f.read_exact(&mut buf).map_err(|e| e.to_string())?;
            Ok((size, total, buf))
        })();
        let (size, total, bytes) = match read {
            Ok(r) => r,
            Err(e) => return Reply::err(&e),
        };
        if index == 0 {
            self.audit("work.source.out", &format!("to={} item={} bytes={size}", fingerprint(&sender.id), &work.0[..work.0.len().min(40)]));
        }
        let body = json!({"re": env.nonce, "size": size, "total": total, "index": index, "data": hex(&bytes)});
        match key.seal(fid, "source_reply", generation, body.to_string().as_bytes()) {
            Ok(s) => Reply::ok("source", json!({"sealed": s})),
            Err(e) => Reply::err(&e),
        }
    }

    /// The worker's side: pull the bundle with `sha` for the lease `fence` of `work` from the master, chunk by chunk, and check it against the digest.
    pub fn work_pull_source(&self, work: &WorkId, fence: Fence, sha: &str) -> Result<Vec<u8>, String> {
        if !hexish(sha, &[64]) {
            return Err("the digest of the source is not 64 hex digits".into());
        }
        let svc = self.host_svc()?;
        let mut out: Vec<u8> = vec![];
        let (mut size, mut total) = (0u64, 0u32);
        let mut index = 0u32;
        loop {
            let v = self.master_call(&svc, "source_get", "source_reply", &json!({"work": work.0, "fence": fence, "sha256": sha, "index": index}))?;
            let (s, t) = (v["size"].as_u64().unwrap_or(0), v["total"].as_u64().unwrap_or(0) as u32);
            if index == 0 {
                if s == 0 || s > MAX_BUNDLE || t as u64 != s.div_ceil(SOURCE_CHUNK as u64) {
                    return Err("the master's source has a size this system does not take".into());
                }
                (size, total) = (s, t);
            } else if (s, t) != (size, total) {
                return Err("the master's source changed while it was being sent".into());
            }
            let data = unhex(v["data"].as_str().unwrap_or("")).filter(|d| !d.is_empty() && d.len() <= SOURCE_CHUNK).ok_or("a chunk of the source is not valid")?;
            if v["index"].as_u64() != Some(index as u64) || out.len() as u64 + data.len() as u64 > size {
                return Err("the chunks of the source came out of order".into());
            }
            out.extend_from_slice(&data);
            index += 1;
            if index >= total {
                break;
            }
        }
        use sha2::{Digest, Sha256};
        if out.len() as u64 != size || hex(&Sha256::digest(&out)) != sha {
            return Err("the source that came is not the one the item names (another digest)".into());
        }
        Ok(out)
    }

    /// The worker notes the lease a job runs under, so the runner (which knows only the job's id) can ask for its source.
    pub fn note_source_lease(&self, job: &str, work: &WorkId, fence: Fence) {
        let mut g = lock(&self.wboot.source_leases);
        if g.len() >= MAX_LEASES && !g.contains_key(job) {
            if let Some(k) = g.keys().next().cloned() {
                g.remove(&k);
            }
        }
        g.insert(job.to_string(), (work.clone(), fence));
    }

    pub fn forget_source_lease(&self, job: &str) {
        lock(&self.wboot.source_leases).remove(job);
    }

    /// What `ChannelBundles` asks: the source with `sha` for the job `job`.
    pub fn pull_source_for_job(&self, job: &str, sha: &str) -> Result<Vec<u8>, String> {
        let lease = lock(&self.wboot.source_leases).get(job).cloned();
        let (work, fence) = lease.ok_or("no lease is known on this computer for that job, so its source cannot be asked for")?;
        self.work_pull_source(&work, fence, sha)
    }

    /// This hub as an `Arc` a runner can hold weakly (set by `Hub::open`).
    pub fn weak(&self) -> std::sync::Weak<Hub> {
        lock(&self.wboot.me).clone()
    }

    /// What the person set for fetching a job's source, or words saying it is not set.
    pub fn work_source_net(&self) -> Result<SourceNet, String> {
        let t = std::fs::read_to_string(self.fd().join("work").join("source.json")).map_err(|_| "the image and the address for fetching a job's source are not set (work_source, action set): jobs that name a source are refused until they are".to_string())?;
        let v: Value = serde_json::from_str(&t).map_err(|_| "the setting for fetching a job's source cannot be read: set it again".to_string())?;
        let (image, adv) = (v["image"].as_str().unwrap_or(""), v["advertise"].as_str().unwrap_or(""));
        if image.is_empty() || adv.is_empty() {
            return Err("the image and the address for fetching a job's source are not set".into());
        }
        Ok(SourceNet { fetch_image: image.into(), bind: v["bind"].as_str().filter(|b| !b.is_empty()).unwrap_or("0.0.0.0:0").into(), advertise: adv.into() })
    }

    /// Set (or, both empty, clear) the image of the init container and the address a pod reaches this computer by.
    pub fn work_source_set(&self, image: &str, advertise: &str) -> Result<(), String> {
        let path = self.fd().join("work").join("source.json");
        if image.is_empty() && advertise.is_empty() {
            let _ = std::fs::remove_file(&path);
            return Ok(());
        }
        if !crate::fleet_job::image_ok(image) {
            return Err("the image: letters, digits and . _ / - : @ only, at most 200, no leading dash".into());
        }
        let ok = !advertise.is_empty() && advertise.len() <= 253 && advertise.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '_'));
        if !ok {
            return Err("the address: a host name or an IP address a pod can reach this computer by (letters, digits and . - : only)".into());
        }
        std::fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).map_err(|e| e.to_string())?;
        std::fs::write(&path, json!({"image": image, "advertise": advertise}).to_string()).map_err(|e| format!("could not keep the setting: {e}"))?;
        self.audit("work.source.set", "the image and address for fetching a job's source were set");
        Ok(())
    }
}

#[cfg(test)]
#[path = "work_source_tests.rs"]
mod tests;
