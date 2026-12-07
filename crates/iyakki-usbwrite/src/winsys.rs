//! The real Windows calls behind [`crate::win::Source`] (F-SDK-9982). Only compiled on Windows. The few Win32
//! functions are declared here by hand (`extern "system"`, kernel32 and advapi32), no crate. Every call is
//! read-only except the volume locks, and those are taken only after the person typed the disk name.
//!
//! NOT RUN on a real Windows machine when this was written: it compiles for x86_64-pc-windows-gnu, nothing more is claimed.

use crate::win::*;
use std::cell::RefCell;
use std::ffi::{c_void, OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};

type RawHandle = *mut c_void;
const INVALID: RawHandle = -1isize as RawHandle;

#[link(name = "kernel32")]
extern "system" {
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: *mut c_void, disposition: u32, flags: u32, template: RawHandle) -> RawHandle;
    fn DeviceIoControl(h: RawHandle, code: u32, inbuf: *const c_void, inlen: u32, outbuf: *mut c_void, outlen: u32, returned: *mut u32, overlapped: *mut c_void) -> i32;
    fn CloseHandle(h: RawHandle) -> i32;
    fn FindFirstVolumeW(buf: *mut u16, len: u32) -> RawHandle;
    fn FindNextVolumeW(h: RawHandle, buf: *mut u16, len: u32) -> i32;
    fn FindVolumeClose(h: RawHandle) -> i32;
    fn GetVolumePathNamesForVolumeNameW(name: *const u16, out: *mut u16, len: u32, returned: *mut u32) -> i32;
    fn GetWindowsDirectoryW(buf: *mut u16, size: u32) -> u32;
    fn GetVolumePathNameW(file: *const u16, out: *mut u16, len: u32) -> i32;
    fn GetVolumeNameForVolumeMountPointW(mount_point: *const u16, out: *mut u16, len: u32) -> i32;
    fn GetFileAttributesW(name: *const u16) -> u32;
    fn GetVolumeInformationW(root: *const u16, label: *mut u16, label_len: u32, serial: *mut u32, max_component: *mut u32, flags: *mut u32, fs: *mut u16, fs_len: u32) -> i32;
    fn Sleep(ms: u32);
    fn GetCurrentProcess() -> RawHandle;
}

#[link(name = "advapi32")]
extern "system" {
    fn OpenProcessToken(process: RawHandle, access: u32, token: *mut RawHandle) -> i32;
    fn GetTokenInformation(token: RawHandle, class: u32, info: *mut c_void, len: u32, returned: *mut u32) -> i32;
}

const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const SHARE_RW: u32 = 3;
const OPEN_EXISTING: u32 = 3;
const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D_1400;
const IOCTL_DISK_GET_DRIVE_GEOMETRY_EX: u32 = 0x0007_00A0;
const IOCTL_DISK_GET_LENGTH_INFO: u32 = 0x0007_405C;
const IOCTL_DISK_GET_DRIVE_LAYOUT_EX: u32 = 0x0007_0050;
const IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS: u32 = 0x0056_0000;
const FSCTL_LOCK_VOLUME: u32 = 0x0009_0018;
const FSCTL_DISMOUNT_VOLUME: u32 = 0x0009_0020;

/// An open handle, closed when dropped.
pub struct Guard(RawHandle);

impl Drop for Guard {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateFileW and is closed once.
        unsafe { CloseHandle(self.0) };
    }
}

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(Some(0)).collect()
}

fn from_wide(b: &[u16]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    OsString::from_wide(&b[..end]).to_string_lossy().to_string()
}

fn open(path: &str, access: u32) -> Result<Guard, std::io::Error> {
    let w = wide(path);
    // SAFETY: `w` is a NUL-terminated wide string that lives through the call; the other arguments are plain values or null.
    let h = unsafe { CreateFileW(w.as_ptr(), access, SHARE_RW, std::ptr::null_mut(), OPEN_EXISTING, 0, std::ptr::null_mut()) };
    if h == INVALID || h.is_null() {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(Guard(h))
    }
}

