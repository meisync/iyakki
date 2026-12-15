//! Updates from GitHub Releases (F-UPD-37) with a fake transport: the latest non-draft release, the signature of SHA256SUMS against the
//! published key, the component asset the existing plan path consumes, the card words, the notice and the settings. No network.

use std::sync::Mutex;

use ed25519_dalek::SigningKey;
use iyakki_proxy::{Upstream, UpstreamResponse};
use sha2::{Digest, Sha256};

use super::compmanifest::Entry;
use super::components::{plan, Installed, PinnedStore};
use super::ghrelease::*;
use super::install::tests::fx;
use crate::pkg::{hex, new_signing_key};

const REPO: &str = "meisync/iyakki";
const ARCH: &str = "x86_64";

fn sha(b: &[u8]) -> String {
    hex(&Sha256::digest(b))
}

fn dl(tag: &str, name: &str) -> String {
    format!("https://github.com/{REPO}/releases/download/{tag}/{name}")
}

#[derive(Default)]
struct FakeGh {
    files: Mutex<Vec<(String, u16, Vec<u8>)>>,
    asked: Mutex<Vec<String>>,
    /// (url, where GitHub sends it): a 302 with a Location header.
    redirects: Mutex<Vec<(String, String)>>,
    /// Every request: url and the header names sent.
    seen: Mutex<Vec<(String, Vec<String>)>>,
}

impl FakeGh {
    fn put(&self, url: &str, body: &[u8]) {
        self.files.lock().unwrap().push((url.to_string(), 200, body.to_vec()));
    }
    fn status(&self, url: &str, s: u16) {
        self.files.lock().unwrap().push((url.to_string(), s, vec![]));
    }
    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
    fn redirect(&self, url: &str, to: &str) {
        self.redirects.lock().unwrap().push((url.to_string(), to.to_string()));
    }
    fn seen(&self) -> Vec<(String, Vec<String>)> {
        self.seen.lock().unwrap().clone()
    }
}

impl Upstream for FakeGh {
    fn request(&self, method: &str, url: &str, headers: &[(String, String)], body: &[u8]) -> Result<UpstreamResponse, String> {
        self.request_full(method, url, headers, body).map(|r| r.0)
    }
    fn request_full(&self, method: &str, url: &str, headers: &[(String, String)], _body: &[u8]) -> Result<(UpstreamResponse, Vec<(String, String)>), String> {
        assert_eq!(method, "GET");
        self.seen.lock().unwrap().push((url.to_string(), headers.iter().map(|(k, _)| k.to_ascii_lowercase()).collect()));
        if let Some((_, to)) = self.redirects.lock().unwrap().iter().find(|(u, _)| u == url) {
            self.asked.lock().unwrap().push(url.to_string());
            return Ok((UpstreamResponse { status: 302, body: vec![] }, vec![("location".to_string(), to.clone())]));
        }
        assert!(headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("user-agent")), "GitHub needs a User-Agent");
        self.asked.lock().unwrap().push(url.to_string());
        let files = self.files.lock().unwrap();
        match files.iter().rev().find(|(u, _, _)| u == url) {
            Some((_, s, b)) => Ok((UpstreamResponse { status: *s, body: b.clone() }, vec![])),
            None => Ok((UpstreamResponse { status: 404, body: vec![] }, vec![])),
        }
    }
}

/// A published release on the fake: `parts` are (component, version, install_path); returns the signing key used.
struct Rel {
    tag: String,
    ver: String,
    key: SigningKey,
    sums: String,
    comps: Vec<u8>,
}

fn entry(component: &str, version: &str, blob: &[u8], path: &str) -> Entry {
    Entry { component: component.into(), version: version.into(), sha256: sha(blob), size: blob.len() as u64, requires: Default::default(), channel: "stable".into(), built_from: String::new(), delta: vec![], install_path: path.into(), added: 0 }
}

