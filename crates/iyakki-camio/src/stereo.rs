//! Stereo cameras (F-CAM-24): finding a left and a right eye, and cutting one wide picture in two. A UVC stereo camera shows up either as
//! ONE video device whose picture is both eyes side by side (3840x1080 for two 1920x1080 eyes), or as TWO video nodes, one per eye. This
//! file is plain logic over the devices [`Presence`](crate::Presence) found and the modes they offer (both passed in, so a test needs
//! no hardware); [`open_pair`] turns a pair into a feed of left/right pictures through any [`Opener`].

use std::collections::BTreeMap;

use super::modes::{FpsWant, RatedMode, Want};
use super::{CamDevice, Capture, Mode, Opener, RawFrame};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StereoKind {
    /// Two video nodes, one per eye.
    TwoDevices,
    /// One node whose picture is the left eye on the left half and the right eye on the right half.
    SideBySide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

/// A pair of eyes found among the cameras.
#[derive(Clone, Debug, PartialEq)]
pub struct StereoPair {
    /// `stereo:video0+video2` (two devices) or `stereo:video0` (side by side).
    pub id: String,
    pub name: String,
    pub kind: StereoKind,
    /// The video node of the left eye (for side by side: the one node).
    pub left: String,
    /// The video node of the right eye (for side by side: the same node).
    pub right: String,
    /// Why it is taken for a stereo pair (device text is the person's to judge, not ours to trust).
    pub basis: String,
    /// The modes of the pair as the camera offers them (side by side: the wide ones, as the whole picture; two devices: the modes both eyes offer).
    pub modes: Vec<RatedMode>,
}

impl StereoPair {
    /// The size of ONE eye when the pair streams in `mode`.
    pub fn eye_size(&self, mode: &Mode) -> (u32, u32) {
        match self.kind {
            StereoKind::SideBySide => (mode.width / 2, mode.height),
            StereoKind::TwoDevices => (mode.width, mode.height),
        }
    }
}

/// Which eye a camera name says it is (`Stereo Camera (Left)`, `USB 3D Cam R`), if it says.
pub fn side_of(name: &str) -> Option<Side> {
    let low = name.to_ascii_lowercase();
    let toks: Vec<&str> = low.split(|c: char| !c.is_ascii_alphanumeric()).filter(|t| !t.is_empty()).collect();
    match toks.last().copied() {
        Some("l") => return Some(Side::Left),
        Some("r") => return Some(Side::Right),
        _ => {}
    }
    let (l, r) = (toks.contains(&"left"), toks.contains(&"right"));
    match (l, r) {
        (true, false) => Some(Side::Left),
        (false, true) => Some(Side::Right),
        _ => None,
    }
}

/// The name without the eye word, to tell that two cameras are the same make (`Stereo Camera (Left)` and `(Right)` both give `stereo camera`).
pub fn base_name(name: &str) -> String {
    let low = name.to_ascii_lowercase();
    let mut toks: Vec<&str> = low.split(|c: char| !c.is_ascii_alphanumeric()).filter(|t| !t.is_empty()).collect();
    if matches!(toks.last().copied(), Some("l") | Some("r")) {
        toks.pop();
    }
    toks.retain(|t| *t != "left" && *t != "right");
    toks.join(" ")
}

fn has_stereo_word(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    ["stereo", "3d", "dual", "binocular", "depth"].iter().any(|w| low.contains(w))
}

/// Is this picture size two eyes side by side? Wider than three times its height always (two 16:9 eyes make 32:9, two 4:3 eyes 8:3);
/// wider than two and a half times only when the camera's name says stereo (two 640x480 eyes make 1280x480, which a name must vouch for).
pub fn is_side_by_side(mode: &Mode, name: &str) -> bool {
    mode.width % 2 == 0 && mode.height > 0 && (mode.width >= mode.height * 3 || (mode.width * 2 >= mode.height * 5 && has_stereo_word(name)))
}

fn node_number(n: &str) -> u32 {
    n.trim_start_matches("video").parse().unwrap_or(u32::MAX)
}

/// The modes both eyes offer (same size and format), with the rates both offer.
fn common_modes(a: &[RatedMode], b: &[RatedMode]) -> Vec<RatedMode> {
    a.iter()
        .filter_map(|x| {
            let y = b.iter().find(|y| y.mode == x.mode)?;
            let fps: Vec<f32> = x.fps.iter().copied().filter(|f| y.offers(*f)).collect();
            Some(RatedMode::new(x.mode, fps))
        })
        .collect()
}

/// Find the stereo pairs among cameras (every picture node, not one per physical camera: a two-eye UVC device has two). `modes_of`
/// says what a node offers. Two nodes make a pair when they sit on the same USB device and either their names say left and right or they
/// offer exactly the same modes; two nodes on different USB devices only when their names are the same make and say left and right (two
/// identical webcams with no hint are two cameras, not a pair). A node left over that offers a side-by-side size is a one-device pair.
pub fn detect_pairs(devs: &[CamDevice], modes_of: &dyn Fn(&CamDevice) -> Vec<RatedMode>) -> Vec<StereoPair> {
    let mut sorted: Vec<&CamDevice> = devs.iter().collect();
    sorted.sort_by_key(|d| node_number(&d.node));
    let mut used: Vec<String> = Vec::new();
    let mut out: Vec<StereoPair> = Vec::new();
    let pair_of = |l: &CamDevice, r: &CamDevice, basis: String| {
        let modes = common_modes(&modes_of(l), &modes_of(r));
        StereoPair { id: format!("stereo:{}+{}", l.node, r.node), name: base_name(&l.name).split(' ').filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" ").to_string(), kind: StereoKind::TwoDevices, left: l.node.clone(), right: r.node.clone(), basis, modes }
    };
    // two nodes of one USB device
    let mut by_usb: BTreeMap<&str, Vec<&CamDevice>> = BTreeMap::new();
    for d in &sorted {
        by_usb.entry(d.physical.as_str()).or_default().push(d);
    }
    for (_, group) in by_usb.iter().filter(|(_, g)| g.len() >= 2) {
        let left = group.iter().find(|d| side_of(&d.name) == Some(Side::Left));
        let right = group.iter().find(|d| side_of(&d.name) == Some(Side::Right));
        let found = match (left, right) {
            (Some(l), Some(r)) => Some((*l, *r, "the names say left and right".to_string())),
            _ if group.len() == 2 => {
                let (a, b) = (modes_of(group[0]), modes_of(group[1]));
                (!a.is_empty() && a == b).then(|| (group[0], group[1], "two picture nodes of one USB device that offer the same modes".to_string()))
            }
            _ => None,
        };
        if let Some((l, r, basis)) = found {
            used.push(l.node.clone());
            used.push(r.node.clone());
            out.push(pair_of(l, r, basis));
        }
    }
    // two USB devices of one make that say left and right
    let rest: Vec<&CamDevice> = sorted.iter().copied().filter(|d| !used.contains(&d.node)).collect();
    for l in rest.iter().filter(|d| side_of(&d.name) == Some(Side::Left)) {
        let base = base_name(&l.name);
        let mates: Vec<&&CamDevice> = rest.iter().filter(|r| side_of(&r.name) == Some(Side::Right) && base_name(&r.name) == base).collect();
        let lefts = rest.iter().filter(|d| side_of(&d.name) == Some(Side::Left) && base_name(&d.name) == base).count();
        if let ([r], 1) = (mates.as_slice(), lefts) {
            used.push(l.node.clone());
            used.push(r.node.clone());
            out.push(pair_of(l, r, "two cameras of one make whose names say left and right".to_string()));
        }
    }
    // one device with both eyes in one picture
    let left_over: Vec<&CamDevice> = sorted.iter().copied().filter(|d| !used.contains(&d.node)).collect();
    for d in left_over {
        let wide: Vec<RatedMode> = modes_of(d).into_iter().filter(|m| is_side_by_side(&m.mode, &d.name)).collect();
        if wide.is_empty() {
            continue;
        }
        let basis = if has_stereo_word(&d.name) { "the name says stereo and it offers a very wide picture".to_string() } else { "it offers a picture at least three times as wide as it is tall (two eyes side by side?)".to_string() };
        out.push(StereoPair { id: format!("stereo:{}", d.node), name: d.name.clone(), kind: StereoKind::SideBySide, left: d.node.clone(), right: d.node.clone(), basis, modes: wide });
    }
    out.sort_by_key(|p| node_number(&p.left));
    out
}

