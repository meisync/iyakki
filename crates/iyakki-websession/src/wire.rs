//! The messages of a browser session between the core and the program `iyakki-ui`, as data (serde, one JSON line each on the UI socket).
//!
//! * [`Cmd`] goes core to program (the program takes them with `poll`): open a session for an account with a core-minted token, one piece of
//!   raw browser input, a size, a request of the display-list mode or the file transfer, close.
//! * [`Report`] goes program to core: the picture is ready (a frame-ready message in the wire format of `iyakki-webview::proto`, the picture itself
//!   in the per-session shared file of [`crate::frame`]), the pointer, a copied text, the speech the page should say, an answer to a request.
//! * [`RawInput`] is what the browser sent, as the browser sent it (key NAMES, not the shell's `Event`/`Key`/`Nav`): the program maps it.
//!
//! A password never appears in a `Debug` line, an audit line or a log.

use iyakki_webview::proto::{FromHelper, Rect};
use serde::{Deserialize, Serialize};

/// What the browser sent for the keyboard, the mouse and the clipboard, before anything of the shell touches it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum RawInput {
    MouseMove(i32, i32),
    MouseDown(i32, i32),
    MouseRight(i32, i32),
    MouseUp(i32, i32),
    /// Wheel steps, already capped by the core.
    Scroll(i32),
    /// A key by the browser's own names: `key` (`"a"`, `"Enter"`, `"ArrowLeft"`, `"F5"`), the physical `code` when the page sent one, and the modifiers.
    Key { key: String, code: Option<String>, ctrl: bool, alt: bool, shift: bool },
    Paste(String),
}

/// A request of the display-list mode (F-SDK-29) or of the file transfer (F-CLIENT-01) that the person's screen answers.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AppReq {
    Open { app: String, w: u32, h: u32 },
    Input { lines: String },
    Close,
    List { dir: String },
    Read { path: String },
    /// `hex` is the file's bytes in lower-case hex (a line holds text; a big file goes by the socket's own spooling).
    Save { path: String, hex: String },
    /// The Mobile view (F-MOB-48): one port call of an SDK app that runs on the client device `device`, which holds the scope words `scopes`.
    /// Answered with [`AppReply::Text`] (the Mobile view's answer text) or `Refused`.
    Port { device: String, scopes: String, line: String },
}

/// The answer to an [`AppReq`], or why not.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum AppReply {
    Text(String),
    Input { frame: String, left: bool },
    Listing(iyakki_core_api::Listing),
    Bytes { hex: String },
    Saved(String),
    Done,
    Refused { code: String, message: String },
}

/// The narrowest and shortest a session's screen may be (F-MOB-13): a phone's width, so the SDK apps draw their compact class (under 600 wide). A
/// browser tab's plain `size` message still has the core's own floor of 640 by 400; only a client that says it is a phone gets down to this.
pub const SESSION_MIN_W: u32 = 320;
pub const SESSION_MIN_H: u32 = 400;
const SESSION_MAX_W: u32 = 3840;
const SESSION_MAX_H: u32 = 2160;

/// What the screen program makes of a size it was asked for.
pub fn session_size(w: u32, h: u32) -> (u32, u32) {
    (w.clamp(SESSION_MIN_W, SESSION_MAX_W), h.clamp(SESSION_MIN_H, SESSION_MAX_H))
}

