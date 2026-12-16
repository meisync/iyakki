//! The chat tools for the optional browser package (F-BROW-40): `browser_package_status`, `browser_package_install` and
//! `browser_package_remove`. The logic is in [`crate::browserpkg`] (signed description, size and checksum checks, switch last); this file
//! only reaches the store the person pinned and asks first. Install and remove ALWAYS ask (the install card says size, permissions and
//! what it replaces); the package is fetched only from a store source the person configured with a pinned key, never from a built-in
//! address (the official store address is empty until the owner publishes it).
//!
//! **Two forms of the same thing (F-BROW-106).** An image that carries the engine's libraries (a `web` image) takes the one-file helper
//! package of [`crate::browserpkg`]. An image that has no engine library at all (the default image, the Raspberry Pi 5 one) takes the whole
//! engine as one component, the engine layer of [`crate::enginelayer`], when the pinned store offers it ([`form_for`]). The tools, the
//! Store card and the Store's install job are the same for both; [`run_on`] is the one place that chooses.

use std::path::Path;
use std::sync::Arc;

use iyakki_sec::policy::{App, Policy};
use iyakki_shared::store_catalog::{Config, Fetch, HttpFetch, SourceKind};
use serde_json::{json, Value};

use crate::agent::{Risk, ToolDef};
use crate::browserpkg::{self, Source, MAX_SIZE};
use crate::enginelayer;
use crate::chat::ToolSpec;
use crate::services::Services;

pub fn is_package_tool(name: &str) -> bool {
    matches!(name, "browser_package_status" | "browser_package_install" | "browser_package_remove")
}

fn offered(p: &Policy) -> bool {
    p.apps.contains(&App::Store) && p.apps.contains(&App::Browser)
}

pub fn defs(p: &Policy) -> Vec<ToolDef> {
    if !offered(p) {
        return vec![];
    }
    let obj = |props: Value| json!({"type": "object", "properties": props, "required": []});
    let tool = |name: &str, desc: &str, schema: Value, risk: Risk| ToolDef { spec: ToolSpec { name: name.into(), description: desc.into(), schema }, risk, untrusted: false };
    vec![
        tool("browser_package_status", "Whether the full web engine (the optional browser package, not in the base image) is installed on this computer, which version, and what it may do. On an image with no web engine of its own (the default image, a Raspberry Pi 5) the package is the whole engine as one component. With `check` true it also reads the card from the store the person pinned (version, size, what it replaces); that needs the network and a store source with a pinned key (Settings, Store). Read-only.", obj(json!({"check": {"type": "boolean"}})), Risk::Safe),
        tool("browser_package_install", "Install or update the full web engine from the store the person pinned, after the person approves the card (size, the permissions network and sound only, what it replaces). The signed description, size and checksum are checked before anything is kept; a failed install leaves the old version. On an image with no web engine of its own it takes the whole engine (a few hundred MB on the data volume, added beside the system, in use at once, no restart). This changes the system and ALWAYS asks.", obj(json!({})), Risk::Ask),
        tool("browser_package_remove", "Remove the optional web engine package, or the whole-engine component where that is what was installed (the image's own engine, if any, stays). The person's browser profile is not touched. ALWAYS asks.", obj(json!({})), Risk::Ask),
    ]
}

pub fn describe(name: &str) -> Option<String> {
    match name {
        "browser_package_status" => Some("look at the optional browser package".into()),
        "browser_package_install" => Some("install or update the full web engine from your store: about 90 MB (the whole engine, a few hundred MB on the data volume, on an image that has none), it may reach the network and play sound and nothing else, it is listed in the task manager and can be removed".into()),
        "browser_package_remove" => Some("remove the optional full web engine package".into()),
        _ => None,
    }
}

/// The package source of a store the person pinned: the base address and the pinned key of the first enabled, pinned web source.
pub fn pinned_source(cfg: &Config) -> Option<(String, String)> {
    pinned_source_tls(cfg).map(|(b, p, _)| (b, p))
}

