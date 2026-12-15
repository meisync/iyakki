//! This computer's USB cameras as the camera hub's provider (`iyakki_shared::cameras::UsbProvider`), found and opened through this crate's own
//! detection and V4L2 (F-SDK-1442). It lived in the apps (`ShellUsb`); it sits below them so the core builds the hub itself and offers the
//! cameras to a client without the shell or the apps being linked. The apps keep the old name as an alias.

use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use iyakki_shared::cameras as agent;

use crate::{jpeg, CamDevice, Capture, Opener, Pix, Presence};

/// The cameras plugged into this computer, found and opened through the shared camera module.
pub struct SystemUsb {
    presence: Mutex<Presence>,
    opener: Arc<dyn Opener>,
    cache: Mutex<Option<(Instant, Vec<(CamDevice, agent::UsbCam)>)>>,
}

impl SystemUsb {
    pub fn system() -> SystemUsb {
        SystemUsb::with(Presence::system(), Arc::new(crate::v4l2::V4l2Opener))
    }

    pub fn with(presence: Presence, opener: Arc<dyn Opener>) -> SystemUsb {
        SystemUsb { presence: Mutex::new(presence), opener, cache: Mutex::new(None) }
    }

    /// The one provider of this process (the scan and its one-second cache are shared by everything that asks).
    pub fn shared() -> Arc<SystemUsb> {
        static U: OnceLock<Arc<SystemUsb>> = OnceLock::new();
        U.get_or_init(|| Arc::new(SystemUsb::system())).clone()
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

impl agent::UsbProvider for SystemUsb {
    fn list(&self) -> Vec<agent::UsbCam> {
        self.devices().into_iter().map(|(_, c)| c).collect()
    }

    fn open(&self, id: &str) -> Result<Box<dyn agent::Feed>, agent::FeedErr> {
        let dev = self.devices().into_iter().find(|(_, c)| c.id == id).map(|(d, _)| d).ok_or_else(|| agent::FeedErr::Lost("the camera was unplugged".into()))?;
        match self.opener.open(&dev, None) {
            Ok(o) => Ok(Box::new(UsbFeed(o.cap))),
            Err(e) if e.contains("busy") || e.contains("EBUSY") => Err(agent::FeedErr::Busy("the camera is in use by another app (is the CAMERA app open?)".into())),
            Err(e) => Err(agent::FeedErr::Lost(e)),
        }
    }
}