/// One thing the core asks of a session of the program. `session` is the core's id of the browser tab (random hex).
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Cmd {
    pub session: String,
    pub op: Op,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub enum Op {
    /// Open the screen of `account` for this session. `token` was minted by the core for exactly this session and account and is single use: the
    /// program redeems it with the core before it draws anything. `password` is what the person typed in the browser (None: a device key signed
    /// them in and their vault stays locked); it goes only to the program, over the local socket, once.
    Open { account: String, token: String, password: Option<String>, w: u32, h: u32 },
    Input(RawInput),
    Size(u32, u32),
    /// Shift is held at the next click.
    Shift(bool),
    /// Send the whole picture again.
    Full,
    Viewing(bool),
    /// Whole pictures on request (protocol version 2) or pieces.
    Stream(bool),
    /// The connection can take a picture now.
    Arm,
    /// A message of the page's speech synthesis, as the page sent it (JSON text; the program decodes and checks it).
    Speech(String),
    App { id: u64, req: AppReq },
    /// What the page's own devices delivered since the last message (F-SDK-1441): the microphone, camera, sound state and clipboard items of the
    /// person's browser, for the tiles in the program.
    Media(iyakki_shared::browsermedia::Delta),
    Close,
    /// F-FLEET-32: mirror the program's OWN screen (the one it draws on the machine's display: the sign-in screen, then the person's apps) into
    /// this session's picture file, for a master of the pair group the person here approved. No account and no password: nothing is signed in by
    /// this, the program only copies what it already shows. `token` is single use like the one of `Open` (account [`crate::broker::MIRROR_ACCOUNT`]).
    /// Added after `Close` so the older variants keep their place. To remove: drop this variant, `MirrorRate` and `Broker::open_mirror`.
    Mirror { token: String },
    /// How many pictures a second the mirror may write for the next few seconds (the lease of `iyakki-shell::screentap`); 0 stops it now. Sent
    /// again while a master looks, so a core that went away costs the program nothing after the lease.
    MirrorRate(u8),
    /// D-CONN-2 (added last so the older variants keep their place): this window's session was opened by a resume ticket (a kept sign-in, no password
    /// typed). From now on the program hands its keys and clicks to the shell as input from another computer: never an answer to a hard-ask card, and
    /// dropped altogether while an approval or power card is up. To remove: drop this variant and `Screen::limit_approvals`.
    NoApprovals,
}

impl std::fmt::Debug for Op {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Op::Open { account, w, h, password, .. } => write!(f, "Open {{ account: {account:?}, password: {}, {w}x{h} }}", if password.is_some() { "<hidden>" } else { "none" }),
            Op::Input(i) => write!(f, "Input({})", match i {
                // what was typed is not logged
                RawInput::Key { .. } | RawInput::Paste(_) => "<text or key>".to_string(),
                other => format!("{other:?}"),
            }),
            Op::Speech(_) => write!(f, "Speech"),
            // sizes only: sound, pictures and clipboard items are never in a log line
            Op::Media(d) => write!(f, "Media({})", d.describe()),
            Op::App { id, req } => write!(f, "App {{ {id}, {} }}", match req {
                AppReq::Save { path, hex } => format!("Save {path} {} bytes", hex.len() / 2),
                // a call may carry a message the person wrote to an agent: only its length is printed
                AppReq::Port { device, scopes, line } => format!("Port {device} [{scopes}] {} bytes", line.len()),
                other => format!("{other:?}"),
            }),
            Op::Size(w, h) => write!(f, "Size({w}, {h})"),
            Op::Shift(b) => write!(f, "Shift({b})"),
            Op::Full => write!(f, "Full"),
            Op::Viewing(b) => write!(f, "Viewing({b})"),
            Op::Stream(b) => write!(f, "Stream({b})"),
            Op::Arm => write!(f, "Arm"),
            Op::Close => write!(f, "Close"),
            // the token is never in a log line
            Op::Mirror { .. } => write!(f, "Mirror"),
            Op::MirrorRate(n) => write!(f, "MirrorRate({n})"),
            Op::NoApprovals => write!(f, "NoApprovals"),
        }
    }
}

impl std::fmt::Debug for Cmd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Cmd {{ {}: {:?} }}", self.session, self.op)
    }
}

/// The picture is ready: `body` is the hex of a `FromHelper::Frame` message of `iyakki-webview::proto` (slot 0, the size and the changed
/// rectangles), `seq` counts the pictures of the session.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FrameReady {
    pub seq: u64,
    pub body: String,
}

impl FrameReady {
    pub fn new(seq: u64, w: u32, h: u32, rects: &[Rect]) -> FrameReady {
        let msg = FromHelper::Frame { slot: 0, w, h, rects: rects.iter().copied().take(iyakki_webview::proto::MAX_RECTS).collect() }.encode();
        FrameReady { seq, body: hex(&msg) }
    }

    /// The size and the rectangles, or why the message is not one (a damaged message is never guessed at).
    pub fn parts(&self) -> Result<(u32, u32, Vec<Rect>), String> {
        let bytes = unhex(&self.body).ok_or("the frame message is not hex")?;
        let mut framer = iyakki_webview::proto::Framer::default();
        framer.push(&bytes);
        let (ty, payload) = framer.next()?.ok_or("the frame message is cut short")?;
        match FromHelper::decode(ty, &payload).map_err(|e| e.to_string())? {
            FromHelper::Frame { w, h, rects, .. } => Ok((w, h, rects)),
            _ => Err("the message is not a frame message".into()),
        }
    }

