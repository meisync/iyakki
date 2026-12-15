use super::*;

fn refused(s: &str) -> FilesError {
    FilesError::Refused(s.to_string())
}

fn names(port: &mut MemFiles, dir: &str) -> Vec<String> {
    port.list(dir).expect("a folder that is there").entries.into_iter().map(|e| e.name).collect()
}

#[test]
fn a_put_file_makes_its_folders_and_the_listing_shows_size_and_kind() {
    let mut f = MemFiles::new();
    f.put("docs/notes.txt", "hi");
    let home = f.list("").expect("home");
    assert_eq!(home.entries, vec![EntryInfo { name: "docs".into(), is_dir: true, size: 0 }]);
    assert!(!home.truncated);
    assert_eq!(f.list("docs").expect("docs").entries, vec![EntryInfo { name: "notes.txt".into(), is_dir: false, size: 2 }]);
    assert_eq!(f.list("docs").expect("docs").dir, "docs");
}

#[test]
fn folders_come_first_then_names_in_case_blind_order() {
    let mut f = MemFiles::new();
    f.put("b.txt", "1");
    f.put("A.txt", "1");
    f.put("zdir/x", "1");
    f.put("Adir/y", "1");
    assert_eq!(names(&mut f, ""), ["Adir", "zdir", "A.txt", "b.txt"]);
}

#[test]
fn a_missing_folder_or_a_file_used_as_a_folder_is_refused() {
    let mut f = MemFiles::new();
    f.put("a.txt", "x");
    assert_eq!(f.list("nowhere"), Err(refused("that is not there")));
    assert_eq!(f.list("a.txt"), Err(refused("that is not there")));
}

#[test]
fn a_port_that_is_off_says_unavailable_for_every_call() {
    let mut f = MemFiles::unavailable();
    f.put("a.txt", "x");
    assert_eq!(f.list(""), Err(FilesError::Unavailable));
    assert_eq!(f.read_text("a.txt", 100), Err(FilesError::Unavailable));
    assert_eq!(f.change(&Change::Trash { path: "a.txt".into() }), Err(FilesError::Unavailable));
}

#[test]
fn reading_a_text_file_returns_its_text() {
    let mut f = MemFiles::new();
    f.put("docs/todo.txt", "buy milk");
    assert_eq!(f.read_text("docs/todo.txt", 1024), Ok("buy milk".to_string()));
    assert_eq!(f.text_of("docs/todo.txt").as_deref(), Some("buy milk"));
}

#[test]
fn a_file_over_the_size_limit_is_refused_with_the_limit_in_kilobytes() {
    let mut f = MemFiles::new();
    f.put("big.txt", &"x".repeat(2000));
    assert_eq!(f.read_text("big.txt", 1024), Err(refused("that file is over 1 KB, which is as much as can be shown")));
    // exactly the limit is still readable
    assert_eq!(f.read_text("big.txt", 2000).map(|t| t.len()), Ok(2000));
}

#[test]
fn a_change_asks_a_question_with_a_plain_summary_and_a_call_id() {
    let mut f = MemFiles::new();
    f.put("docs/a.txt", "x");
    let ask = f.change(&Change::MakeDir { dir: String::new(), name: "Photos".into() }).expect("a question");
    assert_eq!(ask, Ask { call: "f1".into(), summary: "Make the folder `Photos` in your home folder".into() });
    let ask = f.change(&Change::MakeDir { dir: "docs".into(), name: "x".into() }).expect("a question");
    assert_eq!(ask.summary, "Make the folder `x` in `docs`");
    assert_eq!(ask.call, "f2");
}

#[test]
fn a_change_with_a_slash_dot_or_empty_name_is_refused() {
    let mut f = MemFiles::new();
    let bad = [
        Change::MakeDir { dir: String::new(), name: "a/b".into() },
        Change::MakeDir { dir: String::new(), name: ".hidden".into() },
        Change::MakeDir { dir: String::new(), name: String::new() },
        Change::Rename { path: "a".into(), new_name: "x\u{7}".into() },
        Change::Trash { path: String::new() },
        Change::Trash { path: "../x".into() },
    ];
    for c in bad {
        assert_eq!(f.change(&c), Err(refused("that change is not allowed")), "{c:?}");
    }
}

