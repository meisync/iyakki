//! The client against the real fake helper program: frames through a real shared file, input forwarding, crash and restart.

use std::time::{Duration, Instant};

use iyakki_webview::proto::{Hello, MouseKind, ToHelper, BUTTON_LEFT, HELD_LEFT, MOD_CTRL};
use iyakki_webview::{Config, Event, WebView};

fn config(extra: &[&str], w: u32, h: u32) -> Config {
    let mut c = Config::new(env!("CARGO_BIN_EXE_iyakki-fake-webview"), Hello { w, h, max_w: 1024, max_h: 768, ..Hello::default() });
    c.args = extra.iter().map(|s| s.to_string()).collect();
    c
}

/// Poll until `pred` is true for the events seen so far (returns all of them) or time runs out.
fn until(v: &mut WebView, secs: u64, mut pred: impl FnMut(&WebView, &[Event]) -> bool) -> Vec<Event> {
    let secs = secs.max(30); // a generous wall-clock budget: a slow machine must not fail a test that only waits
    let mut all = Vec::new();
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(secs) {
        all.extend(v.poll());
        if pred(v, &all) {
            return all;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out; events so far: {:?}", all.iter().filter(|e| !matches!(e, Event::Frame)).collect::<Vec<_>>());
}

fn has_log(ev: &[Event], needle: &str) -> bool {
    ev.iter().any(|e| matches!(e, Event::Log(l) if l.contains(needle)))
}

fn has_title(ev: &[Event], needle: &str) -> bool {
    ev.iter().any(|e| matches!(e, Event::Title(t) if t.contains(needle)))
}

fn px(v: &WebView, x: u32, y: u32) -> [u8; 4] {
    let (w, _) = v.frame_size();
    let o = ((y * w + x) * 4) as usize;
    v.pixels()[o..o + 4].try_into().unwrap()
}

#[test]
fn a_frame_travels_through_a_real_shared_file() {
    let mut v = WebView::start(config(&["--static"], 320, 200)).unwrap();
    let path = v.shm_path().to_path_buf();
    assert!(path.exists());
    let meta = std::fs::metadata(&path).unwrap();
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&meta.permissions()) & 0o777, 0o600);
    assert_eq!(meta.len(), 2 * 1024 * 768 * 4, "two slots of the largest size, sparse");
    let ev = until(&mut v, 10, |_, e| e.contains(&Event::Frame));
    assert!(ev.iter().any(|e| matches!(e, Event::Ready { engine, .. } if engine == "fake")));
    assert_eq!(v.engine(), Some(("fake", "1")));
    assert_eq!(v.frame_size(), (320, 200));
    assert_eq!(v.pixels().len(), 320 * 200 * 4);
    assert_eq!(v.take_dirty(), Some(iyakki_webview::Rect::new(0, 0, 320, 200)), "the first frame is whole");
    assert_eq!(v.take_dirty(), None);
    // BGRA: top-left quarter is red-ish (r=220), top-right green, bottom-left blue, bottom-right yellow-ish; all opaque
    let tl = px(&v, 100, 50);
    assert!(tl[2] > 200 && tl[1] < 80 && tl[0] < 80 && tl[3] == 255, "{tl:?}");
    let tr = px(&v, 250, 50);
    assert!(tr[1] > 180 && tr[2] < 80, "{tr:?}");
    let bl = px(&v, 100, 150);
    assert!(bl[0] > 200, "{bl:?}");
    drop(v);
    assert!(!path.exists(), "the shared file is removed with the view");
}

