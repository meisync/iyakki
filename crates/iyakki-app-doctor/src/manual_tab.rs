//! The "Manual tests" tab of DOCTOR on the UI SDK (F-SDK-905): the checklists a PERSON goes through (sound by ear, touch, Bluetooth pairing, a microphone, a
//! camera, a hotspot with a second device ...). The scenarios are listed by area with their state on the left, the chosen one shows its steps with what to
//! expect under each; a narrow pane shows one side at a time. A verdict (Pass, Fail, Cannot test) is the person's own tap or key and the port keeps it as
//! evidence; Skip writes nothing. Export writes all answers as one file for the team, Import merges the files other machines sent.
//!
//! The tab reads no checklist and writes no file: everything goes through the [`ManualPort`] behind `DoctorPort::manual`. It never guesses which computer
//! this is: until the person picks one the list of computers is shown and no answer is written.
//!
//! Keys: n / p next and earlier scenario, 1 Pass, 2 Fail, 3 Cannot test, 4 or s Skip (each answer moves to the next step), Enter next step, Up / Down choose a
//! step, t the note, f only this computer, o only what still needs a person, k which computer this is, e export, i import, Esc back (to the list on a narrow
//! pane, then to the findings).
//!
//! Not in this tab: the example picture a step may name (the older tab draws it when the file is on the computer).

use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::doctor::DoctorPort;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::hitclip::HitClip;
use iyakki_ui_sdk::manual::{Checklists, State, Verdict, MAX_NOTE};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::scrollroute::ScrollRoute;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::{Radius, Space};
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

// ---- action numbers (a hit region's action)
const A_NAV: u32 = 5000;
const A_STEP: u32 = 6000;
/// The four verdict buttons of the chosen step, and the same four for every step not yet answered.
const A_SV: u32 = 7000;
const A_AV: u32 = 7010;
const A_NOTE: u32 = 7020;
const A_EXPORT: u32 = 7021;
const A_IMPORT: u32 = 7022;
const A_F_MACHINE: u32 = 7023;
const A_F_OPEN: u32 = 7024;
const A_NEXT: u32 = 7025;
const A_PREV: u32 = 7026;
const A_BACKLIST: u32 = 7027;
const A_NEXT_STEP: u32 = 7028;
const A_DISMISS: u32 = 7029;
const A_PICK: u32 = 7030;
const A_FINDINGS: u32 = 7031;
const A_KIND: u32 = 7040;
const A_SCROLL_NAV: u32 = 7100;
const A_SCROLL_MAIN: u32 = 7110;
const A_FORM: u32 = 7200;
const REGION_NAV: u8 = 1;
const REGION_MAIN: u8 = 2;
/// The most scenarios and steps with their own action number.
const MOST: u32 = 900;

// ---- named proportions
/// Below this many text sizes of width one side shows at a time.
const NARROW_EM: f32 = 48.0;
/// The share of a wide pane the list takes.
const NAV_SHARE: f32 = 0.34;
const BOTH_SIDES: f32 = 2.0;
/// The dot before a state word, in gaps.
const DOT_GAPS: f32 = 1.0;
/// Lines of a scenario's title that show on the list.
const MOST_TITLE_LINES: usize = 2;

/// What the tab asks the app to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Out {
    Stay,
    /// Leave the tab (back to the findings).
    Leave,
}

pub(crate) struct ManualTab {
    pub(crate) data: Checklists,
    pub(crate) sel: usize,
    pub(crate) step: usize,
    pub(crate) this_machine: bool,
    pub(crate) open_only: bool,
    /// The list of computers is on screen.
    pub(crate) picking: bool,
    pick_sel: usize,
    /// On a narrow pane the main side replaces the list once a scenario is opened.
    pub(crate) opened: bool,
    narrow: bool,
    pub(crate) notes: Vec<String>,
    form: Option<ModalForm>,
    pub(crate) msg: Option<(String, bool)>,
    nav: ScrollArea,
    main: ScrollArea,
    /// Where each step was drawn last (top, height) in content coordinates.
    tops: Vec<(f32, f32)>,
    /// Where the wheel and a finger go when the list and the scenario both scroll.
    route: ScrollRoute,
    /// F-SDK-905: the example pictures of the steps looked at, by (scenario, step); `None` is remembered as "not on this computer" (asked once).
    shots: std::collections::HashMap<(usize, usize), Option<iyakki_ui_sdk::canvas::Image>>,
}

fn state_color(th: &Theme, s: State) -> [u8; 4] {
    match s {
        State::Pass => th.ok,
        State::Fail => th.err,
        State::InProgress => th.amber,
        State::CannotTest => th.muted,
        State::NotStarted => th.dim,
    }
}

