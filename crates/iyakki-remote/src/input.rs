//! What the browser sends (small JSON messages) checked and turned into [`Input`]. The keyboard and the mouse stay as the browser named them
//! ([`RawInput`]): the mapping to the shell's `Event`, `Key` and `Nav` is the shell's (`iyakki_shell::webinput`, used by the program `iyakki-ui`),
//! so the core links no shell to understand a key (F-SDK-1420).

use iyakki_websession::RawInput;
use serde_json::Value;

pub const MIN_W: u32 = 640;
pub const MIN_H: u32 = 400;
pub const MAX_W: u32 = 3840;
pub const MAX_H: u32 = 2160;
/// The widest screen of the compact and of the medium class (the UI SDK's `COMPACT_BELOW` and `MEDIUM_BELOW`, less one unit).
const COMPACT_MAX_W: u32 = 599;
const MEDIUM_MAX_W: u32 = 899;

#[derive(Debug, PartialEq)]
pub enum Input {
    /// The keyboard, the mouse or a paste, as the browser sent it.
    Raw(RawInput),
    Size(u32, u32),
    /// Send the whole picture again (the page lost it).
    Full,
    /// Shift is held (or not) at the next click: a shift+click extends a text selection.
    Shift(bool),
    /// The page's speech synthesis speaking (browser voice, `docs/REMOTE-PROTOCOL.md`).
    Speech(iyakki_agent::hostvoice::FromClient),
    /// The page speaks protocol version `v` (2 or more) and says whether it can inflate deflate-raw itself.
    Hello { v: u32, deflate: bool },
    /// The page has drawn the picture message with this number.
    Ack(u32),
    /// The person's choice of quality: `None` is automatic; `saver` is "data saver".
    Quality { level: Option<crate::codec::Level>, saver: bool },
    /// The page's own round-trip probe: `ts` is echoed back; `rtt` is the last round trip the page measured, in ms.
    Ping { ts: u64, rtt: Option<f64> },
    /// The person switched a browser source (microphone, camera, reading the clipboard) on or off in the page.
    Media { kind: iyakki_agent::browsermedia::Kind, on: bool },
    /// The page started (or stopped) playing the session's sound.
    AudioOut(bool),
    /// Where the session's sound plays: this computer (the browser), both, or the Mac only.
    Sink(iyakki_agent::browsermedia::SinkMode),
    /// A checked clipboard item from the page (a PNG image or HTML); built by the server from a binary message, never parsed from text.
    Rich { kind: iyakki_agent::browsermedia::ClipKind, bytes: Vec<u8> },
}

fn int(v: &Value, k: &str) -> Option<i32> {
    v.get(k)?.as_f64().filter(|n| n.is_finite() && n.abs() < 100_000.0).map(|n| n as i32)
}

/// A non-negative whole number the page may send as a JSON number (an acknowledgement counter, a timestamp).
fn count(v: &Value, k: &str, max: f64) -> Option<u64> {
    v.get(k)?.as_f64().filter(|n| n.is_finite() && *n >= 0.0 && *n <= max).map(|n| n as u64)
}