/// DeviceIoControl with an optional input block; returns the bytes the system filled in.
fn ioctl(h: &Guard, code: u32, input: &[u8], out_len: usize) -> Option<Vec<u8>> {
    let mut out = vec![0u8; out_len];
    let mut got = 0u32;
    // SAFETY: both buffers live through the call and the lengths passed are theirs; no overlapped I/O is used.
    let ok = unsafe { DeviceIoControl(h.0, code, if input.is_empty() { std::ptr::null() } else { input.as_ptr() as *const c_void }, input.len() as u32, out.as_mut_ptr() as *mut c_void, out_len as u32, &mut got, std::ptr::null_mut()) };
    if ok == 0 {
        return None;
    }
    out.truncate(got as usize);
    Some(out)
}

/// Every volume name `\\?\Volume{GUID}\`.
fn volume_names() -> Vec<String> {
    let mut v = Vec::new();
    let mut buf = vec![0u16; 260];
    // SAFETY: `buf` holds `len` u16 and outlives the calls; the find handle is closed once.
    unsafe {
        let h = FindFirstVolumeW(buf.as_mut_ptr(), buf.len() as u32);
        if h == INVALID || h.is_null() {
            return v;
        }
        loop {
            v.push(from_wide(&buf));
            if FindNextVolumeW(h, buf.as_mut_ptr(), buf.len() as u32) == 0 {
                break;
            }
        }
        FindVolumeClose(h);
    }
    v
}

fn open_volume(guid_path: &str, access: u32) -> Result<Guard, std::io::Error> {
    open(guid_path.trim_end_matches('\\'), access)
}

fn disks_of_volume(guid_path: &str) -> Vec<u32> {
    match open_volume(guid_path, 0) {
        Ok(h) => ioctl(&h, IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS, &[], 1024).map(|b| parse_extents(&b)).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

fn letters_of(guid_path: &str) -> Vec<String> {
    let w = wide(guid_path);
    let mut buf = vec![0u16; 1024];
    let mut got = 0u32;
    // SAFETY: `w` is NUL-terminated, `buf` holds `len` u16; both outlive the call.
    if unsafe { GetVolumePathNamesForVolumeNameW(w.as_ptr(), buf.as_mut_ptr(), buf.len() as u32, &mut got) } == 0 {
        return Vec::new();
    }
    buf.split(|&c| c == 0).filter(|s| !s.is_empty()).map(|s| from_wide(s)).filter(|p| p.len() == 3 && p.ends_with(":\\")).map(|p| p[..2].to_string()).collect()
}

fn label_of(guid_path: &str) -> String {
    let w = wide(guid_path);
    let mut label = vec![0u16; 64];
    // SAFETY: `w` is NUL-terminated, `label` holds `len` u16; the unused outputs are null.
    let ok = unsafe { GetVolumeInformationW(w.as_ptr(), label.as_mut_ptr(), label.len() as u32, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), 0) };
    if ok == 0 {
        String::new()
    } else {
        from_wide(&label)
    }
}

/// The volume Windows is installed on, as `\\?\Volume{GUID}\`.
fn windows_volume() -> Option<String> {
    let mut dir = vec![0u16; 260];
    // SAFETY: the buffers hold `len` u16 and outlive each call; inputs are NUL-terminated.
    unsafe {
        if GetWindowsDirectoryW(dir.as_mut_ptr(), dir.len() as u32) == 0 {
            return None;
        }
        let mut root = vec![0u16; 260];
        if GetVolumePathNameW(dir.as_ptr(), root.as_mut_ptr(), root.len() as u32) == 0 {
            return None;
        }
        let mut name = vec![0u16; 260];
        if GetVolumeNameForVolumeMountPointW(root.as_ptr(), name.as_mut_ptr(), name.len() as u32) == 0 {
            return None;
        }
        Some(from_wide(&name))
    }
}

fn holds_paging(guid_path: &str) -> bool {
    ["pagefile.sys", "swapfile.sys", "hiberfil.sys"].iter().any(|f| {
        let w = wide(&format!("{guid_path}{f}"));
        // SAFETY: `w` is a NUL-terminated wide string that lives through the call.
        unsafe { GetFileAttributesW(w.as_ptr()) != u32::MAX }
    })
}

/// True when the program runs elevated (an Administrator Command Prompt).
pub fn is_admin() -> bool {
    let mut token: RawHandle = std::ptr::null_mut();
    // SAFETY: the token handle is closed below; TOKEN_ELEVATION is one u32.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), 8, &mut token) == 0 {
            return false;
        }
        let mut elevated = 0u32;
        let mut got = 0u32;
        let ok = GetTokenInformation(token, 20, &mut elevated as *mut u32 as *mut c_void, 4, &mut got);
        CloseHandle(token);
        ok != 0 && elevated != 0
    }
}

