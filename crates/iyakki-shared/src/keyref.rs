//! One place for "why is there no key" and "read the key named by a vault reference" (KI-25200). Only the core holds the unlocked vault; the
//! split UI program does not (D-SPLIT-03-SECRETS), so an action that NEEDS a key runs in the core and calls [`resolve_key`] there. The words
//! tell locked, not stored and turned off apart, and never contain the key.

use crate::vault::{LocalVault, SecretError, Secrets};
use zeroize::Zeroizing;

/// Why the key of `what` (for example "Gemini key") cannot be had, in words: locked, not stored, or turned off. `fix` names where to put it right.
pub fn key_problem(what: &str, fix: &str, e: &SecretError) -> String {
    match e {
        SecretError::Locked => format!("The system vault is locked here, so the {what} cannot be read. Sign in with your password so the vault opens, then try again."),
        SecretError::NotFound(_) => format!("No {what} is stored. Type it in {fix}."),
        SecretError::Disabled(_) => format!("The {what} is turned off in the vault. Turn it on in Settings -> Vault, or type it again in {fix}."),
        other => format!("The {what} is not available ({other}). Type it in {fix}."),
    }
}

/// Read the key named by `key_ref` from the vault this process holds (call it in the core), or say in words why not.
pub fn resolve_key(secrets: &Secrets, key_ref: &str, what: &str, fix: &str) -> Result<Zeroizing<String>, String> {
    secrets.resolve(key_ref, None::<&LocalVault>).map_err(|e| key_problem(what, fix, &e))
}

/// The vault reference of the Consul ACL token the MESH app stores (the tile's `TOKEN_NAME` is `consul-token`).
pub const CONSUL_TOKEN_REF: &str = "vault:consul-token";

/// One Consul request made by the core for the MESH app (KI-25200): the token is read here, from the unlocked vault, and added as the
/// `X-Consul-Token` header; the program that asks never sees it. The token goes only to the person's SAVED Consul address (`saved`), whatever
/// url the asker names, so the facet cannot be used to carry the token to another host. No token stored: the request goes without one (Consul
/// then says it needs a token); a locked or turned-off vault is said in words and nothing is sent.
pub fn consul_request(secrets: &Secrets, saved: &str, up: &dyn iyakki_proxy::Upstream, method: &str, url: &str, headers: &[(String, String)], body: &[u8]) -> Result<(u16, Vec<u8>), String> {
    let base = crate::consul::valid_address(saved).map_err(|_| "No Consul address is saved yet. An administrator sets it in Setup.".to_string())?;
    if url != base && !url.starts_with(&format!("{base}/")) {
        return Err("That is not the saved Consul address: the token is only sent there.".into());
    }
    let mut h: Vec<(String, String)> = headers.iter().filter(|(k, _)| !k.eq_ignore_ascii_case("x-consul-token")).cloned().collect();
    match secrets.resolve(CONSUL_TOKEN_REF, None::<&LocalVault>) {
        Ok(t) if !t.is_empty() => h.push(("X-Consul-Token".into(), t.to_string())),
        Ok(_) | Err(SecretError::NotFound(_)) => {}
        Err(e) => return Err(key_problem("Consul token", "the MESH app (Setup)", &e)),
    }
    up.request(method, url, &h, body).map(|r| (r.status, r.body))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    struct Never;
    impl iyakki_proxy::Upstream for Never {
        fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
            Err("no network".into())
        }
    }

    #[test]
    fn the_words_tell_locked_not_stored_and_turned_off_apart_and_never_hold_the_key() {
        let locked = resolve_key(&Secrets::new(None, Arc::new(Never)), "vault:thing-key", "Thing key", "Settings -> Things").unwrap_err();
        assert!(locked.contains("locked") && locked.contains("Sign in") && locked.contains("Thing key"), "{locked}");
        let d = iyakki_testkit::TestRoot::new("keyref-words");
        let mut v = LocalVault::create(&d.join("s.afv"), "user:root", "pass-phrase-1").unwrap();
        v.set("thing-key", "SECRET-VALUE-123").unwrap();
        let open = Secrets::new(Some(v), Arc::new(Never));
        assert_eq!(&*resolve_key(&open, "vault:thing-key", "Thing key", "x").unwrap(), "SECRET-VALUE-123");
        let missing = resolve_key(&open, "vault:other-key", "Thing key", "Settings -> Things").unwrap_err();
        assert!(missing.contains("No Thing key is stored") && !missing.contains("locked"), "{missing}");
        open.system.lock().unwrap().as_mut().unwrap().set_enabled("thing-key", false).unwrap();
        let off = resolve_key(&open, "vault:thing-key", "Thing key", "x").unwrap_err();
        assert!(off.contains("turned off") && !off.contains("SECRET-VALUE"), "{off}");
    }

    /// Keeps the headers of every request.
    #[derive(Default)]
    struct Consul(std::sync::Mutex<Vec<(String, Vec<(String, String)>)>>);
    impl iyakki_proxy::Upstream for Consul {
        fn request(&self, _: &str, url: &str, h: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
            self.0.lock().unwrap().push((url.to_string(), h.to_vec()));
            Ok(iyakki_proxy::UpstreamResponse { status: 200, body: b"[]".to_vec() })
        }
    }

    fn token_of(c: &Consul, i: usize) -> Option<String> {
        c.0.lock().unwrap()[i].1.iter().find(|(k, _)| k == "X-Consul-Token").map(|(_, v)| v.clone())
    }

    /// KI-25200: the program that shows MESH holds no unlocked vault, so a Locked vault there turned into "Consul needs an ACL token". The core
    /// reads the token; a locked vault is said as locked.
    #[test]
    fn the_core_adds_the_consul_token_only_for_the_saved_address_and_says_locked_not_a_missing_token() {
        let up = Consul::default();
        let saved = "http://consul.lan:8500";
        // vault locked: said in words, nothing sent
        let e = consul_request(&Secrets::new(None, Arc::new(Never)), saved, &up, "GET", "http://consul.lan:8500/v1/catalog/services", &[], b"").unwrap_err();
        assert!(e.contains("locked") && !e.contains("ACL"), "{e}");
        assert!(up.0.lock().unwrap().is_empty());
        // open vault with the token: header added by the core, an asker's own token header is dropped
        let d = iyakki_testkit::TestRoot::new("keyref-consul");
        let v = LocalVault::create(&d.join("s.afv"), "user:root", "pass-phrase-1").unwrap();
        let s = Secrets::new(Some(v), Arc::new(Never));
        let spoof = vec![("X-Consul-Token".to_string(), "spoofed".to_string())];
        assert_eq!(consul_request(&s, saved, &up, "GET", "http://consul.lan:8500/v1/catalog/services", &spoof, b"").unwrap().0, 200);
        assert_eq!(token_of(&up, 0), None, "no token stored: none sent, and the asker's own header is dropped");
        s.system.lock().unwrap().as_mut().unwrap().set("consul-token", "ACL-SECRET-1").unwrap();
        consul_request(&s, saved, &up, "GET", "http://consul.lan:8500/v1/agent/self", &[], b"").unwrap();
        assert_eq!(token_of(&up, 1).as_deref(), Some("ACL-SECRET-1"));
        // another host never gets the token
        let e = consul_request(&s, saved, &up, "GET", "http://evil.example:8500/v1/agent/self", &[], b"").unwrap_err();
        assert!(e.contains("not the saved Consul address") && !e.contains("ACL-SECRET"), "{e}");
        assert_eq!(up.0.lock().unwrap().len(), 2);
    }
}
