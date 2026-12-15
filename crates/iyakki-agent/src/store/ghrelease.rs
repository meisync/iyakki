//! Updates from GitHub Releases (F-UPD-37, docs/development/GITHUB-RELEASE-UPDATES.md).
//!
//! * A source type "GitHub releases": the latest published (not draft) release of a configured `owner/repo` (default
//!   [`DEFAULT_REPO`]; off until the person switches it on). Every request goes through the core's one network door (an
//!   [`iyakki_proxy::Upstream`]; a fake in the tests).
//! * Trust: the release's `SHA256SUMS` must verify with `SHA256SUMS.sig` against the downloads-manifest public key built into the
//!   program (`legal/downloads-manifest.pub`, the key `dist/release/stage-release.sh` signs with). A missing or wrong signature refuses the
//!   release before anything else is downloaded. Every asset used is then checked against `SHA256SUMS`.
//! * What a release carries for the existing plan/apply path: `iyakki-VERSION-components-ARCH.json` (the release label and the component
//!   entries) and one `iyakki-blob-SHA256` asset per whole artifact (or delta). The entries become a [`Doc`] that
//!   `components::plan`, `stage` and `compapply` take unchanged; only the blob address differs ([`blob_url`]).
//! * The daily check ([`run_check`]) downloads nothing but the release list, `SHA256SUMS` and its signature; a newer release becomes one
//!   inbox notice that opens Settings -> System update, where the existing review card (F-UPD-19) is the approval.

use std::collections::BTreeMap;
use std::path::Path;

use ed25519_dalek::VerifyingKey;
use serde::{Deserialize, Serialize};

use super::compmanifest::{self as cm, Doc, ReleaseLabel};
use super::components::{PinnedStore, Plan};
use crate::devmode::update::compare_versions;

pub const DEFAULT_REPO: &str = "meisync/iyakki";
/// A store base that is a GitHub repository (`github:owner/repo`, or `github:owner/repo@tag` once a release is chosen).
pub const PREFIX: &str = "github:";
/// The channel of the entries a release makes (a release has no channels; the person's channel does not apply).
pub const CHANNEL: &str = "release";
pub const SETTINGS_FILE: &str = "github-update.json";
pub const LOG_FILE: &str = "github-update.log";
/// The key of the one inbox notice.
pub const KEY: &str = "github-release";
const MAX_SMALL: usize = 2 << 20;
const NOT_SIGNED: &str = "This release is not signed, so it was not used.";
const WRONG_KEY: &str = "This release is not signed with IYAKKI's key, so nothing was downloaded.";

// ------------------------------------------------------------------------------------------------ settings

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(default)]
pub struct Settings {
    pub enabled: bool,
    pub repo: String,
    /// The version the notice was last posted for (so a repeat check does not mark it unread again).
    pub announced: String,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { enabled: false, repo: DEFAULT_REPO.into(), announced: String::new() }
    }
}