#[test]
fn four_changes_may_wait_for_an_answer_and_the_fifth_is_refused() {
    let mut f = MemFiles::new();
    for i in 0..4 {
        assert!(f.change(&Change::Trash { path: format!("f{i}") }).is_ok());
    }
    assert_eq!(f.change(&Change::Trash { path: "fifth".into() }), Err(refused("4 changes are already waiting for your answer")));
}

#[test]
fn a_yes_trashes_the_file_and_says_so() {
    let mut f = MemFiles::new();
    f.put("docs/a.txt", "x");
    let ask = f.change(&Change::Trash { path: "docs/a.txt".into() }).expect("ask");
    assert_eq!(f.decide(&ask.call, true), Ok("Moved `a.txt` to the trash.".to_string()));
    assert_eq!(f.text_of("docs/a.txt"), None);
    assert_eq!(f.trashed, vec!["docs/a.txt".to_string()]);
}

#[test]
fn a_no_changes_nothing_and_the_question_is_gone() {
    let mut f = MemFiles::new();
    f.put("a.txt", "x");
    let ask = f.change(&Change::Trash { path: "a.txt".into() }).expect("ask");
    assert_eq!(f.decide(&ask.call, false), Ok("Not changed: you said no.".to_string()));
    assert_eq!(f.text_of("a.txt").as_deref(), Some("x"));
    assert_eq!(f.decide(&ask.call, true), Err(refused("there is no such question waiting")));
}

#[test]
fn a_yes_to_make_a_folder_creates_it_and_a_second_one_is_refused() {
    let mut f = MemFiles::new();
    let ask = f.change(&Change::MakeDir { dir: String::new(), name: "Photos".into() }).expect("ask");
    assert_eq!(f.decide(&ask.call, true), Ok("Made the folder `Photos`.".to_string()));
    assert_eq!(names(&mut f, ""), ["Photos"]);
    let again = f.change(&Change::MakeDir { dir: String::new(), name: "Photos".into() }).expect("ask");
    assert_eq!(f.decide(&again.call, true), Err(refused("that cannot be made there")));
}

#[test]
fn renaming_a_folder_moves_everything_inside_it() {
    let mut f = MemFiles::new();
    f.put("d/x.txt", "1");
    f.put("d/sub/y.txt", "22");
    let ask = f.change(&Change::Rename { path: "d".into(), new_name: "e".into() }).expect("ask");
    assert_eq!(f.decide(&ask.call, true), Ok("Renamed to `e`.".to_string()));
    assert_eq!(f.text_of("e/x.txt").as_deref(), Some("1"));
    assert_eq!(f.text_of("e/sub/y.txt").as_deref(), Some("22"));
    assert_eq!(f.text_of("d/x.txt"), None);
    assert_eq!(names(&mut f, ""), ["e"]);
}

#[test]
fn renaming_onto_an_existing_name_or_a_missing_file_is_refused() {
    let mut f = MemFiles::new();
    f.put("a.txt", "1");
    f.put("b.txt", "2");
    let clash = f.change(&Change::Rename { path: "a.txt".into(), new_name: "b.txt".into() }).expect("ask");
    assert_eq!(f.decide(&clash.call, true), Err(refused("that cannot be renamed")));
    let gone = f.change(&Change::Rename { path: "zzz.txt".into(), new_name: "q.txt".into() }).expect("ask");
    assert_eq!(f.decide(&gone.call, true), Err(refused("that cannot be renamed")));
}

#[test]
fn a_yes_to_save_writes_the_text_into_an_existing_folder() {
    let mut f = MemFiles::new();
    f.put("docs/old.txt", "x");
    let ask = f.change(&Change::Save { path: "docs/new.txt".into(), text: "hi".into() }).expect("ask");
    assert_eq!(f.decide(&ask.call, true), Ok("Saved `new.txt`.".to_string()));
    assert_eq!(f.text_of("docs/new.txt").as_deref(), Some("hi"));
}

#[test]
fn saving_into_a_missing_folder_or_over_a_folder_is_refused() {
    let mut f = MemFiles::new();
    f.put("d/x", "1");
    let no_dir = f.change(&Change::Save { path: "nope/a.txt".into(), text: "hi".into() }).expect("ask");
    assert_eq!(f.decide(&no_dir.call, true), Err(refused("that is not a place a file can be saved")));
    let over_folder = f.change(&Change::Save { path: "d".into(), text: "hi".into() }).expect("ask");
    assert_eq!(f.decide(&over_folder.call, true), Err(refused("that is not a place a file can be saved")));
}

