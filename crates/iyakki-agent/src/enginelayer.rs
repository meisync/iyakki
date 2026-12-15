//! The whole full web engine as ONE signed component that a person downloads at a click (F-BROW-106; design:
//! docs/development/PI5-FULL-BROWSER-PLAN.md). The browser package of F-BROW-40 ([`crate::browserpkg`]) is the helper program alone and needs
//! the engine's libraries in the image; a default image (the Raspberry Pi 5 one, the one x86_64 image) has none of them (KI-16402). This
//! component, the **engine layer**, carries all of it: the helper, WPE WebKit and its processes, GStreamer, Mesa's software renderer, fonts.
//!
//! * The store side: `<store>/browser/<arch>/engine.json` (the signed description, purpose [`PURPOSE`]) and `engine.tar.zst` (the archive,
//!   made by `dist/webview/make-engine-layer.py`, described by `iyakki engine-layer build`, [`crate::enginelayer_build`]).
//! * The device side, [`install`]: only after the person's approval, only from the store the person pinned; the description is checked
//!   against the pinned key, this machine's architecture and libc and the caps; the data volume must have room; the archive is checked for
//!   size and SHA-256, unpacked by our own reader and **every entry is checked again** ([`check_tree`]: only the engine's own places, only
//!   plain files, folders and links that stay inside, nothing set-user-id or world-writable, the count and bytes the description signed,
//!   the must-have files, a helper built for this machine). `current` is switched last; a failure leaves the old version or nothing.
//! * Taking effect, [`apply_links`]: WebKit has the places of its own programs compiled in (KI-16403), so the files must appear at the
//!   paths they were built for. The root of an IYAKKI system is RAM over the image, so the engine's files are **linked** into it, the way
//!   driver packs are (`iyakki-drivers/src/apply.rs`): one link per file whose path does not exist in the root. A path that exists is never
//!   touched, so the layer cannot replace anything of the image. Folders are made as real folders (never links), so nothing else that writes
//!   below them lands in the layer. The links, and the list of them in `/run`, are gone at power-off and [`link_at_boot`] makes them again
//!   at every start.
//! * [`remove`] takes away exactly the links of that list, then the component's folder.
//!
//! Nothing here starts the engine: once linked, the helper is at the place the image variants use and the existing path finds it
//! (`webengine::embedded_helper`). To take this out: delete this file, `enginelayer_tests.rs`, `enginelayer_build.rs`, the `Layer` branches
//! of `browserpkg_tools.rs` and the call in `iyakki-core/src/boot.rs` (`late_boot`).

use std::path::{Component, Path, PathBuf};

use serde_json::{json, Value};

use crate::browserpkg::{Source, PERMISSIONS};
use crate::store::trust::{sign_doc, verify_doc};

/// The name in the signed description (never the helper package's name: one cannot be passed off as the other).
pub const NAME: &str = "iyakki-browser-engine-layer";
/// The signing purpose: a signature made for another kind of document does not verify here.
pub const PURPOSE: &str = "enginelayer";
/// The layout of the description and of the folder on the data volume.
pub const FORMAT: u64 = 1;
pub const MANIFEST_FILE: &str = "engine.json";
pub const ARCHIVE_FILE: &str = "engine.tar.zst";
/// The most the download may be.
pub const MAX_ARCHIVE: u64 = 400 << 20;
/// The most the unpacked engine may be.
pub const MAX_UNPACKED: u64 = 900 << 20;
/// The most files and links it may hold (the measured x86_64 engine is about 900).
pub const MAX_FILES: u64 = 1800;
/// Room that must stay free on the data volume beyond the engine itself.
pub const DATA_MARGIN: u64 = 64 << 20;
/// The helper inside the layer: the place the image variants use ([`crate::webengine`]'s image helper path without the leading slash).
pub const HELPER_REL: &str = "usr/libexec/iyakki/webview-helper";
/// Files a layer must have to be an engine at all; plus one library whose name starts with [`ENGINE_LIB`].
pub const MUST_HAVE: [&str; 3] = [HELPER_REL, "usr/libexec/wpe-webkit-2.0/WPEWebProcess", "usr/libexec/wpe-webkit-2.0/WPENetworkProcess"];
pub const ENGINE_LIB: &str = "libWPEWebKit-";
/// The word list of Mesa drivers inside the layer (`software`, later also `v3d`), read by the safe-graphics code.
pub const GL_MARKER_REL: &str = "usr/share/iyakki/web-gl-drivers";