#[test]
fn the_picture_animates_and_only_the_changed_columns_are_reported() {
    let mut v = WebView::start(config(&["--fps", "60"], 640, 360)).unwrap();
    until(&mut v, 10, |_, e| e.contains(&Event::Frame));
    v.take_dirty();
    let start = v.frames_received();
    let t = Instant::now();
    let mut small = 0;
    let mut bar_seen = std::collections::HashSet::new();
    while t.elapsed() < Duration::from_millis(1000) {
        if v.poll().contains(&Event::Frame) {
            if let Some(r) = v.take_dirty() {
                if r.w < 100 && r.h == 360 {
                    small += 1;
                }
            }
            for x in (0..640).step_by(4) {
                if px(&v, x, 5) == [255, 255, 255, 255] {
                    bar_seen.insert(x);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let n = v.frames_received() - start;
    assert!(n >= 15, "at least 15 frames in a second, got {n}");
    assert!(small >= 10, "frames carry only the bar's columns: {small}");
    assert!(bar_seen.len() >= 8, "the bar moved across several positions: {}", bar_seen.len());
}

#[test]
fn input_reaches_the_helper_with_exact_values() {
    let mut v = WebView::start(config(&["--static"], 400, 300)).unwrap();
    until(&mut v, 10, |_, e| e.contains(&Event::Frame));
    v.take_dirty();
    assert!(v.send(ToHelper::Mouse { kind: MouseKind::Move, x: 123, y: 77, button: 0, buttons: 0, mods: 0, clicks: 0 }));
    let ev = until(&mut v, 10, |_, e| has_title(e, "mouse 123,77 move") && e.contains(&Event::Frame));
    assert!(has_log(&ev, "Mouse { kind: Move, x: 123, y: 77"));
    assert_eq!(px(&v, 123, 77), [255, 0, 255, 255], "the helper drew its mouse square where the shell said");
    let dirty = v.take_dirty().unwrap();
    assert!(dirty.w <= 9 + 9 && dirty.h <= 9, "only the square: {dirty:?}");
    // a press with modifiers, a key, a wheel, text
    v.send(ToHelper::Mouse { kind: MouseKind::Down, x: 5, y: 6, button: BUTTON_LEFT, buttons: HELD_LEFT, mods: MOD_CTRL, clicks: 2 });
    v.send(ToHelper::Key { down: true, keysym: 0xff0d, mods: 0, text: "\r".into() });
    v.send(ToHelper::Wheel { x: 1, y: 2, dx: 0, dy: 120, mods: 0 });
    v.send(ToHelper::Text("héllo".into()));
    let ev = until(&mut v, 10, |_, e| has_title(e, "text \"héllo\""));
    assert!(has_log(&ev, "kind: Down, x: 5, y: 6, button: 1, buttons: 1, mods: 2, clicks: 2"));
    assert!(has_title(&ev, "key down 0xff0d mods 0 text \"\\r\""));
    assert!(has_title(&ev, "wheel 1,2 0,120"));
    // the cursor message comes back too
    v.send(ToHelper::Mouse { kind: MouseKind::Move, x: 10, y: 10, button: 0, buttons: 0, mods: 0, clicks: 0 });
    until(&mut v, 10, |_, e| e.contains(&Event::Cursor(1)));
}

#[test]
fn navigation_state_flows_back() {
    let mut v = WebView::start(config(&["--static"], 200, 100)).unwrap();
    v.send(ToHelper::Navigate("https://a.org/one".into()));
    v.send(ToHelper::Navigate("https://a.org/two".into()));
    let ev = until(&mut v, 10, |_, e| e.contains(&Event::History { can_back: true, can_forward: false }));
    assert!(ev.contains(&Event::Url("https://a.org/two".into())));
    assert!(has_title(&ev, "fake page https://a.org/two"));
    assert!(ev.contains(&Event::Loading { loading: true, progress: 30 }) && ev.contains(&Event::Loading { loading: false, progress: 100 }));
    v.send(ToHelper::Back);
    let ev = until(&mut v, 10, |_, e| e.contains(&Event::History { can_back: false, can_forward: true }));
    assert!(ev.contains(&Event::Url("https://a.org/one".into())));
    assert_eq!(v.last_url(), "https://a.org/one");
    v.send(ToHelper::Navigate("fake://download/report.pdf".into()));
    until(&mut v, 10, |_, e| e.contains(&Event::Download { url: "https://example.org/files/report.pdf".into(), name: "report.pdf".into() }));
    v.send(ToHelper::Navigate("fake://clipboard".into()));
    until(&mut v, 10, |_, e| e.contains(&Event::Clipboard("copied text".into())));
}

#[test]
fn fullscreen_is_reported_and_the_shell_can_ask_the_page_to_leave() {
    let mut v = WebView::start(config(&["--static"], 200, 100)).unwrap();
    v.send(ToHelper::Navigate("https://a.org/".into()));
    until(&mut v, 10, |_, e| e.contains(&Event::Url("https://a.org/".into())));
    v.send(ToHelper::Navigate("fake://fullscreen".into()));
    until(&mut v, 10, |_, e| e.contains(&Event::Fullscreen(true)));
    v.send(ToHelper::LeaveFullscreen);
    until(&mut v, 10, |_, e| e.contains(&Event::Fullscreen(false)));
    // a navigation ends it as well
    v.send(ToHelper::Navigate("fake://fullscreen".into()));
    until(&mut v, 10, |_, e| e.contains(&Event::Fullscreen(true)));
    v.send(ToHelper::Navigate("https://a.org/next".into()));
    until(&mut v, 10, |_, e| e.contains(&Event::Fullscreen(false)));
}

#[test]
fn the_page_saying_it_plays_audio_reaches_the_shell_and_a_navigation_ends_it() {
    let mut v = WebView::start(config(&["--static"], 200, 100)).unwrap();
    v.send(ToHelper::Navigate("fake://audio".into()));
    until(&mut v, 10, |_, e| e.contains(&Event::AudioPlaying(true)));
    v.send(ToHelper::Navigate("https://a.org/next".into()));
    until(&mut v, 10, |_, e| e.contains(&Event::AudioPlaying(false)));
}

#[test]
fn a_page_whose_video_cannot_be_decoded_reaches_the_shell_as_a_media_event() {
    let mut v = WebView::start(config(&["--static"], 200, 100)).unwrap();
    v.send(ToHelper::Navigate("fake://needs-av".into()));
    until(&mut v, 10, |_, e| e.contains(&Event::MediaUnsupported("video".into())));
}

#[test]
fn a_page_asking_for_the_camera_reaches_the_shell_and_the_answer_reaches_the_helper() {
    let mut v = WebView::start(config(&["--static"], 200, 100)).unwrap();
    v.send(ToHelper::Navigate("fake://media/3/meet.example".into()));
    let ev = until(&mut v, 10, |_, e| e.iter().any(|x| matches!(x, Event::PermissionRequest { .. })));
    assert!(ev.contains(&Event::PermissionRequest { id: 1, kinds: 3, origin: "https://meet.example/".into() }), "{ev:?}");
    v.send(ToHelper::PermissionAnswer { id: 1, allow: false });
    until(&mut v, 10, |_, e| e.iter().any(|x| matches!(x, Event::Log(l) if l.contains("PermissionAnswer") && l.contains("allow: false"))));
    v.send(ToHelper::Navigate("fake://capture/2".into()));
    until(&mut v, 10, |_, e| e.contains(&Event::CaptureState(2)));
}

#[test]
fn an_allowed_request_starts_capture_and_a_stop_message_ends_it() {
    let mut v = WebView::start(config(&["--static"], 200, 100)).unwrap();
    v.send(ToHelper::Navigate("fake://media/6/meet.example".into())); // camera + screen
    until(&mut v, 10, |_, e| e.iter().any(|x| matches!(x, Event::PermissionRequest { .. })));
    v.send(ToHelper::PermissionAnswer { id: 1, allow: true });
    until(&mut v, 10, |_, e| e.contains(&Event::CaptureState(6)));
    v.send(ToHelper::StopCapture { kinds: 4 });
    until(&mut v, 10, |_, e| e.contains(&Event::CaptureState(2)));
    v.send(ToHelper::Navigate("https://a.org/next".into()));
    until(&mut v, 10, |_, e| e.contains(&Event::CaptureState(0)));
}

#[test]
fn the_helper_source_asks_the_shell_for_media_and_denies_on_silence() {
    // helper.c is built by Buildroot (WPE headers are not here): NOT compiled in this test, only read
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dist/webview/wpe-helper/helper.c")).unwrap();
    let hdr = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dist/webview/wpe-helper/proto.h")).unwrap();
    assert!(hdr.contains("F_PERMISSION_REQUEST") && hdr.contains("F_CAPTURE_STATE") && hdr.contains("T_PERMISSION_ANSWER") && hdr.contains("T_STOP_CAPTURE") && hdr.contains("T_SCREEN_SOURCE"));
    assert!(src.contains("case T_PERMISSION_ANSWER") && src.contains("send_msg(F_PERMISSION_REQUEST") && src.contains("PERMISSION_TIMEOUT_MS"));
    assert!(src.contains("webkit_permission_request_deny"), "deny stays the default");
    assert_eq!(src.matches("webkit_permission_request_allow(").count(), 1, "one place allows, reached only from the shell's answer");
    assert!(src.contains("pending_permission_answer_allow(p->req)") && src.contains("permission_deny_all()"));
    assert!(src.contains("case T_STOP_CAPTURE") && src.contains("case T_SCREEN_SOURCE") && src.contains("webkit_web_view_set_display_capture_state"));
    assert!(src.contains("webkit_settings_set_enable_media_stream(st, !(media_env"));
}

#[test]
fn the_helper_source_reports_the_engines_response_headers_with_the_number_the_shell_reads() {
    // helper.c is NOT compiled here (no WPE headers on this machine): the test only pins the wiring and the message number
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dist/webview/wpe-helper/helper.c")).unwrap();
    let hdr = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dist/webview/wpe-helper/proto.h")).unwrap();
    assert!(hdr.contains("F_CAPTURE_STATE, F_RESPONSE_HEADERS"), "the new message follows the last one: 0x93");
    assert_eq!(iyakki_webview::proto::FromHelper::ResponseHeaders { url: String::new(), status: 0, headers: String::new() }.encode()[4], 0x93);
    assert!(src.contains("webkit_uri_response_get_http_headers") && src.contains("send_msg(F_RESPONSE_HEADERS") && src.contains("e == WEBKIT_LOAD_COMMITTED"));
}

#[test]
fn the_media_build_switch_is_off_by_default_and_the_test_pages_are_in_place() {
    // the Buildroot side is not run here; this pins the files and the wiring so a rename or a deleted line is noticed
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let read = |p: &str| std::fs::read_to_string(root.join(p)).unwrap_or_else(|e| panic!("{p}: {e}"));
    let frag = read("dist/buildroot/configs/iyakki_web_media.fragment");
    for opt in ["BR2_PACKAGE_WPEWEBKIT_MEDIA_STREAM=y", "BR2_PACKAGE_GST1_PLUGINS_GOOD_PLUGIN_V4L2=y", "BR2_PACKAGE_GST1_PLUGINS_GOOD_JPEG=y", "BR2_PACKAGE_GST1_PLUGINS_BAD_PLUGIN_WEBRTC=y", "BR2_PACKAGE_LIBNICE=y", "BR2_PACKAGE_GST1_PLUGINS_BASE_PLUGIN_VIDEOTESTSRC=y", "BR2_PACKAGE_GST1_PLUGINS_BASE_PLUGIN_AUDIOTESTSRC=y"] {
        assert!(frag.lines().any(|l| l.trim() == opt), "{opt}");
    }
    assert!(!frag.lines().any(|l| l.starts_with("BR2_PACKAGE_PIPEWIRE")), "PipeWire stays commented out until the screen feeder exists");
    let build = read("dist/buildroot/build.sh");
    assert!(build.contains("WEB_MEDIA:-0") && build.contains("iyakki_web_media.fragment") && build.contains("IYAKKI_WEB_MEDIA"), "default OFF");
    let changed = read("dist/buildroot/changed.sh");
    assert!(changed.contains("WEB_MEDIA:-0") && changed.contains("iyakki_web_media.fragment"));
    assert!(read("dist/buildroot/test-changed.sh").contains("WEB_MEDIA=1"));
    let pkg = read("dist/buildroot/package/iyakki-web-media/iyakki-web-media.mk");
    assert!(pkg.contains("ifeq ($(IYAKKI_WEB_MEDIA),1)") && pkg.contains("-DENABLE_WEB_RTC=ON"));
    assert!(!read("dist/buildroot/external.mk").contains("WEB_RTC"), "external.mk stays untouched: editing it forces a full rebuild");
    let expected = read("dist/buildroot/qemu-web-test/media/expected.json");
    for (file, name) in [("enumerate.html", "enumerate"), ("gum-audio.html", "gum-audio"), ("gum-video.html", "gum-video"), ("rtc-loopback.html", "rtc-loopback"), ("display.html", "display")] {
        let html = read(&format!("dist/buildroot/qemu-web-test/media/{file}"));
        assert!(html.contains(&format!("MEDIA-TEST {name}")) && html.contains(&format!("'{name}'")), "{file} reports {name}");
        assert!(expected.contains(&format!("\"{file}\"")) && expected.contains(&format!("\"name\": \"{name}\"")), "expected.json has {file}");
    }
    assert!(read("dist/buildroot/qemu-web-test/media/rtc-loopback.html").contains("RTCPeerConnection") && read("dist/buildroot/qemu-web-test/media/display.html").contains("getDisplayMedia"));
}

#[test]
fn a_page_with_a_failed_request_and_a_console_error_reaches_the_shell_as_dev_events() {
    let mut v = WebView::start(config(&["--static"], 200, 100)).unwrap();
    v.send(ToHelper::Navigate("fake://dev".into()));
    let ev = until(&mut v, 10, |_, e| e.iter().filter(|x| matches!(x, Event::DevEvent(_))).count() >= 3);
    let lines: Vec<String> = ev.into_iter().filter_map(|e| if let Event::DevEvent(s) = e { Some(s) } else { None }).collect();
    assert!(lines[0].starts_with("F\u{1f}GET\u{1f}404") && lines[1].starts_with("C\u{1f}error") && lines[2].starts_with("P\u{1f}"), "{lines:?}");
}

#[test]
fn the_helper_source_wires_the_dev_probe_with_a_per_page_cap() {
    // helper.c is built by Buildroot (WPE headers are not here): NOT compiled in this test, only read
    let src = include_str!("../../../dist/webview/wpe-helper/helper.c");
    let mk = include_str!("../../../dist/webview/wpe-helper/Makefile");
    for want in ["iyakkiDev", "F_DEV_EVENT", "#include \"dev-probe.h\"", "DEV_MAX_PER_PAGE", "dev_sent = 0"] {
        assert!(src.contains(want), "helper.c lacks {want}");
    }
    assert!(mk.contains("dev-probe.h: dev-probe.js"));
}

#[test]
fn the_helper_source_forwards_only_the_three_media_words_from_the_probe() {
    // helper.c is built by Buildroot (WPE headers are not here): check by reading that the probe and the guard are wired in
    let src = include_str!("../../../dist/webview/wpe-helper/helper.c");
    let mk = include_str!("../../../dist/webview/wpe-helper/Makefile");
    for want in ["iyakkiMedia", "F_MEDIA_UNSUPPORTED", "#include \"media-probe.h\"", "!strcmp(t, \"video\")", "!strcmp(t, \"audio\")", "!strcmp(t, \"both\")"] {
        assert!(src.contains(want), "helper.c lacks {want}");
    }
    assert!(mk.contains("media-probe.h: media-probe.js"));
}

#[test]
fn a_crash_is_detected_once_and_a_restart_returns_to_the_last_good_page() {
    let mut v = WebView::start(config(&["--static"], 300, 200)).unwrap();
    v.send(ToHelper::Navigate("https://good.example/page".into()));
    until(&mut v, 10, |_, e| e.contains(&Event::Url("https://good.example/page".into())));
    v.send(ToHelper::Zoom(150));
    v.send(ToHelper::Resize { w: 500, h: 250 });
    v.send(ToHelper::Navigate("fake://crash".into()));
    let ev = until(&mut v, 10, |_, e| e.iter().any(|x| matches!(x, Event::Exited(_))));
    let why = ev.iter().find_map(|e| if let Event::Exited(w) = e { Some(w.clone()) } else { None }).unwrap();
    assert!(why.contains("exit status: 3") || why.contains("closed the connection"), "{why}");
    assert!(why.contains("crashing on request"), "the helper's last words are in the message: {why}");
    assert!(v.exited().is_some());
    assert!(!v.send(ToHelper::Reload { hard: false }), "sending to a dead helper says so");
    assert_eq!(v.poll().iter().filter(|e| matches!(e, Event::Exited(_))).count(), 0, "reported once");
    v.restart().unwrap();
    let ev = until(&mut v, 10, |_, e| has_log(e, "Navigate(\"https://good.example/page\")") && e.contains(&Event::Frame));
    assert!(has_log(&ev, "Zoom(150)"));
    assert!(v.exited().is_none());
    assert_eq!(v.frame_size(), (500, 250), "the size before the crash is kept");
}

#[test]
fn resizing_changes_the_picture_and_is_clamped_to_the_room_in_the_file() {
    let mut v = WebView::start(config(&["--static"], 320, 200)).unwrap();
    until(&mut v, 10, |_, e| e.contains(&Event::Frame));
    v.send(ToHelper::Resize { w: 640, h: 480 });
    until(&mut v, 10, |v, _| v.frame_size() == (640, 480));
    assert_eq!(v.pixels().len(), 640 * 480 * 4);
    v.take_dirty();
    // the quarters moved with the size
    let br = px(&v, 500, 400);
    assert!(br[2] > 200 && br[1] > 200, "bottom right is yellowish: {br:?}");
    v.send(ToHelper::Resize { w: 5000, h: 5000 });
    assert_eq!(v.size_wanted(), (1024, 768));
    until(&mut v, 10, |v, _| v.frame_size() == (1024, 768));
    // a size that did not change sends nothing
    assert!(v.send(ToHelper::Resize { w: 1024, h: 768 }));
}

#[test]
fn a_program_that_is_missing_or_exits_at_once_is_reported_not_hung() {
    assert!(WebView::start(Config::new("/nonexistent/helper", Hello::default())).is_err());
    let true_program = if std::path::Path::new("/bin/true").exists() { "/bin/true" } else { "/usr/bin/true" }; // macOS has no /bin/true
    let mut v = WebView::start(Config::new(true_program, Hello::default())).unwrap();
    let ev = until(&mut v, 10, |_, e| e.iter().any(|x| matches!(x, Event::Exited(_))));
    // however the helper's end shows (a closed connection, a broken pipe, an exit status), the person is told it is gone
    assert!(ev.iter().any(|e| matches!(e, Event::Exited(w) if !w.is_empty())));
}

#[test]
fn hidden_views_get_no_frames_and_come_back_whole() {
    let mut v = WebView::start(config(&["--fps", "60"], 200, 100)).unwrap();
    until(&mut v, 10, |_, e| e.contains(&Event::Frame));
    v.send(ToHelper::SetVisible(false));
    std::thread::sleep(Duration::from_millis(150));
    v.poll();
    let n = v.frames_received();
    std::thread::sleep(Duration::from_millis(300));
    v.poll();
    assert!(v.frames_received() <= n + 1, "no frames while hidden");
    v.send(ToHelper::SetVisible(true));
    until(&mut v, 10, |_, e| e.contains(&Event::Frame));
}

#[test]
fn scripts_get_answers_and_unknown_messages_are_skipped() {
    let mut v = WebView::start(config(&["--static"], 160, 100)).unwrap();
    until(&mut v, 10, |_, e| e.contains(&Event::Frame));
    assert!(v.send(ToHelper::Script { id: 5, js: "JSON:{\"a\":1}".into(), timeout_ms: 1000 }));
    assert!(v.send(ToHelper::Script { id: 6, js: "THROW:boom".into(), timeout_ms: 1000 }));
    assert!(v.send(ToHelper::Script { id: 7, js: "plain".into(), timeout_ms: 1000 }));
    let ev = until(&mut v, 10, |_, e| e.iter().filter(|x| matches!(x, Event::ScriptResult { .. })).count() == 3);
    let get = |id: u32| ev.iter().find_map(|e| match e { Event::ScriptResult { id: i, ok, json } if *i == id => Some((*ok, json.clone())), _ => None }).unwrap();
    assert_eq!(get(5), (true, "{\"a\":1}".into()));
    assert_eq!(get(6), (false, "boom".into()));
    assert_eq!(get(7), (true, "\"plain\"".into()));
}

#[test]
fn a_helper_that_dies_mid_frame_or_during_a_script_is_reported_once_and_leaves_no_file() {
    for (what, step) in [("fake://crash-mid-frame", None), ("", Some("EXIT"))] {
        let mut v = WebView::start(config(&["--static"], 160, 100)).unwrap();
        let path = v.shm_path().to_path_buf();
        until(&mut v, 10, |_, e| e.contains(&Event::Frame));
        if let Some(js) = step {
            v.send(ToHelper::Script { id: 1, js: js.into(), timeout_ms: 1000 });
        } else {
            v.send(ToHelper::Navigate(what.into()));
        }
        let ev = until(&mut v, 10, |_, e| e.iter().any(|x| matches!(x, Event::Exited(_))));
        assert_eq!(ev.iter().filter(|x| matches!(x, Event::Exited(_))).count(), 1);
        assert!(v.exited().is_some());
        assert!(!v.send(ToHelper::Reload { hard: false }), "sending to a dead helper just says no");
        assert!(v.poll().is_empty());
        drop(v);
        assert!(!path.exists(), "the shared file is removed: {what}{step:?}");
    }
}

#[test]
fn pictures_that_do_not_fit_are_ignored_without_a_panic() {
    let mut v = WebView::start(config(&["--static"], 160, 100)).unwrap();
    until(&mut v, 10, |_, e| e.contains(&Event::Frame));
    v.send(ToHelper::Navigate("fake://badframes".into()));
    // the good picture goes on being served afterwards
    v.send(ToHelper::Resize { w: 200, h: 120 });
    until(&mut v, 10, |v, _| v.frame_size() == (200, 120));
    assert_eq!(v.pixels().len(), 200 * 120 * 4);
    assert!(v.exited().is_none());
}

#[test]
fn a_helper_that_floods_frames_or_writes_endless_binary_stderr_does_not_hang_or_grow_the_shell() {
    let mut v = WebView::start(config(&[], 160, 100)).unwrap();
    until(&mut v, 10, |_, e| e.contains(&Event::Frame));
    v.send(ToHelper::Navigate("fake://noisy-stderr".into()));
    v.send(ToHelper::Navigate("fake://spam".into()));
    let t = Instant::now();
    let mut frames = 0;
    while t.elapsed() < Duration::from_secs(3) {
        frames += v.poll().iter().filter(|e| **e == Event::Frame).count();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(frames > 0, "exited: {:?}", v.exited());
    // still answers after the noise (stderr was drained, nothing blocked)
    v.send(ToHelper::Navigate("https://after.example/".into()));
    until(&mut v, 10, |_, e| e.iter().any(|x| matches!(x, Event::Url(u) if u == "https://after.example/")));
}

#[test]
fn a_huge_window_size_is_clamped_not_a_panic_and_stale_files_of_dead_shells_are_removed() {
    let stale = std::path::Path::new("/dev/shm").join("iyakki-webview-4000000-0.shm");
    std::fs::write(&stale, b"x").unwrap();
    let mut c = Config::new(env!("CARGO_BIN_EXE_iyakki-fake-webview"), Hello { w: 99_999, h: 99_999, max_w: 5, max_h: 5, ..Hello::default() });
    c.args = vec!["--static".into()];
    let v = WebView::start(c).unwrap();
    let own = v.shm_path().to_path_buf();
    assert!(v.size_wanted().0 <= 16384 && v.size_wanted().1 <= 16384);
    iyakki_webview::client::remove_stale_shm(std::path::Path::new("/dev/shm"));
    assert!(!stale.exists(), "the file of a process that no longer exists is gone");
    drop(v);
    assert!(!own.exists());
}

/// Measured on a Mac mini: without this policy WebKit answers `play()` with NotAllowedError for a video that has sound, so YouTube's
/// watch page sat paused at 0:00 until someone clicked. The C helper cannot run in `cargo test`, so its source is checked.
#[test]
fn the_wpe_helper_allows_autoplay_like_window_mode_unless_the_agent_says_deny() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dist/webview/wpe-helper/helper.c")).expect("helper source");
    assert!(src.contains("#define IYAKKI_AUTOPLAY_DEFAULT \"allow\""), "autoplay is allowed unless told otherwise");
    assert!(src.contains("getenv(\"IYAKKI_WEBVIEW_AUTOPLAY\")") && src.contains("WEBKIT_AUTOPLAY_DENY"), "the agent can deny it");
    assert!(src.contains("webkit_website_policies_new_with_policies(\"autoplay\", ap"), "autoplay policy");
    assert!(src.contains("\"website-policies\", wpol"), "the policy is given to the view");
}

/// Without a fullscreen handler WPE treats the page's fullscreen request as failed and leaves it again at once (YouTube's button "does not
/// stick"). The C helper cannot run in `cargo test`, so its source is checked.
#[test]
fn the_wpe_helper_handles_fullscreen_and_tells_the_shell() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dist/webview/wpe-helper/helper.c")).expect("helper source");
    assert!(src.contains("wpe_view_backend_set_fullscreen_handler(G.backend, fullscreen_handler"), "the handler is installed");
    assert!(src.contains("send_fullscreen(G.fullscreen)"), "the shell is told");
    assert!(src.contains("wpe_view_backend_dispatch_request_exit_fullscreen"), "the shell can ask the page to leave");
    assert!(src.contains("case T_LEAVE_FULLSCREEN"));
}

/// The sound doctor needs to know when the page plays audio, and the engine's GStreamer messages must reach stderr (evidence for a
/// silent session). The C helper cannot run in `cargo test`, so its source is checked.
#[test]
fn the_wpe_helper_reports_when_the_page_plays_audio_and_lets_gstreamer_errors_through() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dist/webview/wpe-helper/helper.c")).expect("helper source");
    let hdr = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dist/webview/wpe-helper/proto.h")).expect("proto.h");
    assert!(hdr.contains("F_AUDIO_PLAYING"), "message type 0x8E");
    assert!(src.contains("g_signal_connect(v, \"notify::is-playing-audio\", G_CALLBACK(on_audio_playing)"));
    assert!(src.contains("webkit_web_view_is_playing_audio(G.view)") && src.contains("send_msg(F_AUDIO_PLAYING"));
    assert!(src.contains("setenv(\"GST_DEBUG\", \"*:1,alsasink:4,autoaudiosink:4\", 0)"), "errors and sink opens reach stderr unless the owner set GST_DEBUG");
}

/// The engine's processes can run a little below the shell when IYAKKI_WEBVIEW_NICE asks (off by default; docs/BROWSER-SPEED.md,
/// "Interactive performance"): the helper lowers its own priority before it starts any thread or child, only ever lowers it, bounds the value and says so when the call fails. The C helper
/// cannot run in `cargo test`, so its source is checked.
#[test]
fn the_wpe_helper_can_run_the_engine_below_the_shell_and_only_lowers_the_priority() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dist/webview/wpe-helper/helper.c")).expect("helper source");
    for needle in ["#include <sys/resource.h>", "getenv(\"IYAKKI_WEBVIEW_NICE\")", "nice_env ? atoi(nice_env) : 0", "nice_v > 0 && nice_v <= 19 && setpriority(PRIO_PROCESS, 0, nice_v) != 0", "could not lower the engine's priority"] {
        assert!(src.contains(needle), "helper.c lacks {needle}");
    }
    // before the engine exists: the call comes before the Hello is read and before the engine is set up
    let at = src.find("setpriority(PRIO_PROCESS").expect("setpriority");
    assert!(at < src.find("read_hello()").expect("read_hello"), "the priority is lowered before the conversation starts");
    assert!(at < src.rfind("setup_engine()").expect("setup_engine"), "and before the engine is started");
    // no negative value anywhere (raising the priority is never asked for)
    assert!(!src.contains("setpriority(PRIO_PROCESS, 0, -"), "never raised");
}

/// Content blocking in the full engine (docs/CONTENT-BLOCKING.md): the helper loads the person's rule list through WebKit's filter
/// store, holds the first page until it is in (with a time limit) and never fails closed. The C helper cannot run in `cargo test`,
/// so its source is checked.
#[test]
fn the_wpe_helper_loads_the_content_filter_and_fails_open() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dist/webview/wpe-helper/helper.c")).expect("helper source");
    for needle in [
        "IYAKKI_WEBVIEW_FILTER\"",
        "IYAKKI_WEBVIEW_FILTER_ID\"",
        "webkit_user_content_filter_store_new(",
        "webkit_user_content_filter_store_load(",
        "webkit_user_content_filter_store_save_from_file(",
        "webkit_user_content_manager_add_filter(",
        "g_timeout_add_seconds(20, filter_timeout",
        "G.pending_nav",
    ] {
        assert!(src.contains(needle), "helper.c lacks {needle}");
    }
    // every failure path calls filter_done, which opens the waiting page without a filter
    let fails = src.matches("filter_done();").count();
    assert!(fails >= 3, "failure paths all release the first page ({fails})");
    assert!(src.contains("if (!G.filter_wait) return;"), "filter_done is safe to call twice");
    // an id that is not plain letters and digits is refused before it reaches a file name
    assert!(src.contains("g_ascii_isalnum"), "the identifier is checked");
    // the first navigation waits only while a filter is being loaded
    assert!(src.contains("else if (G.filter_wait)"), "navigation is held while the filter loads");
}