/// Publish `tag` with the given component entries (each blob is `component-version` bytes).
fn publish(g: &FakeGh, key: &SigningKey, tag: &str, parts: &[(&str, &str, &str)], drafts_first: bool) -> Rel {
    let ver = tag.trim_start_matches('v').to_string();
    let mut names = vec![];
    let mut sums = String::new();
    let mut entries = vec![];
    for (c, v, path) in parts {
        let blob = format!("{c}-{v}").into_bytes();
        let e = entry(c, v, &blob, path);
        let name = format!("iyakki-blob-{}", e.sha256);
        g.put(&dl(tag, &name), &blob);
        sums.push_str(&format!("{}  {name}\n", e.sha256));
        names.push(name);
        entries.push(e);
    }
    let comps = serde_json::to_vec(&serde_json::json!({"v": 1, "release": {"version": ver, "variant": "pc"}, "components": entries})).unwrap();
    let cname = format!("iyakki-{ver}-components-{ARCH}.json");
    if !parts.is_empty() {
        g.put(&dl(tag, &cname), &comps);
        sums.push_str(&format!("{}  {cname}\n", sha(&comps)));
        names.push(cname);
    }
    g.put(&dl(tag, "SHA256SUMS"), sums.as_bytes());
    g.put(&dl(tag, "SHA256SUMS.sig"), crate::dlmanifest::sign_bytes(key, sums.as_bytes()).as_bytes());
    names.push("SHA256SUMS".into());
    names.push("SHA256SUMS.sig".into());
    let assets: Vec<_> = names.iter().map(|n| serde_json::json!({"name": n})).collect();
    let mut list = vec![];
    if drafts_first {
        list.push(serde_json::json!({"tag_name": "v9.9.9", "draft": true, "prerelease": true, "body": "draft", "assets": []}));
    }
    list.push(serde_json::json!({"tag_name": tag, "draft": false, "prerelease": true, "body": "Sound fixes.", "assets": assets}));
    list.push(serde_json::json!({"tag_name": "v0.0.1", "draft": false, "prerelease": false, "body": "old", "assets": []}));
    g.put(&format!("https://api.github.com/repos/{REPO}/releases?per_page=10"), &serde_json::to_vec(&list).unwrap());
    Rel { tag: tag.into(), ver, key: key.clone(), sums, comps }
}

fn vk(k: &SigningKey) -> ed25519_dalek::VerifyingKey {
    k.verifying_key()
}

#[test]
fn the_latest_release_skips_drafts() {
    let g = FakeGh::default();
    let key = new_signing_key().unwrap();
    publish(&g, &key, "v0.1.0-alpha.16", &[("core", "1108", "")], true);
    let r = latest(&g, REPO).unwrap();
    assert_eq!((r.tag.as_str(), r.version.as_str()), ("v0.1.0-alpha.16", "0.1.0-alpha.16"));
    assert!(r.assets.iter().any(|a| a == "SHA256SUMS.sig"));
    assert_eq!(r.notes, "Sound fixes.");
}