/// The places a layer may add files to. Nothing else: not `/usr/bin`, not `/etc` beyond the font settings, not `/lib`.
const PLACES: [&str; 4] = ["usr/lib/", "usr/libexec/", "usr/share/", "etc/fonts/"];
/// Inside those places, what stays the image's alone.
const NEVER: [&str; 3] = ["usr/lib/modules/", "usr/lib/firmware/", "usr/share/doc/iyakki/"];
/// Of IYAKKI's own folders only these files may come with the engine.
const OWN_FILES: [&str; 4] = [HELPER_REL, "usr/libexec/iyakki/iyakki-screenportal", GL_MARKER_REL, "usr/lib/iyakki/webext/libiyakkiwebext.so"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub version: String,
    pub arch: String,
    /// `musl` or `gnu`: the C library the engine was built for; it must be the image's.
    pub libc: String,
    /// Bytes of the archive.
    pub size: u64,
    pub sha256: String,
    /// Bytes of the plain files once unpacked.
    pub unpacked: u64,
    /// Plain files and links.
    pub files: u64,
    /// What it is, for the card (`wpewebkit 2.50.5`).
    pub engine: String,
    /// The Mesa drivers inside (`software`, `v3d`).
    pub graphics: Vec<String>,
    /// SPDX names of the licences of what is inside, for the card.
    pub licences: Vec<String>,
    /// Where the source of the copyleft parts is offered.
    pub source: String,
    /// The image release the layer was built against (a line for the card, not a refusal).
    pub built_for: String,
}

/// The C library of this program, as the description names it.
pub fn this_libc() -> &'static str {
    if cfg!(target_env = "musl") {
        "musl"
    } else {
        "gnu"
    }
}

pub fn manifest_doc(m: &Manifest, key: &ed25519_dalek::SigningKey) -> Value {
    let mut d = json!({
        "name": NAME, "format": FORMAT, "version": m.version, "arch": m.arch, "libc": m.libc, "size": m.size, "sha256": m.sha256,
        "unpacked": m.unpacked, "files": m.files, "engine": m.engine, "graphics": m.graphics, "licences": m.licences, "source": m.source,
        "built_for": m.built_for, "permissions": PERMISSIONS, "key": crate::pkg::public_key_hex(key)
    });
    let sig = sign_doc(PURPOSE, &d, key);
    d["sig"] = Value::String(sig);
    d
}

fn plain(s: &str, max: usize) -> bool {
    !s.is_empty() && s.len() <= max && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b))
}

fn words(v: &Value, max: usize) -> Vec<String> {
    v.as_array().map(|a| a.iter().filter_map(Value::as_str).filter(|s| !s.is_empty() && s.len() <= 80 && !s.chars().any(char::is_control)).take(max).map(String::from).collect()).unwrap_or_default()
}

fn line(v: &Value, max: usize) -> String {
    v.as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(max).collect()
}

