use super::*;

#[test]
fn test_expires_constant() {
    assert_eq!(EXPIRIES[0], ("1 hour", 3600));
    assert_eq!(EXPIRIES[1], ("1 day", 86400));
    assert_eq!(EXPIRIES[2], ("7 days", 604800));
    assert_eq!(EXPIRIES[3], ("never", 0));
}

#[test]
fn test_mode_default() {
    assert_eq!(Mode::default(), Mode::Files);
}

#[test]
fn test_access_default() {
    assert_eq!(Access::default(), Access::Token);
}

#[test]
fn test_access_label_token() {
    assert_eq!(Access::Token.label(), "secret link");
}

#[test]
fn test_access_label_password() {
    assert_eq!(Access::Password.label(), "password");
}

#[test]
fn test_access_label_open() {
    assert_eq!(Access::Open.label(), "anyone on the local network");
}

#[test]
fn test_access_label_local() {
    assert_eq!(Access::Local.label(), "this machine only");
}

#[test]
fn test_share_cfg_default() {
    let cfg = ShareCfg::default();
    assert_eq!(cfg.id, "");
    assert_eq!(cfg.name, "");
    assert_eq!(cfg.folder, "");
    assert_eq!(cfg.mode, Mode::Files);
    assert_eq!(cfg.access, Access::Token);
    assert_eq!(cfg.upload, false);
    assert_eq!(cfg.mkdir, false);
    assert_eq!(cfg.overwrite, false);
    assert_eq!(cfg.show_hidden, false);
    assert_eq!(cfg.max_upload_mb, 0);
    assert_eq!(cfg.bind, "");
    assert_eq!(cfg.port, 0);
    assert_eq!(cfg.token, "");
    assert_eq!(cfg.pass_hash, "");
    assert_eq!(cfg.expiry_secs, 0);
    assert_eq!(cfg.expires_at, 0);
    assert_eq!(cfg.keep_running, false);
    assert_eq!(cfg.owner, "");
    assert_eq!(cfg.package_drop, false);
}

#[test]
fn test_draft_default() {
    let draft = Draft::default();
    assert_eq!(draft.name, "");
    assert_eq!(draft.folder, "");
    assert_eq!(draft.mode, Mode::Files);
    assert_eq!(draft.access, Access::Token);
    assert_eq!(draft.upload, false);
    assert_eq!(draft.mkdir, false);
    assert_eq!(draft.overwrite, false);
    assert_eq!(draft.show_hidden, false);
    assert_eq!(draft.max_upload_mb, 0);
    assert_eq!(draft.bind, "");
    assert_eq!(draft.port, 0);
    assert_eq!(draft.password, "");
    assert_eq!(draft.expiry_secs, 0);
    assert_eq!(draft.keep_running, false);
    assert_eq!(draft.confirm_open, false);
}

#[test]
fn test_draft_of() {
    let cfg = ShareCfg {
        name: "test".to_string(),
        folder: "/home/pat".to_string(),
        mode: Mode::Website,
        access: Access::Open,
        upload: true,
        mkdir: true,
        overwrite: true,
        show_hidden: true,
        max_upload_mb: 100,
        bind: "192.0.2.1".to_string(),
        port: 8080,
        token: "token123".to_string(),
        pass_hash: "hash456".to_string(),
        expiry_secs: 3600,
        expires_at: 1234567890,
        keep_running: true,
        owner: "owner".to_string(),
        package_drop: false,
        id: "id789".to_string(),
    };
    let draft = draft_of(&cfg);
    assert_eq!(draft.name, "test");
    assert_eq!(draft.folder, "/home/pat");
    assert_eq!(draft.mode, Mode::Website);
    assert_eq!(draft.access, Access::Open);
    assert_eq!(draft.upload, true);
    assert_eq!(draft.mkdir, true);
    assert_eq!(draft.overwrite, true);
    assert_eq!(draft.show_hidden, true);
    assert_eq!(draft.max_upload_mb, 100);
    assert_eq!(draft.bind, "192.0.2.1");
    assert_eq!(draft.port, 8080);
    assert_eq!(draft.password, "");
    assert_eq!(draft.expiry_secs, 3600);
    assert_eq!(draft.keep_running, true);
    assert_eq!(draft.confirm_open, true);
}