#[test]
fn a_release_list_with_only_drafts_or_an_error_gives_one_plain_sentence() {
    let g = FakeGh::default();
    g.put("https://api.github.com/repos/meisync/iyakki/releases?per_page=10", br#"[{"tag_name":"v1.0.0","draft":true,"assets":[]}]"#);
    assert!(latest(&g, REPO).unwrap_err().contains("no published release"));
    let g = FakeGh::default();
    g.status("https://api.github.com/repos/meisync/iyakki/releases?per_page=10", 403);
    assert!(latest(&g, REPO).unwrap_err().contains("limiting"));
    assert!(latest(&g, "not a repo").unwrap_err().contains("owner/name"));
}

#[test]
fn a_newer_signed_release_is_found_and_nothing_but_the_small_files_is_fetched() {
    let g = FakeGh::default();
    let key = new_signing_key().unwrap();
    publish(&g, &key, "v0.1.0-alpha.16", &[("kernel", "6.12.5", ""), ("core", "1108", "")], false);
    let f = check(&g, &vk(&key), REPO, "0.1.0-alpha.15", ARCH).unwrap().expect("newer");
    assert_eq!(f.release.version, "0.1.0-alpha.16");
    assert!(f.has_components);
    assert!(g.asked().iter().all(|u| !u.contains("iyakki-blob-")), "no blob is downloaded by a check: {:?}", g.asked());
    assert!(check(&g, &vk(&key), REPO, "0.1.0-alpha.16", ARCH).unwrap().is_none(), "same version");
    assert!(check(&g, &vk(&key), REPO, "0.1.0-alpha.17", ARCH).unwrap().is_none(), "older release");
}

#[test]
fn a_release_signed_by_another_key_is_refused_and_nothing_is_downloaded() {
    let g = FakeGh::default();
    let other = new_signing_key().unwrap();
    publish(&g, &other, "v0.1.0-alpha.16", &[("core", "1108", "")], false);
    let published = new_signing_key().unwrap();
    let e = check(&g, &vk(&published), REPO, "0.1.0-alpha.15", ARCH).unwrap_err();
    assert_eq!(e, "This release is not signed with IYAKKI's key, so nothing was downloaded.");
    assert!(g.asked().iter().all(|u| !u.contains("iyakki-blob-") && !u.contains("components")), "{:?}", g.asked());
    let e = fetch_doc_with(&g, &vk(&published), &format!("{PREFIX}{REPO}"), ARCH).unwrap_err();
    assert!(e.contains("not signed with IYAKKI's key"));
}

#[test]
fn a_release_with_no_signature_asset_is_refused() {
    let g = FakeGh::default();
    let key = new_signing_key().unwrap();
    let rel = publish(&g, &key, "v0.1.0-alpha.16", &[("core", "1108", "")], false);
    // rebuild the list without the .sig asset
    let list = serde_json::json!([{"tag_name": rel.tag, "draft": false, "prerelease": true, "body": "", "assets": [{"name": "SHA256SUMS"}]}]);
    g.put(&format!("https://api.github.com/repos/{REPO}/releases?per_page=10"), &serde_json::to_vec(&list).unwrap());
    let e = check(&g, &vk(&key), REPO, "0.1.0-alpha.15", ARCH).unwrap_err();
    assert_eq!(e, "This release is not signed, so it was not used.");
}

#[test]
fn a_component_file_that_the_signed_sums_do_not_list_or_that_differs_is_refused() {
    let key = new_signing_key().unwrap();
    // the components file was swapped after signing
    let g = FakeGh::default();
    let rel = publish(&g, &key, "v0.1.0-alpha.16", &[("core", "1108", "")], false);
    let mut evil = rel.comps.clone();
    evil.push(b' ');
    g.put(&dl(&rel.tag, &format!("iyakki-{}-components-{ARCH}.json", rel.ver)), &evil);
    let e = fetch_doc_with(&g, &vk(&key), &format!("{PREFIX}{REPO}"), ARCH).unwrap_err();
    assert!(e.contains("does not match the signed checksums"), "{e}");
    // a blob that is in the components file but not in the signed sums
    let g = FakeGh::default();
    let rel = publish(&g, &key, "v0.1.0-alpha.16", &[("core", "1108", "")], false);
    let blob_line = rel.sums.lines().find(|l| l.contains("iyakki-blob-")).unwrap().to_string();
    let short: String = rel.sums.lines().filter(|l| *l != blob_line).map(|l| format!("{l}\n")).collect();
    g.put(&dl(&rel.tag, "SHA256SUMS"), short.as_bytes());
    g.put(&dl(&rel.tag, "SHA256SUMS.sig"), crate::dlmanifest::sign_bytes(&rel.key, short.as_bytes()).as_bytes());
    let e = fetch_doc_with(&g, &vk(&key), &format!("{PREFIX}{REPO}"), ARCH).unwrap_err();
    assert!(e.contains("not in the signed checksums"), "{e}");
}

#[test]
fn a_release_without_a_component_file_is_announced_but_has_nothing_to_apply() {
    let g = FakeGh::default();
    let key = new_signing_key().unwrap();
    publish(&g, &key, "v0.1.0-alpha.16", &[], false);
    let f = check(&g, &vk(&key), REPO, "0.1.0-alpha.15", ARCH).unwrap().expect("newer");
    assert!(!f.has_components);
    let e = fetch_doc_with(&g, &vk(&key), &format!("{PREFIX}{REPO}"), ARCH).unwrap_err();
    assert!(e.contains("no component update for x86_64"), "{e}");
}

fn installed() -> Installed {
    let mut i = Installed::default();
    i.versions.insert("kernel".into(), "6.10.2".into());
    i.versions.insert("core".into(), "1107".into());
    i
}

#[test]
fn the_release_becomes_a_plan_the_existing_path_takes_and_the_blob_comes_from_the_release() {
    let g = FakeGh::default();
    let key = new_signing_key().unwrap();
    let rel = publish(&g, &key, "v0.1.0-alpha.16", &[("kernel", "6.12.5", ""), ("core", "1108", "")], false);
    let doc = fetch_doc_with(&g, &vk(&key), &format!("{PREFIX}{REPO}"), ARCH).unwrap();
    assert_eq!(doc.id, format!("github:{REPO}@{}", rel.tag));
    assert_eq!(doc.release.as_ref().unwrap().version, "0.1.0-alpha.16");
    let store = PinnedStore { name: "GitHub releases".into(), base: format!("{PREFIX}{REPO}"), pin: String::new() };
    assert_eq!(effective_channel(&store, "beta"), CHANNEL);
    let other = PinnedStore { name: "Lab".into(), base: "http://10.0.0.5".into(), pin: "x".into() };
    assert_eq!(effective_channel(&other, "beta"), "beta");
    let p = plan(&doc, &store.name, CHANNEL, &installed(), None).unwrap();
    assert_eq!(p.steps.len(), 2);
    let sha_k = doc.entries.iter().find(|e| e.component == "kernel").unwrap().sha256.clone();
    assert_eq!(blob_url(&doc.id, &sha_k).unwrap(), dl(&rel.tag, &format!("iyakki-blob-{sha_k}")));
    assert!(blob_url("http://10.0.0.5", &sha_k).is_none());
    assert!(blob_url(&doc.id, "../../x").is_none(), "only a sha names a blob");
}

#[test]
fn the_card_says_what_changes_that_data_is_kept_and_asks_for_a_restart_only_for_boot_parts() {
    let g = FakeGh::default();
    let key = new_signing_key().unwrap();
    publish(&g, &key, "v0.1.0-alpha.16", &[("kernel", "6.12.5", ""), ("core", "1108", "")], false);
    let doc = fetch_doc_with(&g, &vk(&key), &format!("{PREFIX}{REPO}"), ARCH).unwrap();
    let both = plan(&doc, "GitHub releases", CHANNEL, &installed(), None).unwrap();
    assert!(needs_machine_restart(&both));
    let t = change_text(&both);
    assert!(t.contains("Boot and system image: kernel"), "{t}");
    assert!(t.contains("IYAKKI core and SDK: core"), "{t}");
    assert!(t.contains("Your files and data are kept"), "{t}");
    assert!(t.contains("restart") && t.contains("you are asked"), "{t}");
    // only the core: no machine restart
    let g = FakeGh::default();
    publish(&g, &key, "v0.1.0-alpha.16", &[("core", "1108", "")], false);
    let doc = fetch_doc_with(&g, &vk(&key), &format!("{PREFIX}{REPO}"), ARCH).unwrap();
    let core = plan(&doc, "GitHub releases", CHANNEL, &installed(), None).unwrap();
    assert!(!needs_machine_restart(&core));
    let t = change_text(&core);
    assert!(t.contains("No restart of the computer is needed"), "{t}");
    assert!(!t.contains("Boot and system image"), "{t}");
}

#[test]
fn settings_are_off_by_default_keep_the_default_repo_and_refuse_odd_addresses() {
    let f = fx("ghset");
    let s = load(f.svc.dir());
    assert!(!s.enabled);
    assert_eq!(s.repo, "meisync/iyakki");
    assert!(valid_repo("acme/iyakki-fork") && !valid_repo("acme") && !valid_repo("a/b/c") && !valid_repo("a b/c") && !valid_repo("../x"));
    let s = set(f.svc.dir(), Some(true), Some("acme/iyakki-fork")).unwrap();
    assert!(s.enabled && s.repo == "acme/iyakki-fork");
    assert_eq!(load(f.svc.dir()), s);
    assert!(set(f.svc.dir(), None, Some("nonsense")).unwrap_err().contains("owner/name"));
    assert_eq!(load(f.svc.dir()), s, "a refused change keeps the old value");
    assert!(std::fs::read_to_string(f.svc.dir().join("github-update.log")).unwrap().contains("settings"), "every change leaves an audit line");
}

#[test]
fn the_check_posts_one_notice_that_opens_system_update_and_removes_it_when_caught_up() {
    let f = fx("ghnotice");
    let g = FakeGh::default();
    let key = new_signing_key().unwrap();
    publish(&g, &key, "v0.1.0-alpha.16", &[("core", "1108", "")], false);
    // off: nothing is asked
    assert!(run_check(&f.svc, "alice", &g, &vk(&key), "0.1.0-alpha.15").unwrap().is_none());
    assert!(g.asked().is_empty(), "a switched-off source asks nobody");
    set(f.svc.dir(), Some(true), None).unwrap();
    let found = run_check(&f.svc, "alice", &g, &vk(&key), "0.1.0-alpha.15").unwrap().expect("newer");
    assert_eq!(found.release.version, "0.1.0-alpha.16");
    let notes = f.svc.inbox.list("alice");
    let n = notes.iter().find(|n| n.group == format!("keyed:{KEY}")).expect("one notice");
    assert_eq!(n.title, "IYAKKI 0.1.0-alpha.16 is available");
    let l = n.link.as_ref().unwrap();
    assert_eq!((l.app.as_str(), l.id.as_str()), ("settings", "tab:updates"));
    // a second check does not add another or mark it unread again
    run_check(&f.svc, "alice", &g, &vk(&key), "0.1.0-alpha.15").unwrap();
    assert_eq!(f.svc.inbox.list("alice").iter().filter(|n| n.group == format!("keyed:{KEY}")).count(), 1);
    // caught up: removed
    assert!(run_check(&f.svc, "alice", &g, &vk(&key), "0.1.0-alpha.16").unwrap().is_none());
    assert!(f.svc.inbox.list("alice").iter().all(|n| n.group != format!("keyed:{KEY}")));
}

#[test]
fn a_failed_check_is_one_sentence_an_audit_line_and_no_notice() {
    let f = fx("ghfail");
    let g = FakeGh::default();
    let key = new_signing_key().unwrap();
    publish(&g, &new_signing_key().unwrap(), "v0.1.0-alpha.16", &[("core", "1108", "")], false);
    set(f.svc.dir(), Some(true), None).unwrap();
    let e = run_check(&f.svc, "alice", &g, &vk(&key), "0.1.0-alpha.15").unwrap_err();
    assert!(e.contains("not signed with IYAKKI's key") && !e.contains('\n'));
    assert!(f.svc.inbox.list("alice").iter().all(|n| n.group != format!("keyed:{KEY}")));
    let log = std::fs::read_to_string(f.svc.dir().join("github-update.log")).unwrap();
    assert!(log.contains("check") && log.contains("not signed"), "{log}");
}

// ------------------------------------------------------------------------------------------------ F-UPD-38/39: redirects and the data volume

/// A streamer over the same fake: a redirect answers 302 with Location, a file answers 200, and every request keeps its header names.
struct FakeStream<'a> {
    gh: &'a FakeGh,
}

