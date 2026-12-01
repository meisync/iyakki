//! Stations to start from, by language: (name, stream address). Most answered with MP3 audio over HTTPS when this list was made (24 October 2026), the best known ones among the most listened to on the public Radio Browser directory. A few send AAC, AAC+ or HLS; `needs_addon` says which, and they play once the person has installed the audio add-on. Stations move and disappear, so a failing one says why and the person can add their own.

pub use iyakki_tile_api::radio::Language;
pub use iyakki_tile_api::radio_languages::LANGUAGES;

/// Stations whose address does not say that they need the audio add-on (AAC+ over plain HTTP, HLS lists).
const ADDON_URLS: &[&str] = &[];

/// Whether a station of this list sends AAC (or HLS, whose audio is mostly AAC) and so needs the audio add-on. Addresses the
/// person added are not asked: the player finds out by looking at the stream.
pub fn needs_addon(url: &str) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or("");
    ADDON_URLS.contains(&url) || path.ends_with(".aac") || path.ends_with(".aacp") || path.ends_with(".m3u8")
}

#[cfg(test)]
#[path = "radio_stations_tests.rs"]
mod tests;