/// One picture as straight RGBA.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Cut a wide RGBA picture into its left and right halves.
pub fn split_side_by_side(width: u32, height: u32, rgba: &[u8]) -> Result<(Picture, Picture), String> {
    if width < 2 || width % 2 != 0 {
        return Err(format!("a picture {width} wide cannot be two equal eyes"));
    }
    if rgba.len() != (width as usize) * (height as usize) * 4 {
        return Err("the picture is not the size it says".into());
    }
    let half = (width / 2) as usize;
    let (mut l, mut r) = (Vec::with_capacity(half * height as usize * 4), Vec::with_capacity(half * height as usize * 4));
    for row in rgba.chunks_exact(width as usize * 4) {
        l.extend_from_slice(&row[..half * 4]);
        r.extend_from_slice(&row[half * 4..]);
    }
    Ok((Picture { width: half as u32, height, rgba: l }, Picture { width: half as u32, height, rgba: r }))
}

/// Both eyes of one moment.
#[derive(Clone, Debug, PartialEq)]
pub struct StereoFrame {
    pub left: Picture,
    pub right: Picture,
    /// Two devices only: how many milliseconds apart the two pictures were taken off their cameras (the eyes are not hardware-synchronised
    /// when they are two nodes; one wide picture has none).
    pub skew_ms: Option<f32>,
}