pub fn load(dir: &Path) -> Settings {
    std::fs::read(dir.join(SETTINGS_FILE)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save(dir: &Path, s: &Settings) -> Result<(), String> {
    let p = dir.join(SETTINGS_FILE);
    let tmp = p.with_extension("tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(s).unwrap_or_default()).and_then(|_| std::fs::rename(&tmp, &p)).map_err(|e| format!("The GitHub update setting could not be saved: {e}"))
}

/// `owner/name`, plain characters only.
pub fn valid_repo(r: &str) -> bool {
    let part = |p: &str| !p.is_empty() && p.len() <= 100 && p != "." && p != ".." && p.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c));
    r.split_once('/').is_some_and(|(a, b)| part(a) && part(b))
}

/// Change the switches (each change leaves an audit line). A refused value changes nothing.
pub fn set(dir: &Path, enabled: Option<bool>, repo: Option<&str>) -> Result<Settings, String> {
    let mut s = load(dir);
    if let Some(r) = repo.map(str::trim) {
        if !valid_repo(r) {
            let e = "The GitHub address must look like owner/name.".to_string();
            audit(dir, "settings", &format!("refused address ({e})"));
            return Err(e);
        }
        if r != s.repo {
            s.announced.clear();
        }
        s.repo = r.to_string();
    }
    if let Some(e) = enabled {
        s.enabled = e;
    }
    save(dir, &s).inspect_err(|e| audit(dir, "settings", &format!("failed: {e}")))?;
    audit(dir, "settings", &format!("{} from {}", if s.enabled { "on" } else { "off" }, s.repo));
    Ok(s)
}

/// One line per action in `github-update.log` in the data folder (kept short; the oldest lines go first).
pub fn audit(dir: &Path, action: &str, detail: &str) {
    let p = dir.join(LOG_FILE);
    let mut text = std::fs::read_to_string(&p).unwrap_or_default();
    let detail: String = detail.chars().filter(|c| !c.is_control()).take(200).collect();
    text.push_str(&format!("{} {action}: {detail}\n", crate::clock::now_unix()));
    let keep: Vec<&str> = text.lines().rev().take(200).collect();
    let text: String = keep.into_iter().rev().map(|l| format!("{l}\n")).collect();
    let _ = std::fs::write(p, text);
}

// ------------------------------------------------------------------------------------------------ the store view

pub fn is_github(base: &str) -> bool {
    base.starts_with(PREFIX)
}

/// A place that is the person's data, never an update's: the data folder, a home, a data disk.
pub fn touches_data(path: &str) -> bool {
    ["/var/lib/iyakki", "/home", "/mnt/data", "/data", "/root"].iter().any(|d| path == *d || path.strip_prefix(d).is_some_and(|r| r.starts_with('/')))
}

/// The channel to plan with: a release has none, the person's channel does not apply to it.
pub fn effective_channel<'a>(store: &PinnedStore, channel: &'a str) -> &'a str {
    if is_github(&store.base) { CHANNEL } else { channel }
}

/// The address a blob is fetched from: `github:owner/repo@tag` and a SHA-256 give the release asset `iyakki-blob-SHA`.
pub fn blob_url(base: &str, sha: &str) -> Option<String> {
    let rest = base.strip_prefix(PREFIX)?;
    let (repo, tag) = rest.split_once('@')?;
    (valid_repo(repo) && valid_tag(tag) && cm::is_sha(sha)).then(|| format!("https://github.com/{repo}/releases/download/{tag}/iyakki-blob-{sha}"))
}

fn valid_tag(t: &str) -> bool {
    !t.is_empty() && t.len() <= 64 && t.chars().all(|c| c.is_ascii_alphanumeric() || "._-+".contains(c))
}

// ------------------------------------------------------------------------------------------------ talking to GitHub

/// Where a release download may be served from: GitHub's own hosts. GitHub answers a release asset with a 302 to its download host
/// (`release-assets.githubusercontent.com`, `objects.githubusercontent.com`); any other host, and plain http, is refused.
pub fn download_host_ok(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("").to_ascii_lowercase();
    !host.contains(['@', ':']) && (host == "github.com" || host == "api.github.com" || host == "githubusercontent.com" || host.ends_with(".githubusercontent.com"))
}

fn host_of(url: &str) -> &str {
    url.strip_prefix("https://").and_then(|r| r.split(['/', '?', '#']).next()).unwrap_or("")
}

/// The address a redirect points to: a full https address, or a path on the same host.
fn resolve(from: &str, location: &str) -> Option<String> {
    if location.starts_with("https://") || location.starts_with("http://") {
        return Some(location.to_string());
    }
    let path = location.strip_prefix('/').filter(|p| !p.starts_with('/'))?;
    Some(format!("https://{}/{path}", host_of(from)))
}

