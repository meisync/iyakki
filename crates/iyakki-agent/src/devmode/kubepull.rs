//! `kube pull` (F-K8S-38): read a result folder of a volume claim of the developer namespace (a built WASM tile, a binary, a log)
//! and pack it as a plain tar, the reverse of [`super::kubeload`] and under the same rules. The packing is the core's own code, never
//! a `tar` program:
//!
//! * the folder is named from the volume's root by plain parts (no `..`, nothing absolute); a link anywhere on the way is refused,
//!   and nothing outside the volume is ever read;
//! * links, devices, FIFOs, sockets and names that cannot travel (not UTF-8, a backslash) are skipped and counted, never followed;
//! * every file is opened without following a link and read for exactly the size it had when it was opened;
//! * the number of members and the bytes are capped before the file is kept; a refused or failed pack leaves nothing behind;
//! * the tar is written next to its place under a temporary name (mode 0600) and moved in at the end; a plain file there is
//!   replaced, a folder or a link is refused.
//!
//! The caller makes sure no pod mounts the claim while this runs ([`super::kubedev::KubeRunner::pvc_dir`] refuses otherwise): a pod's
//! own user could swap folders for links under the core.

use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use super::kubeload::{MAX_BYTES, MAX_MEMBERS};
pub use super::kubeload::Stats;

/// The deepest folder nesting that is packed.
const MAX_DEPTH: usize = 64;

fn mib(n: u64) -> String {
    if n >= 1 << 20 { format!("{} MiB", n >> 20) } else { format!("{n} bytes") }
}

/// The parts of a folder name, or the reason it is refused.
fn parts_of(from: &str) -> Result<Vec<String>, String> {
    if from.is_empty() {
        return Err("--from is empty: name a folder of the volume".into());
    }
    if from.contains('\0') || from.contains('\\') || from.len() > 4096 {
        return Err("--from has an odd character: a folder name of the volume is plain parts split by /".into());
    }
    if from.starts_with('/') {
        return Err("--from is absolute: name the folder from the volume's root, like out/tiles".into());
    }
    let mut v = Vec::new();
    for p in from.split('/') {
        match p {
            "" | "." => {}
            ".." => return Err("--from goes up with ..: only folders inside the volume can be pulled".into()),
            x => v.push(x.to_string()),
        }
    }
    if v.is_empty() {
        return Err("--from is empty: name a folder of the volume".into());
    }
    Ok(v)
}

/// The name alone, before the cluster is asked (the route refuses a bad one early).
pub fn check_from(from: &str) -> Result<(), String> {
    parts_of(from).map(|_| ())
}

/// The folder `from` inside `volume`, walked part by part with no link taken.
pub fn folder_in(volume: &Path, from: &str) -> Result<PathBuf, String> {
    let mut cur = volume.to_path_buf();
    for p in parts_of(from)? {
        cur.push(&p);
        let m = fs::symlink_metadata(&cur).map_err(|_| format!("no folder named {p:?} in the volume on the way to {from:?}"))?;
        if m.file_type().is_symlink() {
            return Err(format!("{p:?} is a link: links are never followed (a pull reads real folders of the volume only)"));
        }
        if !m.is_dir() {
            return Err(format!("{p:?} is not a folder: --from names a folder (a single file goes in a folder of its own)"));
        }
    }
    Ok(cur)
}

fn octal(n: u64, width: usize) -> Vec<u8> {
    let mut s = format!("{n:0w$o}", w = width - 1).into_bytes();
    s.push(0);
    s
}

fn header(name: &str, kind: u8, size: u64, mode: u32, mtime: u64) -> [u8; 512] {
    let mut h = [0u8; 512];
    let nb = name.as_bytes();
    let n = nb.len().min(100);
    h[..n].copy_from_slice(&nb[..n]);
    h[100..108].copy_from_slice(&octal(mode as u64, 8));
    h[108..116].copy_from_slice(&octal(0, 8));
    h[116..124].copy_from_slice(&octal(0, 8));
    h[124..136].copy_from_slice(&octal(size, 12));
    h[136..148].copy_from_slice(&octal(mtime, 12));
    h[156] = kind;
    h[257..263].copy_from_slice(b"ustar\0");
    h[263..265].copy_from_slice(b"00");
    h[148..156].copy_from_slice(b"        ");
    let sum: u32 = h.iter().map(|c| *c as u32).sum();
    h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    h
}

/// A pax record `LEN path=NAME\n` whose LEN counts itself.
fn pax_path(name: &str) -> Vec<u8> {
    let body = format!(" path={name}\n");
    let mut len = body.len() + 1;
    loop {
        let s = format!("{len}{body}");
        if s.len() == len {
            return s.into_bytes();
        }
        len = s.len();
    }
}

struct Writer<'a> {
    f: &'a mut fs::File,
}