/// A pair streaming.
pub struct StereoFeed {
    kind: StereoKind,
    left: Box<dyn Capture>,
    right: Option<Box<dyn Capture>>,
    granted: Option<f32>,
}

fn rgba_of(f: &RawFrame) -> Result<Picture, String> {
    f.to_rgba().map(|(width, height, rgba)| Picture { width, height, rgba })
}

impl StereoFeed {
    /// The mode of the stream (side by side: the whole wide picture; two devices: one eye).
    pub fn mode(&self) -> Mode {
        self.left.mode()
    }
    /// The rate the camera said it granted.
    pub fn granted_fps(&self) -> Option<f32> {
        self.granted
    }
    pub fn kind(&self) -> StereoKind {
        self.kind
    }
    /// The next pair of pictures, waiting at most `timeout_ms` for each side; `Ok(None)` when one did not come in time.
    pub fn next_pair(&mut self, timeout_ms: u32) -> Result<Option<StereoFrame>, String> {
        let Some(a) = self.left.next(timeout_ms)? else { return Ok(None) };
        match &mut self.right {
            None => {
                let pic = rgba_of(&a)?;
                let (left, right) = split_side_by_side(pic.width, pic.height, &pic.rgba)?;
                Ok(Some(StereoFrame { left, right, skew_ms: None }))
            }
            Some(r) => {
                let t0 = std::time::Instant::now();
                let Some(b) = r.next(timeout_ms)? else { return Ok(None) };
                Ok(Some(StereoFrame { left: rgba_of(&a)?, right: rgba_of(&b)?, skew_ms: Some(t0.elapsed().as_secs_f32() * 1000.0) }))
            }
        }
    }
}