/// What a hop to `to` may carry: a credential stays on the host it was meant for (never sent to the host a redirect names).
fn headers_for(headers: &[(String, String)], from: &str, to: &str) -> Vec<(String, String)> {
    let same = host_of(from).eq_ignore_ascii_case(host_of(to));
    headers.iter().filter(|(k, _)| same || !(k.eq_ignore_ascii_case("authorization") || k.eq_ignore_ascii_case("cookie"))).cloned().collect()
}

const MAX_HOPS: usize = 5;
const NOT_GITHUB_HOST: &str = "GitHub sent the download to a place that is not one of GitHub's, so it was not used.";
const TOO_MANY: &str = "GitHub sent the download round too many redirects (too many redirects), so it was not used.";

fn is_redirect(status: u16) -> bool {
    matches!(status, 301 | 302 | 303 | 307 | 308)
}

/// Open a release download (a blob) and follow GitHub's redirect to its download host, one host check per hop. The `Authorization` header is
/// dropped on a hop to another host; `Range` is kept so a resume works. The caller reads the status of the head it gets back.
pub fn open_following(st: &dyn iyakki_proxy::Streamer, url: &str, headers: &[(String, String)]) -> Result<iyakki_proxy::StreamHead, String> {
    let (mut url, mut headers) = (url.to_string(), headers.to_vec());
    for _ in 0..MAX_HOPS {
        if !download_host_ok(&url) {
            return Err(NOT_GITHUB_HOST.into());
        }
        let head = st.open(&url, &headers).map_err(|e| format!("GitHub could not be reached: {e}"))?;
        if !is_redirect(head.status) {
            return Ok(head);
        }
        let to = head.header("location").and_then(|l| resolve(&url, l)).ok_or("GitHub sent a redirect without a usable place to go.")?;
        headers = headers_for(&headers, &url, &to);
        url = to;
    }
    Err(TOO_MANY.into())
}

fn get(up: &dyn iyakki_proxy::Upstream, url: &str, max: usize) -> Result<Vec<u8>, String> {
    let first = vec![("User-Agent".to_string(), "iyakki-update".to_string()), ("Accept".to_string(), "application/vnd.github+json".to_string())];
    let (mut url, mut headers) = (url.to_string(), first);
    for _ in 0..MAX_HOPS {
        if !download_host_ok(&url) {
            return Err(NOT_GITHUB_HOST.into());
        }
        let (r, rh) = up.request_full("GET", &url, &headers, &[]).map_err(|e| format!("GitHub could not be reached: {e}"))?;
        if is_redirect(r.status) {
            let to = rh.iter().find(|(k, _)| k.eq_ignore_ascii_case("location")).and_then(|(_, l)| resolve(&url, l)).ok_or("GitHub sent a redirect without a usable place to go.")?;
            headers = headers_for(&headers, &url, &to);
            url = to;
            continue;
        }
        return match r.status {
            200 if r.body.len() <= max => Ok(r.body),
            200 => Err("GitHub sent a file that is too large, so it was not used.".into()),
            404 => Err("GitHub does not have that release or file.".into()),
            403 | 429 => Err("GitHub is limiting requests right now; try again later.".into()),
            s => Err(format!("GitHub answered {s}.")),
        };
    }
    Err(TOO_MANY.into())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    /// The tag without a leading `v`.
    pub version: String,
    pub notes: String,
    pub assets: Vec<String>,
}

/// The newest published (not draft) release of `repo` (pre-releases count: IYAKKI is in alpha).
pub fn latest(up: &dyn iyakki_proxy::Upstream, repo: &str) -> Result<Release, String> {
    if !valid_repo(repo) {
        return Err("The GitHub address must look like owner/name.".into());
    }
    let body = get(up, &format!("https://api.github.com/repos/{repo}/releases?per_page=10"), MAX_SMALL)?;
    let list: Vec<serde_json::Value> = serde_json::from_slice(&body).map_err(|_| "GitHub's answer was not a release list.".to_string())?;
    for r in list {
        if r["draft"].as_bool() != Some(false) {
            continue;
        }
        let tag = r["tag_name"].as_str().unwrap_or("").to_string();
        let version = tag.trim_start_matches('v').to_string();
        if !valid_tag(&tag) || !cm::valid_version(&version) {
            continue;
        }
        let assets = r["assets"].as_array().map(|a| a.iter().filter_map(|x| x["name"].as_str().map(str::to_string)).collect()).unwrap_or_default();
        return Ok(Release { tag, version, notes: r["body"].as_str().unwrap_or("").chars().filter(|c| !c.is_control() || *c == '\n').take(300).collect(), assets });
    }
    Err("GitHub has no published release there yet.".into())
}

