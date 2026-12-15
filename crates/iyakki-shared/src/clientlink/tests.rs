use super::*;
use std::os::unix::fs::PermissionsExt;

const NOW: i64 = 1_800_000_000;

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("iyakki-clientlink-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn key(n: u8) -> DeviceKey {
    DeviceKey::from_seed([n; 32])
}

#[test]
fn the_endpoint_is_off_until_switched_on() {
    let d = dir("switch");
    assert!(!enabled(&d));
    set_enabled(&d, true).unwrap();
    assert!(enabled(&d));
    set_enabled(&d, false).unwrap();
    assert!(!enabled(&d));
    set_enabled(&d, false).unwrap();
}

#[test]
fn a_token_works_once_and_is_stored_only_as_a_hash() {
    let d = dir("once");
    let t = create_token(&d, "ann", NOW, TOKEN_TTL_SECS).unwrap();
    assert_eq!(t.len(), 64);
    let file = std::fs::read_to_string(d.join("client/tokens.json")).unwrap();
    assert!(!file.contains(&t), "the token itself is never written down");
    assert_eq!(std::fs::metadata(d.join("client/tokens.json")).unwrap().permissions().mode() & 0o777, 0o600);
    assert_eq!(open_tokens(&d, NOW), 1);
    assert_eq!(redeem_token(&d, &t, NOW + 5), Ok("ann".to_string()));
    assert_eq!(redeem_token(&d, &t, NOW + 6), Err(TokenError::Used));
    assert_eq!(open_tokens(&d, NOW), 0);
}

#[test]
fn an_unknown_or_expired_token_is_refused_and_expiry_is_in_minutes() {
    let d = dir("expiry");
    assert_eq!(redeem_token(&d, &"0".repeat(64), NOW), Err(TokenError::Unknown));
    let t = create_token(&d, "ann", NOW, TOKEN_TTL_SECS).unwrap();
    assert_eq!(redeem_token(&d, &t, NOW + TOKEN_TTL_SECS), Err(TokenError::Expired));
    assert_eq!(redeem_token(&d, &t, NOW + TOKEN_TTL_SECS - 1), Ok("ann".to_string()), "just inside the time");
    // a very long wish is cut to the maximum
    let t2 = create_token(&d, "ann", NOW, 100_000).unwrap();
    assert_eq!(redeem_token(&d, &t2, NOW + TOKEN_MAX_TTL_SECS), Err(TokenError::Expired));
}

#[test]
fn only_a_few_links_can_be_open_at_once() {
    let d = dir("many");
    for _ in 0..MAX_OPEN_TOKENS {
        create_token(&d, "ann", NOW, 60).unwrap();
    }
    assert!(create_token(&d, "ann", NOW, 60).is_err());
    assert!(create_token(&d, "ann", NOW + 61, 60).is_ok(), "expired ones make room");
}

#[test]
fn the_link_keeps_the_token_in_the_fragment() {
    assert_eq!(link_url("https://box.local:8443/", "abc"), "https://box.local:8443/connect#abc");
}

#[test]
fn a_device_is_enrolled_listed_touched_and_revoked() {
    let d = dir("devices");
    let k = key(1);
    let dev = enrol_device(&d, "  Maya's laptop ", &k.public_hex(), "ann", NOW).unwrap();
    assert_eq!((dev.name.as_str(), dev.by.as_str(), dev.last_seen, dev.active()), ("Maya's laptop", "ann", 0, true));
    assert_eq!(std::fs::metadata(d.join("client/devices.json")).unwrap().permissions().mode() & 0o777, 0o600);
    assert!(enrol_device(&d, "again", &k.public_hex(), "ann", NOW).unwrap_err().contains("already"));
    touch_device(&d, &dev.id, NOW + 100);
    touch_device(&d, &dev.id, NOW + 110); // too soon: not written
    assert_eq!(get_device(&d, &dev.id).unwrap().last_seen, NOW + 100);
    assert_eq!(revoke_device(&d, &dev.id, NOW + 200), Ok(true));
    assert_eq!(revoke_device(&d, &dev.id, NOW + 201), Ok(false));
    let l = list_devices(&d);
    assert_eq!((l.len(), l[0].revoked), (1, Some(NOW + 200)));
    // the same key may be enrolled again once the old record is revoked
    assert!(enrol_device(&d, "new", &k.public_hex(), "ann", NOW + 300).is_ok());
}