/// Read a description and check it against the pinned key, this machine and the caps. The permissions must be exactly those of the browser
/// package: a description that asks for more is refused even when signed.
pub fn read_manifest(doc: &Value, pin: &str, arch: &str, libc: &str) -> Result<Manifest, String> {
    let (key, sig) = (doc["key"].as_str().unwrap_or(""), doc["sig"].as_str().unwrap_or(""));
    let mut unsigned = doc.clone();
    if let Some(o) = unsigned.as_object_mut() {
        o.remove("sig");
    }
    if sig.is_empty() || !key.eq_ignore_ascii_case(pin) || !verify_doc(PURPOSE, &unsigned, key, sig) {
        return Err("the engine's description is not signed by the store key you trust: refused".into());
    }
    if doc["name"] != NAME {
        return Err("this is not the browser engine layer".into());
    }
    if doc["format"].as_u64() != Some(FORMAT) {
        return Err("the engine's description is of a layout this version does not read".into());
    }
    let declared: Vec<&str> = doc["permissions"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
    if declared != PERMISSIONS {
        return Err("the engine asks for permissions this version does not allow it: refused".into());
    }
    let m = Manifest {
        version: doc["version"].as_str().unwrap_or("").into(),
        arch: doc["arch"].as_str().unwrap_or("").into(),
        libc: doc["libc"].as_str().unwrap_or("").into(),
        size: doc["size"].as_u64().unwrap_or(0),
        sha256: doc["sha256"].as_str().unwrap_or("").to_ascii_lowercase(),
        unpacked: doc["unpacked"].as_u64().unwrap_or(0),
        files: doc["files"].as_u64().unwrap_or(0),
        engine: line(&doc["engine"], 80),
        graphics: words(&doc["graphics"], 8),
        licences: words(&doc["licences"], 40),
        source: line(&doc["source"], 200),
        built_for: line(&doc["built_for"], 120),
    };
    if !plain(&m.version, 40) || !plain(&m.arch, 16) || !plain(&m.libc, 16) || m.sha256.len() != 64 || !m.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("the engine's description is damaged".into());
    }
    if m.size == 0 || m.size > MAX_ARCHIVE || m.unpacked == 0 || m.unpacked > MAX_UNPACKED || m.files == 0 || m.files > MAX_FILES {
        return Err(format!("the engine is larger than allowed (at most {} MB to download, {} MB unpacked, {MAX_FILES} files): refused", MAX_ARCHIVE >> 20, MAX_UNPACKED >> 20));
    }
    if m.arch != arch {
        return Err(format!("the engine is for {}, this machine is {arch}", m.arch));
    }
    if m.libc != libc {
        return Err(format!("the engine is built for the {} C library, this system uses {libc}", m.libc));
    }
    Ok(m)
}

/// Whether a path of the layer (no leading slash) is in a place the engine may add to.
pub fn allowed_path(rel: &str) -> bool {
    let clean = !rel.is_empty() && rel.len() <= 400 && !rel.starts_with('/') && !rel.contains(['\n', '\0']) && rel.split('/').all(|c| !c.is_empty() && c != "." && c != "..");
    if !clean || !PLACES.iter().any(|p| rel.starts_with(p)) || NEVER.iter().any(|n| rel.starts_with(n)) {
        return false;
    }
    if rel.starts_with("usr/libexec/iyakki/") || rel.starts_with("usr/share/iyakki/") || rel.starts_with("usr/lib/iyakki/") {
        return OWN_FILES.contains(&rel);
    }
    true
}

/// The ELF machine number of an architecture name.
fn elf_machine(arch: &str) -> Option<u16> {
    match arch {
        "x86_64" => Some(62),
        "aarch64" => Some(183),
        _ => None,
    }
}

/// The file is a 64-bit ELF program for `arch`.
pub fn elf_for(path: &Path, arch: &str) -> bool {
    use std::io::Read;
    let mut h = [0u8; 20];
    if std::fs::File::open(path).and_then(|mut f| f.read_exact(&mut h)).is_err() {
        return false;
    }
    h[..4] == [0x7f, b'E', b'L', b'F'] && h[4] == 2 && h[5] == 1 && Some(u16::from_le_bytes([h[18], h[19]])) == elf_machine(arch)
}

fn rel_text(rel: &Path) -> String {
    rel.components().filter_map(|c| if let Component::Normal(p) = c { Some(p.to_string_lossy().into_owned()) } else { None }).collect::<Vec<_>>().join("/")
}

