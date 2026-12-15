//! F-SDK-1751: forms in the frame (mode 1). A page's forms are read from the page model and kept in the core, never written into the document
//! (the document still has no `<form>`; its policy says `form-action 'none'`). The person fills a form in on the browser's own bar, which asks the
//! core for a CARD (`RemoteFrame::submit_card`: the host the form goes to, the method, the field NAMES, whether a password is among them); only a
//! "yes" on that card (`RemoteFrame::submit`) sends anything. The values wait in the core's memory until then, for one card, and are never written
//! to an audit line, a log or a `Debug` text; a hidden field's value (a CSRF token) is never shown to the person at all.
//!
//! A file field: the core hands over the person's own file (read through the core's home folder rules, never by this crate), the form is sent as
//! `multipart/form-data`; the card and the audit line name the field, never the file name or a byte of it.
//!
//! Not here: a script that fills or sends a form, and a download card (a link
//! whose answer is a file still says `frame_not_a_page`, and now also leaves a download card: F-SDK-9997, `download.rs`).

use iyakki_web::{Control, ControlKind, Doc, Url};
use serde::{Deserialize, Serialize};

pub const MAX_FORMS: usize = 8;
pub const MAX_FIELDS: usize = 100;
pub const MAX_VALUE_BYTES: usize = 100_000;
/// The most one file sent through a frame may hold.
pub const MAX_FILE_BYTES: usize = 5_000_000;

/// One file for one file field of a form, handed over by the core. No `Debug` of the bytes.
#[derive(Clone)]
pub struct FormFile {
    pub field: String,
    pub name: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
}

impl std::fmt::Debug for FormFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FormFile({} bytes for {})", self.bytes.len(), self.field)
    }
}

/// A header-safe word: only its last path part, no control characters, no quotes, at most 120 characters.
fn safe_word(s: &str, fallback: &str) -> String {
    let last = s.rsplit(['/', '\\']).next().unwrap_or("");
    let t: String = last.chars().filter(|c| !c.is_control()).map(|c| if c == '"' || c == ';' { '_' } else { c }).take(120).collect();
    let t = t.trim().to_string();
    if t.is_empty() || t.chars().all(|c| c == '.') {
        fallback.to_string()
    } else {
        t
    }
}

/// The content type a file name suggests (a few plain kinds; anything else is bytes).
pub(crate) fn guess_type(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).as_deref() {
        Some("txt") => "text/plain",
        Some("pdf") => "application/pdf",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("csv") => "text/csv",
        Some("json") => "application/json",
        _ => "application/octet-stream",
    }
}

/// The body of a `multipart/form-data` request: the pairs, then the files.
pub(crate) fn multipart(boundary: &str, pairs: &[(String, String)], files: &[FormFile]) -> Vec<u8> {
    let mut b = Vec::new();
    for (n, v) in pairs {
        b.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"\r\n\r\n{v}\r\n", safe_word(n, "field")).as_bytes());
    }
    for f in files {
        let ct: String = f.content_type.chars().filter(|c| c.is_ascii_graphic() || *c == ' ').take(100).collect();
        let ct = if ct.contains('/') { ct } else { "application/octet-stream".to_string() };
        b.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\nContent-Type: {ct}\r\n\r\n", safe_word(&f.field, "field"), safe_word(&f.name, "file")).as_bytes());
        b.extend_from_slice(&f.bytes);
        b.extend_from_slice(b"\r\n");
    }
    b.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    b
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormField {
    pub name: String,
    /// `text`, `password`, `checkbox`, `radio`, `select` or `textarea`.
    pub kind: String,
    /// What the page put there; never for a password.
    pub value: Option<String>,
    /// The choices of a select.
    pub options: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormInfo {
    /// The form's own token (one frame page, many forms).
    pub id: String,
    /// The host the form is sent to.
    pub action_host: String,
    /// `GET` or `POST`.
    pub method: String,
    pub fields: Vec<FormField>,
    pub has_password: bool,
    /// A file field makes a form one a frame does not send.
    pub has_file: bool,
    /// The names of the file fields (the person names a file of their own home for each).
    #[serde(default)]
    pub file_fields: Vec<String>,
}

/// What the person is asked: names and hosts only, never a value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubmitCard {
    pub card: String,
    pub host: String,
    pub page_host: String,
    pub method: String,
    pub fields: Vec<String>,
    pub has_password: bool,
    /// A password goes with it: "sign in".
    pub login: bool,
}

pub(crate) struct Ctl {
    pub name: String,
    pub kind: ControlKind,
    pub default: String,
    pub options: Vec<(String, bool)>,
    pub checked: bool,
}

pub(crate) struct FormPlan {
    pub info: FormInfo,
    pub action: Url,
    pub post: bool,
    pub ctls: Vec<Ctl>,
}

/// A card waiting for its answer. Holds the typed values: no `Debug`, no `Clone`.
pub(crate) struct Pending {
    pub card: String,
    pub action: Url,
    pub post: bool,
    pub pairs: Vec<(String, String)>,
    pub files: Vec<FormFile>,
    pub fields: Vec<String>,
    pub login: bool,
}

fn kind_word(k: ControlKind) -> Option<&'static str> {
    Some(match k {
        ControlKind::Text => "text",
        ControlKind::Password => "password",
        ControlKind::Checkbox => "checkbox",
        ControlKind::Radio => "radio",
        ControlKind::Select => "select",
        ControlKind::Textarea => "textarea",
        _ => return None,
    })
}

fn ctl(c: &Control) -> Ctl {
    Ctl { name: c.name.clone(), kind: c.kind, default: c.value.clone(), options: c.options.iter().map(|o| (o.value.clone(), o.selected)).collect(), checked: c.checked }
}