/// The store the engine is read from, with the TLS pin of its server when the person pinned one (a LAN store behind a private certificate).
pub fn pinned_source_tls(cfg: &Config) -> Option<(String, String, Option<String>)> {
    let s = cfg.sources.iter().find(|s| s.enabled && s.kind == SourceKind::Url && !s.pin.trim().is_empty() && s.location.starts_with("https://"))?;
    Some((crate::store::compmanifest::base_of(&s.location), s.pin.trim().to_string(), (!s.tls_pin.is_empty()).then(|| s.tls_pin.clone())))
}

/// A [`iyakki_proxy::Streamer`] that opens the addresses of ONE store server only through the certificate the person pinned
/// (the engine layer, hundreds of MB, is streamed); any other address goes to the inner transport. A different certificate is refused in words.
pub struct PinnedStreamer {
    pub inner: Arc<dyn iyakki_proxy::Streamer>,
    pub host_port: String,
    pub fp: String,
}

impl iyakki_proxy::Streamer for PinnedStreamer {
    fn open(&self, url: &str, headers: &[(String, String)]) -> Result<iyakki_proxy::StreamHead, String> {
        if iyakki_shared::store_catalog::host_port(url).as_deref() != Some(self.host_port.as_str()) {
            return self.inner.open(url, headers);
        }
        iyakki_proxy::pintls::open_tls(url, headers, &iyakki_proxy::TlsMode::Pin(self.fp.clone())).map_err(|e| if e.contains(iyakki_proxy::pintls::CHANGED) { iyakki_shared::store_catalog::TLS_CHANGED.to_string() } else { e })
    }
}

/// `streamer` with the store's TLS pin applied, when the source has one.
fn with_tls_pin_streamer(streamer: Arc<dyn iyakki_proxy::Streamer>, base: &str, tls: &Option<String>) -> Arc<dyn iyakki_proxy::Streamer> {
    match (tls, iyakki_shared::store_catalog::host_port(base)) {
        (Some(fp), Some(hp)) => Arc::new(PinnedStreamer { inner: streamer, host_port: hp, fp: fp.clone() }),
        _ => streamer,
    }
}

/// `fetch` with the store's TLS pin applied, when the source has one.
fn with_tls_pin_fetch(fetch: Arc<dyn Fetch>, base: &str, tls: &Option<String>) -> Arc<dyn Fetch> {
    match (tls, iyakki_shared::store_catalog::host_port(base)) {
        (Some(fp), Some(hp)) => Arc::new(TlsPinFetch { inner: fetch, pins: vec![(hp, fp.clone())] }),
        _ => fetch,
    }
}

struct TlsPinFetch {
    inner: Arc<dyn Fetch>,
    pins: Vec<(String, String)>,
}

impl Fetch for TlsPinFetch {
    fn get(&self, url: &str, max: usize) -> Result<Vec<u8>, String> {
        let pf = iyakki_shared::store_catalog::PinnedFetch::with_pins(self.inner.as_ref(), self.pins.clone());
        pf.get(url, max)
    }
}

/// The package files of a store: `<base>/browser/<arch>/manifest.json` and `.../webview-helper`.
pub struct StoreSource {
    pub fetch: Arc<dyn Fetch>,
    pub base: String,
    pub arch: String,
}

impl Source for StoreSource {
    fn manifest(&self) -> Result<Value, String> {
        let b = self.fetch.get(&format!("{}/browser/{}/manifest.json", self.base, self.arch), 64 << 10)?;
        serde_json::from_slice(&b).map_err(|_| "the store's package description is not readable".to_string())
    }

    fn download(&self, dest: &Path) -> Result<(), String> {
        let b = self.fetch.get(&format!("{}/browser/{}/webview-helper", self.base, self.arch), MAX_SIZE as usize)?;
        std::fs::write(dest, b).map_err(|e| e.to_string())
    }
}

/// The package files of a store read through a streaming transport (the install job has no `Services`): the description is small and read in
/// full; the program is written to its file as it arrives and never beyond [`MAX_SIZE`] (the caller checks size and checksum after).
pub struct StreamSource {
    pub streamer: Arc<dyn iyakki_proxy::Streamer>,
    pub base: String,
    pub arch: String,
}