/// The real source. The locked volumes stay open (and locked) until the program ends, so Windows cannot mount
/// them again while the stick is written.
pub struct Real {
    held: RefCell<Vec<Guard>>,
}

pub fn real() -> Windows<Real> {
    Windows { src: Real { held: RefCell::new(Vec::new()) } }
}

fn volumes_on(number: u32) -> Vec<String> {
    volume_names().into_iter().filter(|v| disks_of_volume(v).contains(&number)).collect()
}

impl Source for Real {
    fn disk_numbers(&self) -> Vec<u32> {
        (0..64).filter(|n| open(&format!("\\\\.\\PhysicalDrive{n}"), 0).is_ok()).collect()
    }

    fn facts(&self, number: u32) -> Option<DiskFacts> {
        let h = open(&format!("\\\\.\\PhysicalDrive{number}"), 0).ok()?;
        // STORAGE_PROPERTY_QUERY: PropertyId 0 (device descriptor), QueryType 0 (standard), one spare byte padded to 12.
        let q = [0u8; 12];
        let d = ioctl(&h, IOCTL_STORAGE_QUERY_PROPERTY, &q, 1024).and_then(|b| parse_descriptor(&b));
        // Without the descriptor nothing says it is removable USB: the worst case, so the disk is refused.
        let (removable_media, bus, model) = match d {
            Some(d) => (d.removable, d.bus, d.model),
            None => (false, Bus::Other(0), String::new()),
        };
        let bytes = ioctl(&h, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, &[], 256)
            .and_then(|b| b.get(24..32).map(|s| u64::from_le_bytes(s.try_into().unwrap())))
            .filter(|&n| n > 0)
            .or_else(|| open(&format!("\\\\.\\PhysicalDrive{number}"), GENERIC_READ).ok().and_then(|r| ioctl(&r, IOCTL_DISK_GET_LENGTH_INFO, &[], 8)).and_then(|b| b.get(0..8).map(|s| u64::from_le_bytes(s.try_into().unwrap()))))
            .unwrap_or(0);
        let layout = ioctl(&h, IOCTL_DISK_GET_DRIVE_LAYOUT_EX, &[], 48 + 144 * 128).and_then(|b| parse_layout(&b));
        let win = windows_volume().map(|s| s.to_lowercase());
        let volumes = volumes_on(number)
            .into_iter()
            .map(|g| VolumeFacts {
                letters: letters_of(&g),
                label: label_of(&g),
                holds_windows: win.as_deref() == Some(g.to_lowercase().as_str()) || win.is_none(),
                holds_paging: holds_paging(&g),
                guid_path: g,
            })
            .collect();
        Some(DiskFacts { number, bus, removable_media, bytes, model, layout_unknown: layout.is_none(), partitions: layout.unwrap_or_default(), volumes })
    }

    fn lock_and_dismount(&self, number: u32) -> Result<(), String> {
        for g in volumes_on(number) {
            let h = open_volume(&g, GENERIC_READ | GENERIC_WRITE).map_err(|e| format!("cannot open the volume {g}: {e}"))?;
            let mut locked = false;
            for _ in 0..20 {
                if ioctl(&h, FSCTL_LOCK_VOLUME, &[], 0).is_some() {
                    locked = true;
                    break;
                }
                // SAFETY: Sleep takes a plain number of milliseconds.
                unsafe { Sleep(500) };
            }
            if !locked {
                return Err(format!("cannot lock the volume {g}: {} (a program is using it: close it, or eject the stick and plug it in again)", std::io::Error::last_os_error()));
            }
            ioctl(&h, FSCTL_DISMOUNT_VOLUME, &[], 0).ok_or_else(|| format!("cannot dismount the volume {g}: {}", std::io::Error::last_os_error()))?;
            self.held.borrow_mut().push(h);
        }
        Ok(())
    }
}
