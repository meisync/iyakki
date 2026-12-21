//! F-MOB-180 (written before the code; red, then green): the phone's side of the two browsers. It never waits: a read puts a call in the queue
//! once and says `Asking the computer...` until the answer; the last answer is kept per folder, file and page; a refusal is kept as the
//! computer's sentence; a write (Run) is checked against the device's scopes first and its outcome is told when it arrives. A fake computer
//! (the serving side of this crate over its memory ports) answers the queued lines in the tests.
use iyakki_mobile_apps::browse::{serve_browse, DirEntry, MemBrowse};
use iyakki_mobile_apps::features::{serve_features, MemFeatures};
use iyakki_mobile_apps::remote::{Link, Shared, ASKING};
use iyakki_mobile_apps::remote_browse::{RemoteBrowse, Seen};
use iyakki_mobile_apps::scope::{Scope, ScopeSet};

const MATRIX: &str = "| F-A-1 | One | P1 | partial | P1 | 100/50 | needed | `t::t` | note |\n| F-A-2 | Two | P1 | planned | P1 | 0/0 | none | — | n |\n";

struct Computer {
    files: MemBrowse,
    feats: MemFeatures,
    scopes: ScopeSet,
    asked: Vec<String>,
}

fn computer(scopes: ScopeSet) -> Computer {
    let mut files = MemBrowse::new();
    files.add_dir("shop", "", vec![DirEntry { name: "src".into(), dir: true, size: 0, mtime: 0 }, DirEntry { name: "a.md".into(), dir: false, size: 3, mtime: 0 }]);
    files.add_dir("shop", "src", vec![DirEntry { name: "main.rs".into(), dir: false, size: 5, mtime: 0 }]);
    files.add_file("shop", "a.md", "hey");
    files.add_file("shop", ".env", "SECRET");
    let mut feats = MemFeatures::new(MATRIX);
    feats.offer("F-A-1", "Open it");
    Computer { files, feats, scopes, asked: Vec::new() }
}

/// Carry the queued lines to the fake computer and the answers back; returns how many lines went.
fn pump(link: &Shared, c: &mut Computer) -> usize {
    let lines = link.borrow_mut().take_out();
    for l in &lines {
        c.asked.push(l.split('\t').next().unwrap().to_string());
        let ans = if l.contains(" browse.") { serve_browse(&mut c.files, c.scopes, l, &mut |_, _| {}) } else { serve_features(&mut c.feats, c.scopes, l, &mut |_, _| {}) };
        link.borrow_mut().put(&ans);
    }
    lines.len()
}

fn setup(scopes: ScopeSet) -> (Shared, RemoteBrowse, Computer) {
    let link = Link::shared(scopes);
    (link.clone(), RemoteBrowse::new(link), computer(scopes))
}

#[test]
fn a_folder_is_asked_once_says_asking_until_the_answer_and_is_kept_without_asking_again() {
    let (link, mut b, mut c) = setup(ScopeSet::phone_default());
    assert!(matches!(b.dir("shop", ""), Seen::Asking));
    assert!(matches!(b.dir("shop", ""), Seen::Asking));
    assert_eq!(link.borrow().waiting_names(), vec!["browse.dir"], "one call, not two");
    assert_eq!(pump(&link, &mut c), 1);
    let Seen::Said(l) = b.dir("shop", "") else { panic!("answered") };
    assert_eq!(l.entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), vec!["src", "a.md"]);
    assert_eq!(pump(&link, &mut c), 0, "a kept answer is not asked again");
    // another folder of the same workspace is its own question
    assert!(matches!(b.dir("shop", "src"), Seen::Asking));
    pump(&link, &mut c);
    assert!(matches!(b.dir("shop", "src"), Seen::Said(_)));
    // refresh asks again but keeps showing the last answer until the new one comes
    b.refresh_dir("shop", "");
    assert!(matches!(b.dir("shop", ""), Seen::Said(_)));
    assert_eq!(link.borrow().waiting_names(), vec!["browse.dir"]);
}