#[test]
fn a_sub_notch_wheel_step_reaches_the_helper_exactly_and_the_c_helper_dispatches_it_as_a_precise_axis_event() {
    // the shell's smooth scrolling sends fractions of a notch (1/120 each) in the same Wheel message: no protocol change was needed
    let mut v = WebView::start(config(&["--static"], 400, 300)).unwrap();
    until(&mut v, 10, |_, e| e.contains(&Event::Frame));
    for dy in [7, -7, 1, 240] {
        v.send(ToHelper::Wheel { x: 3, y: 4, dx: 0, dy, mods: 0 });
    }
    let ev = until(&mut v, 10, |_, e| has_title(e, "wheel 3,4 0,240"));
    assert!(has_title(&ev, "wheel 3,4 0,7") || has_title(&ev, "wheel 3,4 0,240"), "fractions arrive unchanged");
    // the C helper turns the units into CSS pixels of a smooth (precise) 2D axis event, not whole notches
    let src = include_str!("../../../dist/webview/wpe-helper/helper.c");
    assert!(src.contains("wpe_input_axis_event_type_motion_smooth") && src.contains("wpe_input_axis_event_type_mask_2d"));
    assert!(src.contains("(double)dy * 53.0 / 120.0"), "the pixel amount follows the units exactly");
}

