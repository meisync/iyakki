//! The media catalog's pure parts: kinds, sorts, the type and language vocabulary, the words and stems the index uses,
//! the item sentence, the natural-phrase query parser, the chips, and the in-memory index's checks. Nothing here reads a
//! file or the clock; the scanning and saving paths are left to their own tests.

use super::*;
use std::collections::BTreeSet;

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| s.to_string()).collect()
}

fn item(title: &str) -> Item {
    Item { id: "id-1".into(), path: format!("/home/pat/Music/{title}.mp3"), title: title.into(), ..Default::default() }
}

#[test]
fn kind_parse_accepts_plurals_and_synonyms_in_any_case() {
    assert_eq!(ItemKind::parse("Songs"), Some(ItemKind::Song));
    assert_eq!(ItemKind::parse("  MUSIC "), Some(ItemKind::Song));
    assert_eq!(ItemKind::parse("movies"), Some(ItemKind::Video));
    assert_eq!(ItemKind::parse("Pics"), Some(ItemKind::Image));
    assert_eq!(ItemKind::parse("podcasts"), Some(ItemKind::Podcast));
}

#[test]
fn kind_parse_rejects_unknown_and_empty_words() {
    assert_eq!(ItemKind::parse("spreadsheet"), None);
    assert_eq!(ItemKind::parse(""), None);
    assert_eq!(ItemKind::parse("   "), None);
}

#[test]
fn kind_names_and_only_song_and_podcast_are_audio() {
    assert_eq!(ItemKind::Song.name(), "song");
    assert_eq!(ItemKind::Video.name(), "video");
    assert_eq!(ItemKind::Image.name(), "image");
    assert_eq!(ItemKind::Podcast.name(), "podcast");
    assert!(ItemKind::Song.is_audio() && ItemKind::Podcast.is_audio());
    assert!(!ItemKind::Video.is_audio() && !ItemKind::Image.is_audio());
}

#[test]
fn defaults_are_song_relevance_and_a_fifty_row_limit() {
    assert_eq!(ItemKind::default(), ItemKind::Song);
    assert_eq!(Sort::default(), Sort::Relevance);
    let q = Query::default();
    assert_eq!((q.text.as_str(), q.limit, q.min_rating, q.explain), ("", 50, 0, false));
    assert!(q.kind.is_none() && q.types.is_empty() && q.langs.is_empty() && q.artist.is_none());
}

#[test]
fn sort_cycles_through_four_orders_and_back_to_relevance() {
    assert_eq!(Sort::Relevance.next(), Sort::Latest);
    assert_eq!(Sort::Latest.next(), Sort::TopRated);
    assert_eq!(Sort::TopRated.next(), Sort::MostPlayed);
    assert_eq!(Sort::MostPlayed.next(), Sort::Relevance);
}

#[test]
fn sort_labels_are_the_words_shown_on_the_chip() {
    assert_eq!(Sort::Relevance.label(), "best match");
    assert_eq!(Sort::Latest.label(), "latest");
    assert_eq!(Sort::TopRated.label(), "top rated");
    assert_eq!(Sort::MostPlayed.label(), "most played");
}

#[test]
fn canonical_type_joins_spaced_and_hyphenated_words() {
    assert_eq!(canonical_type("Kutthu"), Some("kuthu"));
    assert_eq!(canonical_type("lo-fi"), Some("lofi"));
    assert_eq!(canonical_type("hip hop"), Some("hip-hop"));
    assert_eq!(canonical_type("beats"), Some("beats"));
}

#[test]
fn canonical_type_reads_tamil_script_and_refuses_language_names() {
    assert_eq!(canonical_type("குத்து"), Some("kuthu"));
    assert_eq!(canonical_type("Tamil"), None, "a language is not a type");
    assert_eq!(canonical_type("kuthu songs"), None, "two words that are not one type");
}

#[test]
fn canonical_type_drops_a_plural_s_for_a_single_word() {
    assert_eq!(canonical_type("Horrors"), Some("horror"));
    assert_eq!(canonical_type("Docus"), None, "docus is not a synonym");
}

#[test]
fn known_types_lists_the_canonical_names_in_table_order() {
    let k = known_types();
    assert_eq!(k.first(), Some(&"kuthu"));
    assert!(k.contains(&"sci-fi") && k.contains(&"lofi"));
    assert_eq!(k.len(), TYPES.len());
}

#[test]
fn words_split_on_punctuation_and_lowercase_everything() {
    assert_eq!(words("Hello, World! 2026"), vec!["hello", "world", "2026"]);
    assert_eq!(words("  "), Vec::<String>::new());
    assert_eq!(words("a-b"), vec!["a", "b"]);
}

