//! The media library's pure parts: how a track reads, the filters and groupings of the library, the repeat cycle, playlist
//! names, the M3U text, the shuffle, the file-kind checks, the sample folder rules, the tag readers that work on bytes, and the
//! serialised shapes. Nothing here opens a media file or reads the disk; the MP3, Ogg and MP4 length readers need files and
//! are not covered.

use super::*;
use std::path::Path;

fn track(path: &str, kind: Kind, title: &str, artist: &str, album: &str, seconds: Option<u32>) -> Track {
    Track { path: path.into(), kind, title: title.into(), artist: artist.into(), album: album.into(), seconds, genre: String::new(), year: 0, size: 0, mtime: 0 }
}

fn library() -> Library {
    Library {
        tracks: vec![
            track("/home/pat/Music/a.mp3", Kind::Audio, "Alpha", "Anirudh", "Kadhal", Some(200)),
            track("/home/pat/Music/b.mp3", Kind::Audio, "Beta", "Anirudh", "Kadhal", Some(180)),
            track("/home/pat/Music/c.flac", Kind::Audio, "Gamma", "Other", UNKNOWN_ALBUM, None),
            track("/home/pat/Videos/d.mp4", Kind::Video, "Delta film", "Director", "", Some(7200)),
        ],
        truncated: false,
    }
}

#[test]
fn a_track_shows_its_length_in_minutes_or_hours_and_nothing_when_unknown() {
    assert_eq!(track("p", Kind::Audio, "t", "", "", Some(75)).duration_text(), "1:15");
    assert_eq!(track("p", Kind::Audio, "t", "", "", Some(3725)).duration_text(), "1:02:05");
    assert_eq!(track("p", Kind::Audio, "t", "", "", None).duration_text(), "");
}

#[test]
fn a_track_matches_a_search_in_its_title_artist_album_or_path_ignoring_case() {
    let t = track("/home/pat/Music/x.mp3", Kind::Audio, "Kadhal Song", "Anirudh", "Film", None);
    assert!(t.matches("kadhal"));
    assert!(t.matches("ANIRUDH"));
    assert!(t.matches("music/x"));
    assert!(!t.matches("video"));
}

#[test]
fn the_library_filters_audio_and_video_apart_and_an_empty_search_keeps_all() {
    let lib = library();
    assert_eq!(lib.audio("").len(), 3);
    assert_eq!(lib.videos("").len(), 1);
    assert_eq!(lib.audio("gamma")[0].path, "/home/pat/Music/c.flac");
    assert!(lib.videos("alpha").is_empty());
}

#[test]
fn the_library_counts_tracks_per_artist_and_per_album() {
    let lib = library();
    assert_eq!(lib.artists(""), vec![("Anirudh".to_string(), 2), ("Other".to_string(), 1)]);
    let albums = lib.albums("");
    assert_eq!(albums.len(), 2);
    assert!(albums.contains(&("Anirudh".to_string(), "Kadhal".to_string(), 2)));
    assert_eq!(lib.by_artist("Anirudh").len(), 2);
    assert_eq!(lib.by_album("Anirudh", "Kadhal").len(), 2);
    assert!(lib.by_album("Anirudh", "Other").is_empty());
}

#[test]
fn the_library_finds_a_track_by_its_exact_path() {
    let lib = library();
    assert_eq!(lib.find("/home/pat/Music/b.mp3").map(|t| t.title.as_str()), Some("Beta"));
    assert!(lib.find("/home/pat/Music/zz.mp3").is_none());
}

#[test]
fn repeat_goes_off_all_one_and_back_to_off() {
    assert_eq!(Repeat::default(), Repeat::Off);
    assert_eq!(Repeat::Off.next(), Repeat::All);
    assert_eq!(Repeat::All.next(), Repeat::One);
    assert_eq!(Repeat::One.next(), Repeat::Off);
    assert_eq!((Repeat::Off.label(), Repeat::All.label(), Repeat::One.label()), ("off", "all", "one"));
    assert_eq!(serde_json::to_string(&Repeat::One).unwrap(), "\"one\"");
}

#[test]
fn a_playlist_name_is_trimmed_and_one_to_sixty_plain_characters() {
    assert_eq!(valid_playlist_name("  mix  "), Ok("mix".to_string()));
    assert!(valid_playlist_name("   ").is_err());
    assert!(valid_playlist_name(&"x".repeat(61)).is_err());
    assert_eq!(valid_playlist_name(&"x".repeat(60)).unwrap().len(), 60);
    assert!(valid_playlist_name("a\nb").is_err(), "a control character is refused");
}

