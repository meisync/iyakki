//! The phone's FEATURE BROWSER (EXPERIMENTAL; F-MOB-183..187; docs/development/MOBILE-CLIENT-PLAN.md section 18): the computer's feature matrix
//! (FEATURES.md) as pages of rows the phone can filter, one row's detail (status in plain words, Impl and Test, Manual, the tests named, the
//! notes), and Run or Open on a row where the core offers a call for it. The phone only asks: `features.page` and `features.row` under
//! `work.read`, `features.act` under `work.control`. The matrix text comes from the computer's port; this file parses it, filters, pages and words.
//! Nothing here has a socket, a file or a clock.

use crate::scope::{Scope, ScopeSet};
use crate::wire::{cells, num, row, word, Answer, Call, CODE_BAD, CODE_REFUSED, CODE_SCOPE, CODE_UNAVAILABLE, CODE_UNKNOWN};
use iyakki_ui_sdk::work::WorkError;
use std::collections::BTreeMap;

/// Rows in one page of the list, the longest title in a page row and the most characters of notes in a detail.
pub const PAGE: usize = 50;
pub const MAX_TITLE: usize = 160;
pub const MAX_NOTES: usize = 2000;

pub const FEATURE_CALLS: [(&str, Scope); 3] = [("features.page", Scope::WorkRead), ("features.row", Scope::WorkRead), ("features.act", Scope::WorkControl)];

const STATUSES: [&str; 4] = ["planned", "partial", "done", "deprecated"];

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Feature {
    pub id: String,
    pub title: String,
    pub phase: String,
    pub status: String,
    pub pri: String,
    pub implp: u32,
    pub testp: u32,
    pub manual: String,
    pub tests: Vec<String>,
    pub notes: String,
}

fn is_pri(s: &str) -> bool {
    s.len() == 2 && s.starts_with('P') && s.as_bytes()[1].is_ascii_digit()
}

fn parse_row(line: &str) -> Option<Feature> {
    let t = line.trim();
    if !t.starts_with("| F-") || !t.ends_with('|') {
        return None;
    }
    let c: Vec<&str> = t[1..t.len() - 1].split('|').map(|x| x.trim()).collect();
    // the status word is found from the left after the title, so a bar inside a title does not move the columns
    let s = (3..c.len().saturating_sub(5)).find(|&i| STATUSES.contains(&c[i]) && is_pri(c[i + 1]))?;
    let (i, t) = c[s + 2].split_once('/').map(|(a, b)| (a.trim().parse().unwrap_or(0), b.trim().parse().unwrap_or(0)))?;
    let tests: Vec<String> = c[s + 4].split("<br>").map(|x| x.trim().trim_matches('`').to_string()).filter(|x| !x.is_empty() && x != "—").collect();
    Some(Feature { id: c[0].to_string(), title: c[1..s - 1].join(" | "), phase: c[s - 1].to_string(), status: c[s].to_string(), pri: c[s + 1].to_string(), implp: i, testp: t, manual: c[s + 3].to_string(), tests, notes: c[s + 5..].join(" | ") })
}

/// The rows of a feature matrix text; every line that is not a row is skipped.
pub fn parse_matrix(text: &str) -> Vec<Feature> {
    text.lines().filter_map(parse_row).collect()
}

/// The status and the numbers in a sentence a person reads.
pub fn status_words(f: &Feature) -> String {
    let mut w = match f.status.as_str() {
        "planned" => "Planned: not built.".to_string(),
        "partial" => format!("Partly built: code {}, tested {}.", f.implp, f.testp),
        "done" => format!("Done: code {}, tested {}.", f.implp, f.testp),
        "deprecated" => "Retired: no longer used.".to_string(),
        other => format!("Status {other}."),
    };
    if f.manual == "needed" {
        w.push_str(" Needs a person to try it.");
    }
    w
}

/// A filter of the list. An empty field matches everything.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Query {
    pub status: String,
    /// The area as the id's leading words: `F-MOB` matches `F-MOB-14`, `F-MO` matches nothing.
    pub area: String,
    /// Words in the id or the title, without regard to case.
    pub text: String,
    pub manual_needed: bool,
}

