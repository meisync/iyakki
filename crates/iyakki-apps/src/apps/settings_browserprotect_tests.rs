//! Settings -> Browser -> Protect browser data: off by default, a confirmation that names the cost, protection and reset through
//! the vault key, the forgotten-password path, audit lines without secrets, and hit rectangles at the five usual sizes.
use iyakki_agent::facets_h::RealServices as _;

use super::*;
use crate::apps::tests::{cx_with_admin_store, services_in, temp_dir};
use iyakki_shared::profilestore::{SignIn, Status};
use iyakki_agent::profilestore::{self};

struct Offline;
impl iyakki_proxy::Upstream for Offline {
    fn request(&self, _: &str, _: &str, _: &[(String, String)], _: &[u8]) -> Result<iyakki_proxy::UpstreamResponse, String> {
        Err("offline".into())
    }
}

fn admin(tag: &str) -> AppCx {
    let mut cx = cx_with_admin_store(tag);
    let d = temp_dir(&format!("{tag}-svc"));
    cx.services = services_in(&d, Arc::new(Offline));
    // these tests are about the switch itself: this account chose plain files before it ever signed in (the default for new accounts is tested below)
    iyakki_shared::profilestore::set_choice(cx.data_dir(), "root", iyakki_shared::profilestore::Choice::Plain);
    cx.services.on_login("root", "rootpass12", true);
    cx
}

/// An account that nobody signed in to yet, so its first sign-in creates the vault: the case of the default (F-VAULT-21).
fn fresh(tag: &str) -> AppCx {
    let mut cx = cx_with_admin_store(tag);
    let d = temp_dir(&format!("{tag}-svc"));
    cx.services = services_in(&d, Arc::new(Offline));
    cx
}

fn press(a: &mut SettingsApp, cx: &AppCx, c: char) {
    a.handle(&Event::Key(Key::Char(c)), cx);
}

fn draw(a: &mut SettingsApp, cx: &AppCx, w: u32, h: u32) -> Gfx {
    let mut g = Gfx::new(w, h);
    g.clear(rgb(0, 0, 0));
    let s = (w as f32 / 1280.0).min(h as f32 / 720.0).clamp(0.6, 3.0);
    a.render(&mut g, R::new(0.0, 72.0, w as f32, h as f32 - 72.0), s, cx, 0);
    g
}

fn plain_profile(cx: &AppCx) -> std::path::PathBuf {
    let p = iyakki_agent::webengine::profile_dir(cx.data_dir(), "root");
    std::fs::create_dir_all(p.join("data")).unwrap();
    std::fs::write(p.join("data/cookies.sqlite"), "FAKE-COOKIE-JAR").unwrap();
    p
}

#[test]
fn protection_is_off_by_default_and_the_cards_name_the_cost() {
    let cx = admin("bprot1");
    let mut a = SettingsApp::new(&cx);
    a.go_to(Tab::Browser);
    assert_eq!(profilestore::status_of(cx.services.real(), "root"), Status::Off);
    press(&mut a, &cx, 'P');
    assert!(a.has_modal());
    let Some(Modal::Confirm(k, text)) = &a.modal else { panic!("a confirmation") };
    assert_eq!(*k, ConfirmKind::BrowserProtect);
    assert!(text.contains("forget your password") && text.contains("cannot be recovered") && text.contains("reset"), "{text}");
    press(&mut a, &cx, 'n');
    assert!(!a.has_modal());
    assert_eq!(profilestore::status_of(cx.services.real(), "root"), Status::Off, "cancel changes nothing");
}

