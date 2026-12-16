//! Settings -> Browser as a `SettingsPanel` (deep link `tab:browser`): what the web browser may do. One generic panel draws the sixteen sections of the old page from
//! the table in `desc.rs` (Pages, Graphics, Devices, Search and short words, the assistant in the browser, Ads and trackers, Speed and memory, Developer tools,
//! Protect browser data, the certificate check, Known-bad sites, Proxy, Video and sound, What is kept of protected data, Sites, the add-on) and the custom header
//! rules (a second view of the same panel). A switch or a choice is one tap (a question first where the table says so); a button runs an action, asks first or
//! opens a form; a form field of a header value is masked and travels as a [`Secret`]. Slow work (a list download, a certificate probe) is the port's: the panel
//! reads its state on every heartbeat. Every change is audited as `settings.browser` (the header rules as `settings.browser.headers`, the protection choices as
//! `settings.browser.protection`), by the words of the choice and never a value.
//!
//! Headers are a table of rules (the SDK `Table`: name, header, the masked value, the sites, on or off, and an Edit, an On or off and a Delete button on every row,
//! sortable by a tap on a column title); the buttons under it and the keys a, e, x and d work on the chosen row as before.
//! Keys are the old page's (`a` scripts, `i` pictures, `s` styles, `c` cookies, `g` graphics, `H` headers, ...: the table names each). Esc leaves (from the
//! headers back to the page).

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::Select;
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::table::{Column, Row, Table, Tone as TTone};
use iyakki_ui_sdk::size::TypeRole;

use iyakki_settings_panel::cards::{self as cards, CardSpec, Ink as CInk, Tone as CTone};
use iyakki_ui_sdk::cards::Tone as BadgeTone;
use iyakki_settings_panel::rows::{self, Control, Group, Row as SRow};
use crate::desc::{BtnDesc, FormDesc, RowDesc, SectionDesc, RK, SECTIONS};
use crate::draw::{Ink, Tone};
use crate::kit::{Frame, Got, A_FORM};
use crate::ports::{BrowserPort, HeaderRule, Item, Secret, Snapshot, HEADER_MASK};
use crate::{AREA, GROUP};

/// The words the search finds the page by (the old `Tab::keywords`).
pub const KEYWORDS: &str = "web internet browser javascript scripts pictures images styles css cookies privacy sites graphics software hardware gpu freeze safe mode";

