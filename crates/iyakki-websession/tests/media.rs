//! The page's own devices between the core's session and the program (F-SDK-1441), on the broker's public calls only (what the UI socket serves):
//! person-bound in both directions, bounded, and nothing of the content in a log line.

use std::sync::{Arc, Mutex};

use iyakki_shared::browsermedia::{Delta, MirrorState, WireCamera, WireClip, CLIP_ITEMS, MIC_BUFFER};
use iyakki_websession::{Broker, MediaAsk, Op, Report, SendError};

fn rig() -> (Broker, Arc<Mutex<Vec<String>>>) {
    let b = Broker::new(std::env::temp_dir().join(format!("iyk-wsm-{}", std::process::id())));
    let lines = Arc::new(Mutex::new(Vec::new()));
    let l2 = lines.clone();
    b.set_audit(Arc::new(move |who, ev, what| l2.lock().unwrap().push(format!("{who} {ev} {what}"))));
    (b, lines)
}

fn open(b: &Broker, account: &str) -> String {
    b.poll();
    let s = b.open(account, Some("pw".into()), 1280, 720).unwrap();
    let cmds = b.poll();
    let Op::Open { account: a, token, .. } = &cmds.iter().find(|c| c.session == s).unwrap().op else { panic!("no open command") };
    b.redeem(&s, a, token).unwrap();
    s
}

fn state(mic: bool) -> MirrorState {
    MirrorState { mic, camera: false, clip_read: false, audio_out: false, sink: "browser".into(), allowed: [true, true, true, true] }
}

fn delta(mic: &[u8]) -> Delta {
    Delta { state: Some(state(true)), mic: mic.to_vec(), camera: None, clips: Vec::new() }
}

fn medias(cmds: &[iyakki_websession::Cmd], session: &str) -> Vec<Delta> {
    cmds.iter().filter(|c| c.session == session).filter_map(|c| if let Op::Media(d) = &c.op { Some(d.clone()) } else { None }).collect()
}

#[test]
fn the_page_s_devices_reach_only_the_program_session_of_the_same_account() {
    let (b, _) = rig();
    let ann = open(&b, "ann");
    let bob = open(&b, "bob");
    assert_eq!(b.send(&ann, "ann", Op::Media(delta(&[1, 0]))), Ok(()));
    assert_eq!(b.send(&ann, "bob", Op::Media(delta(&[9, 0]))), Err(SendError::NotYours), "another account cannot put sound into a session");
    assert_eq!(b.send("0000", "ann", Op::Media(delta(&[1, 0]))), Err(SendError::Unknown));
    let cmds = b.poll();
    assert_eq!(medias(&cmds, &ann).len(), 1);
    assert!(medias(&cmds, &bob).is_empty(), "bob's session heard nothing of ann's page");
}

#[test]
fn messages_waiting_for_the_program_join_into_one_and_stay_within_the_limits() {
    let (b, _) = rig();
    let s = open(&b, "ann");
    for i in 0..60u8 {
        assert_eq!(b.send(&s, "ann", Op::Media(Delta { mic: vec![i; MIC_BUFFER / 8], clips: (0..CLIP_ITEMS).map(|_| WireClip { image: false, bytes: b"x".to_vec() }).collect(), ..Delta::default() })), Ok(()));
    }
    let got = medias(&b.poll(), &s);
    assert_eq!(got.len(), 1, "a slow program gets one message, not sixty");
    assert!(got[0].mic.len() <= MIC_BUFFER && got[0].clips.len() <= CLIP_ITEMS);
    assert!(got[0].check().is_ok());
    // an input between two messages keeps its place: the media messages do not jump over it
    assert_eq!(b.send(&s, "ann", Op::Media(delta(&[1, 0]))), Ok(()));
    assert_eq!(b.send(&s, "ann", Op::Shift(true)), Ok(()));
    assert_eq!(b.send(&s, "ann", Op::Media(delta(&[2, 0]))), Ok(()));
    let cmds = b.poll();
    assert_eq!(medias(&cmds, &s).len(), 2, "{cmds:?}");
}

#[test]
fn what_a_tile_asks_of_the_page_is_taken_only_for_its_own_account_and_a_redeemed_session() {
    let (b, lines) = rig();
    let s = open(&b, "ann");
    assert_eq!(b.report(&s, "ann", Report::Media(MediaAsk::Request("mic".into()))), Ok(()));
    assert_eq!(b.report(&s, "ann", Report::Media(MediaAsk::StopCapture)), Ok(()));
    let e = b.report(&s, "bob", Report::Media(MediaAsk::Off("camera".into()))).unwrap_err();
    assert!(e.contains("another account"), "{e}");
    let e = b.report("nosuch", "ann", Report::Media(MediaAsk::Request("camera".into()))).unwrap_err();
    assert!(e.contains("no such session"), "{e}");
    // a session that was never redeemed takes nothing
    b.poll();
    let pending = b.open("cy", None, 800, 600).unwrap();
    let e = b.report(&pending, "cy", Report::Media(MediaAsk::StopCapture)).unwrap_err();
    assert!(e.contains("not redeemed"), "{e}");
    let got = b.take(&s, "ann", std::time::Duration::ZERO).unwrap();
    assert_eq!(got, vec![Report::Media(MediaAsk::Request("mic".into())), Report::Media(MediaAsk::StopCapture)], "in the order they were asked");
    assert!(!lines.lock().unwrap().join("\n").contains("pw"));
}

#[test]
fn a_log_line_of_a_media_message_has_sizes_and_never_the_sound_the_picture_or_the_clip() {
    let d = Delta {
        state: Some(state(true)),
        mic: vec![0xAB, 0xCD, 0xAB, 0xCD],
        camera: Some(WireCamera { frames: 1, jpeg: vec![0xFF, 0xD8, 0xEE, 0xEE] }),
        clips: vec![WireClip { image: false, bytes: b"secret words".to_vec() }],
    };
    let line = format!("{:?}", Op::Media(d.clone()));
    assert!(line.contains("mic 4 bytes") && line.contains("clips 1"), "{line}");
    assert!(!line.contains("secret") && !line.to_lowercase().contains("abcd") && !line.contains("171"), "{line}");
    // and it is one JSON line that comes back as it went
    let json = serde_json::to_string(&Op::Media(d.clone())).unwrap();
    assert!(!json.contains('\n'));
    assert_eq!(serde_json::from_str::<Op>(&json).unwrap(), Op::Media(d));
    let ask = Report::Media(MediaAsk::Off("camera".into()));
    assert_eq!(serde_json::from_str::<Report>(&serde_json::to_string(&ask).unwrap()).unwrap(), ask);
}
