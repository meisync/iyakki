use super::*;
use crate::blocker::ResType;
use std::collections::HashMap;
use std::sync::Mutex;

const LIST_A: &str = "||ads.example.com^\n##.ad\n";

#[derive(Default)]
struct FakeSrc {
    pages: Mutex<HashMap<String, Vec<u8>>>,
}

impl FakeSrc {
    fn with(pages: &[(&str, &str)]) -> FakeSrc {
        let s = FakeSrc::default();
        for (u, t) in pages {
            s.pages.lock().unwrap().insert(u.to_string(), t.as_bytes().to_vec());
        }
        s
    }
}

impl ListSource for FakeSrc {
    fn get(&self, url: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
        match self.pages.lock().unwrap().get(url) {
            Some(b) if b.len() > max_bytes => Err("the list is larger than the limit".into()),
            Some(b) => Ok(b.clone()),
            None => Err("the server answered 404".into()),
        }
    }
}

/// A folder unique to this test (the name is the test's own, plus this process id).
fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("iw-lists-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn blocks(store: &ListStore, host: &str) -> bool {
    store.compile().is_blocked(&format!("https://{host}/x"), "https://news.org/", ResType::Script)
}

#[test]
fn the_known_lists_have_addresses_licences_and_distinct_safe_ids() {
    assert_eq!(KNOWN.len(), 3);
    let ids: Vec<&str> = KNOWN.iter().map(|k| k.id).collect();
    assert_eq!(ids, ["easylist", "easyprivacy", "ublock-filters"]);
    for k in KNOWN {
        assert!(k.url.starts_with("https://"), "{}", k.url);
        assert!(!k.licence.is_empty() && !k.what.is_empty());
        assert!(safe_id(k.id));
    }
}

#[test]
fn limits_are_the_documented_ones() {
    assert_eq!(MAX_LIST_BYTES, 24 << 20);
    assert_eq!(MAX_LISTS, 12);
    assert_eq!(REFRESH_AFTER, 604_800);
}

#[test]
fn sha256_of_the_empty_text_and_of_abc_are_the_standard_digests() {
    assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
}

#[test]
fn sha256_output_is_64_lower_case_hex_digits_at_the_padding_boundaries() {
    for n in [55usize, 56, 63, 64, 65] {
        let h = sha256_hex(&vec![b'z'; n]);
        assert_eq!(h.len(), 64, "{n} bytes");
        assert!(h.bytes().all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)));
    }
    assert_ne!(sha256_hex(&[0u8; 55]), sha256_hex(&[0u8; 56]));
}

#[test]
fn short_hash_is_fnv_1a_of_the_name() {
    assert_eq!(short_hash(""), 2_166_136_261);
    assert_eq!(short_hash("a"), 0xe40c_292c);
    assert_ne!(short_hash("a"), short_hash("b"));
}

#[test]
fn list_names_must_be_short_plain_words() {
    assert!(safe_id("easylist"));
    assert!(safe_id("custom-1_b"));
    assert!(!safe_id(""));
    assert!(!safe_id("../etc"));
    assert!(!safe_id("has space"));
    assert!(!safe_id(&"a".repeat(41)));
    assert!(safe_id(&"a".repeat(40)));
}

#[test]
fn a_store_that_was_never_written_lists_nothing() {
    let store = ListStore::open(scratch("never"));
    assert!(store.list().is_empty());
    assert!(!store.compile().is_blocked("https://ads.example.com/x", "https://a.org/", ResType::Script));
}

#[test]
fn putting_a_list_records_its_hash_size_rule_count_and_time() {
    let dir = scratch("put");
    let store = ListStore::open(&dir);
    let m = store.put("mine", "Mine", "https://lists.example/mine.txt", "CC0", LIST_A.as_bytes(), 42).unwrap();
    assert_eq!(m.hash, sha256_hex(LIST_A.as_bytes()));
    assert_eq!((m.bytes, m.rules, m.updated, m.enabled), (LIST_A.len() as u64, 2, 42, true));
    assert_eq!(store.list(), vec![m]);
    assert!(dir.join("mine.txt").exists());
    assert!(blocks(&store, "ads.example.com"));
}

