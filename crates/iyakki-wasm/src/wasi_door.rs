//! F-SDK-9102: a WASI door for an app's root, read-only first. WHAT: [`Sandbox::with_wasi_root`] gives a guest ONE preopened folder (fd 3, the name `/`) over a [`RootRead`]
//! and the six calls of `wasi_snapshot_preview1` a reader needs: `fd_prestat_get`, `fd_prestat_dir_name`, `path_open`, `fd_read`, `fd_seek`, `fd_filestat_get`, `fd_close`
//! (and `fd_write`, which only ever answers "read-only"). The guest sees the root as `/` and never a real path; every path goes through `RootRead::read`, which for an
//! app root is `iyakki_approot::AppRoot::read` (`..`, a NUL and a link that leads out are refused there, one place that decides). WHY the smallest door: tiles keep no
//! WASI today ("guests get no WASI", the `iyakki.*` imports and tokens are the only window); this adds the one thing F-SDK-9102 needs and nothing more: no directory
//! listing, no create, no write, no delete, no clock, no environment, no `proc_exit`.
//! Stricter choices (the plan was silent): a file is read whole at `path_open` and capped at [`MAX_FILE`]; at most [`MAX_OPEN`] files are open at once; a write right, a
//! create flag or an append flag in `path_open` is refused with `EROFS`; the fd table belongs to the door, so give each sandbox its own door.
//! HOW to remove: delete this file, its `mod` line in `lib.rs` and the dependency line on `iyakki-approot`.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use wasmtime::{Extern, Val, ValType};

use crate::Sandbox;

/// The biggest file a guest may open through the door (read whole).
pub const MAX_FILE: usize = 16 * 1024 * 1024;
/// The most files a guest may hold open at once.
pub const MAX_OPEN: usize = 32;
/// The preopened folder's descriptor (0 to 2 are the usual three).
pub const ROOT_FD: i32 = 3;

/// WASI error numbers used here.
pub mod wasi {
    pub const OK: i32 = 0;
    pub const EACCES: i32 = 2;
    pub const EBADF: i32 = 8;
    pub const EFBIG: i32 = 22;
    pub const EINVAL: i32 = 28;
    pub const EIO: i32 = 29;
    pub const ENOENT: i32 = 44;
    pub const EROFS: i32 = 69;
    pub const ENOTCAPABLE: i32 = 76;
}

/// Why a read through the door failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RootReadError {
    NotFound,
    /// The path leaves the root (or is not a plain path).
    Outside,
    Io,
}

/// What the door needs from a root: read one file by the guest's own path.
pub trait RootRead: Send + Sync {
    fn read(&self, path: &str) -> Result<Vec<u8>, RootReadError>;
}

impl RootRead for iyakki_approot::AppRoot {
    fn read(&self, path: &str) -> Result<Vec<u8>, RootReadError> {
        match iyakki_approot::AppRoot::read(self, path) {
            Ok(b) => Ok(b),
            Err(iyakki_approot::RootError::Outside | iyakki_approot::RootError::BadId) => Err(RootReadError::Outside),
            // a missing file is an Io error of the root; tell the two apart by asking the file system's own words
            Err(iyakki_approot::RootError::Io(e)) if e.contains("No such file") || e.contains("os error 2") => Err(RootReadError::NotFound),
            Err(_) => Err(RootReadError::Io),
        }
    }
}

#[derive(Default)]
struct Fds {
    next: i32,
    files: BTreeMap<i32, (Vec<u8>, usize)>,
}

fn le32(mem: &mut [u8], at: i32, v: u32) -> bool {
    match usize::try_from(at).ok().and_then(|a| mem.get_mut(a..a.checked_add(4)?)) {
        Some(s) => {
            s.copy_from_slice(&v.to_le_bytes());
            true
        }
        None => false,
    }
}

fn le64(mem: &mut [u8], at: i32, v: u64) -> bool {
    match usize::try_from(at).ok().and_then(|a| mem.get_mut(a..a.checked_add(8)?)) {
        Some(s) => {
            s.copy_from_slice(&v.to_le_bytes());
            true
        }
        None => false,
    }
}

