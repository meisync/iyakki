//! USB cameras for the CAMERA tile. Finding them, V4L2, JPEG frames, pixel work, the camera's own files and the stop set of the end of a session
//! moved below the apps into the crate `iyakki-camio` (F-SDK-1442) so the core can build the camera hub without linking the apps; they are
//! re-exported here, so every path `crate::camera::...` stays. What stays here: MJPEG/AVI recording ([`avi`]), passport photos and print
//! sheets ([`passport`]), the threads that keep a live picture coming while the app draws ([`live`]), the agent's camera ([`agentcam`]), the
//! browser's camera as an opener ([`browsercam`]), the checkup probe ([`probe`]) and the print specs ([`specs`]).

pub mod agentcam;
pub mod avi;
pub mod browsercam;
pub mod live;
pub mod passport;
pub mod probe;
pub mod specs;

pub use iyakki_camio::*;

/// Under the person's home: the name of the camera they chose.
pub const CHOICE_FILE: &str = ".config/iyakki/camera";

pub fn load_choice(file: &std::path::Path) -> String {
    std::fs::read_to_string(file).map(|t| t.trim().to_string()).unwrap_or_default()
}

/// The camera to start with: the one the person chose last time when it is connected, else the built-in one, else the first.
pub fn preferred(cams: &[CamDevice], saved: &str) -> usize {
    cams.iter().position(|c| !saved.is_empty() && c.name == saved).or_else(|| cams.iter().position(|c| c.builtin)).unwrap_or(0)
}
