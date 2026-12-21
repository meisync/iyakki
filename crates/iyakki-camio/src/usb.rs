//! This computer's USB cameras as the camera hub's provider (`iyakki_shared::cameras::UsbProvider`), found and opened through this crate's own
//! detection and V4L2 (F-SDK-1442). It lived in the apps (`ShellUsb`); it sits below them so the core builds the hub itself and offers the
//! cameras to a client without the shell or the apps being linked. The apps keep the old name as an alias.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use iyakki_shared::cameras as agent;

use iyakki_shared::cameras::{CameraModes, ModeChoice, ModeInfo, ModeReport, RateAsk, StereoInfo};

use crate::modes::{self, FpsWant, RatedMode, Want};
use crate::stereo::{self, StereoKind, StereoPair};
use crate::{jpeg, CamDevice, Capture, Opener, Pix, Presence};

/// The cameras plugged into this computer, found and opened through the shared camera module.
pub struct SystemUsb {
    presence: Mutex<Presence>,
    opener: Arc<dyn Opener>,
    cache: Mutex<Option<(Instant, Vec<(CamDevice, agent::UsbCam)>)>>,
    /// Every picture node (not one per camera), with the same one-second cache.
    nodes: Mutex<Option<(Instant, Vec<CamDevice>)>>,
    /// The mode chosen with `set_mode` per node, used by the next `open` (until the process ends).
    chosen: Mutex<HashMap<String, ModeChoice>>,
    /// How long and how many pictures a measurement reads at most.
    measure: Mutex<(Duration, u32)>,
}

/// The longest a measurement runs and the most pictures it reads: enough to see 60 a second settle, short enough to be a blink.
const MEASURE_WINDOW: Duration = Duration::from_secs(2);
const MEASURE_FRAMES: u32 = 240;

fn lk<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn mode_infos(r: &[RatedMode]) -> Vec<ModeInfo> {
    r.iter().map(|m| ModeInfo { width: m.mode.width, height: m.mode.height, format: m.mode.pix.name().into(), fps: m.fps.clone() }).collect()
}

fn want_of(c: &ModeChoice) -> Want {
    Want {
        width: Some(c.width),
        height: Some(c.height),
        pix: match c.format.as_str() {
            "MJPEG" => Some(Pix::Mjpeg),
            "YUYV" => Some(Pix::Yuyv),
            _ => None,
        },
        fps: match c.rate {
            RateAsk::Camera => FpsWant::Camera,
            RateAsk::Highest => FpsWant::Highest,
            RateAsk::Fps(f) => FpsWant::Exactly(f),
        },
    }
}

impl SystemUsb {
    pub fn system() -> SystemUsb {
        SystemUsb::with(Presence::system(), Arc::new(crate::v4l2::V4l2Opener))
    }

    pub fn with(presence: Presence, opener: Arc<dyn Opener>) -> SystemUsb {
        SystemUsb { presence: Mutex::new(presence), opener, cache: Mutex::new(None), nodes: Mutex::new(None), chosen: Mutex::new(HashMap::new()), measure: Mutex::new((MEASURE_WINDOW, MEASURE_FRAMES)) }
    }

    /// The one provider of this process (the scan and its one-second cache are shared by everything that asks).
    pub fn shared() -> Arc<SystemUsb> {
        static U: OnceLock<Arc<SystemUsb>> = OnceLock::new();
        U.get_or_init(|| Arc::new(SystemUsb::system())).clone()
    }

    /// A shorter measurement (tests; the real one is [`MEASURE_WINDOW`]).
    pub fn with_measure(self, window: Duration, frames: u32) -> SystemUsb {
        *lk(&self.measure) = (window, frames);
        self
    }

    /// Every picture node, looked up at most once a second.
    fn all_nodes(&self) -> Vec<CamDevice> {
        let mut c = lk(&self.nodes);
        if let Some((t, v)) = c.as_ref() {
            if t.elapsed() < Duration::from_secs(1) {
                return v.clone();
            }
        }
        let mut p = lk(&self.presence);
        p.scan();
        let v = p.nodes();
        *c = Some((Instant::now(), v.clone()));
        v
    }

    fn pairs(&self, nodes: &[CamDevice]) -> Vec<StereoPair> {
        stereo::detect_pairs(nodes, &|d: &CamDevice| self.opener.rated_modes(d))
    }