impl StreamSource {
    fn open(&self, file: &str) -> Result<Box<dyn std::io::Read + Send>, String> {
        let url = format!("{}/browser/{}/{file}", self.base, self.arch);
        let h = self.streamer.open(&url, &[]).map_err(|e| format!("could not reach the store: {e}"))?;
        if h.status != 200 {
            return Err(format!("the store answered {} for {file}", h.status));
        }
        Ok(h.body)
    }
}

impl Source for StreamSource {
    fn manifest(&self) -> Result<Value, String> {
        use std::io::Read;
        let mut b = Vec::new();
        self.open("manifest.json")?.take(64 << 10).read_to_end(&mut b).map_err(|e| e.to_string())?;
        serde_json::from_slice(&b).map_err(|_| "the store's package description is not readable".to_string())
    }

    fn download(&self, dest: &Path) -> Result<(), String> {
        use std::io::Read;
        let mut f = std::fs::File::create(dest).map_err(|e| e.to_string())?;
        std::io::copy(&mut self.open("webview-helper")?.take(MAX_SIZE + 1), &mut f).map_err(|e| format!("the download was cut: {e}"))?;
        Ok(())
    }
}

/// The engine layer's files of a store, read through a streaming transport: `<base>/browser/<arch>/engine.json` (small, read in full) and
/// `engine.tar.zst` (written to its file as it arrives, never beyond the cap; the caller checks size and checksum after).
pub struct LayerStream {
    pub streamer: Arc<dyn iyakki_proxy::Streamer>,
    pub base: String,
    pub arch: String,
}

impl LayerStream {
    fn open(&self, file: &str) -> Result<Box<dyn std::io::Read + Send>, String> {
        let url = format!("{}/browser/{}/{file}", self.base, self.arch);
        let h = self.streamer.open(&url, &[]).map_err(|e| format!("could not reach the store: {e}"))?;
        if h.status != 200 {
            return Err(format!("the store answered {} for {file}", h.status));
        }
        Ok(h.body)
    }
}

impl Source for LayerStream {
    fn manifest(&self) -> Result<Value, String> {
        use std::io::Read;
        let mut b = Vec::new();
        self.open(enginelayer::MANIFEST_FILE)?.take(64 << 10).read_to_end(&mut b).map_err(|e| e.to_string())?;
        serde_json::from_slice(&b).map_err(|_| "the store's engine description is not readable".to_string())
    }

    fn download(&self, dest: &Path) -> Result<(), String> {
        use std::io::Read;
        let mut f = std::fs::File::create(dest).map_err(|e| e.to_string())?;
        std::io::copy(&mut self.open(enginelayer::ARCHIVE_FILE)?.take(enginelayer::MAX_ARCHIVE + 1), &mut f).map_err(|e| format!("the download was cut: {e}"))?;
        Ok(())
    }
}

/// The engine layer's description alone, through the small-file transport (the Store card reads no archive).
struct LayerCard {
    fetch: Arc<dyn Fetch>,
    base: String,
    arch: String,
}

impl Source for LayerCard {
    fn manifest(&self) -> Result<Value, String> {
        let b = self.fetch.get(&format!("{}/browser/{}/{}", self.base, self.arch, enginelayer::MANIFEST_FILE), 64 << 10)?;
        serde_json::from_slice(&b).map_err(|_| "the store's engine description is not readable".to_string())
    }

    fn download(&self, _dest: &Path) -> Result<(), String> {
        Err("the card does not download".into())
    }
}

/// Which of the two forms a machine takes.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Form {
    /// The one-file helper package: the image has the engine's libraries.
    Helper,
    /// The whole engine as a layer: the image has none.
    Layer,
}

/// The layer where the image has no engine library of its own AND the store offers the layer; else the helper package. (On an image
/// without the library and a store without the layer the helper package is refused by the callers: it could not start there.)
pub fn form_for(root: &Path, data: &Path, store_has_layer: bool) -> Form {
    if store_has_layer && !enginelayer::image_has_engine(root, data) {
        Form::Layer
    } else {
        Form::Helper
    }
}