#[test]
fn names_have_control_characters_removed_and_are_cut_at_80() {
    let store = ListStore::open(scratch("names"));
    let long = "x".repeat(100);
    let m = store.put("n1", "bad\tname\n", "", "lic", LIST_A.as_bytes(), 1).unwrap();
    assert_eq!(m.name, "badname");
    let m2 = store.put("n2", &long, "", "lic", LIST_A.as_bytes(), 1).unwrap();
    assert_eq!(m2.name.len(), 80);
}

#[test]
fn an_unsafe_list_name_is_refused_before_anything_is_written() {
    let store = ListStore::open(scratch("badid"));
    assert_eq!(store.put("../up", "x", "", "x", LIST_A.as_bytes(), 1).unwrap_err(), "bad list name");
    assert_eq!(store.put("", "x", "", "x", LIST_A.as_bytes(), 1).unwrap_err(), "bad list name");
    assert!(store.list().is_empty());
}

#[test]
fn a_text_with_no_readable_rule_is_not_a_filter_list() {
    let store = ListStore::open(scratch("notlist"));
    let e = store.put("x", "x", "", "x", b"hello world\n", 1).unwrap_err();
    assert_eq!(e, "this does not look like a filter list: no rule could be read");
    assert!(store.list().is_empty());
}

#[test]
fn a_list_over_24_mb_is_refused() {
    let store = ListStore::open(scratch("huge"));
    let big = vec![b'|'; MAX_LIST_BYTES + 1];
    assert_eq!(store.put("big", "big", "", "x", &big, 1).unwrap_err(), "the list is larger than 24 MB");
}

#[test]
fn putting_the_same_name_again_replaces_the_list_and_keeps_it_switched_off() {
    let store = ListStore::open(scratch("replace"));
    store.put("r", "R", "", "x", LIST_A.as_bytes(), 1).unwrap();
    assert!(store.set_enabled("r", false));
    let m = store.put("r", "R", "", "x", b"||other.example^\n", 9).unwrap();
    assert_eq!(store.list().len(), 1);
    assert_eq!((m.enabled, m.updated), (false, 9));
    assert!(!blocks(&store, "other.example"), "switched off lists are not compiled");
}

#[test]
fn at_most_twelve_lists_are_kept() {
    let store = ListStore::open(scratch("max"));
    for i in 0..MAX_LISTS {
        store.put(&format!("l{i}"), "n", "", "x", format!("||h{i}.example^\n").as_bytes(), 1).unwrap();
    }
    assert_eq!(store.put("extra", "n", "", "x", b"||z.example^\n", 1).unwrap_err(), "at most 12 lists");
    assert_eq!(store.list().len(), 12);
}

#[test]
fn a_known_list_is_downloaded_under_its_own_name() {
    let store = ListStore::open(scratch("known"));
    let k = KNOWN[0];
    let src = FakeSrc::with(&[(k.url, LIST_A)]);
    let m = store.add_known(&k, &src, 500).unwrap();
    assert_eq!((m.id.as_str(), m.url.as_str(), m.licence.as_str()), ("easylist", k.url, k.licence));
    assert!(blocks(&store, "ads.example.com"));
}

#[test]
fn a_known_list_that_cannot_be_fetched_leaves_nothing_behind() {
    let store = ListStore::open(scratch("known404"));
    let src = FakeSrc::default();
    assert_eq!(store.add_known(&KNOWN[0], &src, 1).unwrap_err(), "the server answered 404");
    assert!(store.list().is_empty());
}

