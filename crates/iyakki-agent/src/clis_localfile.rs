//! Install a download-only program from a file the person already has (F-CLI-FILE-01).
//!
//! Some programs (OpenVPN, cryptsetup, dislocker) have no vendor build for IYAKKI's images, so their address is a setting and an
//! https host is needed. A person without such a host can name a file in their own folder instead, together with its SHA-256
//! (required, never optional). Everything after the file is read is the download route: the same size rules, the same mode,
//! the same "does it start" check, the same record and links. The check on the path happens in the core, never in the screen:
//! the file must be inside the signed-in person's home (no `..`, no link that leaves it, nobody else's folder), a regular file,
//! not empty and not larger than [`MAX_LOCAL_FILE`]. The bytes are hashed while they are copied into the manager's own
//! folder, so the file cannot change between the check and the copy; a file with another checksum is thrown away.
//! The person's click (the screen's licence card, or the approval card of the chat tool) stays the consent; this code asks for none.

use super::*;
use std::os::unix::fs::OpenOptionsExt;

/// The biggest file the person may name (the same for every program).
pub const MAX_LOCAL_FILE: u64 = 256 << 20;

/// What the next install of one program takes instead of an address: the person's home, the canonical path of the file and its SHA-256.
pub(super) struct Pick {
    pub home: PathBuf,
    pub path: PathBuf,
    pub sha256: String,
}

/// A stand-in for the network: this route never asks for one.
struct NoNet;

impl Streamer for NoNet {
    fn open(&self, _url: &str, _h: &[(String, String)]) -> Result<iyakki_proxy::StreamHead, String> {
        Err("this install uses a file you already have; nothing is fetched from the network".into())
    }
}

const OUTSIDE: &str = "the file must be inside your own folder (no `..`, no link that leaves it, nobody else's folder)";

/// The SHA-256 the person typed, as 64 lower-case hexadecimal digits.
pub fn clean_sha(text: &str) -> Result<String, String> {
    let t = text.trim();
    if t.len() == 64 && t.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(t.to_ascii_lowercase())
    } else {
        Err("the SHA-256 of the file is required: exactly 64 hexadecimal digits (0-9, a-f). Nothing is installed without it.".into())
    }
}

/// The canonical path of `path` when it is inside `home`; the words of the refusal otherwise. Names that are outside are refused
/// before the disk is looked at, so the answer does not tell whether another person's file exists.
fn locate(home: &Path, path: &str) -> Result<PathBuf, String> {
    if path.is_empty() || path.contains('\0') {
        return Err("name the file: its full path, starting with /".into());
    }
    let p = Path::new(path);
    if !p.is_absolute() {
        return Err("give the full path of the file, starting with / (for example /home/NAME/Downloads/openvpn)".into());
    }
    if p.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
        return Err(format!("`..` is not allowed in the path: {OUTSIDE}."));
    }
    let home_c = std::fs::canonicalize(home).ok();
    if !(p.starts_with(home) || home_c.as_ref().is_some_and(|h| p.starts_with(h))) {
        return Err(format!("that file is not inside your own folder: {OUTSIDE}."));
    }
    let home_c = home_c.ok_or_else(|| "your own folder could not be found".to_string())?;
    let real = std::fs::canonicalize(p).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { "that file is not there".to_string() } else { format!("that file cannot be read ({e})") })?;
    if real == home_c || !real.starts_with(&home_c) {
        return Err(format!("that path leads outside your own folder: {OUTSIDE}."));
    }
    Ok(real)
}

/// Opens the file after [`locate`], checks that it is what was located (Linux: the open descriptor's own path is read back, so a
/// swap between the check and the open is caught) and a plain, non-empty file within the cap.
fn open_checked(home: &Path, path: &str) -> Result<(std::fs::File, PathBuf, u64), String> {
    let real = locate(home, path)?;
    // used by the Linux check below (the descriptor's own path)
    #[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
    let home_c = std::fs::canonicalize(home).map_err(|_| "your own folder could not be found".to_string())?;
    let meta = std::fs::metadata(&real).map_err(|e| format!("that file cannot be read ({e})"))?;
    if !meta.is_file() {
        return Err("that is not a file (a folder or a device cannot be installed)".into());
    }
    let file = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(&real).map_err(|e| format!("that file cannot be read ({e})"))?;
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        if let Ok(now) = std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd())) {
            if !now.starts_with(&home_c) {
                return Err(format!("that path leads outside your own folder: {OUTSIDE}."));
            }
        }
    }
    let m = file.metadata().map_err(|e| format!("that file cannot be read ({e})"))?;
    if !m.is_file() {
        return Err("that is not a file (a folder or a device cannot be installed)".into());
    }
    if m.len() == 0 {
        return Err("that file is empty".into());
    }
    if m.len() > MAX_LOCAL_FILE {
        return Err(format!("that file is {} MB, more than the {} MB allowed", m.len() >> 20, MAX_LOCAL_FILE >> 20));
    }
    Ok((file, real, m.len()))
}