/// F-SDK-9574 (test first): the default folders are the core's standard folders for music and video (Audio and Videos), the same names `default_folder_of` gives, in the persons home.
#[test]
fn the_default_folders_are_the_standard_folders_the_core_names_for_music_and_video() {
    use iyakki_approot::{default_folder_of, standard_folders_in_order, StandardUse};
    assert_eq!(default_folders("pat"), vec!["/home/pat/Audio".to_string(), "/home/pat/Videos".to_string()]);
    for (f, u) in default_folders("pat").iter().zip([StandardUse::MediaMusic, StandardUse::MediaVideo]) {
        assert_eq!(f, &format!("/home/pat/{}", default_folder_of(u)));
        assert!(standard_folders_in_order().contains(&f.rsplit('/').next().unwrap()), "{f} is a standard folder");
    }
}

#[test]
fn the_store_file_name_keeps_only_safe_characters_of_the_person() {
    let s = MediaStore::new(Path::new("/d"), "a/b c");
    assert_eq!(s.path, std::path::PathBuf::from("/d/media-abc.json"));
    assert_eq!(s.dir, std::path::PathBuf::from("/d/media-abc"));
    assert_eq!(s.user, "a/b c");
}

#[test]
fn the_m3u_lists_each_known_track_with_its_length_and_name_and_skips_broken_lines() {
    let lib = library();
    let items = vec!["/home/pat/Music/a.mp3".to_string(), "/x/unknown.mp3".to_string(), "bad\nline".to_string(), "/home/pat/Music/c.flac".to_string()];
    let text = m3u_text(&items, &lib);
    assert_eq!(text, "#EXTM3U\n#EXTINF:200,Anirudh - Alpha\n/home/pat/Music/a.mp3\n/x/unknown.mp3\n#EXTINF:-1,Other - Gamma\n/home/pat/Music/c.flac\n");
}

#[test]
fn an_m3u_entry_of_an_unknown_artist_shows_only_the_title() {
    let lib = Library { tracks: vec![track("/m/x.mp3", Kind::Audio, "Solo", UNKNOWN_ARTIST, "", Some(61))], truncated: false };
    assert_eq!(m3u_text(&["/m/x.mp3".to_string()], &lib), "#EXTM3U\n#EXTINF:61,Solo\n/m/x.mp3\n");
}

#[test]
fn a_shuffle_keeps_every_item_and_the_same_seed_gives_the_same_order() {
    let items: Vec<String> = (1..=8).map(|i| format!("t{i}")).collect();
    let a = shuffled(&items, 42);
    assert_eq!(a, shuffled(&items, 42), "the same seed gives the same order");
    let mut sorted = a.clone();
    sorted.sort();
    let mut original = items.clone();
    original.sort();
    assert_eq!(sorted, original);
    assert_ne!(a, items, "eight items do not stay in order for this seed");
}

#[test]
fn a_shuffle_of_nothing_or_one_item_is_that_item() {
    assert!(shuffled(&[], 9).is_empty());
    assert_eq!(shuffled(&["only".to_string()], 9), vec!["only".to_string()]);
}

#[test]
fn an_mp3_is_recognised_by_its_extension_in_any_case() {
    assert!(is_mp3("/m/Song.MP3"));
    assert!(!is_mp3("/m/Song.mp3.txt"));
    assert!(!is_mp3("/m/noext"));
}

#[test]
fn a_video_is_recognised_by_its_extension() {
    assert!(is_video_path("/m/clip.MP4"));
    assert!(is_video_path("/m/x.webm"));
    assert!(!is_video_path("/m/song.flac"));
    assert!(!is_video_path("/m/noext"));
}

#[test]
fn an_extension_gives_the_kind_of_media_it_is() {
    assert_eq!(ext_kind(Path::new("/m/a.OGG")), Some(Kind::Audio));
    assert_eq!(ext_kind(Path::new("/m/a.avi")), Some(Kind::Video));
    assert_eq!(ext_kind(Path::new("/m/a.txt")), None);
    assert_eq!(EXTENSIONS.len(), 10);
}

#[test]
fn a_sample_file_is_inside_the_sample_folder_and_never_through_a_parent_step() {
    let dir = Path::new("/usr/share/iyakki/samples");
    assert!(is_sample_in(dir, "/usr/share/iyakki/samples/a.mp3"));
    assert!(!is_sample_in(dir, "/usr/share/iyakki/samples/../secret.mp3"));
    assert!(!is_sample_in(dir, "/home/pat/x.mp3"));
}

#[test]
fn the_folders_to_scan_add_the_sample_folder_once_without_its_trailing_slash() {
    let own = vec!["/home/pat/Music".to_string()];
    assert_eq!(scan_folders(&own, Some(Path::new("/s/"))), vec!["/home/pat/Music".to_string(), "/s".to_string()]);
    assert_eq!(scan_folders(&own, None), own);
    let with_samples = vec!["/s".to_string()];
    assert_eq!(scan_folders(&with_samples, Some(Path::new("/s"))), with_samples, "not listed twice");
}

#[test]
fn a_year_is_the_first_four_digit_number_from_1900_to_2100_as_a_whole_word() {
    assert_eq!(year_of("2019-05-01"), Some(2019));
    assert_eq!(year_of("tagged 2001 release"), Some(2001));
    assert_eq!(year_of("1850"), None);
    assert_eq!(year_of("ab12345"), None, "digits inside a longer number are not a year");
}

