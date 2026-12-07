//! F-SDK-9902 / F-SDK-9403: the real parts under `iyakki_approot::CommandKernel`: a runner that starts a program (no shell, a fixed PATH, the
//! answer trimmed) and a dm-crypt backend over the in-house device-mapper path (`iyakki_storage::dm`, no `cryptsetup`). WHY here: this crate
//! already depends on `iyakki-storage`, and `iyakki-approot` stays std only. HOW to remove: delete this file, its `pub mod` line and the
//! `iyakki-approot` line in `Cargo.toml`.

use iyakki_approot::{CommandKernel, CryptBackend, Runner};
use iyakki_storage::dm::{map_path, Crypt, SysKernel};

/// Starts a program by name from the system folders only (never the person's PATH).
pub struct ProcessRunner;

impl Runner for ProcessRunner {
    fn run(&self, program: &str, args: &[&str]) -> Result<String, String> {
        let out = std::process::Command::new(program)
            .args(args)
            .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|e| format!("{program} could not be started: {e}"))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
        } else {
            let say = String::from_utf8_lossy(&out.stderr);
            Err(format!("{program} said: {}", say.trim().lines().next().unwrap_or("no reason given")))
        }
    }
}

/// The dm-crypt step over the kernel's device-mapper control file.
pub struct DmCrypt;

impl CryptBackend for DmCrypt {
    fn open(&self, dev: &str, name: &str, key: &[u8], sectors: u64) -> Result<String, String> {
        let k = SysKernel;
        Crypt::new(&k).open_key(name, key, dev, 0, sectors, 4096, false).map_err(|e| e.to_string())?;
        Ok(map_path(name))
    }
    fn close(&self, name: &str) -> Result<(), String> {
        let k = SysKernel;
        Crypt::new(&k).close(name).map_err(|e| e.to_string())
    }
}

/// The kernel the core gives to `iyakki_approot::Containers` on a real machine.
pub fn real_kernel() -> CommandKernel<ProcessRunner, DmCrypt> {
    CommandKernel::new(ProcessRunner, DmCrypt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_runner_returns_what_a_program_printed_and_the_first_line_of_why_it_failed() {
        assert_eq!(ProcessRunner.run("echo", &["  hi  "]).unwrap(), "hi");
        let e = ProcessRunner.run("ls", &["/no/such/place/at/all"]).unwrap_err();
        assert!(e.starts_with("ls said: "), "{e}");
        assert!(ProcessRunner.run("no-such-program-x", &[]).unwrap_err().contains("could not be started"));
    }

    #[test]
    fn a_bad_key_length_is_refused_by_the_dm_path_before_the_kernel_is_asked() {
        let e = DmCrypt.open("/dev/loop1", "iyakki-app-x", &[1u8; 5], 8).unwrap_err();
        assert!(e.contains("32 or 64"), "{e}");
    }
}