const ADMIN_ONLY: &str = "Only an administrator changes this.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Row(usize, usize),
    Line(usize, usize, usize),
    Btn(usize, usize),
    Yes,
    HdrAdd,
    HdrEdit,
    HdrToggle,
    HdrDelete,
    HdrDeleteYes,
    HdrBack,
    /// Go round the order of the header rules.
    HdrSort,
    /// A control of the card of rule `i`: 0 choose it, 1 edit, 2 switch it, 3 delete.
    HdrRule(usize, u8),
    HdrMenu(usize),
    /// Show the full help under every row, or only its first sentence (KI-4899).
    Details,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Tag {
    Form(usize, usize),
    Header(Option<String>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Pending {
    Set(String, usize),
    Run(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum View {
    Page,
    Headers,
}

pub struct BrowserPanel {
    port: Box<dyn BrowserPort>,
    fr: Frame<Act, Tag>,
    snap: Snapshot,
    view: View,
    pending: Option<Pending>,
    rules: Vec<HeaderRule>,
    rule: Option<String>,
    hmenu: Option<usize>,
    /// The full help of every row is shown (default: the first sentence only).
    full_help: bool,
    /// F-SET-16: the order of the header rules: 0 as added, 1 by name, 2 by sites, 3 those on first.
    sort: u8,
    /// The rules as a table (the chosen row is `fr.sel`).
    table: Table,
}

/// The action numbers of the rules table (the frame's own are below 3000 and its dynamic ones count up from there).
const A_TABLE: u32 = 60_000;

/// The first sentence of a help text: the one quiet line under a row's title (the rest is the person's to ask the assistant for).
fn first_sentence(t: &str) -> String {
    let end = t.char_indices().find(|(i, ch)| *ch == '.' && t[*i + 1..].starts_with(' ')).map(|(i, _)| i + 1).unwrap_or(t.len());
    let s = &t[..end];
    if s.chars().count() > 110 {
        format!("{}\u{2026}", s.chars().take(107).collect::<String>().trim_end())
    } else {
        s.to_string()
    }
}

fn help_of(snap: &Snapshot, r: &RowDesc) -> Vec<String> {
    let mut v = Vec::new();
    if !r.help.is_empty() {
        v.push(r.help.to_string());
    }
    if let Some(t) = snap.text_of(&format!("{}.help", r.key)).filter(|t| !t.is_empty()) {
        v.push(t.to_string());
    }
    v
}

/// Whether the row has anything to show now.
fn row_shown(snap: &Snapshot, r: &RowDesc) -> bool {
    match r.kind {
        RK::Switch | RK::Choice => snap.get(r.key).is_some(),
        RK::Info => !help_of(snap, r).is_empty() || snap.text_of(&format!("{}.title", r.key)).is_some(),
        RK::Lines => !snap.lines_of(r.key).is_empty() || !r.empty.is_empty(),
    }
}

fn btn_shown(snap: &Snapshot, b: &BtnDesc) -> bool {
    b.show_if.is_empty() || snap.text_of(b.show_if).is_some_and(|t| !t.is_empty())
}

fn section_shown(snap: &Snapshot, s: &SectionDesc) -> bool {
    s.rows.iter().any(|r| row_shown(snap, r)) || s.buttons.iter().any(|b| btn_shown(snap, b))
}

/// The audit line of a change: the action and what is said.
fn audit_of(key: &str, said: &str) -> (&'static str, String) {
    match key {
        "writeback" | "lock_seal" | "clear_cookies" => ("settings.browser.protection", "choices changed".into()),
        _ => ("settings.browser", said.to_string()),
    }
}

impl BrowserPanel {
    pub fn new(port: Box<dyn BrowserPort>) -> BrowserPanel {
        let mut p = BrowserPanel { port, fr: Frame::new(), snap: Snapshot::default(), view: View::Page, pending: None, rules: Vec::new(), rule: None, hmenu: None, full_help: false, sort: 0, table: Table::new(A_TABLE, Select::Single, vec![Column::weight("name", "Name", 2.0).priority(0), Column::weight("header", "Header", 2.0).priority(1), Column::fixed("value", "Value", 8.0).unsortable().priority(3), Column::weight("sites", "Sites", 3.0).priority(2), Column::fixed("on", "State", 4.0).priority(0)]) };
        p.refresh();
        p
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.fr.status()
    }

    pub fn modal_open(&self) -> bool {
        self.fr.form_open() || self.fr.asking()
    }

    pub fn asking(&self) -> Option<String> {
        self.fr.ask_text()
    }

    pub fn form(&self) -> Option<&ModalForm> {
        self.fr.form_ref()
    }

    pub fn headers_open(&self) -> bool {
        self.view == View::Headers
    }

    pub fn snapshot(&self) -> &Snapshot {
        &self.snap
    }

    fn refresh(&mut self) {
        self.snap = self.port.read();
        if self.view == View::Headers {
            let keep = self.rules.get(self.fr.sel).map(|r| r.id.clone());
            self.rules = self.port.headers();
            match self.sort {
                1 => self.rules.sort_by_key(|r| r.name.to_lowercase()),
                2 => self.rules.sort_by_key(|r| Self::sites_of(r).to_lowercase()),
                3 => self.rules.sort_by_key(|r| !r.enabled),
                _ => {}
            }
            if let Some(i) = keep.and_then(|id| self.rules.iter().position(|r| r.id == id)) {
                self.fr.sel = i;
            }
            self.fr.clamp_sel(self.rules.len());
            self.fill_table();
        }
    }

    fn sites_of(r: &HeaderRule) -> String {
        let mut sites = if r.prefix.is_empty() { r.domains.clone() } else if r.domains.is_empty() { r.prefix.clone() } else { format!("{} below {}", r.domains, r.prefix) };
        if !r.path_regex.is_empty() {
            sites = format!("{sites}, path {}", r.path_regex);
        }
        sites
    }

    /// The rules as rows; the value is never shown, only its mask.
    fn fill_table(&mut self) {
        let rows: Vec<Row> = self
            .rules
            .iter()
            .map(|r| {
                Row::new(&r.id, &[r.name.as_str(), r.header.as_str(), HEADER_MASK, Self::sites_of(r).as_str(), if r.enabled { "on" } else { "off" }])
                    .tone(if r.enabled { TTone::Good } else { TTone::Warn })
                    .action("edit", "Edit")
                    .action("toggle", "On or off")
                    .danger_action("delete", "Delete")
            })
            .collect();
        self.table.set_rows(rows);
        if let Some(r) = self.rules.get(self.fr.sel) {
            let id = r.id.clone();
            self.table.select(&id);
        }
    }

    /// What the table was told since the last call: a chosen row, a row button, Enter on a row.
    fn table_taken(&mut self) {
        if self.table.take_changed() {
            if let Some(i) = self.table.cursor_id().and_then(|id| self.rules.iter().position(|r| r.id == id)) {
                self.fr.sel = i;
            }
        }
        if let Some((id, act)) = self.table.take_row_action() {
            if let Some(i) = self.rules.iter().position(|r| r.id == id) {
                self.fr.sel = i;
                self.hdr_act(match act.as_str() {
                    "edit" => Act::HdrEdit,
                    "toggle" => Act::HdrToggle,
                    _ => Act::HdrDelete,
                });
            }
        }
        if let Some(id) = self.table.take_activated() {
            if let Some(i) = self.rules.iter().position(|r| r.id == id) {
                self.fr.sel = i;
                self.hdr_act(Act::HdrToggle);
            }
        }
        // a sorted table: the chosen row follows its rule
        if let Some(i) = self.table.cursor_id().and_then(|id| self.rules.iter().position(|r| r.id == id)) {
            self.fr.sel = i;
        }
    }

    fn say(&mut self, r: Result<String, String>, key: &str) {
        match r {
            Ok(m) => {
                let (a, d) = audit_of(key, &m);
                self.port.audit(a, &d);
                self.fr.ok(m);
            }
            Err(e) => self.fr.fail(e),
        }
        self.refresh();
    }

    fn set_row(&mut self, si: usize, ri: usize) {
        let r = SECTIONS[si].rows[ri];
        if r.admin && !self.port.is_admin() {
            return self.fr.fail(ADMIN_ONLY);
        }
        let next = match self.snap.get(r.key) {
            Some(Item::Switch(on)) => usize::from(!on),
            Some(Item::Choice(o, at)) => (at + 1) % o.len().max(1),
            _ => return,
        };
        if let Some((on, off)) = r.ask {
            let text = if next == 1 { on } else { off };
            self.pending = Some(Pending::Set(r.key.to_string(), next));
            return self.fr.ask(Act::Yes, r.label, text, if next == 1 { "Turn on" } else { "Turn off" }, next == 0);
        }
        let res = self.port.set(r.key, next);
        self.say(res, r.key);
    }

    fn press(&mut self, si: usize, bi: usize) {
        let b = SECTIONS[si].buttons[bi];
        if b.id == "headers" {
            self.view = View::Headers;
            self.fr.sel = 0;
            return self.refresh();
        }
        if b.admin && !self.port.is_admin() {
            return self.fr.fail(ADMIN_ONLY);
        }
        if let Some(f) = b.form {
            return self.fr.open_form(self.make_form(&f), Tag::Form(si, bi));
        }
        if !b.ask.is_empty() {
            self.pending = Some(Pending::Run(b.id.to_string()));
            return self.fr.ask(Act::Yes, b.label, b.ask, b.label, b.danger);
        }
        let r = self.port.run(b.id);
        self.say(r, b.id);
    }

    fn make_form(&self, f: &FormDesc) -> ModalForm {
        let mut m = ModalForm::new(A_FORM, f.title);
        for fd in f.fields {
            let init = if fd.init.is_empty() { "" } else { self.snap.text_of(fd.init).unwrap_or("") };
            m = if fd.path { m.path(fd.label, init, fd.hint) } else { m.text(fd.label, init, fd.hint) };
        }
        m
    }

    fn yes(&mut self) {
        match self.pending.take() {
            Some(Pending::Set(k, v)) => {
                let r = self.port.set(&k, v);
                self.say(r, &k);
            }
            Some(Pending::Run(id)) => {
                let r = self.port.run(&id);
                self.say(r, &id);
            }
            None => {}
        }
    }

    fn submit_form(&mut self, tag: Tag, f: ModalForm) {
        match tag {
            Tag::Form(si, bi) => {
                let b = SECTIONS[si].buttons[bi];
                let answers: Vec<String> = (0..f.len()).map(|n| f.value(n)).collect();
                match self.port.submit(b.id, &answers) {
                    Ok(m) => {
                        if b.id == "cert_check" {
                            self.port.audit("browser.certificate_view", answers.first().map_or("", |s| s.trim()));
                        } else {
                            self.port.audit("settings.browser", &m);
                        }
                        self.fr.ok(m);
                        self.refresh();
                    }
                    Err(e) => self.fr.refuse(Tag::Form(si, bi), f, &e),
                }
            }
            Tag::Header(editing) => self.submit_header(editing, f),
        }
    }

    // ---- custom headers ----

    fn header_form(&self, r: Option<&HeaderRule>) -> ModalForm {
        let d = r.cloned().unwrap_or_default();
        ModalForm::new(A_FORM, if r.is_some() { "Edit custom header" } else { "Add a custom header" })
            .text("Rule name", &d.name, "for example: Staging token")
            .text("Header name", &d.header, "X-Api-Key")
            .secret(if r.is_some() { "Header value (empty keeps the saved one)" } else { "Header value" }, "kept in your vault, never shown")
            .text("Sites (domain filter)", &d.domains, "api.example.org, *.corp.example (a name matches only itself; *. matches subdomains)")
            .text("Only below this address (optional)", &d.prefix, "https://example.org/api")
            .text("Only when the path matches (regular expression, optional)", &d.path_regex, "^/api/v[0-9]+/   (the path and ?query are tested)")
            .choice("Cookie or Authorization: I know this sign-in goes to those sites", &["No", "Yes, I know"], usize::from(d.ack), "")
    }

    fn submit_header(&mut self, editing: Option<String>, mut f: ModalForm) {
        let rule = HeaderRule { id: String::new(), name: f.value(0).trim().to_string(), header: f.value(1).trim().to_string(), domains: f.value(3).trim().to_string(), prefix: f.value(4).trim().to_string(), path_regex: f.value(5).trim().to_string(), enabled: true, ack: f.choice_of(6) == 1 };
        let value = Secret::new(&f.raw(2));
        match self.port.header_save(editing.as_deref(), &rule, &value) {
            Ok(saved) => {
                f.clear_secrets();
                // names only: never the value
                self.port.audit("settings.browser.headers", &format!("Custom header rule \u{201C}{}\u{201D} saved ({})", saved.name, saved.header));
                self.fr.ok(format!("{} saved. {} is sent over https to the sites in its filter.", saved.name, saved.header));
                self.refresh();
            }
            Err(e) => self.fr.refuse(Tag::Header(editing), f, &e),
        }
    }

    fn hdr_act(&mut self, a: Act) {
        let sel = self.rules.get(self.fr.sel).cloned();
        match a {
            Act::HdrBack => self.view = View::Page,
            Act::HdrAdd => {
                let f = self.header_form(None);
                self.fr.open_form(f, Tag::Header(None));
            }
            Act::HdrEdit => match sel {
                Some(r) => {
                    let f = self.header_form(Some(&r));
                    self.fr.open_form(f, Tag::Header(Some(r.id)));
                }
                None => self.fr.fail("Choose a rule first."),
            },
            Act::HdrToggle => match sel {
                Some(r) => match self.port.header_enable(&r.id, !r.enabled) {
                    Ok(n) => {
                        self.port.audit("settings.browser.headers", &format!("Custom header rule \u{201C}{}\u{201D}: {}.", n.name, if n.enabled { "on" } else { "off" }));
                        self.fr.ok(if n.enabled { format!("{} is on: {} is sent to the sites in its filter.", n.name, n.header) } else { format!("{} is off: kept, but nothing is sent.", n.name) });
                    }
                    Err(e) => self.fr.fail(e),
                },
                None => self.fr.fail("Choose a rule first."),
            },
            Act::HdrDelete => match sel {
                Some(r) => {
                    self.rule = Some(r.id.clone());
                    self.fr.ask(Act::HdrDeleteYes, "Delete the rule", &format!("Delete the rule \u{201C}{}\u{201D}? Its value is removed from your vault too. This cannot be undone.", r.name), "Delete", true);
                }
                None => self.fr.fail("Choose a rule first."),
            },
            Act::HdrDeleteYes => {
                let Some(id) = self.rule.take() else { return };
                match self.port.header_delete(&id) {
                    Ok(r) => {
                        self.port.audit("settings.browser.headers", &format!("Custom header rule \u{201C}{}\u{201D} deleted", r.name));
                        self.fr.ok(format!("Deleted {}.", r.name));
                    }
                    Err(e) => self.fr.fail(e),
                }
            }
            _ => {}
        }
        self.refresh();
    }

    fn act(&mut self, a: Act) {
        match a {
            Act::Row(s, r) => self.set_row(s, r),
            Act::Btn(s, b) => self.press(s, b),
            Act::Line(s, r, l) => {
                let row = SECTIONS[s].rows[r];
                if let Some((id, _)) = self.snap.lines_of(row.key).get(l).cloned() {
                    let r = self.port.run(&format!("{}:{id}", row.act));
                    self.say(r, row.act);
                }
            }
            Act::Yes => self.yes(),
            Act::Details => self.full_help = !self.full_help,
            Act::HdrSort => {
                self.sort = (self.sort + 1) % 4;
                self.refresh();
            }
            Act::HdrMenu(i) => self.hmenu = if self.hmenu == Some(i) { None } else { Some(i) },
            Act::HdrRule(i, v) => {
                self.fr.sel = i;
                self.hmenu = None;
                match v {
                    1 => self.hdr_act(Act::HdrEdit),
                    2 => self.hdr_act(Act::HdrToggle),
                    3 => self.hdr_act(Act::HdrDelete),
                    _ => {}
                }
            }
            other => self.hdr_act(other),
        }
    }

    fn hot(&mut self, c: char) {
        for (si, s) in SECTIONS.iter().enumerate() {
            if !section_shown(&self.snap, s) {
                continue;
            }
            for (ri, r) in s.rows.iter().enumerate() {
                if r.hot == c && row_shown(&self.snap, r) && matches!(r.kind, RK::Switch | RK::Choice) {
                    return self.set_row(si, ri);
                }
            }
            for (bi, b) in s.buttons.iter().enumerate() {
                if b.hot == c && btn_shown(&self.snap, b) {
                    return self.press(si, bi);
                }
            }
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let mut y = ink.status(c, 0.0, 0.0, w, &self.fr.status_clone());
        if self.view == View::Headers {
            return self.headers_body(c, ink, w, y);
        }
        let snap = self.snap.clone();
        let ci = CInk { th: ink.th, m: ink.m };
        y = ink.para(c, 0.0, y, w, "What the web browser may do, in groups.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        let full_id = self.fr.reg(Act::Details);
        y = rows::draw(ci, c, 0.0, y, w, &Group::new("", vec![SRow::new("Show the full descriptions", "Every setting says in full what it does. Off: one line each.", Control::Switch(self.full_help), full_id)]));
        for (si, s) in SECTIONS.iter().enumerate() {
            if !section_shown(&snap, s) {
                continue;
            }
            let mut rs: Vec<SRow> = Vec::new();
            for (ri, r) in s.rows.iter().enumerate() {
                if !row_shown(&snap, r) {
                    continue;
                }
                let full = self.full_help;
                let mut parts: Vec<String> = help_of(&snap, r).iter().map(|t| if full { t.clone() } else { first_sentence(t) }).collect();
                parts.dedup();
                let sub = parts.join(" ");
                match r.kind {
                    RK::Switch => {
                        let on = snap.on(r.key).unwrap_or(false);
                        rs.push(SRow::new(r.label, &sub, Control::Switch(on), self.fr.reg(Act::Row(si, ri))));
                    }
                    RK::Choice => {
                        let (opts, at) = match snap.get(r.key) {
                            Some(Item::Choice(o, a)) => (o.clone(), *a),
                            _ => (Vec::new(), 0),
                        };
                        rs.push(SRow::new(r.label, &sub, Control::Choice(opts.get(at).cloned().unwrap_or_default()), self.fr.reg(Act::Row(si, ri))));
                    }
                    RK::Info => {
                        let title = snap.text_of(&format!("{}.title", r.key)).map(str::to_string);
                        match title {
                            Some(t) => rs.push(SRow::new(r.label, &sub, Control::Value(t), 0).tone(CTone::Muted)),
                            None => rs.push(SRow::new(r.label, &sub, Control::Value(String::new()), 0)),
                        }
                    }
                    RK::Lines => {
                        let lines = snap.lines_of(r.key);
                        if lines.is_empty() {
                            rs.push(SRow::new(r.empty, "", Control::Value(String::new()), 0));
                        }
                        for (li, (_, text)) in lines.iter().enumerate() {
                            if r.act.is_empty() {
                                rs.push(SRow::new(text, "", Control::Value(String::new()), 0));
                            } else {
                                rs.push(SRow::new(&format!("{}: {text}", r.act_label), "", Control::Chevron, self.fr.reg(Act::Line(si, ri, li))));
                            }
                        }
                    }
                }
            }
            for (bi, d) in s.buttons.iter().enumerate() {
                if btn_shown(&snap, d) {
                    let id = self.fr.reg(Act::Btn(si, bi));
                    rs.push(SRow::new(d.label, "", Control::Chevron, id));
                }
            }
            y = rows::draw(ci, c, 0.0, y, w, &Group::new(s.title, rs));
        }
        y
    }

    fn headers_body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, mut y: f32) -> f32 {
        let ci = CInk { th: ink.th, m: ink.m };
        y = ink.section(c, 0.0, y, w, "Custom headers");
        y = ink.para(c, 0.0, y, w, "Send a header with requests to chosen sites, for example a token for an internal page. It goes only to addresses that match the filter, over https, and never follows a redirect to another site. The value is kept in your vault.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        if self.rules.is_empty() {
            y = ink.para(c, 0.0, y, w, "No rules yet. Add one.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        if self.rules.len() > 1 {
            let words = ["As added", "Name", "Sites", "On first"][usize::from(self.sort % 4)];
            let id = self.fr.reg(Act::HdrSort);
            y = rows::draw(ci, c, 0.0, y, w, &Group::new("", vec![SRow::new("Sort the rules", "Tap to go round: as added, name, sites, on first.", Control::Choice(words.into()), id)]));
        }
        let rules = self.rules.clone();
        for (i, r) in rules.iter().enumerate() {
            let edit = self.fr.reg(Act::HdrRule(i, 1));
            let spec = CardSpec {
                name: r.name.clone(),
                badges: vec![(r.header.clone(), BadgeTone::Neutral)],
                state: format!("{}. Value {HEADER_MASK}. {}", if r.enabled { "On" } else { "Off: kept, nothing is sent" }, Self::sites_of(r)),
                tone: if r.enabled { CTone::Good } else { CTone::Warn },
                switch: Some((r.enabled, self.fr.reg(Act::HdrRule(i, 2)))),
                body: self.fr.reg(Act::HdrRule(i, 0)),
                buttons: vec![("Edit".into(), edit, true)],
                menu: self.fr.reg(Act::HdrMenu(i)),
                menu_items: vec![("Delete".into(), self.fr.reg(Act::HdrRule(i, 3)), true)],
                menu_open: self.hmenu == Some(i),
                expanded: false,
                focused: i == self.fr.sel,
                details: Vec::new(),
                progress: None,
            };
            y = cards::draw(ci, c, 0.0, y, w, &spec);
        }
        let rs = vec![SRow::new("Add", "A header rule for chosen sites.", Control::Chevron, self.fr.reg(Act::HdrAdd)), SRow::new("Back", "", Control::Chevron, self.fr.reg(Act::HdrBack))];
        rows::draw(ci, c, 0.0, y, w, &Group::new("", rs))
    }
}

impl SettingsPanel for BrowserPanel {
    fn id(&self) -> &'static str {
        "browser"
    }
    fn title(&self) -> String {
        "Browser".into()
    }
    fn area(&self) -> &'static str {
        AREA
    }
    fn group(&self) -> &'static str {
        GROUP
    }
    fn keywords(&self) -> &'static str {
        KEYWORDS
    }
    fn gate(&self) -> Gate {
        Gate::EVERYONE
    }
    fn port(&self) -> &'static str {
        "BrowserPort"
    }
    fn summary(&self) -> Option<String> {
        let s = self.port.read();
        Some(format!("Scripts {}, cookies {}", if s.on("js_all").unwrap_or(true) { "on" } else { "off" }, if s.on("cookies").unwrap_or(true) { "on" } else { "off" }))
    }
    fn take_open(&mut self) -> Option<Open> {
        self.fr.take_open()
    }
    /// F-SDK-2900: this page answers its tools (the host offers them only then).
    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the readings, from the port's state now, and nothing else. Every change is asked on the page (its own question and audit line), and the
    /// certificate of a site asks the network on the page, so the chat gets a refusal in words for those. To remove: delete this method with `runs_tools`.
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        let snap = self.port.read();
        let line = |key: &str| snap.text_of(key).unwrap_or("").to_string();
        match tool {
            "browser_graphics_get" => Ok(format!("{} {}", line("gfx.title"), line("gfx.help")).trim().to_string()),
            "browser_block_status" => Ok(format!("Blocking ads and trackers is {}. {}", if snap.on("block") == Some(true) { "on" } else { "off" }, line("block.help"))),
            "browser_proxy_status" => {
                let p = line("proxy.value");
                Ok(if p.is_empty() { "The browser uses no proxy (direct).".into() } else { format!("The browser proxy: {p}.") })
            }
            "browser_badsites_status" => Ok(format!("The known-bad site list is {}. {}", if snap.on("bad") == Some(true) { "on" } else { "off" }, line("bad.help"))),
            "browser_protection_choices" => Ok(format!("{} Never kept: {}. Left out at sign-out: {}.", line("protect.help"), line("choices.never.help"), line("choices.clear.help"))),
            "browser_media_sites" => {
                let sites: Vec<String> = snap.lines_of("media.sites").into_iter().map(|(_, l)| l).collect();
                Ok(if sites.is_empty() { "No site is allowed or blocked for camera, microphone or screen.".into() } else { format!("Camera, microphone and screen: {}.", sites.join("; ")) })
            }
            "browser_short_words_list" => Ok(line("short.help")),
            "browser_headers_list" => {
                let rules = self.port.headers();
                if rules.is_empty() {
                    return Ok("No custom header rules.".into());
                }
                let rows: Vec<String> = rules.iter().map(|r| format!("{} ({}) for {}: {}", r.name, r.header, r.domains, if r.enabled { "on" } else { "off" })).collect();
                Ok(format!("Custom header rules (values never shown): {}.", rows.join("; ")))
            }
            "browser_graphics_set" | "browser_block_set" | "browser_proxy_set" | "browser_badsites_add" | "browser_protection_choices_set" | "browser_protection_set" | "browser_media_site_forget" | "browser_short_words_add" | "browser_headers_delete" => {
                Err("Changes to the browser are made on its page: open Browser and make the change there, where the question is asked.".into())
            }
            "browser_certificate_view" => Err("The certificate of a site is asked for on the Browser page (it contacts the site there).".into()),
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        let none = r#"{"type":"object","properties":{}}"#;
        let one = |k: &str| format!(r#"{{"type":"object","properties":{{"{k}":{{"type":"string"}}}},"required":["{k}"]}}"#);
        vec![
            ToolSpec::new("browser_graphics_get", "Say how the browser engine draws (automatic, software or hardware) and why.", none, false),
            ToolSpec::new("browser_graphics_set", "Change the browser's graphics mode. The person is asked.", &one("mode"), true),
            ToolSpec::new("browser_block_status", "Say whether ads and trackers are blocked and which lists are held.", none, false),
            ToolSpec::new("browser_block_set", "Switch blocking of ads and trackers on or off. The person is asked.", &one("on"), true),
            ToolSpec::new("browser_proxy_status", "Say which proxy the browser uses.", none, false),
            ToolSpec::new("browser_proxy_set", "Set or clear the browser proxy. The person is asked.", &one("proxy"), true),
            ToolSpec::new("browser_badsites_status", "Say whether the known-bad site list is on and how many sites it holds.", none, false),
            ToolSpec::new("browser_badsites_add", "Put a site on the known-bad list. The person is asked.", &one("site"), true),
            ToolSpec::new("browser_protection_choices", "Say what is kept of protected browser data.", none, false),
            ToolSpec::new("browser_protection_choices_set", "Change what is kept of protected browser data. The person is asked.", &one("choice"), true),
            ToolSpec::new("browser_protection_set", "Switch the protection of the browser data on or off (new accounts start with it on). The person is asked.", &one("on"), true),
            ToolSpec::new("browser_media_sites", "List the sites allowed or blocked for camera, microphone and screen.", none, false),
            ToolSpec::new("browser_media_site_forget", "Make the browser ask again for one site. The person is asked.", &one("site"), true),
            ToolSpec::new("browser_short_words_list", "List the person's short words of the address bar.", none, false),
            ToolSpec::new("browser_short_words_add", "Add a short word. The person is asked.", &one("word"), true),
            ToolSpec::new("browser_headers_list", "List the custom header rules (never the values).", none, false),
            ToolSpec::new("browser_headers_delete", "Delete one custom header rule. The person is asked.", &one("id"), true),
            ToolSpec::new("browser_certificate_view", "Show the certificate a site presents.", &one("site"), false),
        ]
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if self.view == View::Headers && !self.fr.form_open() && !self.fr.asking() {
            match ev {
                UiEvent::Action(a) if self.table.owns(*a) => {
                    self.table.action(*a);
                    self.table_taken();
                    return Flow::Stay;
                }
                UiEvent::Key(k @ (UiKey::Up | UiKey::Down | UiKey::Home | UiKey::End | UiKey::PageUp | UiKey::PageDown | UiKey::Left | UiKey::Right)) if !self.rules.is_empty() => {
                    self.table.key(*k);
                    self.table_taken();
                    return Flow::Stay;
                }
                UiEvent::Gesture(g) if !self.rules.is_empty() && self.table.gesture(g) => {
                    self.table_taken();
                    return Flow::Stay;
                }
                _ => {}
            }
        }
        match self.fr.route(ev) {
            Got::Leave => {
                if self.hmenu.take().is_some() {
                    return Flow::Stay;
                }
                if self.view == View::Headers {
                    self.view = View::Page;
                    return Flow::Stay;
                }
                return Flow::Back;
            }
            Got::Tick => self.refresh(),
            Got::Act(a) | Got::Confirmed(a) => self.act(a),
            Got::Submitted(t, f) => self.submit_form(t, f),
            Got::Browse | Got::Nothing => {}
            Got::Key(k) => {
                if self.view == View::Headers {
                    let len = self.rules.len();
                    let _ = len;
                    match k {
                        UiKey::Char('a') => self.hdr_act(Act::HdrAdd),
                        UiKey::Char('e') => self.hdr_act(Act::HdrEdit),
                        UiKey::Char('x') | UiKey::Enter => self.hdr_act(Act::HdrToggle),
                        UiKey::Char('d') | UiKey::Delete => self.hdr_act(Act::HdrDelete),
                        UiKey::Char('b') => self.hdr_act(Act::HdrBack),
                        other => self.fr.scroll_key(other),
                    }
                } else if let UiKey::Char(c) = k {
                    self.hot(c);
                } else {
                    self.fr.scroll_key(k);
                }
            }
        }
        Flow::Stay
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = canvas.size();
        let th = *cx.colors();
        let m = cx.metrics();
        let ink = Ink { th: &th, m: &m };
        let g = m.gutter();
        let area = Rect::new(g, 0.0, (w - 2.0 * g).max(0.0), h);
        let mut sc = self.fr.begin();
        sc.draw(canvas, &th, &m, area, &mut |c, v| self.body(c, ink, v.w));
        self.fr.end(sc);
        self.fr.overlays(canvas, &th, &m);
    }
}