impl ManualTab {
    /// Open the tab: read the checklists. `Err` is the sentence of a computer that has none.
    pub(crate) fn open(port: &mut dyn DoctorPort) -> Result<ManualTab, String> {
        let Some(mp) = port.manual() else { return Err(crate::MANUAL_LATER.to_string()) };
        let data = mp.load();
        let picking = data.machine.is_empty();
        let pick_sel = data.kinds.iter().position(|(k, _)| *k == data.machine).unwrap_or(0);
        let notes = data.scenarios.iter().map(|s| s.note.clone()).collect();
        let mut t = ManualTab { data, sel: 0, step: 0, this_machine: false, open_only: false, picking, pick_sel, opened: false, narrow: false, notes, form: None, msg: None, nav: ScrollArea::new(A_SCROLL_NAV), main: ScrollArea::new(A_SCROLL_MAIN), tops: Vec::new(), route: ScrollRoute::new(), shots: std::collections::HashMap::new() };
        if let Some(&i) = t.vis().first() {
            t.sel = i;
        }
        t.step = t.first_open(t.sel);
        port.audit("doctor.manual.open", "");
        t.ensure_shots(port);
        Ok(t)
    }

    fn first_open(&self, si: usize) -> usize {
        self.data.scenarios.get(si).and_then(|s| s.verdicts.iter().position(Option::is_none)).unwrap_or(0)
    }

    /// Read the answers kept again (after an answer, an import).
    pub(crate) fn reload(&mut self, port: &mut dyn DoctorPort) {
        let Some(mp) = port.manual() else { return };
        self.data = mp.load();
        let n = self.data.scenarios.len();
        self.notes.resize(n, String::new());
        for (i, s) in self.data.scenarios.iter().enumerate() {
            if self.notes[i].is_empty() {
                self.notes[i] = s.note.clone();
            }
        }
        self.sel = self.sel.min(n.saturating_sub(1));
        let steps = self.data.scenarios.get(self.sel).map_or(0, |s| s.steps.len());
        self.step = self.step.min(steps.saturating_sub(1));
    }

    /// The scenarios the two filters let through, in list order.
    pub(crate) fn vis(&self) -> Vec<usize> {
        (0..self.data.scenarios.len()).filter(|&i| (!self.this_machine || self.data.scenarios[i].here) && (!self.open_only || (self.data.scenarios[i].needs_person && self.data.scenarios[i].state != State::Pass))).collect()
    }

    /// (answered, total steps, scenarios still open, failed scenarios) over the visible scenarios; a guidance step leaves no file, so it does not count when
    /// the scenario has steps that do.
    pub(crate) fn counts(&self) -> (usize, usize, usize, usize) {
        let (mut done, mut total, mut open, mut failed) = (0, 0, 0, 0);
        for i in self.vis() {
            let s = &self.data.scenarios[i];
            let writes: Vec<usize> = (0..s.steps.len()).filter(|&k| s.steps[k].writes).collect();
            let idx: Vec<usize> = if writes.is_empty() { (0..s.steps.len()).collect() } else { writes };
            total += idx.len();
            done += idx.iter().filter(|&&k| matches!(s.verdicts[k], Some(Verdict::Pass | Verdict::Fail | Verdict::CannotTest))).count();
            if !matches!(s.state, State::Pass | State::CannotTest) {
                open += 1;
            }
            if s.state == State::Fail {
                failed += 1;
            }
        }
        (done, total, open, failed)
    }

    pub(crate) fn ok(&mut self, m: impl Into<String>) {
        self.msg = Some((m.into(), true));
    }

    pub(crate) fn fail(&mut self, m: impl Into<String>) {
        self.msg = Some((m.into(), false));
    }

    pub(crate) fn select(&mut self, i: usize) {
        if i < self.data.scenarios.len() {
            self.sel = i;
            self.step = self.first_open(i);
            self.main.to_top();
            self.opened = true;
            self.form = None;
        }
    }

    /// The next (`+1`) or earlier (`-1`) visible scenario; the ends stay.
    pub(crate) fn move_scenario(&mut self, dir: i32) {
        let vis = self.vis();
        if vis.is_empty() {
            return;
        }
        let pos = vis.iter().position(|&i| i == self.sel);
        let to = match (pos, dir) {
            (Some(p), d) if d > 0 => vis[(p + 1).min(vis.len() - 1)],
            (Some(p), _) => vis[p.saturating_sub(1)],
            (None, d) if d > 0 => vis[0],
            (None, _) => vis[vis.len() - 1],
        };
        self.select(to);
    }

    /// Record `v` for step `i` of scenario `si` through the port (a skip is only remembered).
    pub(crate) fn record_step(&mut self, si: usize, i: usize, v: Verdict, port: &mut dyn DoctorPort) -> bool {
        let note = self.notes.get(si).cloned().unwrap_or_default();
        let Some(mp) = port.manual() else { return false };
        match mp.record(si, i, v, &note) {
            Ok(_) => {
                self.reload(port);
                true
            }
            Err(e) => {
                if self.data.machine.is_empty() {
                    self.picking = true;
                }
                self.fail(e);
                false
            }
        }
    }