    /// One entry per physical camera, looked up at most once a second (the tile asks about every frame).
    fn devices(&self) -> Vec<(CamDevice, agent::UsbCam)> {
        let mut c = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((t, v)) = c.as_ref() {
            if t.elapsed() < Duration::from_secs(1) {
                return v.clone();
            }
        }
        let mut p = self.presence.lock().unwrap_or_else(|e| e.into_inner());
        p.scan();
        let mut seen: Vec<String> = Vec::new();
        let mut out = Vec::new();
        for d in p.cameras() {
            if seen.contains(&d.physical) {
                continue;
            }
            seen.push(d.physical.clone());
            out.push((d.clone(), agent::UsbCam { id: d.node.clone(), name: d.name.clone(), builtin: d.builtin }));
        }
        *c = Some((Instant::now(), out.clone()));
        out
    }
}

struct UsbFeed(Box<dyn Capture>);

impl agent::Feed for UsbFeed {
    fn next(&mut self) -> Result<agent::Picture, agent::FeedErr> {
        match self.0.next(500) {
            Ok(Some(f)) => match f.pix {
                Pix::Mjpeg => match jpeg::with_huffman(&f.data) {
                    Some(j) => Ok(agent::Picture::Jpeg(j.into_owned())),
                    None => Err(agent::FeedErr::Timeout),
                },
                Pix::Yuyv => f.to_rgba().map(|(width, height, data)| agent::Picture::Rgba { width, height, data }).map_err(agent::FeedErr::Lost),
            },
            Ok(None) => Err(agent::FeedErr::Timeout),
            Err(e) => Err(agent::FeedErr::Lost(e)),
        }
    }
}

impl SystemUsb {
    /// Open one node in the mode chosen for it, if any (a choice that no longer fits the camera is left out and the camera opens as before).
    fn open_node(&self, dev: &CamDevice) -> Result<crate::Opened, String> {
        let choice = lk(&self.chosen).get(&dev.node).cloned();
        match choice {
            Some(c) => self.opener.open_rated(dev, &want_of(&c)).or_else(|e| {
                log::warn!("camera: the chosen mode of {} no longer opens ({e}); opening as before", dev.node);
                self.opener.open(dev, None)
            }),
            None => match self.largest_side_by_side(dev) {
                // a side-by-side stereo camera sends its largest two-eye size: the default (an ordinary 1280 x 720 or less) would halve each eye
                Some(m) => self.opener.open(dev, Some(m)).or_else(|e| {
                    log::warn!("camera: {} did not open at its largest side-by-side size {}x{} ({e}); opening as before", dev.node, m.width, m.height);
                    self.opener.open(dev, None)
                }),
                None => self.opener.open(dev, None),
            },
        }
    }

    /// The largest side-by-side size of a node that is a one-device stereo camera (MJPEG first at the same size), `None` for any other camera.
    fn largest_side_by_side(&self, dev: &CamDevice) -> Option<crate::Mode> {
        let pair = self.pairs(std::slice::from_ref(dev)).into_iter().find(|p| p.kind == StereoKind::SideBySide && p.left == dev.node)?;
        pair.modes.iter().map(|r| r.mode).max_by_key(|m| (m.width as u64 * m.height as u64, m.pix == crate::Pix::Mjpeg))
    }

    fn measure_node(&self, dev: &CamDevice, choice: &ModeChoice) -> Result<ModeReport, String> {
        let want = want_of(choice);
        let mut opened = self.opener.open_rated(dev, &want).map_err(|e| if e.contains("busy") || e.contains("EBUSY") { "the camera is in use by another app (is the CAMERA app open?)".to_string() } else { e })?;
        let mode = opened.cap.mode();
        let granted = opened.cap.fps();
        let asked = match want.fps {
            FpsWant::Camera => None,
            FpsWant::Highest => modes::plan(&self.opener.rated_modes(dev), &want).ok().and_then(|p| p.fps),
            FpsWant::Exactly(f) => Some(f),
        };
        let (window, frames) = *lk(&self.measure);
        let m = modes::measure(&mut *opened.cap, window, frames);
        Ok(ModeReport { target: format!("usb:{}", dev.node), width: mode.width, height: mode.height, format: mode.pix.name().into(), asked_fps: asked, granted_fps: granted, measured_fps: m.fps, right_measured_fps: None, frames: m.frames, seconds: m.seconds, note: m.error.unwrap_or_default() })
    }
}

impl agent::UsbProvider for SystemUsb {
    fn modes(&self) -> Vec<CameraModes> {
        let chosen = lk(&self.chosen).clone();
        self.all_nodes().into_iter().map(|d| CameraModes { camera: format!("usb:{}", d.node), name: d.name.clone(), modes: mode_infos(&self.opener.rated_modes(&d)), chosen: chosen.get(&d.node).cloned() }).collect()
    }