#[test]
fn bad_names_and_keys_and_too_many_devices_are_refused() {
    let d = dir("bad");
    let k = key(2).public_hex();
    assert!(enrol_device(&d, "", &k, "a", NOW).is_err());
    assert!(enrol_device(&d, &"x".repeat(61), &k, "a", NOW).is_err());
    assert!(enrol_device(&d, "bad\nname", &k, "a", NOW).is_err());
    assert!(enrol_device(&d, "ok", "ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAABAQ x", "a", NOW).is_err());
    assert!(enrol_device(&d, "ok", "nonsense", "a", NOW).is_err());
    for i in 0..MAX_DEVICES as u8 {
        enrol_device(&d, "d", &key(10 + i).public_hex(), "a", NOW).unwrap();
    }
    assert!(enrol_device(&d, "d", &key(99).public_hex(), "a", NOW).unwrap_err().contains("at most"));
}

#[test]
fn a_signed_answer_is_for_this_device_this_challenge_and_this_time() {
    let d = dir("sig");
    let k = key(3);
    let dev = enrol_device(&d, "x", &k.public_hex(), "a", NOW).unwrap();
    let now = NOW as u64;
    let ch = new_challenge().unwrap();
    let good = sign_answer(&k, &dev.id, &ch, now).unwrap();
    assert_eq!(verify_answer(&dev, &good, &ch, now), Ok(()));
    // another challenge (a captured answer on another connection)
    assert_eq!(verify_answer(&dev, &good, &new_challenge().unwrap(), now), Err(AuthError::BadSignature));
    // another key
    let other = sign_answer(&key(4), &dev.id, &ch, now).unwrap();
    assert_eq!(verify_answer(&dev, &other, &ch, now), Err(AuthError::BadSignature));
    // another device id, junk, old and future times
    assert_eq!(verify_answer(&dev, &sign_answer(&k, "dother", &ch, now).unwrap(), &ch, now), Err(AuthError::Malformed));
    assert_eq!(verify_answer(&dev, "junk", &ch, now), Err(AuthError::Malformed));
    assert_eq!(verify_answer(&dev, &sign_answer(&k, &dev.id, &ch, now - SIG_WINDOW_SECS - 1).unwrap(), &ch, now), Err(AuthError::BadSignature));
    assert_eq!(verify_answer(&dev, &sign_answer(&k, &dev.id, &ch, now + SIG_WINDOW_SECS + 1).unwrap(), &ch, now), Err(AuthError::BadSignature));
    // a signature for another route (the web sign-in) does not count
    let web = k.sign_request(&dev.id, "POST", "/api/login-key", now, ch.as_bytes()).unwrap();
    assert_eq!(verify_answer(&dev, &web, &ch, now), Err(AuthError::BadSignature));
}

#[test]
fn the_link_can_carry_the_certificate_pin_in_the_query_and_the_token_stays_in_the_fragment() {
    let fp = "AB:CD:EF:01:23:45:67:89:AB:CD:EF:01:23:45:67:89:AB:CD:EF:01:23:45:67:89:AB:CD:EF:01:23:45:67:89";
    let hex = fp.replace(':', "").to_ascii_lowercase();
    assert_eq!(link_url_pinned("https://box.local:8443/", "abc", Some(fp)), format!("https://box.local:8443/connect?pin={hex}#abc"));
    assert_eq!(link_url_pinned("https://box.local:8443", "abc", Some(&hex)), format!("https://box.local:8443/connect?pin={hex}#abc"));
    // a missing or malformed fingerprint leaves the plain link
    for bad in [None, Some(""), Some("AB:CD"), Some("zz"), Some(&format!("{hex}00")[..])] {
        assert_eq!(link_url_pinned("https://box.local:8443", "abc", bad), "https://box.local:8443/connect#abc");
    }
}