/// The machine as the tools see it (folders and a number in tests).
pub struct Machine<'a> {
    /// The data volume.
    pub data: &'a Path,
    /// The running root (`/`).
    pub root: &'a Path,
    pub arch: &'a str,
    pub libc: &'a str,
    /// Free bytes of the data volume.
    pub free: &'a dyn Fn() -> u64,
}

/// 0: read the machine; 1: the image has an engine of its own; 2: it has none (tests only, see [`assume_image_engine`]).
static ASSUME_IMAGE_ENGINE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// A process that tests the tools against this very machine says whether its image has an engine of its own, so what it checks never depends on
/// the libraries of the host that runs it (`None`: read the machine again). Not used by the real programs.
pub fn assume_image_engine(has: Option<bool>) {
    ASSUME_IMAGE_ENGINE.store(has.map_or(0, |h| if h { 1 } else { 2 }), std::sync::atomic::Ordering::SeqCst);
}

impl Machine<'_> {
    /// The image has an engine of its own (read from the root of this machine, unless a test said what it has).
    fn has_engine(&self) -> bool {
        match ASSUME_IMAGE_ENGINE.load(std::sync::atomic::Ordering::SeqCst) {
            1 => true,
            2 => false,
            _ => enginelayer::image_has_engine(self.root, self.data),
        }
    }

    fn layer_env(&self) -> enginelayer::Env<'_> {
        enginelayer::Env { data: self.data, root: self.root, arch: self.arch, libc: self.libc, free: self.free }
    }
}

/// Why nothing can be installed on an image without the engine's libraries when the store has no whole engine for it (KI-16402): the
/// one-file package is only the helper program and could never start there. `why` is what the store answered.
fn no_engine_here(arch: &str, why: &str) -> String {
    format!("This image has no web engine of its own, so the one-file browser package cannot work on it, and the store you pinned offers no whole engine for this computer (browser/{arch}/{}: {why}). Nothing was installed.", enginelayer::MANIFEST_FILE)
}

fn layer_done(o: &enginelayer::Outcome) -> String {
    format!("{} (the whole engine: {} files, {} MB, {} linked into the system)", o.version, o.files, o.bytes.div_ceil(1 << 20), o.links.linked())
}

/// The Store's install job on a machine: the first enabled store source with a pinned key (never a built-in address), read through
/// `streamer`; the engine layer where the image has no engine and the store has the layer, else the helper package. The line it returns
/// is the version (and, for the layer, what was done).
pub fn install_job(mc: &Machine, streamer: Arc<dyn iyakki_proxy::Streamer>) -> Result<String, String> {
    let cfg = Config::load(&mc.data.join("store"));
    let (base, pin, tls) = pinned_source_tls(&cfg).ok_or_else(|| "no store with a pinned key is set up (Settings, Store): the browser package is fetched only from one the person trusts".to_string())?;
    let streamer = with_tls_pin_streamer(streamer, &base, &tls);
    let layer = LayerStream { streamer: streamer.clone(), base: base.clone(), arch: mc.arch.into() };
    if !mc.has_engine() {
        // an image without the engine's libraries takes the whole engine or nothing
        return match layer.manifest() {
            Ok(_) => enginelayer::install(&mc.layer_env(), &layer, &pin, true).map(|o| layer_done(&o)),
            Err(e) => Err(no_engine_here(mc.arch, &e)),
        };
    }
    let src = StreamSource { streamer, base, arch: mc.arch.into() };
    browserpkg::install(mc.data, &src, &pin, mc.arch, true)
}

/// [`install_job`] on this machine.
pub fn install_with_streamer(data: &Path, streamer: Arc<dyn iyakki_proxy::Streamer>) -> Result<String, String> {
    install_job(&Machine { data, root: Path::new("/"), arch: std::env::consts::ARCH, libc: enginelayer::this_libc(), free: &|| crate::sharedsite::statvfs_free(data).unwrap_or(0) }, streamer)
}