#[test]
fn stem_drops_one_plural_s_except_after_s_and_u() {
    assert_eq!(stem("cats"), "cat");
    assert_eq!(stem("bass"), "bass");
    assert_eq!(stem("bonus"), "bonus");
    assert_eq!(stem("abc"), "abc", "three letters or fewer are left alone");
}

#[test]
fn terms_drop_one_letter_ascii_words_and_stem_the_rest() {
    assert_eq!(terms("Songs a b cats"), vec!["song", "cat"]);
}

#[test]
fn script_language_follows_the_first_non_latin_letter() {
    assert_eq!(script_language("தமிழ் படம்"), Some("tamil"));
    assert_eq!(script_language("ハロー"), Some("japanese"));
    assert_eq!(script_language("가족"), Some("korean"));
    assert_eq!(script_language("Hello"), None);
}

#[test]
fn types_in_finds_single_words_joined_neighbours_and_languages() {
    let mut types = BTreeSet::new();
    let mut langs = BTreeSet::new();
    types_in("Hip Hop Tamil", &mut types, &mut langs);
    assert_eq!(types, set(&["hip-hop"]));
    assert_eq!(langs, set(&["tamil"]));
}

#[test]
fn classify_fills_types_and_languages_from_genre_and_title() {
    let mut it = Item { kind: ItemKind::Song, genre: "Tamil".into(), title: "Kadhal Melody".into(), ..Default::default() };
    classify(&mut it);
    assert_eq!(it.types, set(&["melody"]));
    assert_eq!(it.langs, set(&["tamil"]));
    assert_eq!(it.kind, ItemKind::Song);
}

#[test]
fn classify_turns_a_song_with_podcast_in_its_genre_into_a_podcast() {
    let mut it = Item { kind: ItemKind::Song, genre: "Podcast".into(), title: "Episode 4".into(), ..Default::default() };
    classify(&mut it);
    assert_eq!(it.kind, ItemKind::Podcast);
}

#[test]
fn year_of_unix_is_the_calendar_year_of_the_utc_day() {
    assert_eq!(year_of_unix(0), 1970);
    assert_eq!(year_of_unix(-1), 1969, "the second before the epoch is 1969");
    assert_eq!(year_of_unix(1_798_761_599), 2026, "2026-12-31 23:59:59 UTC");
    assert_eq!(year_of_unix(1_798_761_600), 2027, "2027-01-01 00:00:00 UTC");
}

#[test]
fn item_id_is_a_stable_sixteen_digit_hex_hash_of_the_path() {
    let a = item_id("/home/pat/Music/a.mp3");
    assert_eq!(a.len(), 16);
    assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(a, item_id("/home/pat/Music/a.mp3"));
    assert_ne!(a, item_id("/home/pat/Music/b.mp3"));
}

#[test]
fn duration_text_uses_minutes_and_hours_and_is_blank_when_unknown() {
    let at = |s: u32| Item { seconds: s, ..Default::default() }.duration_text();
    assert_eq!(at(0), "");
    assert_eq!(at(75), "1:15");
    assert_eq!(at(3725), "1:02:05");
}

#[test]
fn stars_text_fills_up_to_five_and_is_blank_for_zero() {
    assert_eq!(stars_text(0), "");
    assert_eq!(stars_text(3), "★★★☆☆");
    assert_eq!(stars_text(9), "★★★★★", "ratings above five are shown as five");
    assert_eq!(Item { rating: 2, ..Default::default() }.stars(), "★★☆☆☆");
}

#[test]
fn effective_types_prefer_the_persons_choice_over_the_automatic_ones() {
    let mut it = Item { types: set(&["melody"]), ..Default::default() };
    assert_eq!(it.effective_types(), &set(&["melody"]));
    it.type_override = Some(set(&["romantic"]));
    assert_eq!(it.effective_types(), &set(&["romantic"]));
}

#[test]
fn describe_builds_the_sentence_the_vector_is_made_from() {
    let it = Item { artist: "Anirudh".into(), types: set(&["melody"]), ..item("Kadhal") };
    assert_eq!(it.describe(), "Kadhal by Anirudh, melody, mood soft slow melodious romantic smooth soothing, song");
}

#[test]
fn describe_leaves_out_the_unknown_artist_and_album_placeholders() {
    let it = Item { artist: crate::media::UNKNOWN_ARTIST.into(), album: crate::media::UNKNOWN_ALBUM.into(), ..item("Clip") };
    assert_eq!(it.describe(), "Clip, song");
}