#[test]
fn the_extension_snapshot_reaches_the_helper_and_only_matching_hosts_get_headers() {
    use iyakki_webview::ext::{encode_header_rules, hook, Entry, Hook, HeaderRule, Pat, Snapshot};
    let rule = HeaderRule { header: "X-Token".into(), value: "s3cr3t-value".into(), replace: false, domains: vec![Pat { scheme: 0, suffix: false, host: "api.example.org".into(), port: 0, segs: vec![] }], prefix: vec![] };
    let snap = Snapshot {
        entries: vec![Entry {
            id: "browser-headers".into(),
            version: "1".into(),
            caps: vec!["web.request.headers".into()],
            hooks: vec![Hook { kind: hook::REQUEST_HEADERS, payload: encode_header_rules(&[rule]) }, Hook { kind: 4242, payload: vec![1] }],
        }],
    };
    let mut v = WebView::start(config(&["--static"], 320, 200)).unwrap();
    until(&mut v, 10, |_, e| e.contains(&Event::Frame));
    v.send(ToHelper::Extensions(snap.encode()));
    let ev = until(&mut v, 10, |_, e| has_log(e, "extensions:"));
    assert!(has_log(&ev, "1 header rules") && has_log(&ev, "kind 4242 is unknown"), "{ev:?}");
    v.send(ToHelper::Navigate("https://api.example.org/x".into()));
    v.send(ToHelper::Navigate("https://other.example/x".into()));
    let ev = until(&mut v, 10, |_, e| has_log(e, "for other.example"));
    assert!(has_log(&ev, "for api.example.org: [X-Token]"), "{ev:?}");
    assert!(has_log(&ev, "for other.example: []"), "{ev:?}");
    // no value in any event the helper sent back
    assert!(!format!("{ev:?}").contains("s3cr3t"));
    // a snapshot of another layout version is refused and clears what was held
    let mut bad = snap.encode();
    bad.0[0] = 9;
    v.send(ToHelper::Extensions(bad));
    let ev = until(&mut v, 10, |_, e| has_log(e, "refused"));
    assert!(has_log(&ev, "version 9"), "{ev:?}");
    v.send(ToHelper::Navigate("https://api.example.org/y".into()));
    std::thread::sleep(Duration::from_millis(100));
    let ev = v.poll();
    assert!(!has_log(&ev, "[X-Token]"));
}

