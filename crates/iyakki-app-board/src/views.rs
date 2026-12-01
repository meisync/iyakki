//! BOARD, the second layer (rows F-SDK-1220 to F-SDK-1223): add, edit and delete forms with the conflict dialog, the views (columns, table, phases, dependency
//! graph with the critical path, the review cards, agents, test results and coverage), the hand-offs to the AI IDE and the chat tools that go with them.
//! A child of the app's module: it reads and sets the app's own fields. Everything the file or the project holds still comes through the [`BoardPort`].

use super::*;
use iyakki_ui_sdk::boardplus::{self, DepState, Graph, NewRow};
use iyakki_ui_sdk::canvas::{Hit, Role};
use iyakki_ui_sdk::geom::Color;
use iyakki_ui_sdk::scrollarea::View;
use iyakki_ui_sdk::tokens::{Line, Radius};
use iyakki_ui_sdk::widgets::button_with;

/// The phases and priorities a form offers (the file's own may add more).
const PHASES: [&str; 11] = ["P0", "P1", "P2", "P3", "P4", "P5", "P6", "P7", "P8", "P9", "P10"];
const PRIORITIES: [&str; 4] = ["P0", "P1", "P2", "P3"];
/// The views in the order of their buttons (the first is the list).
const VIEWS: [(Screen, &str); 8] = [(Screen::List, "List"), (Screen::Columns, "Columns"), (Screen::Table, "Table"), (Screen::Phases, "Phases"), (Screen::Graph, "Graph"), (Screen::Review, "Review"), (Screen::Agents, "Agents"), (Screen::Tests, "Tests")];
const A_ADD: u32 = A_ACT + 10;
/// The narrowest a column of the Kanban view is, in text sizes.
const COLUMN_EM: f32 = 16.0;
/// A graph node: the width and the height in text sizes.
const NODE_W_EM: f32 = 15.0;
const NODE_H_EM: f32 = 3.0;
/// Two lines of text and the padding make a card.
const CARD_LINES: f32 = 2.0;
/// The most lines a list of unlinked tests or ready rows shows.
const MAX_LINES: usize = 40;
/// The files of an open row that get an Open button.
const MAX_OPEN_FILES: usize = 3;
const FILE_LABEL: usize = 36;
/// The height of a progress bar, in text sizes.
const BAR_EM: f32 = 0.6;
const SECS_DAY: i64 = 86_400;
const PROGRESS_MAX: f64 = 100.0;
/// A quarter of a gap.
const QUARTER: f32 = 0.25;

/// Is the part of the content from `y` to `y + h` wholly inside the window? A control only partly seen is not drawn as one (it could not be pressed with a finger).
fn inside(view: &View, y: f32, h: f32) -> bool {
    y >= view.top && y + h <= view.top + view.h
}

/// A moment as `2026-11-29 14:05` (UTC) from unix seconds.
pub(crate) fn stamp(unix: i64) -> String {
    let days = unix.div_euclid(SECS_DAY);
    let rest = unix.rem_euclid(SECS_DAY);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}", rest / 3600, rest % 3600 / 60)
}

fn list_of(text: &str, sep: char) -> Vec<String> {
    text.split(sep).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
}

fn options_with(base: &[&str], own: &str) -> Vec<String> {
    let mut v: Vec<String> = base.iter().map(|s| s.to_string()).collect();
    if !own.is_empty() && !v.iter().any(|x| x == own) {
        v.insert(0, own.to_string());
    }
    v
}

fn refs(v: &[String]) -> Vec<&str> {
    v.iter().map(String::as_str).collect()
}

fn word(screen: Screen) -> &'static str {
    VIEWS.iter().find(|(s, _)| *s == screen).map_or("row", |(_, w)| *w)
}

// ---- the dialogs

impl BoardApp {
    fn write_blocked(&mut self) -> bool {
        if self.snap.read_only {
            self.say("This workspace is open read-only, so nothing can be changed here.", false);
            return true;
        }
        false
    }

    pub fn open_add(&mut self) {
        if self.write_blocked() {
            return;
        }
        let form = ModalForm::new(A_FORM, "Add a row")
            .with_submit("Add")
            .text("Title", "", "what the row is (required)")
            .required()
            .text("Area", "", "the id prefix, such as F-APP (optional)")
            .choice("Phase", &PHASES, 1, "")
            .choice("Priority", &PRIORITIES, 2, "");
        self.dialog = Some(Dialog { kind: Kind::Add, form });
    }

    pub fn open_edit(&mut self, id: &str) {
        let Some(row) = self.row(id).cloned() else { return };
        if self.write_blocked() {
            return;
        }
        let version = self.port.version().unwrap_or(0);
        let phases = options_with(&PHASES, &row.phase);
        let pris = options_with(&PRIORITIES, &row.priority);
        let at = |v: &[String], x: &str| v.iter().position(|s| s == x).unwrap_or(0);
        let form = ModalForm::new(A_FORM, &format!("Edit {id}"))
            .with_submit("Save")
            .text("Title", &row.title, "what the row is (required)")
            .required()
            .choice("Phase", &refs(&phases), at(&phases, &row.phase), "")
            .choice("Priority", &refs(&pris), at(&pris, &row.priority), "")
            .number("Progress", &row.progress.map(|p| p.to_string()).unwrap_or_default(), Some(0.0), Some(PROGRESS_MAX), "0 to 100")
            .text("Why", &row.notes, "what is done and what is left")
            .text("Add a blocker", "", "what blocks it")
            .text("Waits for", &row.depends, "row ids, such as F-APP-01, F-APP-02");
        self.dialog = Some(Dialog { kind: Kind::Edit(id.to_string(), version, row), form });
    }

    /// The row's lists in one form: its tests, its files and its acceptance lines.
    pub fn open_edit_lists(&mut self, id: &str) {
        let Some(row) = self.row(id).cloned() else { return };
        if self.write_blocked() {
            return;
        }
        let version = self.port.version().unwrap_or(0);
        let form = ModalForm::new(A_FORM, &format!("Tests and files of {id}"))
            .with_submit("Save")
            .text("Tests", &row.tests.join(", "), "test names, separated by commas")
            .text("Files", &row.files.join(", "), "files or globs, separated by commas")
            .text("Acceptance", &row.criteria.join(" | "), "lines separated by |");
        self.dialog = Some(Dialog { kind: Kind::EditLists(id.to_string(), version, row), form });
    }

    /// The choice of a view in one form (a phone shows one button for the views instead of a row of them).
    pub fn goto_views(&mut self) {
        let mut names: Vec<&str> = VIEWS.iter().map(|(_, n)| *n).collect();
        names.push("Add a row");
        let at = VIEWS.iter().position(|(s, _)| *s == self.screen || (*s == Screen::List && self.screen == Screen::Row)).unwrap_or(0);
        let form = ModalForm::new(A_FORM, "Show").with_submit("Show").choice("View", &names, at, "Left and Right change it");
        self.dialog = Some(Dialog { kind: Kind::Views, form });
    }