/// Every plain file and link below `dir`, as paths relative to it, folders first walked in name order. `folders` gets the folders.
fn walk(dir: &Path, rel: &Path, files: &mut Vec<PathBuf>, folders: &mut Vec<PathBuf>, other: &mut Vec<PathBuf>) -> Result<(), String> {
    let mut names: Vec<_> = std::fs::read_dir(dir.join(rel)).map_err(|e| format!("{}: {e}", dir.join(rel).display()))?.flatten().map(|e| e.file_name()).collect();
    names.sort();
    for n in names {
        let r = rel.join(&n);
        let m = std::fs::symlink_metadata(dir.join(&r)).map_err(|e| e.to_string())?;
        let t = m.file_type();
        if t.is_dir() {
            folders.push(r.clone());
            walk(dir, &r, files, folders, other)?;
        } else if t.is_file() || t.is_symlink() {
            files.push(r);
        } else {
            other.push(r);
        }
        if files.len() as u64 > MAX_FILES * 2 {
            return Err("the engine has far more files than allowed".into());
        }
    }
    Ok(())
}

/// A relative link target, followed from where the link sits, stays inside the tree.
fn link_stays_inside(rel: &Path, target: &Path) -> bool {
    if target.is_absolute() {
        return false;
    }
    let mut depth = rel.components().count() as i64 - 1;
    for c in target.components() {
        match c {
            Component::ParentDir => depth -= 1,
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            _ => return false,
        }
        if depth < 0 {
            return false;
        }
    }
    true
}

/// Check an unpacked layer against the rules and its signed description. Returns (files and links, bytes of the plain files).
pub fn check_tree(tree: &Path, m: &Manifest, arch: &str) -> Result<(u64, u64), String> {
    use std::os::unix::fs::PermissionsExt;
    let (mut files, mut folders, mut other) = (Vec::new(), Vec::new(), Vec::new());
    walk(tree, Path::new(""), &mut files, &mut folders, &mut other)?;
    if let Some(o) = other.first() {
        return Err(format!("the engine holds something that is neither a file, a folder nor a link ({}): refused", rel_text(o)));
    }
    let mut bytes = 0u64;
    let mut has_lib = false;
    for f in &files {
        let rel = rel_text(f);
        if !allowed_path(&rel) {
            return Err(format!("the engine holds a file outside the places an engine may add to ({rel}): refused"));
        }
        let meta = std::fs::symlink_metadata(tree.join(f)).map_err(|e| e.to_string())?;
        if meta.file_type().is_symlink() {
            let target = std::fs::read_link(tree.join(f)).map_err(|e| e.to_string())?;
            if !link_stays_inside(f, &target) {
                return Err(format!("the engine holds a link that leaves it ({rel}): refused"));
            }
        } else {
            let mode = meta.permissions().mode();
            if mode & 0o6000 != 0 || mode & 0o002 != 0 {
                return Err(format!("the engine holds a file with set-user-id, set-group-id or write-for-everyone rights ({rel}): refused"));
            }
            bytes += meta.len();
        }
        if rel.starts_with("usr/lib/") && rel["usr/lib/".len()..].starts_with(ENGINE_LIB) {
            has_lib = true;
        }
    }
    let n = files.len() as u64;
    if n != m.files || bytes != m.unpacked {
        return Err(format!("the engine unpacked to {n} files and {bytes} bytes, its signed description says {} and {}: refused", m.files, m.unpacked));
    }
    for must in MUST_HAVE {
        if !tree.join(must).is_file() {
            return Err(format!("the engine has no {must}: refused"));
        }
    }
    if !has_lib {
        return Err(format!("the engine has no usr/lib/{ENGINE_LIB}* library: refused"));
    }
    if !elf_for(&tree.join(HELPER_REL), arch) {
        return Err(format!("the engine's helper is not a program for {arch}: refused"));
    }
    Ok((n, bytes))
}

/// The number of files and links of an unpacked layer and the bytes of its plain files: what its description must say (the publisher's
/// side, `enginelayer_build.rs`).
pub fn count_tree(tree: &Path) -> Result<(u64, u64), String> {
    let (mut files, mut folders, mut other) = (Vec::new(), Vec::new(), Vec::new());
    walk(tree, Path::new(""), &mut files, &mut folders, &mut other)?;
    let mut bytes = 0u64;
    for f in &files {
        let meta = std::fs::symlink_metadata(tree.join(f)).map_err(|e| e.to_string())?;
        if meta.file_type().is_file() {
            bytes += meta.len();
        }
    }
    Ok((files.len() as u64, bytes))
}