impl iyakki_proxy::Streamer for FakeStream<'_> {
    fn open(&self, url: &str, headers: &[(String, String)]) -> Result<iyakki_proxy::StreamHead, String> {
        self.gh.seen.lock().unwrap().push((url.to_string(), headers.iter().map(|(k, _)| k.to_ascii_lowercase()).collect()));
        if let Some((_, to)) = self.gh.redirects.lock().unwrap().iter().find(|(u, _)| u == url) {
            return Ok(iyakki_proxy::StreamHead { status: 302, headers: vec![("location".into(), to.clone())], body: Box::new(std::io::empty()) });
        }
        let files = self.gh.files.lock().unwrap();
        match files.iter().rev().find(|(u, _, _)| u == url) {
            Some((_, s, b)) => Ok(iyakki_proxy::StreamHead { status: *s, headers: vec![], body: Box::new(std::io::Cursor::new(b.clone())) }),
            None => Ok(iyakki_proxy::StreamHead { status: 404, headers: vec![], body: Box::new(std::io::empty()) }),
        }
    }
}

const CDN: &str = "https://release-assets.githubusercontent.com/github-production-release-asset/1/abc";

#[test]
fn a_small_release_file_follows_githubs_redirect_to_its_download_host() {
    let g = FakeGh::default();
    let key = new_signing_key().unwrap();
    let rel = publish(&g, &key, "v0.1.0-alpha.16", &[("core", "1108", "")], false);
    // GitHub does not serve release assets itself: the asset address answers 302 to another host that holds the bytes
    let sums_url = dl(&rel.tag, "SHA256SUMS");
    g.put(CDN, rel.sums.as_bytes());
    g.redirect(&sums_url, CDN);
    let found = check(&g, &vk(&key), REPO, "0.1.0-alpha.15", ARCH).unwrap();
    assert!(found.is_some(), "the redirect was followed");
    assert!(g.seen().iter().any(|(u, _)| u == CDN), "{:?}", g.seen());
    assert!(g.seen().iter().all(|(_, h)| !h.iter().any(|n| n == "authorization")), "no credential goes anywhere");
}