fn asset(up: &dyn iyakki_proxy::Upstream, repo: &str, r: &Release, name: &str, max: usize) -> Result<Vec<u8>, String> {
    get(up, &format!("https://github.com/{repo}/releases/download/{}/{name}", r.tag), max)
}

/// Check `SHA256SUMS` against `SHA256SUMS.sig` and the key; the result maps asset name to SHA-256 as the signed list says.
pub fn verify(up: &dyn iyakki_proxy::Upstream, key: &VerifyingKey, repo: &str, r: &Release) -> Result<BTreeMap<String, String>, String> {
    if !r.assets.iter().any(|a| a == "SHA256SUMS") || !r.assets.iter().any(|a| a == "SHA256SUMS.sig") {
        return Err(NOT_SIGNED.into());
    }
    let sums = asset(up, repo, r, "SHA256SUMS", MAX_SMALL)?;
    let sig = asset(up, repo, r, "SHA256SUMS.sig", 4096)?;
    crate::dlmanifest::verify_signature(key, &sums, &String::from_utf8_lossy(&sig)).map_err(|_| WRONG_KEY.to_string())?;
    let mut out = BTreeMap::new();
    for line in String::from_utf8_lossy(&sums).lines() {
        if let Some((h, n)) = line.split_once("  ") {
            if cm::is_sha(h) {
                out.insert(n.trim().to_string(), h.to_string());
            }
        }
    }
    Ok(out)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub release: Release,
    /// The release carries a component file for this architecture (otherwise it is images only: nothing to apply here).
    pub has_components: bool,
}

fn components_name(version: &str, arch: &str) -> String {
    format!("iyakki-{version}-components-{arch}.json")
}

/// The daily check: the newest release, its signature, and whether it is newer than `running`. Downloads no component.
pub fn check(up: &dyn iyakki_proxy::Upstream, key: &VerifyingKey, repo: &str, running: &str, arch: &str) -> Result<Option<Found>, String> {
    let r = latest(up, repo)?;
    if compare_versions(&r.version, running) != std::cmp::Ordering::Greater {
        return Ok(None);
    }
    verify(up, key, repo, &r)?;
    let has_components = r.assets.contains(&components_name(&r.version, arch));
    Ok(Some(Found { release: r, has_components }))
}

#[derive(Deserialize)]
struct CompFile {
    release: ReleaseLabel,
    components: Vec<cm::Entry>,
}