// ------------------------------------------------------------------------------------------------ where it lives

/// The component's folder on the data volume.
pub fn root_dir(data: &Path) -> PathBuf {
    data.join("addons").join("browser-engine")
}

fn current_file(data: &Path) -> PathBuf {
    root_dir(data).join("current")
}

/// The unpacked engine of a version.
pub fn tree_of(data: &Path, version: &str) -> PathBuf {
    root_dir(data).join(version).join("tree")
}

/// What is installed: the version, or None (a `current` that names a folder without a helper counts as nothing).
pub fn installed_version(data: &Path) -> Option<String> {
    let v = std::fs::read_to_string(current_file(data)).ok()?;
    let v = v.trim();
    (plain(v, 40) && tree_of(data, v).join(HELPER_REL).is_file()).then(|| v.to_string())
}

/// The signed description kept with the installed version.
pub fn installed_manifest(data: &Path) -> Option<Value> {
    let v = installed_version(data)?;
    serde_json::from_slice(&std::fs::read(root_dir(data).join(v).join(MANIFEST_FILE)).ok()?).ok()
}

/// The image has an engine of its own (a `web` image): a `libWPEWebKit-*` in `/usr/lib` that is not one of this component's links.
pub fn image_has_engine(root: &Path, data: &Path) -> bool {
    let ours = root_dir(data);
    let ours = ours.canonicalize().unwrap_or(ours);
    std::fs::read_dir(root.join("usr/lib")).into_iter().flatten().flatten().any(|e| {
        e.file_name().to_string_lossy().starts_with(ENGINE_LIB) && e.path().canonicalize().is_ok_and(|real| !real.starts_with(&ours))
    })
}

// ------------------------------------------------------------------------------------------------ the links

/// The list of the links this component made in the running root, one path a line. It lives in `/run` (RAM), so it has exactly the life of
/// the links: gone at power-off with them. It is what tells "ours" from a link the image or somebody else made.
pub const RECORD_REL: &str = "run/iyakki/browser-engine.links";

fn read_record(root: &Path) -> std::collections::BTreeSet<String> {
    std::fs::read_to_string(root.join(RECORD_REL)).unwrap_or_default().lines().map(str::trim).filter(|l| allowed_path(l)).map(String::from).collect()
}

fn write_record(root: &Path, set: &std::collections::BTreeSet<String>) -> Result<(), String> {
    let p = root.join(RECORD_REL);
    if set.is_empty() {
        let _ = std::fs::remove_file(&p);
        return Ok(());
    }
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    std::fs::write(&p, set.iter().map(|l| format!("{l}\n")).collect::<String>()).map_err(|e| format!("{}: {e}", p.display()))
}

/// What linking did.
#[derive(Debug, Default, PartialEq, Eq, Clone)]
pub struct Links {
    /// Links made (or put right) now.
    pub made: usize,
    /// Links of this component that were already right.
    pub already: usize,
    /// Paths the root already has (the image's own, or somebody else's): left alone.
    pub kept: Vec<String>,
}

impl Links {
    pub fn linked(&self) -> usize {
        self.made + self.already
    }
}

fn points_into(link: &Path, dir: &Path) -> bool {
    std::fs::read_link(link).is_ok_and(|t| t.starts_with(dir))
}

/// What the root gets for an entry of the tree: for a plain file a link to it (absolute, into the data volume); for a link of the tree the
/// same link again (its relative target then resolves among the root's paths, where the image's files and ours are side by side).
fn wanted_target(tree: &Path, rel: &Path) -> Result<PathBuf, String> {
    let src = tree.join(rel);
    let m = std::fs::symlink_metadata(&src).map_err(|e| format!("{}: {e}", src.display()))?;
    if m.file_type().is_symlink() {
        std::fs::read_link(&src).map_err(|e| e.to_string())
    } else {
        Ok(src)
    }
}

