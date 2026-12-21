//! D-CAM-WEBRTC-1216: the rules of the person's camera WebRTC choices, in one place that the real core and the fake share (so a test of an app against the
//! fake means the same as the device). Pure: no file, no clock, no camera. The real core keeps a [`WebrtcChoice`] per person on disk; this module decides
//! what a choice may be and what the status says. See docs/development/CAMERA-WEBRTC.md.

use crate::cameras::{CameraInfo, WebrtcRow, WebrtcSetting, WebrtcStatus, ENGINE_NOT_BUILT, NOT_YOURS, SENDER_NOT_BUILT};
use serde::{Deserialize, Serialize};

/// What this build can do. Both are false until the engine hook and the sender exist (planned rows F-CAM-WEBRTC-ENGINE and F-CAM-WEBRTC-SENDER).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WebrtcCaps {
    /// The web engine of this image was built with WEB_MEDIA=1 and takes its capture device from the core.
    pub engine_built: bool,
    /// The core can send a camera as a WebRTC stream.
    pub sender_built: bool,
}

/// One person's choices. Ids only (names are looked up when shown). The default is everything off.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WebrtcChoice {
    /// The camera the Browser's calls use.
    pub browser: Option<String>,
    /// The cameras whose share switch is on.
    pub share: Vec<String>,
    /// The cameras that start without the card each time.
    pub always: Vec<String>,
}

impl WebrtcChoice {
    /// Whether nothing is chosen (the file is then removed, not written).
    pub fn is_empty(&self) -> bool {
        self.browser.is_none() && self.share.is_empty() && self.always.is_empty()
    }

    /// Apply one setting. `cams` are the cameras the person may watch now; `may_share` says whether they may share one. Changes nothing on an error.
    pub fn apply(&mut self, setting: WebrtcSetting, camera: &str, cams: &[CameraInfo], may_share: &dyn Fn(&str) -> bool, caps: WebrtcCaps) -> Result<String, String> {
        let known = cams.iter().find(|c| c.id == camera);
        let name = known.map(|c| c.name.clone()).unwrap_or_default();
        match setting {
            WebrtcSetting::BrowserNone => {
                self.browser = None;
                Ok("No camera is chosen for the Browser's calls.".into())
            }
            WebrtcSetting::BrowserCalls => {
                known.ok_or(NOT_YOURS)?;
                self.browser = Some(camera.to_string());
                Ok(if caps.engine_built { format!("{name} is now the camera for the Browser's calls. A page still asks before it sees it.") } else { format!("{name} is chosen for the Browser's calls. {ENGINE_NOT_BUILT}: pages cannot use it yet.") })
            }
            WebrtcSetting::ShareOn => {
                known.ok_or(NOT_YOURS)?;
                if !may_share(camera) {
                    return Err("only the owner of a camera, or a camera plugged into this computer, can be shared as a live stream".into());
                }
                if !self.share.iter().any(|i| i == camera) {
                    self.share.push(camera.to_string());
                }
                Ok(if caps.sender_built { format!("Sharing of {name} is on. Nothing is sent until a viewer opens the link and you allow the camera card.") } else { format!("Sharing of {name} is on. {SENDER_NOT_BUILT}: nothing streams.") })
            }
            WebrtcSetting::ShareOff => {
                if known.is_none() && !self.share.iter().any(|i| i == camera) {
                    return Err(NOT_YOURS.into());
                }
                self.share.retain(|i| i != camera);
                Ok(format!("Sharing of {} is off.", if name.is_empty() { "the camera" } else { &name }))
            }
            WebrtcSetting::AlwaysOn => {
                known.ok_or(NOT_YOURS)?;
                if !self.always.iter().any(|i| i == camera) {
                    self.always.push(camera.to_string());
                }
                Ok(format!("{name} starts without asking the camera card each time."))
            }
            WebrtcSetting::AlwaysOff => {
                if known.is_none() && !self.always.iter().any(|i| i == camera) {
                    return Err(NOT_YOURS.into());
                }
                self.always.retain(|i| i != camera);
                Ok(format!("{} asks the camera card every time.", if name.is_empty() { "The camera" } else { &name }))
            }
        }
    }