    fn stereo_pairs(&self) -> Vec<StereoInfo> {
        self.pairs(&self.all_nodes())
            .into_iter()
            .map(|p| StereoInfo { id: p.id.clone(), name: p.name.clone(), kind: if p.kind == StereoKind::SideBySide { "side_by_side" } else { "two_devices" }.into(), left: format!("usb:{}", p.left), right: format!("usb:{}", p.right), basis: p.basis.clone(), modes: mode_infos(&p.modes) })
            .collect()
    }

    fn set_mode(&self, target: &str, choice: &ModeChoice, measure: bool) -> Result<ModeReport, String> {
        let choice = choice.checked()?;
        let nodes = self.all_nodes();
        if let Some(rest) = target.strip_prefix("stereo:") {
            let pair = self.pairs(&nodes).into_iter().find(|p| p.id == format!("stereo:{rest}")).ok_or_else(|| "no such stereo pair (is a camera unplugged?)".to_string())?;
            let want = want_of(&choice);
            // the plan is made on the whole stream's modes, so a size the pair does not offer is refused with what it does
            let plan = modes::plan(&pair.modes, &want)?;
            let mut feed = stereo::open_pair(&*self.opener, &nodes, &pair, &want).map_err(|e| if e.contains("busy") || e.contains("EBUSY") { "a camera of this pair is in use by another app (is the CAMERA app open?)".to_string() } else { e })?;
            let mode = feed.mode();
            let granted = feed.granted_fps();
            let (window, frames) = *lk(&self.measure);
            let (left, right) = if measure { feed.measure(window, frames) } else { (modes::Measured { frames: 0, seconds: 0.0, fps: None, longest_gap_ms: 0.0, error: None }, None) };
            drop(feed);
            for n in [&pair.left, &pair.right] {
                lk(&self.chosen).insert(n.clone(), choice.clone());
            }
            let (eye_w, eye_h) = pair.eye_size(&mode);
            let note = left.error.clone().unwrap_or_else(|| if pair.kind == StereoKind::SideBySide { format!("one wide picture; each eye is {eye_w}x{eye_h}") } else { "two cameras; the eyes are not hardware-synchronised".to_string() });
            return Ok(ModeReport { target: pair.id, width: mode.width, height: mode.height, format: mode.pix.name().into(), asked_fps: plan.fps, granted_fps: granted, measured_fps: if measure { left.fps } else { None }, right_measured_fps: right.and_then(|r| r.fps), frames: left.frames, seconds: left.seconds, note });
        }
        let node = target.strip_prefix("usb:").unwrap_or(target);
        let dev = nodes.iter().find(|d| d.node == node).ok_or_else(|| "no such camera".to_string())?;
        if !measure {
            // still check that the camera offers it, so a choice that cannot work is refused now and not at the next open
            let offered = self.opener.rated_modes(dev);
            let plan = modes::plan(&offered, &want_of(&choice))?;
            lk(&self.chosen).insert(dev.node.clone(), choice);
            return Ok(ModeReport { target: format!("usb:{}", dev.node), width: plan.mode.width, height: plan.mode.height, format: plan.mode.pix.name().into(), asked_fps: plan.fps, granted_fps: None, measured_fps: None, right_measured_fps: None, frames: 0, seconds: 0.0, note: "chosen for the next time the camera opens".into() });
        }
        let report = self.measure_node(dev, &choice)?;
        lk(&self.chosen).insert(dev.node.clone(), choice);
        Ok(report)
    }

    fn list(&self) -> Vec<agent::UsbCam> {
        self.devices().into_iter().map(|(_, c)| c).collect()
    }