#[test]
fn a_redirect_to_a_host_that_is_not_githubs_is_refused_with_one_sentence() {
    let key = new_signing_key().unwrap();
    let g = FakeGh::default();
    let rel = publish(&g, &key, "v0.1.0-alpha.16", &[("core", "1108", "")], false);
    g.redirect(&dl(&rel.tag, "SHA256SUMS"), "https://evil.example.org/SHA256SUMS");
    g.put("https://evil.example.org/SHA256SUMS", rel.sums.as_bytes());
    let e = check(&g, &vk(&key), REPO, "0.1.0-alpha.15", ARCH).unwrap_err();
    assert!(e.contains("not one of GitHub's") && !e.contains('\n'), "{e}");
    assert!(!g.seen().iter().any(|(u, _)| u.contains("evil.example.org")), "the other host was never asked");
    // an http redirect and a loop are refused too
    let g = FakeGh::default();
    let rel = publish(&g, &key, "v0.1.0-alpha.16", &[("core", "1108", "")], false);
    g.redirect(&dl(&rel.tag, "SHA256SUMS"), "http://github.com/x");
    assert!(check(&g, &vk(&key), REPO, "0.1.0-alpha.15", ARCH).is_err());
    let g = FakeGh::default();
    let rel = publish(&g, &key, "v0.1.0-alpha.16", &[("core", "1108", "")], false);
    g.redirect(&dl(&rel.tag, "SHA256SUMS"), &dl(&rel.tag, "SHA256SUMS"));
    assert!(check(&g, &vk(&key), REPO, "0.1.0-alpha.15", ARCH).unwrap_err().contains("too many redirects"));
}