/// Link every file of `tree` into `root` where the root has nothing at that path. Folders are made as real folders. Never replaces what is
/// not this component's own, never follows a link of the root: a folder of the tree whose place in the root is a link or a file is left
/// alone with all below it. A link of this component that is stale (an older version, a removed folder) is put right.
pub fn apply_links(tree: &Path, root: &Path) -> Result<Links, String> {
    let (mut files, mut folders, mut other) = (Vec::new(), Vec::new(), Vec::new());
    walk(tree, Path::new(""), &mut files, &mut folders, &mut other)?;
    let mut ours = read_record(root);
    let mut out = Links::default();
    let mut blocked: Vec<PathBuf> = Vec::new();
    for d in &folders {
        if blocked.iter().any(|b| d.starts_with(b)) {
            continue;
        }
        let at = root.join(d);
        match std::fs::symlink_metadata(&at) {
            Ok(m) if m.file_type().is_dir() => {}
            Ok(_) => {
                out.kept.push(rel_text(d));
                blocked.push(d.clone());
            }
            Err(_) => std::fs::create_dir(&at).map_err(|e| format!("{}: {e}", at.display()))?,
        }
    }
    let mut failed = None;
    for f in &files {
        if blocked.iter().any(|b| f.starts_with(b)) {
            continue;
        }
        let (at, rel) = (root.join(f), rel_text(f));
        let want = wanted_target(tree, f)?;
        let make = |at: &Path| std::os::unix::fs::symlink(&want, at).map_err(|e| format!("{}: {e}", at.display()));
        let step = match std::fs::symlink_metadata(&at) {
            Err(_) => make(&at).map(|()| true),
            Ok(m) if m.file_type().is_symlink() && ours.contains(&rel) => {
                if std::fs::read_link(&at).is_ok_and(|t| t == want) {
                    Ok(false)
                } else {
                    std::fs::remove_file(&at).map_err(|e| format!("{}: {e}", at.display())).and_then(|()| make(&at)).map(|()| true)
                }
            }
            Ok(_) => {
                out.kept.push(rel);
                continue;
            }
        };
        match step {
            Ok(true) => {
                out.made += 1;
                ours.insert(rel);
            }
            Ok(false) => out.already += 1,
            Err(e) => {
                failed = Some(e);
                break;
            }
        }
    }
    // the record is written even after a failure, so what was made can be taken away again
    write_record(root, &ours)?;
    if let Some(e) = failed {
        return Err(e);
    }
    // WebKit keeps a playing file's buffer in /var/tmp; a default image has no such folder (docs/FULL-BROWSER.md, build notes)
    let vt = root.join("var/tmp");
    if std::fs::symlink_metadata(&vt).is_err() && std::fs::create_dir_all(&vt).is_ok() {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&vt, std::fs::Permissions::from_mode(0o1777));
    }
    Ok(out)
}

/// Remove from `root` the links this component made (its record), and only where the path is still a link. Folders stay (they are RAM and
/// may hold others' files). Returns how many links went.
pub fn remove_links(root: &Path) -> usize {
    let mut n = 0;
    for rel in read_record(root) {
        let at = root.join(&rel);
        if std::fs::symlink_metadata(&at).is_ok_and(|m| m.file_type().is_symlink()) && std::fs::remove_file(&at).is_ok() {
            n += 1;
        }
    }
    let _ = std::fs::remove_file(root.join(RECORD_REL));
    n
}

// ------------------------------------------------------------------------------------------------ card, install, remove

/// The machine as the install sees it (a folder and a number in tests).
pub struct Env<'a> {
    /// The data volume (`/var/lib/iyakki`).
    pub data: &'a Path,
    /// The running root (`/`).
    pub root: &'a Path,
    pub arch: &'a str,
    pub libc: &'a str,
    /// Free bytes of the data volume.
    pub free: &'a dyn Fn() -> u64,
}

/// What the Store shows before the person clicks Install.
#[derive(Debug, PartialEq, Eq)]
pub struct Card {
    pub version: String,
    pub size: u64,
    pub unpacked: u64,
    pub permissions: Vec<&'static str>,
    pub replaces: Option<String>,
    pub lines: Vec<String>,
}