    /// Two pictures ready one after the other become one: the later `seq` and the union of what changed (a slow reader never sees a gap).
    pub fn merged(&self, later: &FrameReady) -> Result<FrameReady, String> {
        let (w, h, a) = self.parts()?;
        let (w2, h2, b) = later.parts()?;
        // a resize in between makes the whole picture the changed part
        let rects = if (w, h) != (w2, h2) {
            vec![Rect::new(0, 0, w2, h2)]
        } else {
            match a.into_iter().chain(b).reduce(Rect::union) {
                Some(r) => vec![r.clip(w2, h2)],
                None => Vec::new(),
            }
        };
        Ok(FrameReady::new(later.seq, w2, h2, &rects))
    }
}

/// What a tile of the program asks of the page's devices. `kind` is `iyakki_shared::browsermedia::Kind::name` (`mic`, `camera`, `clipread`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum MediaAsk {
    /// Show the page's Allow button for this kind: the person's click there is the permission.
    Request(String),
    /// Switch this kind off.
    Off(String),
    /// The sign was clicked: the microphone and the camera stop.
    StopCapture,
}

/// What the program tells the core about one session.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Report {
    Frame(FrameReady),
    /// The pointer's shape, a `iyakki-webview::proto::cursor` id.
    Cursor(u8),
    /// Text the person copied inside IYAKKI, for the page's clipboard.
    Copy(String),
    /// The shell wants the page's clipboard text (the page reads it and sends it back as a paste).
    ClipRequest,
    /// Messages for the page's speech synthesis, oldest first.
    Speech(Vec<String>),
    /// A clipboard item the shell copied, for the page: `kind` is `"image"` (`hex` is `w * h * 4` bytes of RGBA, at most 4 MiB) or `"html"` (`hex` is
    /// the HTML text, `w` and `h` are 0). The core turns it into the page's tagged message.
    RichCopy { kind: String, w: u32, h: u32, hex: String },
    /// The answer to the `App` request `id`.
    Reply { id: u64, reply: AppReply },
    /// A tile in the program asks something of the page's devices (F-SDK-1441); the core decides, audits and tells the page.
    Media(MediaAsk),
    /// The session ended on the program's side (the person signed out, or the screen crashed): the reason in words.
    Finished(String),
}

/// A browser's pointer name for a `proto::cursor` id.
pub fn css_cursor(id: u8) -> &'static str {
    use iyakki_webview::proto::cursor as c;
    match id {
        c::POINTER => "pointer",
        c::TEXT => "text",
        c::WAIT => "progress",
        c::CROSSHAIR => "crosshair",
        c::MOVE => "move",
        c::NOT_ALLOWED => "not-allowed",
        c::RESIZE_EW => "ew-resize",
        c::RESIZE_NS => "ns-resize",
        c::GRAB => "grab",
        c::HELP => "help",
        c::NONE => "none",
        _ => "default",
    }
}