    /// The answer for the chosen step; the tab moves on to the next step.
    pub(crate) fn answer(&mut self, v: Verdict, port: &mut dyn DoctorPort) {
        let (si, i) = (self.sel, self.step);
        if self.data.scenarios.is_empty() || !self.record_step(si, i, v, port) {
            return;
        }
        let steps = self.data.scenarios[si].steps.len();
        let guidance = !self.data.scenarios[si].steps[i].writes;
        if i + 1 < steps {
            self.step = i + 1;
            self.ok(format!("Step {} {}{}.", i + 1, v.label().to_lowercase(), if guidance && v != Verdict::Skip { " (a guidance step: nothing is written)" } else { "" }));
        } else {
            let st = self.data.scenarios[si].state;
            self.ok(format!("Last step {}. The scenario is now: {}. Press n for the next one.", v.label().to_lowercase(), st.label()));
        }
    }

    /// One answer for every step that has none yet (or was skipped).
    pub(crate) fn answer_all(&mut self, v: Verdict, port: &mut dyn DoctorPort) {
        let si = self.sel;
        let Some(s) = self.data.scenarios.get(si) else { return };
        let todo: Vec<usize> = (0..s.steps.len()).filter(|&i| matches!(s.verdicts[i], None | Some(Verdict::Skip))).collect();
        let mut n = 0;
        for i in todo {
            if !self.record_step(si, i, v, port) {
                return;
            }
            n += 1;
        }
        self.ok(format!("{n} step{} marked {}.", if n == 1 { "" } else { "s" }, v.label().to_lowercase()));
    }

    pub(crate) fn next_step(&mut self) {
        let Some(s) = self.data.scenarios.get(self.sel) else { return };
        if self.step + 1 < s.steps.len() {
            self.step += 1;
        } else {
            self.move_scenario(1);
        }
    }

    pub(crate) fn pick(&mut self, i: usize, port: &mut dyn DoctorPort) {
        let Some(kind) = self.data.kinds.get(i).map(|(k, _)| k.clone()) else { return };
        let Some(mp) = port.manual() else { return };
        match mp.pick_machine(&kind) {
            Ok(m) => {
                self.pick_sel = i;
                self.picking = false;
                self.reload(port);
                self.ok(m);
            }
            Err(e) => self.fail(e),
        }
    }

    pub(crate) fn export(&mut self, port: &mut dyn DoctorPort) {
        let Some(mp) = port.manual() else { return };
        match mp.export() {
            Ok(m) => self.ok(m),
            Err(e) => self.fail(e),
        }
    }

    pub(crate) fn import(&mut self, port: &mut dyn DoctorPort) {
        let Some(mp) = port.manual() else { return };
        let r = mp.import();
        self.reload(port);
        match r {
            Ok(m) => self.ok(m),
            Err(e) => self.fail(e),
        }
    }

    pub(crate) fn toggle_filter(&mut self, machine: bool) {
        if machine {
            self.this_machine = !self.this_machine;
        } else {
            self.open_only = !self.open_only;
        }
        // keep the chosen scenario on screen: when it is filtered out the first visible one is chosen
        let vis = self.vis();
        if !vis.contains(&self.sel) {
            if let Some(&i) = vis.first() {
                self.select(i);
                self.opened = false;
            }
        }
        self.nav.to_top();
    }

    pub(crate) fn open_note(&mut self) {
        if self.data.scenarios.is_empty() {
            return;
        }
        let f = ModalForm::new(A_FORM, "Note for this scenario").with_submit("Keep").text("Note", &self.notes[self.sel], "what you saw or heard, if it helps");
        self.form = Some(f);
    }

    fn form_event(&mut self, ev: &UiEvent) {
        let Some(form) = self.form.as_mut() else { return };
        let r = match ev {
            UiEvent::Action(a) if form.owns(*a) => form.action(*a),
            UiEvent::Key(k) => form.key(*k),
            UiEvent::KeyMod(k, m) => form.key_mod(*k, m.shift),
            UiEvent::Text(t) => form.text_in(t),
            UiEvent::Wheel(n) => {
                form.wheel(*n);
                FormEvent::None
            }
            _ => FormEvent::None,
        };
        match r {
            FormEvent::Cancel => self.form = None,
            FormEvent::Submit => {
                let text: String = form.value(0).chars().take(MAX_NOTE).collect();
                self.form = None;
                if let Some(n) = self.notes.get_mut(self.sel) {
                    *n = text;
                }
                self.ok("The note is kept with the next answer.");
            }
            _ => {}
        }
    }

    /// F-SDK-905: fetch the example pictures the chosen scenario's steps name, once each (a file that is not there is remembered as not there).
    pub(crate) fn ensure_shots(&mut self, port: &mut dyn DoctorPort) {
        let Some(s) = self.data.scenarios.get(self.sel) else { return };
        let wanted: Vec<usize> = s.steps.iter().enumerate().filter(|(i, st)| !st.shot.is_empty() && !self.shots.contains_key(&(self.sel, *i))).map(|(i, _)| i).collect();
        if wanted.is_empty() {
            return;
        }
        if self.shots.len() > 64 {
            self.shots.clear();
        }
        let Some(mp) = port.manual() else { return };
        for i in wanted {
            let img = mp.shot(self.sel, i).filter(|img| img.check().is_ok());
            self.shots.insert((self.sel, i), img);
        }
    }

