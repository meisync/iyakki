//! One issue report: what the tester did, expected and saw, how bad it is, the environment the app was in and the last events it was given. It is
//! written as one JSON file and one Markdown file (same name, two endings) through the [`crate::port::ReportPort`], and read back by the Reports page and
//! by the chat tool `widgets_reports`. The JSON is written and read here (a small reader of exactly what this module writes, plus any JSON that has
//! the same fields), so the app needs no library for it.

use std::fmt::Write as _;

/// How many of the last events a report carries.
pub const EVENTS_IN_REPORT: usize = 30;
/// The most characters one text field of a report keeps (the file stays far below the port's limits).
pub const MAX_FIELD: usize = 2000;

pub const SEVERITIES: [&str; 4] = ["Blocker", "Major", "Minor", "Cosmetic"];

/// Where and how the app ran when the report was made (attached by the app, never typed).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Environment {
    pub pane_w: u32,
    pub pane_h: u32,
    pub text_scale: f32,
    pub look: String,
    /// `touch` or `mouse`.
    pub input: String,
    pub app_version: String,
    pub sdk_version: u32,
    /// `device shell`, `client`, `browser preview` or `test`.
    pub host: String,
    /// What the bench's own switches were: the state, the text size, the look and the width of the sample.
    pub sample: String,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Report {
    /// The file name without the ending: `2026-11-27-1`.
    pub id: String,
    pub date: String,
    pub component: String,
    pub did: String,
    pub expected: String,
    pub happened: String,
    pub severity: String,
    pub env: Environment,
    pub events: Vec<String>,
}

/// Cut a field to [`MAX_FIELD`] characters (on a character, never inside one) and drop control characters but the line break.
pub fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control() || *c == '\n').take(MAX_FIELD).collect()
}

fn esc(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn num(v: f32) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i64)
    } else {
        format!("{v}")
    }
}

impl Report {
    pub fn to_json(&self) -> String {
        let mut o = String::from("{\n");
        let field = |o: &mut String, k: &str, v: &str, last: bool| {
            let _ = write!(o, "  \"{k}\": ");
            esc(v, o);
            o.push_str(if last { "\n" } else { ",\n" });
        };
        field(&mut o, "id", &self.id, false);
        field(&mut o, "date", &self.date, false);
        field(&mut o, "component", &self.component, false);
        field(&mut o, "severity", &self.severity, false);
        field(&mut o, "did", &self.did, false);
        field(&mut o, "expected", &self.expected, false);
        field(&mut o, "happened", &self.happened, false);
        let e = &self.env;
        o.push_str("  \"environment\": {\n");
        let _ = writeln!(o, "    \"pane_w\": {},\n    \"pane_h\": {},\n    \"text_scale\": {},", e.pane_w, e.pane_h, num(e.text_scale));
        for (k, v) in [("look", &e.look), ("input", &e.input), ("app_version", &e.app_version)] {
            let _ = write!(o, "    \"{k}\": ");
            esc(v, &mut o);
            o.push_str(",\n");
        }
        let _ = writeln!(o, "    \"sdk_version\": {},", e.sdk_version);
        for (k, v, last) in [("host", &e.host, false), ("sample", &e.sample, true)] {
            let _ = write!(o, "    \"{k}\": ");
            esc(v, &mut o);
            o.push_str(if last { "\n" } else { ",\n" });
        }
        o.push_str("  },\n  \"events\": [");
        for (i, ev) in self.events.iter().enumerate() {
            o.push_str(if i == 0 { "\n    " } else { ",\n    " });
            esc(ev, &mut o);
        }
        o.push_str(if self.events.is_empty() { "]\n}\n" } else { "\n  ]\n}\n" });
        o
    }