#[test]
fn sniff_image_recognises_jpeg_png_gif_and_webp_headers_only() {
    assert!(sniff_image(&[0xFF, 0xD8, 0xFF, 0xE0]));
    assert!(sniff_image(b"\x89PNG\r\n\x1a\n"));
    assert!(sniff_image(b"GIF89a"));
    assert!(sniff_image(b"RIFF\0\0\0\0WEBPVP8 "));
    assert!(!sniff_image(b"RIFF\0\0\0\0WAVEfmt "), "a WAV file is not a picture");
    assert!(!sniff_image(&[0xFF, 0xD8]), "too short to be a JPEG");
    assert!(!sniff_image(&[]));
}

#[test]
fn query_reads_type_artist_and_rating_from_a_phrase() {
    let q = Query::parse("melody songs by anirudh above 4 stars");
    assert_eq!(q.types, vec!["melody"]);
    assert_eq!(q.artist.as_deref(), Some("anirudh"));
    assert_eq!(q.min_rating, 4);
    assert!(q.kind.is_none(), "songs is the default kind and adds no restriction");
    assert_eq!(q.text, "");
    assert_eq!(q.chips(), vec!["type: melody", "4+ stars", "artist: anirudh"]);
}

#[test]
fn query_reads_latest_language_and_type_words() {
    let q = Query::parse("latest tamil beats");
    assert_eq!(q.sort, Sort::Latest);
    assert_eq!(q.langs, vec!["tamil"]);
    assert_eq!(q.types, vec!["beats"]);
    assert_eq!(q.text, "");
}

#[test]
fn query_reads_each_star_phrase() {
    assert_eq!(Query::parse("at least 2 stars").min_rating, 2);
    assert_eq!(Query::parse("more than 3 stars").min_rating, 3);
    assert_eq!(Query::parse("4 stars and up").min_rating, 4);
    assert_eq!(Query::parse("rated 5").min_rating, 5);
    assert_eq!(Query::parse("rated 9").min_rating, 0, "a number above five is not a rating");
}

#[test]
fn query_reads_a_single_year_and_before_or_after_bounds() {
    let one = Query::parse("kuthu 2019");
    assert_eq!((one.year_from, one.year_to), (Some(2019), Some(2019)));
    assert_eq!(one.chips(), vec!["type: kuthu", "year: 2019"]);
    let before = Query::parse("videos before 2010");
    assert_eq!(before.kind, Some(ItemKind::Video));
    assert_eq!(before.year_to, Some(2010));
    assert_eq!(before.year_from, None);
}

#[test]
fn query_reads_sort_hints_and_drops_the_words_they_use() {
    let top = Query::parse("top rated horror videos");
    assert_eq!(top.sort, Sort::TopRated);
    assert_eq!(top.types, vec!["horror"]);
    assert_eq!(top.kind, Some(ItemKind::Video));
    assert_eq!(Query::parse("most played").sort, Sort::MostPlayed);
    assert_eq!(Query::parse("recently added").sort, Sort::Latest);
    assert!(top.chips().contains(&"sort: top rated".to_string()));
}

#[test]
fn query_keeps_unrecognised_words_as_the_search_text() {
    let q = Query::parse("podcasts about cricket");
    assert_eq!(q.kind, Some(ItemKind::Podcast));
    assert_eq!(q.text, "about cricket");
}

#[test]
fn query_drops_filler_words_and_leaves_the_filters() {
    let q = Query::parse("play some tamil music");
    assert_eq!(q.langs, vec!["tamil"]);
    assert_eq!(q.text, "");
    assert!(q.has_filters());
}

#[test]
fn query_with_no_words_has_no_filters_or_chips() {
    let q = Query::parse("");
    assert!(!q.has_filters());
    assert!(q.chips().is_empty());
    assert_eq!(q.limit, 50);
}

#[test]
fn chips_show_a_year_range_as_from_and_until() {
    let q = Query::parse("after 2010 before 2015");
    assert_eq!(q.chips(), vec!["from 2010", "until 2015"]);
}

#[test]
fn in_memory_index_refuses_bad_ratings_types_and_unknown_ids() {
    let mut ix = MediaIndex::in_memory(None);
    assert!(ix.is_empty() && ix.len() == 0);
    assert_eq!(ix.rate("x", 6), Err("a rating is 0 to 5 stars".to_string()));
    assert_eq!(ix.rate("x", 3), Err("no item with the id x".to_string()));
    let long = "a".repeat(41);
    assert_eq!(ix.set_types("x", &[long]), Err("a type is up to 40 characters".to_string()));
    assert_eq!(ix.set_types("x", &["kutthu".to_string()]), Err("no item with the id x".to_string()));
}

#[test]
fn in_memory_index_has_no_hits_or_items_until_a_file_is_added() {
    let ix = MediaIndex::in_memory(None);
    assert!(ix.search(&Query::parse("melody songs")).is_empty());
    assert!(ix.get("x").is_none());
    assert!(ix.type_counts().is_empty());
}