/// The components of the newest release as the document the plan path takes. `base` is `github:owner/repo`; the result's `id` names the
/// tag (`github:owner/repo@tag`), which [`blob_url`] needs. Every file used is checked against the signed `SHA256SUMS`.
pub fn fetch_doc_with(up: &dyn iyakki_proxy::Upstream, key: &VerifyingKey, base: &str, arch: &str) -> Result<Doc, String> {
    let repo = base.strip_prefix(PREFIX).map(|r| r.split('@').next().unwrap_or(r)).ok_or("This is not a GitHub address.")?;
    let r = latest(up, repo)?;
    let sums = verify(up, key, repo, &r)?;
    let name = components_name(&r.version, arch);
    if !r.assets.contains(&name) {
        return Err(format!("This release has no component update for {arch} (images only), so there is nothing to apply here."));
    }
    let body = asset(up, repo, &r, &name, MAX_SMALL)?;
    let want = sums.get(&name).ok_or_else(|| format!("{name} is not in the signed checksums, so it was not used."))?;
    if &super::components::sha_of_bytes(&body) != want {
        return Err("The component file does not match the signed checksums, so it was not used.".into());
    }
    let f: CompFile = serde_json::from_slice(&body).map_err(|_| "The component file of this release is damaged.".to_string())?;
    f.release.check().map_err(|e| format!("The component file of this release is damaged ({e})."))?;
    let mut entries = f.components;
    for e in &mut entries {
        e.channel = CHANNEL.into();
        cm::check_entry(e).map_err(|x| format!("The component file of this release has a bad entry ({x})."))?;
        if touches_data(&e.install_path) {
            return Err(format!("{} {} would write into your data, so the release was not used. Your data is never part of an update.", e.component, e.version));
        }
        let blobs = std::iter::once(&e.sha256).chain(e.delta.iter().map(|d| &d.sha256));
        for sha in blobs {
            if sums.get(&format!("iyakki-blob-{sha}")) != Some(sha) {
                return Err(format!("{} {} is not in the signed checksums, so the release was not used.", e.component, e.version));
            }
        }
    }
    Ok(Doc { id: format!("{PREFIX}{repo}@{}", r.tag), serial: 0, issued: 0, entries, yanked: vec![], key: String::new(), release: Some(f.release), layers: vec![] })
}

/// One app (or other store item) a release was made with: its name and the version the release lists.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppRef {
    pub name: String,
    pub version: String,
}

/// The most apps a release may list.
const MAX_APPS: usize = 200;

/// The apps a release lists in `iyakki-VERSION-apps.json` (F-UPD-39). The file is only used when the signed `SHA256SUMS` name it and match; a release
/// with no such file lists none. The list names what to look for in the store: the packages themselves still come from the store, signed by their
/// publishers and checked by the store's own update path, so a release can never put an app on the computer that the store would not.
pub fn fetch_apps(up: &dyn iyakki_proxy::Upstream, key: &VerifyingKey, repo: &str) -> Result<Vec<AppRef>, String> {
    let r = latest(up, repo)?;
    let sums = verify(up, key, repo, &r)?;
    let name = format!("iyakki-{}-apps.json", r.version);
    if !r.assets.contains(&name) {
        return Ok(vec![]);
    }
    let body = asset(up, repo, &r, &name, MAX_SMALL)?;
    let want = sums.get(&name).ok_or_else(|| format!("{name} is not in the signed checksums, so it was not used."))?;
    if &super::components::sha_of_bytes(&body) != want {
        return Err("The apps file does not match the signed checksums, so it was not used.".into());
    }
    let v: serde_json::Value = serde_json::from_slice(&body).map_err(|_| "The apps file of this release is damaged.".to_string())?;
    let list = v["apps"].as_array().ok_or("The apps file of this release is damaged.")?;
    if list.len() > MAX_APPS {
        return Err("The apps file of this release lists too many apps, so it was not used.".into());
    }
    let mut out = Vec::new();
    for a in list {
        let (n, ver) = (a["name"].as_str().unwrap_or(""), a["version"].as_str().unwrap_or(""));
        let name_ok = !n.is_empty() && n.len() <= 64 && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !name_ok {
            return Err(format!("The apps file of this release has a bad app name ({}), so it was not used.", n.chars().take(30).collect::<String>()));
        }
        if !cm::valid_version(ver) {
            return Err(format!("The apps file of this release has a bad version for {n}, so it was not used."));
        }
        out.push(AppRef { name: n.to_string(), version: ver.to_string() });
    }
    Ok(out)
}

/// [`fetch_apps`] with the key built into the program. `base` is `github:owner/repo` (or with `@tag`).
pub fn fetch_apps_for(up: &dyn iyakki_proxy::Upstream, base: &str) -> Result<Vec<AppRef>, String> {
    let key = crate::dlmanifest::builtin_key().ok_or("This build has no release key, so GitHub releases are not trusted.")?;
    let repo = base.strip_prefix(PREFIX).map(|r| r.split('@').next().unwrap_or(r)).ok_or("This is not a GitHub address.")?;
    fetch_apps(up, &key, repo)
}

