//! The screen of a browser tab drawn by the program `iyakki-ui` (F-SDK-1420, F-SDK-1421): `UiScreen` against a fake peer that plays the program's
//! part through the broker's program-side calls (what the UI socket serves as `WebSessions`): takes the open command, redeems the token, draws into
//! the per-session file, reports. No shell anywhere in this test.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use iyakki_remote::input::Input;
use iyakki_remote::screen::Screen;
use iyakki_remote::uiscreen::UiScreen;
use iyakki_sec::policy::Role;
use iyakki_webview::proto::Rect;
use iyakki_websession::frame::FrameWriter;
use iyakki_websession::{AppReply, AppReq, Broker, Cmd, FrameReady, Op, RawInput, Report};

struct Rig {
    broker: Arc<Broker>,
    dir: PathBuf,
    audit: Arc<Mutex<Vec<String>>>,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn rig(tag: &str) -> Rig {
    let dir = PathBuf::from("/tmp").join(format!("iyk-uis-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let broker = Arc::new(Broker::new(dir.clone()));
    let audit: Arc<Mutex<Vec<String>>> = Arc::default();
    let sink = audit.clone();
    broker.set_audit(Arc::new(move |who, ev, what| sink.lock().unwrap().push(format!("{who} {ev} {what}"))));
    broker.poll();
    Rig { broker, dir, audit }
}

impl Rig {
    fn audit(&self) -> String {
        self.audit.lock().unwrap().join("\n")
    }

    /// The program takes the open command of the newest session and redeems its token, as it would.
    fn program_opens(&self) -> (String, String) {
        let cmds = self.broker.poll();
        let c = cmds.iter().rev().find(|c| matches!(c.op, Op::Open { .. })).expect("the core queued an open command");
        let Op::Open { account, token, .. } = &c.op else { unreachable!() };
        self.broker.redeem(&c.session, account, token).expect("the token is the core's");
        (c.session.clone(), account.clone())
    }

    fn draw(&self, session: &str, w: u32, h: u32, v: u8) -> (FrameWriter, Vec<u8>) {
        let mut fw = FrameWriter::create(&self.dir, session).unwrap();
        let rgba: Vec<u8> = (0..w * h * 4).map(|i| (i as u8).wrapping_add(v)).collect();
        fw.write(w, h, &rgba).unwrap();
        (fw, rgba)
    }
}

fn screen(r: &Rig, who: &str) -> (UiScreen, String) {
    let s = UiScreen::open(r.broker.clone(), who, Role::Admin, Some("pw".into())).ok().expect("a session opens while the program is there");
    let (id, account) = r.program_opens();
    assert_eq!((id.as_str(), account.as_str()), (s.session_id(), who));
    (s, id)
}

fn kinds(cmds: &[Cmd]) -> Vec<String> {
    cmds.iter().map(|c| format!("{:?}", c.op)).collect()
}

#[test]
fn a_person_s_screen_cannot_open_while_the_program_is_not_there_and_says_why() {
    let dir = PathBuf::from("/tmp").join(format!("iyk-uis-none-{}", std::process::id()));
    let broker = Arc::new(Broker::new(dir));
    let e = UiScreen::open(broker, "ann", Role::Admin, None).err().expect("refused");
    match e {
        iyakki_remote::screen::LoginError::Other(m) => assert!(m.contains("not running"), "{m}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_first_picture_is_the_whole_and_the_next_only_the_changed_part_as_png_pieces() {
    let r = rig("pieces");
    let (mut s, id) = screen(&r, "ann");
    let (mut fw, rgba) = r.draw(&id, 100, 80, 3);
    r.broker.report(&id, "ann", Report::Frame(FrameReady::new(1, 100, 80, &[Rect::new(10, 20, 30, 40)]))).unwrap();
    let f = s.step().expect("a picture");
    assert_eq!((f.x, f.y, f.w, f.h), (0, 0, 100, 80), "the first picture is whole whatever was said changed");
    assert_eq!(&f.png[..8], b"\x89PNG\r\n\x1a\n");
    let png = tiny_skia::Pixmap::decode_png(&f.png).unwrap();
    assert_eq!((png.width(), png.height()), (100, 80));
    // a part changed: only that part comes, cut from the file
    let mut rgba2 = rgba.clone();
    for row in 20..60usize {
        for col in 10..40usize {
            rgba2[(row * 100 + col) * 4] ^= 0xff;
        }
    }
    fw.write(100, 80, &rgba2).unwrap();
    r.broker.report(&id, "ann", Report::Frame(FrameReady::new(2, 100, 80, &[Rect::new(10, 20, 30, 40)]))).unwrap();
    let f = s.step().expect("the piece");
    assert_eq!((f.x, f.y, f.w, f.h), (10, 20, 30, 40));
    let png = tiny_skia::Pixmap::decode_png(&f.png).unwrap();
    assert_eq!((png.width(), png.height()), (30, 40));
    assert!(s.step().is_none(), "nothing more is announced, nothing more is sent");
    assert!(!s.finished());
}

#[test]
fn in_stream_mode_the_whole_picture_comes_as_pixels_and_only_through_take_pixels() {
    let r = rig("stream");
    let (mut s, id) = screen(&r, "ann");
    s.set_stream(true);
    s.arm();
    let (_fw, rgba) = r.draw(&id, 64, 48, 9);
    r.broker.report(&id, "ann", Report::Frame(FrameReady::new(1, 64, 48, &[Rect::new(0, 0, 64, 48)]))).unwrap();
    assert!(s.step().is_none(), "no piece in stream mode");
    let p = s.take_pixels().expect("the whole picture");
    assert_eq!((p.w, p.h), (64, 48));
    assert_eq!(p.rgba, rgba);
    assert!(s.take_pixels().is_none(), "once per picture");
    // and the program was told
    let ops: Vec<Op> = r.broker.poll().into_iter().map(|c| c.op).collect();
    assert!(ops.contains(&Op::Stream(true)) && ops.contains(&Op::Arm), "{ops:?}");
}

#[test]
fn every_kind_of_input_reaches_the_program_as_the_browser_sent_it_and_what_the_connection_answers_does_not() {
    let r = rig("input");
    let (mut s, id) = screen(&r, "ann");
    s.viewing(true);
    s.input(Input::Raw(RawInput::Key { key: "ArrowLeft".into(), code: Some("ArrowLeft".into()), ctrl: true, alt: true, shift: false }));
    s.input(Input::Raw(RawInput::MouseDown(4, 5)));
    s.input(Input::Raw(RawInput::Paste("x".into())));
    s.input(Input::Size(800, 600));
    s.input(Input::Shift(true));
    s.input(Input::Full);
    s.input(Input::Speech(iyakki_agent::hostvoice::FromClient::Ended { id: 3 }));
    // the connection's own business never reaches the program
    s.input(Input::Hello { v: 2, deflate: true });
    s.input(Input::Ack(1));
    s.input(Input::Ping { ts: 1, rtt: None });
    s.input(Input::Media { kind: iyakki_agent::browsermedia::Kind::Mic, on: true });
    s.input(Input::AudioOut(true));
    s.input(Input::Rich { kind: iyakki_agent::browsermedia::ClipKind::Html, bytes: b"<p>x</p>".to_vec() });
    let cmds = r.broker.poll();
    assert!(cmds.iter().all(|c| c.session == id));
    let mut got: Vec<String> = kinds(&cmds);
    // the page's device state goes first, with the connection (F-SDK-1441); sizes only in its line
    assert!(got[0].starts_with("Media(state changed, mic 0 bytes"), "{got:?}");
    got.remove(0);
    assert_eq!(got.len(), 8, "{got:?}");
    assert!(got[0].starts_with("Viewing(true)") && got[1].contains("<text or key>") && got[2].contains("MouseDown(4, 5)") && got[3].contains("<text or key>"));
    assert_eq!(&got[4..], ["Size(800, 600)", "Shift(true)", "Full", "Speech"]);
}

#[test]
fn copy_pointer_clipboard_request_speech_and_a_copied_picture_come_back_from_the_program() {
    let r = rig("back");
    let (mut s, id) = screen(&r, "ann");
    r.broker.report(&id, "ann", Report::Copy("copied text".into())).unwrap();
    r.broker.report(&id, "ann", Report::Cursor(iyakki_webview::proto::cursor::TEXT)).unwrap();
    r.broker.report(&id, "ann", Report::ClipRequest).unwrap();
    r.broker.report(&id, "ann", Report::Speech(vec!["{\"t\":\"speak\"}".into()])).unwrap();
    let rgba = vec![10u8, 20, 30, 255, 40, 50, 60, 255];
    r.broker.report(&id, "ann", Report::RichCopy { kind: "image".into(), w: 2, h: 1, hex: iyakki_websession::wire::hex(&rgba) }).unwrap();
    assert!(s.step().is_none());
    assert_eq!(s.take_copy().as_deref(), Some("copied text"));
    assert_eq!(s.take_cursor(), Some("text"));
    assert!(s.take_clip_request());
    assert!(!s.take_clip_request(), "once");
    assert_eq!(s.take_speech(), vec!["{\"t\":\"speak\"}".to_string()]);
    let m = s.take_rich_copy().expect("the picture as the page's tagged message");
    assert_eq!(m[0], iyakki_agent::browsermedia::OUT_CLIP_IMAGE);
    assert_eq!(&m[1..9], b"\x89PNG\r\n\x1a\n");
    // a rich copy that is not hex or too big is dropped with a line, never a panic
    r.broker.report(&id, "ann", Report::RichCopy { kind: "image".into(), w: 2, h: 1, hex: "zz".into() }).unwrap();
    r.broker.report(&id, "ann", Report::RichCopy { kind: "weird".into(), w: 0, h: 0, hex: String::new() }).unwrap();
    assert!(s.step().is_none() && s.take_rich_copy().is_none());
    assert!(r.audit().contains("a rich copy was not hex"), "{}", r.audit());
}

#[test]
fn the_display_list_requests_and_the_file_transfer_are_answered_by_the_program() {
    let r = rig("apps");
    let (mut s, id) = screen(&r, "ann");
    // the program: answers each App command by its kind
    let broker = r.broker.clone();
    let id2 = id.clone();
    let peer = std::thread::spawn(move || {
        let mut seen = 0;
        while seen < 7 {
            let commands = broker.poll();
            if commands.is_empty() {
                std::thread::sleep(Duration::from_millis(5));
            }
            for c in commands {
                let Op::App { id: n, req } = c.op else { continue };
                seen += 1;
                let reply = match req {
                    AppReq::Open { app, .. } if app == "sample" => AppReply::Text("iyakki-display-list 1".into()),
                    AppReq::Open { .. } => AppReply::Refused { code: "not_found".into(), message: "no such app".into() },
                    AppReq::Input { .. } => AppReply::Input { frame: "iyakki-display-list 2".into(), left: false },
                    AppReq::List { .. } => AppReply::Listing(iyakki_core_api::Listing { dir: String::new(), entries: Vec::new(), truncated: false }),
                    AppReq::Read { .. } => AppReply::Bytes { hex: iyakki_websession::wire::hex(b"file body") },
                    AppReq::Save { hex, .. } => AppReply::Saved(format!("saved {} bytes", hex.len() / 2)),
                    // the Mobile view (F-MOB-48): the program is handed the device, its scopes and the line, and its answer text comes back
                    AppReq::Port { device, scopes, line } => AppReply::Text(format!("ok 7 agents.agents\n{device}\t{scopes}\t{line}")),
                    AppReq::Close => continue,
                };
                broker.report(&id2, "ann", Report::Reply { id: n, reply }).unwrap();
            }
        }
    });
    assert!(s.app_open("sample", 800, 600).unwrap().starts_with("iyakki-display-list"));
    assert_eq!(s.app_open("chat", 800, 600).unwrap_err().code, "not_found");
    assert_eq!(s.app_input("key tab").unwrap(), ("iyakki-display-list 2".to_string(), false));
    assert!(s.files_list("").unwrap().entries.is_empty());
    assert_eq!(s.files_read("a.txt").unwrap(), b"file body");
    assert_eq!(s.files_save("a.txt", vec![1, 2, 3]).unwrap(), "saved 3 bytes");
    assert_eq!(s.port_call("dev-1", "work.read work.answer", "call 7 agents.agents").unwrap(), "ok 7 agents.agents\ndev-1\twork.read work.answer\tcall 7 agents.agents");
    peer.join().unwrap();
    s.app_close();
}

#[test]
fn a_program_that_never_answers_ends_the_request_with_a_reason_not_a_hang() {
    let r = rig("silent");
    let (mut s, _id) = screen(&r, "ann");
    // the program is there (it polls) and takes the request, but never answers it
    let (broker, stop) = (r.broker.clone(), Arc::new(std::sync::atomic::AtomicBool::new(false)));
    let flag = stop.clone();
    let peer = std::thread::spawn(move || {
        while !flag.load(std::sync::atomic::Ordering::SeqCst) {
            broker.poll();
            std::thread::sleep(Duration::from_millis(50));
        }
    });
    let t = std::time::Instant::now();
    let e = s.files_list("").unwrap_err();
    assert_eq!(e.code, "failed");
    assert!(e.message.contains("did not answer"), "{}", e.message);
    assert!(t.elapsed() < Duration::from_secs(8));
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    peer.join().unwrap();
}

#[test]
fn a_program_that_stops_polling_ends_the_session_and_the_request_says_so() {
    let r = rig("gone");
    let (mut s, _id) = screen(&r, "ann");
    // nobody polls: after the silence limit the core gives the session up with a reason
    let e = s.files_list("").unwrap_err();
    assert_eq!(e.code, "failed");
    assert!(e.message.contains("ended"), "{}", e.message);
    assert!(s.finished());
    assert!(r.audit().contains("web.session.lost"), "{}", r.audit());
}

#[test]
fn a_picture_that_cannot_be_read_ends_the_session_loudly() {
    let r = rig("lost");
    let (mut s, id) = screen(&r, "ann");
    // the program says a picture is ready and never wrote the file
    r.broker.report(&id, "ann", Report::Frame(FrameReady::new(1, 10, 10, &[Rect::new(0, 0, 10, 10)]))).unwrap();
    assert!(s.step().is_none());
    assert!(s.finished(), "no frozen page: the session ends");
    let a = r.audit();
    assert!(a.contains("web.session.lost") && a.contains("could not be opened"), "{a}");
}

#[test]
fn the_program_ending_the_session_or_the_screen_going_away_closes_it_on_both_sides() {
    let r = rig("end");
    let (mut s, id) = screen(&r, "ann");
    r.broker.report(&id, "ann", Report::Finished("signed out".into())).unwrap();
    s.step();
    assert!(s.finished());
    drop(s);
    let (s2, id2) = screen(&r, "ann");
    drop(s2);
    let ops: Vec<Op> = r.broker.poll().into_iter().filter(|c| c.session == id2).map(|c| c.op).collect();
    assert_eq!(ops, vec![Op::Close], "dropping the screen tells the program");
    assert!(r.audit().contains("web.session.close"));
}

#[test]
fn two_people_get_only_their_own_screens_and_a_third_window_per_person_is_refused_in_words() {
    let r = rig("two");
    let (mut a, ida) = screen(&r, "ann");
    let (mut b, idb) = screen(&r, "bob");
    let _fw = r.draw(&ida, 32, 32, 1);
    r.broker.report(&ida, "ann", Report::Copy("ann's text".into())).unwrap();
    r.broker.report(&ida, "ann", Report::Frame(FrameReady::new(1, 32, 32, &[Rect::new(0, 0, 32, 32)]))).unwrap();
    assert!(b.step().is_none() && b.take_copy().is_none(), "bob sees nothing of ann's");
    assert!(a.step().is_some());
    assert_eq!(a.take_copy().as_deref(), Some("ann's text"));
    // the program cannot make bob's session carry ann's words
    assert!(r.broker.report(&idb, "ann", Report::Copy("x".into())).is_err());
    let _second = screen(&r, "ann");
    let e = UiScreen::open(r.broker.clone(), "ann", Role::Admin, None).err().expect("a third window is refused");
    match e {
        iyakki_remote::screen::LoginError::Other(m) => assert!(m.contains("2 browser windows"), "{m}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_page_s_microphone_camera_and_sound_are_refused_by_the_session_policy_not_half_switched_on() {
    // the tenant switch is read from the environment: hold the env lock with it unset, or a test that sets it to `allow` runs beside this one
    let _env = iyakki_testkit::EnvGuard::set(&[("IYAKKI_BROWSER_MEDIA", None)]);
    let r = rig("media");
    let (s, _id) = screen(&r, "ann");
    let m = s.media().expect("the connection keeps its media state");
    for kind in [iyakki_agent::browsermedia::Kind::Mic, iyakki_agent::browsermedia::Kind::Camera] {
        assert!(m.set(kind, true).is_err(), "{kind:?} is refused in this mode (F-SDK-1441)");
    }
    assert!(!m.policy().audio);
}

// ---------------------------------------------------------------------------------------------------- the page's own devices (F-SDK-1441)

use iyakki_agent::browsermedia::Kind;
use iyakki_websession::MediaAsk;

fn medias(cmds: &[Cmd]) -> Vec<iyakki_agent::browsermedia::Delta> {
    cmds.iter().filter_map(|c| if let Op::Media(d) = &c.op { Some(d.clone()) } else { None }).collect()
}

#[test]
fn what_the_page_delivers_goes_to_the_program_once_and_a_forbidden_device_never_switches_on() {
    let _env = iyakki_testkit::EnvGuard::set(&[("IYAKKI_BROWSER_MEDIA", Some("allow"))]);
    let r = rig("media-in");
    let (mut s, _id) = screen(&r, "mia");
    let media = s.media().expect("a screen has the page's media");
    s.viewing(true);
    let first = medias(&r.broker.poll());
    assert_eq!(first.len(), 1, "the state goes with the connection");
    assert!(first[0].state.as_ref().is_some_and(|st| st.allowed == [true; 4] && !st.mic));
    media.set(Kind::Mic, true).unwrap();
    let mut chunk = vec![iyakki_agent::browsermedia::CH_MIC];
    chunk.extend_from_slice(&[1, 0, 2, 0]);
    media.binary(&chunk);
    let mut cam = vec![iyakki_agent::browsermedia::CH_CAMERA];
    cam.extend_from_slice(&[0xFF, 0xD8, 1, 0xFF, 0xD9]);
    media.set(Kind::Camera, true).unwrap();
    media.binary(&cam);
    let _ = s.step();
    let got = medias(&r.broker.poll());
    assert_eq!(got.len(), 1, "{got:?}");
    assert!(got[0].state.as_ref().is_some_and(|st| st.mic && st.camera));
    assert_eq!((got[0].mic.clone(), got[0].camera.as_ref().map(|c| c.jpeg.len())), (vec![1, 0, 2, 0], Some(5)));
    let _ = s.step();
    assert!(medias(&r.broker.poll()).is_empty(), "the same sound and picture are not sent twice");
    // the page closes: the devices are off and the program hears it before it hears that nobody looks
    media.connection(false);
    s.viewing(false);
    let ops: Vec<Op> = r.broker.poll().into_iter().map(|c| c.op).collect();
    let at_media = ops.iter().position(|o| matches!(o, Op::Media(_))).expect("a media message");
    let at_view = ops.iter().position(|o| *o == Op::Viewing(false)).expect("viewing off");
    assert!(at_media < at_view, "{ops:?}");
    assert!(matches!(&ops[at_media], Op::Media(d) if d.state.as_ref().is_some_and(|st| !st.mic && !st.camera)));
    // the audit names kinds and never content
    let audit = r.audit();
    assert!(audit.contains("browser.media.on mic"), "{audit}");
}

#[test]
fn by_default_the_page_may_switch_nothing_on_and_the_program_is_told_so() {
    let _env = iyakki_testkit::EnvGuard::set(&[("IYAKKI_BROWSER_MEDIA", Some("deny"))]);
    let r = rig("media-deny");
    let (mut s, _id) = screen(&r, "dan");
    let media = s.media().unwrap();
    s.viewing(true);
    for k in [Kind::Mic, Kind::Camera, Kind::ClipRead] {
        assert!(media.set(k, true).is_err(), "{k:?} is forbidden by the policy");
    }
    let mut chunk = vec![iyakki_agent::browsermedia::CH_MIC];
    chunk.extend_from_slice(&[1, 0]);
    assert!(matches!(media.binary(&chunk), iyakki_agent::browsermedia::Accepted::Dropped(_)));
    let _ = s.step();
    let got = medias(&r.broker.poll());
    assert_eq!(got.len(), 1);
    assert!(got[0].mic.is_empty() && got[0].state.as_ref().is_some_and(|st| st.allowed == [false; 4] && !st.mic));
    assert!(r.audit().contains("browser.media.denied mic"), "{}", r.audit());
}

#[test]
fn what_a_tile_asks_of_the_page_is_decided_and_audited_by_the_core_and_a_wrong_kind_is_refused_loudly() {
    let _env = iyakki_testkit::EnvGuard::set(&[("IYAKKI_BROWSER_MEDIA", Some("allow"))]);
    let r = rig("media-ask");
    let (mut s, id) = screen(&r, "eve");
    let media = s.media().unwrap();
    r.broker.report(&id, "eve", Report::Media(MediaAsk::Request("camera".into()))).unwrap();
    let _ = s.step();
    let said = media.take_messages().join("\n");
    assert!(said.contains("media_ask") && said.contains("camera"), "the page is asked to show its Allow button: {said}");
    assert!(!media.is_on(Kind::Camera), "asking switches nothing on");
    media.set(Kind::Mic, true).unwrap();
    r.broker.report(&id, "eve", Report::Media(MediaAsk::StopCapture)).unwrap();
    let _ = s.step();
    assert!(!media.is_on(Kind::Mic), "the sign's click stops the microphone");
    media.set(Kind::Camera, true).unwrap();
    r.broker.report(&id, "eve", Report::Media(MediaAsk::Off("camera".into()))).unwrap();
    let _ = s.step();
    assert!(!media.is_on(Kind::Camera));
    r.broker.report(&id, "eve", Report::Media(MediaAsk::Request("disk".into()))).unwrap();
    let _ = s.step();
    assert!(r.audit().contains("web.session.refused") && r.audit().contains("device that does not exist"), "{}", r.audit());
    // another account's report about this session takes nothing
    assert!(r.broker.report(&id, "bob", Report::Media(MediaAsk::StopCapture)).is_err());
}

#[test]
fn the_page_is_registered_by_person_so_the_core_s_mixer_finds_it_and_leaves_with_the_window() {
    let _env = iyakki_testkit::EnvGuard::set(&[("IYAKKI_BROWSER_MEDIA", Some("allow"))]);
    let r = rig("media-reg");
    let (s, _id) = screen(&r, "fay");
    let media = s.media().unwrap();
    assert!(iyakki_agent::browsermedia::for_user("fay").is_some_and(|m| Arc::ptr_eq(&m, &media)));
    assert!(iyakki_agent::browsermedia::for_user("gus").is_none(), "another person's name finds nothing");
    media.set(Kind::Mic, true).unwrap();
    drop(s);
    assert!(iyakki_agent::browsermedia::for_user("fay").is_none());
    assert!(!media.is_on(Kind::Mic), "the devices end with their window");
}

// D-CONN-2: a session a resume ticket opened tells the program once, before any input, that its keys and clicks may never answer an approval card.
#[test]
fn a_session_a_resume_ticket_opened_tells_the_program_to_take_its_input_as_from_another_computer() {
    let r = rig("limit");
    let (mut s, id) = screen(&r, "ruth");
    s.limit_approvals();
    s.input(Input::Raw(RawInput::MouseDown(4, 5)));
    let cmds = r.broker.poll();
    assert!(cmds.iter().all(|c| c.session == id));
    let got = kinds(&cmds);
    let at = got.iter().position(|g| g == "NoApprovals").expect("the program is told");
    assert!(got[at + 1..].iter().any(|g| g.contains("MouseDown(4, 5)")), "the input comes after the limit: {got:?}");
}
