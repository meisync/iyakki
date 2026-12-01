//! Types moved out of `iyakki_agent::contextintent` (F-SPLIT-03, scripted by dist/split/move_types.py); the agent re-exports them.



use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Intent {
    Add { text: String },
    Forget { query: String },
    Update { query: String, text: String },
    Pin { query: Option<String>, pin: bool },
    List,
}

/// An intent and what is left of the message after it (a task for the model, or nothing).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Detected {
    pub intent: Intent,
    pub rest: String,
}

fn norm(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

const QUESTION_WORDS: [&str; 12] = ["when", "how", "if", "why", "what", "where", "who", "whether", "which", "me", "you", "us"];

fn starts_with_word<'a>(lower: &'a str, w: &str) -> Option<&'a str> {
    let rest = lower.strip_prefix(w)?;
    match rest.chars().next() {
        None => Some(rest),
        Some(c) if !c.is_alphanumeric() && c != '\'' => Some(rest),
        _ => None,
    }
}

/// The rule of an "add" message and the rest: the rule ends at the end of the line or after a full stop that is followed by a new sentence.
fn split_rule(text: &str) -> (String, String) {
    let t = text.trim();
    let first_line_end = t.find('\n').unwrap_or(t.len());
    let line = &t[..first_line_end];
    let mut cut = line.len();
    let b = line.as_bytes();
    for i in 0..b.len().saturating_sub(2) {
        if b[i] == b'.' && b[i + 1] == b' ' && line[i + 2..].chars().next().is_some_and(char::is_uppercase) {
            // "e.g. Foo" and "v1. Next" are not sentence ends: a lower-case letter or digit before the dot, then a capital after, is
            let before = line[..i].chars().last().unwrap_or(' ');
            if before.is_alphanumeric() || before == ')' || before == '`' || before == '"' {
                cut = i + 1;
                break;
            }
        }
    }
    let rule = line[..cut].trim().trim_end_matches('.').trim().to_string();
    let rest = format!("{} {}", line[cut..].trim(), t[first_line_end..].trim()).trim().to_string();
    (rule, rest)
}

const RULE_VERBS: [&str; 24] = ["use", "write", "run", "commit", "edit", "touch", "delete", "keep", "add", "put", "call", "name", "format", "test", "check", "ask", "include", "exclude", "import", "rename", "modify", "push", "deploy", "install"];

fn strip_lead<'a>(s: &'a str, leads: &[&str]) -> &'a str {
    let l = s.to_lowercase();
    for p in leads {
        if l.starts_with(p) {
            return s[p.len()..].trim_start();
        }
    }
    s
}

/// The words that name an entry: the query without the filler words around it.
fn clean_query(q: &str) -> String {
    const JUNK: [&str; 18] = ["the", "that", "our", "about", "note", "notes", "entry", "entries", "context", "project", "rule", "please", "from", "in", "to", "a", "an", "this"];
    q.to_lowercase().split(|c: char| !c.is_alphanumeric() && c != '-' && c != '.' && c != '/' && c != '_').filter(|w| !w.is_empty() && !JUNK.contains(w)).collect::<Vec<_>>().join(" ")
}

