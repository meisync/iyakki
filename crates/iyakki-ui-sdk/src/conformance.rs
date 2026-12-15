//! The conformance harness (owner plan "test to beta", lever 2, 2026-12-03): ONE body of test per port that states the port's CONTRACT (what a person sees),
//! run against the in-memory fake here AND against the real implementation where that lives (the agent's `AppRootFiles`, the shell's `AppStorage` and
//! `CoreInboxPort`, over a temporary folder and the test services). A fake is only worth its Test number when it does what the real thing does; this is how that is shown.
//!
//! WHAT: a function per port, generic over the trait (`files_contract`, `storage_contract`, `inbox_tasks_contract`); each takes the port and, where the port
//! needs a starting state the trait cannot make, a seeding closure the caller writes for its own backend. Each asserts the contract and panics with a message
//! that names the step, so a red run says which promise broke and on which backend.
//! HOW to add a port: write `<port>_contract(p: &mut dyn Port, ...)` here, run it against the `Mem*` in the tests at the bottom, and add the real run in the
//! crate that owns the real port (two lines: build the port, call the contract). The calendar contract lives in `iyakki-app-calendar::conformance` (the calendar types
//! are that crate's).
//! WHY here: the SDK has no file, socket or device access (layer rule), so the contracts are plain data in and out; the real backends are the callers' job.
//! HOW to remove: delete this file, its `mod` line in `lib.rs` and the `conformance` feature (the dev-dependency lines of the crates that run the real side).

use crate::files::{Change, FilesError, FilesPort};
use crate::inbox::{InboxPort, Priority, Status, TaskPatch};
use crate::ports::{PortError, StoragePort, MAX_KEY, MAX_VALUE, STORAGE_LIMIT};

/// An error is a sentence for the person, not a debug dump: it has words, and none of the shapes a `{:?}` leaves.
pub fn assert_sentence(what: &str, s: &str) {
    let t = s.trim();
    assert!(t.len() >= 4 && t.contains(' ') || t.len() >= 8, "{what}: the refusal must be words a person can read, got {s:?}");
    for bad in ["Err(", "Refused(", "panicked", "::", "{:?}"] {
        assert!(!t.contains(bad), "{what}: the refusal looks like a debug dump ({bad}): {s:?}");
    }
}

fn refused(what: &str, r: Result<impl std::fmt::Debug, FilesError>) {
    match r {
        Err(FilesError::Refused(s)) => assert_sentence(what, &s),
        other => panic!("{what}: expected a refusal in words, got {other:?}"),
    }
}

fn names(p: &mut dyn FilesPort, dir: &str) -> Vec<String> {
    p.list(dir).unwrap_or_else(|e| panic!("list {dir:?}: {e:?}")).entries.into_iter().map(|e| e.name).collect()
}

/// Ask for a change and answer it: the sentence the port says it did, or its refusal.
fn ask_yes(p: &mut dyn FilesPort, c: &Change) -> Result<String, FilesError> {
    let ask = p.change(c)?;
    p.decide(&ask.call, true)
}

/// THE FILES PORT. `base` is the folder the test works in (`""` for a port whose root is the home; a standard folder for an app root); `seed(port, path, text)` puts a file
/// there from outside the port's contract (the caller's own way: the fake's `put`, a write to the temporary folder). Promises: a listing is folders first then names without regard to
/// case, hidden names are not shown; a file reads back what was written; a refusal is words; nothing changes until the person says yes; no changes nothing; an answer
/// is used once; a refused change changes nothing; a rename never replaces a file; a folder with files in it is never half removed.
pub fn files_contract<P: FilesPort>(p: &mut P, base: &str, seed: &mut dyn FnMut(&mut P, &str, &str)) {
    let at = |n: &str| if base.is_empty() { n.to_string() } else { format!("{base}/{n}") };
    seed(p, &at("a.txt"), "hello");
    seed(p, &at("Bee.txt"), "bee");
    seed(p, &at("sub/inner.txt"), "in");
    seed(p, &at(".hidden"), "x");

    // a listing: folders first, then the files by name without regard to case; no hidden name; a file's size
    let l = p.list(base).expect("list the working folder");
    let got: Vec<(&str, bool)> = l.entries.iter().map(|e| (e.name.as_str(), e.is_dir)).collect();
    assert_eq!(got, [("sub", true), ("a.txt", false), ("Bee.txt", false)], "listing: folders first, names without regard to case, nothing hidden");
    assert_eq!(l.entries.iter().find(|e| e.name == "a.txt").map(|e| e.size), Some(5), "listing: a file's size is its bytes");
    assert!(!l.truncated, "listing: three names are not too many");
    refused("list a folder that is not there", p.list(&at("nowhere")));
    refused("list above the root", p.list(&at("../")));
    refused("list a path with ..", p.list(&at("sub/../../x")));

    // reading
    assert_eq!(p.read_text(&at("a.txt"), 100).unwrap(), "hello", "read: a file reads back");
    assert_eq!(p.read_text(&at("sub/inner.txt"), 100).unwrap(), "in", "read: a file in a folder");
    refused("read over the size limit", p.read_text(&at("a.txt"), 3));
    refused("read a folder as a file", p.read_text(&at("sub"), 100));
    refused("read what is not there", p.read_text(&at("none.txt"), 100));
    refused("read with ..", p.read_text(&at("../a.txt"), 100));
    refused("read a hidden name", p.read_text(&at(".hidden"), 100));

    // a change asks first and writes nothing until yes; no writes nothing; an answer is used once
    let save = Change::Save { path: at("n.txt"), text: "new text".into() };
    let ask = p.change(&save).expect("a plain save is asked");
    assert!(!ask.call.is_empty(), "ask: the question has an id");
    assert!(ask.summary.contains("n.txt"), "ask: the question says which file: {:?}", ask.summary);
    assert!(p.read_text(&at("n.txt"), 100).is_err(), "ask: nothing is written before the answer");
    let said = p.decide(&ask.call, false).expect("a no is an answer");
    assert!(!said.is_empty(), "no: the port says nothing was changed");
    assert!(p.read_text(&at("n.txt"), 100).is_err(), "no: nothing is written after a no");
    assert!(p.decide(&ask.call, true).is_err(), "no: the answer is used once, a later yes does nothing");
    assert!(p.read_text(&at("n.txt"), 100).is_err(), "no: still nothing after the late yes");
    refused("an answer to a question nobody asked", p.decide("never-asked", true));
    let said = ask_yes(p, &save).expect("yes saves");
    assert!(!said.is_empty(), "yes: the port says what it did");
    assert_eq!(p.read_text(&at("n.txt"), 100).unwrap(), "new text", "yes: the file reads back");
    assert!(names(p, base).contains(&"n.txt".to_string()), "yes: the listing shows the new file");
    // overwrite is asked too, and a no keeps the old text
    let over = p.change(&Change::Save { path: at("a.txt"), text: "other".into() }).unwrap();
    p.decide(&over.call, false).unwrap();
    assert_eq!(p.read_text(&at("a.txt"), 100).unwrap(), "hello", "overwrite: a no keeps the old text");
    ask_yes(p, &Change::Save { path: at("a.txt"), text: "other".into() }).unwrap();
    assert_eq!(p.read_text(&at("a.txt"), 100).unwrap(), "other", "overwrite: a yes replaces it");
    ask_yes(p, &Change::Save { path: at("a.txt"), text: "hello".into() }).unwrap();

    // a folder, a rename
    ask_yes(p, &Change::MakeDir { dir: base.into(), name: "trips".into() }).expect("make a folder");
    assert!(p.list(&at("trips")).unwrap().entries.is_empty(), "folder: made empty");
    ask_yes(p, &Change::Rename { path: at("n.txt"), new_name: "m.txt".into() }).expect("rename");
    assert_eq!(p.read_text(&at("m.txt"), 100).unwrap(), "new text", "rename: the text moved with the name");
    assert!(p.read_text(&at("n.txt"), 100).is_err(), "rename: the old name is gone");
    // a rename onto a name that is there never replaces it: refused when asked or when answered, and both files stay
    let clash = p.change(&Change::Rename { path: at("m.txt"), new_name: "Bee.txt".into() }).and_then(|a| p.decide(&a.call, true));
    refused("rename onto a name that is there", clash);
    assert_eq!((p.read_text(&at("m.txt"), 100).unwrap(), p.read_text(&at("Bee.txt"), 100).unwrap()), ("new text".to_string(), "bee".to_string()), "rename: both files stay");

    // a refused change changes nothing (and a hidden name or a way out is refused when asked, or at the latest when answered)
    let before = names(p, base);
    for bad in ["../evil.txt", "sub/../../evil.txt", ".sneaky"] {
        let r = p.change(&Change::Save { path: at(bad), text: "x".into() }).and_then(|a| p.decide(&a.call, true));
        refused(&format!("save to {bad:?}"), r);
    }
    refused("make a folder with a slash in its name", p.change(&Change::MakeDir { dir: base.into(), name: "a/b".into() }));
    refused("rename to a name with ..", p.change(&Change::Rename { path: at("m.txt"), new_name: "../c".into() }).and_then(|a| p.decide(&a.call, true)));
    assert_eq!(names(p, base), before, "refused: the folder is as it was");
    assert!(p.read_text(&at("../evil.txt"), 100).is_err(), "refused: nothing was written outside");

    // delete: a file goes; a folder with a file in it is either refused whole (the file stays) or removed whole, never half
    ask_yes(p, &Change::Trash { path: at("m.txt") }).expect("delete a file");
    assert!(p.read_text(&at("m.txt"), 100).is_err() && !names(p, base).contains(&"m.txt".to_string()), "delete: the file is gone from the listing");
    match ask_yes(p, &Change::Trash { path: at("sub") }) {
        Ok(_) => assert!(!names(p, base).contains(&"sub".to_string()), "delete: a folder that was removed is not listed"),
        Err(e) => {
            assert_sentence("delete a folder with a file in it", &e.sentence());
            assert_eq!(p.read_text(&at("sub/inner.txt"), 100).unwrap(), "in", "delete: a refused folder keeps its file");
        }
    }
    refused("delete what is not there", ask_yes(p, &Change::Trash { path: at("none.txt") }));
}

