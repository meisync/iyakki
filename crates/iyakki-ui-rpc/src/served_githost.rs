//! The host calls of the Git app over the UI socket (KI-9560, F-SDK-7484): the CORE sends the request to a git host (list repositories, a README, an
//! issue with its comments, a picture) with the connection's token it holds itself, and answers the status, the headers and the body. The token is
//! never answered and never asked for: a token the UI program puts in the request is dropped.
//!
//! The rules, kept in this one file:
//! * A request is a GET. The address must be under the API address of one of the signed-in person's own connections (the check is a prefix that ends
//!   at a `/`, a `?` or the end, so `https://h/api/v1.evil.example` is not under `https://h/api/v1`); the core attaches that connection's token and its
//!   pinned certificate. An address under no connection is refused, so the socket is no open proxy.
//! * Audit: one line `git.host.read` with the connection's name and host, never the address (it may carry a query) and never a token or a body.

use iyakki_shared::gitconn::{api_base, style_of, Conns, GitHttp, NetErr, Req};
use serde_json::{json, Value};

use crate::{de, ser, Rpc};
use iyakki_shared::gitconn::{CertInfo, Resp};

const MAX_BODY: usize = 8 * 1024 * 1024;
const MAX_TIMEOUT_S: u64 = 60;
pub(crate) const NOT_A_HOST: &str = "not served over the UI socket: that address is not under a git connection of yours";

type Wire = (String, String, Vec<String>, usize, u64, Vec<(String, String)>);

/// One host read for `who`: the core's own client, the person's connections.
pub(crate) fn host_send(http: &dyn GitHttp, conns: &Conns, audit: &dyn Fn(&str, &str), a: Value) -> Result<Value, String> {
    let (method, url, accept, max_bytes, timeout_s, extra): Wire = de(a)?;
    if method != "GET" {
        return Err(format!("{}: only reads are served", crate::served::NOT_SERVED));
    }
    let all = conns.list();
    let under = |base: &str| url.strip_prefix(base).is_some_and(|rest| rest.is_empty() || rest.starts_with('/') || rest.starts_with('?'));
    let c = all.iter().filter(|c| c.kind.has_api() && under(&api_base(c.kind, &c.url))).max_by_key(|c| api_base(c.kind, &c.url).len()).ok_or_else(|| NOT_A_HOST.to_string())?;
    let token = if c.has_token() { Some(conns.token(c)?.to_string()) } else { None };
    let req = Req {
        method,
        url: url.clone(),
        token,
        style: style_of(c.kind),
        body: None,
        cert: conns.pinned_cert(c),
        accept: accept.into_iter().next(),
        max_bytes: max_bytes.min(MAX_BODY),
        timeout_s: timeout_s.min(MAX_TIMEOUT_S),
    };
    audit("git.host.read", &format!("{} {}", c.name, c.host()));
    let r = if extra.is_empty() { http.send(&req) } else { http.send_with(&req, &extra) };
    ser(&match r {
        Ok(r) => json!({"ok": [r.status, r.headers, r.body]}),
        Err(NetErr::Unreachable(m)) => json!({"err": ["unreachable", m]}),
        Err(NetErr::Tls(m)) => json!({"err": ["tls", m]}),
        Err(NetErr::Other(m)) => json!({"err": ["other", m]}),
    })
}


/// The program's end: a git host client whose every read is made by the core with the connection's token (the program never holds it).
pub struct RemoteGitHttp {
    rpc: Rpc,
    obj: u64,
}

impl RemoteGitHttp {
    /// Ask the core for its helpers object (the call `git_http` is one of its calls).
    pub fn connect(rpc: &Rpc) -> Result<RemoteGitHttp, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_helpers_b6", json!([]))?;
        Ok(RemoteGitHttp { rpc: rpc.clone(), obj })
    }
}

impl Drop for RemoteGitHttp {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

/// The core's answer as the client's own: a status with headers and body, or the failure of the network by its kind.
pub(crate) fn dec_answer(v: Value) -> Result<Resp, NetErr> {
    if let Some(ok) = v.get("ok") {
        let (status, headers, body): (u16, Vec<(String, String)>, String) = serde_json::from_value(ok.clone()).map_err(|e| NetErr::Other(e.to_string()))?;
        return Ok(Resp { status, headers, body });
    }
    let (kind, m): (String, String) = v.get("err").and_then(|e| serde_json::from_value(e.clone()).ok()).unwrap_or(("other".into(), "the core's answer could not be read".into()));
    Err(match kind.as_str() {
        "unreachable" => NetErr::Unreachable(m),
        "tls" => NetErr::Tls(m),
        _ => NetErr::Other(m),
    })
}

impl GitHttp for RemoteGitHttp {
    fn send(&self, r: &Req) -> Result<Resp, NetErr> {
        self.send_with(r, &[])
    }
    fn send_with(&self, r: &Req, extra: &[(String, String)]) -> Result<Resp, NetErr> {
        // the token, the certificate path and the style stay out of the call: the core knows them from the connection
        let args = json!([r.method, r.url, r.accept.iter().collect::<Vec<_>>(), r.max_bytes, r.timeout_s, extra]);
        match self.rpc.call::<Value>("CoreHelpersB6", self.obj, "git_http", args) {
            Ok(v) => dec_answer(v),
            Err(e) => Err(NetErr::Other(e)),
        }
    }
    fn holds_token(&self) -> bool {
        true
    }
    fn peer_cert(&self, _url: &str) -> Result<CertInfo, String> {
        Err(format!("{}: the certificate of a host is read by the core", crate::served::NOT_SERVED))
    }
}

#[cfg(test)]
#[path = "served_githost_tests.rs"]
mod tests;
