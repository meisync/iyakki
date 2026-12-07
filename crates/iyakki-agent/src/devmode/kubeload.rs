//! `kube load` (F-K8S-36): put a source tree into a volume claim of the developer namespace, so a build Job can read it.
//!
//! A developer namespace may not mount a host folder and its network policy keeps pods away from the home network, so a pod has no
//! way to fetch private sources. The computer pushes a plain `.tar` (`git archive`) with `iyakki dev files push` into its sandbox on
//! the device; the core then unpacks it into the folder that backs the claim. The unpacking is the core's own code, never a `tar`
//! program, and it only creates plain files and folders:
//!
//! * a member name that is empty, absolute, holds a NUL or a `..` part is refused (the whole load stops, nothing half-trusted stays);
//! * links, devices and FIFOs are skipped and counted, never created;
//! * every file is made new (`create_new`), with mode 0644 or 0755, and the tree is handed to the pod's user;
//! * the target folder is emptied first without following links, and the number of members and bytes is capped.
//!
//! The caller makes sure no pod mounts the claim while this runs (the pod's own user could swap folders for links under the core).

use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Most members and most bytes of one load.
pub const MAX_MEMBERS: usize = 400_000;
pub const MAX_BYTES: u64 = 4 << 30;
/// Longest member name kept.
const MAX_NAME: usize = 4096;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub files: usize,
    pub dirs: usize,
    pub skipped: usize,
    pub bytes: u64,
}

impl Stats {
    pub fn text(&self) -> String {
        let mut t = format!("{} files, {} folders, {} MiB", self.files, self.dirs, self.bytes >> 20);
        if self.skipped > 0 {
            t.push_str(&format!(" ({} links or special entries skipped)", self.skipped));
        }
        t
    }
}

/// A member name as a relative path of plain parts, or the reason it is refused.
pub fn safe_rel(name: &str) -> Result<PathBuf, String> {
    if name.is_empty() || name.len() > MAX_NAME || name.contains('\0') || name.starts_with('/') || name.contains('\\') {
        return Err(format!("the member name {:?} is refused (empty, absolute or odd)", name.chars().take(60).collect::<String>()));
    }
    let mut p = PathBuf::new();
    for part in name.split('/') {
        match part {
            "" | "." => {}
            ".." => return Err(format!("the member name {:?} goes up with .. and is refused", name.chars().take(60).collect::<String>())),
            x => p.push(x),
        }
    }
    if p.as_os_str().is_empty() {
        return Err("a member with no name".into());
    }
    Ok(p)
}

fn octal(b: &[u8]) -> Result<u64, String> {
    // base-256 (the high bit of the first byte) for sizes of 8 GiB and more: refused, our cap is far below
    if b.first().is_some_and(|c| c & 0x80 != 0) {
        return Err("a member of 8 GiB or more".into());
    }
    let s: String = b.iter().take_while(|c| **c != 0).map(|c| *c as char).collect();
    let s = s.trim();
    if s.is_empty() {
        return Ok(0);
    }
    u64::from_str_radix(s, 8).map_err(|_| "a number in a header could not be read".to_string())
}

fn cstr(b: &[u8]) -> String {
    String::from_utf8_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())]).into_owned()
}

/// The `path` and `size` records of a pax header block.
fn pax(data: &[u8]) -> (Option<String>, Option<u64>) {
    let (mut path, mut size) = (None, None);
    let mut rest = data;
    while let Some(sp) = rest.iter().position(|c| *c == b' ') {
        let Ok(len) = std::str::from_utf8(&rest[..sp]).unwrap_or("").parse::<usize>() else { break };
        if len <= sp + 1 || len > rest.len() {
            break;
        }
        let rec = &rest[sp + 1..len];
        let rec = rec.strip_suffix(b"\n").unwrap_or(rec);
        if let Some(eq) = rec.iter().position(|c| *c == b'=') {
            let (k, v) = (&rec[..eq], &rec[eq + 1..]);
            match k {
                b"path" => path = Some(String::from_utf8_lossy(v).into_owned()),
                b"size" => size = String::from_utf8_lossy(v).parse().ok(),
                _ => {}
            }
        }
        rest = &rest[len..];
    }
    (path, size)
}