    pub(crate) fn event(&mut self, ev: &UiEvent, port: &mut dyn DoctorPort, hover: Option<(f32, f32)>) -> Out {
        // the pictures of the scenario chosen before the event and of the one it chooses are both fetched before the next frame
        self.ensure_shots(port);
        let out = self.event_inner(ev, port, hover);
        self.ensure_shots(port);
        out
    }

    fn event_inner(&mut self, ev: &UiEvent, port: &mut dyn DoctorPort, hover: Option<(f32, f32)>) -> Out {
        self.route.track(ev, hover);
        if self.form.is_some() {
            self.form_event(ev);
            return Out::Stay;
        }
        if self.picking {
            return self.pick_event(ev, port);
        }
        let nsteps = self.data.scenarios.get(self.sel).map_or(0, |s| s.steps.len());
        match ev {
            UiEvent::Key(UiKey::Esc) => {
                if self.narrow && self.opened {
                    self.opened = false;
                } else {
                    return Out::Leave;
                }
            }
            UiEvent::Action(A_FINDINGS) => return Out::Leave,
            UiEvent::Action(A_BACKLIST) => self.opened = false,
            UiEvent::Action(A_DISMISS) => self.msg = None,
            UiEvent::Action(a) if (A_NAV..A_NAV + MOST).contains(a) => {
                let vis = self.vis();
                if let Some(&i) = vis.get((*a - A_NAV) as usize) {
                    self.select(i);
                }
            }
            UiEvent::Action(a) if (A_STEP..A_STEP + MOST).contains(a) => {
                let i = (*a - A_STEP) as usize;
                if i < nsteps {
                    self.step = i;
                }
            }
            UiEvent::Action(a) if (A_SV..A_SV + 4).contains(a) => self.answer(Verdict::ALL[(*a - A_SV) as usize], port),
            UiEvent::Action(a) if (A_AV..A_AV + 4).contains(a) => self.answer_all(Verdict::ALL[(*a - A_AV) as usize], port),
            UiEvent::Action(A_NOTE) | UiEvent::Key(UiKey::Char('t')) => self.open_note(),
            UiEvent::Action(A_PICK) | UiEvent::Key(UiKey::Char('k')) => self.picking = true,
            UiEvent::Action(A_EXPORT) | UiEvent::Key(UiKey::Char('e')) => self.export(port),
            UiEvent::Action(A_IMPORT) | UiEvent::Key(UiKey::Char('i')) => self.import(port),
            UiEvent::Action(A_F_MACHINE) | UiEvent::Key(UiKey::Char('f')) => self.toggle_filter(true),
            UiEvent::Action(A_F_OPEN) | UiEvent::Key(UiKey::Char('o')) => self.toggle_filter(false),
            UiEvent::Action(A_NEXT) | UiEvent::Key(UiKey::Char('n')) => self.move_scenario(1),
            UiEvent::Action(A_PREV) | UiEvent::Key(UiKey::Char('p')) => self.move_scenario(-1),
            UiEvent::Action(A_NEXT_STEP) | UiEvent::Key(UiKey::Enter) => self.next_step(),
            UiEvent::Key(UiKey::Char('1')) => self.answer(Verdict::Pass, port),
            UiEvent::Key(UiKey::Char('2')) => self.answer(Verdict::Fail, port),
            UiEvent::Key(UiKey::Char('3')) => self.answer(Verdict::CannotTest, port),
            UiEvent::Key(UiKey::Char('4')) | UiEvent::Key(UiKey::Char('s')) => self.answer(Verdict::Skip, port),
            UiEvent::Key(UiKey::Up) => {
                self.step = self.step.saturating_sub(1);
                self.reveal();
            }
            UiEvent::Key(UiKey::Down) => {
                self.step = (self.step + 1).min(nsteps.saturating_sub(1));
                self.reveal();
            }
            other => self.scroll_event(other),
        }
        Out::Stay
    }

    /// The wheel, a trackpad and a finger go to the side the pointer is over; the bar and the keys of a page go to the scenario.
    fn scroll_event(&mut self, ev: &UiEvent) {
        match ev {
            UiEvent::Wheel(n) if *n != 0 => {
                if self.route.wheel_target() == Some(REGION_NAV) {
                    self.nav.wheel(*n);
                } else {
                    self.main.wheel(*n);
                }
            }
            UiEvent::Gesture(g) => match self.route.gesture_target(g) {
                Some(REGION_NAV) => {
                    self.nav.gesture(g);
                }
                Some(REGION_MAIN) => {
                    self.main.gesture(g);
                }
                _ => {}
            },
            UiEvent::Pointer(_) | UiEvent::Action(_) => {
                if !self.nav.event(ev) {
                    self.main.event(ev);
                }
            }
            other => {
                self.main.event(other);
            }
        }
    }