#[test]
fn a_refusal_of_the_computer_is_kept_as_its_sentence_and_is_not_asked_again() {
    let (link, mut b, mut c) = setup(ScopeSet::phone_default());
    assert!(matches!(b.file("shop", ".env"), Seen::Asking));
    pump(&link, &mut c);
    match b.file("shop", ".env") {
        Seen::No(s) => assert!(s.contains("secret") && !s.contains("SECRET"), "{s}"),
        _ => panic!("refused"),
    }
    assert_eq!(pump(&link, &mut c), 0);
    assert!(matches!(b.file("shop", "a.md"), Seen::Asking));
    pump(&link, &mut c);
    let Seen::Said(p) = b.file("shop", "a.md") else { panic!("answered") };
    assert_eq!(p.text, "hey");
}

#[test]
fn without_the_read_scope_the_phone_says_so_at_once_and_asks_nothing() {
    let (link, mut b, _) = setup(ScopeSet::none());
    for seen in [matches!(b.dir("shop", ""), Seen::No(_)), matches!(b.file("shop", "a.md"), Seen::No(_)), matches!(b.runs("shop"), Seen::No(_)), matches!(b.page("", "", "", 0), Seen::No(_)), matches!(b.row("F-A-1"), Seen::No(_))] {
        assert!(seen);
    }
    assert!(link.borrow_mut().take_out().is_empty());
}

#[test]
fn a_page_of_features_and_a_row_are_kept_per_question() {
    let (link, mut b, mut c) = setup(ScopeSet::phone_default());
    assert!(matches!(b.page("partial", "", "", 0), Seen::Asking));
    assert!(matches!(b.page("", "", "", 0), Seen::Asking));
    assert_eq!(link.borrow().waiting_names().len(), 2, "two different questions");
    pump(&link, &mut c);
    let Seen::Said(p) = b.page("partial", "", "", 0) else { panic!("answered") };
    assert_eq!((p.total, p.rows[0].id.as_str()), (1, "F-A-1"));
    let Seen::Said(all) = b.page("", "", "", 0) else { panic!("answered") };
    assert_eq!(all.total, 2);
    assert!(matches!(b.row("F-A-1"), Seen::Asking));
    pump(&link, &mut c);
    let Seen::Said(r) = b.row("F-A-1") else { panic!("answered") };
    assert_eq!((r.id.as_str(), r.action.as_str()), ("F-A-1", "Open it"));
    assert!(matches!(b.row("F-NOPE-1"), Seen::Asking));
    pump(&link, &mut c);
    assert!(matches!(b.row("F-NOPE-1"), Seen::No(_)));
}

#[test]
fn run_needs_the_control_scope_on_the_phone_first_and_its_outcome_comes_back_in_the_computers_words() {
    let (link, mut b, mut c) = setup(ScopeSet::phone_default());
    let e = b.act("F-A-1").unwrap_err();
    assert_eq!(e, Scope::WorkControl.lacking());
    assert!(link.borrow_mut().take_out().is_empty(), "nothing is sent");
    let ctl = ScopeSet::phone_default().with(Scope::WorkControl);
    let (link, mut b, mut c2) = setup(ctl);
    assert_eq!(b.act("F-A-1").unwrap(), iyakki_mobile_apps::remote::SENT);
    pump(&link, &mut c2);
    assert_eq!(link.borrow_mut().take_said(), vec!["Done.".to_string()]);
    assert_eq!(c2.feats.acted, vec!["F-A-1".to_string()]);
    // a row with no offered call: the computer's refusal is the sentence
    b.act("F-A-2").unwrap();
    pump(&link, &mut c2);
    assert!(link.borrow_mut().take_said()[0].contains("no call"));
    let _ = &mut c;
}

#[test]
fn a_dropped_connection_forgets_what_waited_so_it_can_be_asked_again_and_the_cache_is_bounded() {
    let (link, mut b, mut c) = setup(ScopeSet::phone_default());
    assert!(matches!(b.dir("shop", ""), Seen::Asking));
    link.borrow_mut().dropped();
    assert!(matches!(b.dir("shop", ""), Seen::Asking));
    assert_eq!(link.borrow_mut().take_out().len(), 1, "asked again after the drop");
    for i in 0..40 {
        let _ = b.dir("shop", &format!("d{i}"));
    }
    pump(&link, &mut c);
    assert!(b.cached() <= 32, "{}", b.cached());
    assert_eq!(ASKING, "Asking the computer...");
}