    /// What can be done with the open row, as one choice.
    pub fn open_actions(&mut self, id: &str) {
        let Some(row) = self.row(id).cloned() else { return };
        let acts: Vec<(String, u32, bool)> = self.row_actions(&row).into_iter().filter(|(_, _, on)| *on).collect();
        if acts.is_empty() {
            self.say("There is nothing else to do with this row here.", false);
            return;
        }
        let names: Vec<&str> = acts.iter().map(|(n, _, _)| n.as_str()).collect();
        let form = ModalForm::new(A_FORM, &format!("{id}: what next?")).with_submit("Do it").choice("Action", &names, 0, "Left and Right change it");
        self.dialog = Some(Dialog { kind: Kind::Actions(acts.iter().map(|(_, a, _)| *a).collect()), form });
    }

    pub fn open_delete(&mut self, id: &str) {
        let Some(row) = self.row(id).cloned() else { return };
        if self.write_blocked() {
            return;
        }
        let form = ModalForm::new(A_FORM, &format!("Delete {id}?")).with_submit("Delete").with_note(&format!("{} will be removed from the file. Undo (u) brings it back until the next change.", row.title));
        self.dialog = Some(Dialog { kind: Kind::Delete(id.to_string()), form });
    }

    pub fn open_assign(&mut self, rows: Vec<String>) {
        if self.write_blocked() {
            return;
        }
        let form = ModalForm::new(A_FORM, "Start an agent").with_submit("Start").with_note(&format!("On {}.", rows.join(", "))).text("Agent", "", "a name, or empty to let the system choose");
        self.dialog = Some(Dialog { kind: Kind::Assign(rows), form });
    }

    pub(crate) fn cancel_dialog(&mut self) {
        if let Some(Dialog { kind: Kind::Conflict(..), .. }) = self.dialog.take() {
            self.reload();
            self.say("Your change was dropped and the new file was read.", false);
        }
    }

    /// What changed in an edit form, compared with the row it was opened on.
    fn edit_of(form: &ModalForm, row: &Row) -> RowEdit {
        let phases = options_with(&PHASES, &row.phase);
        let pris = options_with(&PRIORITIES, &row.priority);
        let mut e = RowEdit::default();
        let title = form.value(0);
        if title != row.title {
            e.title = Some(title);
        }
        let phase = phases.get(form.choice_of(1)).cloned().unwrap_or_default();
        if phase != row.phase {
            e.phase = Some(phase);
        }
        let pri = pris.get(form.choice_of(2)).cloned().unwrap_or_default();
        if pri != row.priority {
            e.priority = Some(pri);
        }
        if let Some(p) = form.number_of(3) {
            let p = p as u32;
            if row.progress != Some(p) {
                e.progress = Some(p);
            }
        }
        let why = form.value(4);
        if why != row.notes {
            e.comment = Some(why);
        }
        let blocker = form.value(5);
        if !blocker.trim().is_empty() {
            e.blocker = Some(blocker);
        }
        let dep = form.value(6);
        if dep.trim() != row.depends.trim() {
            e.depends = Some(dep);
        }
        e
    }

    /// What changed in the lists form.
    fn lists_of(form: &ModalForm, row: &Row) -> RowEdit {
        let mut e = RowEdit::default();
        let tests = list_of(&form.value(0), ',');
        if tests != row.tests {
            e.tests = Some(tests);
        }
        let files = list_of(&form.value(1), ',');
        if files != row.files {
            e.files = Some(files);
        }
        let acc = list_of(&form.value(2), '|');
        if acc != row.criteria {
            e.acceptance = Some(acc);
        }
        e
    }

    pub(crate) fn submit_dialog(&mut self, d: Dialog) {
        match d.kind {
            Kind::Comment(id, to) => {
                let comment = d.form.value(0);
                self.do_move(&id, &to, &comment);
            }
            Kind::Actions(acts) => {
                if let Some(a) = acts.get(d.form.choice_of(0)) {
                    let _ = self.action(*a);
                }
            }
            Kind::Views => {
                let i = d.form.choice_of(0);
                match VIEWS.get(i) {
                    Some((s, _)) => self.goto(*s),
                    None => self.open_add(),
                }
            }
            Kind::Add => {
                let new = NewRow { title: d.form.value(0), area: d.form.value(1), phase: PHASES[d.form.choice_of(2).min(PHASES.len() - 1)].into(), priority: PRIORITIES[d.form.choice_of(3).min(PRIORITIES.len() - 1)].into() };
                let r = self.port.add(&new);
                self.finish_write(r);
            }
            Kind::Edit(id, version, row) => {
                let e = Self::edit_of(&d.form, &row);
                self.submit_edit(id, version, e);
            }
            Kind::EditLists(id, version, row) => {
                let e = Self::lists_of(&d.form, &row);
                self.submit_edit(id, version, e);
            }
            Kind::Conflict(id, e) => {
                let r = self.port.edit(&id, &e);
                self.finish_write(r);
            }
            Kind::Delete(id) => {
                let r = self.port.delete(&id);
                self.finish_write(r);
            }
            Kind::Assign(rows) => {
                let r = self.port.assign(&rows, d.form.value(0).trim());
                self.finish_write(r);
            }
        }
    }

    /// An edit from a form: nothing changed says so, a file that changed meanwhile asks first, else it is written.
    fn submit_edit(&mut self, id: String, version: u64, e: RowEdit) {
        if e.is_empty() {
            self.say("Nothing was changed.", true);
            return;
        }
        if self.port.version().unwrap_or(0) != version {
            let form = ModalForm::new(A_FORM, "The file changed").with_submit("Keep mine").with_note("Another program wrote the features file while this form was open. Keep mine puts it on top of the new file; Cancel drops it and reads the new file.");
            self.dialog = Some(Dialog { kind: Kind::Conflict(id, e), form });
            return;
        }
        let r = self.port.edit(&id, &e);
        self.finish_write(r);
    }

    /// After a call that writes: read again and say what happened; the IDE is told the file changed.
    pub(crate) fn finish_write(&mut self, r: Result<String, String>) {
        match r {
            Ok(t) => {
                self.reload();
                self.say(&t, true);
                self.tell_saved();
            }
            Err(e) => self.say(&e, false),
        }
    }

    pub(crate) fn tell_saved(&mut self) {
        if self.snap.hosted {
            let _ = self.port.hand_off(&HostAct::Saved);
        }
    }

    /// Hand something to the AI IDE; the sentence the port gives is shown.
    pub fn host(&mut self, act: HostAct) -> Result<String, String> {
        let r = self.port.hand_off(&act);
        match &r {
            Ok(t) => self.say(t, true),
            Err(e) => self.say(e, false),
        }
        r
    }