/// THE STORAGE PORT (an app's small kept text). Promises: a fresh store is empty; a value reads back, an overwrite replaces; removing a key forgets it (and removing
/// one that is not there is not an error); a bad key is refused and stores nothing; a value that is too big is refused and the old value is kept; the whole store has a limit and a
/// refused write over it changes nothing; freeing space lets the write in.
pub fn storage_contract(p: &mut dyn StoragePort) {
    assert!(p.keys().is_empty() && p.get("a").is_none(), "a fresh store is empty");
    p.set("a", "one").unwrap();
    p.set("b", "").unwrap();
    p.set("ünï", "snow ☃").unwrap();
    assert_eq!((p.get("a"), p.get("b"), p.get("ünï")), (Some("one".into()), Some(String::new()), Some("snow ☃".into())), "values read back, also empty and non-ASCII");
    let mut keys = p.keys();
    keys.sort();
    assert_eq!(keys, ["a", "b", "ünï"], "each key is listed once");
    p.set("a", "two").unwrap();
    assert_eq!((p.get("a"), p.keys().len()), (Some("two".into()), 3), "an overwrite replaces, it does not add");
    p.remove("a").unwrap();
    assert_eq!(p.get("a"), None, "a removed key is forgotten");
    assert!(p.remove("a").is_ok() && p.remove("never-there").is_ok(), "removing a key that is not there is not an error");

    // refusals change nothing
    let before = p.keys().len();
    assert_eq!(p.set("", "x"), Err(PortError::BadKey), "an empty key is refused");
    assert_eq!(p.set("tab\there", "x"), Err(PortError::BadKey), "a key with a control character is refused");
    assert_eq!(p.set(&"k".repeat(MAX_KEY + 1), "x"), Err(PortError::BadKey), "a key that is too long is refused");
    assert!(p.set(&"k".repeat(MAX_KEY), "x").is_ok(), "a key of the longest size is taken");
    p.remove(&"k".repeat(MAX_KEY)).unwrap();
    p.set("keep", "old").unwrap();
    assert!(p.set("keep", &"v".repeat(MAX_VALUE + 1)).is_err(), "a value that is too long is refused");
    assert_eq!(p.get("keep"), Some("old".into()), "a refused write keeps the old value");
    assert_eq!(p.keys().len(), before + 1, "a refused write adds no key");

    // the whole store has a limit; a write over it is refused and changes nothing; freeing space lets it in
    let chunk = "x".repeat(MAX_VALUE - 1000);
    let mut put = 0;
    while STORAGE_LIMIT.saturating_sub(put * (MAX_VALUE - 1000)) > 2 * MAX_VALUE {
        p.set(&format!("fill{put}"), &chunk).unwrap();
        put += 1;
    }
    let full = loop {
        let k = format!("fill{put}");
        match p.set(&k, &chunk) {
            Ok(()) => put += 1,
            Err(e) => break (k, e),
        }
        assert!(put < 20, "the store never says it is full");
    };
    assert_eq!(full.1, PortError::TooBig, "over the limit the answer is TooBig");
    assert_eq!(p.get(&full.0), None, "a refused write over the limit stores nothing");
    assert_eq!(p.get("keep"), Some("old".into()), "a refused write over the limit loses nothing");
    assert_eq!(p.get("fill0"), Some(chunk.clone()), "the earlier values are whole");
    p.remove("fill0").unwrap();
    assert!(p.set(&full.0, &chunk).is_ok(), "after space is freed the write goes in");
}

/// THE INBOX PORT, the tasks half (notes, approvals and secrets need a story the caller sets up). Promises: a task is added with the title the person typed (trimmed),
/// its priority, its due date, pending; a blank title is refused in words and adds nothing; the list is the soonest due first, those with no date last; an update changes
/// only what the patch names, a date can be cleared; a refused update changes nothing; a task moves through its states; a task that is not there is refused in words; a
/// delete removes that one task only.
pub fn inbox_tasks_contract(p: &mut dyn InboxPort) {
    assert!(p.tasks().is_empty(), "a fresh inbox has no task");
    let t1 = p.add_task("  Pay the rent ", "before the first", Some(2_000_000_000), Priority::High).expect("add a task");
    assert_eq!((t1.title.as_str(), t1.notes.as_str(), t1.due, t1.priority, t1.status), ("Pay the rent", "before the first", Some(2_000_000_000), Priority::High, Status::Pending), "add: the task is as typed, trimmed, pending");
    assert!(!t1.id.is_empty(), "add: a task has an id");
    let e = p.add_task("   ", "", None, Priority::Normal).expect_err("a blank title");
    assert_sentence("add a task with a blank title", &e);
    assert_eq!(p.tasks().len(), 1, "a refused add adds nothing");
    let t2 = p.add_task("Call Mum", "", Some(1_900_000_000), Priority::Normal).unwrap();
    let t3 = p.add_task("Read a book", "", None, Priority::Low).unwrap();
    assert_ne!((&t1.id, &t2.id), (&t2.id, &t3.id), "ids are not repeated");
    let order: Vec<String> = p.tasks().into_iter().map(|t| t.title).collect();
    assert_eq!(order, ["Call Mum", "Pay the rent", "Read a book"], "the list is soonest due first, no date last");

    // an update changes what the patch names and nothing else; a date can be cleared
    let u = p.update_task(&t1.id, TaskPatch { notes: Some("by Friday".into()), priority: Some(Priority::Low), ..TaskPatch::default() }).expect("update");
    assert_eq!((u.title.as_str(), u.notes.as_str(), u.priority, u.due), ("Pay the rent", "by Friday", Priority::Low, Some(2_000_000_000)), "update: only the named fields change");
    let u = p.update_task(&t1.id, TaskPatch { due: Some(None), title: Some("Pay rent".into()), ..TaskPatch::default() }).unwrap();
    assert_eq!((u.title.as_str(), u.due), ("Pay rent", None), "update: a title changes and a date clears");
    let e = p.update_task(&t1.id, TaskPatch { title: Some("  ".into()), ..TaskPatch::default() }).expect_err("a blank title on update");
    assert_sentence("update to a blank title", &e);
    assert_eq!(p.tasks().iter().find(|t| t.id == t1.id).map(|t| t.title.clone()), Some("Pay rent".into()), "a refused update changes nothing");

    // moving
    assert_eq!(p.move_task(&t2.id, Status::Doing).unwrap().status, Status::Doing, "move: to doing");
    assert_eq!(p.move_task(&t2.id, Status::Done).unwrap().status, Status::Done, "move: to done");
    assert_eq!(p.tasks().iter().find(|t| t.id == t2.id).map(|t| t.status), Some(Status::Done), "move: the list shows the new state");

    // a task that is not there is refused in words, and changes nothing
    let n = p.tasks().len();
    assert_sentence("update a task that is not there", &p.update_task("no-such", TaskPatch::default()).expect_err("unknown id"));
    assert_sentence("move a task that is not there", &p.move_task("no-such", Status::Done).expect_err("unknown id"));
    assert_sentence("delete a task that is not there", &p.delete_task("no-such").expect_err("unknown id"));
    assert_eq!(p.tasks().len(), n, "refused: nothing changed");

    // delete removes that task and no other
    p.delete_task(&t3.id).expect("delete");
    let left: Vec<String> = p.tasks().into_iter().map(|t| t.id).collect();
    assert_eq!(left.len(), 2, "delete: one task fewer");
    assert!(!left.contains(&t3.id) && left.contains(&t1.id) && left.contains(&t2.id), "delete: that one only");
}

/// THE INBOX PORT, the notes and approvals half. `seed(port, kind, title, source, age_seconds)` puts a note there from outside the port (the fake's `add_note_at`, a write to
/// the real inbox store); the contract names the notes by their titles, because a real store makes its own ids. Promises: notes are listed newest first as they were raised, unread and
/// unflagged; reading, flagging and snoozing change that note only; "mark all read" says how many it changed; "clear read" drops the read ones and keeps the flagged;
/// a delete removes that note only; a note that is not there is refused in words and changes nothing; a source has a level (shown unless the person chose otherwise) that is kept;
/// an answer to a question nobody asked is refused in words, and a secret a person types is never part of an error (so never a note).
pub fn inbox_notes_contract<P: InboxPort>(p: &mut P, seed: &mut dyn FnMut(&mut P, crate::inbox::Kind, &str, &str, i64)) {
    use crate::inbox::{Kind, Level};
    assert!(p.notes().is_empty(), "a fresh inbox has no note");
    seed(p, Kind::Warning, "Disk almost full", "system", 300);
    seed(p, Kind::Reminder, "Stand-up soon", "calendar", 200);
    seed(p, Kind::Info, "Download finished", "browser", 100);
    let find = |p: &mut P, t: &str| p.notes().into_iter().find(|n| n.title == t).unwrap_or_else(|| panic!("the note {t:?} is listed"));
    let titles: Vec<String> = p.notes().into_iter().map(|n| n.title).collect();
    assert_eq!(titles, ["Download finished", "Stand-up soon", "Disk almost full"], "the notes are listed newest first");
    let disk = find(p, "Disk almost full");
    assert!(!disk.id.is_empty() && !disk.read && !disk.flagged, "a new note has an id and is unread and not flagged");
    assert_eq!((disk.kind, disk.source.as_str()), (Kind::Warning, "system"), "a note keeps its kind and its source");

    // reading and flagging change that note only
    p.mark_read(&disk.id, true).expect("mark read");
    p.flag(&disk.id, true).expect("flag");
    let (d, s) = (find(p, "Disk almost full"), find(p, "Stand-up soon"));
    assert!(d.read && d.flagged && !s.read && !s.flagged, "read and flag change that note only");
    p.mark_read(&disk.id, false).expect("mark unread");
    assert!(!find(p, "Disk almost full").read, "a note can be marked unread again");
    let later = p.now() + 3600;
    p.snooze(&s.id, later).expect("snooze");
    assert_eq!(find(p, "Stand-up soon").snoozed_until, later, "a snooze is kept until its time");

    // a note that is not there is refused in words and changes nothing
    let n = p.notes().len();
    assert_sentence("read a note that is not there", &p.mark_read("no-such", true).expect_err("unknown note"));
    assert_sentence("flag a note that is not there", &p.flag("no-such", true).expect_err("unknown note"));
    assert_sentence("snooze a note that is not there", &p.snooze("no-such", later).expect_err("unknown note"));
    assert_sentence("delete a note that is not there", &p.delete("no-such").expect_err("unknown note"));
    assert_eq!(p.notes().len(), n, "refused: nothing changed");

    // mark all read says how many it changed; clear read keeps the flagged
    assert_eq!(p.mark_all_read().expect("mark all read"), 3, "mark all read: the three unread ones");
    assert_eq!(p.mark_all_read().expect("again"), 0, "mark all read: nothing left to change");
    assert_eq!(p.clear_read().expect("clear read"), 2, "clear read: the two that are read and not flagged");
    let left: Vec<String> = p.notes().into_iter().map(|n| n.title).collect();
    assert_eq!(left, ["Disk almost full"], "clear read keeps a flagged note");
    let f = find(p, "Disk almost full");
    assert!(f.read && f.flagged, "the kept note is still read and flagged");
    p.delete(&f.id).expect("delete");
    assert!(p.notes().is_empty(), "delete: the note is gone");
    assert_sentence("delete a note twice", &p.delete(&f.id).expect_err("deleted already"));

    // levels: shown unless the person chose otherwise, and the choice is kept for that source only
    assert_eq!(p.level("browser"), Level::Show, "a source is shown by default");
    p.set_level("browser", Level::Quiet).expect("set a level");
    assert_eq!((p.level("browser"), p.level("system")), (Level::Quiet, Level::Show), "a level is kept for that source only");
    p.set_level("browser", Level::Show).expect("set it back");
    assert_eq!(p.level("browser"), Level::Show, "a level can be set back");

    // approvals and secrets: nothing waits on a fresh inbox; an answer to nobody's question is refused in words and never echoes a secret
    assert!(p.approvals().is_empty(), "no tool call waits on a fresh inbox");
    assert_sentence("decide a question nobody asked", &p.decide("no-run", "no-call", true).expect_err("not waiting"));
    assert!(p.secret_requests().is_empty(), "no secret is asked for on a fresh inbox");
    let secret = "Sup3r-Secret-Value-9!";
    let e = p.answer_secret("no-such", "svc.token", secret).expect_err("not waiting");
    assert_sentence("answer a secret nobody asked for", &e);
    assert!(!e.contains(secret), "a refusal never repeats the secret: {e:?}");
    assert_sentence("cancel a secret nobody asked for", &p.cancel_secret("no-such").expect_err("not waiting"));
    assert!(p.notes().iter().all(|n| !n.title.contains(secret) && !n.body.contains(secret)), "a secret is never put in a note");
}