fn mb(n: u64) -> u64 {
    n.div_ceil(1 << 20)
}

/// The room the install needs: the archive and the unpacked files side by side for a moment, and the margin.
pub fn room_needed(m: &Manifest) -> u64 {
    m.size + m.unpacked + DATA_MARGIN
}

pub fn card(env: &Env, src: &dyn Source, pin: &str) -> Result<Card, String> {
    let m = read_manifest(&src.manifest()?, pin, env.arch, env.libc)?;
    let replaces = installed_version(env.data);
    let what = if m.engine.is_empty() { "the full web engine".to_string() } else { format!("the full web engine ({})", m.engine) };
    let mut lines = vec![
        format!("Install {what}, version {}, from the store you pinned: {} MB to download, {} MB on the data volume.", m.version, mb(m.size), mb(m.unpacked)),
        "It may reach the network and play sound. It gets no other access: not your files, camera or microphone.".to_string(),
        "It is added beside the system and replaces nothing of it; it works at once, no restart, and can be removed at any time.".to_string(),
    ];
    if !m.licences.is_empty() {
        lines.push(format!("It is other people's software under their licences ({}); the licence texts come with it{}.", m.licences.join(", "), if m.source.is_empty() { String::new() } else { format!(" and the source is offered at {}", m.source) }));
    }
    lines.push(format!("Pages are drawn {}.", if m.graphics.iter().any(|g| g != "software") { format!("by the graphics card where its driver is inside ({})", m.graphics.join(", ")) } else { "by the processor (software rendering)".to_string() }));
    let free = (env.free)();
    if free < room_needed(&m) {
        lines.push(format!("Not enough room: it needs {} MB free on the data volume, there are {} MB.", mb(room_needed(&m)), free >> 20));
    }
    if let Some(r) = &replaces {
        lines.push(if *r == m.version { format!("Version {r} is already installed.") } else { format!("It replaces version {r}, which is kept until the new one is checked.") });
    }
    Ok(Card { version: m.version, size: m.size, unpacked: m.unpacked, permissions: PERMISSIONS.to_vec(), replaces, lines })
}

/// What an install did.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Outcome {
    pub version: String,
    pub files: u64,
    pub bytes: u64,
    pub links: Links,
    /// The same version was installed already (only the links were looked at).
    pub already: bool,
}

/// Install or update, after the person approved the card.
pub fn install(env: &Env, src: &dyn Source, pin: &str, approved: bool) -> Result<Outcome, String> {
    if !approved {
        return Err("the person has not approved the install".into());
    }
    let doc = src.manifest()?;
    let m = read_manifest(&doc, pin, env.arch, env.libc)?;
    if installed_version(env.data).as_deref() == Some(m.version.as_str()) {
        let links = apply_links(&tree_of(env.data, &m.version), env.root)?;
        return Ok(Outcome { version: m.version.clone(), files: m.files, bytes: m.unpacked, links, already: true });
    }
    let free = (env.free)();
    if free < room_needed(&m) {
        return Err(format!("not enough room on the data volume: the engine needs {} MB free, there are {} MB", mb(room_needed(&m)), free >> 20));
    }
    let base = root_dir(env.data);
    let dir = base.join(&m.version);
    // a folder of this version that is not current is a leftover of a failed install
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let fail = |e: String| -> Result<Outcome, String> {
        let _ = std::fs::remove_dir_all(&dir);
        if std::fs::read_dir(&base).is_ok_and(|mut r| r.next().is_none()) {
            let _ = std::fs::remove_dir(&base);
        }
        Err(e)
    };
    let part = dir.join(format!("{ARCHIVE_FILE}.part"));
    if let Err(e) = src.download(&part) {
        return fail(e);
    }
    let len = std::fs::metadata(&part).map(|x| x.len()).unwrap_or(0);
    if len != m.size {
        return fail(format!("the download is {len} bytes, the signed description says {}: refused", m.size));
    }
    match crate::devmode::files::sha256_file(&part) {
        Ok(h) if h == m.sha256 => {}
        _ => return fail("the download does not match the signed checksum: refused".into()),
    }
    let tree = dir.join("tree");
    if let Err(e) = iyakki_archive::archive::untar_zst(&part, &tree, m.unpacked) {
        return fail(format!("the engine could not be unpacked: {e}"));
    }
    let _ = std::fs::remove_file(&part);
    let (files, bytes) = match check_tree(&tree, &m, env.arch) {
        Ok(x) => x,
        Err(e) => return fail(e),
    };
    if let Err(e) = std::fs::write(dir.join(MANIFEST_FILE), format!("{doc}\n")) {
        return fail(e.to_string());
    }
    // switch last, through a temporary file, so a cut leaves the old version current
    let tmp = base.join("current.tmp");
    if let Err(e) = std::fs::write(&tmp, format!("{}\n", m.version)).and_then(|_| std::fs::rename(&tmp, current_file(env.data))) {
        return fail(e.to_string());
    }
    // the links of the older version go, then the new ones are made, then the old folders go (a running engine keeps the files it has open)
    remove_links(env.root);
    let links = apply_links(&tree, env.root)?;
    for e in std::fs::read_dir(&base).into_iter().flatten().flatten() {
        if e.file_name() != m.version.as_str() && e.path().is_dir() {
            let _ = std::fs::remove_dir_all(e.path());
        }
    }
    Ok(Outcome { version: m.version, files, bytes, links, already: false })
}