    pub fn run_tests_now(&mut self, coverage: bool) -> Result<String, String> {
        let r = self.port.run_tests(coverage);
        match &r {
            Ok(t) => {
                self.refresh_extras();
                self.say(t, true);
            }
            Err(e) => self.say(e, false),
        }
        r
    }

    pub fn assign_ready(&mut self, rows: &[String], agent: &str) -> Result<String, String> {
        if self.snap.read_only {
            return Err("This workspace is open read-only, so nothing can be changed here.".into());
        }
        let r = self.port.assign(rows, agent);
        match &r {
            Ok(t) => {
                self.refresh_extras();
                self.say(t, true);
            }
            Err(e) => self.say(e, false),
        }
        r
    }

    pub fn mark_reviewed(&mut self, id: &str) {
        if self.write_blocked() {
            return;
        }
        let r = self.port.mark_reviewed(id);
        self.finish_write(r);
    }

    pub fn graph(&self) -> Graph {
        Graph::build(&self.snap.rows)
    }

    /// The view the person is on, as a word.
    pub fn view_name(&self) -> &'static str {
        word(self.screen)
    }

    pub fn goto(&mut self, s: Screen) {
        self.screen = s;
        self.filter_focus = false;
        self.vscroll.to_top();
        if matches!(s, Screen::Tests | Screen::Agents) {
            self.refresh_extras();
        }
    }

    pub(crate) fn fill_table(&mut self) {
        let idx = boardplus::sorted(&self.snap.rows, self.sort.0, self.sort.1, &self.snap.lanes);
        let items: Vec<Item> = idx
            .into_iter()
            .map(|i| {
                let r = &self.snap.rows[i];
                let pct = r.progress.map(|p| format!(" \u{b7} {p}%")).unwrap_or_default();
                Item::new(&r.id, &format!("{}  {}", r.id, cut(&r.title, LABEL_CHARS))).with_detail(&format!("{} \u{b7} {} \u{b7} {}{pct}", r.status, r.phase, r.priority))
            })
            .collect();
        self.table.set_items(items);
    }

    /// The ids on the table now, in the order of the sorted column.
    pub fn table_ids(&self) -> Vec<String> {
        let items = self.table.items();
        self.table.rows().into_iter().filter_map(|i| items.get(i)).map(|i| i.id.clone()).collect()
    }

    pub fn set_sort(&mut self, key: SortKey, desc: bool) {
        self.sort = (key, desc);
        self.fill_table();
    }

    // ---- keys and taps

    pub(crate) fn view_key(&mut self, c: char) -> bool {
        match (self.screen, c) {
            (_, 'c') => self.goto(Screen::Columns),
            (_, 't') => self.goto(Screen::Table),
            (_, 'p') => self.goto(Screen::Phases),
            (_, 'g') => self.goto(Screen::Graph),
            (_, 'v') => self.goto(Screen::Review),
            (_, 'a') => self.goto(Screen::Agents),
            (_, 'n') => self.open_add(),
            (Screen::Row, 'e') => {
                if let Some(id) = self.open.clone() {
                    self.open_edit(&id);
                }
            }
            (Screen::Row, 'l') => {
                if let Some(id) = self.open.clone() {
                    self.open_edit_lists(&id);
                }
            }
            (Screen::Row, 'x') => {
                if let Some(id) = self.open.clone() {
                    self.open_delete(&id);
                }
            }
            (_, 'e') => self.goto(Screen::Tests),
            (Screen::Table, 's') => {
                let i = SortKey::ALL.iter().position(|k| *k == self.sort.0).unwrap_or(0);
                self.set_sort(SortKey::ALL[(i + 1) % SortKey::ALL.len()], false);
            }
            (Screen::Table, 'd') => self.set_sort(self.sort.0, !self.sort.1),
            _ => return false,
        }
        true
    }

    pub(crate) fn view_action(&mut self, a: u32) -> bool {
        if let Some(i) = a.checked_sub(A_VIEW).filter(|i| (*i as usize) < VIEWS.len()) {
            self.goto(VIEWS[i as usize].0);
            return true;
        }
        if let Some(i) = a.checked_sub(A_SORT).filter(|i| (*i as usize) < SortKey::ALL.len()) {
            let k = SortKey::ALL[i as usize];
            self.set_sort(k, if k == self.sort.0 { !self.sort.1 } else { false });
            return true;
        }
        if self.table.owns(a) {
            self.table.action(a);
            if let Some(id) = self.table.take_activated() {
                self.open_row(&id);
            }
            return true;
        }
        if let Some(i) = a.checked_sub(A_CARD).filter(|i| (*i as usize) < MAX_HITS) {
            if let Some(id) = self.snap.rows.get(i as usize).map(|r| r.id.clone()) {
                self.open_row(&id);
            }
            return true;
        }
        if let Some(i) = a.checked_sub(A_NODE).filter(|i| (*i as usize) < MAX_HITS) {
            if let Some(id) = self.graph().nodes.get(i as usize).map(|n| n.0.clone()) {
                self.open_row(&id);
            }
            return true;
        }
        if let Some(i) = a.checked_sub(A_REVIEW).filter(|i| (*i as usize) < MAX_HITS) {
            let ids: Vec<String> = boardplus::review_rows(&self.snap.rows).iter().map(|r| r.id.clone()).collect();
            if let Some(id) = ids.get(i as usize) {
                self.mark_reviewed(id);
            }
            return true;
        }
        if let Some(i) = a.checked_sub(A_OPEN_FILE).filter(|i| (*i as usize) <= MAX_OPEN_FILES) {
            if let Some(row) = self.open.as_deref().and_then(|id| self.row(id)).cloned() {
                let target = if (i as usize) < MAX_OPEN_FILES { row.files.get(i as usize).cloned() } else { row.tests.first().cloned() };
                if let Some(t) = target {
                    let _ = self.host(HostAct::OpenFile(t, 0));
                }
            }
            return true;
        }
        if a == A_HOST {
            let _ = self.host(HostAct::FullScreen);
            return true;
        }
        if a == A_HOST + 1 {
            let _ = self.host(HostAct::Close);
            return true;
        }
        if (A_ACT..=A_MORE).contains(&a) {
            let id = self.open.clone().unwrap_or_default();
            match a - A_ACT {
                0 => self.open_edit(&id),
                1 => self.open_delete(&id),
                2 => {
                    if let Some(r) = self.row(&id).cloned() {
                        let _ = self.host(HostAct::AskAssistant(format!("Work on {}: {}", r.id, r.title)));
                    }
                }
                3 => self.open_assign(vec![id]),
                8 => self.open_edit_lists(&id),
                9 => self.goto_views(),
                11 => self.open_actions(&id),
                4 => {
                    let _ = self.host(HostAct::OpenNotes(Some(id)));
                }
                5 => {
                    let _ = self.run_tests_now(false);
                }
                6 => {
                    let _ = self.run_tests_now(true);
                }
                7 => {
                    let ready = self.graph().ready();
                    if ready.is_empty() {
                        self.say("No row is ready to start.", false);
                    } else {
                        self.open_assign(ready);
                    }
                }
                10 => self.open_add(),
                _ => return false,
            }
            return true;
        }
        false
    }

    // ---- the open row's extras

    /// Every action of an open row as a button: the moves to the other statuses, then the extras.
    pub(crate) fn row_actions(&self, row: &Row) -> Vec<(String, u32, bool)> {
        let rw = !self.snap.read_only;
        let mut v: Vec<(String, u32, bool)> = self.snap.lanes.iter().enumerate().filter(|(_, l)| **l != row.status).map(|(i, l)| (format!("Move to {l}"), A_MOVE + i as u32, rw)).collect();
        v.extend(self.row_buttons(row));
        v
    }

    /// The buttons added to an open row: edit, delete, the hand-offs and an agent.
    pub(crate) fn row_buttons(&self, row: &Row) -> Vec<(String, u32, bool)> {
        let rw = !self.snap.read_only;
        let hosted = self.snap.hosted;
        let ready = self.graph().state(&row.id).is_some_and(DepState::is_ready) && row.status != "done" && row.status != "deprecated";
        let mut v = vec![("Edit".to_string(), A_ACT, rw), ("Edit tests and files".to_string(), A_ACT + 8, rw), ("Delete".to_string(), A_ACT + 1, rw), ("Ask assistant".to_string(), A_ACT + 2, hosted), ("Assign to an agent".to_string(), A_ACT + 3, rw && ready), ("Notes".to_string(), A_ACT + 4, hosted)];
        for (i, f) in row.files.iter().take(MAX_OPEN_FILES).enumerate() {
            v.push((format!("Open {}", cut(f, FILE_LABEL)), A_OPEN_FILE + i as u32, hosted));
        }
        if let Some(t) = row.tests.first() {
            v.push((format!("Open test {}", cut(t.rsplit("::").next().unwrap_or(t), FILE_LABEL)), A_OPEN_FILE + MAX_OPEN_FILES as u32, hosted));
        }
        v
    }

    /// What an open row says besides its own cells: what it waits for, its files, its test results and coverage, and its agent.
    pub(crate) fn row_extra_blocks(&self, row: &Row, th: &Theme, cap: f32, body: f32) -> Vec<(String, f32, TextStyle, Color)> {
        let mut b: Vec<(String, f32, TextStyle, Color)> = Vec::new();
        let g = self.graph();
        if !row.depends.trim().is_empty() {
            b.push(("Waits for".into(), cap, TextStyle::Bold, th.dim));
            b.push((row.depends.clone(), body, TextStyle::Regular, th.text));
            if let Some(s) = g.state(&row.id) {
                b.push((format!("{} \u{b7} unblocks {}", s.label(), g.unblocks(&row.id)), cap, TextStyle::Regular, th.muted));
            }
        }
        if !row.files.is_empty() {
            b.push((format!("Files ({})", row.files.len()), cap, TextStyle::Bold, th.dim));
            for f in &row.files {
                b.push((f.clone(), cap, TextStyle::Mono, th.muted));
            }
        }
        if let Some(rep) = &self.report {
            let mut line = rep.for_row(&row.id).map(|s| s.label()).unwrap_or_default();
            if let Some(p) = rep.coverage_of(&row.id) {
                if !line.is_empty() {
                    line.push_str(" \u{b7} ");
                }
                line.push_str(&format!("coverage {p}%"));
            }
            if !line.is_empty() {
                b.push(("Last test run".into(), cap, TextStyle::Bold, th.dim));
                b.push((line, body, TextStyle::Regular, th.text));
            }
        }
        if !row.agent.is_empty() {
            b.push(("Agent".into(), cap, TextStyle::Bold, th.dim));
            b.push((row.agent.clone(), body, TextStyle::Regular, th.text));
        }
        b
    }

    // ---- drawing

    pub(crate) fn draw_view_buttons(&self, c: &mut dyn Canvas, cx: &UiCx, area: Rect, class: SizeClass) -> f32 {
        if class == SizeClass::Compact {
            return area.y;
        }
        let (th, m) = (*cx.colors(), cx.metrics());
        let review = boardplus::review_rows(&self.snap.rows).len();
        let mut labels: Vec<(String, u32, bool, bool)> = Vec::new();
        for (i, (s, name)) in VIEWS.iter().enumerate() {
            let label = match s {
                Screen::Review => format!("{name} {review}"),
                Screen::Agents => format!("{name} {}", self.agents.len()),
                _ => (*name).to_string(),
            };
            let on = self.screen == *s || (*s == Screen::List && self.screen == Screen::Row);
            labels.push((label, A_VIEW + i as u32, on, true));
        }
        labels.push(("Add row".into(), A_ADD, false, !self.snap.read_only));
        let specs: Vec<ButtonSpec> = labels
            .iter()
            .map(|(l, a, on, en)| {
                let mut b = ButtonSpec::new(l, *a, *on);
                b.enabled = *en;
                b
            })
            .collect();
        widgets::button_flow(c, &th, &m, area, &specs).bottom
    }

    pub(crate) fn draw_members(&self, c: &mut dyn Canvas, cx: &UiCx, area: Rect) -> f32 {
        if self.members.is_empty() {
            return area.y;
        }
        let (th, m) = (*cx.colors(), cx.metrics());
        let cap = m.size(TypeRole::Caption);
        let text = format!("Fleet: {}", self.members.iter().map(|x| format!("{} ({})", x.label, if x.up { "up" } else { "down" })).collect::<Vec<_>>().join(" \u{b7} "));
        let t = fit(c, cap, &text, TextStyle::Regular, area.w);
        c.text(area.x, area.y, cap, th.muted, &t, TextStyle::Regular);
        area.y + cap * ROW_EM + m.gap(Space::Xs)
    }

    pub(crate) fn draw_screen(&mut self, c: &mut dyn Canvas, cx: &UiCx, area: Rect) {
        match self.screen {
            Screen::Columns => self.draw_columns(c, cx, area),
            Screen::Table => self.draw_table(c, cx, area),
            Screen::Phases => self.draw_phases(c, cx, area),
            Screen::Graph => self.draw_graph(c, cx, area),
            Screen::Review => self.draw_review(c, cx, area),
            Screen::Agents => self.draw_agents(c, cx, area),
            Screen::Tests => self.draw_tests(c, cx, area),
            Screen::List | Screen::Row => {}
        }
    }

    fn lane_tone(th: &Theme, status: &str) -> Color {
        BoardApp::tone(th, status)
    }

    fn draw_columns(&mut self, c: &mut dyn Canvas, cx: &UiCx, area: Rect) {
        let (th, m) = (*cx.colors(), cx.metrics());
        let (body, cap, gap) = (m.size(TypeRole::Body), m.size(TypeRole::Caption), m.gap(Space::Sm));
        let mut sc = std::mem::replace(&mut self.vscroll, ScrollArea::new(A_SCROLL2));
        let snap = &self.snap;
        sc.draw(c, &th, &m, area, &mut |cc, view| {
            let n = snap.lanes.len().max(1);
            let min_w = body * COLUMN_EM;
            let side = (view.w - gap * (n as f32 - 1.0)) / n as f32 >= min_w;
            let col_w = if side { (view.w - gap * (n as f32 - 1.0)) / n as f32 } else { view.w };
            let card_h = (body * ROW_EM * CARD_LINES + gap).max(m.min_target());
            let head_h = body * ROW_EM + gap;
            let mut total = 0.0f32;
            let mut y = 0.0f32;
            for (li, lane) in snap.lanes.iter().enumerate() {
                let x0 = if side { li as f32 * (col_w + gap) } else { 0.0 };
                if side {
                    y = 0.0;
                }
                let count = snap.rows.iter().filter(|r| &r.status == lane).count();
                cc.text(x0, y, body, Self::lane_tone(&th, lane), &format!("{lane} {count}"), TextStyle::Bold);
                y += head_h;
                for (i, r) in snap.rows.iter().enumerate().filter(|(_, r)| &r.status == lane) {
                    let rect = Rect::new(x0, y, col_w, card_h);
                    widgets::panel(cc, &th, &m, rect);
                    let t = fit(cc, cap, &format!("{}  {}", r.id, r.title), TextStyle::Regular, col_w - 2.0 * gap);
                    cc.text(x0 + gap, y + gap / 2.0, cap, th.text, &t, TextStyle::Regular);
                    let meta = format!("{} \u{b7} {}{}", r.phase, r.priority, r.progress.map(|p| format!(" \u{b7} {p}%")).unwrap_or_default());
                    cc.text(x0 + gap, y + gap / 2.0 + cap * ROW_EM, cap, th.muted, &meta, TextStyle::Regular);
                    if i < MAX_HITS && inside(&view, y, card_h) {
                        cc.hit(rect, Hit::new(A_CARD + i as u32, format!("{} {}", r.id, r.title), Role::Button));
                    }
                    y += card_h + gap;
                }
                total = total.max(y);
            }
            total
        });
        self.vscroll = sc;
    }

    fn draw_table(&mut self, c: &mut dyn Canvas, cx: &UiCx, area: Rect) {
        let (th, m) = (*cx.colors(), cx.metrics());
        let labels: Vec<String> = SortKey::ALL.iter().map(|k| if *k == self.sort.0 { format!("{} ({})", k.label(), if self.sort.1 { "desc" } else { "asc" }) } else { k.label().to_string() }).collect();
        let specs: Vec<ButtonSpec> = labels.iter().enumerate().map(|(i, l)| ButtonSpec::new(l, A_SORT + i as u32, SortKey::ALL[i] == self.sort.0)).collect();
        let y = widgets::button_flow(c, &th, &m, area, &specs).bottom + m.gap(Space::Md);
        let room = Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0));
        if room.h < self.list_need(&m) {
            return;
        }
        self.table.draw(c, &th, &m, room);
        self.route.region(REGION_LIST, room);
    }

    fn draw_phases(&mut self, c: &mut dyn Canvas, cx: &UiCx, area: Rect) {
        let (th, m) = (*cx.colors(), cx.metrics());
        let (body, cap, gap) = (m.size(TypeRole::Body), m.size(TypeRole::Caption), m.gap(Space::Sm));
        let lines: Vec<PhaseLine> = boardplus::phases(&self.snap.rows);
        let mut sc = std::mem::replace(&mut self.vscroll, ScrollArea::new(A_SCROLL2));
        sc.draw(c, &th, &m, area, &mut |cc, view| {
            if lines.is_empty() {
                cc.text(0.0, 0.0, body, th.muted, "No rows on this board yet.", TextStyle::Regular);
                return body * ROW_EM;
            }
            let mut y = 0.0f32;
            for l in &lines {
                cc.text(0.0, y, body, th.text, &format!("{}  \u{b7}  {} rows  \u{b7}  {}% done", l.phase, l.total, l.percent), TextStyle::Bold);
                y += body * ROW_EM;
                let bar_h = (body * BAR_EM).max(m.line(Line::Thick));
                let total = l.total.max(1) as f32;
                let mut x = 0.0f32;
                cc.rect(Rect::new(0.0, y, view.w, bar_h), th.well);
                for (n, col) in [(l.done, th.ok), (l.partial, th.amber), (l.blocked, th.err), (l.planned, th.accent)] {
                    let w = view.w * n as f32 / total;
                    if w > 0.0 {
                        cc.rect(Rect::new(x, y, w, bar_h), col);
                        x += w;
                    }
                }
                y += bar_h + gap / 2.0;
                cc.text(0.0, y, cap, th.muted, &format!("done {} \u{b7} partial {} \u{b7} planned {} \u{b7} blocked {}", l.done, l.partial, l.planned, l.blocked), TextStyle::Regular);
                y += cap * ROW_EM + gap * 2.0;
            }
            y
        });
        self.vscroll = sc;
    }

    fn draw_graph(&mut self, c: &mut dyn Canvas, cx: &UiCx, area: Rect) {
        let (th, m) = (*cx.colors(), cx.metrics());
        let (body, cap, gap) = (m.size(TypeRole::Body), m.size(TypeRole::Caption), m.gap(Space::Md));
        let g = self.graph();
        let mut sc = std::mem::replace(&mut self.vscroll, ScrollArea::new(A_SCROLL2));
        sc.draw(c, &th, &m, area, &mut |cc, view| {
            let layers = g.layers();
            let mut y = 0.0f32;
            if layers.is_empty() {
                let t = fit(cc, body, "No row waits for another yet. Edit a row and name the ids it waits for.", TextStyle::Regular, view.w);
                cc.text(0.0, y, body, th.muted, &t, TextStyle::Regular);
                return body * ROW_EM;
            }
            let crit = g.critical_path();
            if let Some(cy) = g.cycle() {
                let t = fit(cc, cap, &format!("A loop: {}", cy.join(" -> ")), TextStyle::Bold, view.w);
                cc.text(0.0, y, cap, th.err, &t, TextStyle::Bold);
                y += cap * ROW_EM;
            }
            let line = if crit.is_empty() { "Critical path: none".to_string() } else { format!("Critical path ({} rows): {}", crit.len(), crit.join(" -> ")) };
            let t = fit(cc, cap, &line, TextStyle::Regular, view.w);
            cc.text(0.0, y, cap, th.amber, &t, TextStyle::Regular);
            y += cap * ROW_EM;
            let ready = g.ready();
            let t = fit(cc, cap, &format!("Ready now: {}", if ready.is_empty() { "none".to_string() } else { ready.join(", ") }), TextStyle::Regular, view.w);
            cc.text(0.0, y, cap, th.ok, &t, TextStyle::Regular);
            y += cap * ROW_EM + gap;
            let (nw, nh) = ((body * NODE_W_EM).min(view.w), (body * NODE_H_EM).max(m.min_target()));
            let per = (((view.w + gap) / (nw + gap)) as usize).max(1);
            let mut at: Vec<(String, Rect)> = Vec::new();
            for layer in &layers {
                for (k, id) in layer.iter().enumerate() {
                    let (col, sub) = (k % per, k / per);
                    at.push((id.clone(), Rect::new(col as f32 * (nw + gap), y + sub as f32 * (nh + gap), nw, nh)));
                }
                y += (layer.len().div_ceil(per)) as f32 * (nh + gap) + gap;
            }
            let find = |id: &str| at.iter().find(|(i, _)| i == id).map(|(_, r)| *r);
            for (id, ds) in &g.deps {
                let Some(to) = find(id) else { continue };
                for d in ds {
                    let Some(from) = find(d) else { continue };
                    let on_path = crit.windows(2).any(|w| w[0] == *d && w[1] == *id);
                    cc.line(from.x + from.w / 2.0, from.bottom(), to.x + to.w / 2.0, to.y, if on_path { m.line(Line::Thick) } else { m.line(Line::Normal) }, if on_path { th.amber } else { th.muted });
                }
            }
            for (id, r) in &at {
                let Some(ni) = g.nodes.iter().position(|n| &n.0 == id) else { continue };
                let node = &g.nodes[ni];
                let col = match g.state(id) {
                    Some(DepState::Done) => th.muted,
                    Some(DepState::Ready) => th.ok,
                    Some(DepState::Waiting(_)) => th.accent,
                    _ => th.err,
                };
                widgets::panel(cc, &th, &m, *r);
                cc.outline(*r, m.radius(Radius::Lg), if crit.contains(id) { m.line(Line::Thick) } else { m.line(Line::Hair) }, if crit.contains(id) { th.amber } else { col });
                let t = fit(cc, cap, &node.0, TextStyle::Bold, nw - gap);
                cc.text(r.x + gap / 2.0, r.y + gap * QUARTER, cap, col, &t, TextStyle::Bold);
                let t = fit(cc, cap, &node.1, TextStyle::Regular, nw - gap);
                cc.text(r.x + gap / 2.0, r.y + gap * QUARTER + cap * ROW_EM, cap, th.text, &t, TextStyle::Regular);
                if ni < MAX_HITS && inside(&view, r.y, r.h) {
                    cc.hit(*r, Hit::new(A_NODE + ni as u32, format!("{} {}", node.0, g.state(id).map(|s| s.label()).unwrap_or_default()), Role::Button));
                }
            }
            y
        });
        self.vscroll = sc;
    }

    fn draw_review(&mut self, c: &mut dyn Canvas, cx: &UiCx, area: Rect) {
        let (th, m) = (*cx.colors(), cx.metrics());
        let (body, cap, gap) = (m.size(TypeRole::Body), m.size(TypeRole::Caption), m.gap(Space::Sm));
        let read_only = self.snap.read_only;
        let rows: Vec<(usize, Row)> = self.snap.rows.iter().enumerate().filter(|(_, r)| r.status == "review").map(|(i, r)| (i, r.clone())).collect();
        let mut sc = std::mem::replace(&mut self.vscroll, ScrollArea::new(A_SCROLL2));
        sc.draw(c, &th, &m, area, &mut |cc, view| {
            if rows.is_empty() {
                cc.text(0.0, 0.0, body, th.muted, "Nothing waits for your OK.", TextStyle::Regular);
                return body * ROW_EM;
            }
            let mut y = 0.0f32;
            for (k, (i, r)) in rows.iter().enumerate() {
                let btn_h = m.control_h().max(m.min_target());
                let card_h = body * ROW_EM + cap * ROW_EM * CARD_LINES + btn_h + gap * CARD_LINES;
                let rect = Rect::new(0.0, y, view.w, card_h);
                widgets::panel(cc, &th, &m, rect);
                let t = fit(cc, body, &format!("{}  {}", r.id, r.title), TextStyle::Bold, view.w - 2.0 * gap);
                cc.text(gap, y + gap / 2.0, body, th.text, &t, TextStyle::Bold);
                let t = fit(cc, cap, &r.notes, TextStyle::Regular, view.w - 2.0 * gap);
                cc.text(gap, y + gap / 2.0 + body * ROW_EM, cap, th.muted, &t, TextStyle::Regular);
                let open_h = (body * ROW_EM + gap).max(m.min_target());
                if *i < MAX_HITS && inside(&view, y, open_h) {
                    cc.hit(Rect::new(0.0, y, view.w, open_h), Hit::new(A_CARD + *i as u32, format!("Open {}", r.id), Role::Button));
                }
                let by = y + card_h - btn_h - gap / 2.0;
                if read_only {
                    cc.text(gap, by, cap, th.muted, "Open read-only: nothing can be changed here.", TextStyle::Regular);
                } else if inside(&view, by, btn_h) {
                    let w = widgets::button_width(cc, &m, "Mark done");
                    let mut spec = ButtonSpec::new("Mark done", A_REVIEW + k as u32, true);
                    spec.enabled = true;
                    button_with(cc, &th, &m, Rect::new(gap, by, w, btn_h), &spec);
                }
                y += card_h + gap;
            }
            y
        });
        self.vscroll = sc;
    }

    fn draw_agents(&mut self, c: &mut dyn Canvas, cx: &UiCx, area: Rect) {
        let (th, m) = (*cx.colors(), cx.metrics());
        let (body, cap, gap) = (m.size(TypeRole::Body), m.size(TypeRole::Caption), m.gap(Space::Md));
        let ready = self.graph().ready();
        let ready_text = if ready.is_empty() { "none".to_string() } else { ready.iter().take(MAX_LINES).cloned().collect::<Vec<_>>().join(", ") };
        let specs = [{
            let mut b = ButtonSpec::new("Assign ready rows", A_ACT + 7, true);
            b.enabled = !ready.is_empty() && !self.snap.read_only;
            b
        }];
        let y = widgets::button_flow(c, &th, &m, area, &specs).bottom + gap;
        let room = Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0));
        let agents = self.agents.clone();
        let mut sc = std::mem::replace(&mut self.vscroll, ScrollArea::new(A_SCROLL2));
        sc.draw(c, &th, &m, room, &mut |cc, view| {
            let mut y = 0.0f32;
            if agents.is_empty() {
                cc.text(0.0, y, body, th.muted, "No agent is working on this board.", TextStyle::Regular);
                y += body * ROW_EM;
            }
            for a in &agents {
                let head = if a.engine.is_empty() { a.name.clone() } else { format!("{} \u{b7} {}", a.name, a.engine) };
                let t = fit(cc, body, &format!("{head}  \u{b7}  {}  \u{b7}  {}%", a.state, a.progress), TextStyle::Bold, view.w);
                cc.text(0.0, y, body, th.text, &t, TextStyle::Bold);
                y += body * ROW_EM;
                let t = fit(cc, cap, &format!("rows: {}", a.rows.join(", ")), TextStyle::Regular, view.w);
                cc.text(0.0, y, cap, th.muted, &t, TextStyle::Regular);
                y += cap * ROW_EM;
                if !a.last.is_empty() {
                    let t = fit(cc, cap, &a.last, TextStyle::Regular, view.w);
                    cc.text(0.0, y, cap, th.dim, &t, TextStyle::Regular);
                    y += cap * ROW_EM;
                }
                y += gap;
            }
            let t = fit(cc, body, &format!("Ready to start ({}): {ready_text}", ready.len()), TextStyle::Regular, view.w);
            cc.text(0.0, y, body, th.ok, &t, TextStyle::Regular);
            y + body * ROW_EM
        });
        self.vscroll = sc;
    }

    fn draw_tests(&mut self, c: &mut dyn Canvas, cx: &UiCx, area: Rect) {
        let (th, m) = (*cx.colors(), cx.metrics());
        let (body, cap, gap) = (m.size(TypeRole::Body), m.size(TypeRole::Caption), m.gap(Space::Md));
        let specs = [ButtonSpec::new("Run tests", A_ACT + 5, true), ButtonSpec::new("Run coverage", A_ACT + 6, false)];
        let y = widgets::button_flow(c, &th, &m, area, &specs).bottom + gap;
        let room = Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0));
        let rep = self.report.clone();
        let mut sc = std::mem::replace(&mut self.vscroll, ScrollArea::new(A_SCROLL2));
        sc.draw(c, &th, &m, room, &mut |cc, view| {
            let Some(r) = &rep else {
                let t = fit(cc, body, boardplus_no_tests(), TextStyle::Regular, view.w);
                cc.text(0.0, 0.0, body, th.muted, &t, TextStyle::Regular);
                return body * ROW_EM;
            };
            let mut y = 0.0f32;
            let ran = if r.ran_at > 0 { format!("Last run {} UTC", stamp(r.ran_at)) } else { "No run yet".to_string() };
            let cov = r.coverage.map(|p| format!(" \u{b7} coverage {p}%")).unwrap_or_default();
            cc.text(0.0, y, body, th.text, &format!("{ran}{cov}"), TextStyle::Bold);
            y += body * ROW_EM + gap;
            for (id, s) in r.rows.iter().take(MAX_LINES * MAX_LINES) {
                let col = if s.failed > 0 { th.err } else if s.listed > 0 && s.passed == s.listed { th.ok } else { th.muted };
                let c2 = r.coverage_of(id).map(|p| format!(" \u{b7} coverage {p}%")).unwrap_or_default();
                let t = fit(cc, cap, &format!("{id}  {}{c2}", s.label()), TextStyle::Regular, view.w);
                cc.text(0.0, y, cap, col, &t, TextStyle::Regular);
                y += cap * ROW_EM;
            }
            if !r.unlinked.is_empty() {
                y += gap;
                cc.text(0.0, y, cap, th.dim, &format!("Tests no row lists ({})", r.unlinked.len()), TextStyle::Bold);
                y += cap * ROW_EM;
                for t in r.unlinked.iter().take(MAX_LINES) {
                    let t = fit(cc, cap, t, TextStyle::Mono, view.w);
                    cc.text(0.0, y, cap, th.muted, &t, TextStyle::Mono);
                    y += cap * ROW_EM;
                }
            }
            y
        });
        self.vscroll = sc;
    }
}