impl StereoFeed {
    /// Count raw pictures for at most `window` or `max_frames` and say how fast they came: the one wide stream, or each eye in turn
    /// (left, then right, in a loop). Nothing is decoded: decoding a 3840x1080 picture is slower than the camera and would be measured
    /// instead of it. The second value is the right eye of two devices.
    pub fn measure(&mut self, window: std::time::Duration, max_frames: u32) -> (super::modes::Measured, Option<super::modes::Measured>) {
        use super::modes::{FpsMeter, Measured};
        let t0 = std::time::Instant::now();
        let (mut ml, mut mr) = (FpsMeter::default(), FpsMeter::default());
        let mut error = None;
        'run: while t0.elapsed() < window && (ml.frames() as u32) < max_frames {
            match self.left.next(200) {
                Ok(Some(_)) => ml.record(t0.elapsed().as_secs_f64() * 1000.0),
                Ok(None) => {}
                Err(e) => {
                    error = Some(e);
                    break 'run;
                }
            }
            if let Some(r) = &mut self.right {
                match r.next(200) {
                    Ok(Some(_)) => mr.record(t0.elapsed().as_secs_f64() * 1000.0),
                    Ok(None) => {}
                    Err(e) => {
                        error = Some(format!("the right eye: {e}"));
                        break 'run;
                    }
                }
            }
        }
        let secs = t0.elapsed().as_secs_f32();
        let mk = |m: &FpsMeter, error: Option<String>| Measured { frames: m.frames() as u32, seconds: secs, fps: m.fps(), longest_gap_ms: m.longest_gap_ms(), error };
        let left = mk(&ml, error);
        let right = self.right.is_some().then(|| mk(&mr, None));
        (left, right)
    }
}