    pub fn to_markdown(&self) -> String {
        let e = &self.env;
        let mut o = String::new();
        let _ = writeln!(o, "# {} ({})\n", one_line(&self.component), self.severity);
        let _ = writeln!(o, "Report {} on {}.\n", self.id, self.date);
        let _ = writeln!(o, "## What I did\n\n{}\n", or_none(&self.did));
        let _ = writeln!(o, "## What I expected\n\n{}\n", or_none(&self.expected));
        let _ = writeln!(o, "## What happened\n\n{}\n", or_none(&self.happened));
        let _ = writeln!(o, "## Environment\n");
        let _ = writeln!(o, "- Pane: {} x {}", e.pane_w, e.pane_h);
        let _ = writeln!(o, "- Text scale: {}x", num(e.text_scale));
        let _ = writeln!(o, "- Look: {}", e.look);
        let _ = writeln!(o, "- Input: {}", e.input);
        let _ = writeln!(o, "- App version: {}", e.app_version);
        let _ = writeln!(o, "- SDK version: {}", e.sdk_version);
        let _ = writeln!(o, "- Host: {}", e.host);
        let _ = writeln!(o, "- Bench switches: {}\n", e.sample);
        let _ = writeln!(o, "## Last events ({})\n", self.events.len());
        o.push_str("```\n");
        for ev in &self.events {
            let _ = writeln!(o, "{ev}");
        }
        o.push_str("```\n");
        o
    }

    pub fn from_json(text: &str) -> Result<Report, String> {
        let v = Json::parse(text)?;
        let s = |k: &str| v.get(k).and_then(Json::as_str).unwrap_or("").to_string();
        let env = v.get("environment");
        let es = |k: &str| env.and_then(|e| e.get(k)).and_then(Json::as_str).unwrap_or("").to_string();
        let en = |k: &str| env.and_then(|e| e.get(k)).and_then(Json::as_num).unwrap_or(0.0);
        Ok(Report {
            id: s("id"),
            date: s("date"),
            component: s("component"),
            did: s("did"),
            expected: s("expected"),
            happened: s("happened"),
            severity: s("severity"),
            env: Environment {
                pane_w: en("pane_w") as u32,
                pane_h: en("pane_h") as u32,
                text_scale: en("text_scale") as f32,
                look: es("look"),
                input: es("input"),
                app_version: es("app_version"),
                sdk_version: en("sdk_version") as u32,
                host: es("host"),
                sample: es("sample"),
            },
            events: match v.get("events") {
                Some(Json::Arr(a)) => a.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
                _ => Vec::new(),
            },
        })
    }
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn or_none(s: &str) -> String {
    if s.trim().is_empty() {
        "(nothing written)".into()
    } else {
        s.trim().to_string()
    }
}

/// The name for the next report of `date` given the names kept: `2026-11-27-3` when `-1` and `-2` are there.
pub fn next_id(date: &str, kept: &[String]) -> String {
    let prefix = format!("{}{date}-", crate::port::REPORTS_DIR);
    let last = kept.iter().filter_map(|n| n.strip_prefix(&prefix)).filter_map(|r| r.strip_suffix(".json")).filter_map(|n| n.parse::<u32>().ok()).max().unwrap_or(0);
    format!("{date}-{}", last + 1)
}

/// The ids of the reports among the names kept (those that have a JSON file), newest first (by date, then by number).
pub fn report_ids(kept: &[String]) -> Vec<String> {
    let mut ids: Vec<(String, u32, String)> = kept
        .iter()
        .filter_map(|n| n.strip_prefix(crate::port::REPORTS_DIR))
        .filter_map(|r| r.strip_suffix(".json"))
        .map(|id| {
            let (d, n) = id.rsplit_once('-').unwrap_or((id, "0"));
            (d.to_string(), n.parse().unwrap_or(0), id.to_string())
        })
        .collect();
    ids.sort();
    ids.reverse();
    ids.into_iter().map(|(_, _, id)| id).collect()
}

// ---- a small JSON reader -----------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    pub fn get(&self, k: &str) -> Option<&Json> {
        match self {
            Json::Obj(o) => o.iter().find(|(n, _)| n == k).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_num(&self) -> Option<f64> {
        match self {
            Json::Num(n) => Some(*n),
            _ => None,
        }
    }

    /// Read one JSON value (nothing but spaces may follow it). Nesting is limited, so a hostile file cannot run the stack out.
    pub fn parse(text: &str) -> Result<Json, String> {
        let mut p = Parser { s: text.chars().collect(), i: 0 };
        let v = p.value(0)?;
        p.ws();
        if p.i < p.s.len() {
            return Err(format!("unexpected text at character {}", p.i));
        }
        Ok(v)
    }
}

struct Parser {
    s: Vec<char>,
    i: usize,
}

const MAX_NEST: usize = 16;

impl Parser {
    fn ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_whitespace() {
            self.i += 1;
        }
    }

