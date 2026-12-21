//! F-ASK-1: the assistant's typed question as plain data (no drawing): what the core sent ([`AskQuestion`], the same words as `iyakki_core_api::askuser::Question`; a test
//! in `iyakki-apps` keeps the two equal), what the person answered ([`Outcome`]) and the small text that goes back to the core ([`wire`]). The card that draws it is
//! [`crate::askcard`].

/// How the chat asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AskKind {
    YesNo,
    Choice,
    Multi,
    List,
    Text,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AskOption {
    pub id: String,
    pub label: String,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AskQuestion {
    pub question: String,
    pub kind: AskKind,
    pub options: Vec<AskOption>,
    pub multiple: bool,
    pub default: String,
    pub allow_other: bool,
    pub skip: bool,
}

impl AskQuestion {
    /// A yes or no question (a test and the preview build these).
    pub fn yes_no(question: &str) -> AskQuestion {
        AskQuestion { question: question.into(), kind: AskKind::YesNo, options: Vec::new(), multiple: false, default: String::new(), allow_other: false, skip: true }
    }

    /// A question with options (`(id, label)`): radio rows, checkboxes or a list by `kind`.
    pub fn with_options(question: &str, kind: AskKind, options: &[(&str, &str)]) -> AskQuestion {
        AskQuestion { question: question.into(), kind, options: options.iter().map(|(i, l)| AskOption { id: i.to_string(), label: l.to_string(), detail: String::new() }).collect(), multiple: false, default: String::new(), allow_other: false, skip: true }
    }

    pub fn takes_many(&self) -> bool {
        self.kind == AskKind::Multi || (self.kind == AskKind::List && self.multiple)
    }

    pub fn takes_text(&self) -> bool {
        self.kind == AskKind::Text || self.allow_other
    }

    /// The words of the person's reply as the transcript shows them.
    pub fn shown(&self, o: &Outcome) -> String {
        match o {
            Outcome::Skip => "Skipped".into(),
            Outcome::Text(t) => t.clone(),
            Outcome::Ids(ids) => match self.kind {
                AskKind::YesNo => if ids.first().map(String::as_str) == Some("yes") { "Yes".into() } else { "No".into() },
                _ if ids.is_empty() => "None of them".into(),
                _ => ids.iter().map(|i| self.options.iter().find(|o| &o.id == i).map(|o| o.label.clone()).unwrap_or_else(|| i.clone())).collect::<Vec<_>>().join(", "),
            },
        }
    }

    /// Why this outcome is not an answer to this question (`None`: it is).
    pub fn refuse(&self, o: &Outcome) -> Option<String> {
        match o {
            Outcome::Skip => (!self.skip).then(|| "this question cannot be skipped".into()),
            Outcome::Text(t) => if !self.takes_text() { Some("this question takes no typed answer".into()) } else if t.trim().is_empty() { Some("the answer is empty".into()) } else { None },
            Outcome::Ids(ids) => {
                let known = |i: &str| if self.kind == AskKind::YesNo { i == "yes" || i == "no" } else { self.options.iter().any(|o| o.id == i) };
                if self.kind == AskKind::Text {
                    Some("this question takes only typed words".into())
                } else if let Some(bad) = ids.iter().find(|i| !known(i)) {
                    Some(format!("`{bad}` is not one of the options"))
                } else if ids.len() > 1 && !self.takes_many() {
                    Some("this question takes one answer".into())
                } else if ids.is_empty() && !self.takes_many() {
                    Some("no answer was given".into())
                } else {
                    None
                }
            }
        }
    }
}

/// What the person answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Ids(Vec<String>),
    Text(String),
    Skip,
}

/// The answer as the small text the core reads (`iyakki_core_api::askuser::encode_wire`; a test in `iyakki-apps` keeps the two equal).
pub fn wire(o: &Outcome) -> String {
    match o {
        Outcome::Skip => "skip".into(),
        Outcome::Text(t) => format!("text:{}\n", t.replace(['\n', '\r'], " ")),
        Outcome::Ids(ids) => ids.iter().map(|i| format!("id:{}\n", i.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.')).collect::<String>())).collect(),
    }
}
