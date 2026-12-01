//! The "picture from a link in a reply" step of the Story page over the UI socket (KI-1097 `scene`). The object is `CoreScene`, one per connection.
//!
//! The rules, kept in this one file (the screen's own words are not trusted):
//! * `fetch_link` needs a web fetcher and a host rule. The screen sends neither: the core fetches with its own fetcher and the host rule is the policy of
//!   the account signed in on the connection. The screen sends the address and whether a video may be taken, nothing else.
//! * Nobody signed in is refused in words. The program then has no picture and says why.
//! * The address is limited in length here; the real facet judges the rest (scheme, host rule, size, kind of file).
//! * The audit line holds the account and the host of the address, never the address (it may carry a token in its query).
//! * `asks_for_link` is a pure reading of a text; it is asked of the core so the one rule lives in one place. A text longer than `MAX_TEXT` is not read.
//! * `host_of` is not a call: the trait's own default (the text between `://` and the next `/`) is what the program uses.
//! * The wire carries words, yes/no values and lists only: no Option (a list of 0 or 1) and the picture's bytes as base64 text.

use std::sync::Arc;

use iyakki_agent_api::{LinkedPicture, SceneFacet};
use iyakki_shared::b64::{b64_decode, base64_encode};
use serde_json::{json, Value};

use crate::served::{Served, ServedParts};
use crate::served_quickinstall::acting;
use crate::{de, ser, Obj, Registry, Rpc, ServicesRoot};

const IFACE: &str = "CoreScene";
const MAX_URL: usize = 2048;
const MAX_TEXT: usize = 200_000;

/// The host of an address for the audit line: no user name or password (`user:token@host`), no port, no query, at most 80 characters.
pub fn audit_host(host: &str) -> String {
    let after = host.rsplit('@').next().unwrap_or("");
    let bare: String = after.chars().take_while(|c| !matches!(c, ':' | '/' | '?' | '#')).take(80).collect();
    if bare.is_empty() { "(no host)".into() } else { bare }
}

/// The core's end: the real facet as the root object `CoreScene`.
pub(crate) fn serve_scene_root(root: &ServicesRoot, reg: &Registry<'_>, method: &str) -> Option<Result<Value, String>> {
    Some(match method {
        "core_scene" => ServedParts::need(&root.parts.scene, "scene links").and_then(|facet| ser(&reg.add(Obj::Served(Arc::new(SceneObj { facet }))))),
        _ => return None,
    })
}

struct SceneObj {
    facet: Arc<dyn SceneFacet>,
}

impl Served for SceneObj {
    fn iface(&self) -> &'static str {
        IFACE
    }

    fn serve(&self, reg: &Registry<'_>, method: &str, a: Value) -> Result<Value, String> {
        match method {
            "asks_for_link" => {
                let (text, scenes): (String, usize) = de(a)?;
                acting(reg)?;
                if text.len() > MAX_TEXT {
                    return ser(&Vec::<(usize, String)>::new());
                }
                ser(&self.facet.asks_for_link(&text, scenes).into_iter().collect::<Vec<(usize, String)>>())
            }
            "fetch_link" => {
                let (url, allow_video): (String, bool) = de(a)?;
                let me = acting(reg)?;
                if url.is_empty() || url.len() > MAX_URL {
                    return Err("That is not an address the core will fetch.".into());
                }
                let policy = reg.policy_of(&me)?;
                let web = reg.side().web.clone().ok_or_else(|| "This computer has no way to fetch a picture from the web.".to_string())?;
                let host = audit_host(&self.facet.host_of(&url));
                let got = self.facet.fetch_link(&url, web.as_ref(), &|h: &str| policy.allows_host(h), allow_video);
                if let Some(audit) = reg.side().audit.clone() {
                    audit("scene_link", &format!("{me} via the UI program: {host}: {}", if got.is_ok() { "fetched" } else { "refused" }));
                }
                ser(&got.map(|p| (p.ext, base64_encode(&p.bytes))))
            }
            other => Err(format!("{IFACE} has no call {other}")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------- the program's end

/// The scene links as the program has them.
pub struct RemoteScene {
    rpc: Rpc,
    obj: u64,
}

impl RemoteScene {
    /// Ask the core for its object; the error is the core's own sentence.
    pub fn connect(rpc: &Rpc) -> Result<Arc<RemoteScene>, String> {
        let obj = rpc.call::<u64>("ServicesHandle", 0, "core_scene", json!([]))?;
        Ok(Arc::new(RemoteScene { rpc: rpc.clone(), obj }))
    }
}

impl Drop for RemoteScene {
    fn drop(&mut self) {
        self.rpc.release(self.obj);
    }
}

impl SceneFacet for RemoteScene {
    fn asks_for_link(&self, text: &str, scenes: usize) -> Option<(usize, String)> {
        // a core that cannot answer asks for nothing: the message is an ordinary one
        self.rpc.call::<Vec<(usize, String)>>(IFACE, self.obj, "asks_for_link", json!([text, scenes])).ok().and_then(|v| v.into_iter().next())
    }

    /// The fetcher and the host rule are dropped: the core uses its own fetcher and the account's policy.
    fn fetch_link(&self, url: &str, _web: &dyn iyakki_web::Fetch, _allow: &dyn Fn(&str) -> bool, allow_video: bool) -> Result<LinkedPicture, String> {
        let (ext, b64) = self.rpc.call::<Result<(String, String), String>>(IFACE, self.obj, "fetch_link", json!([url, allow_video]))??;
        let bytes = b64_decode(&b64).ok_or_else(|| "the core sent a picture that is not valid base64".to_string())?;
        Ok(LinkedPicture { ext, bytes })
    }
}

/// What the program has when the core gives no such object: no message asks for a picture and no picture is fetched.
pub struct RefusingScene(pub String);

impl SceneFacet for RefusingScene {
    fn fetch_link(&self, _url: &str, _web: &dyn iyakki_web::Fetch, _allow: &dyn Fn(&str) -> bool, _allow_video: bool) -> Result<LinkedPicture, String> {
        Err(self.0.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusing_scene_asks_for_nothing_and_says_why() {
        let s = RefusingScene("not served".into());
        assert_eq!(s.asks_for_link("see https://a.example/x.png", 2), None);
    }

    #[test]
    fn the_audit_host_never_holds_a_user_name_a_password_a_port_or_a_query() {
        assert_eq!(audit_host("user:tok3n@pics.example.org:8443"), "pics.example.org");
        assert_eq!(audit_host("pics.example.org?key=secret"), "pics.example.org");
        assert_eq!(audit_host(""), "(no host)");
        assert_eq!(audit_host("a@b@host.example"), "host.example");
        assert!(audit_host(&"h".repeat(500)).len() <= 80);
    }

    #[test]
    fn the_host_of_an_address_is_the_trait_default() {
        let s = RefusingScene(String::new());
        assert_eq!(s.host_of("https://pics.example.org/a/b.png?x=1"), "pics.example.org");
    }
}