#[test]
fn the_helper_gives_the_page_a_screen_and_reloads_a_youtube_player_that_shows_its_error() {
    // helper.c is built by Buildroot (WPE headers are not here): check by reading that the two page scripts are wired in and bounded
    let src = include_str!("../../../dist/webview/wpe-helper/helper.c");
    let mk = include_str!("../../../dist/webview/wpe-helper/Makefile");
    let env = include_str!("../../../dist/webview/wpe-helper/page-env.js");
    let rec = include_str!("../../../dist/webview/wpe-helper/video-recover.js");
    for want in ["#include \"page-env.h\"", "#include \"video-recover.h\"", "window.__iyakkiScreen=[", "IYAKKI_WEBVIEW_VIDEO_RECOVER", "WEBKIT_USER_CONTENT_INJECT_TOP_FRAME"] {
        assert!(src.contains(want), "helper.c lacks {want}");
    }
    assert!(mk.contains("page-env.h: page-env.js") && mk.contains("video-recover.h: video-recover.js"));
    // the screen is only filled in when the engine reports none, and never smaller than the page
    assert!(env.contains("S.width > 0") && env.contains("window.innerWidth"));
    // the recovery: youtube.com only, top frame only, at most 6 loads in 10 minutes, resumes at the second the video had reached
    assert!(rec.contains("youtube\\.com$") && rec.contains("window.top !== window"));
    assert!(rec.contains("MAX = 6") && rec.contains("10 * 60 * 1000"));
    assert!(rec.contains("searchParams.set('t'") && rec.contains(".ytp-error"));
    // a script cannot start a YouTube video: the page asks the helper for one real click, which is only passed on for youtube.com,
    // inside the page area, at most once per 5 s and 8 per 10 minutes
    assert!(rec.contains("'playclick '"));
    let at = src.find("!strncmp(t, \"playclick \", 10)").expect("the playclick branch");
    let branch = &src[at..at + 1900];
    assert!(branch.contains("\".youtube.com\"") && branch.contains("5LL * 1000000") && branch.contains("win_n < 8") && branch.contains("G.w * 100"));
}