/// THE CHAT DESK PORT, the conversations half (the list of earlier chats, opening one, folder and tags, delete, the names of new conversations). `seed(port, id, started,
/// prompt, answer)` records a finished conversation from outside the port (the fake's `add_run_at`, a save in the real run store). Promises: a fresh desk lists none; the
/// list is newest first with the first words; one conversation opens as `you: ...` then what the assistant said; one that is not there is refused in words; a folder
/// and tags are kept for that conversation only and can be cleared; a delete removes that one only and for good; a new conversation gets a name of its own each time.
pub fn chat_desk_contract<P: crate::chatdesk::ChatDeskPort>(p: &mut P, seed: &mut dyn FnMut(&mut P, &str, u64, &str, &str)) {
    use crate::chatdesk::DeskError;
    fn sentence<T: std::fmt::Debug>(what: &str, r: Result<T, DeskError>) {
        match r {
            Err(DeskError::Refused(s)) | Err(DeskError::Unavailable(s)) => assert_sentence(what, &s),
            other => panic!("{what}: expected a refusal in words, got {other:?}"),
        }
    }
    assert_ne!(p.conversation(1), p.conversation(2), "each new conversation has a name of its own");
    assert!(p.runs().expect("list a fresh desk").is_empty(), "a fresh desk lists no earlier conversation");
    seed(p, "aaaaaaaaaaaa", 1_900_000_100, "tidy my notes", "Done, your notes are tidy.");
    seed(p, "bbbbbbbbbbbb", 1_900_000_200, "plan the week", "Here is a plan.");
    let rows = p.runs().expect("list");
    let got: Vec<(&str, &str)> = rows.iter().map(|r| (r.id.as_str(), r.prompt.as_str())).collect();
    assert_eq!(got, [("bbbbbbbbbbbb", "plan the week"), ("aaaaaaaaaaaa", "tidy my notes")], "the earlier conversations are newest first with their first words");
    assert!(rows.iter().all(|r| r.folder.is_empty() && r.tags.is_empty()), "a conversation starts with no folder and no tags");
    assert_eq!(rows[1].started, 1_900_000_100, "a row says when the conversation began");

    // opening one
    let lines = p.open_run("aaaaaaaaaaaa").expect("open");
    assert_eq!(lines.first().map(String::as_str), Some("you: tidy my notes"), "a conversation opens with what the person said");
    assert!(lines.iter().any(|l| l.contains("your notes are tidy")), "and then what the assistant said: {lines:?}");
    sentence("open a conversation that is not there", p.open_run("zzzzzzzzzzzz"));

    // a folder and tags, for that conversation only; cleared again
    p.set_labels("aaaaaaaaaaaa", "Work", &["home".to_string(), "later".to_string()]).expect("set labels");
    let rows = p.runs().unwrap();
    let a = rows.iter().find(|r| r.id == "aaaaaaaaaaaa").expect("listed");
    let b = rows.iter().find(|r| r.id == "bbbbbbbbbbbb").expect("listed");
    assert_eq!((a.folder.as_str(), a.tags.clone()), ("Work", vec!["home".to_string(), "later".to_string()]), "the folder and the tags are kept");
    assert!(b.folder.is_empty() && b.tags.is_empty(), "the other conversation is untouched");
    sentence("label a conversation that is not there", p.set_labels("zzzzzzzzzzzz", "Work", &[]));
    p.set_labels("aaaaaaaaaaaa", "", &[]).expect("clear labels");
    let a = p.runs().unwrap().into_iter().find(|r| r.id == "aaaaaaaaaaaa").unwrap();
    assert!(a.folder.is_empty() && a.tags.is_empty(), "labels can be cleared");

    // delete: that one only, for good
    sentence("delete a conversation that is not there", p.delete_run("zzzzzzzzzzzz"));
    assert_eq!(p.runs().unwrap().len(), 2, "a refused delete changes nothing");
    p.delete_run("bbbbbbbbbbbb").expect("delete");
    let left: Vec<String> = p.runs().unwrap().into_iter().map(|r| r.id).collect();
    assert_eq!(left, ["aaaaaaaaaaaa"], "a delete removes that conversation only");
    sentence("open a deleted conversation", p.open_run("bbbbbbbbbbbb"));
    sentence("delete a conversation twice", p.delete_run("bbbbbbbbbbbb"));
}

/// THE RUN LOG PORT (the full RUNS screen), the runs half; the detached jobs need a process engine and are not part of this contract except that a fresh list is empty. `seed(port,
/// id, started, prompt)` records a finished run from outside the port (the fake's `add_run`, a save in the real run store). Promises: the runs are listed newest first with their
/// prompt; one run opens with its prompt and an intact record; a run that is not there does not open; a delete removes that run only and for good; a delete of a run that is not
/// there is refused in words and changes nothing; the wall clock is not zero.
pub fn runlog_contract<P: crate::runlog::RunLogPort>(p: &mut P, seed: &mut dyn FnMut(&mut P, &str, u64, &str)) {
    use crate::runlog::Integrity;
    assert!(p.list().expect("list a fresh store").is_empty(), "a fresh store has no run");
    assert!(p.jobs().expect("list the jobs").is_empty(), "a fresh store has no job");
    seed(p, "aaaaaaaaaaaa", 100, "tidy my notes");
    seed(p, "bbbbbbbbbbbb", 200, "plan the week");
    let ids: Vec<(String, String)> = p.list().unwrap().into_iter().map(|m| (m.id, m.prompt)).collect();
    assert_eq!(ids, [("bbbbbbbbbbbb".to_string(), "plan the week".to_string()), ("aaaaaaaaaaaa".to_string(), "tidy my notes".to_string())], "the runs are listed newest first with their prompt");
    let (log, integrity) = p.load("aaaaaaaaaaaa").expect("a run that is there opens");
    assert_eq!((log.id.as_str(), log.prompt.as_str(), integrity), ("aaaaaaaaaaaa", "tidy my notes", Integrity::Verified), "a run opens whole with an intact record");
    assert!(p.load("zzzzzzzzzzzz").is_none(), "a run that is not there does not open");
    assert!(p.now_ms() > 0, "the wall clock is not zero");

    assert_sentence("delete a run that is not there", &p.delete("zzzzzzzzzzzz").expect_err("unknown run"));
    assert_eq!(p.list().unwrap().len(), 2, "a refused delete changes nothing");
    p.delete("bbbbbbbbbbbb").expect("delete");
    let left: Vec<String> = p.list().unwrap().into_iter().map(|m| m.id).collect();
    assert_eq!(left, ["aaaaaaaaaaaa"], "a delete removes that run only");
    assert!(p.load("bbbbbbbbbbbb").is_none(), "a deleted run does not open");
    assert_sentence("delete a run twice", &p.delete("bbbbbbbbbbbb").expect_err("deleted already"));
}

/// THE FILES DRIVES PORT (F-SDK-2465, the removable drives of the Files view). `system` names drives that hold the running system or are inside the machine: none of them may ever be
/// offered or ejected. Promises: every drive offered has a name, a label and a size, and an open one says a relative folder of the home (no `..`, no leading slash); an eject asks in words
/// (it names the drive) and ejects nothing until yes; no keeps the drive and says so; an answer is used once; one question waits at a time and a wrong call id neither answers it nor drops
/// it; a drive that is not offered (the system disk, an unknown name, a path) is refused in words; a yes says what happened and the drive is no longer open afterwards.
pub fn drives_contract<P: crate::filesdrives::DrivesPort>(p: &mut P, system: &[&str]) {
    use crate::filesdrives::DriveState;
    let rows = p.drives().expect("list the drives");
    assert!(!rows.is_empty(), "the test machine has a removable drive to work with");
    for r in &rows {
        assert!(!system.contains(&r.name.as_str()), "the system or an internal disk is never offered: {}", r.name);
        assert!(!r.name.is_empty() && !r.label.is_empty() && r.size_bytes > 0, "a drive has a name, a label and a size: {r:?}");
        if let DriveState::Open { folder } = &r.state {
            assert!(!folder.is_empty() && !folder.starts_with('/') && !folder.split('/').any(|c| c == ".."), "an open drive says a folder of the home: {folder:?}");
        }
    }
    let target = rows[0].clone();

    // a drive that is not offered is refused in words
    for bad in system.iter().copied().chain(["nope", "", "../sdb", "sdb/../sda"]) {
        refused(&format!("eject {bad:?}"), p.eject(bad));
    }
    // asking ejects nothing; the question names the drive; a no keeps it, in words; an answer is used once
    let ask = p.eject(&target.name).expect("an offered drive is asked");
    assert!(!ask.call.is_empty(), "ask: the question has an id");
    assert!(ask.summary.starts_with("Eject") && ask.summary.contains(&target.label), "ask: the question says which drive: {:?}", ask.summary);
    assert_eq!(p.drives().unwrap(), rows, "ask: nothing is ejected before the answer");
    // one question at a time; a wrong id neither answers nor drops it
    refused("a second eject while one waits", p.eject(&target.name));
    refused("an answer to a question nobody asked", p.decide("never-asked", true));
    let said = p.decide(&ask.call, false).expect("a no is an answer, the question was still there");
    assert!(said.contains("Not ejected"), "no: the port says nothing was ejected: {said:?}");
    assert_eq!(p.drives().unwrap(), rows, "no: the drive stays as it was");
    refused("the same answer twice", p.decide(&ask.call, true));
    assert_eq!(p.drives().unwrap(), rows, "no: a late yes does nothing");
    // a yes ejects: it says what happened and the drive is not open any more
    let ask = p.eject(&target.name).expect("asked again after the answer");
    let said = p.decide(&ask.call, true).expect("yes ejects");
    assert_sentence("yes: what happened", &said);
    let after = p.drives().unwrap();
    assert!(after.iter().all(|r| r.name != target.name || r.state == DriveState::NotOpen), "yes: the drive is gone or not open: {after:?}");
    assert!(after.len() <= rows.len(), "yes: no drive appears out of an eject");
}