fn rd32(mem: &[u8], at: i32) -> Option<u32> {
    let a = usize::try_from(at).ok()?;
    Some(u32::from_le_bytes(mem.get(a..a.checked_add(4)?)?.try_into().ok()?))
}

fn i(v: &Val) -> i32 {
    v.i32().unwrap_or(0)
}

fn l(v: &Val) -> i64 {
    v.i64().unwrap_or(0)
}

type Door = Arc<dyn Fn(&mut [u8], &[Val]) -> i32 + Send + Sync>;

impl Sandbox {
    /// Give the guest a read-only preopened folder `/` over `root` (see the module doc for what is and is not in the door).
    pub fn with_wasi_root(mut self, root: Arc<dyn RootRead>) -> Sandbox {
        use ValType::{I32, I64};
        let fds = Arc::new(Mutex::new(Fds { next: ROOT_FD + 1, files: BTreeMap::new() }));
        let mut linker = (*self.linker).clone();
        let mut add = |name: &str, params: Vec<ValType>, f: Door| {
            let ty = wasmtime::FuncType::new(&self.engine, params, [I32]);
            let _ = linker.func_new("wasi_snapshot_preview1", name, ty, move |mut c, args, results| {
                let mem = match c.get_export("memory") {
                    Some(Extern::Memory(m)) => m,
                    _ => {
                        results[0] = Val::I32(wasi::EIO);
                        return Ok(());
                    }
                };
                results[0] = Val::I32(f(mem.data_mut(&mut c), args));
                Ok(())
            });
        };
        // fd_prestat_get(fd, buf): the one preopened folder, a directory whose name is one byte long
        add("fd_prestat_get", vec![I32, I32], Arc::new(|m, a| {
            if i(&a[0]) != ROOT_FD {
                return wasi::EBADF;
            }
            let at = i(&a[1]);
            if le32(m, at, 0) && le32(m, at + 4, 1) { wasi::OK } else { wasi::EIO }
        }));
        add("fd_prestat_dir_name", vec![I32, I32, I32], Arc::new(|m, a| {
            if i(&a[0]) != ROOT_FD {
                return wasi::EBADF;
            }
            match usize::try_from(i(&a[1])).ok().and_then(|p| m.get_mut(p)) {
                Some(b) if i(&a[2]) >= 1 => {
                    *b = b'/';
                    wasi::OK
                }
                _ => wasi::EINVAL,
            }
        }));
        let (r, f) = (root, fds.clone());
        // path_open(dirfd, dirflags, path, path_len, oflags, rights_base: i64, rights_inheriting: i64, fdflags, opened_fd_ptr)
        add("path_open", vec![I32, I32, I32, I32, I32, I64, I64, I32, I32], Arc::new(move |m, a| {
            const RIGHT_WRITE: i64 = 1 << 6;
            if i(&a[0]) != ROOT_FD {
                return wasi::EBADF;
            }
            // read only: no create, truncate, exclusive or directory flag, no write right, no append
            if i(&a[4]) != 0 || l(&a[5]) & RIGHT_WRITE != 0 || i(&a[7]) & 1 != 0 {
                return wasi::EROFS;
            }
            let (Ok(p), Ok(n)) = (usize::try_from(i(&a[2])), usize::try_from(i(&a[3]))) else { return wasi::EINVAL };
            let Some(path) = p.checked_add(n).and_then(|e| m.get(p..e)).and_then(|b| std::str::from_utf8(b).ok()).map(str::to_string) else { return wasi::EINVAL };
            let mut fds = f.lock().unwrap_or_else(|e| e.into_inner());
            if fds.files.len() >= MAX_OPEN {
                return wasi::EACCES;
            }
            let bytes = match r.read(&path) {
                Ok(b) if b.len() <= MAX_FILE => b,
                Ok(_) => return wasi::EFBIG,
                Err(RootReadError::NotFound) => return wasi::ENOENT,
                Err(RootReadError::Outside) => return wasi::ENOTCAPABLE,
                Err(RootReadError::Io) => return wasi::EIO,
            };
            let fd = fds.next;
            fds.next += 1;
            fds.files.insert(fd, (bytes, 0));
            if le32(m, i(&a[8]), fd as u32) { wasi::OK } else { fds.files.remove(&fd); wasi::EIO }
        }));
        let f = fds.clone();
        // fd_read(fd, iovs, iovs_len, nread_ptr)
        add("fd_read", vec![I32, I32, I32, I32], Arc::new(move |m, a| {
            let mut fds = f.lock().unwrap_or_else(|e| e.into_inner());
            let Some((data, pos)) = fds.files.get_mut(&i(&a[0])) else { return wasi::EBADF };
            let mut total = 0usize;
            for k in 0..i(&a[2]).max(0) {
                let base = i(&a[1]).wrapping_add(k.wrapping_mul(8));
                let (Some(ptr), Some(len)) = (rd32(m, base), rd32(m, base.wrapping_add(4))) else { return wasi::EINVAL };
                let n = (len as usize).min(data.len() - *pos);
                let Some(dst) = (ptr as usize).checked_add(n).and_then(|e| m.get_mut(ptr as usize..e)) else { return wasi::EINVAL };
                dst.copy_from_slice(&data[*pos..*pos + n]);
                *pos += n;
                total += n;
            }
            if le32(m, i(&a[3]), total as u32) { wasi::OK } else { wasi::EINVAL }
        }));
        let f = fds.clone();
        // fd_seek(fd, offset: i64, whence, newoffset_ptr)
        add("fd_seek", vec![I32, I64, I32, I32], Arc::new(move |m, a| {
            let mut fds = f.lock().unwrap_or_else(|e| e.into_inner());
            let Some((data, pos)) = fds.files.get_mut(&i(&a[0])) else { return wasi::EBADF };
            let base = match i(&a[2]) {
                0 => 0i64,
                1 => *pos as i64,
                2 => data.len() as i64,
                _ => return wasi::EINVAL,
            };
            match base.checked_add(l(&a[1])) {
                Some(t) if t >= 0 => {
                    *pos = (t as usize).min(data.len());
                    if le64(m, i(&a[3]), t as u64) { wasi::OK } else { wasi::EINVAL }
                }
                _ => wasi::EINVAL,
            }
        }));
        let f = fds.clone();
        // fd_filestat_get(fd, buf): a regular file of this size (the other fields are zero)
        add("fd_filestat_get", vec![I32, I32], Arc::new(move |m, a| {
            let fds = f.lock().unwrap_or_else(|e| e.into_inner());
            let Some((data, _)) = fds.files.get(&i(&a[0])) else { return wasi::EBADF };
            let at = i(&a[1]);
            let Some(buf) = usize::try_from(at).ok().and_then(|p| m.get_mut(p..p.checked_add(64)?)) else { return wasi::EINVAL };
            buf.fill(0);
            buf[16] = 4; // filetype: regular file
            buf[24..32].copy_from_slice(&1u64.to_le_bytes());
            buf[32..40].copy_from_slice(&(data.len() as u64).to_le_bytes());
            wasi::OK
        }));
        let f = fds.clone();
        add("fd_close", vec![I32], Arc::new(move |_m, a| {
            if f.lock().unwrap_or_else(|e| e.into_inner()).files.remove(&i(&a[0])).is_some() { wasi::OK } else { wasi::EBADF }
        }));
        let f = fds;
        // fd_write(fd, iovs, iovs_len, nwritten_ptr): the door is read only
        add("fd_write", vec![I32, I32, I32, I32], Arc::new(move |_m, a| {
            if f.lock().unwrap_or_else(|e| e.into_inner()).files.contains_key(&i(&a[0])) || i(&a[0]) == ROOT_FD { wasi::EROFS } else { wasi::EBADF }
        }));
        self.linker = Arc::new(linker);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SandboxConfig;
    use iyakki_sec::CapabilityStore;
    use iyakki_vfs::MemFs;

    /// A made-up root: a few files by their path in the guest's words.
    struct Files(Vec<(&'static str, Vec<u8>)>);
    impl RootRead for Files {
        fn read(&self, path: &str) -> Result<Vec<u8>, RootReadError> {
            if path.contains("..") {
                return Err(RootReadError::Outside);
            }
            self.0.iter().find(|(n, _)| *n == path).map(|(_, b)| b.clone()).ok_or(RootReadError::NotFound)
        }
    }

    /// A guest that reads: `open(path_len, rights_lo, oflags)` puts the path from address 100, opens it under fd 3 and returns the errno or the byte count; `size()` reads the
    /// file size of the file opened last; `seek_read(at)` seeks and reads 4 bytes to 600; `prestat(fd)` returns the errno and leaves the name length at 700.
    const GUEST: &str = r#"(module
      (import "wasi_snapshot_preview1" "path_open" (func $open (param i32 i32 i32 i32 i32 i64 i64 i32 i32) (result i32)))
      (import "wasi_snapshot_preview1" "fd_read" (func $read (param i32 i32 i32 i32) (result i32)))
      (import "wasi_snapshot_preview1" "fd_seek" (func $seek (param i32 i64 i32 i32) (result i32)))
      (import "wasi_snapshot_preview1" "fd_close" (func $close (param i32) (result i32)))
      (import "wasi_snapshot_preview1" "fd_write" (func $write (param i32 i32 i32 i32) (result i32)))
      (import "wasi_snapshot_preview1" "fd_filestat_get" (func $stat (param i32 i32) (result i32)))
      (import "wasi_snapshot_preview1" "fd_prestat_get" (func $prestat (param i32 i32) (result i32)))
      (import "wasi_snapshot_preview1" "fd_prestat_dir_name" (func $prename (param i32 i32 i32) (result i32)))
      (memory (export "memory") 1)
      (func (export "open") (param $len i32) (param $rights i32) (param $oflags i32) (result i32)
        (local $e i32)
        (local.set $e (call $open (i32.const 3) (i32.const 0) (i32.const 100) (local.get $len) (local.get $oflags) (i64.extend_i32_u (local.get $rights)) (i64.const 0) (i32.const 0) (i32.const 200)))
        (if (local.get $e) (then (return (local.get $e))))
        (i32.store (i32.const 300) (i32.const 400)) (i32.store (i32.const 304) (i32.const 64))
        (local.set $e (call $read (i32.load (i32.const 200)) (i32.const 300) (i32.const 1) (i32.const 320)))
        (if (local.get $e) (then (return (local.get $e))))
        (i32.load (i32.const 320)))
      (func (export "size") (result i32)
        (drop (call $stat (i32.load (i32.const 200)) (i32.const 800)))
        (i32.load (i32.const 832)))
      (func (export "seek_read") (param $at i32) (result i32)
        (drop (call $seek (i32.load (i32.const 200)) (i64.extend_i32_u (local.get $at)) (i32.const 0) (i32.const 900)))
        (i32.store (i32.const 300) (i32.const 600)) (i32.store (i32.const 304) (i32.const 4))
        (drop (call $read (i32.load (i32.const 200)) (i32.const 300) (i32.const 1) (i32.const 320)))
        (i32.load (i32.const 320)))
      (func (export "close") (result i32) (call $close (i32.load (i32.const 200))))
      (func (export "writeit") (result i32) (call $write (i32.load (i32.const 200)) (i32.const 300) (i32.const 1) (i32.const 320)))
      (func (export "prestat") (param $fd i32) (result i32) (call $prestat (local.get $fd) (i32.const 700)))
      (func (export "prename") (result i32) (call $prename (i32.const 3) (i32.const 720) (i32.const 1))))"#;

    fn session(files: Vec<(&'static str, Vec<u8>)>) -> crate::Session {
        let sb = Sandbox::new(SandboxConfig::default()).unwrap().with_wasi_root(Arc::new(Files(files)));
        sb.session(GUEST.as_bytes(), Arc::new(Mutex::new(MemFs::new())), CapabilityStore::new(), vec![]).unwrap()
    }

    fn open(s: &mut crate::Session, path: &str, rights: i32, oflags: i32) -> i32 {
        s.write_memory(100, path.as_bytes()).unwrap();
        s.call("open", &[path.len() as i32, rights, oflags]).unwrap().result.unwrap()
    }

    #[test]
    fn a_guest_reads_a_file_of_its_root_and_never_more_than_the_root() {
        let mut s = session(vec![("document/a.txt", b"hello".to_vec())]);
        assert_eq!(open(&mut s, "document/a.txt", 2, 0), 5, "five bytes read");
        assert_eq!(s.read_memory(400, 5).unwrap(), b"hello");
        assert_eq!(s.call("size", &[]).unwrap().result, Some(5));
        assert_eq!(s.call("seek_read", &[1]).unwrap().result, Some(4), "seek to 1, read four");
        assert_eq!(s.read_memory(600, 4).unwrap(), b"ello");
        assert_eq!(s.call("close", &[]).unwrap().result, Some(wasi::OK));
        assert_eq!(s.call("close", &[]).unwrap().result, Some(wasi::EBADF), "closed once");
        // a missing file, and a path that leaves the root
        assert_eq!(open(&mut s, "document/none.txt", 2, 0), wasi::ENOENT);
        assert_eq!(open(&mut s, "../outside.txt", 2, 0), wasi::ENOTCAPABLE);
    }

    #[test]
    fn the_door_is_read_only_a_write_right_a_create_flag_and_a_write_are_refused() {
        let mut s = session(vec![("document/a.txt", b"hello".to_vec())]);
        assert_eq!(open(&mut s, "document/a.txt", 1 << 6, 0), wasi::EROFS, "a write right");
        assert_eq!(open(&mut s, "document/a.txt", 2, 1), wasi::EROFS, "a create flag");
        assert_eq!(open(&mut s, "document/a.txt", 2, 0), 5);
        assert_eq!(s.call("writeit", &[]).unwrap().result, Some(wasi::EROFS), "a write to an open file");
    }

    #[test]
    fn the_one_preopened_folder_is_fd_3_named_slash_and_no_other_descriptor_is() {
        let mut s = session(vec![]);
        assert_eq!(s.call("prestat", &[3]).unwrap().result, Some(wasi::OK));
        assert_eq!(s.read_memory(700, 8).unwrap(), [0, 0, 0, 0, 1, 0, 0, 0], "a directory, name length 1");
        assert_eq!(s.call("prename", &[]).unwrap().result, Some(wasi::OK));
        assert_eq!(s.read_memory(720, 1).unwrap(), b"/");
        assert_eq!(s.call("prestat", &[4]).unwrap().result, Some(wasi::EBADF));
        assert_eq!(s.call("prestat", &[0]).unwrap().result, Some(wasi::EBADF));
    }

    #[test]
    fn a_real_app_root_answers_through_the_door_and_refuses_a_link_that_leads_out() {
        let dir = std::env::temp_dir().join(format!("iyakki-wasi-door-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let roots = iyakki_approot::Roots::new(&dir);
        let root = roots.ensure("notes").unwrap();
        root.write("document/a.txt", b"real").unwrap();
        std::fs::write(dir.join("secret.txt"), b"nope").unwrap();
        std::os::unix::fs::symlink(dir.join("secret.txt"), dir.join(".data/notes/document/leak")).unwrap();
        let sb = Sandbox::new(SandboxConfig::default()).unwrap().with_wasi_root(Arc::new(roots.root_of("notes").unwrap()));
        let mut s = sb.session(GUEST.as_bytes(), Arc::new(Mutex::new(MemFs::new())), CapabilityStore::new(), vec![]).unwrap();
        assert_eq!(open(&mut s, "document/a.txt", 2, 0), 4);
        assert_eq!(s.read_memory(400, 4).unwrap(), b"real");
        assert_eq!(open(&mut s, "document/leak", 2, 0), wasi::ENOTCAPABLE, "a link out of the root");
        assert_eq!(open(&mut s, "document/missing", 2, 0), wasi::ENOENT);
    }
}