/// [`fetch_doc_with`] with the key built into the program and this computer's architecture.
pub fn fetch_doc(up: &dyn iyakki_proxy::Upstream, base: &str) -> Result<Doc, String> {
    let key = crate::dlmanifest::builtin_key().ok_or("This build has no release key, so GitHub releases are not trusted.")?;
    fetch_doc_with(up, &key, base, std::env::consts::ARCH)
}

// ------------------------------------------------------------------------------------------------ the card words

/// Whether the plan changes a part of the boot partition or the system image (the machine must restart to run it).
pub fn needs_machine_restart(plan: &Plan) -> bool {
    plan.steps.iter().any(|s| s.restart == cm::Restart::Machine)
}

/// What changes, in groups, that data stays, and whether a restart is needed (added to the review card of a GitHub release).
pub fn change_text(plan: &Plan) -> String {
    let names = |pick: &dyn Fn(&str) -> bool| plan.steps.iter().filter(|s| pick(&s.component)).map(|s| format!("{} {}", s.component, s.to)).collect::<Vec<_>>().join(", ");
    let mut lines = vec![];
    let boot = names(&|c| matches!(c, "kernel" | "boot" | "base"));
    if !boot.is_empty() {
        lines.push(format!("Boot and system image: {boot}."));
    }
    let core = names(&|c| matches!(c, "core" | "kernel-layer"));
    if !core.is_empty() {
        lines.push(format!("IYAKKI core and SDK: {core}."));
    }
    lines.push("Your files and data are kept.".into());
    lines.push(if needs_machine_restart(plan) { "The computer needs a restart to run it; you are asked, it never restarts by itself.".to_string() } else { "No restart of the computer is needed; IYAKKI restarts its own services.".to_string() });
    lines.join("\n")
}

// ------------------------------------------------------------------------------------------------ the notice

/// The daily check for one person: nothing when switched off; otherwise ask GitHub, keep the one notice in step and write an audit line.
/// `Err` is one plain sentence (also in the audit log); no notice changes on an error.
pub fn run_check(svc: &crate::services::Services, user: &str, up: &dyn iyakki_proxy::Upstream, key: &VerifyingKey, running: &str) -> Result<Option<Found>, String> {
    let dir = svc.dir();
    let mut s = load(dir);
    if !s.enabled {
        return Ok(None);
    }
    let found = check(up, key, &s.repo, running, std::env::consts::ARCH).inspect_err(|e| audit(dir, "check", &format!("{} failed: {e}", s.repo)))?;
    match &found {
        None => {
            audit(dir, "check", &format!("{} has nothing newer than {running}", s.repo));
            let _ = svc.inbox.remove_keyed(user, KEY);
            if !s.announced.is_empty() {
                s.announced.clear();
                let _ = save(dir, &s);
            }
        }
        Some(f) => {
            audit(dir, "check", &format!("{} has {}", s.repo, f.release.version));
            let fresh = s.announced != f.release.version;
            let body = if f.has_components { "Open System update to see what changes and approve it. Your data is kept." } else { "This release is images only: it cannot be applied here, download it from the release page." };
            let note = format!("{body}{}", if f.release.notes.is_empty() { String::new() } else { format!("\n{}", f.release.notes.lines().next().unwrap_or("")) });
            if svc.inbox.upsert_keyed(user, KEY, crate::inbox::Kind::Info, &format!("IYAKKI {} is available", f.release.version), &note, "store", Some(crate::inbox::Link::new("settings", "tab:updates")), fresh, crate::clock::now_unix()).is_ok() && fresh {
                s.announced = f.release.version.clone();
                let _ = save(dir, &s);
            }
        }
    }
    Ok(found)
}