#[test]
fn the_download_follows_the_redirect_and_the_authorization_header_stays_on_the_first_host() {
    let g = FakeGh::default();
    let url = format!("https://github.com/{REPO}/releases/download/v1/iyakki-blob-aa");
    g.redirect(&url, CDN);
    g.put(CDN, b"bytes");
    let st = FakeStream { gh: &g };
    let headers = vec![("Authorization".to_string(), "Bearer t".to_string()), ("Range".to_string(), "bytes=0-".to_string())];
    let mut head = open_following(&st, &url, &headers).unwrap();
    let mut got = String::new();
    std::io::Read::read_to_string(&mut head.body, &mut got).unwrap();
    assert_eq!((head.status, got.as_str()), (200, "bytes"));
    let seen = g.seen();
    assert_eq!(seen.len(), 2);
    assert!(seen[0].1.contains(&"authorization".to_string()), "the first host (github.com) gets what the caller sent");
    assert!(!seen[1].1.contains(&"authorization".to_string()), "the other host never gets the Authorization header: {:?}", seen[1]);
    assert!(seen[1].1.contains(&"range".to_string()), "the range still goes, so a resume works");
    // a relative redirect stays on the same host, so it keeps the header
    let g = FakeGh::default();
    g.redirect(&url, "/other/path");
    g.put("https://github.com/other/path", b"x");
    let st = FakeStream { gh: &g };
    open_following(&st, &url, &headers).unwrap();
    assert!(g.seen()[1].1.contains(&"authorization".to_string()));
    // to a foreign host: refused before it is asked
    let g = FakeGh::default();
    g.redirect(&url, "https://evil.example.org/x");
    let st = FakeStream { gh: &g };
    assert!(open_following(&st, &url, &headers).is_err());
    assert_eq!(g.seen().len(), 1, "the foreign host was never opened");
}