#[test]
fn protect_then_reset_through_the_page_with_audit_lines_and_no_plain_files() {
    let cx = admin("bprot2");
    let plain = plain_profile(&cx);
    let mut a = SettingsApp::new(&cx);
    a.go_to(Tab::Browser);
    press(&mut a, &cx, 'P');
    press(&mut a, &cx, 'y');
    assert_eq!(profilestore::status_of(cx.services.real(), "root"), Status::Open, "{:?}", a.status());
    assert!(cx.vault().user_get("root", profilestore::VAULT_SECRET).is_ok(), "the key is in the vault");
    // the plain file is gone from the drive; the engine's path leads to the decrypted copy
    assert!(!cx.data_dir().join("web-profile/root.pre-protect").exists());
    assert_eq!(std::fs::read_to_string(plain.join("data/cookies.sqlite")).unwrap(), "FAKE-COOKIE-JAR");
    assert!(std::fs::symlink_metadata(&plain).unwrap().file_type().is_symlink());
    assert!(cx.audit.recent(20).iter().any(|l| l.contains("settings.browser") && l.contains("Browser data protection: on")));
    // sign-out seals, and what the audit holds has no key
    assert_eq!(profilestore::on_sign_out(cx.data_dir(), "root"), Ok(true));
    assert_eq!(profilestore::status_of(cx.services.real(), "root"), Status::Sealed);
    let key = cx.vault().user_get("root", profilestore::VAULT_SECRET).unwrap().to_string();
    assert!(cx.audit.recent(50).iter().all(|l| !l.contains(&key)));
    // reset (key X): everything is deleted, protection is off, the key is gone
    press(&mut a, &cx, 'X');
    press(&mut a, &cx, 'y');
    assert_eq!(profilestore::status_of(cx.services.real(), "root"), Status::Off);
    assert!(cx.vault().user_get("root", profilestore::VAULT_SECRET).is_err());
    assert!(cx.audit.recent(20).iter().any(|l| l.contains("Browser data reset")));
    assert!(!cx.data_dir().join("web-profile/root.sealed").exists());
}

#[test]
fn stop_protecting_brings_the_plain_files_back() {
    let cx = admin("bprot3");
    let plain = plain_profile(&cx);
    let mut a = SettingsApp::new(&cx);
    a.go_to(Tab::Browser);
    press(&mut a, &cx, 'P');
    press(&mut a, &cx, 'y');
    press(&mut a, &cx, 'P');
    let Some(Modal::Confirm(k, _)) = &a.modal else { panic!("a confirmation") };
    assert_eq!(*k, ConfirmKind::BrowserUnprotect, "the same key now switches it off");
    press(&mut a, &cx, 'y');
    assert_eq!(profilestore::status_of(cx.services.real(), "root"), Status::Off);
    assert_eq!(std::fs::read_to_string(plain.join("data/cookies.sqlite")).unwrap(), "FAKE-COOKIE-JAR");
    assert!(std::fs::symlink_metadata(&plain).unwrap().file_type().is_dir());
}

#[test]
fn a_forgotten_password_leaves_the_data_locked_until_it_is_reset() {
    let cx = admin("bprot4");
    plain_profile(&cx);
    let mut a = SettingsApp::new(&cx);
    a.go_to(Tab::Browser);
    press(&mut a, &cx, 'P');
    press(&mut a, &cx, 'y');
    profilestore::on_sign_out(cx.data_dir(), "root").unwrap();
    // an administrator reset the password: the personal vault (and with it the key) starts empty
    cx.vault().reset_user_vault("root").unwrap();
    let rep = cx.services.on_login("root", "a-new-password-3", true);
    assert!(matches!(&rep.browser_data, SignIn::Locked(m) if m.contains("reset the browser data")), "{:?}", rep.browser_data);
    assert!(iyakki_agent::webengine::prepare_profile(cx.data_dir(), "root").is_err(), "the engine does not start beside it");
    press(&mut a, &cx, 'X');
    press(&mut a, &cx, 'y');
    assert!(iyakki_agent::webengine::prepare_profile(cx.data_dir(), "root").is_ok(), "after the reset a fresh profile is made");
}

