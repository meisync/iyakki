use super::*;

#[test]
fn a_report_round_trips_and_a_damaged_one_is_no_report() {
    let r = Report { pid: 18608, generation: 2, drm_fd: Some(9), card: "/dev/dri/card1".into(), first_frame: true };
    assert_eq!(Report::parse(&r.to_text()), Some(r.clone()));
    let fbdev = Report { pid: 7, generation: 1, drm_fd: None, card: String::new(), first_frame: false };
    assert_eq!(Report::parse(&fbdev.to_text()), Some(fbdev));
    assert_eq!(Report::parse("pid=12\ngeneration=1\n"), None, "half a report");
    assert_eq!(Report::parse("pid=lots\ngeneration=1\ndrm_fd=none\ncard=\nfirst_frame=0\n"), None);
    assert_eq!(Report::parse("pid=0\ngeneration=1\ndrm_fd=none\ncard=\nfirst_frame=0\n"), None, "no program has pid 0");
    assert_eq!(Report::parse(""), None);
}

#[test]
fn the_report_is_written_whole_and_read_back() {
    let root = iyakki_testkit::TestRoot::new("handover");
    let f = root.join("display");
    assert_eq!(read(&f), None, "no file, no report");
    let r = Report { pid: 5, generation: 1, drm_fd: Some(11), card: "/dev/dri/card0".into(), first_frame: false };
    write(&f, &r).unwrap();
    assert_eq!(read(&f), Some(r));
    assert!(!root.join("display.tmp").exists(), "the temporary file was renamed");
}

#[test]
fn every_open_of_a_card_is_a_new_generation_and_the_first_frame_is_kept() {
    let a = opened(None, 9, Some(4), "/dev/dri/card1");
    assert_eq!((a.generation, a.first_frame, a.drm_fd), (1, false, Some(4)));
    let shown = Report { first_frame: true, ..a };
    let b = opened(Some(&shown), 9, Some(6), "/dev/dri/card1");
    assert_eq!((b.generation, b.first_frame, b.drm_fd), (2, true, Some(6)), "the display was opened again: a new handle to keep, the program is still healthy");
}

#[test]
fn the_quiet_pan_is_skipped_once_and_the_kept_handle_is_taken_once() {
    set_quiet(true);
    assert!(quiet());
    assert!(take_quiet_pan(), "the first whole frame of a quiet start does not pan");
    assert!(!take_quiet_pan(), "a later whole frame (a screen that changed) pans as always");
    set_adopt(7, "/dev/dri/card1");
    assert_eq!(take_adopt(), Some((7, "/dev/dri/card1".to_string())));
    assert_eq!(take_adopt(), None);
    set_quiet(false);
    assert!(!quiet() && !take_quiet_pan());
}