    fn open(&self, id: &str) -> Result<Box<dyn agent::Feed>, agent::FeedErr> {
        let dev = self.devices().into_iter().find(|(_, c)| c.id == id).map(|(d, _)| d).ok_or_else(|| agent::FeedErr::Lost("the camera was unplugged".into()))?;
        match self.open_node(&dev) {
            Ok(o) => Ok(Box::new(UsbFeed(o.cap))),
            Err(e) if e.contains("busy") || e.contains("EBUSY") => Err(agent::FeedErr::Busy("the camera is in use by another app (is the CAMERA app open?)".into())),
            Err(e) => Err(agent::FeedErr::Lost(e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::tests::{raw_caps, FakeMachine};
    use crate::fake::FakeOpener;
    use crate::v4l2::{CAP_DEVICE_CAPS, CAP_STREAMING, CAP_VIDEO_CAPTURE};
    use agent::UsbProvider;

    fn caps(card: &str) -> Option<Vec<u8>> {
        Some(raw_caps("uvcvideo", card, CAP_VIDEO_CAPTURE | CAP_STREAMING | CAP_DEVICE_CAPS, CAP_VIDEO_CAPTURE | CAP_STREAMING))
    }

    /// A stereo camera that shows one node per eye on one USB device, and an ordinary webcam.
    fn rig(tag: &str) -> (FakeMachine, Arc<FakeOpener>, SystemUsb) {
        let m = FakeMachine::new(tag);
        m.plug("video0", "81:0", "Stereo Camera (Left)", caps("Stereo Camera"));
        m.plug("video2", "81:2", "Stereo Camera (Right)", caps("Stereo Camera"));
        m.plug("video4", "81:4", "HD Webcam", caps("HD Webcam"));
        let opener = Arc::new(FakeOpener::default());
        let usb = SystemUsb::with(m.presence(), opener.clone()).with_measure(Duration::from_secs(5), 5);
        (m, opener, usb)
    }

    #[test]
    fn every_picture_node_is_listed_with_its_modes_and_rates_though_the_hub_list_shows_one_row_per_camera() {
        let (_m, _o, usb) = rig("usb-modes");
        assert_eq!(usb.list().len(), 2, "the hub's list: the stereo camera once, the webcam once");
        let all = usb.modes();
        assert_eq!(all.iter().map(|c| c.camera.as_str()).collect::<Vec<_>>(), ["usb:video0", "usb:video2", "usb:video4"]);
        let m720 = all[0].modes.iter().find(|m| (m.width, m.height, m.format.as_str()) == (1280, 720, "MJPEG")).unwrap();
        assert_eq!(m720.fps, [60.0, 30.0]);
        assert!(all.iter().all(|c| c.chosen.is_none()));
    }

    /// The owner's 3D USB Camera on the Lenovo (2026-12-19): a side-by-side camera that offers 1600 x 600 (two 800 x 600 eyes) next to smaller
    /// sizes, among them 800 x 300 and the ordinary 1280 x 720. Opened with no choice it must send its largest side-by-side size, not the
    /// ordinary default (written first: the camera opened at the fake's default and the guided calibration got small eyes).
    #[test]
    fn a_side_by_side_camera_opens_in_its_largest_side_by_side_size_when_nothing_was_chosen() {
        let m = FakeMachine::new("usb-sbs-largest");
        m.plug("video0", "82:0", "3D USB Camera", caps("3D USB Camera"));
        let mode = |w, h| crate::Mode { pix: crate::Pix::Mjpeg, width: w, height: h };
        let opener = Arc::new(FakeOpener { extra: vec![mode(800, 300), mode(1600, 600)], ..FakeOpener::default() });
        let usb = SystemUsb::with(m.presence(), opener.clone());
        let p = usb.stereo_pairs();
        assert_eq!((p.len(), p[0].kind.as_str()), (1, "side_by_side"), "{p:?}");
        let _feed = usb.open("video0").map(|_| ()).unwrap();
        assert_eq!(opener.opened.lock().unwrap().last().unwrap().1, mode(1600, 600));
        // a mode the person chose still wins
        usb.set_mode("usb:video0", &ModeChoice { width: 800, height: 300, format: "MJPEG".into(), rate: RateAsk::Highest }, false).unwrap();
        let _feed = usb.open("video0").map(|_| ()).unwrap();
        assert_eq!(opener.opened.lock().unwrap().last().unwrap().1, mode(800, 300));
    }

    #[test]
    fn the_two_nodes_are_found_as_a_stereo_pair_and_the_webcam_is_not() {
        let (_m, _o, usb) = rig("usb-pairs");
        let p = usb.stereo_pairs();
        assert_eq!(p.len(), 1);
        assert_eq!((p[0].id.as_str(), p[0].kind.as_str(), p[0].left.as_str(), p[0].right.as_str()), ("stereo:video0+video2", "two_devices", "usb:video0", "usb:video2"));
        assert!(!p[0].modes.is_empty());
    }

    #[test]
    fn choosing_a_mode_without_measuring_keeps_it_for_the_next_open_and_refuses_what_the_camera_does_not_offer() {
        let (_m, o, usb) = rig("usb-choose");
        let c = ModeChoice { width: 1280, height: 720, format: "mjpeg".into(), rate: RateAsk::Highest };
        let r = usb.set_mode("usb:video4", &c, false).unwrap();
        assert_eq!((r.width, r.height, r.asked_fps, r.measured_fps), (1280, 720, Some(60.0), None));
        assert!(r.note.contains("next time"));
        assert_eq!(usb.modes().iter().find(|m| m.camera == "usb:video4").unwrap().chosen.as_ref().unwrap().format, "MJPEG");
        assert!(o.opened.lock().unwrap().is_empty(), "nothing was opened");
        // the next open uses it (the fake's own default would have been 640x360)
        let _feed = usb.open("video4").map(|_| ()).unwrap();
        assert_eq!(o.opened.lock().unwrap().last().unwrap().1.width, 1280);
        let bad = ModeChoice { width: 1920, height: 1080, ..c.clone() };
        let e = usb.set_mode("video4", &bad, false).unwrap_err();
        assert!(e.contains("1920x1080") && e.contains("1280x720"), "{e}");
        assert!(usb.set_mode("usb:video9", &c, false).unwrap_err().contains("no such camera"));
        assert!(usb.set_mode("usb:video4", &ModeChoice { width: 0, ..c }, false).is_err(), "the numbers are checked first");
    }

    #[test]
    fn measuring_a_camera_reports_asked_granted_and_measured_and_keeps_the_choice() {
        let (_m, _o, usb) = rig("usb-measure");
        let c = ModeChoice { width: 1280, height: 720, format: String::new(), rate: RateAsk::Fps(60.0) };
        let r = usb.set_mode("usb:video4", &c, true).unwrap();
        assert_eq!((r.target.as_str(), r.asked_fps, r.granted_fps), ("usb:video4", Some(60.0), Some(60.0)));
        assert_eq!(r.frames, 5);
        assert!(r.measured_fps.is_some() && r.right_measured_fps.is_none());
        assert!(usb.modes().iter().find(|m| m.camera == "usb:video4").unwrap().chosen.is_some());
        assert!(r.sentence().contains("measured"));
        // a rate the camera does not offer is refused and nothing is kept
        let e = usb.set_mode("usb:video0", &ModeChoice { rate: RateAsk::Fps(144.0), ..c }, true).unwrap_err();
        assert!(e.contains("144"), "{e}");
        assert!(usb.modes().iter().find(|m| m.camera == "usb:video0").unwrap().chosen.is_none());
    }

    #[test]
    fn measuring_a_pair_reads_both_eyes_and_keeps_the_choice_for_each() {
        let (_m, o, usb) = rig("usb-pair");
        let c = ModeChoice { width: 1280, height: 720, format: "MJPEG".into(), rate: RateAsk::Highest };
        let r = usb.set_mode("stereo:video0+video2", &c, true).unwrap();
        assert_eq!((r.target.as_str(), r.asked_fps, r.granted_fps), ("stereo:video0+video2", Some(60.0), Some(60.0)));
        assert!(r.measured_fps.is_some() && r.right_measured_fps.is_some(), "{r:?}");
        assert!(r.note.contains("not hardware-synchronised"));
        let opened = o.opened.lock().unwrap().clone();
        assert_eq!(opened.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["video0", "video2"]);
        let all = usb.modes();
        assert!(all[0].chosen.is_some() && all[1].chosen.is_some() && all[2].chosen.is_none());
        assert!(usb.set_mode("stereo:video0+video7", &c, false).unwrap_err().contains("no such stereo pair"));
    }

    #[test]
    fn a_camera_that_is_busy_is_reported_in_plain_words_for_a_measurement() {
        struct Busy;
        impl Opener for Busy {
            fn open(&self, _: &CamDevice, _: Option<crate::Mode>) -> Result<crate::Opened, String> {
                Err("Device or resource busy (os error 16)".into())
            }
            fn rated_modes(&self, _: &CamDevice) -> Vec<RatedMode> {
                vec![RatedMode::new(crate::Mode { pix: Pix::Mjpeg, width: 1280, height: 720 }, vec![30.0])]
            }
            fn open_rated(&self, d: &CamDevice, _: &Want) -> Result<crate::Opened, String> {
                self.open(d, None)
            }
        }
        let m = FakeMachine::new("usb-busy");
        m.plug("video0", "81:0", "HD Webcam", caps("HD Webcam"));
        let usb = SystemUsb::with(m.presence(), Arc::new(Busy));
        let e = usb.set_mode("video0", &ModeChoice { width: 1280, height: 720, format: String::new(), rate: RateAsk::Highest }, true).unwrap_err();
        assert!(e.contains("in use by another app"), "{e}");
    }

    #[test]
    fn a_provider_that_cannot_do_modes_says_nothing_and_refuses() {
        let n = agent::NoUsb;
        assert!(n.modes().is_empty() && n.stereo_pairs().is_empty());
        assert!(n.set_mode("video0", &ModeChoice { width: 1, height: 1, format: String::new(), rate: RateAsk::Camera }, false).is_err());
    }
}
