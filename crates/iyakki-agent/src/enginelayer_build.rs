//! Making the engine layer (F-BROW-106): the whole web engine as one signed component for a store (`<store>/browser/<arch>/engine.tar.zst`
//! and `engine.json`, see [`crate::enginelayer`]). This is the publisher's side: it runs on the build host with the store's signing key,
//! which is read from a file whose path is given at run time and never printed or kept. Nothing here uploads anything: the two files land
//! in a folder the publisher puts on the store.
//!
//! The archive comes from `dist/webview/make-engine-layer.sh` (the files a `web` build adds to the base image). Before anything is
//! signed the archive is unpacked into a scratch folder and held to the same rules a device applies after the download
//! ([`enginelayer::check_tree`]): a layer a device would refuse is never signed.
//!
//! `iyakki engine-layer build --archive FILE --version V --key-file KEY --out DIR [--arch A] [--libc musl|gnu] [--engine TEXT]
//! [--graphics WORDS] [--licences LIST] [--source URL] [--built-for TEXT]` writes `DIR/browser/<arch>/`.
//! `iyakki engine-layer check --archive FILE [--arch A]` only checks and prints what the description would say.

use std::path::{Path, PathBuf};

use crate::enginelayer::{self, Manifest, ARCHIVE_FILE, MANIFEST_FILE, MAX_ARCHIVE, MAX_FILES, MAX_UNPACKED};

/// What the publisher says about the layer; the sizes, the count and the checksum are measured, never given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Info {
    pub version: String,
    pub arch: String,
    pub libc: String,
    pub engine: String,
    pub graphics: Vec<String>,
    pub licences: Vec<String>,
    pub source: String,
    pub built_for: String,
}

fn plain(s: &str, max: usize) -> bool {
    !s.is_empty() && s.len() <= max && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b))
}

