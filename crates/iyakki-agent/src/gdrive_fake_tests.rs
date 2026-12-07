//! A FAKE Google for the tests of the Drive connector (F-SDK-9910): one small HTTP server on the loopback address that speaks the parts of Google's OAuth and Drive v3 REST API
//! the connector uses: the token endpoint (code exchange with the PKCE check, refresh, revoke), `about`, `files.list` with paging, `files.get`, media download, `files.export`,
//! multipart and resumable upload (308 with a `Range`, a resume after a forced 503), update (trash, rename, move), copy and `permissions.create`. It also makes the failures a real
//! Google makes: an expired access token (401), a rate limit (403 with a reason), a full drive, a missing file and a 5xx in the middle of an upload. NOTHING here contacts Google; it is
//! what the Drive tests run against, so a run on this fake proves the connector's side of the protocol as written from the documentation, NOT that Google behaves the same (the owner's
//! real run does that). Test helpers only: the file name ends in `_tests.rs`.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

pub const CLIENT_ID: &str = "fake-client-id.apps.example";
pub const CLIENT_SECRET: &str = "fake-client-secret-0123456789";
pub const FOLDER: &str = "application/vnd.google-apps.folder";
pub const DOC: &str = "application/vnd.google-apps.document";

#[derive(Clone, Debug)]
pub struct FFile {
    pub id: String,
    pub name: String,
    pub parent: String,
    pub mime: String,
    pub bytes: Vec<u8>,
    pub trashed: bool,
    pub modified: String,
}

pub struct Upload {
    pub file_id: String,
    pub name: String,
    pub parent: String,
    pub replace: bool,
    pub total: u64,
    pub got: Vec<u8>,
}

#[derive(Default)]
pub struct Fake {
    pub files: Vec<FFile>,
    next: u32,
    /// Codes handed out by the consent page of the test: code -> (challenge, redirect).
    pub codes: BTreeMap<String, (String, String)>,
    pub access: Vec<String>,
    pub refresh: Vec<String>,
    pub revoked: Vec<String>,
    pub uploads: BTreeMap<String, Upload>,
    /// Request lines in order ("GET /drive/v3/files"), without the query's secrets.
    pub log: Vec<String>,
    /// Every Authorization header value seen (only the fake keeps them).
    pub bearer_seen: Vec<String>,
    /// Fail injection.
    pub expire_access_once: bool,
    pub rate_limit: u32,
    pub fail_put_with_503: u32,
    pub quota_full: bool,
    pub token_calls: u32,
    pub expires_in: u64,
    pub permissions: Vec<(String, String)>,
    pub scope_seen: Vec<String>,
    /// The size Google reports for every file: a wrong md5 can be made by `corrupt_md5`.
    pub corrupt_md5: bool,
    pub page_size_seen: Vec<String>,
    /// F-SDK-9910b, the service account side: the PKCS#1 public key of the throwaway key, the email, the time this fake's clock shows, the scopes asked for and every assertion seen.
    pub sa_pub: Option<Vec<u8>>,
    pub sa_email: String,
    pub server_now: u64,
    pub sa_scopes: Vec<String>,
    pub sa_assertions: Vec<String>,
    /// "drive api off": every Drive call answers 403 accessNotConfigured.
    pub drive_off: bool,
    /// The sign-in of this key is refused with a bad signature (a deleted key).
    pub sa_key_deleted: bool,
    /// access token -> scope
    pub token_scope: BTreeMap<String, String>,
    /// F-SDK-9978: shared drives (id, name). Their files have the drive id as their parent. With `all_drives_required` a files call that does not say
    /// `supportsAllDrives=true` is answered 404 as Google does for an item of a shared drive, and a list that does not say `includeItemsFromAllDrives=true` and
    /// `corpora=allDrives` finds nothing in one.
    pub shared_drives: Vec<(String, String)>,
    pub all_drives_required: bool,
    /// Files calls that carried `supportsAllDrives=true`, and those that did not.
    pub flagged: u32,
    pub unflagged: Vec<String>,
    /// F-SDK-9950a: the parents a PATCH asked to add and to remove, per call, and the strict rule of Google that a call may not add the parent the file already has.
    pub parent_calls: Vec<(String, String)>,
    /// F-SDK-9950b: every ranged read seen (first byte, last byte); a read with a `Range` header is answered 206 with a `Content-Range`, a read without one in full.
    pub ranges: Vec<(u64, u64)>,
    /// The most bytes one answer of a media read carried.
    pub widest_body: usize,
}