impl Writer<'_> {
    fn put(&mut self, b: &[u8]) -> Result<(), String> {
        self.f.write_all(b).map_err(|e| format!("writing the tar: {e}"))
    }
    fn pad(&mut self, size: u64) -> Result<(), String> {
        let rest = (512 - size % 512) % 512;
        self.put(&vec![0u8; rest as usize])
    }
    fn entry(&mut self, name: &str, kind: u8, size: u64, mode: u32, mtime: u64) -> Result<(), String> {
        if name.len() > 100 {
            let rec = pax_path(name);
            self.put(&header("PaxHeader", b'x', rec.len() as u64, 0o644, 0))?;
            self.put(&rec)?;
            self.pad(rec.len() as u64)?;
        }
        self.put(&header(name, kind, size, mode, mtime))
    }
}

/// The most the pull of one folder reads: [`MAX_MEMBERS`] members and [`MAX_BYTES`] bytes (the same caps as a load).
pub fn pack(volume: &Path, from: &str, out: &Path) -> Result<Stats, String> {
    pack_capped(volume, from, out, MAX_MEMBERS, MAX_BYTES)
}

pub fn pack_capped(volume: &Path, from: &str, out: &Path, max_members: usize, max_bytes: u64) -> Result<Stats, String> {
    if !volume.is_dir() {
        return Err(format!("{} is not a folder", volume.display()));
    }
    let root = folder_in(volume, from)?;
    match fs::symlink_metadata(out) {
        Ok(m) if !m.is_file() => return Err(format!("{} is not a plain file (a folder or a link is never replaced)", out.display())),
        _ => {}
    }
    let name = out.file_name().and_then(|n| n.to_str()).ok_or("the output name is odd")?;
    let tmp = out.with_file_name(format!(".{name}.part-{}", std::process::id()));
    let _ = fs::remove_file(&tmp);
    let mut f = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp).map_err(|e| format!("{}: {e}", out.display()))?;
    let r = walk(&root, &mut f, max_members, max_bytes).and_then(|st| {
        f.flush().map_err(|e| format!("writing the tar: {e}"))?;
        f.sync_all().map_err(|e| format!("writing the tar: {e}"))?;
        Ok(st)
    });
    drop(f);
    match r {
        Ok(st) => match fs::rename(&tmp, out) {
            Ok(()) => Ok(st),
            Err(e) => {
                let _ = fs::remove_file(&tmp);
                Err(format!("{}: {e}", out.display()))
            }
        },
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

fn walk(root: &Path, f: &mut fs::File, max_members: usize, max_bytes: u64) -> Result<Stats, String> {
    let mut w = Writer { f };
    let mut st = Stats::default();
    // folders still to read, with their name in the tar and their depth
    let mut todo: Vec<(PathBuf, String, usize)> = vec![(root.to_path_buf(), String::new(), 0)];
    while let Some((dir, prefix, depth)) = todo.pop() {
        if depth > MAX_DEPTH {
            return Err(format!("folders are nested deeper than {MAX_DEPTH}: refused"));
        }
        let mut names: Vec<std::ffi::OsString> = fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))?.filter_map(|e| e.ok()).map(|e| e.file_name()).collect();
        names.sort();
        let mut subs = Vec::new();
        for n in names {
            if st.files + st.dirs + st.skipped >= max_members {
                return Err(format!("more than {max_members} members: refused"));
            }
            let Some(s) = n.to_str().filter(|s| !s.contains('\\') && !s.contains('\0')) else {
                st.skipped += 1;
                continue;
            };
            let path = dir.join(&n);
            let rel = if prefix.is_empty() { s.to_string() } else { format!("{prefix}/{s}") };
            let m = fs::symlink_metadata(&path).map_err(|e| format!("{rel}: {e}"))?;
            let mtime = m.mtime().max(0) as u64;
            if m.is_dir() {
                w.entry(&format!("{rel}/"), b'5', 0, 0o755, mtime)?;
                st.dirs += 1;
                subs.push((path, rel, depth + 1));
            } else if m.is_file() {
                let mut file = OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW).open(&path).map_err(|e| format!("{rel}: {e}"))?;
                let meta = file.metadata().map_err(|e| format!("{rel}: {e}"))?;
                if !meta.is_file() {
                    st.skipped += 1;
                    continue;
                }
                let size = meta.len();
                st.bytes = st.bytes.saturating_add(size);
                if st.bytes > max_bytes {
                    return Err(format!("the folder is larger than {}: refused", mib(max_bytes)));
                }
                let mode = if meta.permissions().mode() & 0o111 != 0 { 0o755 } else { 0o644 };
                w.entry(&rel, b'0', size, mode, mtime)?;
                let copied = std::io::copy(&mut (&mut file).take(size), w.f).map_err(|e| format!("{rel}: {e}"))?;
                if copied < size {
                    return Err(format!("{rel}: the file got shorter while it was read"));
                }
                w.pad(size)?;
                st.files += 1;
            } else {
                // links, devices, FIFOs, sockets: never followed, never packed
                st.skipped += 1;
            }
        }
        // read the folders in name order
        todo.extend(subs.into_iter().rev());
    }
    w.put(&[0u8; 1024])?;
    Ok(st)
}
