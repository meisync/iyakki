//! F-SDK-6202: a typed message to a RUNNING agent without the AI IDE. WHAT: a per-agent message queue file, `<workspace>/.iyakki/board-messages/<agent>.jsonl`, one JSON line per
//! message (`{"at": <seconds>, "text": "..."}`). The Board (or anything that may steer the run) calls [`send`]; the Autopilot calls [`take`] at the START of its next step, gets the
//! messages in the order they were typed and the file is gone, so a message is read once. WHY a file: the run lives in the chat's process and the Board in another; the assignment
//! file already carries the stop request the same way (`assign::Doc::request_stop`), and a queue that nothing reads would be a silent dead end, so the reader is in the same change
//! (`autopilot.rs`, the top of each step). Stricter choices (the plan was silent): the agent key is a plain name (letters, digits, `:`, `-`, `_`, `.`; no `/`, no `..`), a message
//! is at most [`MAX_TEXT`] bytes of text with no control character but a newline, at most [`MAX_QUEUED`] messages wait (the next is refused in words, nothing is dropped silently),
//! the reader hands them to the model as the person's words, cut and quoted, never as an instruction of a tool result. A taken file is claimed by a rename first, so a message sent
//! while the reader reads is kept for the next step. HOW to remove: delete this file, its `mod` line and the call at the top of a step in `autopilot.rs`.

use std::io::Write;
use std::path::{Path, PathBuf};

/// The most bytes of one message.
pub const MAX_TEXT: usize = 2000;
/// The most messages that wait for one agent.
pub const MAX_QUEUED: usize = 20;

fn plain_key(key: &str) -> bool {
    !key.is_empty() && key.len() <= 80 && !key.contains("..") && key.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '-' | '_' | '.'))
}

/// The queue file of an agent (its key is `autopilot:<session>` or a task agent's key); the `:` becomes `_` in the file name.
pub fn path_of(root: &Path, key: &str) -> Option<PathBuf> {
    plain_key(key).then(|| root.join(".iyakki/board-messages").join(format!("{}.jsonl", key.replace(':', "_"))))
}

fn lines(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path).map(|t| t.lines().map(str::to_owned).collect()).unwrap_or_default()
}

/// Runs `f` while holding an exclusive lock (`flock`) on the agent's lock file beside the queue (KI-45902: a message sent while the reader renamed and deleted the file was lost, found by
/// a real run with concurrent senders). The lock file stays; it holds nothing.
fn locked<R>(path: &Path, f: impl FnOnce() -> R) -> Result<R, String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("the message queue could not be reached: {e}"))?;
    }
    let lock = std::fs::OpenOptions::new().create(true).append(true).open(path.with_extension("lock")).map_err(|e| format!("the message queue could not be reached: {e}"))?;
    lock.lock().map_err(|e| format!("the message queue could not be reached: {e}"))?;
    let r = f();
    let _ = lock.unlock();
    Ok(r)
}

/// Leave a message for the running agent `key`. Refused in words: a name that is not plain, an empty or too long text, a control character, a full queue.
pub fn send(root: &Path, key: &str, text: &str, now: i64) -> Result<(), String> {
    let path = path_of(root, key).ok_or("that is not the name of an agent")?;
    let text = text.trim();
    if text.is_empty() {
        return Err("there is nothing to send".into());
    }
    if text.len() > MAX_TEXT {
        return Err(format!("a message is at most {MAX_TEXT} characters"));
    }
    if text.chars().any(|c| c.is_control() && c != '\n') {
        return Err("a message is plain text".into());
    }
    locked(&path, || {
        if lines(&path).len() >= MAX_QUEUED {
            return Err(format!("{MAX_QUEUED} messages already wait for this agent; it has not read them yet"));
        }
        let line = serde_json::json!({"at": now, "text": text}).to_string();
        // one write of one whole line to a file opened for append, under the lock: two senders never interleave inside a line and the reader never takes the file between the open and the write
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path).map_err(|e| format!("the message could not be kept: {e}"))?;
        f.write_all(format!("{line}\n").as_bytes()).map_err(|e| format!("the message could not be kept: {e}"))
    })?
}