    /// The status: a row per camera the person may watch now (a camera that is gone or no longer theirs is dropped, never returned).
    pub fn status(&self, cams: &[CameraInfo], may_share: &dyn Fn(&str) -> bool, caps: WebrtcCaps) -> WebrtcStatus {
        let rows = cams
            .iter()
            .map(|c| {
                let (browser, share, always) = (self.browser.as_deref() == Some(&c.id), self.share.contains(&c.id), self.always.contains(&c.id));
                let mut state = Vec::new();
                if browser {
                    state.push(if caps.engine_built { "Chosen for the Browser's calls.".to_string() } else { format!("Chosen for the Browser's calls. {ENGINE_NOT_BUILT}: pages cannot use it yet.") });
                }
                if share {
                    state.push(if caps.sender_built { "Sharing is on; nothing is sent until a viewer opens the link and you allow the card.".to_string() } else { format!("Sharing is on. {SENDER_NOT_BUILT}: nothing streams.") });
                }
                if state.is_empty() {
                    state.push("Off".into());
                }
                WebrtcRow { id: c.id.clone(), name: c.name.clone(), browser, share, always, may_share: may_share(&c.id), state: state.join(" ") }
            })
            .collect();
        WebrtcStatus { engine_note: (!caps.engine_built).then(|| ENGINE_NOT_BUILT.to_string()), sender_note: (!caps.sender_built).then(|| SENDER_NOT_BUILT.to_string()), rows, viewers: 0, link: None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cameras::{CamStatus, SourceKind};

    fn cam(id: &str, name: &str) -> CameraInfo {
        CameraInfo { id: id.into(), name: name.into(), source: SourceKind::Usb, status: CamStatus::Live, detail: String::new(), ptz: false, recording: false, motion_watch: false, size: (0, 0) }
    }
    fn cams() -> Vec<CameraInfo> {
        vec![cam("web", "Laptop camera"), cam("door", "Front door")]
    }
    fn only_web(id: &str) -> bool {
        id == "web"
    }

    #[test]
    fn everything_is_off_by_default_and_the_status_says_which_parts_are_not_built() {
        let s = WebrtcChoice::default().status(&cams(), &only_web, WebrtcCaps::default());
        assert!(s.rows.iter().all(|r| !r.browser && !r.share && !r.always && r.state == "Off"));
        assert_eq!((s.engine_note.as_deref(), s.sender_note.as_deref()), (Some("Engine not built here"), Some("Stream sender not built yet")));
        assert_eq!((s.viewers, s.link), (0, None));
        assert_eq!(s.rows.iter().map(|r| r.may_share).collect::<Vec<_>>(), vec![true, false]);
        let built = WebrtcChoice::default().status(&cams(), &only_web, WebrtcCaps { engine_built: true, sender_built: true });
        assert!(built.engine_note.is_none() && built.sender_note.is_none());
    }

    #[test]
    fn the_browser_camera_is_a_radio_and_none_clears_it() {
        let mut c = WebrtcChoice::default();
        let r = c.apply(WebrtcSetting::BrowserCalls, "web", &cams(), &only_web, WebrtcCaps::default()).unwrap();
        assert!(r.contains("Engine not built here"), "{r}");
        c.apply(WebrtcSetting::BrowserCalls, "door", &cams(), &only_web, WebrtcCaps::default()).unwrap();
        let s = c.status(&cams(), &only_web, WebrtcCaps::default());
        assert_eq!(s.rows.iter().filter(|r| r.browser).map(|r| r.id.as_str()).collect::<Vec<_>>(), vec!["door"], "one at a time");
        assert!(c.apply(WebrtcSetting::BrowserCalls, "nobody", &cams(), &only_web, WebrtcCaps::default()).is_err());
        assert_eq!(c.browser.as_deref(), Some("door"), "a refusal changes nothing");
        c.apply(WebrtcSetting::BrowserNone, "", &cams(), &only_web, WebrtcCaps::default()).unwrap();
        assert!(c.is_empty());
    }

    #[test]
    fn sharing_needs_a_camera_the_person_may_share_and_says_honestly_that_no_sender_exists() {
        let mut c = WebrtcChoice::default();
        let e = c.apply(WebrtcSetting::ShareOn, "door", &cams(), &only_web, WebrtcCaps::default()).unwrap_err();
        assert!(e.contains("owner of a camera"), "{e}");
        let r = c.apply(WebrtcSetting::ShareOn, "web", &cams(), &only_web, WebrtcCaps::default()).unwrap();
        assert!(r.contains("Stream sender not built yet") && r.contains("nothing streams"), "{r}");
        c.apply(WebrtcSetting::ShareOn, "web", &cams(), &only_web, WebrtcCaps::default()).unwrap();
        assert_eq!(c.share, vec!["web"], "once");
        let s = c.status(&cams(), &only_web, WebrtcCaps::default());
        assert!(s.rows[0].share && s.rows[0].state.contains("Stream sender not built yet"));
        c.apply(WebrtcSetting::ShareOff, "web", &cams(), &only_web, WebrtcCaps::default()).unwrap();
        assert!(c.is_empty());
        let ok = WebrtcCaps { engine_built: true, sender_built: true };
        assert!(c.apply(WebrtcSetting::ShareOn, "web", &cams(), &only_web, ok).unwrap().contains("allow the camera card"));
    }

    #[test]
    fn always_is_per_camera_and_a_gone_camera_can_still_be_switched_off_but_never_shown() {
        let mut c = WebrtcChoice::default();
        c.apply(WebrtcSetting::AlwaysOn, "web", &cams(), &only_web, WebrtcCaps::default()).unwrap();
        assert!(c.apply(WebrtcSetting::AlwaysOn, "ghost", &cams(), &only_web, WebrtcCaps::default()).is_err());
        let gone = vec![cam("door", "Front door")];
        assert!(c.status(&gone, &only_web, WebrtcCaps::default()).rows.iter().all(|r| r.id != "web"), "a camera that is gone is not returned");
        c.apply(WebrtcSetting::AlwaysOff, "web", &gone, &only_web, WebrtcCaps::default()).unwrap();
        assert!(c.is_empty());
        assert!(c.apply(WebrtcSetting::AlwaysOff, "web", &gone, &only_web, WebrtcCaps::default()).is_err(), "nothing left to switch off");
    }

    #[test]
    fn the_setting_words_round_trip() {
        for w in ["browser_calls", "browser_none", "share_on", "share_off", "always_on", "always_off"] {
            assert_eq!(WebrtcSetting::from_word(w).unwrap().word(), w);
        }
        assert!(WebrtcSetting::from_word("on").is_none());
    }
}