/// What the Store card says about what the pinned store offers this machine (version and size, what it replaces; for the engine layer also
/// the licences and the room), read through `fetch`: the card's own lines, or the plain reason the store could not be read. A network read:
/// callers run it off the screen's thread.
pub fn card_lines_on(mc: &Machine, fetch: Arc<dyn Fetch>) -> Result<Vec<String>, String> {
    let cfg = Config::load(&mc.data.join("store"));
    let (base, pin, tls) = pinned_source_tls(&cfg).ok_or_else(|| "no store with a pinned key is set up (Settings, Store)".to_string())?;
    let fetch = with_tls_pin_fetch(fetch, &base, &tls);
    let layer = LayerCard { fetch: fetch.clone(), base: base.clone(), arch: mc.arch.into() };
    if !mc.has_engine() {
        return match layer.manifest() {
            Ok(_) => enginelayer::card(&mc.layer_env(), &layer, &pin).map(|c| c.lines),
            Err(e) => Err(no_engine_here(mc.arch, &e)),
        };
    }
    browserpkg::card(mc.data, &StoreSource { fetch, base, arch: mc.arch.into() }, &pin, mc.arch).map(|c| c.lines)
}

/// [`card_lines_on`] on this machine.
pub fn card_lines_with(data: &Path, fetch: Arc<dyn Fetch>) -> Result<Vec<String>, String> {
    card_lines_on(&Machine { data, root: Path::new("/"), arch: std::env::consts::ARCH, libc: enginelayer::this_libc(), free: &|| crate::sharedsite::statvfs_free(data).unwrap_or(0) }, fetch)
}

/// [`card_lines_with`] over the person's transport (the Store page's card).
pub fn card_lines(data: &Path, upstream: Arc<dyn iyakki_proxy::Upstream>) -> Result<Vec<String>, String> {
    card_lines_with(data, Arc::new(HttpFetch(upstream)))
}

/// The tools on a machine, against any sources (the real ones come from [`call`]): `helper` is the helper package of the pinned store,
/// `layer` its engine layer. `audit(event, text)` gets a line for every install, refused install and remove of the engine layer.
pub fn run_on(name: &str, args: &Value, mc: &Machine, helper: Option<(&dyn Source, &str)>, layer: Option<(&dyn Source, &str)>, audit: &dyn Fn(&str, &str)) -> Result<String, String> {
    let bare = !mc.has_engine();
    match name {
        "browser_package_status" => {
            let st = enginelayer::status(mc.data, mc.root);
            if st.version.is_none() && !(bare && layer.is_some()) {
                return run(name, args, mc.data, helper, mc.arch);
            }
            let mut out = enginelayer::status_line(&st);
            if st.version.is_none() {
                out.push_str(" This image has no web engine of its own: the engine component of your store is what it needs (Store, Setup, Full web engine).");
            }
            if args.get("check").and_then(Value::as_bool) == Some(true) {
                match layer {
                    Some((s, pin)) => match enginelayer::card(&mc.layer_env(), s, pin) {
                        Ok(c) => out.push_str(&format!("\n{}", c.lines.join(" "))),
                        Err(e) => out.push_str(&format!("\nThe store could not be read: {e}")),
                    },
                    None => out.push_str("\nno store with a pinned key is set up (Settings, Store): the engine is fetched only from one the person trusts"),
                }
            }
            Ok(out)
        }
        // an image without the engine's libraries takes the whole engine or nothing (KI-16402)
        "browser_package_install" if bare => {
            let Some((s, pin)) = layer else { return Err("no store with a pinned key is set up (Settings, Store): the engine is fetched only from one the person trusts".into()) };
            if let Err(e) = s.manifest() {
                let e = no_engine_here(mc.arch, &e);
                audit("browser.engine.install.refused", &e);
                return Err(e);
            }
            // the tool only runs after the person approved, so `approved` is the person's own answer
            match enginelayer::install(&mc.layer_env(), s, pin, true) {
                Ok(o) => {
                    audit("browser.engine.install", &format!("version {}, {} files, {} MB, {} linked, {} of the system's own kept", o.version, o.files, o.bytes.div_ceil(1 << 20), o.links.linked(), o.links.kept.len()));
                    Ok(format!("The full web engine {} is installed: {}. A browser tab opened from now on can use it. No restart is needed.", o.version, layer_done(&o)))
                }
                Err(e) => {
                    audit("browser.engine.install.refused", &e);
                    Err(e)
                }
            }
        }
        "browser_package_remove" if enginelayer::installed_version(mc.data).is_some() => {
            let n = enginelayer::remove(&mc.layer_env())?;
            audit("browser.engine.remove", &format!("{n} links"));
            // the helper package, if it is there too, goes with it
            let _ = browserpkg::remove(mc.data);
            Ok(format!("The full web engine component is removed ({n} links taken out of the system). Your browser profile is not touched."))
        }
        _ => run(name, args, mc.data, helper, mc.arch),
    }
}

