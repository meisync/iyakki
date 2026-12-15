//! The instance's side of the signed pairing offer (F-MOB-07; format and rules in `iyakki-mobile-pair`, plan MOBILE-CLIENT-PLAN.md sections 4 and 10).
//!
//! An offer carries the one-time token of the client link (`iyakki_shared::clientlink::create_token`), the certificate fingerprint and up to four
//! addresses, signed with an Ed25519 key this computer makes once and keeps in its data folder (`client/offer.key`, 0600). The phone checks the
//! signature, the time and, for a computer it paired before, that the key is the same one. The token is a secret until it is used: nothing here
//! prints it, and the audit lines the callers write say that an offer was made, never what it holds.

use iyakki_mobile_pair::offer::{self, Addr, Offer};
use iyakki_mobile_proto::bytes::{hex, unhex};
use iyakki_mobile_proto::route::Via;
use iyakki_shared::clientlink as cl;
use std::path::Path;

/// An offer that was made.
pub struct Made {
    /// The signed bytes (they hold the token).
    pub signed: Vec<u8>,
    /// The link form for a phone's own camera app (the offer is in the fragment).
    pub link: String,
    /// The short public name, for the list and for cancelling.
    pub id: String,
    /// The first digits of the signing key, to show beside the code (the person compares them on the phone).
    pub key_start: String,
    /// What a screen or the chat says about it, with no token in it.
    pub words: String,
}

impl std::fmt::Debug for Made {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Made(id {}, key {}.., token hidden)", self.id, self.key_start)
    }
}

/// An open offer as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Open {
    pub id: String,
    pub by: String,
    pub seconds_left: i64,
}

fn seed(data: &Path) -> Result<[u8; 32], String> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let path = data.join("client/offer.key");
    if let Some(b) = std::fs::read_to_string(&path).ok().and_then(|t| unhex(t.trim())).filter(|b| b.len() == 32) {
        return b.try_into().map_err(|_| "the offer key is damaged".to_string());
    }
    let mut s = [0u8; 32];
    iyakki_sec::random_fill(&mut s).map_err(|e| format!("no random numbers: {e:?}"))?;
    std::fs::create_dir_all(data.join("client")).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("new");
    let _ = std::fs::remove_file(&tmp);
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    f.write_all(hex(&s).as_bytes()).and_then(|_| f.sync_all()).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok(s)
}

fn pin_of(text: &str) -> Option<[u8; 32]> {
    let plain: String = text.chars().filter(|c| *c != ':').collect();
    unhex(&plain)?.try_into().ok()
}

/// The `host:port` of an `https://host:port` address; anything else (a path, a user name, an IPv6 address, plain http) is left out.
fn host_port(url: &str) -> Option<&str> {
    url.strip_prefix("https://").map(|r| r.trim_end_matches('/')).filter(|h| !h.contains(['/', '@', '[', '?', '#']))
}

/// Make one offer for `by`: the key is made on first use, the token is a real one-time token of the client link. Nothing is spent when it fails.
/// `urls` are the addresses of this computer (`https://host:port`, the first one is the host of the link); an address that begins with one
/// of `vpn_prefixes` is marked as reached through the VPN.
pub fn make(data: &Path, by: &str, now: i64, name: &str, urls: &[String], pin: Option<&str>, vpn_prefixes: &[String]) -> Result<Made, String> {
    let pin = pin.and_then(pin_of).ok_or("This computer has no certificate to name yet (the client endpoint has not started).")?;
    let mut addrs: Vec<Addr> = Vec::new();
    for hp in urls.iter().filter_map(|u| host_port(u)) {
        let via = if vpn_prefixes.iter().any(|p| !p.is_empty() && hp.starts_with(p.as_str())) { Via::Vpn } else { Via::Direct };
        if let Ok(a) = Addr::parse(via, hp) {
            if !addrs.iter().any(|x| x.text() == a.text()) && addrs.len() < offer::ADDRS_MAX {
                addrs.push(a);
            }
        }
    }
    let first = urls.iter().find_map(|u| host_port(u)).ok_or("This computer has no address to put in an offer.")?;
    if addrs.is_empty() {
        return Err("This computer has no usable address to put in an offer.".into());
    }
    let seed = seed(data)?;
    let name: String = name.chars().filter(|c| !c.is_control()).collect::<String>().trim().chars().scan(0usize, |n, c| { *n += c.len_utf8(); (*n <= offer::NAME_MAX).then_some(c) }).collect();
    let name = if name.is_empty() { "IYAKKI".to_string() } else { name };
    let token_hex = cl::create_token(data, by, now, cl::TOKEN_TTL_SECS)?;
    let token: [u8; 32] = unhex(&token_hex).and_then(|b| b.try_into().ok()).ok_or("the link token was not 32 bytes")?;
    let o = Offer { issued: now.max(0) as u32, ttl: cl::TOKEN_TTL_SECS as u16, token, pin, name, addrs };
    let signed = match offer::sign(&o, &seed) {
        Ok(s) => s,
        Err(e) => {
            // nothing may stay open that nobody was shown
            let _ = cl::cancel_token(data, &cl::token_id(&token_hex), now);
            return Err(e.sentence());
        }
    };
    let key_start = hex(&offer::public_of(&seed)[..4]);
    let fp: String = pin.iter().take(4).map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":");
    let words = format!("Offer for {} (good {} minutes, works once). Key {key_start}.. certificate {fp}.. - compare them on the phone.", o.name, cl::TOKEN_TTL_SECS / 60);
    Ok(Made { link: offer::to_link(&signed, first), signed, id: cl::token_id(&token_hex), key_start, words })
}

/// The offers that are open now.
pub fn list(data: &Path, now: i64) -> Vec<Open> {
    cl::open_list(data, now).into_iter().map(|o| Open { id: o.id, by: o.by, seconds_left: o.expires - now }).collect()
}

/// Cancel one open offer by its name; false when none was open.
pub fn cancel(data: &Path, id: &str, now: i64) -> Result<bool, String> {
    cl::cancel_token(data, id, now)
}