impl Fake {
    pub fn add_file(&mut self, parent: &str, name: &str, mime: &str, bytes: &[u8]) -> String {
        self.next += 1;
        let id = format!("f{}", self.next);
        self.files.push(FFile { id: id.clone(), name: name.into(), parent: parent.into(), mime: mime.into(), bytes: bytes.to_vec(), trashed: false, modified: "2026-12-01T10:00:00.000Z".into() });
        id
    }
    pub fn find(&self, name: &str) -> Option<&FFile> {
        self.files.iter().find(|f| f.name == name && !f.trashed)
    }
}

pub struct FakeGoogle {
    pub base: String,
    pub state: Arc<Mutex<Fake>>,
}

impl FakeGoogle {
    pub fn start() -> FakeGoogle {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
        let state = Arc::new(Mutex::new(Fake { expires_in: 3600, ..Default::default() }));
        let (st, b2) = (state.clone(), base.clone());
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let (st, base) = (st.clone(), b2.clone());
                std::thread::spawn(move || serve(s, &st, &base));
            }
        });
        FakeGoogle { base, state }
    }
    pub fn with<R>(&self, f: impl FnOnce(&mut Fake) -> R) -> R {
        f(&mut self.state.lock().unwrap())
    }
    /// The consent page of the test: what Google does after the person says yes. Returns the code the redirect carries.
    pub fn consent(&self, auth_url: &str) -> (String, String) {
        let q = auth_url.split_once('?').unwrap().1;
        let get = |k: &str| q.split('&').filter_map(|kv| kv.split_once('=')).find(|(a, _)| *a == k).map(|(_, v)| pct_decode(v)).unwrap_or_default();
        let (challenge, redirect, state, scope) = (get("code_challenge"), get("redirect_uri"), get("state"), get("scope"));
        assert_eq!(get("code_challenge_method"), "S256");
        assert_eq!(get("response_type"), "code");
        assert_eq!(get("client_id"), CLIENT_ID);
        let mut s = self.state.lock().unwrap();
        s.scope_seen.push(scope);
        let code = format!("code-{}", s.codes.len() + 1);
        s.codes.insert(code.clone(), (challenge, redirect.clone()));
        (format!("{redirect}?code={code}&state={state}"), code)
    }
}