/// Open a pair: one camera for side by side, both for two devices (the same size and rate asked of each). `devs` are the cameras of the
/// machine; the nodes the pair names are looked up in them.
pub fn open_pair(opener: &dyn Opener, devs: &[CamDevice], pair: &StereoPair, want: &Want) -> Result<StereoFeed, String> {
    let find = |n: &str| devs.iter().find(|d| d.node == n).ok_or_else(|| format!("the camera {n} of this pair is not plugged in"));
    let l = find(&pair.left)?;
    let lo = opener.open_rated(l, want)?;
    let granted = lo.cap.fps();
    let ro = match pair.kind {
        StereoKind::SideBySide => None,
        StereoKind::TwoDevices => {
            let r = find(&pair.right)?;
            // the right eye gets the mode the left one was really given, so both eyes match even when the camera rounded the request
            let m = lo.cap.mode();
            let w = Want { width: Some(m.width), height: Some(m.height), pix: Some(m.pix), fps: granted.map(FpsWant::Exactly).unwrap_or(want.fps) };
            Some(opener.open_rated(r, &w).map_err(|e| format!("the right eye ({}): {e}", pair.right))?.cap)
        }
    };
    Ok(StereoFeed { kind: pair.kind, left: lo.cap, right: ro, granted })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::detect::Caps;
    use crate::fake::{self, FakeOpener};
    use crate::Pix;

    fn cam(node: &str, name: &str, physical: &str) -> CamDevice {
        let mut d = fake::device(node, name);
        d.physical = physical.into();
        d.caps = Caps { driver: "uvcvideo".into(), card: name.into(), bus: "usb".into(), caps: crate::v4l2::CAP_VIDEO_CAPTURE | crate::v4l2::CAP_STREAMING };
        d
    }
    fn rm(pix: Pix, w: u32, h: u32, fps: &[f32]) -> RatedMode {
        RatedMode::new(Mode { pix, width: w, height: h }, fps.to_vec())
    }
    fn plain_modes(_: &CamDevice) -> Vec<RatedMode> {
        vec![rm(Pix::Mjpeg, 1920, 1080, &[60.0, 30.0]), rm(Pix::Mjpeg, 1280, 720, &[60.0])]
    }

    #[test]
    fn eye_words_are_read_from_names_and_removed_to_compare_makes() {
        assert_eq!(side_of("Stereo Camera (Left)"), Some(Side::Left));
        assert_eq!(side_of("USB 3D Cam R"), Some(Side::Right));
        assert_eq!(side_of("USB Stereo_Cam_right:"), Some(Side::Right));
        assert_eq!(side_of("Leftfield HD Webcam"), None, "a word that only starts with left is not an eye");
        assert_eq!(side_of("HD Webcam"), None);
        assert_eq!(side_of("left and right test cam"), None, "both words say nothing");
        assert_eq!(base_name("Stereo Camera (Left)"), base_name("stereo camera (RIGHT)"));
        assert_eq!(base_name("USB 3D Cam L"), "usb 3d cam");
    }

    #[test]
    fn two_eyes_wide_is_side_by_side_but_an_ordinary_size_is_not() {
        let m = |w, h| Mode { pix: Pix::Mjpeg, width: w, height: h };
        assert!(is_side_by_side(&m(3840, 1080), "UVC Camera"));
        assert!(is_side_by_side(&m(2560, 720), "x"));
        assert!(!is_side_by_side(&m(1920, 1080), "Stereo Camera"));
        assert!(!is_side_by_side(&m(1280, 720), "x"));
        assert!(!is_side_by_side(&m(1280, 480), "Webcam"), "2.67: only a name that says stereo vouches for it");
        assert!(is_side_by_side(&m(1280, 480), "USB Stereo Camera"));
        assert!(!is_side_by_side(&m(3841, 1080), "x"), "an odd width cannot be two equal eyes");
        assert!(!is_side_by_side(&m(0, 0), "x"));
    }

    #[test]
    fn two_nodes_of_one_usb_device_that_say_left_and_right_are_a_pair_with_the_left_first() {
        let devs = [cam("video2", "Stereo Camera (Right)", "/usb/1-4"), cam("video0", "Stereo Camera (Left)", "/usb/1-4")];
        let p = detect_pairs(&devs, &plain_modes);
        assert_eq!(p.len(), 1);
        assert_eq!((p[0].kind, p[0].left.as_str(), p[0].right.as_str(), p[0].id.as_str()), (StereoKind::TwoDevices, "video0", "video2", "stereo:video0+video2"));
        assert!(p[0].basis.contains("left and right"));
        assert_eq!(p[0].name, "stereo camera");
        assert_eq!(p[0].modes.len(), 2);
        assert_eq!(p[0].eye_size(&p[0].modes[0].mode), (1920, 1080));
    }

    #[test]
    fn two_unnamed_nodes_of_one_usb_device_with_identical_modes_are_a_pair_and_different_modes_are_not() {
        let devs = [cam("video0", "UVC Camera", "/usb/1-4"), cam("video2", "UVC Camera", "/usb/1-4")];
        let p = detect_pairs(&devs, &plain_modes);
        assert_eq!(p.len(), 1);
        assert!(p[0].basis.contains("same modes"));
        let different = |d: &CamDevice| if d.node == "video0" { plain_modes(d) } else { vec![rm(Pix::Yuyv, 640, 480, &[30.0])] };
        assert!(detect_pairs(&devs, &different).is_empty(), "a webcam and its other face are not eyes");
        // three nodes on one device with no names: not guessed
        let three = [cam("video0", "UVC", "/u"), cam("video2", "UVC", "/u"), cam("video4", "UVC", "/u")];
        assert!(detect_pairs(&three, &plain_modes).is_empty());
    }

    #[test]
    fn eyes_on_two_usb_devices_pair_only_by_name_and_make() {
        let devs = [cam("video0", "Stereo Cam (Left)", "/usb/1-1"), cam("video2", "Stereo Cam (Right)", "/usb/1-2")];
        let p = detect_pairs(&devs, &plain_modes);
        assert_eq!(p.len(), 1);
        assert!(p[0].basis.contains("one make"));
        // two identical webcams with no eye in the name are two cameras
        let twins = [cam("video0", "HD Webcam", "/usb/1-1"), cam("video2", "HD Webcam", "/usb/1-2")];
        assert!(detect_pairs(&twins, &plain_modes).is_empty());
        // a left and a right of different makes are not each other's
        let odd = [cam("video0", "Alpha Cam (Left)", "/usb/1-1"), cam("video2", "Beta Cam (Right)", "/usb/1-2")];
        assert!(detect_pairs(&odd, &plain_modes).is_empty());
        // two lefts and one right: ambiguous, no guess
        let amb = [cam("video0", "S (Left)", "/a"), cam("video2", "S (Left)", "/b"), cam("video4", "S (Right)", "/c")];
        assert!(detect_pairs(&amb, &plain_modes).is_empty());
    }

    #[test]
    fn a_single_wide_stream_is_a_side_by_side_pair_with_only_its_wide_modes() {
        let wide = |_: &CamDevice| vec![rm(Pix::Mjpeg, 3840, 1080, &[60.0, 30.0]), rm(Pix::Mjpeg, 1920, 1080, &[60.0]), rm(Pix::Yuyv, 2560, 720, &[15.0])];
        let p = detect_pairs(&[cam("video0", "USB Stereo Camera", "/usb/1-4")], &wide);
        assert_eq!(p.len(), 1);
        assert_eq!((p[0].kind, p[0].left.as_str(), p[0].right.as_str()), (StereoKind::SideBySide, "video0", "video0"));
        assert_eq!(p[0].modes.len(), 2, "the ordinary 1920x1080 mode is not a stereo mode");
        assert_eq!(p[0].eye_size(&Mode { pix: Pix::Mjpeg, width: 3840, height: 1080 }), (1920, 1080));
        assert!(p[0].basis.contains("name says stereo"));
        // an ordinary webcam makes no pair
        assert!(detect_pairs(&[cam("video0", "HD Webcam", "/u")], &plain_modes).is_empty());
        assert!(detect_pairs(&[], &plain_modes).is_empty());
    }

    #[test]
    fn a_node_in_a_two_device_pair_is_not_also_a_side_by_side_pair() {
        let wide_both = |_: &CamDevice| vec![rm(Pix::Mjpeg, 3840, 1080, &[30.0])];
        let devs = [cam("video0", "Stereo (Left)", "/u"), cam("video2", "Stereo (Right)", "/u")];
        let p = detect_pairs(&devs, &wide_both);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].kind, StereoKind::TwoDevices);
    }

    #[test]
    fn a_wide_picture_is_cut_into_two_equal_halves_row_by_row() {
        // 4x2: the left two columns are 1, the right two columns are 2
        let mut px = Vec::new();
        for _ in 0..2 {
            for x in 0..4u8 {
                px.extend_from_slice(&[if x < 2 { 1 } else { 2 }, 0, 0, 255]);
            }
        }
        let (l, r) = split_side_by_side(4, 2, &px).unwrap();
        assert_eq!((l.width, l.height, r.width, r.height), (2, 2, 2, 2));
        assert!(l.rgba.chunks(4).all(|p| p[0] == 1) && r.rgba.chunks(4).all(|p| p[0] == 2));
        assert_eq!(l.rgba.len(), 2 * 2 * 4);
        assert!(split_side_by_side(5, 1, &[0; 20]).is_err(), "odd width");
        assert!(split_side_by_side(4, 2, &[0; 10]).is_err(), "short buffer");
        assert!(split_side_by_side(0, 0, &[]).is_err());
    }

    #[test]
    fn a_side_by_side_pair_streams_two_pictures_from_one_camera() {
        let o = FakeOpener::default();
        let dev = fake::device("video0", "USB Stereo Camera");
        let pair = StereoPair { id: "stereo:video0".into(), name: "x".into(), kind: StereoKind::SideBySide, left: "video0".into(), right: "video0".into(), basis: String::new(), modes: vec![] };
        let mut feed = open_pair(&o, &[dev], &pair, &Want { width: Some(1280), height: Some(720), pix: None, fps: FpsWant::Highest }).unwrap();
        assert_eq!(feed.kind(), StereoKind::SideBySide);
        assert_eq!(feed.granted_fps(), Some(60.0));
        let f = feed.next_pair(50).unwrap().unwrap();
        assert_eq!((f.left.width, f.left.height, f.right.width, f.right.height), (640, 720, 640, 720));
        assert_eq!(f.skew_ms, None);
        assert_eq!(o.opened.lock().unwrap().len(), 1, "one camera opened");
    }

    #[test]
    fn a_two_device_pair_opens_both_with_the_same_mode_and_rate_and_reports_the_skew() {
        let o = FakeOpener::default();
        let devs = [fake::device("video0", "S (Left)"), fake::device("video2", "S (Right)")];
        let pair = StereoPair { id: "stereo:video0+video2".into(), name: "s".into(), kind: StereoKind::TwoDevices, left: "video0".into(), right: "video2".into(), basis: String::new(), modes: vec![] };
        let mut feed = open_pair(&o, &devs, &pair, &Want { width: Some(1280), height: Some(720), pix: None, fps: FpsWant::Highest }).unwrap();
        let f = feed.next_pair(50).unwrap().unwrap();
        assert_eq!((f.left.width, f.right.width), (1280, 1280));
        assert!(f.skew_ms.is_some());
        let opened = o.opened.lock().unwrap().clone();
        assert_eq!(opened.len(), 2);
        assert_eq!(opened[0].1, opened[1].1, "both eyes in the same mode");
        assert_eq!((opened[0].0.as_str(), opened[1].0.as_str()), ("video0", "video2"));
    }

    #[test]
    fn a_pair_is_measured_raw_one_stream_or_each_eye_and_an_unplugged_eye_ends_it_with_the_reason() {
        let o = FakeOpener::default();
        let devs = [fake::device("video0", "S (Left)"), fake::device("video2", "S (Right)")];
        let pair = StereoPair { id: "i".into(), name: "s".into(), kind: StereoKind::TwoDevices, left: "video0".into(), right: "video2".into(), basis: String::new(), modes: vec![] };
        let w = Want { width: Some(1280), height: Some(720), pix: None, fps: FpsWant::Highest };
        let mut feed = open_pair(&o, &devs, &pair, &w).unwrap();
        let (l, r) = feed.measure(std::time::Duration::from_secs(5), 4);
        assert_eq!(l.frames, 4);
        assert_eq!(r.unwrap().frames, 4, "the right eye is read in step with the left");
        let one = StereoPair { kind: StereoKind::SideBySide, ..pair.clone() };
        let mut feed = open_pair(&o, &devs, &one, &w).unwrap();
        let (l, r) = feed.measure(std::time::Duration::from_secs(5), 3);
        assert_eq!(l.frames, 3);
        assert!(r.is_none(), "one wide stream has no second eye");
        let o = FakeOpener { fail_after: Some(2), ..FakeOpener::default() };
        let mut feed = open_pair(&o, &devs, &pair, &w).unwrap();
        let (l, _) = feed.measure(std::time::Duration::from_secs(5), 100);
        assert!(l.error.unwrap().contains("disconnected"));
    }

    #[test]
    fn a_pair_with_an_unplugged_eye_or_a_refused_rate_says_which() {
        let o = FakeOpener::default();
        let pair = StereoPair { id: "i".into(), name: "s".into(), kind: StereoKind::TwoDevices, left: "video0".into(), right: "video2".into(), basis: String::new(), modes: vec![] };
        let e = open_pair(&o, &[fake::device("video0", "a")], &pair, &Want::highest()).map(|_| ()).unwrap_err();
        assert!(e.contains("video2") && e.contains("not plugged in"), "{e}");
        let e = open_pair(&o, &[fake::device("video0", "a"), fake::device("video2", "b")], &pair, &Want { width: Some(1280), height: Some(720), pix: None, fps: FpsWant::Exactly(144.0) }).map(|_| ()).unwrap_err();
        assert!(e.contains("144"), "{e}");
    }
}