#[test]
fn a_lock_file_of_another_program_is_waited_for_and_one_left_by_a_crash_is_taken_over() {
    let d = dir("filelock");
    let tok = create_token(&d, "ann", NOW, 600).unwrap();
    // another program holds the lock for a moment: the token is spent after it lets go, not before
    let lockfile = folder(&d).join("lock");
    std::fs::write(&lockfile, "").unwrap();
    let lf = lockfile.clone();
    let let_go = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let lg = let_go.clone();
    let t = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        lg.store(true, std::sync::atomic::Ordering::SeqCst);
        std::fs::remove_file(lf).unwrap();
    });
    assert_eq!(redeem_token(&d, &tok, NOW + 1).unwrap(), "ann");
    assert!(let_go.load(std::sync::atomic::Ordering::SeqCst), "it waited for the other holder to let go (no stopwatch: the holder's flag shows the order)");
    t.join().unwrap();
    assert!(!lockfile.exists(), "the lock is given up after use");
    // a lock file nobody can still be holding (older than ten seconds) does not block anything: it is taken over and removed after use
    // (a lock that was waited out instead would still be there)
    let tok2 = create_token(&d, "ann", NOW, 600).unwrap();
    let f = std::fs::File::create(&lockfile).unwrap();
    f.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(60)).unwrap();
    assert_eq!(redeem_token(&d, &tok2, NOW + 2).unwrap(), "ann");
    assert!(!lockfile.exists(), "the stale lock was taken over and given up after use");
    // the same token cannot be spent twice, whatever the lock does
    assert!(matches!(redeem_token(&d, &tok2, NOW + 3), Err(TokenError::Used)));
}

#[test]
fn the_link_for_all_addresses_carries_the_others_after_the_pin_and_only_with_a_pin() {
    let fp = "ab".repeat(32);
    let urls: Vec<String> = ["https://box.local:8443", "https://192.168.1.20:8443", "https://10.0.0.5:8443/"].iter().map(|s| s.to_string()).collect();
    assert_eq!(link_url_all(&urls, "abc", Some(&fp)), format!("https://box.local:8443/connect?pin={fp}&alt=192.168.1.20:8443,10.0.0.5:8443#abc"));
    // one address: the link is the pinned link, unchanged
    assert_eq!(link_url_all(&urls[..1], "abc", Some(&fp)), link_url_pinned(&urls[0], "abc", Some(&fp)));
    // without a fingerprint the other addresses could not be told from a stranger's: they are left out
    assert_eq!(link_url_all(&urls, "abc", None), "https://box.local:8443/connect#abc");
    // at most MAX_ALT others, and nothing that is not a plain host and port (an IPv6 address, a path, a user name) is carried
    let many: Vec<String> = (0..9).map(|i| format!("https://192.168.1.{i}:8443")).collect();
    let l = link_url_all(&many, "abc", Some(&fp));
    assert_eq!(l.split("alt=").nth(1).unwrap().split('#').next().unwrap().split(',').count(), MAX_ALT);
    let odd: Vec<String> = ["https://box.local:8443", "https://[fe80::1]:8443", "https://user@x.test:8443", "https://x.test:8443/path?q=1", "https://192.168.1.20:8443"].iter().map(|s| s.to_string()).collect();
    assert_eq!(link_url_all(&odd, "abc", Some(&fp)), format!("https://box.local:8443/connect?pin={fp}&alt=192.168.1.20:8443#abc"));
    assert_eq!(link_url_all(&[], "abc", Some(&fp)), "");
    // the link stays within what the phone app's reader takes (271 bytes) with a real token and three other addresses
    let token = "0123456789abcdef".repeat(4);
    let full: Vec<String> = ["https://iyakki-30ed15.local:8443", "https://192.168.168.105:8443", "https://192.168.168.106:8443", "https://10.100.100.100:8443"].iter().map(|s| s.to_string()).collect();
    assert!(link_url_all(&full, &token, Some(&fp)).len() <= 271);
}

