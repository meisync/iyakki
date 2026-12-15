use super::*;

fn line(ts: i64, entry: &str, url: &str, src: Source, r: UseResult) -> UseLine {
    UseLine::new(ts, "alice", entry, url, "http_request", src, r)
}

#[test]
fn one_audit_line_per_substitution_with_no_value() {
    let l = line(1000, "github-token", "https://API.github.com/repos/x?access_token=SECRETVALUE&page=2", Source::Chat("c7".into()), UseResult::Status(200));
    assert_eq!(l.host, "api.github.com", "the host only: never the path or the query");
    let d = l.audit_detail();
    assert_eq!(d, "entry=github-token host=api.github.com tool=http_request chat=c7 result=200");
    assert!(!d.contains("SECRETVALUE") && !d.contains("repos") && !d.contains("page=2"));
    let f = line(1001, "k", "https://h.example.com/", Source::Flow("nightly".into()), UseResult::UnboundHost);
    assert_eq!(f.audit_detail(), "entry=k host=h.example.com tool=http_request flow=nightly result=refused: unbound host");
    assert_eq!(UseResult::Locked.text(), "refused: vault locked");
    assert_eq!(UseResult::FromPage.text(), "refused: token from a page");
    assert_eq!(UseResult::NotAllowed.text(), "refused: account may not reach this host");
    assert_eq!(UseResult::Failed.text(), "failed");
    // a url with no readable host is recorded as `?`, never as the raw text
    assert_eq!(line(1, "k", "https://good.com@evil.com/?k=VALUE", Source::Chat("c".into()), UseResult::Failed).host, "?");
}

#[test]
fn the_vault_page_lists_where_a_secret_was_used() {
    let log = UseLog::default();
    for i in 0..120 {
        log.record(line(i, "gh", "https://api.github.com/", Source::Chat("c1".into()), UseResult::Status(200)));
    }
    log.record(line(500, "other", "https://x.example.com/", Source::Flow("f".into()), UseResult::Status(204)));
    log.record(UseLine::new(501, "bob", "gh", "https://api.github.com/", "http_request", Source::Chat("c9".into()), UseResult::Status(200)));
    let u = log.uses("alice", "gh", 100);
    assert_eq!(u.len(), 100, "the last 100");
    assert_eq!(u[0].ts, 119, "newest first");
    assert!(u.iter().all(|l| l.entry == "gh" && l.user == "alice"), "another entry or person is never listed");
    assert_eq!(u[0].page_line(), "api.github.com, http_request, chat c1, 200");
    let f = log.uses("alice", "other", 10);
    assert_eq!(f[0].page_line(), "x.example.com, http_request, flow f, 204");
}

#[test]
fn counts_per_chat_and_per_day_and_a_burst_of_more_than_30_a_minute_is_flagged() {
    let log = UseLog::default();
    let mut burst = Vec::new();
    for i in 0..31 {
        burst.push(log.record(line(86_400 + i, "gh", "https://api.github.com/", Source::Chat("c1".into()), UseResult::Status(200))));
    }
    assert!(burst[..30].iter().all(|b| !b), "30 in a minute is fine");
    assert!(burst[30], "the 31st use inside one minute raises the flag");
    log.record(line(172_800, "gh", "https://api.github.com/", Source::Chat("c2".into()), UseResult::Status(200)));
    assert_eq!(log.count_in_chat("alice", "gh", "c1"), 31);
    assert_eq!(log.count_in_chat("alice", "gh", "c2"), 1);
    assert_eq!(log.count_on_day("alice", "gh", 86_400), 31);
    assert_eq!(log.count_on_day("alice", "gh", 172_800), 1);
    // spread over time is not a burst
    let slow = UseLog::default();
    assert!((0..60).all(|i| !slow.record(line(i * 10, "gh", "https://api.github.com/", Source::Chat("c".into()), UseResult::Status(200)))));
}

#[test]
fn a_use_line_is_saved_as_one_text_record_and_read_back_and_a_bad_record_is_refused() {
    let l = line(1234, "gh", "https://api.github.com/x?k=VALUE", Source::Flow("nightly".into()), UseResult::Status(200));
    let rec = l.to_record();
    assert!(!rec.contains('\n') && !rec.contains("VALUE") && !rec.contains("/x"), "{rec}");
    assert_eq!(UseLine::from_record(&rec), Some(l));
    for r in [UseResult::Typed, UseResult::Locked, UseResult::UnboundHost, UseResult::FromPage, UseResult::NotAllowed, UseResult::Failed, UseResult::Status(503)] {
        let l = line(5, "k", "https://h.example.com/", Source::Chat("run".into()), r);
        assert_eq!(UseLine::from_record(&l.to_record()), Some(l));
    }
    for bad in ["", "x", "1\talice\tgh", "notanumber\ta\tb\tc\td\tchat:x\t200", "1\ta\tb\tc\td\tweird:x\t200"] {
        assert_eq!(UseLine::from_record(bad), None, "{bad:?}");
    }
    // a tab or a line break inside a name cannot break the record
    let odd = line(9, "a\tb\nc", "https://h.example.com/", Source::Chat("c\t1".into()), UseResult::Failed);
    let back = UseLine::from_record(&odd.to_record()).unwrap();
    assert!(!back.entry.contains(['\t', '\n']) && !back.audit_detail().contains('\n'));
}