impl Query {
    pub fn matches(&self, f: &Feature) -> bool {
        (self.status.is_empty() || f.status == self.status)
            && (self.area.is_empty() || f.id.strip_prefix(self.area.as_str()).map_or(false, |r| r.starts_with('-')))
            && (!self.manual_needed || f.manual == "needed")
            && (self.text.is_empty() || {
                let t = self.text.to_lowercase();
                f.id.to_lowercase().contains(&t) || f.title.to_lowercase().contains(&t)
            })
    }

    pub fn apply<'a>(&self, rows: &'a [Feature]) -> Vec<&'a Feature> {
        rows.iter().filter(|f| self.matches(f)).collect()
    }
}

fn cut(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        s.chars().take(n).collect::<String>() + "…"
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct PageRow {
    pub id: String,
    pub title: String,
    pub status: String,
    pub implp: u32,
    pub testp: u32,
    pub manual: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Page {
    pub total: usize,
    pub offset: usize,
    pub rows: Vec<PageRow>,
}

pub fn page_body(rows: &[&Feature], offset: usize) -> Vec<String> {
    let mut out = vec![row(&[rows.len().to_string(), offset.to_string()])];
    out.extend(rows.iter().skip(offset).take(PAGE).map(|f| row(&[f.id.clone(), cut(&f.title, MAX_TITLE), f.status.clone(), f.implp.to_string(), f.testp.to_string(), f.manual.clone()])));
    out
}

pub fn page_read(body: &[String]) -> Page {
    let head = body.first().map(|l| cells(l)).unwrap_or_default();
    let rows = body.iter().skip(1).take(PAGE).map(|l| cells(l)).filter(|c| !word(c, 0).is_empty()).map(|c| PageRow { id: word(&c, 0), title: word(&c, 1), status: word(&c, 2), implp: num(&c, 3), testp: num(&c, 4), manual: word(&c, 5) }).collect();
    Page { total: num(&head, 0), offset: num(&head, 1), rows }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct RowDetail {
    pub id: String,
    pub title: String,
    pub status: String,
    pub implp: u32,
    pub testp: u32,
    pub manual: String,
    pub words: String,
    /// The label of the button the phone shows, or empty when the core offers no call for this row.
    pub action: String,
    pub notes: String,
    pub tests: Vec<String>,
}

pub fn row_body(f: &Feature, action: &str) -> Vec<String> {
    let mut out = vec![row(&[f.id.clone(), f.title.clone(), f.phase.clone(), f.status.clone(), f.implp.to_string(), f.testp.to_string(), f.manual.clone(), status_words(f), action.to_string(), cut(&f.notes, MAX_NOTES)])];
    out.extend(f.tests.iter().take(50).map(|t| crate::wire::esc(t)));
    out
}

pub fn row_read(body: &[String]) -> Option<RowDetail> {
    let c = cells(body.first()?);
    (!word(&c, 0).is_empty()).then(|| RowDetail {
        id: word(&c, 0), title: word(&c, 1), status: word(&c, 3), implp: num(&c, 4), testp: num(&c, 5), manual: word(&c, 6), words: word(&c, 7), action: word(&c, 8), notes: word(&c, 9),
        tests: body.iter().skip(1).map(|t| crate::wire::unesc(t)).collect(),
    })
}

/// What the computer gives the feature browser. The real one reads the matrix the computer carries and offers `act` for the rows the core has a
/// call for (F-MOB-182); `act` is the core's own call, which asks its own approvals.
pub trait FeaturePort {
    fn matrix(&mut self) -> Result<String, WorkError>;
    /// The label of the button for a row, when the core offers a call for it.
    fn action(&mut self, id: &str) -> Option<String>;
    fn act(&mut self, id: &str) -> Result<String, WorkError>;
}

fn bad(call: &Call, sentence: &str) -> Answer {
    Answer::no(call.id, &call.name, CODE_BAD, sentence)
}

fn refusal(call: &Call, e: WorkError) -> Answer {
    match e {
        WorkError::Unavailable => Answer::no(call.id, &call.name, CODE_UNAVAILABLE, &e.words()),
        WorkError::Refused(w) => Answer::no(call.id, &call.name, CODE_REFUSED, &w),
    }
}

fn id_ok(s: &str) -> bool {
    s.starts_with("F-") && s.len() <= 32 && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

/// Answer one feature call line for a device that holds `scopes`; `features.act` is audited by the row's id only.
pub fn serve_features(port: &mut dyn FeaturePort, scopes: ScopeSet, line: &str, audit: &mut dyn FnMut(&str, &str)) -> String {
    let call = match Call::parse(line) {
        Ok(c) => c,
        Err(e) => return Answer::no(0, "?", CODE_BAD, &e).text(),
    };
    let Some(scope) = FEATURE_CALLS.iter().find(|(n, _)| *n == call.name).map(|(_, s)| *s) else {
        return Answer::no(call.id, &call.name, CODE_UNKNOWN, "This computer has no such call for a phone.").text();
    };
    if !scopes.has(scope) {
        audit("mobile.call.refused", &format!("{} lacks {}", call.name, scope.word()));
        return Answer::no(call.id, &call.name, CODE_SCOPE, scope.lacking()).text();
    }
    let want = if call.name == "features.page" { 4 } else { 1 };
    if call.args.len() != want {
        return bad(&call, "The call has the wrong number of arguments.").text();
    }
    let text = match port.matrix() {
        Ok(t) => t,
        Err(e) => return refusal(&call, e).text(),
    };
    let rows = parse_matrix(&text);
    if call.name == "features.page" {
        let status = call.args[0].as_str();
        if !(status.is_empty() || status == "manual" || STATUSES.contains(&status)) {
            return bad(&call, "That is not a status of a feature.").text();
        }
        let (Ok(offset), true) = (call.args[3].parse::<usize>(), call.args[1].len() <= 32 && call.args[2].len() <= 100) else {
            return bad(&call, "That page cannot be read.").text();
        };
        let q = Query { status: if status == "manual" { String::new() } else { status.into() }, area: call.args[1].clone(), text: call.args[2].clone(), manual_needed: status == "manual" };
        return Answer::ok(&call, page_body(&q.apply(&rows), offset)).text();
    }
    let id = call.args[0].as_str();
    if !id_ok(id) {
        return bad(&call, "That is not a feature id.").text();
    }
    let Some(f) = rows.iter().find(|f| f.id == id) else {
        return Answer::no(call.id, &call.name, CODE_REFUSED, "This computer has no such feature row.").text();
    };
    if call.name == "features.row" {
        let action = port.action(id).unwrap_or_default();
        return Answer::ok(&call, row_body(f, &action)).text();
    }
    // features.act
    let answer = if port.action(id).is_none() {
        Answer::no(call.id, &call.name, CODE_REFUSED, "The core offers no call for this feature, so it cannot be run from the phone.")
    } else {
        match port.act(id) {
            Ok(s) => Answer::ok(&call, vec![crate::wire::esc(&s)]),
            Err(e) => refusal(&call, e),
        }
    };
    audit("mobile.call", &format!("features.act {id} {}", if answer.result.is_ok() { "done" } else { "refused" }));
    answer.text()
}

/// A matrix in memory with the rows the core offers a call for: the fake of the tests.
pub struct MemFeatures {
    text: String,
    offers: BTreeMap<String, String>,
    pub acted: Vec<String>,
    pub fail: Option<WorkError>,
}

impl MemFeatures {
    pub fn new(text: &str) -> MemFeatures {
        MemFeatures { text: text.to_string(), offers: BTreeMap::new(), acted: Vec::new(), fail: None }
    }
    pub fn offer(&mut self, id: &str, label: &str) {
        self.offers.insert(id.into(), label.into());
    }
}

impl FeaturePort for MemFeatures {
    fn matrix(&mut self) -> Result<String, WorkError> {
        Ok(self.text.clone())
    }
    fn action(&mut self, id: &str) -> Option<String> {
        self.offers.get(id).cloned()
    }
    fn act(&mut self, id: &str) -> Result<String, WorkError> {
        if let Some(e) = self.fail.clone() {
            return Err(e);
        }
        self.acted.push(id.to_string());
        Ok("Done.".into())
    }
}