    fn reveal(&mut self) {
        if let Some(&(top, h)) = self.tops.get(self.step) {
            self.main.ensure_visible(top, h);
        }
    }

    /// Keys and taps while the list of computers is shown: Up / Down and Enter, 1 to 9, a tap; Esc closes it when a computer is already picked.
    fn pick_event(&mut self, ev: &UiEvent, port: &mut dyn DoctorPort) -> Out {
        let n = self.data.kinds.len();
        match ev {
            UiEvent::Key(UiKey::Esc) => {
                if self.data.machine.is_empty() {
                    return Out::Leave;
                }
                self.picking = false;
            }
            UiEvent::Key(UiKey::Up) => self.pick_sel = self.pick_sel.saturating_sub(1),
            UiEvent::Key(UiKey::Down) => self.pick_sel = (self.pick_sel + 1).min(n.saturating_sub(1)),
            UiEvent::Key(UiKey::Enter) => self.pick(self.pick_sel, port),
            UiEvent::Key(UiKey::Char(c)) if c.to_digit(10).is_some_and(|d| (1..=n as u32).contains(&d)) => self.pick((c.to_digit(10).unwrap_or(1) - 1) as usize, port),
            UiEvent::Action(a) if (A_KIND..A_KIND + n as u32).contains(a) => self.pick((*a - A_KIND) as usize, port),
            UiEvent::Wheel(w) if *w != 0 => {
                self.main.wheel(*w);
            }
            UiEvent::Gesture(g) => {
                self.main.gesture(g);
            }
            UiEvent::Pointer(_) | UiEvent::Action(_) => {
                self.main.event(ev);
            }
            _ => {}
        }
        Out::Stay
    }

    // ---- drawing

    /// The lines above the scenarios: the progress and the tool bar (`full`), or the way back and the answer to the last action. Drawn at `(x, y)` on
    /// the canvas it is given (the pane, or the content of a scroll area); returns where it ended.
    #[allow(clippy::too_many_arguments)]
    fn lead(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y0: f32, w: f32, h: f32, full: bool) -> f32 {
        let gap = m.gap(Space::Md);
        let small = m.size(TypeRole::Small);
        let mut y = y0;
        let any = !self.data.scenarios.is_empty();
        if full {
            let (done, total, open, failed) = self.counts();
            let machine = self.data.kinds.iter().find(|(k, _)| *k == self.data.machine).map(|(_, w)| w.clone()).unwrap_or_default();
            let line = format!("{done} of {total} steps answered · {open} scenario{} still open · {failed} failed · this computer: {machine}", if open == 1 { "" } else { "s" });
            for r in wrap(c, small, TextStyle::Regular, &line, w) {
                c.text(x, y, small, th.muted, &r, TextStyle::Regular);
                y += m.leading(small);
            }
            c.hit(Rect::new(x, y0, w, (y - y0).max(m.min_target())), Hit::new(0, "Progress", Role::Text).with_value(line));
            y += gap;
            let specs = [
                ButtonSpec::new("Findings", A_FINDINGS, false),
                ButtonSpec { enabled: any, key_hint: Some("p"), ..ButtonSpec::new("Earlier", A_PREV, false) },
                ButtonSpec { enabled: any, key_hint: Some("n"), ..ButtonSpec::new("Next", A_NEXT, false) },
                ButtonSpec { key_hint: Some("k"), ..ButtonSpec::new("This computer", A_PICK, false) },
                ButtonSpec { key_hint: Some("f"), ..ButtonSpec::new("Only this computer", A_F_MACHINE, self.this_machine) },
                ButtonSpec { key_hint: Some("o"), ..ButtonSpec::new("Only what needs a person", A_F_OPEN, self.open_only) },
                ButtonSpec { key_hint: Some("e"), ..ButtonSpec::new("Export answers", A_EXPORT, false) },
                ButtonSpec { key_hint: Some("i"), ..ButtonSpec::new("Import answers", A_IMPORT, false) },
            ];
            y = widgets::button_flow(c, th, m, Rect::new(x, y, w, h), &specs).bottom + gap;
        } else {
            let specs = [ButtonSpec::new("Back to the list", A_BACKLIST, false), ButtonSpec { key_hint: Some("p"), ..ButtonSpec::new("Earlier", A_PREV, false) }, ButtonSpec { key_hint: Some("n"), ..ButtonSpec::new("Next", A_NEXT, false) }];
            y = widgets::button_flow(c, th, m, Rect::new(x, y, w, h), &specs).bottom + gap;
        }
        if let Some((text, good)) = self.msg.clone() {
            let top = y;
            for r in wrap(c, small, TextStyle::Regular, &text, w) {
                c.text(x, y, small, if good { th.ok } else { th.err }, &r, TextStyle::Regular);
                y += m.leading(small);
            }
            c.hit(Rect::new(x, top, w, (y - top).max(m.min_target())), Hit::new(A_DISMISS, "Dismiss message", Role::Button).with_value(text));
            y += gap;
        }
        if full {
            for p in self.data.problems.iter().take(2) {
                let t = fit(c, small, &format!("Could not read: {p}"), TextStyle::Regular, w);
                c.text(x, y, small, th.amber, &t, TextStyle::Regular);
                y += m.leading(small);
            }
        }
        y
    }