/// The tool, against any source (the real one comes from [`call`]).
pub fn run(name: &str, args: &Value, data: &Path, src: Option<(&dyn Source, &str)>, arch: &str) -> Result<String, String> {
    let no_store = || "no store with a pinned key is set up (Settings, Store): the browser package is fetched only from one the person trusts".to_string();
    match name {
        "browser_package_status" => {
            let mut out = match browserpkg::task_entry(data, false) {
                Some(t) => format!("The full web engine {} is installed; it may use: {}.", t.version.unwrap_or_default(), t.permissions.join(", ")),
                None => "The full web engine package is not installed.".to_string(),
            };
            if args.get("check").and_then(Value::as_bool) == Some(true) {
                match src {
                    Some((s, pin)) => match browserpkg::card(data, s, pin, arch) {
                        Ok(c) => out.push_str(&format!("\n{}", c.lines.join(" "))),
                        Err(e) => out.push_str(&format!("\nThe store could not be read: {e}")),
                    },
                    None => out.push_str(&format!("\n{}", no_store())),
                }
            }
            Ok(out)
        }
        "browser_package_install" => {
            let (s, pin) = src.ok_or_else(no_store)?;
            // the tool only runs after the person approved, so `approved` is the person's own answer
            let v = browserpkg::install(data, s, pin, arch, true)?;
            Ok(format!("The full web engine {v} is installed. A browser tab opened from now on can use it."))
        }
        "browser_package_remove" => {
            if browserpkg::installed_version(data).is_none() {
                return Ok("The package was not installed; nothing to remove.".into());
            }
            browserpkg::remove(data)?;
            Ok("The optional web engine package is removed.".into())
        }
        _ => Err(format!("unknown tool `{name}`")),
    }
}

pub fn call(name: &str, args: &Value, svc: &Services, p: &Policy, user: &str) -> Result<String, String> {
    if !offered(p) {
        return Err("your account may not install or remove the browser package".into());
    }
    let cfg = Config::load(&svc.dir().join("store"));
    let arch = std::env::consts::ARCH;
    let pinned = pinned_source_tls(&cfg);
    let real = pinned.clone().map(|(base, pin, tls)| (StoreSource { fetch: with_tls_pin_fetch(Arc::new(HttpFetch(svc.quick_upstream())), &base, &tls), base, arch: arch.into() }, pin));
    // the engine layer is some hundred megabytes: it is streamed to its file, never held in memory
    let streamer: Arc<dyn iyakki_proxy::Streamer> = svc.streamer().unwrap_or_else(|| iyakki_proxy::https::download_streamer());
    let layer = pinned.map(|(base, pin, tls)| (LayerStream { streamer: with_tls_pin_streamer(streamer.clone(), &base, &tls), base, arch: arch.into() }, pin));
    let data = svc.dir();
    let mc = Machine { data, root: Path::new("/"), arch, libc: enginelayer::this_libc(), free: &|| crate::sharedsite::statvfs_free(data).unwrap_or(0) };
    run_on(name, args, &mc, real.as_ref().map(|(s, pin)| (s as &dyn Source, pin.as_str())), layer.as_ref().map(|(s, pin)| (s as &dyn Source, pin.as_str())), &|e, d| svc.browser.audit(user, e, d))
}

#[cfg(test)]
#[path = "browserpkg_tools_tests.rs"]
mod tests;