pub fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() + 0 && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit() {
            out.push(u8::from_str_radix(&s[i + 1..i + 3], 16).unwrap());
            i += 3;
        } else if b[i] == b'+' {
            out.push(b' ');
            i += 1;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_of(target: &str) -> (String, BTreeMap<String, String>) {
    let (path, q) = target.split_once('?').unwrap_or((target, ""));
    (path.to_string(), form_of(q))
}

fn form_of(q: &str) -> BTreeMap<String, String> {
    q.split('&').filter(|s| !s.is_empty()).map(|kv| kv.split_once('=').unwrap_or((kv, ""))).map(|(k, v)| (pct_decode(k), pct_decode(v))).collect()
}

struct Req {
    method: String,
    path: String,
    query: BTreeMap<String, String>,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Req {
    fn h(&self, k: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str())
    }
}

struct Resp {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

fn j(status: u16, v: Value) -> Resp {
    Resp { status, headers: vec![("Content-Type".into(), "application/json".into())], body: v.to_string().into_bytes() }
}

fn err(status: u16, reason: &str, message: &str) -> Resp {
    j(status, json!({"error": {"code": status, "message": message, "errors": [{"reason": reason, "message": message}]}}))
}

fn serve(mut s: TcpStream, st: &Mutex<Fake>, base: &str) {
    let _ = s.set_read_timeout(Some(Duration::from_secs(10)));
    let mut buf = Vec::new();
    let mut chunk = [0u8; 16384];
    let head_end = loop {
        match s.read(&mut chunk) {
            Ok(0) | Err(_) => return,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
        if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break p + 4;
        }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).into_owned();
    let mut lines = head.lines();
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, target) = (first.next().unwrap_or("").to_string(), first.next().unwrap_or("").to_string());
    let headers: Vec<(String, String)> = lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect();
    let len = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.parse::<usize>().ok()).unwrap_or(0);
    while buf.len() < head_end + len {
        match s.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
    let (path, query) = query_of(&target);
    let req = Req { method, path, query, headers, body: buf[head_end..buf.len().min(head_end + len)].to_vec() };
    let r = {
        let mut f = st.lock().unwrap();
        route(&mut f, &req, base)
    };
    let mut out = format!("HTTP/1.1 {} X\r\nContent-Length: {}\r\nConnection: close\r\n", r.status, r.body.len());
    for (k, v) in &r.headers {
        out.push_str(&format!("{k}: {v}\r\n"));
    }
    out.push_str("\r\n");
    let _ = s.write_all(out.as_bytes());
    let _ = s.write_all(&r.body);
}

fn meta(f: &FFile, fields: &str) -> Value {
    let mut m = json!({"id": f.id, "name": f.name, "mimeType": f.mime});
    if f.mime != FOLDER && !f.mime.starts_with("application/vnd.google-apps.") {
        m["size"] = json!(f.bytes.len().to_string());
        let sum = iyakki_devtools_engine::hashes::hex(&iyakki_devtools_engine::hashes::md5(&f.bytes));
        m["md5Checksum"] = json!(sum);
    }
    m["modifiedTime"] = json!(f.modified);
    // what is shared with a service account has no parent in its view, as at Google
    if f.parent != "sharedWithMe" {
        m["parents"] = json!([f.parent]);
    }
    let _ = fields;
    m
}

fn route(f: &mut Fake, r: &Req, base: &str) -> Resp {
    f.log.push(format!("{} {}", r.method, r.path));
    let form = form_of(&String::from_utf8_lossy(&r.body));
    if r.path == "/token" && r.method == "POST" && form.get("grant_type").map(String::as_str) == Some("urn:ietf:params:oauth:grant-type:jwt-bearer") {
        return sa_token(f, &form);
    }
    if r.path == "/token" && r.method == "POST" {
        f.token_calls += 1;
        if form.get("client_id").map(String::as_str) != Some(CLIENT_ID) || form.get("client_secret").map(String::as_str) != Some(CLIENT_SECRET) {
            return j(401, json!({"error": "invalid_client"}));
        }
        match form.get("grant_type").map(String::as_str) {
            Some("authorization_code") => {
                let code = form.get("code").cloned().unwrap_or_default();
                let Some((challenge, redirect)) = f.codes.remove(&code) else { return j(400, json!({"error": "invalid_grant"})) };
                let verifier = form.get("code_verifier").cloned().unwrap_or_default();
                let got = crate::gdrive_oauth::pkce_challenge(&verifier);
                if got != challenge || form.get("redirect_uri") != Some(&redirect) {
                    return j(400, json!({"error": "invalid_grant", "error_description": "Bad Request"}));
                }
                let (at, rt) = (format!("at-{}", f.access.len() + 1), format!("rt-{}", f.refresh.len() + 1));
                f.access.push(at.clone());
                f.refresh.push(rt.clone());
                return j(200, json!({"access_token": at, "expires_in": f.expires_in, "refresh_token": rt, "scope": "x", "token_type": "Bearer"}));
            }
            Some("refresh_token") => {
                let rt = form.get("refresh_token").cloned().unwrap_or_default();
                if !f.refresh.contains(&rt) || f.revoked.contains(&rt) {
                    return j(400, json!({"error": "invalid_grant"}));
                }
                let at = format!("at-{}", f.access.len() + 1);
                f.access.push(at.clone());
                return j(200, json!({"access_token": at, "expires_in": f.expires_in, "scope": "x", "token_type": "Bearer"}));
            }
            _ => return j(400, json!({"error": "unsupported_grant_type"})),
        }
    }
    if r.path == "/revoke" && r.method == "POST" {
        let t = form.get("token").cloned().unwrap_or_default();
        f.revoked.push(t);
        return j(200, json!({}));
    }
    // the session URI of a resumable upload carries its own id, no bearer needed (as at Google)
    if let Some(sid) = r.path.strip_prefix("/upload/session/") {
        return put_session(f, r, sid);
    }
    // from here on a bearer token is needed
    let bearer = r.h("authorization").unwrap_or("").to_string();
    f.bearer_seen.push(bearer.clone());
    let tok = bearer.strip_prefix("Bearer ").unwrap_or("");
    if f.expire_access_once {
        f.expire_access_once = false;
        f.access.retain(|a| a != tok);
    }
    if !f.access.iter().any(|a| a == tok) {
        return err(401, "authError", "Invalid Credentials");
    }
    if f.drive_off {
        return err(403, "accessNotConfigured", "Google Drive API has not been used in project 123456 before or it is disabled. Enable it by visiting https://console.developers.google.com then retry.");
    }
    if f.rate_limit > 0 {
        f.rate_limit -= 1;
        return err(403, "rateLimitExceeded", "Rate Limit Exceeded");
    }
    let p = r.path.as_str();
    if p == "/drive/v3/drives" && r.method == "GET" {
        let v: Vec<Value> = f.shared_drives.iter().map(|(id, name)| json!({"id": id, "name": name})).collect();
        return j(200, json!({"drives": v}));
    }
    if p.starts_with("/drive/v3/files") || p.starts_with("/upload/drive/v3/files") {
        if r.query.get("supportsAllDrives").map(String::as_str) == Some("true") {
            f.flagged += 1;
        } else {
            f.unflagged.push(format!("{} {}", r.method, r.path));
            if f.all_drives_required {
                return err(404, "notFound", "File not found: it is in a shared drive and the call did not say supportsAllDrives.");
            }
        }
    }
    if p == "/drive/v3/about" {
        return j(200, json!({"user": {"displayName": "Test Person", "emailAddress": "test.person@example.invalid"}, "storageQuota": {"limit": "16106127360", "usage": "3221225472"}}));
    }
    if p == "/drive/v3/files" && r.method == "GET" {
        return list(f, r);
    }
    if p == "/drive/v3/files" && r.method == "POST" {
        let m: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
        let (name, mime) = (m["name"].as_str().unwrap_or("").to_string(), m["mimeType"].as_str().unwrap_or("").to_string());
        let parent = m["parents"][0].as_str().unwrap_or("root").to_string();
        let id = f.add_file(&parent, &name, &mime, b"");
        return j(200, meta(f.files.iter().find(|x| x.id == id).unwrap(), ""));
    }
    if p == "/drive/v3/files/root" && r.method == "GET" {
        return j(200, json!({"id": "root"}));
    }
    if let Some(rest) = p.strip_prefix("/drive/v3/files/") {
        let (id, tail) = rest.split_once('/').unwrap_or((rest, ""));
        let Some(i) = f.files.iter().position(|x| x.id == id) else { return err(404, "notFound", "File not found") };
        match (r.method.as_str(), tail) {
            ("GET", "export") => {
                if f.files[i].mime != DOC {
                    return err(403, "fileNotExportable", "Export only supports Docs Editors files.");
                }
                let want = r.query.get("mimeType").cloned().unwrap_or_default();
                let mut b = format!("EXPORT[{want}]:").into_bytes();
                b.extend_from_slice(&f.files[i].bytes);
                return Resp { status: 200, headers: vec![("Content-Type".into(), want)], body: b };
            }
            ("GET", "") if r.query.get("alt").map(String::as_str) == Some("media") => {
                if f.files[i].mime == DOC {
                    return err(403, "fileNotDownloadable", "Only files with binary content can be downloaded. Use Export with Docs Editors files.");
                }
                let all = f.files[i].bytes.clone();
                if let Some(spec) = r.h("range").and_then(|v| v.strip_prefix("bytes=")) {
                    let (a, b) = spec.split_once('-').unwrap_or(("0", ""));
                    let a: usize = a.parse().unwrap_or(0);
                    if a >= all.len() {
                        return err(416, "requestedRangeNotSatisfiable", "Requested range not satisfiable");
                    }
                    let b = b.parse::<usize>().ok().map_or(all.len() - 1, |b| b.min(all.len() - 1));
                    f.ranges.push((a as u64, b as u64));
                    f.widest_body = f.widest_body.max(b - a + 1);
                    return Resp { status: 206, headers: vec![("Content-Type".into(), "application/octet-stream".into()), ("Content-Range".into(), format!("bytes {a}-{b}/{}", all.len()))], body: all[a..=b].to_vec() };
                }
                f.widest_body = f.widest_body.max(all.len());
                return Resp { status: 200, headers: vec![("Content-Type".into(), "application/octet-stream".into())], body: all };
            }
            ("GET", "") => {
                let mut m = meta(&f.files[i], "");
                if f.corrupt_md5 {
                    m["md5Checksum"] = json!("00000000000000000000000000000000");
                }
                return j(200, m);
            }
            ("PATCH", "") => {
                let m: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
                if m["trashed"].as_bool() == Some(true) {
                    f.files[i].trashed = true;
                }
                if let Some(n) = m["name"].as_str() {
                    f.files[i].name = n.into();
                }
                let (add, remove) = (r.query.get("addParents").cloned().unwrap_or_default(), r.query.get("removeParents").cloned().unwrap_or_default());
                if !add.is_empty() || !remove.is_empty() {
                    f.parent_calls.push((add.clone(), remove.clone()));
                    if add == f.files[i].parent {
                        return err(400, "badRequest", "The parent is already there: a call may not add the folder the file is in.");
                    }
                    if !remove.is_empty() && remove != f.files[i].parent {
                        return err(404, "notFound", "removeParents: that is not a parent of the file.");
                    }
                }
                if !add.is_empty() {
                    f.files[i].parent = add;
                }
                return j(200, meta(&f.files[i], ""));
            }
            ("POST", "copy") => {
                let m: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
                let src = f.files[i].clone();
                let parent = m["parents"][0].as_str().unwrap_or(&src.parent).to_string();
                let id = f.add_file(&parent, m["name"].as_str().unwrap_or(&src.name), &src.mime, &src.bytes);
                return j(200, meta(f.files.iter().find(|x| x.id == id).unwrap(), ""));
            }
            ("POST", "permissions") => {
                let m: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
                f.permissions.push((id.to_string(), format!("{}/{}", m["type"].as_str().unwrap_or(""), m["role"].as_str().unwrap_or(""))));
                return j(200, json!({"id": "anyoneWithLink", "type": "anyone", "role": "reader"}));
            }
            _ => {}
        }
    }
    if p == "/upload/drive/v3/files" || p.starts_with("/upload/drive/v3/files/") {
        return upload(f, r, base);
    }
    err(404, "notFound", "No such route")
}

fn q_has<'a>(q: &'a str, pre: &str) -> Option<&'a str> {
    let i = q.find(pre)? + pre.len();
    let rest = &q[i..];
    // the value runs to the closing quote that is not escaped
    let mut end = 0;
    let b = rest.as_bytes();
    while end < b.len() {
        if b[end] == b'\\' {
            end += 2;
            continue;
        }
        if b[end] == b'\'' {
            break;
        }
        end += 1;
    }
    Some(&rest[..end.min(rest.len())])
}