pub fn hex(b: &[u8]) -> String {
    const D: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(b.len() * 2);
    for x in b {
        s.push(D[(x >> 4) as usize] as char);
        s.push(D[(x & 15) as usize] as char);
    }
    s
}

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    let v = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    s.as_bytes().chunks(2).map(|p| Some(v(p[0])? << 4 | v(p[1])?)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frame_ready_message_is_a_proto_frame_message_and_reads_back() {
        let f = FrameReady::new(7, 1280, 720, &[Rect::new(1, 2, 30, 40), Rect::new(100, 100, 5, 5)]);
        assert_eq!(f.seq, 7);
        let bytes = unhex(&f.body).unwrap();
        // length prefix, type byte of the helper's frame message, then the fields (the format of docs/WEBVIEW-PROTOCOL.md)
        assert_eq!(u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize, bytes.len() - 4);
        let (w, h, rects) = f.parts().unwrap();
        assert_eq!((w, h), (1280, 720));
        assert_eq!(rects, vec![Rect::new(1, 2, 30, 40), Rect::new(100, 100, 5, 5)]);
    }

    #[test]
    fn a_damaged_frame_message_is_refused_never_guessed() {
        for body in ["", "zz", "0100", "ffffffff00"] {
            assert!(FrameReady { seq: 1, body: body.into() }.parts().is_err(), "{body:?}");
        }
        // a message of another type is no frame message
        let other = hex(&FromHelper::Cursor(3).encode());
        assert!(FrameReady { seq: 1, body: other }.parts().is_err());
    }

    #[test]
    fn two_pictures_ready_merge_into_one_with_the_union_and_the_later_number() {
        let a = FrameReady::new(1, 100, 100, &[Rect::new(0, 0, 10, 10)]);
        let b = FrameReady::new(2, 100, 100, &[Rect::new(50, 50, 10, 10)]);
        let m = a.merged(&b).unwrap();
        assert_eq!(m.seq, 2);
        assert_eq!(m.parts().unwrap().2, vec![Rect::new(0, 0, 60, 60)]);
        // a resize in between: everything changed
        let c = FrameReady::new(3, 200, 150, &[Rect::new(1, 1, 1, 1)]);
        assert_eq!(b.merged(&c).unwrap().parts().unwrap(), (200, 150, vec![Rect::new(0, 0, 200, 150)]));
    }

    #[test]
    fn every_command_and_report_goes_over_as_json_and_comes_back_the_same() {
        let cmds = vec![
            Cmd { session: "ab12".into(), op: Op::Open { account: "ann".into(), token: "t".into(), password: Some("pw".into()), w: 1280, h: 720 } },
            Cmd { session: "ab12".into(), op: Op::Input(RawInput::Key { key: "ArrowLeft".into(), code: Some("ArrowLeft".into()), ctrl: true, alt: false, shift: true }) },
            Cmd { session: "ab12".into(), op: Op::Input(RawInput::MouseDown(3, -4)) },
            Cmd { session: "ab12".into(), op: Op::App { id: 9, req: AppReq::Save { path: "a.txt".into(), hex: hex(b"hi") } } },
            Cmd { session: "ab12".into(), op: Op::App { id: 10, req: AppReq::Port { device: "dev-1".into(), scopes: "work.read work.answer".into(), line: "call 7 agents.tell\ttask-2\thunter2".into() } } },
            Cmd { session: "ab12".into(), op: Op::Close },
        ];
        for c in cmds {
            let s = serde_json::to_string(&c).unwrap();
            assert_eq!(serde_json::from_str::<Cmd>(&s).unwrap(), c);
            // a log line of a command never holds what a person wrote to an agent in the Mobile view (F-MOB-48)
            assert!(!format!("{:?}", c.op).contains("hunter2"), "{:?}", c.op);
        }
        let reports = vec![
            Report::Frame(FrameReady::new(1, 10, 10, &[Rect::new(0, 0, 10, 10)])),
            Report::Cursor(1),
            Report::Copy("x".into()),
            Report::ClipRequest,
            Report::Speech(vec!["{}".into()]),
            Report::Reply { id: 4, reply: AppReply::Refused { code: "failed".into(), message: "m".into() } },
            Report::Finished("signed out".into()),
        ];
        for r in reports {
            let s = serde_json::to_string(&r).unwrap();
            assert_eq!(serde_json::from_str::<Report>(&s).unwrap(), r);
        }
    }

    #[test]
    fn a_password_and_typed_text_never_show_in_a_debug_line() {
        let open = Cmd { session: "s".into(), op: Op::Open { account: "ann".into(), token: "tok".into(), password: Some("hunter2".into()), w: 1, h: 1 } };
        let key = Cmd { session: "s".into(), op: Op::Input(RawInput::Key { key: "q".into(), code: None, ctrl: false, alt: false, shift: false }) };
        let paste = Cmd { session: "s".into(), op: Op::Input(RawInput::Paste("secret words".into())) };
        for c in [open, key, paste] {
            let d = format!("{c:?}");
            assert!(!d.contains("hunter2") && !d.contains("tok\"") && !d.contains("secret words") && !d.contains("\"q\""), "{d}");
        }
    }

    /// F-MOB-13 (red first: `session_size` did not exist). A screen program keeps a session's size within what it can draw: down to a phone's width (the
    /// compact class), and up to 4K; it used to refuse anything under 640 wide.
    #[test]
    fn a_session_may_be_as_narrow_as_a_phone_and_no_larger_than_4k() {
        assert_eq!(session_size(412, 915), (412, 915));
        assert_eq!(session_size(1, 1), (SESSION_MIN_W, SESSION_MIN_H));
        assert_eq!(session_size(99999, 99999), (3840, 2160));
        assert_eq!(session_size(1280, 720), (1280, 720));
        const _: () = assert!(SESSION_MIN_W < 600, "narrow enough for the compact class (iyakki-ui-sdk COMPACT_BELOW)");
    }

    #[test]
    fn hex_round_trips_and_refuses_odd_or_wrong_digits() {
        assert_eq!(unhex(&hex(&[0, 1, 254, 255])), Some(vec![0, 1, 254, 255]));
        assert_eq!(unhex("abc"), None);
        assert_eq!(unhex("AB"), None, "lower case only");
        assert_eq!(unhex("zz"), None);
    }

    #[test]
    fn every_proto_cursor_has_a_css_name() {
        for id in 0..=11u8 {
            assert!(!css_cursor(id).is_empty());
        }
        assert_eq!(css_cursor(iyakki_webview::proto::cursor::POINTER), "pointer");
        assert_eq!(css_cursor(200), "default");
    }
}