    /// Draw the tab in `area` (below the app's own header). On a wide pane the progress and the tool bar stay above the two sides; on a narrow one they are
    /// the first lines of the side that shows, so the pane never loses the scenarios to a tall tool bar at a large text size.
    pub(crate) fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let gap = m.gap(Space::Md);
        self.route.begin_frame();
        if self.picking {
            self.draw_picker(c, th, m, area);
            return;
        }
        self.narrow = area.w < m.em(NARROW_EM);
        if self.narrow {
            if self.opened && !self.data.scenarios.is_empty() {
                self.draw_main(c, th, m, area, Some(false));
            } else {
                self.draw_nav(c, th, m, area, Some(true));
            }
        } else {
            let y = self.lead(c, th, m, area.x, area.y, area.w, area.h, true);
            let room = Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0));
            let nav_w = (room.w * NAV_SHARE).floor();
            self.draw_nav(c, th, m, Rect::new(room.x, room.y, nav_w, room.h), None);
            self.draw_main(c, th, m, Rect::new(room.x + nav_w + gap, room.y, (room.w - nav_w - gap).max(0.0), room.h), None);
        }
        if let Some(f) = &self.form {
            let (fw, fh) = c.size();
            f.draw(c, th, m, Rect::new(0.0, 0.0, fw, fh));
        }
    }

    fn draw_picker(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let (heading, body, small, gap) = (m.size(TypeRole::Heading), m.size(TypeRole::Body), m.size(TypeRole::Small), m.gap(Space::Md));
        self.route.region(REGION_MAIN, area);
        let mut main = std::mem::replace(&mut self.main, ScrollArea::new(A_SCROLL_MAIN));
        let msg = self.msg.clone();
        main.draw(c, th, m, area, &mut |cc0, view| {
            let mut cc = HitClip::over(cc0, view, m.min_target());
            let mut y = 0.0;
            cc.text(0.0, y, heading, th.text, "Which computer is this?", TextStyle::Bold);
            cc.hit(Rect::new(0.0, y, view.w, m.leading(heading)), Hit::new(0, "Which computer is this?", Role::Text));
            y += m.leading(heading) + gap;
            for l in wrap(&mut cc, small, TextStyle::Regular, "Pick it once. The answers are filed under that name; the program never guesses it. Keys: Up, Down and Enter, or the number.", view.w) {
                cc.text(0.0, y, small, th.muted, &l, TextStyle::Regular);
                y += m.leading(small);
            }
            y += gap;
            if let Some((text, _)) = &msg {
                for l in wrap(&mut cc, small, TextStyle::Regular, text, view.w) {
                    cc.text(0.0, y, small, th.err, &l, TextStyle::Regular);
                    y += m.leading(small);
                }
                y += gap;
            }
            let h = m.min_target();
            for (i, (_, words)) in self.data.kinds.iter().enumerate() {
                let r = Rect::new(0.0, y, view.w, h);
                let on = i == self.pick_sel;
                if y + h >= view.top && y <= view.top + view.h {
                    widgets::surface(&mut cc, th, m, r, if on { th.card_sel } else { th.card }, Radius::Sm, false);
                    if on {
                        cc.outline(r, m.radius(Radius::Sm), m.tokens.focus_width(), th.accent);
                    }
                    cc.hit(r, Hit::new(A_KIND + i as u32, words.clone(), Role::ListItem).with_state(if on { Hit::SELECTED } else { 0 }));
                    let t = fit(&mut cc, body, &format!("{}  {words}", i + 1), TextStyle::Regular, (r.w - BOTH_SIDES * gap).max(0.0));
                    cc.text(r.x + gap, r.y + (h - m.leading(body)) / BOTH_SIDES, body, th.text, &t, TextStyle::Regular);
                }
                y += h + m.gap(Space::Xs);
            }
            y
        });
        self.main = main;
    }

    fn draw_nav(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, lead: Option<bool>) {
        let vis = self.vis();
        let (body, small) = (m.size(TypeRole::Body), m.size(TypeRole::Small));
        let (pad, gap) = (m.gap(Space::Md), m.gap(Space::Xs));
        self.route.region(REGION_NAV, area);
        let mut nav = std::mem::replace(&mut self.nav, ScrollArea::new(A_SCROLL_NAV));
        let mut last_area = String::new();
        nav.draw(c, th, m, area, &mut |cc0, view| {
            let mut cc = HitClip::over(cc0, view, m.min_target());
            let mut y = 0.0;
            if let Some(full) = lead {
                y = self.lead(&mut cc, th, m, 0.0, 0.0, view.w, view.h, full);
            }
            if vis.is_empty() {
                let t = if self.data.scenarios.is_empty() { "No checklist on this computer." } else { "No checklist matches the filters." };
                cc.text(0.0, y, body, th.dim, t, TextStyle::Regular);
                return y + m.leading(body);
            }
            for (k, &i) in vis.iter().enumerate().take(MOST as usize) {
                let s = &self.data.scenarios[i];
                if s.area != last_area {
                    last_area = s.area.clone();
                    if y > 0.0 {
                        y += gap;
                    }
                    let t = fit(&mut cc, small, &s.area.to_uppercase(), TextStyle::Bold, view.w);
                    cc.text(0.0, y, small, th.dim, &t, TextStyle::Bold);
                    y += m.leading(small) + gap;
                }
                let on = i == self.sel;
                let lines: Vec<String> = wrap(&mut cc, body, TextStyle::Bold, &s.title, (view.w - BOTH_SIDES * pad).max(body)).into_iter().take(MOST_TITLE_LINES).collect();
                let h = (BOTH_SIDES * pad + lines.len() as f32 * m.leading(body) + m.leading(small)).max(m.min_target());
                let r = Rect::new(0.0, y, view.w, h);
                if y + h >= view.top && y <= view.top + view.h {
                    widgets::surface(&mut cc, th, m, r, if on { th.card_sel } else { th.card }, Radius::Sm, false);
                    if on {
                        cc.outline(r, m.radius(Radius::Sm), m.tokens.focus_width(), th.accent);
                    }
                    cc.hit(r, Hit::new(A_NAV + k as u32, format!("{} {}", s.id, s.title), Role::ListItem).with_state(if on { Hit::SELECTED } else { 0 }).with_value(s.state.label()));
                    let mut ty = r.y + pad;
                    for l in &lines {
                        cc.text(r.x + pad, ty, body, th.text, l, TextStyle::Bold);
                        ty += m.leading(body);
                    }
                    let dot = m.gap(Space::Md) * DOT_GAPS;
                    let col = state_color(th, s.state);
                    cc.rrect(Rect::new(r.x + pad, ty + (m.leading(small) - dot) / BOTH_SIDES, dot, dot), dot / BOTH_SIDES, col);
                    let t = fit(&mut cc, small, &format!("{} · {}", s.state.label(), s.machines), TextStyle::Regular, (r.w - BOTH_SIDES * pad - dot - gap).max(0.0));
                    cc.text(r.x + pad + dot + gap, ty, small, col, &t, TextStyle::Regular);
                }
                y += h + gap;
            }
            y
        });
        self.nav = nav;
    }

    fn draw_main(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, lead: Option<bool>) {
        let Some(s) = self.data.scenarios.get(self.sel).cloned() else {
            c.text(area.x, area.y, m.size(TypeRole::Body), th.dim, "Nothing to show.", TextStyle::Regular);
            return;
        };
        let (heading, body, small) = (m.size(TypeRole::Heading), m.size(TypeRole::Body), m.size(TypeRole::Small));
        let (pad, gap) = (m.gap(Space::Md), m.gap(Space::Xs));
        let note = self.notes.get(self.sel).cloned().unwrap_or_default();
        let chosen = self.step;
        self.route.region(REGION_MAIN, area);
        let mut main = std::mem::replace(&mut self.main, ScrollArea::new(A_SCROLL_MAIN));
        let mut tops = Vec::new();
        main.draw(c, th, m, area, &mut |cc0, view| {
            let mut cc = HitClip::over(cc0, view, m.min_target());
            let mut y = 0.0;
            if let Some(full) = lead {
                y = self.lead(&mut cc, th, m, 0.0, 0.0, view.w, view.h, full);
            }
            for l in wrap(&mut cc, heading, TextStyle::Bold, &s.title, view.w) {
                cc.text(0.0, y, heading, th.text, &l, TextStyle::Bold);
                y += m.leading(heading);
            }
            let info = format!("{} · {} · {} · {}", s.id, s.area, s.source, s.machines);
            for l in wrap(&mut cc, small, TextStyle::Regular, &info, view.w) {
                cc.text(0.0, y, small, th.muted, &l, TextStyle::Regular);
                y += m.leading(small);
            }
            let col = state_color(th, s.state);
            cc.text(0.0, y, small, col, &format!("State: {}", s.state.label()), TextStyle::Bold);
            y += m.leading(small) + gap;
            for p in &s.prereq {
                for l in wrap(&mut cc, small, TextStyle::Regular, &format!("Before you start: {p}"), view.w) {
                    cc.text(0.0, y, small, th.muted, &l, TextStyle::Regular);
                    y += m.leading(small);
                }
            }
            y += gap;
            for (i, st) in s.steps.iter().enumerate() {
                let on = i == chosen;
                let text_lines = wrap(&mut cc, body, TextStyle::Regular, &format!("{}. {}", i + 1, st.text), (view.w - BOTH_SIDES * pad).max(body));
                let expect_lines = wrap(&mut cc, small, TextStyle::Regular, &format!("Expect: {}", st.expect), (view.w - BOTH_SIDES * pad).max(small));
                // F-SDK-905: the example picture the step names, as wide as the card allows and no taller than a third of the pane; or one line saying it is not here
                let pic: Option<Option<iyakki_ui_sdk::canvas::Image>> = if st.shot.is_empty() { None } else { self.shots.get(&(self.sel, i)).cloned() };
                let max_w = (view.w - BOTH_SIDES * pad).max(body);
                let pic_size = pic.as_ref().and_then(|p| p.as_ref()).map(|img| {
                    let k = (max_w / img.width as f32).min((view.h / 3.0).max(small * 6.0) / img.height as f32).min(1.0);
                    (img.width as f32 * k, img.height as f32 * k)
                });
                let pic_extra = match (&pic, pic_size) {
                    (Some(_), Some((_, ph))) => ph + gap,
                    (Some(None), None) => m.leading(small),
                    _ => 0.0,
                };
                let h = (BOTH_SIDES * pad + text_lines.len() as f32 * m.leading(body) + expect_lines.len() as f32 * m.leading(small) + m.leading(small) + pic_extra).max(m.min_target());
                tops.push((y, h));
                let r = Rect::new(0.0, y, view.w, h);
                if y + h >= view.top && y <= view.top + view.h {
                    widgets::surface(&mut cc, th, m, r, if on { th.card_sel } else { th.card }, Radius::Sm, false);
                    if on {
                        cc.outline(r, m.radius(Radius::Sm), m.tokens.focus_width(), th.accent);
                    }
                    let answered = s.verdicts[i].map(|v| v.label()).unwrap_or("not answered");
                    cc.hit(r, Hit::new(A_STEP + i as u32, format!("Step {}: {}", i + 1, st.text), Role::ListItem).with_state(if on { Hit::SELECTED } else { 0 }).with_value(answered));
                    let mut ty = r.y + pad;
                    for l in &text_lines {
                        cc.text(r.x + pad, ty, body, th.text, l, TextStyle::Regular);
                        ty += m.leading(body);
                    }
                    for l in &expect_lines {
                        cc.text(r.x + pad, ty, small, th.muted, l, TextStyle::Regular);
                        ty += m.leading(small);
                    }
                    match (&pic, pic_size) {
                        (Some(Some(img)), Some((pw, ph))) => {
                            cc.image(Rect::new(r.x + pad, ty, pw, ph), img);
                            ty += ph + gap;
                        }
                        (Some(None), _) => {
                            let t = fit(&mut cc, small, &format!("Example picture: {} (not on this computer)", st.shot), TextStyle::Regular, max_w);
                            cc.text(r.x + pad, ty, small, th.dim, &t, TextStyle::Regular);
                            ty += m.leading(small);
                        }
                        _ => {}
                    }
                    let vc = match s.verdicts[i] {
                        Some(Verdict::Pass) => th.ok,
                        Some(Verdict::Fail) => th.err,
                        Some(Verdict::CannotTest) => th.muted,
                        Some(Verdict::Skip) | None => th.dim,
                    };
                    let note_line = if st.writes { answered.to_string() } else { format!("{answered} · guidance, nothing is written") };
                    cc.text(r.x + pad, ty, small, vc, &note_line, TextStyle::Bold);
                }
                y += h + gap;
                if on {
                    let specs: Vec<ButtonSpec> = Verdict::ALL.iter().enumerate().map(|(k, v)| ButtonSpec { key_hint: Some(["1", "2", "3", "4"][k]), danger: *v == Verdict::Fail, ..ButtonSpec::new(v.label(), A_SV + k as u32, false) }).collect();
                    y = widgets::button_flow(&mut cc, th, m, Rect::new(0.0, y, view.w, view.h), &specs).bottom + m.gap(Space::Md);
                }
            }
            // the whole scenario at once, the note and the next step
            cc.text(0.0, y, small, th.muted, "Every step still open:", TextStyle::Regular);
            y += m.leading(small);
            let labels: Vec<String> = Verdict::ALL.iter().map(|v| format!("{} all", v.label())).collect();
            let all: Vec<ButtonSpec> = Verdict::ALL.iter().enumerate().map(|(k, v)| ButtonSpec { danger: *v == Verdict::Fail, ..ButtonSpec::new(&labels[k], A_AV + k as u32, false) }).collect();
            y = widgets::button_flow(&mut cc, th, m, Rect::new(0.0, y, view.w, view.h), &all).bottom + m.gap(Space::Md);
            let nt = if note.is_empty() { "Note: none".to_string() } else { format!("Note: {note}") };
            for l in wrap(&mut cc, small, TextStyle::Regular, &nt, view.w) {
                cc.text(0.0, y, small, th.muted, &l, TextStyle::Regular);
                y += m.leading(small);
            }
            let tail = [ButtonSpec { key_hint: Some("t"), ..ButtonSpec::new("Edit note", A_NOTE, false) }, ButtonSpec::new("Next step", A_NEXT_STEP, false)];
            y = widgets::button_flow(&mut cc, th, m, Rect::new(0.0, y, view.w, view.h), &tail).bottom;
            y
        });
        self.main = main;
        self.tops = tops;
    }
}