/// How many messages wait for the agent `key`.
pub fn waiting(root: &Path, key: &str) -> usize {
    path_of(root, key).map(|p| lines(&p).len()).unwrap_or(0)
}

/// Take the messages that wait for `key`, oldest first, and leave none behind. A line that is not a message is skipped (a file written by hand cannot stop a run).
pub fn take(root: &Path, key: &str) -> Vec<String> {
    let Some(path) = path_of(root, key) else { return vec![] };
    if !path.is_file() {
        return vec![];
    }
    // claim the file first, under the lock: a message sent now starts a new file and is read at the next step
    let claimed = path.with_extension(format!("taken{}", std::process::id()));
    let taken = locked(&path, || std::fs::rename(&path, &claimed).is_ok()).unwrap_or(false);
    if !taken {
        return vec![];
    }
    let out = lines(&claimed)
        .iter()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter_map(|v| v.get("text").and_then(|t| t.as_str()).map(|t| t.chars().take(MAX_TEXT).collect::<String>()))
        .collect();
    let _ = std::fs::remove_file(&claimed);
    out
}

/// The words the Autopilot adds to its next step for the messages it took: the person's own words, quoted and cut, so the model reads them as the person's steering and not as a
/// tool result. Empty when there is none.
pub fn step_text(messages: &[String]) -> String {
    if messages.is_empty() {
        return String::new();
    }
    let mut s = String::from("\nThe person typed this to you from the Board while you worked (their own words; follow them, then continue with the goal):");
    for m in messages {
        s.push_str(&format!("\n- \"{}\"", m.replace('"', "'")));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("iyakki-runmsg-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn messages_are_read_once_in_the_order_typed_and_the_file_is_gone_after() {
        let r = root("order");
        let key = "autopilot:s1";
        assert!(take(&r, key).is_empty(), "nothing waits at first");
        send(&r, key, "use the shared helper", 1).unwrap();
        send(&r, key, "  and skip the docs  ", 2).unwrap();
        assert_eq!(waiting(&r, key), 2);
        assert_eq!(take(&r, key), ["use the shared helper", "and skip the docs"]);
        assert_eq!(waiting(&r, key), 0);
        assert!(take(&r, key).is_empty(), "read once");
        // another agent's queue is its own
        send(&r, "autopilot:s2", "other", 3).unwrap();
        assert!(take(&r, key).is_empty());
        assert_eq!(take(&r, "autopilot:s2"), ["other"]);
    }

    #[test]
    fn a_bad_name_an_empty_or_long_or_control_text_and_a_full_queue_are_refused_in_words() {
        let r = root("refuse");
        for bad in ["", "../x", "a/b", "a b", "x..y"] {
            assert!(send(&r, bad, "hi", 1).is_err(), "{bad:?}");
            assert!(path_of(&r, bad).is_none());
        }
        assert!(send(&r, "k", "   ", 1).unwrap_err().contains("nothing to send"));
        assert!(send(&r, "k", &"x".repeat(MAX_TEXT + 1), 1).unwrap_err().contains("at most"));
        assert!(send(&r, "k", "a\u{7}b", 1).unwrap_err().contains("plain text"));
        for i in 0..MAX_QUEUED {
            send(&r, "k", &format!("m{i}"), 1).unwrap();
        }
        let e = send(&r, "k", "one more", 1).unwrap_err();
        assert!(e.contains("already wait"), "{e}");
        assert_eq!(waiting(&r, "k"), MAX_QUEUED, "nothing was dropped");
        assert_eq!(take(&r, "k").len(), MAX_QUEUED);
    }

    #[test]
    fn a_line_that_is_not_a_message_is_skipped_and_the_step_text_quotes_the_persons_words() {
        let r = root("skip");
        let p = path_of(&r, "k").unwrap();
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, "not json\n{\"at\":1}\n{\"at\":2,\"text\":\"say \\\"hi\\\"\"}\n").unwrap();
        let got = take(&r, "k");
        assert_eq!(got, ["say \"hi\""]);
        let t = step_text(&got);
        assert!(t.contains("person typed this to you from the Board") && t.contains("- \"say 'hi'\""), "{t}");
        assert_eq!(step_text(&[]), "");
    }
}
