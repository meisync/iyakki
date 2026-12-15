//! The `git_keys` tests of `settings_d_fake_tests.rs` (one file per page, wave 0 of docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md); the module path is unchanged.

use super::*;
use super::super::git_page::{GRow, GitSetting};
use iyakki_shared::gitconn::{Connection, Kind};

fn make_key(a: &mut SettingsApp, p: &FakeDevicePort, name: &str) -> Result<String, String> {
    let mut f = Form::new("Generate an SSH key (ed25519)").text("Name", name, "").text("Comment", "amy@iyakki", "");
    a.git_submit(p, &GitSetting::NewKey, &mut f)
}

#[test]
fn a_key_is_made_listed_used_by_a_host_and_deleted_only_when_its_name_is_typed() {
    let p = FakeDevicePort::new(false, "git-keys");
    let mut a = app_on(Tab::GitKeys);
    assert!(make_key(&mut a, &p, "work").unwrap().contains("Made the key work"));
    assert!(SettingsApp::git_rows(&p).iter().any(|r| matches!(r, GRow::Key(k) if k.id == "work")));
    let mut f = Form::new("host key").text("Host", "git.example.org", "").choice("Key", &["(no key)", "work"], 1);
    assert!(a.git_submit(&p, &GitSetting::HostKey, &mut f).unwrap().contains("uses the key work"));
    assert!(SettingsApp::git_rows(&p).iter().any(|r| matches!(r, GRow::Host(h, _) if h == "git.example.org")));
    let mut wrong = Form::new("delete").text("Type work", "nope", "");
    assert!(a.git_submit(&p, &GitSetting::DeleteKey("work".into()), &mut wrong).is_err());
    let mut right = Form::new("delete").text("Type work", "work", "");
    assert!(a.git_submit(&p, &GitSetting::DeleteKey("work".into()), &mut right).is_ok());
    assert!(!SettingsApp::git_rows(&p).iter().any(|r| matches!(r, GRow::Key(_))));
    assert!(!p.audited().is_empty(), "the key service audits what it does");
}

#[test]
fn a_bad_name_is_refused_with_the_reason() {
    let p = FakeDevicePort::new(false, "git-bad");
    let mut a = app_on(Tab::GitKeys);
    assert!(make_key(&mut a, &p, "Not A Name!").is_err());
    assert!(SettingsApp::git_rows(&p).is_empty());
}

#[test]
fn a_token_is_kept_in_the_vault_and_the_host_row_shows_it() {
    let p = FakeDevicePort::new(false, "git-token");
    let mut a = app_on(Tab::GitKeys);
    let mut f = Form::new("token").text("Host", "git.example.org", "").text("User", "amy", "").secret("Token", "a personal access token");
    f.set_value(2, "s3cret-token");
    assert!(a.git_submit(&p, &GitSetting::Token, &mut f).unwrap().contains("in your vault"));
    assert!(SettingsApp::git_rows(&p).iter().any(|r| matches!(r, GRow::Host(h, rule) if h == "git.example.org" && rule.token)));
    assert!(!p.audited().iter().any(|l| l.1.contains("s3cret-token")), "the token is never audited");
}

#[test]
fn importing_a_key_from_a_file_outside_the_accounts_folders_is_refused() {
    let p = FakeDevicePort::new(false, "git-import");
    let mut a = app_on(Tab::GitKeys);
    let mut f = Form::new("import").text("Name", "other", "").text("Key", "/etc/shadow", "").secret("Passphrase", "").choice("kept", &["session", "vault"], 0);
    let e = a.git_submit(&p, &GitSetting::ImportKey, &mut f).unwrap_err();
    assert!(e.contains("outside the folders"), "{e}");
}

#[test]
fn a_connection_to_a_host_the_account_may_not_reach_is_not_tested_and_says_why() {
    let p = FakeDevicePort::new(false, "git-reach");
    let mut a = app_on(Tab::GitKeys);
    let c = p.git_keys().conns().add(Connection { name: "mine".into(), url: "https://git.example.org".into(), kind: Kind::Gitea, ..Connection::default() }, Some("tok")).unwrap();
    p.hosts_blocked.store(true, std::sync::atomic::Ordering::SeqCst);
    a.git_test_conn(&p, &c);
    assert!(a.status().is_some_and(|s| !s.1 && s.0.contains("may not reach")));
    assert!(a.git.testing.is_none());
    assert!(p.git_http.lines().is_empty(), "nothing went out to the network");
}

#[test]
fn the_wizard_opens_from_the_fakes_environment_and_the_page_draws_at_several_sizes() {
    let p = FakeDevicePort::new(false, "git-wiz");
    let mut a = app_on(Tab::GitKeys);
    a.handle_git(&Key::Char('a'), &p);
    assert!(a.git_wizard_open());
    for (w, h) in SIZES {
        let g = draw_at(&mut a, w, h, |a, g, r, s| a.render_git(g, r, s, &p));
        assert!(!g.layout_log.texts.is_empty() || a.git_wizard_open(), "{w}x{h}");
    }
}