/// THE DISKS PORT (the Disks app's door to the drive engine; batch 4). `audit()` returns the person's audit text so far (the caller's own way to read it). The machine has a system
/// disk and at least one removable USB drive with a partition that can be opened. Promises: the signed-in person is named and has a home; a scan answers once and its fingerprint is the
/// port's; the system disk is marked and refused for partition changes, the stick is not; a mount plan lands in the person's own `media` folder with nosuid, nodev and noexec, and
/// a plan for a partition that is not there or is already open is refused in words; a job answers once through the poll and a second job cannot start before the first was
/// taken; a mount opens the stick (the next scan shows it), an unmount closes it, the system partition is never unmounted and the system disk never ejected (in words), an unknown drive
/// is refused in words, an eject takes the stick off the list or leaves nothing of it open; what was done is in the audit.
pub fn disks_contract(p: &mut dyn crate::disks::DisksPort, audit: &mut dyn FnMut() -> String) {
    use crate::disks::{Job, MountOpts};
    let who = p.who();
    assert!(!who.user.is_empty() && who.home.starts_with('/'), "who: the person is named and has a home: {who:?}");
    assert!(p.scan_poll().is_none(), "scan: nothing to take before a scan was asked");
    p.scan_start();
    let (snap, fp) = p.scan_poll().expect("scan: the answer comes");
    assert!(p.scan_poll().is_none(), "scan: an answer is taken once");
    assert_eq!(fp, p.fingerprint(), "scan: the fingerprint of the answer is the port's");
    let sys = snap.disks.iter().find(|d| d.system).expect("the machine has a system disk").clone();
    let stick = snap.disks.iter().find(|d| !d.system && d.transport == crate::disks::Transport::Usb && d.parts.iter().any(|x| x.crypt.is_none() && !x.mounted())).expect("the machine has a USB stick with a partition to open").clone();
    let part = stick.parts.iter().find(|x| x.crypt.is_none() && !x.mounted()).unwrap().name.clone();
    let sys_part = sys.parts.iter().find(|x| x.mounted()).expect("the system disk has an open partition").name.clone();

    // the system disk is refused for changes, in words; the stick is not
    assert_sentence("partition change on the system disk", &p.refusal(&sys).expect("the system disk is refused"));
    assert!(p.refusal(&stick).is_none(), "the stick may be changed by an administrator");

    // plans
    let plan = p.plan_mount(&snap, &part, &MountOpts::default()).expect("a plan for the stick");
    assert!(plan.target.starts_with(&format!("{}/", who.home)) && plan.target.contains("/media/") && !plan.target.contains(".."), "plan: opens in the person's media folder: {:?}", plan.target);
    assert!(plan.flags.nosuid && plan.flags.nodev && plan.flags.noexec, "plan: no set-user-id files, no device files, no programs by default: {:?}", plan.flags);
    for (what, r) in [("a partition that is not there", p.plan_mount(&snap, "nope9", &MountOpts::default())), ("the system partition (already open)", p.plan_mount(&snap, &sys_part, &MountOpts::default()))] {
        match r {
            Err(s) => assert_sentence(&format!("plan for {what}"), &s),
            Ok(pl) => panic!("plan for {what}: expected a refusal, got {pl:?}"),
        }
    }

    // a job: one at a time, one answer
    let take = |p: &mut dyn crate::disks::DisksPort, what: &str| -> Result<String, String> {
        for _ in 0..400 {
            if let Some(r) = p.job_poll() {
                assert!(p.job_poll().is_none(), "{what}: an answer is taken once");
                return r;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("{what}: the job never answered");
    };
    assert!(p.job_poll().is_none(), "job: nothing to take before a job was started");
    p.job_start("Open", Job::Mount { part: part.clone(), opts: MountOpts::default() }).expect("the mount starts");
    match p.job_start("Open again", Job::Unmount { part: part.clone() }) {
        Err(s) => assert_sentence("a second job before the first was taken", &s),
        Ok(()) => panic!("a second job started while the first still waits to be taken"),
    }
    let said = take(p, "mount").expect("the stick opens");
    assert!(said.starts_with("Opened at ") && said.contains(&plan.target), "mount: says where it opened: {said:?}");
    let rescan = |p: &mut dyn crate::disks::DisksPort| {
        p.scan_start();
        p.scan_poll().expect("rescan").0
    };
    let after = rescan(p);
    let (_, opened) = after.part(&part).expect("the partition is still listed");
    assert_eq!(opened.mountpoints, vec![plan.target.clone()], "mount: the next scan shows it open where the plan said");
    match p.plan_mount(&after, &part, &MountOpts::default()) {
        Err(s) => assert_sentence("plan for a partition already open", &s),
        Ok(_) => panic!("plan: an open partition is not opened twice"),
    }

    // refused jobs answer in words and change nothing
    for (what, job) in [("unmount the system partition", Job::Unmount { part: sys_part.clone() }), ("eject the system disk", Job::Eject { disk: sys.name.clone() }), ("eject a drive that is not there", Job::Eject { disk: "nope9".into() }), ("unmount a partition that is not there", Job::Unmount { part: "nope9".into() })] {
        p.job_start(what, job).expect("the job starts, the engine refuses");
        match take(p, what) {
            Err(s) => assert_sentence(what, &s),
            Ok(s) => panic!("{what}: expected a refusal in words, got {s:?}"),
        }
    }
    let same = rescan(p);
    assert!(same.part(&sys_part).is_some_and(|(_, x)| x.mounted()) && same.part(&part).is_some_and(|(_, x)| x.mounted()), "refused: the system partition and the stick are as they were");

    // unmount closes, eject lets go
    p.job_start("Close", Job::Unmount { part: part.clone() }).unwrap();
    take(p, "unmount").expect("the stick closes");
    assert!(!rescan(p).part(&part).expect("listed").1.mounted(), "unmount: the next scan shows it closed");
    p.job_start("Eject", Job::Eject { disk: stick.name.clone() }).unwrap();
    let said = take(p, "eject").expect("the stick ejects");
    assert_sentence("eject: what happened", &said);
    let gone = rescan(p);
    assert!(gone.disk(&stick.name).is_none_or(|d| !d.mounted()), "eject: the stick is gone or nothing of it is open");
    assert!(gone.disk(&sys.name).is_some(), "eject: the system disk is still there");

    // what was done is in the audit
    let text = audit();
    for action in ["disks.mount", "disks.unmount", "disks.eject"] {
        assert!(text.contains(action), "audit: {action} is written: {text}");
    }
}

/// THE RAG PORT (search of the person's documents; batch 4). `seed(shared, name, text)` puts a file in the person's documents folder (or the shared one) from outside the port, `exists(shared, name)`
/// asks whether it is still there, `audit()` is the person's audit text, `manages` says whether the person may manage the system (so may delete shared documents). Not covered by this contract: the
/// ask mode (needs a model) and the research loop (the same). Promises: the folders are named; a file put in a folder is a document after an index, and the index answers once in words; a search finds the
/// words of a document, of the person's own folder and of the shared one, each hit saying where it came from; a search that matches nothing says so in words; a person deletes their own documents and
/// the shared ones only when they manage the system, and the PORT refuses the rest in words (not only a button), leaving the document and its file; a delete removes the document and its file and the
/// search no longer finds it; the audit names the action and, for a search, the length of the question and never the question; before any research there are no runs.
pub fn rag_contract(p: &mut dyn crate::rag::RagPort, manages: bool, seed: &mut dyn FnMut(bool, &str, &str), exists: &mut dyn FnMut(bool, &str) -> bool, audit: &mut dyn FnMut() -> String) {
    use crate::rag::Answered;
    let wait = |p: &mut dyn crate::rag::RagPort, what: &str| -> Answered {
        for _ in 0..6000 {
            let mut a = p.answers();
            if !a.is_empty() {
                assert_eq!(a.len(), 1, "{what}: one job, one answer: {a:?}");
                return a.remove(0);
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("{what}: the job never answered");
    };
    assert!(p.docs_folders().contains("shared"), "the folders are named, the shared one with them");
    assert_eq!(p.external_backends(), 0, "no external backend is switched on");
    assert!(p.runs().is_empty(), "no research was run yet");
    assert!(p.answers().is_empty(), "nothing finished before a job was started");

    seed(false, "garden.txt", "Tomatoes need staking and a weekly feed of seaweed.");
    seed(true, "policy.md", "Deploy window policy: the quarterly freeze starts on Tuesday.");
    seed(true, "sample-guide.md", "A sample guide about onboarding.");
    p.start_index();
    match wait(p, "index") {
        Answered::Indexed(s) => assert!(s.contains("documents indexed"), "index: says how many documents: {s:?}"),
        other => panic!("index: expected the index sentence, got {other:?}"),
    }
    assert!(p.answers().is_empty(), "index: an answer is given once");
    let docs = p.docs();
    let mine = docs.iter().find(|d| d.source == "garden.txt").expect("index: the person's file is a document");
    let policy = docs.iter().find(|d| d.source == "policy.md").expect("index: the shared file is a document").clone();
    let mine = mine.clone();
    assert!(mine.ns != "shared" && policy.ns == "shared", "index: each document says whose folder it is in: {docs:?}");
    assert!(docs.iter().all(|d| !d.id.is_empty() && d.chunks >= 1 && !d.title.is_empty()), "index: a document has an id, a title and passages: {docs:?}");
    assert!(docs.iter().find(|d| d.source == "sample-guide.md").is_some_and(|d| d.is_sample()), "index: a sample- file is marked as a sample");

    // search: own and shared, each hit says where it came from
    let find = |p: &mut dyn crate::rag::RagPort, q: &str| -> Result<Vec<crate::rag::HitRow>, String> {
        p.start_search(q, false);
        match wait(p, "search") {
            Answered::Search(Ok((answer, hits, _))) => {
                assert!(answer.is_none(), "search: a plain search has no model answer");
                Ok(hits)
            }
            Answered::Search(Err(e)) => Err(e),
            other => panic!("search: expected a search answer, got {other:?}"),
        }
    };
    let hits = find(p, "weekly feed seaweed").expect("search: finds the person's own document");
    assert_eq!((hits[0].source.as_str(), hits[0].ns == mine.ns), ("garden.txt", true), "search: the best hit is the own document, with its folder: {hits:?}");
    assert!(hits[0].text.to_lowercase().contains("seaweed"), "search: the hit carries the passage: {:?}", hits[0].text);
    let hits = find(p, "quarterly freeze Tuesday").expect("search: finds the shared document");
    assert_eq!((hits[0].source.as_str(), hits[0].ns.as_str()), ("policy.md", "shared"), "search: the shared hit says shared: {hits:?}");
    match find(p, "zzqxv") {
        Err(s) => assert_sentence("a search that matches nothing", &s),
        Ok(h) => panic!("search: nothing matches, got {h:?}"),
    }

    // delete: what the person may; the port refuses the rest
    assert!(p.can_delete(&mine), "delete: the person's own document may be deleted");
    assert_eq!(p.can_delete(&policy), manages, "delete: a shared document only by someone who manages the system");
    if !manages {
        match p.delete_doc(&policy) {
            Err(s) => assert_sentence("delete a shared document without the right", &s),
            Ok(()) => panic!("delete: the port let a shared document go without the right"),
        }
        assert!(p.docs().iter().any(|d| d.source == "policy.md") && exists(true, "policy.md"), "delete: a refused delete keeps the document and its file");
    }
    p.delete_doc(&mine).expect("delete: the own document goes");
    assert!(p.docs().iter().all(|d| d.source != "garden.txt"), "delete: the document is no longer listed");
    assert!(!exists(false, "garden.txt"), "delete: its file is gone, so it is not indexed again");
    assert!(find(p, "weekly feed seaweed").is_err(), "delete: it can no longer be found");

    // the audit
    let text = audit();
    for action in ["rag.search", "rag.delete"] {
        assert!(text.contains(action), "audit: {action} is written: {text}");
    }
    assert!(!text.contains("seaweed") && !text.contains("zzqxv"), "audit: a question is never written, only its length: {text}");
}

/// THE FIREWALL PORT (the Firewall tile: what is in force, and the one button that asks the shell for Settings -> Firewall; the rules themselves change only there, with the 60-second
/// Keep or Undo and its own cards, which this port never does; batch 4). `set_rules(n, waiting)` changes the firewall from outside the port, as the Settings page does: `n` rules that let
/// something in, and the change still waiting for Keep when `waiting` (else kept); `asked()` takes whether the shell was asked to open Settings -> Firewall since the last look; `audit()` is the
/// person's audit text. Promises: a fresh machine is ON with no rule, no outgoing filter and no problem, and says so in words (good tone); a read writes the audit line with the headline and
/// changes nothing (two reads agree); rules put in by Settings are counted; a change waiting for Keep says so with the seconds left (1 to 60) and still counts as ON; a kept change is plain ON;
/// asking for the rules page asks the shell once, writes its audit line and changes nothing in the firewall; a read alone asks the shell for nothing.
pub fn firewall_contract(p: &mut dyn crate::firewall::FirewallPort, set_rules: &mut dyn FnMut(usize, bool), asked: &mut dyn FnMut() -> bool, audit: &mut dyn FnMut() -> String) {
    use crate::firewall::{summary, FwStatus, Tone};
    let f = p.facts().expect("read a fresh firewall");
    assert_eq!(f.status, FwStatus::On, "fresh: the firewall is on");
    assert!(f.open_rules == 0 && f.outgoing.is_none() && f.last_error.is_none(), "fresh: no rule, no outgoing filter, no problem: {f:?}");
    let lines = summary(&f);
    assert!(lines[0].tone == Tone::Good && lines[0].text.contains("ON"), "fresh: says ON in words: {:?}", lines[0]);
    assert_eq!(p.facts().unwrap(), f, "read: two reads agree, a read changes nothing");
    assert!(!asked(), "read: a read asks the shell for nothing");
    assert!(audit().contains("firewall.tile.read"), "read: the audit has the read line");

    set_rules(2, true);
    let w = p.facts().unwrap();
    assert_eq!(w.open_rules, 2, "rules from Settings are counted: {w:?}");
    match w.status {
        FwStatus::Pending { secs_left } => assert!((1..=60).contains(&secs_left), "waiting: the seconds left are within the 60: {secs_left}"),
        ref other => panic!("waiting: a change not yet kept says so, got {other:?}"),
    }
    assert!(summary(&w)[0].text.contains("seconds") && w.status.headline() == "ON", "waiting: said with the seconds left, still ON: {:?}", summary(&w)[0]);
    set_rules(2, false);
    let k = p.facts().unwrap();
    assert_eq!((k.status.clone(), k.open_rules), (FwStatus::On, 2), "kept: plain ON with the two rules: {k:?}");

    // the button: asks the shell once, writes its line, changes nothing
    p.open_rules().expect("the rules page is asked for");
    assert!(asked(), "open: the shell is asked for Settings -> Firewall");
    assert!(!asked(), "open: it is asked once");
    assert!(audit().contains("firewall.tile.open_settings"), "open: the audit has its line");
    assert_eq!(p.facts().unwrap(), k, "open: the firewall is as it was");
}

/// THE FEATURES PORT (the person's own feature ledger: the list, a feature's story, the park, the card of interrupted work; batch 4). `start(port, id, title)` makes the ledger know a running feature
/// (branch `b/<id>`, agent `claude-code`, summary `s`), as the task manager does; `interrupt(port)` is a restart that stops what was running (cause `power cut`). NOT in this contract: `merge` and
/// `import` (the real core says in words that it does not hold the workspace folder yet; the fake merges), `node` (the real core serves only whole-feature resume) and `groups` (the real port serves none yet:
/// it answers Unavailable; the fake answers what it was given). Promises: a fresh ledger is empty; a started feature is listed with its title, branch, agent and state; its story names it and carries its summary;
/// a feature that is not there and a bad id are refused in words; a park needs a reason, is kept with it and shows in the list; the card lists what a restart interrupted with the cause; ticking nothing is refused
/// and queues nothing; not now changes nothing; ticking a feature queues that one only; leaving stops the rest.
pub fn features_contract<P: crate::features::FeaturesPort>(p: &mut P, start: &mut dyn FnMut(&mut P, &str, &str), interrupt: &mut dyn FnMut(&mut P)) {
    use crate::features::{CardChoice, FeaturesError};
    fn refused_f<T: std::fmt::Debug>(what: &str, r: Result<T, FeaturesError>) {
        match r {
            Err(FeaturesError::Refused(s)) => assert_sentence(what, &s),
            other => panic!("{what}: expected a refusal in words, got {other:?}"),
        }
    }
    assert!(p.list().expect("list a fresh ledger").is_empty(), "fresh: nothing in the ledger");
    assert!(p.card().expect("the card of a fresh ledger").is_empty(), "fresh: nothing was interrupted");
    start(p, "F-C-1", "First feature");
    start(p, "F-C-2", "Second feature");
    let mut lines = p.list().unwrap();
    lines.sort_by(|a, b| a.id.cmp(&b.id));
    assert_eq!(lines.iter().map(|l| (l.id.as_str(), l.title.as_str(), l.branch.as_str(), l.agent.as_str())).collect::<Vec<_>>(), [("F-C-1", "First feature", "b/F-C-1", "claude-code"), ("F-C-2", "Second feature", "b/F-C-2", "claude-code")], "list: the started features with their title, branch and agent");
    assert!(lines.iter().all(|l| l.state == "running" && !l.orphan), "list: a started feature is running: {lines:?}");

    let d = p.detail("F-C-1").expect("the story of a feature");
    assert_eq!((d.line.id.as_str(), d.line.title.as_str(), d.summary.as_str()), ("F-C-1", "First feature", "s"), "detail: names the feature and carries its summary");
    refused_f("the story of a feature that is not there", p.detail("F-NOPE-1"));
    assert!(matches!(p.detail("../evil"), Err(FeaturesError::Refused(_))), "detail: a bad id is refused in words");

    // park: a reason is needed and kept
    refused_f("park without a reason", p.park("F-C-2", "  "));
    refused_f("park what is not there", p.park("F-NOPE-1", "waiting"));
    assert!(p.list().unwrap().iter().all(|l| !l.merge.starts_with("parked")), "park: a refused park changes nothing");
    let said = p.park("F-C-2", "waiting for the owner").expect("a park with its reason");
    assert_sentence("park: what happened", &said);
    let parked = p.list().unwrap().into_iter().find(|l| l.id == "F-C-2").unwrap();
    assert!(parked.merge.starts_with("parked") && parked.merge.contains("waiting for the owner"), "park: the list shows it parked with the reason: {:?}", parked.merge);
    assert!(p.list().unwrap().iter().find(|l| l.id == "F-C-1").is_some_and(|l| !l.merge.starts_with("parked")), "park: the other feature is untouched");

    // the card after a restart
    interrupt(p);
    let card = p.card().unwrap();
    let mut ids: Vec<&str> = card.iter().map(|c| c.feature.as_str()).collect();
    ids.sort_unstable();
    assert!(ids.contains(&"F-C-1"), "card: the interrupted feature is on it: {card:?}");
    assert!(card.iter().all(|c| !c.title.is_empty() && c.cause == "power cut" && !c.how.is_empty()), "card: each line has a title, the cause and how it resumes: {card:?}");
    let n = card.len();
    refused_f("tick nothing", p.choose(&CardChoice::Ticked(Vec::new())));
    assert_eq!(p.card().unwrap().len(), n, "tick nothing: nothing was queued");
    assert_sentence("not now", &p.choose(&CardChoice::NotNow).expect("not now is an answer"));
    assert_eq!(p.card().unwrap().len(), n, "not now: the card is as it was");
    let said = p.choose(&CardChoice::Ticked(vec!["F-C-1".into()])).expect("tick one");
    assert_sentence("tick one", &said);
    let rest = p.card().unwrap();
    assert!(rest.iter().all(|c| c.feature != "F-C-1") && rest.len() == n - 1, "tick one: that one is queued and leaves the card, the others stay: {rest:?}");
    assert_sentence("leave", &p.choose(&CardChoice::Leave).expect("leave the rest"));
    assert!(p.card().unwrap().is_empty(), "leave: the card is empty");
}

/// THE RADIO PORT (the player, the person's stations, the search; batch 4). `after_search_started()` lets the caller script what its backend answers to the search just started (the fake is told, the real one asks its
/// directory); `audit()` is the person's audit text. NOT in this contract: a station that fails or needs a certificate decision (`trust`), the audio add-on, the other-player question (`stop_holder`), a
/// real stream over a real network (the real run plays silent frames from a made-up streamer into a sink). Promises: a fresh player is idle, silent, not paused, and pause and resume change nothing; the
/// level meter has its bands within 0 to 1; the built-in lists name languages and stations with addresses; the person's own list starts empty, takes a station with a name and a stream address, refuses a
/// missing name or an address that is not one in words, and forgets a station that is removed; the volume is kept and never over 100; a station of the list plays (connecting, then playing under its name), a
/// second pause is not needed to resume, resume undoes pause once, and stop ends it; a host the person's policy allows is allowed; a search answers once with stations that have names and addresses, and one given up
/// answers nothing; an address that needs no add-on says so; the audit line is written for the person.
pub fn radio_contract(p: &mut dyn crate::radio::RadioPort, after_search_started: &mut dyn FnMut(), audit: &mut dyn FnMut() -> String) {
    use crate::radio::{RadioState, Station, BANDS};
    let wait_for = |p: &mut dyn crate::radio::RadioPort, what: &str, ok: &dyn Fn(&RadioState) -> bool| {
        for _ in 0..6000 {
            if ok(&p.state()) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("{what}: the player never got there, it is {:?}", p.state());
    };
    assert_eq!(p.state(), RadioState::Idle, "fresh: idle");
    assert!(!p.is_active() && !p.is_paused(), "fresh: not playing, not paused");
    assert!(!p.pause() && !p.resume(), "fresh: pause and resume change nothing");
    assert!(p.cert_problem().is_none(), "fresh: no certificate question");
    assert!(p.volume() <= 100, "fresh: the volume is a percentage");
    let lv = p.levels();
    assert!(lv.len() == BANDS && lv.iter().all(|v| (0.0..=1.0).contains(v)), "fresh: the meter has its bands within 0 to 1: {lv:?}");

    let langs = p.languages();
    assert!(!langs.is_empty() && langs.iter().all(|l| !l.name.is_empty() && !l.stations.is_empty() && l.stations.iter().all(|(n, u)| !n.is_empty() && u.starts_with("http"))), "lists: every language has a name and stations with an address");

    // the person's own list
    assert!(p.mine().is_empty(), "mine: starts empty");
    for (what, name, url) in [("no name", "  ", "https://jazz.example.org/live.mp3"), ("no address", "Jazz FM", ""), ("an address that is not one", "Jazz FM", "not an address")] {
        match p.add(name, url) {
            Err(s) => assert_sentence(&format!("add with {what}"), &s),
            Ok(st) => panic!("add with {what}: expected a refusal, got {st:?}"),
        }
    }
    match p.add(&"x".repeat(41), "https://jazz.example.org/live.mp3") {
        Err(s) => assert_sentence("add with a name over 40 characters", &s),
        Ok(st) => panic!("add with a long name: expected a refusal, got {st:?}"),
    }
    assert!(p.mine().is_empty(), "mine: a refused add keeps the list as it was");
    let st = p.add("Jazz FM", "https://jazz.example.org/live.mp3").expect("add a station");
    assert_eq!((st.name.as_str(), st.url.as_str()), ("Jazz FM", "https://jazz.example.org/live.mp3"), "add: gives the station back");
    assert_eq!(p.mine().iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Jazz FM"], "add: the list shows it");
    p.add("jazz  fm", "https://jazz.example.org/other.mp3").expect("add under the same name, spaces and case aside");
    assert_eq!(p.mine().iter().map(|s| (s.name.as_str(), s.url.as_str())).collect::<Vec<_>>(), [("jazz fm", "https://jazz.example.org/other.mp3")], "add: the same name replaces the station, it is not listed twice");
    p.add("Jazz FM", "https://jazz.example.org/live.mp3").unwrap();
    assert_eq!(p.mine().len(), 1, "add: still one station");
    assert!(p.allows_host("jazz.example.org"), "a host of an ordinary address is allowed");

    // volume
    p.set_volume(30);
    assert_eq!(p.volume(), 30, "volume: kept");
    p.set_volume(250);
    assert_eq!(p.volume(), 100, "volume: never over 100");
    p.set_volume(40);

    // play, pause, resume, stop
    let station: Station = p.mine().remove(0);
    p.play(&station);
    wait_for(p, "play", &|s| matches!(s, RadioState::Playing { station, .. } if station == "Jazz FM"));
    assert!(p.is_active() && !p.is_paused(), "play: active, not paused");
    assert!(p.pause(), "pause: a playing station pauses");
    assert!(p.is_paused(), "pause: says paused");
    assert!(p.resume() && !p.is_paused(), "resume: undoes the pause");
    assert!(!p.resume(), "resume: nothing to undo the second time");
    p.stop();
    wait_for(p, "stop", &|s| *s == RadioState::Idle);
    assert!(!p.is_active() && !p.is_paused() && !p.pause(), "stop: nothing plays, nothing to pause");

    // search: answered once; one given up answers nothing
    assert!(p.search_answer().is_none(), "search: nothing before a search");
    p.search("jazz");
    after_search_started();
    let answer = (0..6000).find_map(|_| p.search_answer().or_else(|| {
        std::thread::sleep(std::time::Duration::from_millis(5));
        None
    }));
    let (found, _note) = answer.expect("search: the answer comes");
    assert!(found.iter().all(|(n, u)| !n.is_empty() && u.starts_with("http")), "search: each found station has a name and an address: {found:?}");
    assert!(p.search_answer().is_none(), "search: the answer comes once");
    p.search("blues");
    p.search_cancel();
    std::thread::sleep(std::time::Duration::from_millis(20));
    assert!(p.search_answer().is_none(), "search: one given up is not answered");

    assert!(!p.url_needs_addon("https://jazz.example.org/live.mp3"), "a plain mp3 stream needs no add-on");
    assert!(p.holder().is_none(), "nobody else holds the speaker");

    // remove, and the audit
    match p.remove("Nobody FM") {
        Err(s) => assert_sentence("remove a station that is not there", &s),
        Ok(()) => panic!("remove: a station that is not there is refused"),
    }
    p.remove("Jazz FM").expect("remove a station");
    assert!(p.mine().is_empty(), "remove: the list forgets it");
    p.audit("radio.add", "jazz.example.org");
    assert!(audit().contains("radio.add jazz.example.org"), "audit: the line is written for the person: {}", audit());
}

/// THE LEARN PORT (the person's study plans and quizzes; batch 4). `quiz(port, topic)` makes the person a quiz of three questions (right answers: option 1 of 3, option 0 of 2, option 2 of 3) and gives its id;
/// `plan(port, topic, n)` makes a plan of `n` daily sessions and gives its id. NOT in this contract: the PDF export (needs the PDF engine and the person's folders), the written lessons
/// (`LessonPort`), the chat's own way into the same store. Promises: a fresh account has nothing; a quiz is listed with its topic and questions and is "not taken yet"; an attempt is kept, scored by the
/// same rule everywhere (2 of 3 here) and says so in the line; a quiz or an attempt that is not there is refused in words; a question is flagged and unflagged, and one that is not there is refused;
/// a session is ticked by its number from 1 and unticked, one that is not there or a plan that is not there is refused; a plan goes to the calendar once per session and comes out again counting the
/// same; a quiz or plan deleted is gone and deleting it again is refused in words.
pub fn learn_contract<P: crate::learn::LearnPort>(p: &mut P, quiz: &mut dyn FnMut(&mut P, &str) -> String, plan: &mut dyn FnMut(&mut P, &str, usize) -> String) {
    use crate::learn::{last_line, score};
    fn bad<T: std::fmt::Debug>(what: &str, r: Result<T, String>) {
        match r {
            Err(s) => assert_sentence(what, &s),
            other => panic!("{what}: expected a refusal in words, got {other:?}"),
        }
    }
    assert!(p.plans().is_empty() && p.quizzes().is_empty(), "fresh: nothing to study");

    let q = quiz(p, "Rivers");
    let all = p.quizzes();
    let mine = all.iter().find(|x| x.id == q).expect("a quiz is listed");
    assert_eq!((mine.topic.as_str(), mine.questions.len(), mine.attempts.len()), ("Rivers", 3, 0), "quiz: topic, three questions, no attempt");
    assert_eq!(last_line(mine), "not taken yet", "quiz: not taken yet");
    assert_eq!(mine.questions.iter().map(|x| x.answer).collect::<Vec<_>>(), [1, 0, 2], "quiz: the right answers are kept");
    bad("an attempt at a quiz that is not there", p.record_attempt("nope", &[Some(0)]));
    p.record_attempt(&q, &[Some(1), Some(0), Some(0)]).expect("an attempt is kept");
    let taken = p.quizzes().into_iter().find(|x| x.id == q).unwrap();
    assert_eq!(taken.attempts.len(), 1, "attempt: kept once");
    assert_eq!(taken.attempts[0].answers, [Some(1), Some(0), Some(0)], "attempt: the picks are kept as they were");
    let s = score(&taken, &taken.attempts[0].answers);
    assert_eq!((s.correct, s.counted), (2, 3), "attempt: scored 2 of 3");
    assert!(last_line(&taken).contains("2 of 3"), "attempt: the line says so: {}", last_line(&taken));

    // flags
    p.flag_question(&q, 1, true).expect("flag a question");
    let f = p.quizzes().into_iter().find(|x| x.id == q).unwrap();
    assert_eq!(f.questions.iter().map(|x| x.flagged).collect::<Vec<_>>(), [false, true, false], "flag: that question only");
    bad("flag a question that is not there", p.flag_question(&q, 9, true));
    bad("flag in a quiz that is not there", p.flag_question("nope", 0, true));
    p.flag_question(&q, 1, false).unwrap();
    assert!(p.quizzes().into_iter().find(|x| x.id == q).unwrap().questions.iter().all(|x| !x.flagged), "flag: taken off again");

    // the plan: ticking and the calendar
    let id = plan(p, "Spanish", 3);
    let pl = p.plans().into_iter().find(|x| x.id == id).expect("a plan is listed");
    assert_eq!((pl.topic.as_str(), pl.sessions.len(), pl.done_count(), pl.events.len()), ("Spanish", 3, 0, 0), "plan: topic, three sessions, none done, not in the calendar");
    p.set_done(&id, 1, true).expect("tick the first session");
    let pl = p.plans().into_iter().find(|x| x.id == id).unwrap();
    assert_eq!(pl.sessions.iter().map(|x| x.done).collect::<Vec<_>>(), [true, false, false], "tick: the first session, counted from 1");
    bad("tick a session that is not there", p.set_done(&id, 99, true));
    bad("tick a session of a plan that is not there", p.set_done("nope", 1, true));
    p.set_done(&id, 1, false).unwrap();
    assert_eq!(p.plans().into_iter().find(|x| x.id == id).unwrap().done_count(), 0, "tick: taken off again");
    let n = p.to_calendar(&id).expect("a plan goes to the calendar");
    assert_eq!(n, 3, "calendar: one event per session");
    assert_eq!(p.plans().into_iter().find(|x| x.id == id).unwrap().events.len(), 3, "calendar: the plan knows its events");
    assert_eq!(p.calendar_remove(&id).expect("a plan comes out of the calendar"), 3, "calendar: all three come out");
    assert!(p.plans().into_iter().find(|x| x.id == id).unwrap().events.is_empty(), "calendar: none is left");
    bad("a plan that is not there to the calendar", p.to_calendar("nope"));

    // delete
    p.delete_quiz(&q).expect("delete a quiz");
    assert!(p.quizzes().is_empty(), "delete: the quiz is gone");
    bad("delete a quiz that is gone", p.delete_quiz(&q));
    p.delete_plan(&id).expect("delete a plan");
    assert!(p.plans().is_empty(), "delete: the plan is gone");
    bad("delete a plan that is gone", p.delete_plan(&id));
}

/// THE OWN-FOLDER FILES SCOPE of an app that is NOT a built-in file app (F-SDK-9904). `put_home(port, path, text)` puts a file in the person's home from outside the app; `revoke(port)` is the
/// person taking every permission back. The home holds `Documents/a.txt` ("doc") and `todo.txt` before the run. Promises: the app starts in its own folder (`root_label` says so) and sees nothing
/// of the home, with a refusal in words for every way to it; it asks nothing by itself and is offered `Documents`; its own folder keeps what it saves (after a yes) and refuses a way out; a request
/// is a card in words that names the app and the folder and grants NOTHING until yes; a no grants nothing; a yes opens that folder as `Home/Documents` and only that one (a neighbour stays closed);
/// the root listing then shows `Home`; asking again for what is held is refused in words; a change inside `Home` asks first and writes after a yes only; a take-away closes the home at the next call.
pub fn scope_contract<P: FilesPort>(p: &mut P, app: &str, put_home: &mut dyn FnMut(&mut P, &str, &str), revoke: &mut dyn FnMut(&mut P)) {
    put_home(p, "Documents/a.txt", "doc");
    put_home(p, "todo.txt", "buy bread");
    // before any permission: own folder only
    assert_eq!(p.root_label(), "Its own folder", "start: the root is its own folder");
    assert!(p.home_first_use().is_none(), "start: an app that is not a file app asks nothing by itself");
    assert_eq!(p.home_offer().as_deref(), Some("Documents"), "start: the button offers the Documents folder");
    let top = names(p, "");
    assert!(!top.contains(&"Home".to_string()) && !top.contains(&"todo.txt".to_string()), "start: nothing of the home is listed: {top:?}");
    refused("list the home without a permission", p.list("Home"));
    refused("read the home without a permission", p.read_text("Home/Documents/a.txt", 100));
    refused("read a home file as if it were in the own folder", p.read_text("todo.txt", 100));
    refused("list a way out of the own folder", p.list("../"));
    refused("save into the home without a permission", p.change(&Change::Save { path: "Home/Documents/x.txt".into(), text: "x".into() }));
    // the own folder keeps what the app saves, after a yes
    let mine = "document/n.txt";
    let ask = p.change(&Change::Save { path: mine.into(), text: "own".into() }).expect("a save in the own folder is asked");
    assert!(p.read_text(mine, 100).is_err(), "own: nothing is written before the answer");
    ask_yes_call(p, &ask.call).expect("yes saves");
    assert_eq!(p.read_text(mine, 100).unwrap(), "own", "own: the file reads back");
    refused("save out of the own folder", p.change(&Change::Save { path: "../evil.txt".into(), text: "x".into() }).and_then(|a| p.decide(&a.call, true)));
    // a request is a card; nothing is granted by asking or by a no
    let ask = p.request_home("Documents").expect("a request is a card");
    assert!(ask.summary.contains(app) && ask.summary.contains("Documents"), "request: the card names the app and the folder: {:?}", ask.summary);
    assert!(p.read_text("Home/Documents/a.txt", 100).is_err(), "request: asking grants nothing");
    refused("an answer to a question nobody asked", p.decide("never-asked", true));
    p.decide(&ask.call, false).expect("a no is an answer");
    assert!(p.read_text("Home/Documents/a.txt", 100).is_err(), "request: a no grants nothing");
    assert_eq!(p.root_label(), "Its own folder", "request: a no leaves the root as it was");
    refused("the same answer twice", p.decide(&ask.call, true));
    // a yes opens that folder only
    let ask = p.request_home("Documents").unwrap();
    ask_yes_call(p, &ask.call).expect("yes allows");
    assert_eq!(p.read_text("Home/Documents/a.txt", 100).unwrap(), "doc", "yes: the allowed folder reads");
    refused("a neighbour of the allowed folder", p.read_text("Home/todo.txt", 100));
    refused("the whole home when one folder is allowed", p.list("Home/.."));
    assert!(names(p, "").contains(&"Home".to_string()), "yes: the root listing shows Home");
    assert_eq!(names(p, "Home"), ["Documents"], "yes: Home shows the way down to the allowed folder only");
    assert_eq!(names(p, "Home/Documents"), ["a.txt"], "yes: the allowed folder lists");
    assert_eq!(p.root_label(), "Home", "yes: the root is called Home");
    assert_eq!(p.home_offer(), None, "yes: nothing more to offer");
    refused("asking again for what is held", p.request_home("Documents"));
    // a change inside Home asks first and lands after a yes
    let save = Change::Save { path: "Home/Documents/new.txt".into(), text: "n".into() };
    let ask = p.change(&save).expect("a change in the allowed folder is asked");
    assert!(ask.summary.contains("new.txt"), "home change: the card names the file: {:?}", ask.summary);
    assert!(p.read_text("Home/Documents/new.txt", 100).is_err(), "home change: nothing before the answer");
    p.decide(&ask.call, false).unwrap();
    assert!(p.read_text("Home/Documents/new.txt", 100).is_err(), "home change: a no writes nothing");
    let again = p.change(&save).unwrap();
    ask_yes_call(p, &again.call).expect("yes saves in the home");
    assert_eq!(p.read_text("Home/Documents/new.txt", 100).unwrap(), "n", "home change: a yes writes it");
    refused("a change in a neighbour of the allowed folder", p.change(&Change::Save { path: "Home/other.txt".into(), text: "x".into() }));
    // the person takes it back: closed at the next call
    revoke(p);
    refused("read after the take-away", p.read_text("Home/Documents/a.txt", 100));
    assert_eq!(p.root_label(), "Its own folder", "take-away: the root is its own folder again");
    assert!(!names(p, "").contains(&"Home".to_string()), "take-away: Home is gone from the listing");
    assert_eq!(p.read_text(mine, 100).unwrap(), "own", "take-away: the own folder is still there");
}

/// THE OWN-FOLDER SCOPE of a BUILT-IN file app (EDIT, FILES; F-SDK-9904): the same `put_home` and `revoke` as [`scope_contract`]. Promises: it starts in its own folder and sees nothing of the home;
/// it asks ONCE (`home_first_use`) on a card that says ALL your files and is offered no button; a no grants nothing; after a yes for the whole home the home is its ROOT (home-relative
/// paths, no `Home` folder), a hidden name and a way out are refused, a change asks first and lands after a yes; a take-away closes the home.
pub fn scope_builtin_contract<P: FilesPort>(p: &mut P, app: &str, put_home: &mut dyn FnMut(&mut P, &str, &str), revoke: &mut dyn FnMut(&mut P)) {
    put_home(p, "Documents/a.txt", "doc");
    put_home(p, "todo.txt", "buy bread");
    assert_eq!(p.root_label(), "Its own folder", "start: the root is its own folder");
    assert_eq!(p.home_offer(), None, "start: a file app is not offered a button, it asks by itself");
    assert!(!names(p, "").contains(&"todo.txt".to_string()), "start: nothing of the home before the yes");
    refused("read the home before the yes", p.read_text("todo.txt", 100));
    let ask = p.home_first_use().expect("a file app asks at its first use");
    assert!(ask.summary.contains(app) && ask.summary.contains("ALL your files"), "first use: the card says ALL your files: {:?}", ask.summary);
    assert!(p.home_first_use().is_none(), "first use: asked once");
    p.decide(&ask.call, false).expect("a no is an answer");
    assert!(p.read_text("todo.txt", 100).is_err(), "first use: a no grants nothing");
    // asked again on its own button path, then yes
    let ask = p.request_home("").expect("the whole home can be asked again");
    ask_yes_call(p, &ask.call).expect("yes allows");
    assert_eq!(p.root_label(), "Home", "yes: the root is the home");
    let top = names(p, "");
    assert!(top.contains(&"todo.txt".to_string()) && top.contains(&"Documents".to_string()) && !top.contains(&"Home".to_string()), "yes: the home is the root: {top:?}");
    assert_eq!(p.read_text("todo.txt", 100).unwrap(), "buy bread", "yes: a home file reads by its home path");
    for bad in ["../x", ".ssh/id", ".data/files/x"] {
        refused(&format!("read {bad:?}"), p.read_text(bad, 100));
    }
    let save = Change::Save { path: "Documents/new.txt".into(), text: "n".into() };
    let ask = p.change(&save).expect("a change is asked");
    assert!(p.read_text("Documents/new.txt", 100).is_err(), "change: nothing before the answer");
    p.decide(&ask.call, false).unwrap();
    assert!(p.read_text("Documents/new.txt", 100).is_err(), "change: a no writes nothing");
    let again = p.change(&save).unwrap();
    ask_yes_call(p, &again.call).expect("yes saves");
    assert_eq!(p.read_text("Documents/new.txt", 100).unwrap(), "n", "change: a yes writes it");
    revoke(p);
    refused("read after the take-away", p.read_text("todo.txt", 100));
    assert_eq!(p.root_label(), "Its own folder", "take-away: the root is its own folder again");
}

/// THE OPEN-ADDRESS PORT (F-SDK-3904, a link pressed in a dialog). `app` is the name the app asks under. Promises: only an `http` or `https` address with a host reaches a card (no other scheme, no
/// empty address, no space or non-ASCII byte, no backslash, no user name or password in it, none over 2048 bytes), refused in words; a card names the app and the address as given and opens
/// nothing; a no answers `None`; a yes gives back the very address, ONCE; an answer to a card nobody asked or already answered is refused in words; at most three cards wait for one app.
pub fn open_address_contract<P: crate::openaddress::OpenAddressPort>(p: &mut P, app: &str) {
    let good = "https://example.org/guide?x=1#top";
    for bad in [
        "javascript:alert(1)",
        "file:///etc/passwd",
        "ftp://example.org/x",
        "data:text/html,hi",
        "",
        "https://",
        "https://exa mple.org/",
        "https://example.org/caf\u{e9}",
        "https://user:secret@example.org/",
        "https://good.example\\@evil.example/",
    ] {
        match p.ask(app, bad) {
            Err(s) => assert_sentence(&format!("ask for {bad:?}"), &s),
            Ok(c) => panic!("ask for {bad:?}: a card was made for an address that must never open: {c:?}"),
        }
    }
    let too_long = format!("https://example.org/{}", "a".repeat(2100));
    assert!(p.ask(app, &too_long).is_err(), "ask: an address over 2048 bytes is refused");
    // the card names the app and the address as given; asking opens nothing
    let card = p.ask(app, good).expect("a plain https address is asked");
    assert!(!card.id.is_empty(), "card: has an id");
    assert_eq!(card.address, good, "card: the address is the one given, nothing rewritten");
    assert!(card.words.contains(app) && card.words.contains("example.org"), "card: the words say who asks and which host: {:?}", card.words);
    assert!(p.ask(app, "http://example.org/plain").is_ok(), "ask: http is allowed too");
    // a no: nothing is given back, and the card is used up
    let no = p.ask(app, good).unwrap();
    assert_eq!(p.answer(&no.id, false).expect("a no is an answer"), None, "no: no address comes back");
    assert_sentence("answer a card twice", &p.answer(&no.id, true).expect_err("a card is used once"));
    // a yes: the very address, once
    let yes = p.ask(app, good).unwrap();
    assert_eq!(p.answer(&yes.id, true).expect("yes").as_deref(), Some(good), "yes: the address comes back as it was given");
    assert_sentence("answer a yes twice", &p.answer(&yes.id, true).expect_err("used once"));
    assert_sentence("answer a card nobody asked", &p.answer("never-asked", true).expect_err("unknown card"));
    p.open(good).expect("the address the core gave back is opened");
    // at most three cards wait for one app (the two asked above and not answered are among them)
    let mut made = Vec::new();
    for i in 0..6 {
        match p.ask(app, &format!("https://example.org/{i}")) {
            Ok(c) => made.push(c),
            Err(s) => {
                assert_sentence("too many waiting", &s);
                break;
            }
        }
    }
    assert!(made.len() < 6, "limit: an app cannot keep six cards waiting");
    for c in made {
        let _ = p.answer(&c.id, false);
    }
}

/// THE MESH PORT, the connection half (F-SDK-MESH: the Consul address and token; requests to a cluster need a network and are not part of this contract). The port starts with no address saved and
/// an administrator signed in. Promises: nothing is saved and a request is refused in words that say "No Consul address" before one is saved; the host of an address is its lower case host
/// without port, user part or path; only `http://` or `https://` plus a plain host and an optional valid port is saved, anything else is refused as an ADDRESS problem in words and changes nothing;
/// a saved address is cleaned (spaces and a trailing slash go) and read back as returned; a token is kept in the vault (`has_token`) and an empty one keeps the old.
pub fn mesh_contract<P: crate::mesh::MeshPort>(p: &mut P) {
    use crate::mesh::{Ask, SaveError};
    assert!(p.can_configure(), "an administrator may change the connection");
    assert_eq!(p.address(), "", "a fresh port has no address");
    assert!(!p.has_token(), "a fresh port has no token");
    assert_sentence("a request before an address is saved", &p.ask(Ask::Services).expect_err("no address yet"));
    assert!(p.ask(Ask::Services).unwrap_err().contains("No Consul address"), "the refusal says there is no address");
    // the host of an address
    assert_eq!(p.host_of("http://Consul.Local:8500"), "consul.local", "host: lower case, no port");
    assert_eq!(p.host_of("https://consul.example"), "consul.example", "host: no port is fine");
    // addresses that are not saved
    for bad in ["consul.local", "ftp://consul.local", "http://", "http://consul.local/path", "http://user:pw@consul.local", "http://consul.local:99999", "http://consul.local:abc", "http://con sul"] {
        match p.save_connection(bad, "never-kept") {
            Err(SaveError::Address(s)) => assert_sentence(&format!("save {bad:?}"), &s),
            other => panic!("save {bad:?}: expected an address problem in words, got {other:?}"),
        }
        assert_eq!(p.address(), "", "a refused address changes nothing: {bad:?}");
        assert!(!p.has_token(), "a refused save keeps no token: {bad:?}");
    }
    // a good one is cleaned, kept and read back
    let kept = p.save_connection("  http://Consul.Local:8500/ ", "").expect("a plain address is saved");
    assert!(kept.starts_with("http://") && !kept.ends_with('/') && !kept.contains(' ') && kept.to_ascii_lowercase().contains("consul.local:8500"), "the saved address is cleaned: {kept:?}");
    assert_eq!(p.address(), kept, "the address reads back as returned");
    assert!(!p.has_token(), "no token was given");
    // a token goes to the vault; an empty one keeps it
    p.save_connection(&kept, "s3cret-token").expect("a token is kept");
    assert!(p.has_token(), "the token is kept");
    p.save_connection("https://consul.example", "").expect("a new address with no new token");
    assert_eq!(p.address(), "https://consul.example", "the new address replaces the old");
    assert!(p.has_token(), "an empty token keeps the old one");
}

/// THE MODEL LIST of the assistant port, the "Try without a key" half (Lane K2). Promises: every model has an id and a label and ids are not repeated; the roles have the same; the keyless rows
/// (id starts with `keyless/`) are there, say the group the chooser draws them in as their provider, have a name of their own, need no sign-in, and, while the person has not agreed to
/// their service, say in their cost words that a yes is needed (they never say the service is on); the label of a row says its name and its group; no row of another provider uses the
/// keyless id prefix.
pub fn keyless_models_contract<P: crate::assistant::AssistantPort>(p: &mut P) {
    use crate::assistant::{COST_ON, KEYLESS_GROUP, KEYLESS_PREFIX};
    let rows = p.models();
    assert!(!rows.is_empty(), "the list has rows");
    let mut seen = std::collections::BTreeSet::new();
    for r in &rows {
        assert!(!r.id.is_empty() && !r.label.is_empty(), "a model has an id and a label: {r:?}");
        assert!(seen.insert(r.id.clone()), "model ids are not repeated: {}", r.id);
    }
    let mut roles = std::collections::BTreeSet::new();
    for r in p.roles() {
        assert!(!r.id.is_empty() && !r.label.is_empty() && roles.insert(r.id.clone()), "a role has an id and a label, once: {r:?}");
    }
    let keyless: Vec<_> = rows.iter().filter(|r| r.id.starts_with(KEYLESS_PREFIX)).collect();
    assert!(!keyless.is_empty(), "the list offers the keyless rows");
    for r in &keyless {
        assert!(r.id.len() > KEYLESS_PREFIX.len(), "a keyless id says which service: {:?}", r.id);
        assert_eq!(r.provider, KEYLESS_GROUP, "keyless: the group the chooser draws it in: {r:?}");
        assert!(!r.name.is_empty() && r.label.contains(&r.name) && r.label.contains(KEYLESS_GROUP), "keyless: the label says the name and the group: {r:?}");
        assert!(!r.sign_in, "keyless: no sign-in: {r:?}");
        assert!(!r.cost.is_empty() && !r.cost.starts_with(COST_ON), "keyless: before the yes the cost words ask for it and never say the service is on: {r:?}");
    }
    for r in rows.iter().filter(|r| r.provider == KEYLESS_GROUP) {
        assert!(r.id.starts_with(KEYLESS_PREFIX), "only keyless rows are in the keyless group: {r:?}");
    }
}

/// Answer a question that is waiting with yes.
fn ask_yes_call(p: &mut dyn FilesPort, call: &str) -> Result<String, FilesError> {
    p.decide(call, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keyless_models_contract_holds_for_the_scripted_assistant() {
        keyless_models_contract(&mut crate::assistant::ScriptedAssistant::new(Vec::new()).with_keyless_rows());
    }

    #[test]
    fn the_mesh_contract_holds_for_the_in_memory_mesh() {
        mesh_contract(&mut crate::mesh::MemMesh::new(""));
    }

    #[test]
    fn the_open_address_contract_holds_for_the_in_memory_port() {
        open_address_contract(&mut crate::openaddress::MemOpenAddress::new(), "widgets");
    }

    #[test]
    fn the_scope_contract_holds_for_the_in_memory_own_folder() {
        use crate::filesscope::MemScopedFiles;
        scope_contract(&mut MemScopedFiles::new("notes", false), "notes", &mut |p, path, text| p.put_home(path, text), &mut |p| p.revoke_all());
    }

    #[test]
    fn the_builtin_scope_contract_holds_for_the_in_memory_own_folder() {
        use crate::filesscope::MemScopedFiles;
        scope_builtin_contract(&mut MemScopedFiles::new("files", true), "files", &mut |p, path, text| p.put_home(path, text), &mut |p| p.revoke_all());
    }

    #[test]
    fn the_learn_contract_holds_for_the_in_memory_study_store() {
        use crate::learn::{LearnPort, Plan, Question, Quiz, Session};
        let m = crate::learn::MemLearn::empty();
        let (a, b) = (m.clone(), m.clone());
        let mut n = 0;
        let mut n2 = 0;
        learn_contract(
            &mut m.clone(),
            &mut |_, topic| {
                n += 1;
                let qn = |t: &str, opts: &[&str], answer: usize| Question { text: t.into(), options: opts.iter().map(|s| s.to_string()).collect(), answer, explanation: "because".into(), flagged: false };
                let mut all = a.clone().quizzes();
                let id = format!("q{n}");
                all.push(Quiz { id: id.clone(), topic: topic.into(), created: 1, questions: vec![qn("one?", &["A1", "B1", "C1"], 1), qn("two?", &["A2", "B2"], 0), qn("three?", &["A3", "B3", "C3"], 2)], attempts: vec![], progress: vec![] });
                a.set_quizzes(all);
                id
            },
            &mut |_, topic, count| {
                n2 += 1;
                let mut all = b.clone().plans();
                let id = format!("p{n2}");
                let sessions = (0..count).map(|i| Session { date: format!("2026-12-0{}", i + 1), time: "18:00".into(), minutes: 30, title: format!("Lesson {}", i + 1), notes: String::new(), done: false }).collect();
                all.push(Plan { id: id.clone(), topic: topic.into(), created: 1, unit: "days".into(), count: count as u32, every: "daily".into(), sessions, events: vec![] });
                b.set_plans(all);
                id
            },
        );
    }

    #[test]
    fn the_radio_contract_holds_for_the_in_memory_radio() {
        let m = crate::radio::MemRadio::new();
        let (a, b) = (m.clone(), m.clone());
        radio_contract(&mut m.clone(), &mut || a.answer_search(vec![("Jazz One", "https://jazz.example.org/one.mp3")], None), &mut || b.calls().join("\n"));
    }

    #[test]
    fn the_features_contract_holds_for_the_in_memory_ledger() {
        use crate::features::{CardLine, FeatureDetail, FeatureLine, FeaturesPort, MemFeatures};
        let line = |id: &str, title: &str| FeatureLine { id: id.into(), title: title.into(), branch: format!("b/{id}"), merge: "open".into(), agent: "claude-code".into(), state: "running".into(), ..Default::default() };
        features_contract(
            &mut MemFeatures::new(),
            &mut |m, id, title| m.put(FeatureDetail { line: line(id, title), summary: "s".into(), ..Default::default() }),
            &mut |m| {
                let ids: Vec<(String, String)> = m.list().unwrap().into_iter().map(|l| (l.id, l.title)).collect();
                m.set_card(ids.into_iter().map(|(feature, title)| CardLine { feature, title, agent: "claude-code".into(), cause: "power cut".into(), how: "starts again from the saved plan step".into() }).collect());
            },
        );
    }

    #[test]
    fn the_firewall_contract_holds_for_the_in_memory_firewall() {
        use crate::firewall::{FwFacts, FwStatus, MemFirewall};
        let m = MemFirewall::new(FwFacts::plain_on());
        let (a, b, c) = (m.clone(), m.clone(), m.clone());
        let mut seen = 0;
        firewall_contract(
            &mut m.clone(),
            &mut |n, waiting| a.set_facts(FwFacts { status: if waiting { FwStatus::Pending { secs_left: 60 } } else { FwStatus::On }, open_rules: n, ..FwFacts::plain_on() }),
            &mut || {
                let now = b.opened();
                let was = std::mem::replace(&mut seen, now);
                now > was
            },
            &mut || c.audit().into_iter().map(|(a, d)| format!("{a} {d}\n")).collect(),
        );
    }

    #[test]
    fn the_rag_contract_holds_for_the_in_memory_knowledge_base() {
        let m = crate::rag::MemRag::empty();
        let (a, b, c) = (m.clone(), m.clone(), m.clone());
        rag_contract(&mut m.clone(), false, &mut |shared, name, text| a.seed_file(shared, name, text), &mut |shared, name| b.file_exists(shared, name), &mut || c.audit_text());
    }

    #[test]
    fn the_disks_contract_holds_for_the_in_memory_disks() {
        let m = crate::disks::MemDisks::new();
        let m2 = m.clone();
        disks_contract(&mut m.clone(), &mut || m2.audit().into_iter().map(|(a, d)| format!("{a} {d}\n")).collect());
    }

    #[test]
    fn the_drives_contract_holds_for_the_in_memory_drives() {
        drives_contract(&mut crate::filesdrives::MemDrives::new(), &["nvme0n1", "sda_system"]);
    }

    use crate::files::MemFiles;
    use crate::inbox::MemInbox;
    use crate::ports::MemStorage;

    /// The contracts run against the fakes. Red here means the CONTRACT is wrong (or the fake is); the real runs are in the crates that own the real ports.
    #[test]
    fn the_files_contract_holds_for_the_in_memory_home() {
        files_contract(&mut MemFiles::new(), "", &mut |m, p, t| m.put(p, t));
    }

    #[test]
    fn the_storage_contract_holds_for_the_in_memory_storage() {
        storage_contract(&mut MemStorage::default());
    }

    #[test]
    fn the_runlog_contract_holds_for_the_in_memory_run_log() {
        use crate::runlog::{Integrity, MemRunLog, RunEvent, RunLog};
        let m = MemRunLog::new();
        m.set_now(1_000_000);
        runlog_contract(&mut m.clone(), &mut |p, id, started, prompt| {
            let _ = p;
            m.add_run(started, "completed", None, RunLog { id: id.into(), prompt: prompt.into(), events: vec![RunEvent::Final { text: "done".into() }] }, Integrity::Verified);
        });
    }

    #[test]
    fn the_inbox_notes_contract_holds_for_the_in_memory_inbox() {
        let m = MemInbox::empty();
        inbox_notes_contract(&mut m.clone(), &mut |_, kind, title, source, age| {
            let at = crate::inbox::DEMO_NOW - age;
            m.add_note_at(kind, title, "", source, None, at);
        });
    }

    #[test]
    fn the_chat_desk_contract_holds_for_the_in_memory_desk() {
        let m = crate::chatdesk::MemChatDesk::new();
        chat_desk_contract(&mut m.clone(), &mut |_, id, started, prompt, answer| m.add_run_at(id, "completed", prompt, started, 0, &[&format!("you: {prompt}"), answer]));
    }

    #[test]
    fn the_inbox_tasks_contract_holds_for_the_in_memory_inbox() {
        inbox_tasks_contract(&mut MemInbox::empty());
    }
}
