//! `iyakki camera-modes [--measure] [--seconds N] [--size WxH]`: what each video node of this computer offers and, with `--measure`,
//! how fast pictures really arrive in each mode (F-CAM-23, F-CAM-24). It asks the same provider the camera facet of the core uses
//! ([`UsbProvider`](iyakki_shared::cameras::UsbProvider)), so the numbers are the ones a chat tool would give; the pictures are
//! counted and thrown away. The output is line based so `dist/hwtest/camera-modes.sh` can print it as it is.
//!
//! ```text
//! node usb:video0 "Stereo Camera (Left)"
//!   mode 1920x1080 MJPEG fps 60/30/15
//!   measured 1920x1080 MJPEG, asked 60, camera granted 60, measured 59.8 a second (119 pictures in 2.0 s)
//! stereo stereo:video0+video2 kind=two_devices left=usb:video0 right=usb:video2 (the names say left and right)
//!   mode 1920x1080 MJPEG fps 60/30
//!   measured ...
//! ```

use std::time::Duration;

use iyakki_shared::cameras::{ModeChoice, ModeInfo, RateAsk, UsbProvider};

fn rates(m: &ModeInfo) -> String {
    if m.fps.is_empty() {
        return "rate not offered".into();
    }
    m.fps.iter().map(|f| crate::modes::fmt_fps(*f)).collect::<Vec<_>>().join("/")
}

/// The report as lines. `measure`: also open each mode at its highest rate. `only`: just this size.
pub fn report(usb: &dyn UsbProvider, measure: bool, only: Option<(u32, u32)>) -> Vec<String> {
    let mut out = Vec::new();
    let nodes = usb.modes();
    if nodes.is_empty() {
        out.push("no video node that takes pictures was found".into());
    }
    let run = |out: &mut Vec<String>, target: &str, modes: &[ModeInfo]| {
        for m in modes.iter().filter(|m| only.is_none_or(|(w, h)| (m.width, m.height) == (w, h))) {
            out.push(format!("  mode {}x{} {} fps {}", m.width, m.height, m.format, rates(m)));
            if measure {
                let c = ModeChoice { width: m.width, height: m.height, format: m.format.clone(), rate: if m.fps.is_empty() { RateAsk::Camera } else { RateAsk::Highest } };
                out.push(match usb.set_mode(target, &c, true) {
                    Ok(r) => format!("  measured {}", r.sentence().trim_start_matches(&format!("{target}: "))),
                    Err(e) => format!("  measured nothing: {e}"),
                });
            }
        }
    };
    for n in &nodes {
        out.push(format!("node {} \"{}\"", n.camera, n.name));
        run(&mut out, &n.camera, &n.modes);
    }
    for p in usb.stereo_pairs() {
        out.push(format!("stereo {} kind={} left={} right={} ({})", p.id, p.kind, p.left, p.right, p.basis));
        run(&mut out, &p.id, &p.modes);
    }
    out
}

/// The command: prints the report, returns the exit code (0 even when no camera is found: that is an answer, not a failure).
pub fn cli_main(args: &[String]) -> i32 {
    let (mut measure, mut seconds, mut only) = (false, 2u64, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--measure" => measure = true,
            "--seconds" => match it.next().and_then(|v| v.parse::<u64>().ok()).filter(|s| (1..=30).contains(s)) {
                Some(s) => seconds = s,
                None => {
                    eprintln!("--seconds takes a whole number from 1 to 30");
                    return 2;
                }
            },
            "--size" => match it.next().and_then(|v| v.split_once('x')).and_then(|(w, h)| Some((w.parse::<u32>().ok()?, h.parse::<u32>().ok()?))) {
                Some(s) => only = Some(s),
                None => {
                    eprintln!("--size takes WIDTHxHEIGHT, for example 1920x1080");
                    return 2;
                }
            },
            _ => {
                eprintln!("usage: iyakki camera-modes [--measure] [--seconds N] [--size WxH]");
                return 2;
            }
        }
    }
    let usb = crate::SystemUsb::system().with_measure(Duration::from_secs(seconds), 100_000);
    for l in report(&usb, measure, only) {
        println!("{l}");
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::tests::{raw_caps, FakeMachine};
    use crate::fake::FakeOpener;
    use crate::v4l2::{CAP_DEVICE_CAPS, CAP_STREAMING, CAP_VIDEO_CAPTURE};
    use std::sync::Arc;

    fn rig(tag: &str, plug: bool) -> crate::SystemUsb {
        let m = FakeMachine::new(tag);
        if plug {
            let c = Some(raw_caps("uvcvideo", "Stereo Camera", CAP_VIDEO_CAPTURE | CAP_STREAMING | CAP_DEVICE_CAPS, CAP_VIDEO_CAPTURE | CAP_STREAMING));
            m.plug("video0", "81:0", "Stereo Camera (Left)", c.clone());
            m.plug("video2", "81:2", "Stereo Camera (Right)", c);
        }
        let usb = crate::SystemUsb::with(m.presence(), Arc::new(FakeOpener::default())).with_measure(Duration::from_secs(5), 3);
        std::mem::forget(m);
        usb
    }

    #[test]
    fn the_report_lists_each_node_its_modes_and_the_pair_without_opening_anything() {
        let l = report(&rig("cli-list", true), false, None);
        assert!(l.contains(&"node usb:video0 \"Stereo Camera (Left)\"".to_string()), "{l:?}");
        assert!(l.contains(&"  mode 1280x720 MJPEG fps 60/30".to_string()), "{l:?}");
        assert!(l.iter().any(|x| x.starts_with("stereo stereo:video0+video2 kind=two_devices left=usb:video0 right=usb:video2")), "{l:?}");
        assert!(l.iter().all(|x| !x.contains("measured")), "no measuring was asked for");
    }

    #[test]
    fn measuring_gives_one_measured_line_per_mode_at_its_highest_rate_and_a_size_filter_narrows_it() {
        let l = report(&rig("cli-measure", true), true, Some((1280, 720)));
        let measured: Vec<&String> = l.iter().filter(|x| x.trim_start().starts_with("measured")).collect();
        assert_eq!(measured.len(), 3, "the left eye, the right eye and the pair: {l:?}");
        assert!(measured.iter().all(|m| m.contains("1280x720 MJPEG, asked 60, camera granted 60, measured")), "{measured:?}");
        assert!(l.iter().all(|x| !x.contains("320x240")), "only the size asked for: {l:?}");
    }

    #[test]
    fn no_camera_is_an_answer_and_bad_options_are_refused() {
        assert_eq!(report(&rig("cli-none", false), true, None), ["no video node that takes pictures was found"]);
        assert_eq!(cli_main(&["--seconds".into(), "0".into()]), 2);
        assert_eq!(cli_main(&["--size".into(), "big".into()]), 2);
        assert_eq!(cli_main(&["--nonsense".into()]), 2);
    }
}