    fn eat(&mut self, c: char) -> Result<(), String> {
        self.ws();
        if self.s.get(self.i) == Some(&c) {
            self.i += 1;
            Ok(())
        } else {
            Err(format!("expected `{c}` at character {}", self.i))
        }
    }

    fn word(&mut self, w: &str, v: Json) -> Result<Json, String> {
        if self.s[self.i..].iter().take(w.len()).collect::<String>() == w {
            self.i += w.len();
            Ok(v)
        } else {
            Err(format!("unexpected text at character {}", self.i))
        }
    }

    fn value(&mut self, depth: usize) -> Result<Json, String> {
        if depth > MAX_NEST {
            return Err("nested too deep".into());
        }
        self.ws();
        match self.s.get(self.i).copied() {
            None => Err("the text ends too soon".into()),
            Some('{') => {
                self.i += 1;
                let mut o = Vec::new();
                self.ws();
                if self.s.get(self.i) == Some(&'}') {
                    self.i += 1;
                    return Ok(Json::Obj(o));
                }
                loop {
                    self.ws();
                    let k = self.string()?;
                    self.eat(':')?;
                    o.push((k, self.value(depth + 1)?));
                    self.ws();
                    match self.s.get(self.i) {
                        Some(',') => self.i += 1,
                        Some('}') => {
                            self.i += 1;
                            return Ok(Json::Obj(o));
                        }
                        _ => return Err(format!("expected `,` or `}}` at character {}", self.i)),
                    }
                }
            }
            Some('[') => {
                self.i += 1;
                let mut a = Vec::new();
                self.ws();
                if self.s.get(self.i) == Some(&']') {
                    self.i += 1;
                    return Ok(Json::Arr(a));
                }
                loop {
                    a.push(self.value(depth + 1)?);
                    self.ws();
                    match self.s.get(self.i) {
                        Some(',') => self.i += 1,
                        Some(']') => {
                            self.i += 1;
                            return Ok(Json::Arr(a));
                        }
                        _ => return Err(format!("expected `,` or `]` at character {}", self.i)),
                    }
                }
            }
            Some('"') => Ok(Json::Str(self.string()?)),
            Some('t') => self.word("true", Json::Bool(true)),
            Some('f') => self.word("false", Json::Bool(false)),
            Some('n') => self.word("null", Json::Null),
            Some(c) if c == '-' || c.is_ascii_digit() => {
                let st = self.i;
                while self.i < self.s.len() && (self.s[self.i].is_ascii_digit() || matches!(self.s[self.i], '-' | '+' | '.' | 'e' | 'E')) {
                    self.i += 1;
                }
                let t: String = self.s[st..self.i].iter().collect();
                t.parse::<f64>().map(Json::Num).map_err(|_| format!("`{t}` is not a number"))
            }
            Some(c) => Err(format!("unexpected `{c}` at character {}", self.i)),
        }
    }