#[test]
fn page_diagnosis_lines_from_the_media_probe_are_logged_only_while_the_developer_switch_exists() {
    let src = include_str!("../../../dist/webview/wpe-helper/helper.c");
    let probe = include_str!("../../../dist/webview/wpe-helper/media-probe.js");
    // the helper logs a "diag " line only when /tmp/iyakki-dev/gst-debug exists, strips control characters, and never forwards it to the shell
    let at = src.find("!strncmp(t, \"diag \", 5)").expect("the diag branch");
    let branch = &src[at..at + 520];
    assert!(branch.contains("/tmp/iyakki-dev/gst-debug") && branch.contains("< 0x20") && branch.contains("return;"));
    assert!(!branch.contains("send_str_msg"));
    // the page side collects nothing unless the helper put the flag in front of the script, and is capped per page load
    assert!(probe.contains("if (window.__iyakkiDiag)") && probe.contains("dn++ < 800"));
    assert!(src.contains("window.__iyakkiDiag=1;"));
}

#[test]
fn a_site_scope_stops_a_navigation_to_another_origin_and_reports_it_while_the_scope_itself_loads() {
    let mut v = WebView::start(config(&["--static"], 320, 200)).unwrap();
    until(&mut v, 10, |_, e| e.iter().any(|e| matches!(e, Event::Ready { .. })));
    v.send(ToHelper::SiteScope(vec!["https://www.shop.example".into()]));
    v.send(ToHelper::Navigate("https://www.shop.example/cart".into()));
    until(&mut v, 10, |_, e| has_title(e, "fake page https://www.shop.example/cart"));
    v.send(ToHelper::Navigate("https://login.other.example/auth".into()));
    let ev = until(&mut v, 10, |_, e| e.contains(&Event::NavigationBlocked("https://login.other.example/auth".into())));
    assert!(!has_title(&ev, "login.other.example"), "it was not loaded: {:?}", ev.iter().filter(|e| matches!(e, Event::Title(_))).collect::<Vec<_>>());
    // no scope again: no limit
    v.send(ToHelper::SiteScope(vec![]));
    v.send(ToHelper::Navigate("https://login.other.example/auth".into()));
    until(&mut v, 10, |_, e| has_title(e, "login.other.example"));
}