/// Remove the component: its links, then its folder. The image's own engine, if any, and the person's browser profile are not touched.
/// Returns how many links went.
pub fn remove(env: &Env) -> Result<usize, String> {
    let base = root_dir(env.data);
    let n = remove_links(env.root);
    match std::fs::remove_dir_all(&base) {
        Ok(()) => Ok(n),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(n),
        Err(e) => Err(e.to_string()),
    }
}

/// At every start: make the links again (the root is RAM). Never fails the start: what goes wrong is a line for the log. No component, no line.
pub fn link_at_boot(data: &Path, root: &Path) -> Vec<String> {
    let Ok(named) = std::fs::read_to_string(current_file(data)) else { return Vec::new() };
    let named = named.trim().to_string();
    let Some(v) = installed_version(data) else {
        return vec![format!("browser engine: the installed version `{}` is not usable (its helper is missing); the built-in reader stays", named.chars().take(40).collect::<String>())];
    };
    match apply_links(&tree_of(data, &v), root) {
        Ok(l) => vec![format!("browser engine {v}: {} files linked into the system{}", l.linked(), if l.kept.is_empty() { String::new() } else { format!(", {} paths were the system's own and stay", l.kept.len()) })],
        Err(e) => vec![format!("browser engine {v}: could not be linked ({e}); the built-in reader stays")],
    }
}

/// What is there now.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Status {
    pub version: Option<String>,
    /// The helper is reachable at its place in the root through this component.
    pub linked: bool,
    /// The Mesa drivers inside (`software` when the description names none).
    pub graphics: Vec<String>,
}

pub fn status(data: &Path, root: &Path) -> Status {
    let version = installed_version(data);
    let linked = version.as_ref().is_some_and(|v| points_into(&root.join(HELPER_REL), &tree_of(data, v)));
    let graphics = installed_manifest(data).map(|d| words(&d["graphics"], 8)).filter(|g| !g.is_empty()).unwrap_or_else(|| vec!["software".to_string()]);
    Status { version, linked, graphics }
}

/// One sentence for the chat tool and the Store.
pub fn status_line(s: &Status) -> String {
    match (&s.version, s.linked) {
        (None, _) => "The full web engine component is not installed.".to_string(),
        (Some(v), true) => format!("The full web engine {v} is installed and in use; pages are drawn {}; it may use: {}.", if s.graphics.iter().any(|g| g != "software") { "by the graphics card where its driver is inside" } else { "by the processor (software rendering)" }, PERMISSIONS.join(", ")),
        (Some(v), false) => format!("The full web engine {v} is installed but not linked into the system in this start (it is linked again at the next start, or by installing it again)."),
    }
}

#[cfg(test)]
#[path = "enginelayer_tests.rs"]
pub(crate) mod tests;