fn boardplus_no_tests() -> &'static str {
    iyakki_ui_sdk::board::NO_TESTS
}

// ---- the chat tools

fn obj(props: &str) -> String {
    format!(r#"{{"type":"object","properties":{props}}}"#)
}

/// The tools of the second layer. Reads and the view's own choice are free; everything that writes the file, runs the project's commands or starts an agent asks.
pub(crate) fn tools_more() -> Vec<ToolSpec> {
    vec![
        ToolSpec::new("board_view", "Show a view of the board: list, columns, table, phases, graph, review, agents or tests; for the table also the column to sort by and whether to reverse it", &obj(r#"{"view":{"type":"string"},"sort":{"type":"string","description":"ID, Status, Phase, Priority, Progress or Title"},"desc":{"type":"boolean"}}"#), false),
        ToolSpec::new("board_row_add", "Add a row (status planned) to the features file", &obj(r#"{"title":{"type":"string"},"area":{"type":"string","description":"the id prefix, such as F-APP"},"phase":{"type":"string"},"priority":{"type":"string"}}"#), true),
        ToolSpec::new(
            "board_row_edit",
            "Change fields of a row: title, phase, priority, progress, comment, blocker, tests, files, acceptance, depends (row ids it waits for)",
            &obj(r#"{"id":{"type":"string"},"title":{"type":"string"},"phase":{"type":"string"},"priority":{"type":"string"},"progress":{"type":"integer"},"comment":{"type":"string"},"blocker":{"type":"string"},"tests":{"type":"string","description":"comma separated"},"files":{"type":"string","description":"comma separated"},"acceptance":{"type":"string","description":"separated by |"},"depends":{"type":"string"}}"#),
            true,
        ),
        ToolSpec::new("board_row_delete", "Delete a row from the features file (undo brings it back)", &obj(r#"{"id":{"type":"string"}}"#), true),
        ToolSpec::new("board_review_ok", "Give the person's OK on a row in review: it becomes done and counts as verified", &obj(r#"{"id":{"type":"string"}}"#), true),
        ToolSpec::new("board_graph", "Say what rows wait for, which rows are ready to start, the critical path and any loop", &obj("{}"), false),
        ToolSpec::new("board_tests_status", "Say the last test and coverage results: overall, per row (optionally one row), and the tests no row lists", &obj(r#"{"id":{"type":"string"}}"#), false),
        ToolSpec::new("board_tests_run", "Run the project's tests, or its coverage command", &obj(r#"{"coverage":{"type":"boolean"}}"#), true),
        ToolSpec::new("board_agents", "List the agents working on rows of this board", &obj("{}"), false),
        ToolSpec::new("board_assign", "Start an agent on rows that are ready (ids separated by commas); the agent name may be empty", &obj(r#"{"rows":{"type":"string"},"agent":{"type":"string"}}"#), true),
        ToolSpec::new("board_open_file", "Open a file of the project in the AI IDE at a line", &obj(r#"{"path":{"type":"string"},"line":{"type":"integer"}}"#), false),
        ToolSpec::new("board_host", "Hand something to the AI IDE: full_screen, close, notes or save_notice", &obj(r#"{"act":{"type":"string"},"note":{"type":"string"}}"#), false),
    ]
}

fn pick_edit(args: &Args) -> RowEdit {
    RowEdit {
        title: args.str("title").map(str::to_string),
        phase: args.str("phase").map(str::to_string),
        priority: args.str("priority").map(str::to_string),
        progress: args.uint("progress").map(|p| p as u32),
        comment: args.str("comment").map(str::to_string),
        blocker: args.str("blocker").map(str::to_string),
        tests: args.str("tests").map(|t| list_of(t, ',')),
        files: args.str("files").map(|t| list_of(t, ',')),
        acceptance: args.str("acceptance").map(|t| list_of(t, '|')),
        depends: args.str("depends").map(str::to_string),
    }
}

impl BoardApp {
    /// What the last action said, as a tool's answer.
    fn said(&self, none: &str) -> Result<String, String> {
        match &self.status {
            Some((t, true)) => Ok(t.clone()),
            Some((e, false)) => Err(e.clone()),
            None => Err(none.to_string()),
        }
    }

    pub(crate) fn run_tool_more(&mut self, tool: &str, args: &Args) -> Result<String, String> {
        let id = args.str("id").unwrap_or("").trim().to_string();
        match tool {
            "board_view" => {
                if let Some(v) = args.str("view") {
                    let Some((s, _)) = VIEWS.iter().find(|(_, n)| n.eq_ignore_ascii_case(v.trim())) else {
                        return Err(format!("there is no view `{v}`; the views are {}", VIEWS.iter().map(|(_, n)| n.to_lowercase()).collect::<Vec<_>>().join(", ")));
                    };
                    self.goto(*s);
                }
                if let Some(k) = args.str("sort") {
                    let Some(key) = SortKey::parse(k) else { return Err(format!("there is no column `{k}`; the columns are ID, Status, Phase, Priority, Progress, Title")) };
                    self.set_sort(key, args.bool("desc").unwrap_or(false));
                } else if let Some(d) = args.bool("desc") {
                    self.set_sort(self.sort.0, d);
                }
                Ok(format!("The board shows the {} view.", self.view_name().to_lowercase()))
            }
            "board_row_add" => {
                if self.snap.read_only {
                    return Err("This workspace is open read-only, so nothing can be changed here.".into());
                }
                let new = NewRow { title: args.str("title").unwrap_or("").to_string(), area: args.str("area").unwrap_or("").to_string(), phase: args.str("phase").unwrap_or("").to_string(), priority: args.str("priority").unwrap_or("").to_string() };
                let r = self.port.add(&new);
                self.finish_write(r.clone());
                r
            }
            "board_row_edit" => {
                if self.snap.read_only {
                    return Err("This workspace is open read-only, so nothing can be changed here.".into());
                }
                let e = pick_edit(args);
                if id.is_empty() || e.is_empty() {
                    return Err("say which row (id) and what to change".into());
                }
                let r = self.port.edit(&id, &e);
                self.finish_write(r.clone());
                r
            }
            "board_row_delete" => {
                if self.snap.read_only {
                    return Err("This workspace is open read-only, so nothing can be changed here.".into());
                }
                let r = self.port.delete(&id);
                self.finish_write(r.clone());
                r
            }
            "board_review_ok" => {
                self.mark_reviewed(&id);
                self.said("Nothing was changed.")
            }
            "board_graph" => {
                let g = self.graph();
                let crit = g.critical_path();
                let ready = g.ready();
                let mut s = format!("{} rows are linked by dependencies. Ready now: {}. ", g.connected().len(), if ready.is_empty() { "none".to_string() } else { ready.join(", ") });
                s.push_str(&if crit.is_empty() { "No critical path.".to_string() } else { format!("Critical path: {}.", crit.join(" -> ")) });
                if let Some(c) = g.cycle() {
                    s.push_str(&format!(" A loop: {}.", c.join(" -> ")));
                }
                if !id.is_empty() {
                    match g.state(&id) {
                        Some(st) => s.push_str(&format!(" {id}: {}.", st.label())),
                        None => return Err(format!("There is no row {id}.")),
                    }
                }
                Ok(s)
            }
            "board_tests_status" => {
                self.refresh_extras();
                let Some(r) = &self.report else { return Err(iyakki_ui_sdk::board::NO_TESTS.into()) };
                if !id.is_empty() {
                    let l = r.for_row(&id).map(|s| s.label()).unwrap_or_default();
                    let cov = r.coverage_of(&id).map(|p| format!(", coverage {p}%")).unwrap_or_default();
                    return Ok(format!("{id}: {}{cov}", if l.is_empty() { "no test listed".to_string() } else { l }));
                }
                let failing = r.rows.iter().filter(|(_, s)| s.failed > 0).map(|(i, _)| i.clone()).collect::<Vec<_>>();
                Ok(format!("{} rows list tests; overall coverage {}; {} tests no row lists; failing rows: {}.", r.rows.iter().filter(|(_, s)| s.listed > 0).count(), r.coverage.map_or("unknown".to_string(), |p| format!("{p}%")), r.unlinked.len(), if failing.is_empty() { "none".to_string() } else { failing.join(", ") }))
            }
            "board_tests_run" => self.run_tests_now(args.bool("coverage").unwrap_or(false)),
            "board_agents" => {
                self.refresh_extras();
                if self.agents.is_empty() {
                    return Ok("No agent is working on this board.".into());
                }
                Ok(self.agents.iter().map(|a| format!("{} ({}, {}%) on {}", a.name, a.state, a.progress, a.rows.join(", "))).collect::<Vec<_>>().join("; "))
            }
            "board_assign" => {
                let rows = list_of(args.str("rows").unwrap_or(""), ',');
                self.assign_ready(&rows, args.str("agent").unwrap_or("").trim())
            }
            "board_open_file" => {
                let path = args.str("path").unwrap_or("").trim().to_string();
                if path.is_empty() {
                    return Err("say which file (path)".into());
                }
                self.host(HostAct::OpenFile(path, args.uint("line").unwrap_or(0) as usize))
            }
            "board_host" => match args.str("act").unwrap_or("").trim() {
                "full_screen" => self.host(HostAct::FullScreen),
                "close" => self.host(HostAct::Close),
                "notes" => self.host(HostAct::OpenNotes(args.str("note").map(str::to_string))),
                "save_notice" => self.host(HostAct::Saved),
                other => Err(format!("there is no act `{other}`; the acts are full_screen, close, notes, save_notice")),
            },
            other => Err(format!("this app has no tool `{other}`")),
        }
    }
}