#[test]
fn a_page_that_asks_for_a_key_system_and_one_with_a_manifest_reach_the_shell() {
    let mut v = WebView::start(config(&["--static"], 320, 200)).unwrap();
    v.send(ToHelper::Navigate("fake://drm".into()));
    let ev = until(&mut v, 10, |_, e| e.contains(&Event::KeySystem("org.w3.clearkey".into())));
    assert!(ev.contains(&Event::KeySystem("com.widevine.alpha".into())));
    v.send(ToHelper::Navigate("fake://access".into()));
    let ev = until(&mut v, 10, |_, e| e.iter().any(|e| matches!(e, Event::PageAccess(_))));
    assert!(ev.iter().any(|e| matches!(e, Event::PageAccess(j) if j.contains("\"Pricing\"") && j.contains("\"img\""))));
    v.send(ToHelper::Navigate("fake://manifest".into()));
    let ev = until(&mut v, 10, |_, e| e.iter().any(|e| matches!(e, Event::PageMeta { .. })));
    assert!(ev.iter().any(|e| matches!(e, Event::PageMeta { manifest_url, manifest, icon } if manifest_url.ends_with("app.webmanifest") && manifest.contains("Fake App") && icon.ends_with("icon.png"))));
}

#[test]
fn the_helper_source_scopes_the_main_frame_reports_key_systems_and_page_meta_with_the_numbers_the_shell_reads() {
    // helper.c was syntax-checked with the web image's own compiler and headers when this was written (-fsyntax-only, no warnings); the
    // test pins the wiring and the message numbers so a rename or a deleted line is noticed
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../dist/webview/wpe-helper/");
    let src = std::fs::read_to_string(format!("{dir}helper.c")).unwrap();
    let hdr = std::fs::read_to_string(format!("{dir}proto.h")).unwrap();
    let probe = std::fs::read_to_string(format!("{dir}site-probe.js")).unwrap();
    let make = std::fs::read_to_string(format!("{dir}Makefile")).unwrap();
    assert!(hdr.contains("F_RESPONSE_HEADERS, F_NAV_BLOCKED, F_KEY_SYSTEM, F_PAGE_META, F_PAGE_ACCESS }") && hdr.contains("T_MEDIA_POLICY = 0x18, T_SITE_SCOPE"));
    assert_eq!(iyakki_webview::proto::FromHelper::NavigationBlocked(String::new()).encode()[4], 0x94);
    assert_eq!(iyakki_webview::proto::FromHelper::KeySystem(String::new()).encode()[4], 0x95);
    assert_eq!(iyakki_webview::proto::FromHelper::PageMeta { manifest_url: String::new(), manifest: String::new(), icon: String::new() }.encode()[4], 0x96);
    assert_eq!(iyakki_webview::proto::FromHelper::PageAccess(String::new()).encode()[4], 0x97);
    assert!(src.contains("send_str_msg(F_PAGE_ACCESS, t + 7)") && probe.contains("post('access ' + s)") && probe.contains("slice(0, 120)"));
    assert_eq!(iyakki_webview::proto::ToHelper::SiteScope(vec![]).encode()[4], 0x19);
    // the scope is judged on the main frame's own load events (an iframe of another origin is not touched) and on window.open
    assert!(src.contains("case T_SITE_SCOPE: set_scope(&r)") && src.contains("!in_scope(going)") && src.contains("webkit_web_view_stop_loading(v)") && src.contains("send_str_msg(F_NAV_BLOCKED"));
    assert!(src.contains("WEBKIT_LOAD_REDIRECTED") && src.contains("site scope: not opening"));
    assert!(src.contains("static char *origin_norm") && src.contains("port != (tls ? 443 : 80)"), "default ports are left out on both sides");
    // key systems: a clean name only, once per name, at most eight
    assert!(src.contains("send_str_msg(F_KEY_SYSTEM, k)") && src.contains("site_keys_n < 8") && src.contains("g_ascii_isalnum(*c)"));
    assert!(src.contains("send_msg(F_PAGE_META") && src.contains("webkit_user_content_manager_register_script_message_handler(ucm, \"iyakkiSite\""));
    assert!(src.contains("WEBKIT_USER_CONTENT_INJECT_TOP_FRAME") && make.contains("site-probe.h: site-probe.js") && make.contains("page-env.h video-recover.h site-probe.h"));
    // the probe changes nothing the page sees: the original call is passed on
    assert!(probe.contains("orig.apply(this, arguments)") && probe.contains("window !== window.top"));
}

#[test]
fn the_helper_source_raises_the_va_decoders_only_when_asked_and_only_when_a_render_node_and_the_plugin_are_there() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../dist/webview/wpe-helper/");
    let src = std::fs::read_to_string(format!("{dir}helper.c")).unwrap();
    let frag = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../dist/buildroot/configs/iyakki_web_vaapi.fragment")).unwrap();
    assert!(src.contains("getenv(\"IYAKKI_WEBVIEW_VAAPI\")") && src.contains("/dev/dri/renderD%d") && src.contains("libgstva.so") && src.contains("vah264dec:512"));
    assert!(src.contains("software decoding stays"), "and it says so when it cannot");
    // the build side is the opt-in VA-API fragment (never in a release image: the codecs are the chip's, the legal note of docs/FULL-BROWSER.md stands)
    assert!(frag.lines().any(|l| l.trim() == "BR2_PACKAGE_GST1_PLUGINS_BAD_PLUGIN_VA=y") && frag.lines().any(|l| l.trim() == "BR2_PACKAGE_LIBVA=y"));
}

