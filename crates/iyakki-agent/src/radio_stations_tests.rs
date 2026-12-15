//! Tests of the preset station list and the audio add-on check (`radio_stations.rs`).

use super::*;

fn language(name: &str) -> &'static Language {
    LANGUAGES.iter().find(|l| l.name == name).expect("language in the table")
}

#[test]
fn table_starts_with_tamil_then_telugu() {
    assert_eq!(LANGUAGES[0].name, "Tamil");
    assert_eq!(LANGUAGES[1].name, "Telugu");
}

#[test]
fn table_has_81_languages() {
    assert_eq!(LANGUAGES.len(), 81);
}

#[test]
fn tamil_has_sixteen_stations() {
    assert_eq!(language("Tamil").stations.len(), 16);
}

#[test]
fn zulu_has_one_station() {
    assert_eq!(language("Zulu").stations.len(), 1);
}

#[test]
fn first_tamil_station_is_sooriyan_fm() {
    assert_eq!(LANGUAGES[0].stations[0], ("Sooriyan FM", "https://radio.lotustechnologieslk.net:8006/;stream.mp3"));
}

#[test]
fn zulu_station_is_amapiano_fm() {
    assert_eq!(language("Zulu").stations[0], ("Amapiano FM", "https://stream.zeno.fm/xs6zeac1ts8uv"));
}

#[test]
fn exactly_one_preset_is_plain_http() {
    let plain: Vec<&str> = LANGUAGES.iter().flat_map(|l| l.stations.iter()).map(|(_, url)| *url).filter(|u| u.starts_with("http://")).collect();
    assert_eq!(plain, vec!["http://stream.radiosai.net:8020/"]);
}

#[test]
fn every_preset_address_is_http_or_https() {
    for lang in LANGUAGES {
        for (_, url) in lang.stations {
            assert!(url.starts_with("https://") || url.starts_with("http://"), "{url}");
        }
    }
}

#[test]
fn every_preset_name_is_not_empty() {
    for lang in LANGUAGES {
        for (name, _) in lang.stations {
            assert!(!name.is_empty());
        }
    }
}

#[test]
fn four_presets_in_the_whole_table_need_the_addon() {
    let n = LANGUAGES.iter().flat_map(|l| l.stations.iter()).filter(|(_, url)| needs_addon(url)).count();
    assert_eq!(n, 4);
}

#[test]
fn three_tamil_presets_need_the_addon() {
    let n = language("Tamil").stations.iter().filter(|(_, url)| needs_addon(url)).count();
    assert_eq!(n, 3);
}

#[test]
fn the_zulu_preset_does_not_need_the_addon() {
    assert!(!needs_addon(language("Zulu").stations[0].1));
}

#[test]
fn plain_mp3_does_not_need_the_addon() {
    assert!(!needs_addon("https://stream.example.net/live.mp3"));
}

#[test]
fn aac_needs_the_addon() {
    assert!(needs_addon("https://stream.example.net/live.aac"));
}

#[test]
fn aacp_needs_the_addon() {
    assert!(needs_addon("https://stream.example.net/live.aacp"));
}

#[test]
fn hls_playlist_needs_the_addon() {
    assert!(needs_addon("https://stream.example.net/live/index.m3u8"));
}

#[test]
fn query_string_does_not_hide_the_extension() {
    assert!(needs_addon("https://stream.example.net/live.aac?token=abc"));
}

#[test]
fn fragment_does_not_hide_the_extension() {
    assert!(needs_addon("https://stream.example.net/live.m3u8#t=1"));
}

#[test]
fn extension_after_fragment_is_not_the_path() {
    assert!(!needs_addon("https://stream.example.net/live.mp3#x.aac"));
}

#[test]
fn extension_check_is_case_sensitive() {
    assert!(!needs_addon("https://stream.example.net/live.AAC"));
}

#[test]
fn ogg_does_not_need_the_addon() {
    assert!(!needs_addon("https://stream.example.net/live.ogg"));
}

#[test]
fn bare_host_does_not_need_the_addon() {
    assert!(!needs_addon("https://stream.example.net"));
}

#[test]
fn empty_address_does_not_need_the_addon() {
    assert!(!needs_addon(""));
}

#[test]
fn aac_in_the_middle_of_the_path_is_not_the_extension() {
    assert!(!needs_addon("https://stream.example.net/aac/live.mp3"));
}
