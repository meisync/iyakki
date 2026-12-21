//! The shared library is loaded by programs that are not Rust (F-CORE-27): a C program compiled against the committed header and linked to the
//! real `libiyakki_core_lib.so`, and a Python program that opens the same file with `ctypes`. Both ask the version, size `hello` first, read it
//! whole, and see the refusal of a null place and the needed size for a short buffer. Linux only (needs `cc` and `python3`).
#![cfg(target_os = "linux")]

use std::path::{Path, PathBuf};
use std::process::Command;

/// The directory cargo puts the profile's artifacts in (the folder above `deps/` where this test binary lives).
fn profile_dir() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    exe.parent().unwrap().parent().unwrap().to_path_buf()
}

/// The shared object; built here, every time, with the same cargo, profile and target folder.
fn shared_object() -> PathBuf {
    let dir = profile_dir();
    let so = dir.join("libiyakki_core_lib.so");
    {
        // always built again (a quick no-op when current): a stale shared object from an earlier run would test old code
        let release = dir.file_name().map(|n| n == "release").unwrap_or(false);
        let mut c = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()));
        c.args(["build", "-p", "iyakki-core-lib", "--lib"]).current_dir(env!("CARGO_MANIFEST_DIR")).env("CARGO_TARGET_DIR", dir.parent().unwrap());
        if release {
            c.arg("--release");
        }
        assert!(c.status().unwrap().success(), "cargo build of the shared library failed");
    }
    assert!(so.is_file(), "no {} after the build", so.display());
    so
}

const C_PROGRAM: &str = r#"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "iyakki_core.h"
int main(void) {
    uint32_t a = 9, b = 9, c = 9;
    if (iyakki_core_abi_version(&a, &b, &c) != 0) return 10;
    printf("VERSION %u.%u.%u\n", a, b, c);
    if (iyakki_core_abi_version(NULL, &b, &c) >= 0) return 11;
    int64_t need = iyakki_core_hello(NULL, 0);
    if (need < 20) return 12;
    if (iyakki_core_hello(NULL, 4) >= 0) return 13;
    uint8_t small[8];
    if (iyakki_core_hello(small, sizeof small) != need) return 14;
    uint8_t *buf = malloc((size_t)need + 1);
    if (iyakki_core_hello(buf, (size_t)need) != need) return 15;
    buf[need] = 0;
    if (buf[0] != '{') return 16;
    printf("HELLO %lld %s\n", (long long)need, (char *)buf);
    free(buf);
    return 0;
}
"#;

const PY_PROGRAM: &str = r#"
import ctypes, json, sys
lib = ctypes.CDLL(sys.argv[1])
lib.iyakki_core_hello.restype = ctypes.c_int64
lib.iyakki_core_hello.argtypes = [ctypes.c_void_p, ctypes.c_size_t]
a, b, c = ctypes.c_uint32(), ctypes.c_uint32(), ctypes.c_uint32()
assert lib.iyakki_core_abi_version(ctypes.byref(a), ctypes.byref(b), ctypes.byref(c)) == 0
print("VERSION %d.%d.%d" % (a.value, b.value, c.value))
need = lib.iyakki_core_hello(None, 0)
assert need > 20
assert lib.iyakki_core_hello(None, 4) < 0
buf = ctypes.create_string_buffer(need)
assert lib.iyakki_core_hello(buf, need) == need
h = json.loads(buf.raw.decode())
assert isinstance(h, dict) and h
print("HELLO", need, sorted(h.keys())[:3])
"#;

#[test]
fn a_c_program_linked_to_the_real_library_reads_the_version_and_hello() {
    let so = shared_object();
    let work = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("core-lib-c-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("main.c"), C_PROGRAM).unwrap();
    let include = Path::new(env!("CARGO_MANIFEST_DIR")).join("include");
    let exe = work.join("prog");
    let cc = Command::new("cc")
        .args(["-Wall", "-Werror", "-std=c99", "-I"]).arg(&include).arg(work.join("main.c"))
        .arg("-L").arg(so.parent().unwrap()).arg("-liyakki_core_lib")
        .arg(format!("-Wl,-rpath,{}", so.parent().unwrap().display()))
        .arg("-o").arg(&exe).output().unwrap();
    assert!(cc.status.success(), "cc failed: {}", String::from_utf8_lossy(&cc.stderr));
    let run = Command::new(&exe).output().unwrap();
    let out = String::from_utf8_lossy(&run.stdout).to_string();
    assert!(run.status.success(), "the C program failed with {:?}: {out}", run.status.code());
    assert!(out.contains("VERSION 0.1.0"), "{out}");
    assert!(out.contains("HELLO "), "{out}");
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn a_python_program_opens_the_same_library_with_ctypes() {
    let so = shared_object();
    let run = Command::new("python3").arg("-I").arg("-c").arg(PY_PROGRAM).arg(&so).output().unwrap();
    let out = String::from_utf8_lossy(&run.stdout).to_string();
    assert!(run.status.success(), "python failed: {} {out}", String::from_utf8_lossy(&run.stderr));
    assert!(out.contains("VERSION 0.1.0"), "{out}");
}