#[test]
fn a_synchsafe_number_drops_the_top_bit_of_each_byte() {
    assert_eq!(syncsafe(&[0, 0, 2, 1]), 257);
    assert_eq!(syncsafe(&[0x7F, 0x7F, 0x7F, 0x7F]), 0x0FFF_FFFF);
}

#[test]
fn a_text_frame_reads_latin_utf16_and_utf8_and_stops_at_a_nul() {
    assert_eq!(id3_text(&[0, b'H', b'i', 0, b'x']), Some("Hi".to_string()));
    assert_eq!(id3_text(&[1, 0xFF, 0xFE, b'A', 0, b'B', 0]), Some("AB".to_string()));
    assert_eq!(id3_text(&[3, b'o', b'k']), Some("ok".to_string()));
    assert_eq!(id3_text(&[]), None);
    assert_eq!(id3_text(&[0]), None, "an empty text is no text");
}

#[test]
fn a_cleaned_text_drops_nul_and_space_at_both_ends() {
    assert_eq!(clean(" \0 hi \0 ".to_string()), Some("hi".to_string()));
    assert_eq!(clean("   ".to_string()), None);
}

#[test]
fn vorbis_comments_read_title_artist_album_genre_and_year_by_their_names() {
    let mut b = Vec::new();
    b.extend_from_slice(&6u32.to_le_bytes());
    b.extend_from_slice(b"iyakki");
    b.extend_from_slice(&4u32.to_le_bytes());
    for entry in ["TITLE=Song", "artist=Band", "GENRE=Kuthu", "date=2019-05-01"] {
        b.extend_from_slice(&(entry.len() as u32).to_le_bytes());
        b.extend_from_slice(entry.as_bytes());
    }
    let t = vorbis_comments(&b);
    assert_eq!(t.title.as_deref(), Some("Song"));
    assert_eq!(t.artist.as_deref(), Some("Band"));
    assert_eq!(t.album, None);
    assert_eq!(t.genre.as_deref(), Some("Kuthu"));
    assert_eq!(t.year, Some(2019));
}

#[test]
fn a_broken_vorbis_block_gives_what_it_can_and_no_error() {
    assert_eq!(vorbis_comments(&[1, 0]), Tags::default());
    let short = [0u8, 0, 0, 0, 1, 0, 0, 0, 50, 0, 0, 0, b'x'];
    assert_eq!(vorbis_comments(&short), Tags::default(), "an entry longer than the block is not read");
}

#[test]
fn little_and_big_endian_numbers_are_read_from_a_position() {
    assert_eq!(le32(&[1, 0, 0, 0], 0), Some(1));
    assert_eq!(le32(&[1, 2], 0), None);
    assert_eq!(be32(&[0, 0, 1, 0], 0), Some(256));
}

#[test]
fn mp4_boxes_are_split_by_their_size_and_a_child_is_found_by_its_name() {
    let mut b = Vec::new();
    b.extend_from_slice(&12u32.to_be_bytes());
    b.extend_from_slice(b"ftyp");
    b.extend_from_slice(&[1, 2, 3, 4]);
    b.extend_from_slice(&8u32.to_be_bytes());
    b.extend_from_slice(b"free");
    let boxes = mp4_boxes(&b);
    assert_eq!(boxes.len(), 2);
    assert_eq!(boxes[0], (*b"ftyp", &[1u8, 2, 3, 4][..]));
    assert_eq!(boxes[1].0, *b"free");
    assert_eq!(mp4_child(&b, b"ftyp"), Some(&[1u8, 2, 3, 4][..]));
    assert_eq!(mp4_child(&b, b"moov"), None);
}

#[test]
fn a_box_smaller_than_its_own_header_ends_the_list() {
    let b = [0u8, 0, 0, 4, b'b', b'a', b'd', b'!'];
    assert!(mp4_boxes(&b).is_empty());
}

#[test]
fn a_saved_media_state_round_trips_through_json_with_its_defaults() {
    let s = Saved::default();
    let text = serde_json::to_string(&s).unwrap();
    let back: Saved = serde_json::from_str(&text).unwrap();
    assert_eq!(serde_json::to_string(&back).unwrap(), text);
    assert!(back.folders.is_none(), "until the person changes it, the default folders apply");
    assert_eq!(back.repeat, Repeat::Off);
    assert!(!back.shuffle);
}

#[test]
fn a_playlist_and_a_playing_check_round_trip_through_json() {
    let p = Playlist { name: "mix".into(), items: vec!["/m/a.mp3".into()] };
    let back: Playlist = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
    assert_eq!(back, p);
    let c = Check::Playing { user: "pat".into(), label: "Alpha".into() };
    let back_c: Check = serde_json::from_str(&serde_json::to_string(&c).unwrap()).unwrap();
    assert_eq!(back_c, c);
    assert_eq!(Check::Idle, Check::Idle);
}