fn list(f: &mut Fake, r: &Req) -> Resp {
    let q = r.query.get("q").cloned().unwrap_or_default();
    f.page_size_seen.push(r.query.get("pageSize").cloned().unwrap_or_default());
    let parent = if q.contains("sharedWithMe = true") { "sharedWithMe".to_string() } else { q.split(" in parents").next().and_then(|s| s.rsplit('\'').nth(1)).unwrap_or("root").to_string() };
    let in_drive = f.shared_drives.iter().any(|(id, _)| *id == parent);
    let all_ok = r.query.get("includeItemsFromAllDrives").map(String::as_str) == Some("true") && r.query.get("corpora").map(String::as_str) == Some("allDrives");
    if f.all_drives_required && in_drive && !all_ok {
        return j(200, json!({"files": []}));
    }
    let name = q_has(&q, "name = '").map(|s| s.replace("\\'", "'").replace("\\\\", "\\"));
    let only_untrashed = q.contains("trashed = false");
    let mut hits: Vec<&FFile> = f.files.iter().filter(|x| x.parent == parent && (!only_untrashed || !x.trashed) && name.as_ref().map(|n| &x.name == n).unwrap_or(true)).collect();
    hits.sort_by(|a, b| a.id.cmp(&b.id));
    let size: usize = r.query.get("pageSize").and_then(|s| s.parse().ok()).unwrap_or(100);
    let start: usize = r.query.get("pageToken").and_then(|s| s.strip_prefix("pt")).and_then(|s| s.parse().ok()).unwrap_or(0);
    let corrupt = f.corrupt_md5;
    let page: Vec<Value> = hits
        .iter()
        .skip(start)
        .take(size)
        .map(|x| {
            let mut m = meta(x, "");
            if corrupt && m.get("md5Checksum").is_some() {
                m["md5Checksum"] = json!("00000000000000000000000000000000");
            }
            m
        })
        .collect();
    let mut out = json!({"files": page});
    if start + size < hits.len() {
        out["nextPageToken"] = json!(format!("pt{}", start + size));
    }
    j(200, out)
}