/// Unpack `archive` into a new scratch folder beside `scratch_in`, hold it to the device's rules and return its measured description
/// (not signed yet). The scratch folder is removed again in every case.
pub fn measure(archive: &Path, info: &Info, scratch_in: &Path) -> Result<Manifest, String> {
    if !plain(&info.version, 40) {
        return Err("the version is letters, digits and . _ - + only (at most 40)".into());
    }
    if !matches!(info.arch.as_str(), "x86_64" | "aarch64") {
        return Err("the architecture is x86_64 or aarch64".into());
    }
    if !matches!(info.libc.as_str(), "musl" | "gnu") {
        return Err("the C library is musl or gnu".into());
    }
    let meta = std::fs::metadata(archive).map_err(|e| format!("{}: {e}", archive.display()))?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > MAX_ARCHIVE {
        return Err(format!("the archive must be a file of 1 byte to {} MB (it is {} MB)", MAX_ARCHIVE >> 20, meta.len() >> 20));
    }
    let scratch = scratch_in.join(format!(".engine-layer-check-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&scratch);
    let result = (|| -> Result<Manifest, String> {
        std::fs::create_dir_all(&scratch).map_err(|e| format!("{}: {e}", scratch.display()))?;
        iyakki_archive::archive::untar_zst(archive, &scratch, MAX_UNPACKED).map_err(|e| format!("the archive could not be unpacked (the limit is {} MB unpacked): {e}", MAX_UNPACKED >> 20))?;
        let (files, unpacked) = enginelayer::count_tree(&scratch)?;
        if files > MAX_FILES {
            return Err(format!("the archive holds {files} files, the limit is {MAX_FILES}"));
        }
        let m = Manifest {
            version: info.version.clone(),
            arch: info.arch.clone(),
            libc: info.libc.clone(),
            size: meta.len(),
            sha256: crate::devmode::files::sha256_file(archive)?,
            unpacked,
            files,
            engine: info.engine.clone(),
            graphics: if info.graphics.is_empty() { vec!["software".to_string()] } else { info.graphics.clone() },
            licences: info.licences.clone(),
            source: info.source.clone(),
            built_for: info.built_for.clone(),
        };
        enginelayer::check_tree(&scratch, &m, &info.arch)?;
        Ok(m)
    })();
    let _ = std::fs::remove_dir_all(&scratch);
    result
}

/// Make the component's two files in `out`. Returns the folder written (`out/browser/<arch>`) and the description. The files are written
/// whole through part files so a cut leaves no half component, and the signed description is read back the way a device reads it.
pub fn build(archive: &Path, info: &Info, key: &ed25519_dalek::SigningKey, out: &Path) -> Result<(PathBuf, Manifest), String> {
    let dir = out.join("browser").join(&info.arch);
    if !plain(&info.arch, 16) {
        return Err("the architecture is x86_64 or aarch64".into());
    }
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let m = measure(archive, info, &dir)?;
    let doc = enginelayer::manifest_doc(&m, key);
    enginelayer::read_manifest(&doc, &crate::pkg::public_key_hex(key), &info.arch, &info.libc).map_err(|e| format!("the description would be refused by a device: {e}"))?;
    let (apart, mpart) = (dir.join(format!("{ARCHIVE_FILE}.part")), dir.join(format!("{MANIFEST_FILE}.part")));
    let result = (|| -> Result<(), String> {
        std::fs::copy(archive, &apart).map_err(|e| e.to_string())?;
        if crate::devmode::files::sha256_file(&apart)? != m.sha256 {
            return Err("the archive changed while it was copied".into());
        }
        std::fs::rename(&apart, dir.join(ARCHIVE_FILE)).map_err(|e| e.to_string())?;
        let text = serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?;
        std::fs::write(&mpart, format!("{text}\n")).map_err(|e| e.to_string())?;
        std::fs::rename(&mpart, dir.join(MANIFEST_FILE)).map_err(|e| e.to_string())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&apart);
        let _ = std::fs::remove_file(&mpart);
    }
    result.map(|_| (dir, m))
}

fn read_key(path: &str) -> Result<ed25519_dalek::SigningKey, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read the key file: {e}"))?;
    crate::pkg::signing_key_from_hex(&text).map_err(|e| e.to_string())
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(String::as_str)
}

fn list(text: Option<&str>) -> Vec<String> {
    text.unwrap_or("").split([',', ' ']).map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect()
}

/// The publisher's words from the command line (the version may be absent for `check`).
pub fn info_from(args: &[String]) -> Info {
    Info {
        version: flag(args, "--version").unwrap_or("0").to_string(),
        arch: flag(args, "--arch").unwrap_or(std::env::consts::ARCH).to_string(),
        libc: flag(args, "--libc").unwrap_or("musl").to_string(),
        engine: flag(args, "--engine").unwrap_or("").to_string(),
        graphics: list(flag(args, "--graphics")),
        licences: list(flag(args, "--licences")),
        source: flag(args, "--source").unwrap_or("").to_string(),
        built_for: flag(args, "--built-for").unwrap_or("").to_string(),
    }
}

fn summary(m: &Manifest) -> String {
    format!("{} for {} ({}): {} files, {} MB unpacked, {} MB to download, graphics {}", m.version, m.arch, m.libc, m.files, m.unpacked.div_ceil(1 << 20), m.size.div_ceil(1 << 20), m.graphics.join(" "))
}

/// `iyakki engine-layer ...`; the exit status. The key's bytes are never printed.
pub fn cli_main(args: &[String]) -> i32 {
    let usage = "usage: iyakki engine-layer build --archive FILE --version V --key-file KEY --out DIR [--arch A] [--libc musl|gnu] [--engine TEXT] [--graphics WORDS] [--licences LIST] [--source URL] [--built-for TEXT] | check --archive FILE [--arch A] [--libc L]";
    match args.first().map(String::as_str) {
        Some("build") => {
            let (Some(archive), Some(_), Some(keyf), Some(out)) = (flag(args, "--archive"), flag(args, "--version"), flag(args, "--key-file"), flag(args, "--out")) else {
                crate::qeprintln!("{usage}");
                return 2;
            };
            let key = match read_key(keyf) {
                Ok(k) => k,
                Err(e) => {
                    crate::qeprintln!("{e}");
                    return 1;
                }
            };
            match build(Path::new(archive), &info_from(args), &key, Path::new(out)) {
                Ok((dir, m)) => {
                    crate::qprintln!("wrote {} ({ARCHIVE_FILE} and {MANIFEST_FILE}): {}; the public key to pin: {}", dir.display(), summary(&m), crate::pkg::public_key_hex(&key));
                    0
                }
                Err(e) => {
                    crate::qeprintln!("{e}");
                    1
                }
            }
        }
        Some("check") => {
            let Some(archive) = flag(args, "--archive") else {
                crate::qeprintln!("{usage}");
                return 2;
            };
            let archive = Path::new(archive);
            match measure(archive, &info_from(args), archive.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."))) {
                Ok(m) => {
                    crate::qprintln!("a device would take it: {}", summary(&m));
                    0
                }
                Err(e) => {
                    crate::qeprintln!("{e}");
                    1
                }
            }
        }
        _ => {
            crate::qeprintln!("{usage}");
            2
        }
    }
}

#[cfg(test)]
#[path = "enginelayer_build_tests.rs"]
mod tests;