#[test]
fn the_row_and_the_buttons_fit_at_the_five_usual_sizes() {
    let cx = admin("bprot5");
    let mut a = SettingsApp::new(&cx);
    a.go_to(Tab::Browser);
    let g = draw(&mut a, &cx, 2560, 1600);
    assert!(g.hits.iter().any(|h| h.ev == Event::Key(Key::Char('P'))), "a switch on a big screen");
    for &(w, h) in &[(360u32, 740u32), (800, 480), (1280, 720), (1920, 1080), (2560, 1600)] {
        let g = draw(&mut a, &cx, w, h);
        for hit in g.hits.iter().filter(|h| matches!(h.ev, Event::Key(Key::Char('P' | 'X')))) {
            let r = hit.rect;
            assert!(r.x >= 0.0 && r.y >= 0.0 && r.x + r.w <= w as f32 + 0.5 && r.y + r.h <= h as f32 + 0.5, "{w}x{h}: {r:?}");
        }
        // reachable at every size: the button bar always carries both keys
        assert!(g.hits.iter().any(|h| h.ev == Event::Key(Key::Char('P'))), "{w}x{h}: P reachable");
        assert!(g.hits.iter().any(|h| h.ev == Event::Key(Key::Char('X'))), "{w}x{h}: X reachable");
    }
}

// ---------------------------------------------------------------- layout checks over the Settings pages

fn overlap(a: R, b: R) -> bool {
    a.x < b.x + b.w - 1.0 && b.x < a.x + a.w - 1.0 && a.y < b.y + b.h - 1.0 && b.y < a.y + a.h - 1.0
}

fn contains(o: R, i: R) -> bool {
    i.x >= o.x - 1.0 && i.y >= o.y - 1.0 && i.x + i.w <= o.x + o.w + 1.0 && i.y + i.h <= o.y + o.h + 1.0
}

/// Problems of one page at one size: partly overlapping interactive rectangles (one inside the other is a row with a button and is
/// fine), a button over a heading, a rectangle past the content's right edge.
fn layout_problems(a: &mut SettingsApp, cx: &AppCx, w: u32, h: u32) -> Vec<String> {
    controls::HEADINGS.with(|v| v.borrow_mut().clear());
    let g = draw(a, cx, w, h);
    let heads = controls::HEADINGS.with(|v| v.borrow().clone());
    let s = (w as f32 / 1280.0).min(h as f32 / 720.0).clamp(0.6, 3.0);
    let content_left = a.nav_rect.x + a.nav_rect.w + 1.0;
    let right = w as f32 - 20.0 * s + 1.0;
    let hits: Vec<_> = g.hits.iter().filter(|x| x.rect.x >= content_left && x.rect.w > 0.0 && x.rect.h > 0.0 && !matches!(x.ev, Event::FocusAt(..)) && !matches!(x.ev, Event::Area(id) if id == BODY_BAR || id == BTN_BAR)).collect(); // the scroll bars sit in the margin, by design
    let mut out = Vec::new();
    for (i, p) in hits.iter().enumerate() {
        if p.rect.x + p.rect.w > right {
            out.push(format!("{:?} passes the right edge ({:.0} > {:.0})", p.ev, p.rect.x + p.rect.w, right));
        }
        for hd in &heads {
            if overlap(p.rect, *hd) && !contains(p.rect, *hd) && !contains(*hd, p.rect) || (overlap(p.rect, *hd) && p.rect.h < 60.0 * s) {
                out.push(format!("{:?} covers a heading", p.ev));
            }
        }
        for q in hits.iter().skip(i + 1) {
            if overlap(p.rect, q.rect) && !contains(p.rect, q.rect) && !contains(q.rect, p.rect) {
                out.push(format!("{:?} and {:?} overlap", p.ev, q.ev));
            }
        }
    }
    out
}

const SIZES: [(u32, u32); 5] = [(800, 480), (1280, 720), (1920, 1080), (2560, 1600), (360, 740)];