fn upload(f: &mut Fake, r: &Req, base: &str) -> Resp {
    if f.quota_full {
        return err(403, "storageQuotaExceeded", "The user's Drive storage quota has been exceeded.");
    }
    let kind = r.query.get("uploadType").cloned().unwrap_or_default();
    let existing = r.path.strip_prefix("/upload/drive/v3/files/").map(str::to_string);
    match kind.as_str() {
        "multipart" | "media" => {
            let (name, parent, bytes) = if kind == "multipart" {
                // multipart/related: part 1 json, part 2 media
                let ct = r.h("content-type").unwrap_or("").to_string();
                let bnd = ct.split("boundary=").nth(1).unwrap_or("").trim_matches('"').to_string();
                let body = String::from_utf8_lossy(&r.body).into_owned();
                let parts: Vec<&str> = body.split(&format!("--{bnd}")).collect();
                let meta_part = parts.get(1).unwrap_or(&"");
                let json_text = meta_part.split("\r\n\r\n").nth(1).unwrap_or("").trim();
                let m: Value = serde_json::from_str(json_text).unwrap_or(Value::Null);
                let media_raw = r.body.windows(4).enumerate().filter(|(_, w)| *w == b"\r\n\r\n").map(|(i, _)| i + 4).nth(1).unwrap_or(0);
                let end = r.body.len().saturating_sub(format!("\r\n--{bnd}--\r\n").len());
                (m["name"].as_str().unwrap_or("").to_string(), m["parents"][0].as_str().unwrap_or("root").to_string(), r.body[media_raw..end.max(media_raw)].to_vec())
            } else {
                (String::new(), String::new(), r.body.clone())
            };
            if let Some(id) = existing {
                let Some(i) = f.files.iter().position(|x| x.id == id) else { return err(404, "notFound", "File not found") };
                f.files[i].bytes = bytes;
                return j(200, meta(&f.files[i].clone(), ""));
            }
            let id = f.add_file(&parent, &name, "application/octet-stream", &bytes);
            let mut m = meta(f.files.iter().find(|x| x.id == id).unwrap(), "");
            if f.corrupt_md5 {
                m["md5Checksum"] = json!("00000000000000000000000000000000");
            }
            j(200, m)
        }
        "resumable" => {
            let m: Value = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
            let total: u64 = r.h("x-upload-content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
            let sid = format!("s{}", f.uploads.len() + 1);
            let up = Upload { file_id: existing.clone().unwrap_or_default(), name: m["name"].as_str().unwrap_or("").to_string(), parent: m["parents"][0].as_str().unwrap_or("root").to_string(), replace: existing.is_some(), total, got: Vec::new() };
            f.uploads.insert(sid.clone(), up);
            Resp { status: 200, headers: vec![("Location".into(), format!("{base}/upload/session/{sid}"))], body: Vec::new() }
        }
        _ => err(400, "badRequest", "Unsupported uploadType"),
    }
}

fn put_session(f: &mut Fake, r: &Req, sid: &str) -> Resp {
    if f.fail_put_with_503 > 0 && !r.body.is_empty() {
        f.fail_put_with_503 -= 1;
        return err(503, "backendError", "Backend Error");
    }
    let Some(up) = f.uploads.get_mut(sid) else { return err(404, "notFound", "Upload session not found") };
    let cr = r.h("content-range").unwrap_or("").to_string();
    let spec = cr.strip_prefix("bytes ").unwrap_or("");
    let (range, total) = spec.split_once('/').unwrap_or(("", ""));
    if range == "*" {
        // a status query: how much do you hold?
        return if up.got.is_empty() {
            Resp { status: 308, headers: vec![], body: Vec::new() }
        } else if up.got.len() as u64 == up.total {
            return finish(f, sid);
        } else {
            Resp { status: 308, headers: vec![("Range".into(), format!("bytes=0-{}", up.got.len() - 1))], body: Vec::new() }
        };
    }
    let start: u64 = range.split('-').next().and_then(|s| s.parse().ok()).unwrap_or(0);
    if start != up.got.len() as u64 {
        return err(400, "badRequest", &format!("range starts at {start}, upload holds {}", up.got.len()));
    }
    if total.parse::<u64>().ok() != Some(up.total) {
        return err(400, "badRequest", "total changed");
    }
    // every chunk but the last must be a multiple of 256 KiB
    let last = start + r.body.len() as u64 == up.total;
    if !last && r.body.len() % (256 * 1024) != 0 {
        return err(400, "badRequest", "chunk is not a multiple of 256 KiB");
    }
    up.got.extend_from_slice(&r.body);
    if up.got.len() as u64 == up.total {
        return finish(f, sid);
    }
    Resp { status: 308, headers: vec![("Range".into(), format!("bytes=0-{}", up.got.len() - 1))], body: Vec::new() }
}

fn finish(f: &mut Fake, sid: &str) -> Resp {
    let up = f.uploads.remove(sid).unwrap();
    let id = if up.replace {
        let i = f.files.iter().position(|x| x.id == up.file_id).unwrap();
        f.files[i].bytes = up.got;
        f.files[i].id.clone()
    } else {
        f.add_file(&up.parent, &up.name, "application/octet-stream", &up.got)
    };
    let mut m = meta(f.files.iter().find(|x| x.id == id).unwrap(), "");
    if f.corrupt_md5 {
        m["md5Checksum"] = json!("00000000000000000000000000000000");
    }
    j(200, m)
}

/// An HTTP date (`Fri, 04 Dec 2026 10:00:00 GMT`) of seconds since 1970.
pub fn http_date(t: u64) -> String {
    let (days, rem) = ((t / 86_400) as i64, t % 86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    let wd = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"][(days.rem_euclid(7)) as usize];
    let mon = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][(m - 1) as usize];
    format!("{wd}, {d:02} {mon} {y} {:02}:{:02}:{:02} GMT", rem / 3600, rem % 3600 / 60, rem % 60)
}

/// The token endpoint for a service account: the JWT bearer grant. It checks what Google checks: the RS256 signature, `iss`, `aud`, `iat` and `exp` against ITS clock, and says the time in a `Date` header.
fn sa_token(f: &mut Fake, form: &BTreeMap<String, String>) -> Resp {
    f.token_calls += 1;
    let date = vec![("Date".to_string(), http_date(f.server_now))];
    let fail = |code: &str, desc: &str, date: Vec<(String, String)>| {
        let mut r = j(400, json!({"error": code, "error_description": desc}));
        r.headers.extend(date);
        r
    };
    let jwt = form.get("assertion").cloned().unwrap_or_default();
    f.sa_assertions.push(jwt.clone());
    let parts: Vec<&str> = jwt.split('.').collect();
    if parts.len() != 3 {
        return fail("invalid_grant", "Invalid JWT: bad format", date);
    }
    let (Ok(sig), Ok(claims), Ok(header)) = (iyakki_webcrypto::b64::decode(parts[2]), iyakki_webcrypto::b64::decode(parts[1]), iyakki_webcrypto::b64::decode(parts[0])) else { return fail("invalid_grant", "Invalid JWT: bad base64", date) };
    let (claims, header): (Value, Value) = (serde_json::from_slice(&claims).unwrap_or(Value::Null), serde_json::from_slice(&header).unwrap_or(Value::Null));
    if f.sa_key_deleted || header["alg"] != "RS256" || !iyakki_webcrypto::rs256::verify(&f.sa_pub.clone().unwrap_or_default(), format!("{}.{}", parts[0], parts[1]).as_bytes(), &sig) {
        return fail("invalid_grant", "Invalid JWT Signature.", date);
    }
    let (iat, exp) = (claims["iat"].as_u64().unwrap_or(0), claims["exp"].as_u64().unwrap_or(0));
    if claims["iss"].as_str() != Some(f.sa_email.as_str()) || claims["aud"].as_str() != Some("https://oauth2.googleapis.com/token") || exp <= iat || exp - iat > 3600 || iat.abs_diff(f.server_now) > 300 {
        return fail("invalid_grant", "Invalid JWT: Token must be a short-lived token (60 minutes) and in a reasonable timeframe. Check your iat and exp values and use a clock with skew to account for clock differences between systems.", date);
    }
    let scope = claims["scope"].as_str().unwrap_or("").to_string();
    f.sa_scopes.push(scope.clone());
    let at = format!("sa-at-{}", f.access.len() + 1);
    f.access.push(at.clone());
    f.token_scope.insert(at.clone(), scope);
    let mut r = j(200, json!({"access_token": at, "expires_in": f.expires_in, "token_type": "Bearer"}));
    r.headers.extend(date);
    r
}