/// The forms of a page, with their actions resolved against `base`. A form whose action is not an http or https address is left out.
pub(crate) fn plans(doc: &Doc, base: &Url, mut token: impl FnMut() -> Option<String>) -> Vec<FormPlan> {
    let mut out = Vec::new();
    for (fi, form) in doc.forms.iter().enumerate() {
        if out.len() >= MAX_FORMS {
            break;
        }
        let action = if form.action.trim().is_empty() { Ok(base.clone()) } else { base.join(form.action.trim()) };
        let Ok(action) = action else { continue };
        let Some(id) = token() else { break };
        let mut fields: Vec<FormField> = Vec::new();
        let mut ctls = Vec::new();
        let (mut has_password, mut has_file) = (false, false);
        for c in doc.controls.iter().filter(|c| c.form == Some(fi) && !c.disabled && !c.name.is_empty()).take(MAX_FIELDS) {
            has_file |= c.kind == ControlKind::File;
            has_password |= c.kind == ControlKind::Password;
            ctls.push(ctl(c));
            let Some(kind) = kind_word(c.kind) else { continue };
            if c.kind == ControlKind::Radio && fields.iter().any(|f| f.name == c.name && f.kind == "radio") {
                continue;
            }
            let value = match c.kind {
                ControlKind::Password => None,
                ControlKind::Checkbox | ControlKind::Radio => Some(if c.value.is_empty() { "on".to_string() } else { c.value.clone() }),
                ControlKind::Select => c.options.iter().find(|o| o.selected).or(c.options.first()).map(|o| o.value.clone()),
                _ => Some(c.value.clone()),
            };
            fields.push(FormField { name: c.name.clone(), kind: kind.into(), value, options: c.options.iter().map(|o| o.value.clone()).collect() });
        }
        let info = FormInfo { id, action_host: action.host.clone(), method: if form.post { "POST".into() } else { "GET".into() }, fields, has_password, has_file, file_fields: doc.controls.iter().filter(|c| c.form == Some(fi) && !c.disabled && !c.name.is_empty() && c.kind == ControlKind::File).take(MAX_FIELDS).map(|c| c.name.clone()).collect() };
        out.push(FormPlan { info, action, post: form.post, ctls });
    }
    out
}

/// The pairs a browser would send for `values` (what the person typed, by field name): hidden fields with the page's value, the rest with the
/// person's or the page's. Errors are in words and never hold a value.
pub(crate) fn build(plan: &FormPlan, values: &[(String, String)], files: &[FormFile]) -> Result<(Vec<(String, String)>, Vec<String>), String> {
    if plan.info.has_file && files.is_empty() {
        return Err("This form sends a file: choose the file first.".into());
    }
    if !files.is_empty() && !plan.post {
        return Err("A file goes only with a form that is sent by POST.".into());
    }
    for (i, f) in files.iter().enumerate() {
        if !plan.ctls.iter().any(|c| c.name == f.field && c.kind == ControlKind::File) {
            return Err(format!("{} is not a file field of this form.", f.field));
        }
        if files[..i].iter().any(|g| g.field == f.field) {
            return Err(format!("The field {} takes one file.", f.field));
        }
        if f.bytes.len() > MAX_FILE_BYTES {
            return Err("That file is larger than a frame sends (5 MB).".into());
        }
    }
    for (n, v) in values {
        if !plan.ctls.iter().any(|c| &c.name == n && kind_word(c.kind).is_some()) {
            return Err(format!("This form has no field called {n}."));
        }
        if v.len() > MAX_VALUE_BYTES {
            return Err(format!("The value of {n} is longer than a frame sends."));
        }
    }
    let given = |n: &str| values.iter().rev().find(|(k, _)| k == n).map(|(_, v)| v.as_str());
    let mut pairs = Vec::new();
    let mut named: Vec<String> = Vec::new();
    for c in &plan.ctls {
        let g = given(&c.name);
        if g.is_some() && kind_word(c.kind).is_some() && !named.contains(&c.name) {
            named.push(c.name.clone());
        }
        match c.kind {
            ControlKind::Hidden => pairs.push((c.name.clone(), c.default.clone())),
            ControlKind::Text | ControlKind::Textarea | ControlKind::Password => pairs.push((c.name.clone(), g.map(str::to_string).unwrap_or_else(|| c.default.clone()))),
            ControlKind::Checkbox => {
                let on = match g {
                    Some(v) => !(v.is_empty() || v.eq_ignore_ascii_case("off") || v.eq_ignore_ascii_case("false")),
                    None => c.checked,
                };
                if on {
                    pairs.push((c.name.clone(), if c.default.is_empty() { "on".into() } else { c.default.clone() }));
                }
            }
            ControlKind::Radio => {
                let on = match g {
                    Some(v) => v == c.default || (c.default.is_empty() && v == "on"),
                    None => c.checked && !values.iter().any(|(k, _)| k == &c.name),
                };
                if on && !pairs.iter().any(|(k, _)| k == &c.name) {
                    pairs.push((c.name.clone(), c.default.clone()));
                }
            }
            ControlKind::Select => {
                let v = match g {
                    Some(v) => {
                        if !c.options.iter().any(|(o, _)| o == v) {
                            return Err(format!("{v} is not one of the choices of {}.", c.name));
                        }
                        v.to_string()
                    }
                    None => c.options.iter().find(|(_, s)| *s).or(c.options.first()).map(|(o, _)| o.clone()).unwrap_or_default(),
                };
                pairs.push((c.name.clone(), v));
            }
            ControlKind::Submit | ControlKind::Button | ControlKind::File => {}
        }
    }
    for f in files {
        if !named.contains(&f.field) {
            named.push(f.field.clone());
        }
    }
    Ok((pairs, named))
}
