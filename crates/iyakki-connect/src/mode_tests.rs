use super::*;

fn args(a: &[&str]) -> Vec<String> {
    a.iter().map(|s| s.to_string()).collect()
}

#[test]
fn the_mode_argument_is_one_of_three_words_or_an_error_that_names_them() {
    assert_eq!(from_args(&args(&["x", "--mode", "pixel"])), Ok(Some(Mode::Pixel)));
    assert_eq!(from_args(&args(&["x", "--mode", "FRAME"])), Ok(Some(Mode::Frame)));
    assert_eq!(from_args(&args(&["x", "--mode", "my-browser"])), Ok(Some(Mode::Browser)));
    assert_eq!(from_args(&args(&["x"])), Ok(None));
    assert!(from_args(&args(&["x", "--mode", "vnc"])).unwrap_err().contains("browser, pixel or frame"));
    assert!(from_args(&args(&["x", "--mode"])).unwrap_err().contains("needs a word"));
}

#[test]
fn the_own_browser_mode_uses_the_window_when_the_instance_serves_it() {
    let p = plan(Mode::Browser, &Probe::Served, "box.local:8443");
    assert_eq!((p.shown, p.direct, p.notice), (Mode::Browser, None, None));
}

#[test]
fn the_own_browser_mode_falls_back_to_the_picture_with_a_loud_notice_and_the_reason() {
    let p = plan(Mode::Browser, &Probe::NotServed("the instance answers 404 for it: client connections (experimental) are off there".into()), "box.local:8443");
    assert_eq!((p.asked, p.shown), (Mode::Browser, Mode::Pixel));
    assert_eq!(p.direct.as_deref(), Some("https://box.local:8443/"));
    let n = p.notice.expect("never a silent fallback");
    assert!(n.contains("Your own browser mode is not available on box.local:8443") && n.contains("answers 404") && n.contains("screen picture") && n.contains("fingerprint"), "{n}");
}

#[test]
fn pixel_and_frame_open_the_instances_own_pages_without_the_window() {
    let p = plan(Mode::Pixel, &Probe::NotServed("x".into()), "h:1");
    assert_eq!((p.shown, p.direct.as_deref(), p.notice), (Mode::Pixel, Some("https://h:1/"), None));
    let f = plan(Mode::Frame, &Probe::Served, "h:1");
    assert_eq!((f.shown, f.direct.as_deref(), f.notice), (Mode::Frame, Some("https://h:1/frame/"), None));
}

#[test]
fn the_mode_asked_for_is_kept_per_instance_in_a_private_file() {
    use std::os::unix::fs::PermissionsExt;
    let d = std::path::PathBuf::from("/tmp").join(format!("iyk-conn-mode-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let s = Saved::new(&d);
    assert_eq!(s.get("a:1"), None);
    s.set("a:1", Mode::Frame).unwrap();
    s.set("b:2", Mode::Pixel).unwrap();
    s.set("a:1", Mode::Browser).unwrap();
    assert_eq!((s.get("a:1"), s.get("b:2")), (Some(Mode::Browser), Some(Mode::Pixel)));
    assert_eq!(std::fs::metadata(d.join("instance-modes.json")).unwrap().permissions().mode() & 0o077, 0);
    std::fs::write(d.join("instance-modes.json"), "{ not json").unwrap();
    assert_eq!(s.get("a:1"), None, "a damaged file is not trusted");
    let _ = std::fs::remove_dir_all(&d);
}