#[test]
fn a_list_added_by_address_gets_a_custom_id_and_the_host_as_its_name() {
    let store = ListStore::open(scratch("url"));
    let url = "https://lists.example/custom.txt";
    let src = FakeSrc::with(&[(url, LIST_A)]);
    let m = store.add_url(url, &src, 7).unwrap();
    assert!(m.id.starts_with("custom-1-"), "{}", m.id);
    assert_eq!(m.id.len(), "custom-1-".len() + 8);
    assert_eq!((m.name.as_str(), m.licence.as_str()), ("lists.example", "unknown: see the list's own site"));
    // the same address again replaces the same list
    let again = store.add_url(url, &src, 8).unwrap();
    assert_eq!(again.id, m.id);
    assert_eq!(store.list().len(), 1);
}

#[test]
fn an_address_that_is_not_a_web_address_is_refused() {
    let store = ListStore::open(scratch("badurl"));
    let src = FakeSrc::default();
    assert_eq!(store.add_url("", &src, 1).unwrap_err(), "that is not a web address");
}

#[test]
fn a_file_the_person_picked_is_stored_under_a_hash_of_its_name() {
    let dir = scratch("file");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("my-list.txt");
    std::fs::write(&path, LIST_A).unwrap();
    let store = ListStore::open(dir.join("store"));
    let m = store.add_file(&path, 3).unwrap();
    assert_eq!(m.id, format!("file-{:08x}", short_hash("my-list.txt")));
    assert_eq!((m.name.as_str(), m.url.as_str(), m.licence.as_str()), ("my-list.txt", "", "unknown: a file you chose"));
    assert!(blocks(&store, "ads.example.com"));
}

#[test]
fn a_file_that_is_missing_says_it_cannot_be_read() {
    let store = ListStore::open(scratch("nofile"));
    let e = store.add_file(&scratch("nofile").join("absent.txt"), 1).unwrap_err();
    assert!(e.starts_with("cannot read the file: "), "{e}");
}

#[test]
fn a_list_from_a_file_cannot_be_refreshed() {
    let dir = scratch("refile");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("f.txt");
    std::fs::write(&path, LIST_A).unwrap();
    let store = ListStore::open(dir.join("store"));
    let m = store.add_file(&path, 1).unwrap();
    assert_eq!(store.refresh(&m.id, &FakeSrc::default(), 2).unwrap_err(), "this list came from a file: add the file again to update it");
}

#[test]
fn refreshing_an_unknown_list_says_so() {
    let store = ListStore::open(scratch("unknownid"));
    assert_eq!(store.refresh("nope", &FakeSrc::default(), 1).unwrap_err(), "no such list");
}

#[test]
fn the_weekly_check_refreshes_only_old_lists_with_an_address() {
    let store = ListStore::open(scratch("due"));
    let k = KNOWN[0];
    let fresh_url = "https://lists.example/fresh.txt";
    let src = FakeSrc::with(&[(k.url, "||old.example^\n"), (fresh_url, "||fresh.example^\n")]);
    let now = REFRESH_AFTER + 100;
    store.add_known(&k, &src, 0).unwrap();
    store.add_url(fresh_url, &src, now).unwrap();
    let due = store.refresh_due(&src, now);
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].0, "easylist");
    assert_eq!(due[0].1.as_ref().unwrap().updated, now);
    assert!(blocks(&store, "old.example"));
}

#[test]
fn a_failed_weekly_refresh_keeps_the_old_text() {
    let store = ListStore::open(scratch("keepold"));
    let k = KNOWN[0];
    let src = FakeSrc::with(&[(k.url, LIST_A)]);
    store.add_known(&k, &src, 0).unwrap();
    let broken = FakeSrc::default();
    let due = store.refresh_due(&broken, REFRESH_AFTER);
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].1.as_ref().unwrap_err(), "the server answered 404");
    assert!(blocks(&store, "ads.example.com"), "the old list still works");
    assert_eq!(store.list()[0].updated, 0);
}