impl CliManager {
    /// Tests only: the people's homes are the folders of `parent` instead of the system's.
    #[doc(hidden)]
    pub fn set_home_parent(&self, parent: &Path) {
        *self.home_parent.lock().unwrap_or_else(|e| e.into_inner()) = Some(parent.into());
    }

    /// [`install_from_file`](Self::install_from_file) for the signed-in person `by`: their home is the only place the file may come from.
    pub fn install_from_file_for(self: &Arc<Self>, id: &str, path: &str, sha256: &str, by: &str) -> Result<String, String> {
        if !iyakki_sec::policy::valid_username(by) {
            return Err("nobody is signed in: sign in first".into());
        }
        let parent = self.home_parent.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let home = match parent {
            Some(p) => p.join(by),
            None => crate::scope::user_home(by),
        };
        self.install_from_file(id, &home, path, sha256, by)
    }

    /// Starts installing a download-only program from a file in `home` whose SHA-256 is `sha256`, and returns at once with the words
    /// that say what started; `job` follows it like any install. Every check of the path, the size and the checksum format is done
    /// before anything starts; a checksum that does not match is found while the file is copied and ends the job with an error and
    /// nothing kept. `by` is the signed-in person.
    pub fn install_from_file(self: &Arc<Self>, id: &str, home: &Path, path: &str, sha256: &str, by: &str) -> Result<String, String> {
        let d = def(id).ok_or_else(|| format!("`{id}` is not in the list: {}", CATALOG.iter().filter(|d| matches!(d.source, Source::Setting(_))).map(|d| d.id).collect::<Vec<_>>().join(", ")))?;
        if !matches!(d.source, Source::Setting(_)) {
            return Err(format!("{} ({}) is downloaded from its vendor with the install button; installing from a file is only for programs that have no vendor build for IYAKKI's images.", d.name, d.id));
        }
        let sha = clean_sha(sha256)?;
        let (_file, real, len) = open_checked(home, path)?;
        arch()?;
        let name = real.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.local.lock().unwrap_or_else(|e| e.into_inner()).insert(d.id.into(), Pick { home: home.into(), path: real, sha256: sha.clone() });
        if let Err(e) = self.start_job(d, Arc::new(NoNet), by) {
            self.local.lock().unwrap_or_else(|e| e.into_inner()).remove(d.id);
            return Err(e);
        }
        Ok(format!("Installing {} from your file {name} ({} MB). It is kept only if its SHA-256 is {}…; any other file is thrown away. Progress is in the CLI tile.", d.name, len.div_ceil(1 << 20).max(1), &sha[..12]))
    }

    /// The part of the install that reads the file: copies it into `tmp` while hashing it, keeps it only when the checksum is the one
    /// given, and puts the program (or the unpacked archive) into `target`.
    pub(super) fn place_local(&self, d: &CliDef, pick: &Pick, target: &Path, tmp: &Path) -> Result<(), String> {
        self.set_job(d.id, |j| j.phase = "reading your file".into());
        let (file, real, len) = open_checked(&pick.home, &pick.path.display().to_string())?;
        self.set_job(d.id, |j| j.total = len);
        let dl = tmp.join(format!("{}.download", d.id));
        let copied = (|| -> Result<String, String> {
            let mut out = std::io::BufWriter::new(std::fs::File::create(&dl).map_err(|e| e.to_string())?);
            let (mut hasher, mut body, mut got) = (Sha256::new(), file.take(MAX_LOCAL_FILE + 1), 0u64);
            let mut buf = vec![0u8; 128 * 1024];
            loop {
                let n = body.read(&mut buf).map_err(|e| format!("the file could not be read: {e}"))?;
                if n == 0 {
                    break;
                }
                got += n as u64;
                if got > MAX_LOCAL_FILE {
                    return Err(format!("that file is larger than the {} MB allowed", MAX_LOCAL_FILE >> 20));
                }
                hasher.update(&buf[..n]);
                out.write_all(&buf[..n]).map_err(|e| e.to_string())?;
                self.set_job(d.id, |j| j.done = got);
            }
            out.flush().map_err(|e| e.to_string())?;
            Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
        })();
        let got_hash = match copied {
            Ok(h) => h,
            Err(e) => {
                let _ = std::fs::remove_file(&dl);
                return Err(e);
            }
        };
        if got_hash != pick.sha256 {
            let _ = std::fs::remove_file(&dl);
            return Err(format!("the file does not match the SHA-256 you gave (expected {}…, got {}…); nothing was installed", &pick.sha256[..12], &got_hash[..12]));
        }
        self.set_job(d.id, |j| j.phase = "unpacking".into());
        let name = real.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        let r = self.unpack_download(d, &dl, &name, target, tmp);
        let _ = std::fs::remove_file(&dl);
        r
    }
}