// ---- F-SET-131 and F-SET-140 (lane set-b, 2026-12-07, test first): whether a device is online now, and the discovery answer's switch ----

#[test]
fn a_device_is_online_while_a_session_of_it_is_open_and_not_after_the_last_one_closes() {
    assert!(!is_online("d-online-test"));
    let a = session_online("d-online-test");
    assert!(is_online("d-online-test"));
    let b = session_online("d-online-test");
    drop(a);
    assert!(is_online("d-online-test"), "a second session of the same device is still open");
    drop(b);
    assert!(!is_online("d-online-test"));
    assert!(!is_online("some-other-device"), "another device is not online because this one is");
}

#[test]
fn the_discovery_answer_is_on_until_switched_off_and_the_switch_is_kept_in_the_data_folder() {
    let d = dir("discovery");
    assert!(discovery_on(&d), "on by default: a phone can find this computer on the network");
    set_discovery(&d, false).unwrap();
    assert!(!discovery_on(&d));
    set_discovery(&d, false).unwrap();
    set_discovery(&d, true).unwrap();
    assert!(discovery_on(&d));
}

// F-MOB-07: the open links can be listed by a short public name and cancelled one at a time before they are used.
#[test]
fn open_links_are_listed_by_a_short_name_that_is_not_the_token_and_one_can_be_cancelled() {
    let d = dir("offers-list");
    let a = create_token(&d, "ann", NOW, 300).unwrap();
    let b = create_token(&d, "bob", NOW + 1, 600).unwrap();
    let list = open_list(&d, NOW + 2);
    assert_eq!(list.len(), 2);
    for o in &list {
        assert_eq!(o.id.len(), 16);
        assert!(!a.contains(&o.id) && !b.contains(&o.id), "the name is a piece of the stored hash, never of the token");
    }
    assert!(list.iter().any(|o| o.by == "ann" && o.expires == NOW + 300) && list.iter().any(|o| o.by == "bob"));
    // one is cancelled by its name; the other still works; the cancelled token no longer redeems
    let gone = list.iter().find(|o| o.by == "ann").unwrap().id.clone();
    assert_eq!(cancel_token(&d, &gone, NOW + 3), Ok(true));
    assert_eq!(cancel_token(&d, &gone, NOW + 3), Ok(false), "a second cancel finds nothing");
    assert_eq!(redeem_token(&d, &a, NOW + 4), Err(TokenError::Unknown));
    assert_eq!(redeem_token(&d, &b, NOW + 4), Ok("bob".to_string()));
    // a used or run-out link is not listed
    assert!(open_list(&d, NOW + 4).is_empty());
    let c = create_token(&d, "cy", NOW, 30).unwrap();
    assert!(open_list(&d, NOW + 31).is_empty(), "{c}");
}

#[test]
fn a_cancel_name_must_be_the_whole_name_not_a_piece_or_a_bad_string() {
    let d = dir("offers-cancel-bad");
    create_token(&d, "ann", NOW, 300).unwrap();
    let id = open_list(&d, NOW)[0].id.clone();
    for bad in ["", "ab", &id[..8], "zzzzzzzzzzzzzzzz", &format!("{id}00")] {
        assert_eq!(cancel_token(&d, bad, NOW), Err("that is not the name of an open offer".to_string()), "{bad}");
    }
    assert_eq!(open_list(&d, NOW).len(), 1);
}