/// One message from the page, or `None` when it is not something we understand (it is ignored, never trusted).
pub fn parse(text: &str) -> Option<Input> {
    let v: Value = iyakki_sec::jsondepth::parse_value("remote-input", text.as_bytes()).ok()?;
    let (x, y) = (int(&v, "x"), int(&v, "y"));
    Some(match v.get("t")?.as_str()? {
        "size" => {
            let (w, h) = (int(&v, "w")?, int(&v, "h")?);
            Input::Size((w.max(0) as u32).clamp(MIN_W, MAX_W), (h.max(0) as u32).clamp(MIN_H, MAX_H))
        }
        // F-MOB-13: the client says its size class with its window; the session is sized inside that class, so a phone gets the compact class
        "class" => {
            let (w, h) = (int(&v, "w")?.max(0) as u32, int(&v, "h")?.max(0) as u32);
            match v.get("class")?.as_str()? {
                "compact" => {
                    let (w, h) = iyakki_websession::session_size(w, h);
                    Input::Size(w.min(COMPACT_MAX_W), h)
                }
                "medium" => Input::Size(w.clamp(COMPACT_MAX_W + 1, MEDIUM_MAX_W), h.clamp(MIN_H, MAX_H)),
                "expanded" => Input::Size(w.clamp(MIN_W, MAX_W), h.clamp(MIN_H, MAX_H)),
                _ => return None,
            }
        }
        "move" => Input::Raw(RawInput::MouseMove(x?, y?)),
        "down" => Input::Raw(RawInput::MouseDown(x?, y?)),
        "right" => Input::Raw(RawInput::MouseRight(x?, y?)),
        "up" => Input::Raw(RawInput::MouseUp(x?, y?)),
        "wheel" => Input::Raw(RawInput::Scroll(int(&v, "d")?.clamp(-20, 20))),
        "key" => {
            let k = v.get("key")?.as_str()?;
            // a key name is a short word or one character; anything longer is not a key
            if k.is_empty() || k.chars().count() > 16 {
                return None;
            }
            let flag = |n: &str| v.get(n).and_then(Value::as_bool).unwrap_or(false);
            let code = v.get("code").and_then(Value::as_str).filter(|c| c.len() <= 24).map(str::to_string);
            Input::Raw(RawInput::Key { key: k.to_string(), code, ctrl: flag("ctrl"), alt: flag("alt"), shift: flag("shift") })
        }
        "paste" => {
            let t: String = v.get("s")?.as_str()?.chars().take(200_000).collect();
            Input::Raw(RawInput::Paste(t))
        }
        "full" => Input::Full,
        "hello" => Input::Hello {
            v: count(&v, "v", 1000.0)? as u32,
            deflate: v.get("caps").unwrap_or(&Value::Null).get("deflate").and_then(Value::as_bool).unwrap_or(false),
        },
        "ack" => Input::Ack(count(&v, "n", u32::MAX as f64)? as u32),
        "quality" => {
            let level = match v.get("level").and_then(Value::as_str)? {
                "auto" => None,
                name => Some(crate::codec::Level::parse(name)?),
            };
            Input::Quality { level, saver: v.get("saver").and_then(Value::as_bool).unwrap_or(false) }
        }
        "ping" => Input::Ping { ts: count(&v, "ts", 9.0e15)?, rtt: v.get("rtt").and_then(Value::as_f64).filter(|r| r.is_finite() && (0.0..=60_000.0).contains(r)) },
        "media" => Input::Media { kind: iyakki_agent::browsermedia::Kind::parse(v.get("kind")?.as_str()?)?, on: v.get("on")?.as_bool()? },
        "sink" => Input::Sink(iyakki_agent::browsermedia::SinkMode::parse(v.get("mode")?.as_str()?)?),
        "audio" => Input::AudioOut(v.get("on").and_then(Value::as_bool).unwrap_or(false)),
        "shift" => Input::Shift(v.get("on").and_then(Value::as_bool).unwrap_or(false)),
        t if t.starts_with("sp_") => Input::Speech(iyakki_agent::hostvoice::FromClient::decode(text)?),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_page_message_nested_100000_deep_is_ignored_on_a_small_stack() {
        // KI-6077
        let t = String::from_utf8(iyakki_sec::jsondepth::deep_object(100_000)).unwrap();
        assert!(iyakki_sec::jsondepth::on_small_stack(move || super::parse(&t).is_none()));
    }

    use super::*;

    fn raw(s: &str) -> Option<RawInput> {
        match parse(s)? {
            Input::Raw(e) => Some(e),
            _ => None,
        }
    }

    #[test]
    fn pointer_messages_become_mouse_events() {
        assert_eq!(raw(r#"{"t":"move","x":10,"y":20}"#), Some(RawInput::MouseMove(10, 20)));
        assert_eq!(raw(r#"{"t":"down","x":5.7,"y":6}"#), Some(RawInput::MouseDown(5, 6)));
        assert_eq!(raw(r#"{"t":"right","x":1,"y":2}"#), Some(RawInput::MouseRight(1, 2)), "the right button opens the context menu");
        assert_eq!(parse(r#"{"t":"shift","on":true}"#), Some(Input::Shift(true)));
        assert_eq!(parse(r#"{"t":"shift"}"#), Some(Input::Shift(false)));
        assert_eq!(raw(r#"{"t":"wheel","d":-3}"#), Some(RawInput::Scroll(-3)));
        assert_eq!(raw(r#"{"t":"wheel","d":9999}"#), Some(RawInput::Scroll(20)), "a huge scroll is capped");
        assert_eq!(raw(r#"{"t":"move","x":1}"#), None, "a missing coordinate is no event");
        assert_eq!(raw(r#"{"t":"move","x":1e300,"y":1}"#), None, "an absurd coordinate is no event");
    }

    #[test]
    fn keys_travel_with_the_browser_s_own_names_and_the_mapping_is_the_shell_s() {
        let key = |k: &str, code: Option<&str>, ctrl: bool, alt: bool, shift: bool| RawInput::Key { key: k.into(), code: code.map(str::to_string), ctrl, alt, shift };
        assert_eq!(raw(r#"{"t":"key","key":"a"}"#), Some(key("a", None, false, false, false)));
        assert_eq!(raw(r#"{"t":"key","key":"ArrowLeft","shift":true,"ctrl":true}"#), Some(key("ArrowLeft", None, true, false, true)));
        assert_eq!(raw(r#"{"t":"key","key":"Tab","code":"Tab","ctrl":true,"alt":true,"shift":true}"#), Some(key("Tab", Some("Tab"), true, true, true)));
        assert_eq!(raw(r#"{"t":"key"}"#), None, "a key message without a key");
        assert_eq!(raw(r#"{"t":"key","key":""}"#), None);
        assert_eq!(raw(r#"{"t":"key","key":"AVeryLongNameThatIsNoKeyAtAll"}"#), None, "a name that long is no key");
        // a code longer than any physical key name is dropped, the key itself still goes
        assert_eq!(raw(r#"{"t":"key","key":"x","code":"AVeryLongCodeThatNoKeyboardSends"}"#), Some(key("x", None, false, false, false)));
    }

    /// F-MOB-13 (red first: no `class` message). The client says its size class with its window: a phone sends `compact` and its width, the instance
    /// sizes that session to the phone so the SDK draws the compact class; the class is checked against the width (a lie is clamped into its class), an
    /// unknown class or a missing size is ignored, and the plain `size` message keeps its old floor.
    #[test]
    fn a_client_tells_its_size_class_and_the_session_is_sized_inside_that_class() {
        assert_eq!(parse(r#"{"t":"class","class":"compact","w":412,"h":915}"#), Some(Input::Size(412, 915)));
        assert_eq!(parse(r#"{"t":"class","class":"compact","w":1000,"h":915}"#), Some(Input::Size(599, 915)), "not wider than the compact class");
        assert_eq!(parse(r#"{"t":"class","class":"compact","w":10,"h":10}"#), Some(Input::Size(iyakki_websession::SESSION_MIN_W, iyakki_websession::SESSION_MIN_H)));
        assert_eq!(parse(r#"{"t":"class","class":"medium","w":300,"h":1000}"#), Some(Input::Size(600, 1000)), "not narrower than the medium class");
        assert_eq!(parse(r#"{"t":"class","class":"medium","w":2000,"h":1000}"#), Some(Input::Size(899, 1000)));
        assert_eq!(parse(r#"{"t":"class","class":"expanded","w":300,"h":100}"#), Some(Input::Size(MIN_W, MIN_H)), "the desktop class keeps the desktop floor");
        assert_eq!(parse(r#"{"t":"class","class":"huge","w":412,"h":915}"#), None);
        assert_eq!(parse(r#"{"t":"class","class":"compact","w":412}"#), None);
        assert_eq!(parse(r#"{"t":"class","w":412,"h":915}"#), None);
        assert_eq!(parse(r#"{"t":"size","w":412,"h":915}"#), Some(Input::Size(MIN_W, 915)), "a plain size still has the desktop floor");
    }

    #[test]
    fn size_is_kept_within_sane_bounds_and_other_messages_work() {
        assert_eq!(parse(r#"{"t":"size","w":1,"h":1}"#), Some(Input::Size(MIN_W, MIN_H)));
        assert_eq!(parse(r#"{"t":"size","w":99999,"h":99999}"#), Some(Input::Size(MAX_W, MAX_H)));
        assert_eq!(parse(r#"{"t":"size","w":1280,"h":720}"#), Some(Input::Size(1280, 720)));
        assert_eq!(parse(r#"{"t":"full"}"#), Some(Input::Full));
        assert_eq!(raw(r#"{"t":"paste","s":"héllo"}"#), Some(RawInput::Paste("héllo".into())));
        assert_eq!(parse(r#"{"t":"sp_end","id":4}"#), Some(Input::Speech(iyakki_agent::hostvoice::FromClient::Ended { id: 4 })));
        assert_eq!(parse(r#"{"t":"sp_end"}"#), None, "a speech event without an id is ignored");
        assert_eq!(parse(r#"{"t":"sp_bogus","id":1}"#), None);
        assert_eq!(parse("not json"), None);
        assert_eq!(parse(r#"{"t":"hello","v":2,"caps":{"deflate":true}}"#), Some(Input::Hello { v: 2, deflate: true }));
        assert_eq!(parse(r#"{"t":"hello","v":2}"#), Some(Input::Hello { v: 2, deflate: false }));
        assert_eq!(parse(r#"{"t":"hello"}"#), None);
        assert_eq!(parse(r#"{"t":"ack","n":4000000000}"#), Some(Input::Ack(4_000_000_000)));
        assert_eq!(parse(r#"{"t":"ack","n":-1}"#), None);
        assert_eq!(parse(r#"{"t":"ack","n":1e30}"#), None);
        assert_eq!(parse(r#"{"t":"quality","level":"auto","saver":true}"#), Some(Input::Quality { level: None, saver: true }));
        assert_eq!(parse(r#"{"t":"quality","level":"low"}"#), Some(Input::Quality { level: Some(crate::codec::Level::Low), saver: false }));
        assert_eq!(parse(r#"{"t":"quality","level":"ultra"}"#), None);
        assert_eq!(parse(r#"{"t":"ping","ts":12,"rtt":40.5}"#), Some(Input::Ping { ts: 12, rtt: Some(40.5) }));
        assert_eq!(parse(r#"{"t":"ping","ts":12,"rtt":-3}"#), Some(Input::Ping { ts: 12, rtt: None }));
        assert_eq!(parse(r#"{"t":"media","kind":"mic","on":true}"#), Some(Input::Media { kind: iyakki_agent::browsermedia::Kind::Mic, on: true }));
        assert_eq!(parse(r#"{"t":"media","kind":"screen","on":true}"#), None, "only the three known kinds");
        assert_eq!(parse(r#"{"t":"media","kind":"camera"}"#), None, "on or off must be said");
        assert_eq!(parse(r#"{"t":"audio","on":true}"#), Some(Input::AudioOut(true)));
        assert_eq!(parse(r#"{"t":"sink","mode":"both"}"#), Some(Input::Sink(iyakki_agent::browsermedia::SinkMode::Both)));
        assert_eq!(parse(r#"{"t":"sink","mode":"loud"}"#), None, "only the three known routes");
        assert_eq!(parse(r#"{"t":"rich","kind":"image"}"#), None, "clipboard items travel only as binary messages");
        assert_eq!(parse(r#"{"t":"reboot"}"#), None);
        assert_eq!(parse(r#"{"x":1}"#), None);
    }
}