#[test]
fn a_release_blob_downloads_through_the_redirect_and_is_checked_against_its_hash() {
    let g = FakeGh::default();
    let blob = b"kernel bytes".to_vec();
    let sha_b = sha(&blob);
    let base = format!("{PREFIX}{REPO}@v0.1.0-alpha.16");
    let url = blob_url(&base, &sha_b).unwrap();
    g.redirect(&url, CDN);
    g.put(CDN, &blob);
    let st = FakeStream { gh: &g };
    let dir = std::env::temp_dir().join(format!("ghblob-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let p = super::components::download_blob(&st, &base, &sha_b, blob.len() as u64, &dir, 0, &mut |_, _| {}, &|| false).unwrap();
    assert_eq!(std::fs::read(&p).unwrap(), blob);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_release_that_names_a_place_in_the_data_volume_is_refused_and_no_step_touches_it() {
    let key = new_signing_key().unwrap();
    // an entry that would write into the person's data (the data folder, or a folder of a home)
    for bad in ["/var/lib/iyakki/vault/x", "/var/lib/iyakki", "/home/alice/x", "/mnt/data/x", "/data/x"] {
        let g = FakeGh::default();
        publish(&g, &key, "v0.1.0-alpha.16", &[("core", "1108", bad)], false);
        let e = fetch_doc_with(&g, &vk(&key), &format!("{PREFIX}{REPO}"), ARCH).unwrap_err();
        assert!(e.contains("your data"), "{bad}: {e}");
    }
    // a normal release: every step goes to the boot partition or to the program's own place
    let g = FakeGh::default();
    publish(&g, &key, "v0.1.0-alpha.16", &[("kernel", "6.12.5", ""), ("boot", "1108", ""), ("base", "1108", ""), ("core", "1108", "")], false);
    let doc = fetch_doc_with(&g, &vk(&key), &format!("{PREFIX}{REPO}"), ARCH).unwrap();
    let p = plan(&doc, "GitHub releases", CHANNEL, &installed(), None).unwrap();
    assert!(!p.steps.is_empty());
    for s in &p.steps {
        assert!(!touches_data(&s.install_path), "{} goes to {:?}", s.component, s.install_path);
        assert!(s.install_path.starts_with("boot/") || s.install_path == "/usr/bin/iyakki", "{} goes to {:?}", s.component, s.install_path);
    }
    assert!(touches_data("/var/lib/iyakki/x") && !touches_data("boot/bzImage") && !touches_data("/var/lib/iyakkix"));
}

// ---- the apps a release lists (F-UPD-37, F-UPD-39) ------------------------------------------------------------------------

/// Add an apps file to a release already published on the fake: it joins the signed sums, the sums are signed again and the release lists the new asset.
fn add_apps(g: &FakeGh, key: &SigningKey, rel: &Rel, body: &[u8], swap_after_signing: Option<&[u8]>) {
    let name = format!("iyakki-{}-apps.json", rel.ver);
    let sums = format!("{}{}  {name}\n", rel.sums, sha(body));
    g.put(&dl(&rel.tag, "SHA256SUMS"), sums.as_bytes());
    g.put(&dl(&rel.tag, "SHA256SUMS.sig"), crate::dlmanifest::sign_bytes(key, sums.as_bytes()).as_bytes());
    g.put(&dl(&rel.tag, &name), swap_after_signing.unwrap_or(body));
    let mut names: Vec<String> = sums.lines().filter_map(|l| l.split_once("  ").map(|x| x.1.to_string())).collect();
    names.push("SHA256SUMS".into());
    names.push("SHA256SUMS.sig".into());
    let assets: Vec<_> = names.iter().map(|n| serde_json::json!({"name": n})).collect();
    let list = vec![serde_json::json!({"tag_name": rel.tag, "draft": false, "prerelease": true, "body": "Sound fixes.", "assets": assets})];
    g.put(&format!("https://api.github.com/repos/{REPO}/releases?per_page=10"), &serde_json::to_vec(&list).unwrap());
}

fn apps_body(ver: &str, apps: &[(&str, &str)]) -> Vec<u8> {
    let a: Vec<_> = apps.iter().map(|(n, v)| serde_json::json!({"kind": "app", "name": n, "version": v})).collect();
    serde_json::to_vec(&serde_json::json!({"v": 1, "release": {"version": ver, "variant": "pc"}, "apps": a})).unwrap()
}

#[test]
fn the_apps_a_release_lists_are_read_after_the_signed_sums_vouch_for_the_file() {
    let g = FakeGh::default();
    let key = new_signing_key().unwrap();
    let rel = publish(&g, &key, "v0.1.0-alpha.17", &[("core", "1109", "")], false);
    add_apps(&g, &key, &rel, &apps_body(&rel.ver, &[("calendar", "1.2.0"), ("radio", "0.9.1")]), None);
    let apps = fetch_apps(&g, &vk(&key), REPO).unwrap();
    assert_eq!(apps.iter().map(|a| (a.name.as_str(), a.version.as_str())).collect::<Vec<_>>(), vec![("calendar", "1.2.0"), ("radio", "0.9.1")]);
}

#[test]
fn a_release_with_no_apps_file_lists_no_apps_and_a_swapped_or_odd_file_is_refused() {
    let g = FakeGh::default();
    let key = new_signing_key().unwrap();
    let rel = publish(&g, &key, "v0.1.0-alpha.17", &[("core", "1109", "")], false);
    assert!(fetch_apps(&g, &vk(&key), REPO).unwrap().is_empty());
    // the file differs from what the signed sums name
    add_apps(&g, &key, &rel, &apps_body(&rel.ver, &[("calendar", "1.2.0")]), Some(&apps_body(&rel.ver, &[("evil", "9.9.9")])));
    assert!(fetch_apps(&g, &vk(&key), REPO).unwrap_err().contains("does not match the signed checksums"));
    // a name that is not an app name (a path) is refused
    add_apps(&g, &key, &rel, &apps_body(&rel.ver, &[("../core", "1.0.0")]), None);
    assert!(fetch_apps(&g, &vk(&key), REPO).unwrap_err().contains("bad app name"));
    // another key signed the sums: nothing is read
    let other = new_signing_key().unwrap();
    assert!(fetch_apps(&g, &vk(&other), REPO).is_err());
}