#[test]
fn switching_a_list_off_and_on_changes_what_is_compiled() {
    let store = ListStore::open(scratch("switch"));
    store.put("s", "S", "", "x", LIST_A.as_bytes(), 1).unwrap();
    assert!(blocks(&store, "ads.example.com"));
    assert!(store.set_enabled("s", false));
    assert!(!blocks(&store, "ads.example.com"));
    assert!(store.set_enabled("s", true));
    assert!(blocks(&store, "ads.example.com"));
    assert!(!store.set_enabled("missing", true), "an unknown list is reported");
}

#[test]
fn removing_a_list_deletes_its_text_and_its_line() {
    let dir = scratch("remove");
    let store = ListStore::open(&dir);
    store.put("gone", "G", "", "x", LIST_A.as_bytes(), 1).unwrap();
    assert!(store.remove("gone"));
    assert!(store.list().is_empty());
    assert!(!store.text_path("gone").exists());
    assert!(!store.remove("gone"), "removing twice reports nothing removed");
    assert!(!store.remove("../escape"));
}

#[test]
fn a_list_whose_text_is_missing_is_left_out_of_the_compiled_blocker() {
    let dir = scratch("missingtext");
    let store = ListStore::open(&dir);
    store.put("t", "T", "", "x", LIST_A.as_bytes(), 1).unwrap();
    std::fs::remove_file(store.text_path("t")).unwrap();
    assert_eq!(store.list().len(), 1, "the line stays");
    assert!(!blocks(&store, "ads.example.com"), "fails open");
}

#[test]
fn two_enabled_lists_are_both_compiled() {
    let store = ListStore::open(scratch("two"));
    store.put("one", "1", "", "x", b"||first.example^\n", 1).unwrap();
    store.put("two", "2", "", "x", b"||second.example^\n", 1).unwrap();
    assert!(blocks(&store, "first.example"));
    assert!(blocks(&store, "second.example"));
}

#[test]
fn a_meta_line_with_the_wrong_number_of_fields_is_skipped() {
    let dir = scratch("badmeta");
    std::fs::create_dir_all(&dir).unwrap();
    let text = "a1\tName\thttps://x/y\tGPL\thash\t5\t10\t3\t1\nshort\tline\n\u{0}bad id!\tN\tu\tl\th\t1\t1\t1\t1\n";
    std::fs::write(dir.join("lists.meta"), text).unwrap();
    let store = ListStore::open(&dir);
    let all = store.list();
    assert_eq!(all.len(), 1);
    assert_eq!(
        all[0],
        ListMeta { id: "a1".into(), name: "Name".into(), url: "https://x/y".into(), licence: "GPL".into(), hash: "hash".into(), updated: 5, bytes: 10, rules: 3, enabled: true }
    );
}

#[test]
fn a_meta_line_with_a_number_that_does_not_parse_is_skipped_and_zero_means_off() {
    let dir = scratch("badnum");
    std::fs::create_dir_all(&dir).unwrap();
    let text = "a1\tN\tu\tl\th\tnot-a-time\t1\t1\t1\t1\nb2\tN\tu\tl\th\t5\t1\t1\t0\n";
    std::fs::write(dir.join("lists.meta"), text).unwrap();
    let all = ListStore::open(&dir).list();
    assert_eq!(all.len(), 1);
    assert_eq!((all[0].id.as_str(), all[0].enabled), ("b2", false));
}

#[test]
fn a_damaged_meta_file_is_an_empty_list_never_an_error() {
    let dir = scratch("garbage");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("lists.meta"), [0xFFu8, 0xFE, 0x00, 0x12]).unwrap();
    assert!(ListStore::open(&dir).list().is_empty());
}

#[test]
fn an_exception_in_a_later_list_overrides_a_block_in_an_earlier_one() {
    // the block is in the first list and the exception in the second: the exception wins
    let store = ListStore::open(scratch("order"));
    store.put("a", "a", "", "x", b"||ads.example^\n", 1).unwrap();
    store.put("b", "b", "", "x", b"@@||ads.example^\n", 1).unwrap();
    assert!(!blocks(&store, "ads.example"));
}