#[test]
fn the_browser_page_has_no_overlaps_and_nothing_past_the_content_edge_at_five_sizes() {
    let cx = admin("bprot-lay");
    let mut a = SettingsApp::new(&cx);
    a.go_to(Tab::Browser);
    let mut bad = Vec::new();
    for (w, h) in SIZES {
        for p in layout_problems(&mut a, &cx, w, h) {
            bad.push(format!("{w}x{h}: {p}"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn every_settings_page_layout_is_reported() {
    let cx = admin("bprot-all");
    let tabs: Vec<Tab> = SettingsApp::new(&cx).tabs().to_vec();
    let mut report = Vec::new();
    for t in tabs {
        let mut a = SettingsApp::new(&cx);
        a.go_to(t);
        for (w, h) in SIZES {
            let p = layout_problems(&mut a, &cx, w, h);
            if !p.is_empty() {
                report.push(format!("{:?} {w}x{h}: {}", t, p.iter().take(2).cloned().collect::<Vec<_>>().join("; ")));
            }
        }
    }
    eprintln!("LAYOUT REPORT ({} findings)\n{}", report.len(), report.join("\n"));
}

#[test]
fn a_search_with_no_match_shows_a_message_not_a_page_and_esc_gives_the_keys_back() {
    let cx = admin("bprot-nav");
    let mut a = SettingsApp::new(&cx);
    a.go_to(Tab::Browser);
    press(&mut a, &cx, '/');
    for c in "zzqx".chars() {
        press(&mut a, &cx, c);
    }
    assert!(a.nav_focus && a.nav_matches().is_empty());
    let g = draw(&mut a, &cx, 1280, 720);
    assert!(!g.hits.iter().any(|h| h.ev == Event::Key(Key::Char('P'))), "no page buttons under 'Nothing matches'");
    a.handle(&Event::Key(Key::Esc), &cx);
    assert!(!a.nav_focus && a.nav_query.value.is_empty(), "one Esc clears and unfocuses");
    a.go_to(Tab::Browser); // typing moved to the first page that matched the first letter
    press(&mut a, &cx, 'P');
    assert!(a.has_modal(), "the page key works again");
}

#[test]
fn the_certificate_of_a_site_is_asked_for_in_settings_and_shown_as_lines_with_the_account_rules() {
    use iyakki_proxy::certview::View;
    let _ = std::marker::PhantomData::<View>;
    assert_eq!(SettingsApp::cert_target("www.Example.org").unwrap(), ("www.example.org".to_string(), 443));
    assert_eq!(SettingsApp::cert_target("https://example.org:8443/").unwrap(), ("example.org".to_string(), 8443));
    assert!(SettingsApp::cert_target("exa mple.org").is_err() && SettingsApp::cert_target("").is_err());
    assert!(SettingsApp::cert_target("example.org:0").is_err() && SettingsApp::cert_target("example.org:99999").is_err());
    assert!(SettingsApp::cert_target("example.org/path?x=1").is_err(), "an address with a path is not a site name");
}

#[test]
fn the_certificate_page_opens_a_form_checks_the_account_rules_and_shows_the_answer_as_lines() {
    let cx = admin("cert-page");
    let mut a = SettingsApp::new(&cx).on(Tab::Browser);
    press(&mut a, &cx, 'K');
    assert!(a.has_modal(), "K opens the question");
    assert_eq!(a.dialog_title().as_deref(), Some("Certificate of a site"));
    for c in "no way".chars() {
        a.handle(&Event::Key(Key::Char(c)), &cx);
    }
    a.handle(&Event::Key(Key::Enter), &cx);
    assert!(a.has_modal(), "an address that is not a site name keeps the form open");
    a.handle(&Event::Key(Key::Esc), &cx);
    assert!(!a.has_modal());
    // the answer of a probe is shown as lines, one per row of the list
    a.cert_job_done(Ok(vec!["Certificate shown by shop.example".into(), "Issued to: CN=shop.example".into()]));
    assert_eq!(a.dialog_title().as_deref(), Some("Certificate (Esc closes)"));
    a.handle(&Event::Key(Key::Esc), &cx);
    assert!(!a.has_modal());
    a.cert_job_done(Err("shop.example:443: could not connect".into()));
    assert!(!a.has_modal());
    let g = draw(&mut a, &cx, 1280, 720);
    assert!(g.text_log.iter().any(|(_, _, t)| t.contains("certificate")), "the row is on the page");
}

// ---------------------------------------------------------------- F-VAULT-21: on by default for new accounts (tests written first)
use iyakki_shared::profilestore::{Choice, BROWSER_DATA_WARNING};

#[test]
fn the_warning_is_one_plain_line_that_names_the_loss() {
    let w = BROWSER_DATA_WARNING;
    assert!(!w.contains('\n') && w.len() < 220, "{w}");
    assert!(w.contains("forget your password") && w.contains("cookies") && w.contains("sessions"), "{w}");
}

#[test]
fn a_new_account_starts_sealed_from_the_first_sign_in_with_the_key_in_its_vault() {
    let cx = fresh("bdef1");
    let r = cx.services.on_login("root", "rootpass12", true);
    assert_eq!(r.browser_data, SignIn::Opened { from_backup: false });
    assert_eq!(profilestore::status_of(cx.services.real(), "root"), Status::Open);
    assert!(cx.vault().user_get("root", profilestore::VAULT_SECRET).is_ok(), "the key is in the vault");
    assert_eq!(iyakki_shared::profilestore::choice(cx.data_dir(), "root"), Some(Choice::Protected));
    // nothing plain was ever on the drive; sign-out seals and nothing is left open
    assert!(!cx.data_dir().join("web-profile/root.pre-protect").exists());
    assert_eq!(profilestore::on_sign_out(cx.data_dir(), "root"), Ok(true));
    assert_eq!(profilestore::status_of(cx.services.real(), "root"), Status::Sealed);
    // the next sign-in opens the sealed file as for any protected account
    let r = cx.services.on_login("root", "rootpass12", true);
    assert!(matches!(r.browser_data, SignIn::Opened { .. }), "{:?}", r.browser_data);
}

#[test]
fn an_existing_plain_profile_is_not_changed_by_the_new_default_and_is_offered_protection() {
    let cx = fresh("bdef2");
    let plain = plain_profile(&cx);
    let r = cx.services.on_login("root", "rootpass12", true);
    assert_eq!(r.browser_data, SignIn::Off);
    assert_eq!(profilestore::status_of(cx.services.real(), "root"), Status::Off);
    assert_eq!(std::fs::read_to_string(plain.join("data/cookies.sqlite")).unwrap(), "FAKE-COOKIE-JAR");
    assert!(!std::fs::symlink_metadata(&plain).unwrap().file_type().is_symlink());
    assert!(iyakki_shared::profilestore::offer_pending(cx.data_dir(), "root", Status::Off), "the offer is made");
    // an account with a vault from before the default, no profile and no recorded choice, is left alone too
    cx.services.on_login("root", "rootpass12", true);
    assert_eq!(profilestore::status_of(cx.services.real(), "root"), Status::Off);
    // the offer is the existing switch: one card, one yes
    let mut a = SettingsApp::new(&cx);
    a.go_to(Tab::Browser);
    press(&mut a, &cx, 'P');
    press(&mut a, &cx, 'y');
    assert_eq!(profilestore::status_of(cx.services.real(), "root"), Status::Open);
    assert!(!iyakki_shared::profilestore::offer_pending(cx.data_dir(), "root", Status::Open));
    assert_eq!(iyakki_shared::profilestore::choice(cx.data_dir(), "root"), Some(Choice::Protected));
}

#[test]
fn switching_off_asks_first_then_migrates_the_data_back_plain_and_the_default_does_not_return() {
    let cx = fresh("bdef3");
    cx.services.on_login("root", "rootpass12", true);
    // data written while the profile is open (the engine's path leads to the RAM copy)
    let p = iyakki_agent::webengine::profile_dir(cx.data_dir(), "root");
    std::fs::create_dir_all(p.join("data")).unwrap();
    std::fs::write(p.join("data/cookies.sqlite"), "SESSION-COOKIE").unwrap();
    let mut a = SettingsApp::new(&cx);
    a.go_to(Tab::Browser);
    press(&mut a, &cx, 'P');
    let Some(Modal::Confirm(k, text)) = &a.modal else { panic!("a confirmation") };
    assert_eq!(*k, ConfirmKind::BrowserUnprotect);
    assert!(text.contains("plain files"), "{text}");
    press(&mut a, &cx, 'n');
    assert_eq!(profilestore::status_of(cx.services.real(), "root"), Status::Open, "no answer yes, no change");
    press(&mut a, &cx, 'P');
    press(&mut a, &cx, 'y');
    assert_eq!(profilestore::status_of(cx.services.real(), "root"), Status::Off);
    assert_eq!(std::fs::read_to_string(p.join("data/cookies.sqlite")).unwrap(), "SESSION-COOKIE");
    assert!(!std::fs::symlink_metadata(&p).unwrap().file_type().is_symlink());
    assert_eq!(iyakki_shared::profilestore::choice(cx.data_dir(), "root"), Some(Choice::Plain));
    assert!(!iyakki_shared::profilestore::offer_pending(cx.data_dir(), "root", Status::Off), "the person said no: no offer");
    // signing in again does not protect it again
    cx.services.on_login("root", "rootpass12", true);
    assert_eq!(profilestore::status_of(cx.services.real(), "root"), Status::Off);
}

#[test]
fn reset_browser_data_still_works_on_a_default_protected_profile() {
    let cx = fresh("bdef4");
    cx.services.on_login("root", "rootpass12", true);
    let mut a = SettingsApp::new(&cx);
    a.go_to(Tab::Browser);
    press(&mut a, &cx, 'X');
    press(&mut a, &cx, 'y');
    assert_eq!(profilestore::status_of(cx.services.real(), "root"), Status::Off);
    assert!(cx.vault().user_get("root", profilestore::VAULT_SECRET).is_err(), "the key is gone");
}

#[test]
fn the_settings_row_carries_the_warning_and_the_offer_and_the_first_browser_use_says_it_once() {
    use iyakki_shared::profilestore::{first_use_notice, row_help};
    assert!(row_help(Status::Open, false).contains(BROWSER_DATA_WARNING));
    assert!(!row_help(Status::Open, false).contains("Switch it on"));
    assert!(row_help(Status::Off, true).contains(BROWSER_DATA_WARNING) && row_help(Status::Off, true).contains("Switch it on"), "{}", row_help(Status::Off, true));
    assert!(!row_help(Status::Off, false).contains("Switch it on"));
    let cx = fresh("bdef5");
    assert_eq!(first_use_notice(cx.data_dir(), "root"), None, "nothing protected yet");
    cx.services.on_login("root", "rootpass12", true);
    assert_eq!(first_use_notice(cx.data_dir(), "root"), Some(BROWSER_DATA_WARNING));
    assert_eq!(first_use_notice(cx.data_dir(), "root"), None, "said once");
    // the Browser shows it on its status line the first time it opens
    let cx2 = fresh("bdef6");
    cx2.services.on_login("root", "rootpass12", true);
    let b = crate::apps::browser::BrowserApp::new(&cx2);
    assert_eq!(b.status_text(), Some(BROWSER_DATA_WARNING));
}

#[test]
fn the_new_account_form_says_the_line() {
    let cx = cx_with_admin_store("bdef7");
    let mut app = crate::apps::users::UsersApp::new();
    app.handle(&Event::Key(Key::Char('n')), &cx);
    assert!(app.form_note().contains(BROWSER_DATA_WARNING), "{}", app.form_note());
}
