//! The shell in a web browser ("pixel streaming"): an HTTPS and WebSocket server of our own that signs people in with the
//! accounts of this machine and streams their screen to a canvas, taking keys and mouse back. Every tile works at once
//! because the browser only ever sees pixels; no tile needs a web version.

pub mod adapt;
pub mod adopt_server;
pub mod api;
pub mod clientpage;
pub mod clientsession;
pub mod connectdl;
pub mod codec;
pub mod devconfig;
pub mod devicekeys;
pub mod devfw;
pub mod bootfw;
pub mod loginfw;
pub mod fleetfw;
pub mod devname;
pub mod devserver;
pub mod fleet_screen;
pub mod http;
pub mod frameenv;
pub mod frameroutes;
pub mod input;
pub mod modes;
pub mod page;
pub mod picturepump;
pub mod relay;
pub mod screen;
#[cfg(feature = "inprocess-shell")]
pub mod shellscreen;
pub mod uicameras;
pub mod uiscreen;
pub mod server;
pub mod session;
pub mod tls;
pub mod webswitch;
pub mod ws;

#[cfg(test)]
mod codec_tests;
#[cfg(test)]
mod fleet_screen_tests;