fn read_block(r: &mut dyn Read, buf: &mut [u8; 512]) -> Result<bool, String> {
    let mut got = 0;
    while got < 512 {
        let n = r.read(&mut buf[got..]).map_err(|e| format!("reading the archive: {e}"))?;
        if n == 0 {
            return if got == 0 { Ok(false) } else { Err("the archive ends in the middle of a block".into()) };
        }
        got += n;
    }
    Ok(true)
}

fn read_exact_vec(r: &mut dyn Read, n: u64) -> Result<Vec<u8>, String> {
    if n > (1 << 20) {
        return Err("a header record longer than 1 MiB".into());
    }
    let padded = n.div_ceil(512) * 512;
    let mut v = vec![0u8; padded as usize];
    r.read_exact(&mut v).map_err(|_| "the archive ends inside a header record".to_string())?;
    v.truncate(n as usize);
    Ok(v)
}

fn skip(r: &mut dyn Read, n: u64) -> Result<(), String> {
    let padded = n.div_ceil(512) * 512;
    let copied = std::io::copy(&mut r.take(padded), &mut std::io::sink()).map_err(|e| format!("reading the archive: {e}"))?;
    if copied < padded {
        return Err("the archive ends inside a member".into());
    }
    Ok(())
}

fn give(path: &Path, owner: Option<(u32, u32)>) -> Result<(), String> {
    if let Some((u, g)) = owner {
        std::os::unix::fs::lchown(path, Some(u), Some(g)).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

/// Unpack a tar stream into `dest` (which must exist and be an empty real folder). `owner` hands every file and folder to a user.
pub fn extract(r: &mut dyn Read, dest: &Path, owner: Option<(u32, u32)>) -> Result<Stats, String> {
    let mut st = Stats::default();
    let mut next_name: Option<String> = None;
    let mut next_size: Option<u64> = None;
    let mut zero_blocks = 0;
    let mut b = [0u8; 512];
    loop {
        if !read_block(r, &mut b)? {
            break;
        }
        if b.iter().all(|c| *c == 0) {
            zero_blocks += 1;
            if zero_blocks >= 2 {
                break;
            }
            continue;
        }
        zero_blocks = 0;
        // the checksum guards against reading a file that is not a tar at all
        let sum: u32 = b.iter().enumerate().map(|(i, c)| if (148..156).contains(&i) { 32 } else { *c as u32 }).sum();
        if octal(&b[148..156]).ok() != Some(sum as u64) {
            return Err("this is not a tar archive (a header does not add up)".into());
        }
        let mut size = octal(&b[124..136])?;
        let kind = b[156];
        let mut name = cstr(&b[0..100]);
        if &b[257..262] == b"ustar" {
            let prefix = cstr(&b[345..500]);
            if !prefix.is_empty() {
                name = format!("{prefix}/{name}");
            }
        }
        match kind {
            b'x' => {
                let data = read_exact_vec(r, size)?;
                let (p, s) = pax(&data);
                next_name = p.or(next_name);
                next_size = s.or(next_size);
                continue;
            }
            b'g' => {
                skip(r, size)?;
                continue;
            }
            b'L' => {
                let data = read_exact_vec(r, size)?;
                next_name = Some(cstr(&data));
                continue;
            }
            _ => {}
        }
        if let Some(n) = next_name.take() {
            name = n;
        }
        if let Some(s) = next_size.take() {
            size = s;
        }
        st.bytes = st.bytes.saturating_add(size);
        if st.files + st.dirs + st.skipped >= MAX_MEMBERS {
            return Err(format!("more than {MAX_MEMBERS} members: refused"));
        }
        if st.bytes > MAX_BYTES {
            return Err(format!("more than {} GiB: refused", MAX_BYTES >> 30));
        }
        match kind {
            b'5' => {
                let rel = safe_rel(name.trim_end_matches('/'))?;
                let target = dest.join(&rel);
                fs::create_dir_all(&target).map_err(|e| format!("{}: {e}", rel.display()))?;
                fs::set_permissions(&target, fs::Permissions::from_mode(0o755)).map_err(|e| format!("{}: {e}", rel.display()))?;
                // a parent that this member made on the way is handed over too
                let mut up = target.as_path();
                while up != dest && up.starts_with(dest) {
                    give(up, owner)?;
                    up = up.parent().unwrap_or(dest);
                }
                st.dirs += 1;
            }
            b'0' | 0 => {
                let rel = safe_rel(&name)?;
                let target = dest.join(&rel);
                if let Some(parent) = target.parent() {
                    fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", rel.display()))?;
                    let mut up = parent;
                    while up != dest && up.starts_with(dest) {
                        give(up, owner)?;
                        up = up.parent().unwrap_or(dest);
                    }
                }
                let exec = octal(&b[100..108]).unwrap_or(0o644) & 0o111 != 0;
                let mut f = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(if exec { 0o755 } else { 0o644 })
                    .open(&target)
                    .map_err(|e| format!("{}: {e}", rel.display()))?;
                let copied = std::io::copy(&mut r.take(size), &mut f).map_err(|e| format!("{}: {e}", rel.display()))?;
                if copied < size {
                    return Err(format!("{}: the archive ends inside this file", rel.display()));
                }
                f.flush().map_err(|e| format!("{}: {e}", rel.display()))?;
                give(&target, owner)?;
                let pad = size.div_ceil(512) * 512 - size;
                if pad > 0 {
                    skip_exact(r, pad)?;
                }
                st.files += 1;
            }
            _ => {
                // links, devices, FIFOs: never created
                skip(r, size)?;
                st.skipped += 1;
            }
        }
    }
    Ok(st)
}

fn skip_exact(r: &mut dyn Read, n: u64) -> Result<(), String> {
    let copied = std::io::copy(&mut r.take(n), &mut std::io::sink()).map_err(|e| format!("reading the archive: {e}"))?;
    if copied < n {
        return Err("the archive ends inside a member".into());
    }
    Ok(())
}

/// A folder name inside the volume: one plain part.
pub fn valid_sub(sub: &str) -> bool {
    !sub.is_empty() && sub.len() <= 63 && !sub.starts_with('.') && sub.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

/// Empty `target` (made if missing) without following links, then unpack `tar` into it.
pub fn load_into(volume: &Path, sub: &str, tar: &Path, owner: Option<(u32, u32)>) -> Result<Stats, String> {
    if !volume.is_dir() {
        return Err(format!("{} is not a folder", volume.display()));
    }
    if !valid_sub(sub) {
        return Err("the folder name in the volume is letters, digits, - _ . (not starting with a dot)".into());
    }
    let m = fs::metadata(tar).map_err(|e| format!("{}: {e}", tar.display()))?;
    if !m.is_file() {
        return Err(format!("{} is not a regular file", tar.display()));
    }
    let target = volume.join(sub);
    match fs::symlink_metadata(&target) {
        Ok(m) if m.is_dir() => fs::remove_dir_all(&target).map_err(|e| format!("{}: {e}", target.display()))?,
        Ok(_) => fs::remove_file(&target).map_err(|e| format!("{}: {e}", target.display()))?,
        Err(_) => {}
    }
    fs::create_dir(&target).map_err(|e| format!("{}: {e}", target.display()))?;
    give(&target, owner)?;
    let mut f = std::io::BufReader::with_capacity(1 << 20, fs::File::open(tar).map_err(|e| format!("{}: {e}", tar.display()))?);
    let r = extract(&mut f, &target, owner);
    if r.is_err() {
        // nothing half-loaded stays
        let _ = fs::remove_dir_all(&target);
    }
    r
}