/// Does the text of a message ask to change the context? None for anything else. Pure: it touches no file, so the UI program reads a message itself.
pub fn detect(text: &str) -> Option<Detected> {
    let t = text.trim();
    if t.is_empty() || t.len() > 4000 {
        return None;
    }
    let mut lower = t.to_lowercase().replace('\u{2019}', "'");
    let mut body = t.to_string();
    // a polite or connecting start
    for p in ["please ", "pls ", "hey ", "ok ", "okay ", "and ", "also ", "ok, ", "okay, ", "so "] {
        if lower.starts_with(p) {
            lower = lower[p.len()..].to_string();
            body = body[p.len()..].to_string();
        }
    }
    // --- list
    let l = lower.trim_end_matches(['?', '.', '!']).trim();
    for p in ["what is in the context", "what's in the context", "what is in the project context", "what's in the project context", "what is in the notes", "what's in the notes", "what is in context", "what do you remember about this project", "show the context", "show me the context", "show the project context", "show me the project context", "list the context", "list context", "list the project context", "show the notes", "list the notes", "show context", "what is the project context", "what's the project context"] {
        if l == p {
            return Some(Detected { intent: Intent::List, rest: String::new() });
        }
    }
    // --- forget / remove / archive
    for (w, needs_from) in [("forget", false), ("remove", true), ("delete", true), ("archive", false), ("drop", true)] {
        if let Some(rest) = starts_with_word(&lower, w) {
            let off = lower.len() - rest.len();
            let r = body[off..].trim().trim_end_matches(['.', '!']).to_string();
            let rl = r.to_lowercase();
            if r.is_empty() || r.contains('?') || matches!(rl.as_str(), "it" | "about it" | "everything" | "all") {
                return None;
            }
            // "remove the pnpm note from the context", "delete the X entry": the topic is what is named
            let mut q = rl.clone();
            for suffix in [" from the project context", " from the context", " from context", " from the notes", " from notes", " in the context", " from the project notes"] {
                if let Some(x) = q.strip_suffix(suffix) {
                    q = x.to_string();
                }
            }
            let mentions = q != rl || rl.contains(" note") || rl.contains(" entry") || rl.contains("context") || rl.contains(" rule");
            if needs_from && !mentions {
                return None;
            }
            if w == "archive" && !mentions {
                return None;
            }
            let q = clean_query(&q);
            if q.is_empty() && !matches!(rl.as_str(), "that" | "this" | "that one" | "this one") {
                return None;
            }
            // only the first sentence is the request
            let (first, rest_msg) = split_rule(&q);
            let _ = first;
            return Some(Detected { intent: Intent::Forget { query: clean_query(&q) }, rest: rest_msg });
        }
    }
    // --- update / change
    for w in ["update", "change", "correct"] {
        if let Some(rest) = starts_with_word(&lower, w) {
            let off = lower.len() - rest.len();
            let r = body[off..].trim().to_string();
            let rl = r.to_lowercase();
            let rl2 = rl.trim_start_matches("the ").trim_start_matches("our ");
            let kind_word = ["project context", "context", "notes", "note", "entry"].iter().find(|k| rl2.starts_with(*k) || rl2.contains(&format!(" {k}")));
            if kind_word.is_none() {
                return None;
            }
            // "<the> context about the DB: it is Postgres 16 now" / "the DB note: ..." / "the DB note to say ..."
            let (topic_part, new_text) = if let Some(i) = r.find(':') {
                (r[..i].to_string(), r[i + 1..].trim().to_string())
            } else if let Some(i) = rl.find(" to say ").or_else(|| rl.find(" to read ")).or_else(|| rl.find(" to be ")) {
                let skip_len = if rl[i..].starts_with(" to be ") { 7 } else { 8 };
                (r[..i].to_string(), r[(i + skip_len).min(r.len())..].trim().to_string())
            } else if let Some(i) = r.find(" - ") {
                (r[..i].to_string(), r[i + 3..].trim().to_string())
            } else {
                return None;
            };
            let mut topic = topic_part.to_lowercase();
            for junk in ["project context", "the context", "context", "the notes", "notes", "note", "entry", "about", "regarding", "on", "for", "the", "our", "that says", "that"] {
                topic = topic.split_whitespace().filter(|x| *x != junk).collect::<Vec<_>>().join(" ");
            }
            let (new_text, rest_msg) = split_rule(&new_text);
            if topic.trim().is_empty() || new_text.is_empty() {
                return None;
            }
            return Some(Detected { intent: Intent::Update { query: topic.trim().to_string(), text: new_text }, rest: rest_msg });
        }
    }
    // --- pin / unpin
    for (w, pin) in [("unpin", false), ("pin", true)] {
        if let Some(rest) = starts_with_word(&lower, w) {
            let off = lower.len() - rest.len();
            let r = body[off..].trim().trim_end_matches(['.', '!']).trim().to_string();
            let rl = r.to_lowercase();
            if r.contains('?') || r.len() > 80 {
                return None;
            }
            if matches!(rl.as_str(), "that" | "this" | "it" | "that one" | "this one" | "that note" | "this note" | "that entry" | "that rule") {
                return Some(Detected { intent: Intent::Pin { query: None, pin }, rest: String::new() });
            }
            // "pin the pnpm note"; a bare "pin x" outside the context is not ours: it must name a note, entry or the context
            let named = rl.contains(" note") || rl.contains(" entry") || rl.contains("context") || rl.contains(" rule");
            if named {
                let q = clean_query(&rl);
                if !q.is_empty() {
                    return Some(Detected { intent: Intent::Pin { query: Some(q), pin }, rest: String::new() });
                }
            }
            return None;
        }
    }
    // --- add
    // "remember ...", "don't forget ...", "note: ...", "add to the context: ...", "context: ...", "from now on ..."
    let starters: [(&str, bool); 8] = [("remember", false), ("don't forget", false), ("do not forget", false), ("note", true), ("context", true), ("from now on", false), ("keep in mind", false), ("never forget", false)];
    for (w, colon_only) in starters {
        if let Some(rest) = starts_with_word(&lower, w) {
            let off = lower.len() - rest.len();
            let after = body[off..].trim_start();
            let has_colon = after.starts_with(':') || after.starts_with('-') && after[1..].starts_with(' ');
            if colon_only && !has_colon {
                return None;
            }
            let after = after.trim_start_matches([':', '-', ',']).trim_start();
            let al2 = after.to_lowercase();
            // "remember when ...", "remember how ...", "remember me?": recollection or a question, not an instruction
            if !colon_only && QUESTION_WORDS.iter().any(|q| starts_with_word(&al2, q).is_some()) {
                return None;
            }
            let after = strip_lead(after, &["that ", "to ", "this: ", "this ", "also "]);
            if after.is_empty() {
                return None;
            }
            let (rule, rest) = split_rule(after);
            if rule.is_empty() || rule.contains('?') {
                return None;
            }
            let rule = if w == "from now on" { format!("From now on {}", rule.trim_start_matches([',', ' '])) } else { rule };
            return Some(Detected { intent: Intent::Add { text: norm(&rule) }, rest });
        }
    }
    for p in ["add to the project context", "add to project context", "add to the context", "add to context", "add this to the project context", "add this to the context", "add to the project notes", "add to the notes", "add it to the context", "put this in the context", "put in the context", "save to the context", "save this to the context", "add a context entry", "add a note to the context"] {
        if let Some(rest) = starts_with_word(&lower, p) {
            let off = lower.len() - rest.len();
            let after = body[off..].trim().trim_start_matches([':', '-', ',']).trim();
            if after.is_empty() {
                return None;
            }
            let (rule, rest_msg) = split_rule(after);
            if rule.is_empty() {
                return None;
            }
            return Some(Detected { intent: Intent::Add { text: norm(&rule) }, rest: rest_msg });
        }
    }
    // a bare rule: the whole message is "never X" / "always X" (one short sentence with an action in it)
    for w in ["never", "always"] {
        if let Some(rest) = starts_with_word(&lower, w) {
            if rest.trim_start().starts_with("mind") || rest.trim_start().starts_with("again") || t.contains('?') || t.contains('\n') || t.len() > 160 {
                return None;
            }
            let has_verb = rest.split(|c: char| !c.is_alphanumeric()).any(|x| RULE_VERBS.contains(&x));
            if has_verb {
                return Some(Detected { intent: Intent::Add { text: norm(t.trim_end_matches('.')) }, rest: String::new() });
            }
        }
    }
    None
}