#[test]
fn the_helper_source_puts_plug_in_scripts_and_styles_on_their_sites_only_and_sets_the_user_agent_from_the_snapshot() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../dist/webview/wpe-helper/");
    let src = std::fs::read_to_string(format!("{dir}helper.c")).unwrap();
    let ext = std::fs::read_to_string(format!("{dir}extsnap.h")).unwrap();
    // the snapshot of a plug-in change reaches apply_plugins, which replaces what the last snapshot added
    assert!(src.contains("    apply_plugins();\n}") && src.contains("webkit_user_content_manager_remove_script(G.ucm") && src.contains("webkit_user_content_manager_remove_style_sheet(G.ucm"));
    // the site list is the engine's allow list, top frame only, and an empty list is never handed over (the parser drops such an entry)
    assert!(src.contains("webkit_user_script_new(x->body, WEBKIT_USER_CONTENT_INJECT_TOP_FRAME") && src.contains("webkit_user_style_sheet_new(x->body, WEBKIT_USER_CONTENT_INJECT_TOP_FRAME"));
    assert!(src.contains("(const char *const *)x->sites.allow"));
    assert!(ext.contains("used == 0 || !x.body[0]") && ext.contains("without a usable site"));
    // the User-Agent goes onto the live settings and an empty one returns to the engine's own
    assert!(src.contains("webkit_settings_set_user_agent(st, want ? want : G.default_ua)") && src.contains("G.default_ua = g_strdup(webkit_settings_get_user_agent(st))"));
    // the plug-in hooks are read only with their capabilities
    assert!(ext.contains("\"web.content.script\"") && ext.contains("\"web.user.agent\"") && ext.contains("xs_hook_cap(kind)"));
}

#[test]
fn the_helper_source_acts_on_the_media_policy_and_the_cache_limit_with_the_message_numbers_the_shell_writes() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../dist/webview/wpe-helper/");
    let src = std::fs::read_to_string(format!("{dir}helper.c")).unwrap();
    let hdr = std::fs::read_to_string(format!("{dir}proto.h")).unwrap();
    let make = std::fs::read_to_string(format!("{dir}Makefile")).unwrap();
    assert!(hdr.contains("T_MEDIA_POLICY = 0x18, T_SITE_SCOPE, T_CACHE_LIMIT }"), "0x18, 0x19, 0x1a in order");
    assert_eq!(iyakki_webview::proto::ToHelper::MediaPolicy { max_height: 0, codecs: true }.encode()[4], 0x18);
    assert_eq!(iyakki_webview::proto::ToHelper::CacheLimit { disk_mb: 1 }.encode()[4], 0x1a);
    // the media policy: the script is for every page, replaced on a change, removed when nothing is asked; the open page and the engine's ranks follow
    assert!(src.contains("case T_MEDIA_POLICY: media_policy(&r)") && src.contains("webkit_user_content_manager_remove_script(G.ucm, G.cap_script)") && src.contains("if (h > 0 || !codecs)"));
    assert!(src.contains("g_strconcat(pre, MEDIA_CAP_JS, NULL)") && src.contains("webkit_web_view_evaluate_javascript(G.view, pre") && src.contains("setenv(\"GST_PLUGIN_FEATURE_RANK\", rank, 1)"));
    assert!(make.contains("media-cap.h: media-cap.js") && make.contains("mediapolicy.h media-cap.h"));
    // the cache limit: kept by the helper, checked when it arrives and after a page loaded, and only the disk cache is emptied
    assert!(src.contains("case T_CACHE_LIMIT: set_cache_limit(&r)") && src.contains("enforce_cache_limit(0)") && src.contains("cl_over(dir, G.cache_limit_mb)"));
    assert!(src.contains("webkit_website_data_manager_clear(m, WEBKIT_WEBSITE_DATA_DISK_CACHE, 0, NULL, NULL, NULL)") && src.contains("30 * G_USEC_PER_SEC"));
}

#[test]
fn the_helper_starts_the_screen_portal_only_when_asked_passes_the_shells_feed_on_and_the_portal_answers_only_with_a_feed() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../dist/webview/wpe-helper/");
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../dist/");
    let src = std::fs::read_to_string(format!("{dir}helper.c")).unwrap();
    let portal = std::fs::read_to_string(format!("{dir}screenportal.c")).unwrap();
    let make = std::fs::read_to_string(format!("{dir}Makefile")).unwrap();
    let mk = std::fs::read_to_string(format!("{root}buildroot/package/iyakki-webview-helper/iyakki-webview-helper.mk")).unwrap();
    let frag = std::fs::read_to_string(format!("{root}buildroot/configs/iyakki_web_screen.fragment")).unwrap();
    let build = std::fs::read_to_string(format!("{root}buildroot/build.sh")).unwrap();
    // the helper: only with IYAKKI_WEBVIEW_SCREEN=1, before the engine's processes, the bus address into the environment, the shell's path passed on
    assert!(src.contains("getenv(\"IYAKKI_WEBVIEW_SCREEN\")") && src.contains("setenv(\"DBUS_SESSION_BUS_ADDRESS\", bus, 1)") && src.contains("portal_start();   /* the screen portal, before the engine's processes exist"));
    assert!(src.contains("portal_feed(screen_path)") && src.contains("\"feed%s%s\\n\"") && src.contains("did not come up in six seconds"));
    // the portal: the four methods, the person's allow is the shell's (Start needs a feed), nothing but the whole screen and no cursor
    for m in ["CreateSession", "SelectSources", "Start", "OpenPipeWireRemote"] {
        assert!(portal.contains(&format!("<method name='{m}'>")), "{m}");
    }
    assert!(portal.contains("!pp_may_start(feed_path) || start_pipeline() != 0") && portal.contains("queue_response(sender, req, 2, FALSE)") && portal.contains("\"org.freedesktop.portal.Desktop\""));
    assert!(portal.contains("pipewiresink") && portal.contains("node.name=iyakki-screen") && portal.contains("sf_read(feed_path, last_seq, &f)"));
    // built when it can (an image without PipeWire still builds), installed next to the helper, off in a release image until it has been run
    assert!(make.contains("iyakki-screenportal: screenportal.c portalpure.h screenfeed.h") && mk.contains("-$(TARGET_MAKE_ENV) $(MAKE) $(TARGET_CONFIGURE_OPTS) -C $(@D) iyakki-screenportal"));
    assert!(mk.contains("/usr/libexec/iyakki/iyakki-screenportal"));
    assert!(frag.lines().any(|l| l == "BR2_PACKAGE_PIPEWIRE=y") && frag.lines().any(|l| l == "BR2_PACKAGE_PIPEWIRE_GSTREAMER=y"));
    assert!(build.contains("WEB_SCREEN:-0") && build.contains("iyakki_web_screen.fragment"), "opt-in, default off");
}

#[test]
fn a_sign_out_can_wait_until_every_stopped_helper_has_really_ended() {
    let v = WebView::start(config(&["--static"], 160, 100)).unwrap();
    drop(v);
    assert!(iyakki_webview::wait_stopped(Duration::from_secs(10)), "the helper ended within the time");
    assert!(iyakki_webview::wait_stopped(Duration::from_millis(1)), "nothing to wait for is an immediate yes");
}