    fn string(&mut self) -> Result<String, String> {
        self.ws();
        if self.s.get(self.i) != Some(&'"') {
            return Err(format!("expected a string at character {}", self.i));
        }
        self.i += 1;
        let mut out = String::new();
        while let Some(&c) = self.s.get(self.i) {
            self.i += 1;
            match c {
                '"' => return Ok(out),
                '\\' => {
                    let e = self.s.get(self.i).copied().ok_or("the text ends inside a string")?;
                    self.i += 1;
                    match e {
                        'n' => out.push('\n'),
                        'r' => out.push('\r'),
                        't' => out.push('\t'),
                        'b' => out.push('\u{8}'),
                        'f' => out.push('\u{c}'),
                        '/' | '\\' | '"' => out.push(e),
                        'u' => {
                            let hex: String = self.s.get(self.i..self.i + 4).ok_or("a \\u escape is cut short")?.iter().collect();
                            self.i += 4;
                            let n = u32::from_str_radix(&hex, 16).map_err(|_| "a \\u escape is not hex")?;
                            out.push(char::from_u32(n).unwrap_or('\u{fffd}'));
                        }
                        other => return Err(format!("`\\{other}` is not an escape")),
                    }
                }
                c => out.push(c),
            }
        }
        Err("the text ends inside a string".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Report {
        Report {
            id: "2026-11-27-1".into(),
            date: "2026-11-27".into(),
            component: "ListView".into(),
            did: "Typed \"sec\\ret\" and\nthen a tab\t and an emoji \u{1F600}".into(),
            expected: "the row opens".into(),
            happened: "nothing".into(),
            severity: "Major".into(),
            env: Environment { pane_w: 800, pane_h: 480, text_scale: 1.5, look: "Dark".into(), input: "touch".into(), app_version: "0.1.0".into(), sdk_version: 1, host: "test".into(), sample: "state Many, text host".into() },
            events: vec!["tap (1, 2)".into(), "key \"Enter\"".into()],
        }
    }

    #[test]
    fn a_report_round_trips_through_json_with_quotes_breaks_and_non_ascii() {
        let r = sample();
        let back = Report::from_json(&r.to_json()).unwrap();
        assert_eq!(back, r);
    }

    #[test]
    fn the_markdown_has_every_part_and_the_environment() {
        let md = sample().to_markdown();
        for part in ["# ListView (Major)", "## What I did", "## What I expected", "## What happened", "## Environment", "- Pane: 800 x 480", "- Text scale: 1.5x", "- Input: touch", "- Host: test", "## Last events (2)", "tap (1, 2)"] {
            assert!(md.contains(part), "{part} is in the markdown:\n{md}");
        }
        assert!(md.contains("sec\\ret"), "the tester's own text is kept as typed");
        let mut empty = sample();
        empty.did = "  ".into();
        assert!(empty.to_markdown().contains("(nothing written)"));
    }

    #[test]
    fn the_reader_refuses_broken_and_too_deep_text_without_a_panic() {
        for bad in ["", "{", "{\"a\"}", "[1,", "\"x", "{\"a\":1} x", "tru", &"[".repeat(100), "{\"a\":\"\\q\"}", "\"\\u12\""] {
            assert!(Json::parse(bad).is_err(), "{bad:?}");
        }
        assert_eq!(Json::parse(" [1, -2.5e1, true, null, \"a\"] ").unwrap(), Json::Arr(vec![Json::Num(1.0), Json::Num(-25.0), Json::Bool(true), Json::Null, Json::Str("a".into())]));
    }

    #[test]
    fn the_next_id_counts_up_per_date_and_the_list_is_newest_first() {
        let kept: Vec<String> = ["reports/2026-11-26-9.json", "reports/2026-11-27-1.json", "reports/2026-11-27-1.md", "reports/2026-11-27-2.json", "marks.txt"].iter().map(|s| s.to_string()).collect();
        assert_eq!(next_id("2026-11-27", &kept), "2026-11-27-3");
        assert_eq!(next_id("2026-11-28", &kept), "2026-11-28-1");
        assert_eq!(report_ids(&kept), vec!["2026-11-27-2", "2026-11-27-1", "2026-11-26-9"]);
        let ten: Vec<String> = (1..=10).map(|n| format!("reports/2026-11-27-{n}.json")).collect();
        assert_eq!(report_ids(&ten)[0], "2026-11-27-10", "number order, not text order");
    }

    #[test]
    fn clean_keeps_line_breaks_drops_other_controls_and_cuts_on_a_character() {
        assert_eq!(clean("a\u{7}b\nc"), "ab\nc");
        let long: String = "\u{e9}".repeat(MAX_FIELD + 50);
        assert_eq!(clean(&long).chars().count(), MAX_FIELD);
    }
}
