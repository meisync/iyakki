//! CALENDAR as an SDK app (pilot of the migration of the native tiles to the UI SDK, owner decision 2026-11-26): a month calendar with a
//! day's agenda, and a clock with alarms, as `UiApp` over the [`port::CalendarPort`]. It shows and does what the CALENDAR tile
//! (`iyakki-tile-calendar`) does, and the same source runs in the shell (as the person's choice, `sdk_apps.rs`), in the browser preview and
//! as a WASM tile (`src/guest.rs`, feature `tile`). Events and alarms are the person's own and the same ones the chat reads and plans with.
//!
//! The app reads no clock and opens no store: the wall clock, the zone, the events and the alarms come through the port, and what the
//! person did goes to the core's audit log through the port too.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::dialogparts::Footer;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::{Color, Rect};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent, DialogMemory};
use iyakki_ui_sdk::scrollroute::steps;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::{Line, Radius, Space};
use iyakki_ui_sdk::widgets;

mod chat_tools;
pub mod form;
pub mod port;
pub use chat_tools::tool_specs;
#[cfg(feature = "tile")]
pub mod core_port;

use form::{Form, FormOut, Kind};
use port::{civil, days_from_civil, parse_days, parse_hm, parse_local, CalendarPort, Repeat, Zone};

#[cfg(all(target_arch = "wasm32", feature = "tile"))]
mod guest;

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "calendar";
/// `tile.wasm`: the wasm32 build of this app (`cargo build --release --lib --target wasm32-unknown-unknown -p iyakki-app-calendar --features tile`, recorded in
/// `tile.wasm.sha256`), the module the browser host serves as the CALENDAR tile (F-SDK-226). `tests/wasm32_guest.rs` builds it again and checks it behaves.
#[cfg(not(target_arch = "wasm32"))]
pub const TILE_WASM: &[u8] = include_bytes!("../tile.wasm");
/// The capabilities the tile asks for (the same as `tile_caps` in `app.toml`): the browser tile host serves the `calendar` domain (`tilecalendar.rs`) and the dock.
pub const TILE_CAPS: [&str; 2] = ["calendar", "dock"];
/// The accent the old tile had; the Look may move it a little for contrast (`UiCx::accent`).
pub const ACCENT: Color = iyakki_ui_sdk::themecolours::CALENDAR;

const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const LONG_WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const SUNDAY_FIRST: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

// action numbers
const A_TAB_CAL: u32 = 1;
const A_TAB_CLOCK: u32 = 2;
const A_NEW_EVENT: u32 = 3;
const A_NEW_ALARM: u32 = 4;
const A_TOGGLE_ALARMS: u32 = 5;
const A_PREV_MONTH: u32 = 6;
const A_NEXT_MONTH: u32 = 7;
const A_TODAY: u32 = 8;
/// The form is a Material dialog (`Dialog::with_footer(.., Footer::SaveCancel)`): its footer buttons are the base plus 1 (Cancel) and plus 2 (Save).
const A_FORM: u32 = 720;
const A_CANCEL: u32 = A_FORM + 1;
const A_SAVE: u32 = A_FORM + 2;
/// The question is a Material dialog (`Dialog::ask`).
const A_CONFIRM: u32 = 740;
const A_DAY: u32 = 100;
const A_ITEM: u32 = 200;
const A_SWITCH: u32 = 300;
const A_ALARM_ROW: u32 = 400;
const A_FIELD: u32 = 500;
const A_CHOICE_PREV: u32 = 520;
const A_CHOICE_NEXT: u32 = 540;
const DAYS_SHOWN: u32 = 42;
const WEEK: f32 = 7.0;
const MONTH_ROWS: f32 = 6.0;
const MAX_DOTS: f32 = 4.0;
const SECONDS: f32 = 60.0;
/// F-SDK-7904: the glow behind the clock face and behind the icon of the empty day: the alpha of the accent at the centre, and how far the glow reaches
/// (in `Space::Lg` steps beyond the face; in icon sizes for the empty day), and the icon's size as a share of a row.
const CLOCK_GLOW_ALPHA: u8 = 46;
const CLOCK_GLOW_REACH: f32 = 3.0;
const EMPTY_GLOW_ALPHA: u8 = 40;
const EMPTY_ICON_SHARE: f32 = 0.9;
const HALF: f32 = 0.5;
const HOURS: f32 = 12.0;

// layout, in the units the old tile used at text size 1 (they grow with the person's text size)
const PAD_X: f32 = 24.0;
const PAD_TOP: f32 = 10.0;
const HEADER_H: f32 = 50.0;
const OWN_ROW: f32 = 38.0;
const TAB_H: f32 = 30.0;
const TAB_PAD: f32 = 12.0;
const BTN_PAD: f32 = 8.0;
const STATUS_H: f32 = 18.0;
const BODY_BOTTOM: f32 = 6.0;
const GRID_MAX_W: f32 = 760.0;
const PLAN_MIN_W: f32 = 180.0;
const PLAN_SHARE: f32 = 0.4;
const MONTH_TOP: f32 = 46.0;
const CELL_TOP: f32 = 22.0;
const CELL_MIN_H: f32 = 48.0;
const CELL_MAX_H: f32 = 90.0;
const CELL_GAP: f32 = 4.0;
const DOT_SPACE: f32 = 11.0;
const DOT_R: f32 = 3.6;
const DOT_X: f32 = 14.0;
const DOT_Y: f32 = 12.0;
const DOT_PLUS_Y: f32 = 20.0;
const BELL_X: f32 = 15.0;
const BELL_Y: f32 = 14.0;
const PLAN_ROWS_AT: f32 = 3.0;
const ALARM_ROWS_AT: f32 = 3.2;
const FACE_MARGIN: f32 = 5.0;
const FACE_MIN: f32 = 3.0;
const ROW_RESERVE: f32 = 3.0;
const ITEM_H: f32 = 58.0;
const ALARM_H: f32 = 62.0;
const ROW_GAP: f32 = 6.0;
const CLOCK_SHARE: f32 = 0.42;
const CLOCK_MAX_W: f32 = 460.0;
const ALARMS_MIN_W: f32 = 200.0;
const SWITCH_W: f32 = 46.0;
const SWITCH_H: f32 = 22.0;
const FIELD_H: f32 = 38.0;
const SELECTED_EDGE: u8 = 190;
const PLAN_DAY_SIZE: f32 = 20.0;
const CLOCK_TIME_SIZE: f32 = 44.0;
const ALARM_TIME_SIZE: f32 = 30.0;
const DATE_SIZE: f32 = 16.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Calendar,
    Clock,
}

enum Mode {
    Browse,
    Event(Form),
    Alarm(Form),
    Confirm(Item, Dialog),
}

#[derive(Clone, Debug)]
pub struct Item {
    pub alarm: bool,
    pub id: String,
    pub when: String,
    pub title: String,
    pub sub: String,
    pub off: bool,
    pub by_assistant: bool,
}

pub struct CalendarApp {
    port: Box<dyn CalendarPort>,
    tab: Tab,
    /// The selected date.
    cur: (i64, u32, u32),
    show_alarms: bool,
    sel_item: usize,
    sel_alarm: usize,
    /// The first row shown of the day's plan and of the alarms (the wheel, a trackpad, a finger and the arrow keys move them), and how many rows
    /// the last frame had room for.
    plan_top: usize,
    alarm_top: usize,
    plan_fit: usize,
    alarm_fit: usize,
    mode: Mode,
    status: Option<(String, bool)>,
    /// The scroll place of the form dialog (a new one for each form).
    mem: DialogMemory,
    /// A deferred app has not asked the port for today yet (a WASM tile's door to the core opens with its first heartbeat).
    lazy: bool,
}

/// The first row to show so that row `sel` is in view when `fit` rows are, moving as little as possible.
fn reveal(top: usize, fit: usize, sel: usize) -> usize {
    let fit = fit.max(1);
    if sel < top {
        sel
    } else if sel >= top + fit {
        sel + 1 - fit
    } else {
        top
    }
}

fn weekday_mon0(days: i64) -> u32 {
    (days + 3).rem_euclid(7) as u32
}

fn with_alpha(c: Color, a: u8) -> Color {
    [c[0], c[1], c[2], a]
}

fn circle(c: &mut dyn Canvas, x: f32, y: f32, r: f32, col: Color) {
    c.rrect(Rect::new(x - r, y - r, 2.0 * r, 2.0 * r), r, col);
}

fn ring(c: &mut dyn Canvas, x: f32, y: f32, r: f32, width: f32, col: Color) {
    c.outline(Rect::new(x - r, y - r, 2.0 * r, 2.0 * r), r, width, col);
}

impl CalendarApp {
    pub fn new(port: Box<dyn CalendarPort>) -> CalendarApp {
        let l = port.local(port.now_unix());
        CalendarApp { port, tab: Tab::Calendar, cur: (l.year, l.month, l.day), show_alarms: true, sel_item: 0, sel_alarm: 0, plan_top: 0, alarm_top: 0, plan_fit: 1, alarm_fit: 1, mode: Mode::Browse, status: None, mem: DialogMemory::new(), lazy: false }
    }

    /// The app over a port that is not asked yet: the first heartbeat asks for today. A WASM tile starts like this, because its door to the core opens
    /// with the first event, not while the module is being made.
    pub fn deferred(port: Box<dyn CalendarPort>) -> CalendarApp {
        CalendarApp { port, tab: Tab::Calendar, cur: (1970, 1, 1), show_alarms: true, sel_item: 0, sel_alarm: 0, plan_top: 0, alarm_top: 0, plan_fit: 1, alarm_fit: 1, mode: Mode::Browse, status: None, mem: DialogMemory::new(), lazy: true }
    }

    pub fn tab(&self) -> Tab {
        self.tab
    }
    pub fn selected_date(&self) -> (i64, u32, u32) {
        self.cur
    }
    pub fn status_text(&self) -> Option<&str> {
        self.status.as_ref().map(|s| s.0.as_str())
    }
    pub fn alarms_shown(&self) -> bool {
        self.show_alarms
    }
    /// The name of what is open over the calendar: `browse`, `event`, `alarm` or `confirm`.
    pub fn mode_name(&self) -> &'static str {
        match self.mode {
            Mode::Browse => "browse",
            Mode::Event(_) => "event",
            Mode::Alarm(_) => "alarm",
            Mode::Confirm(..) => "confirm",
        }
    }
    /// The reason a form still open gives for not saving.
    pub fn form_error(&self) -> Option<&str> {
        match &self.mode {
            Mode::Event(f) | Mode::Alarm(f) => f.error.as_deref(),
            _ => None,
        }
    }
    /// Choose a date (a test, or a chat tool that shows the person a day).
    pub fn go_to(&mut self, y: i64, m: u32, d: u32) {
        self.cur = (y, m, d);
        self.sel_item = 0;
    }

    fn days(&self) -> i64 {
        days_from_civil(self.cur.0, self.cur.1, self.cur.2)
    }

    fn set_days(&mut self, d: i64) {
        self.plan_top = 0;
        self.cur = civil(d);
        self.sel_item = 0;
    }

    fn today(&mut self) {
        let l = self.port.local(self.port.now_unix());
        self.cur = (l.year, l.month, l.day);
    }

    fn shift_month(&mut self, by: i64) {
        let m0 = self.cur.0 * 12 + self.cur.1 as i64 - 1 + by;
        let (y, m) = (m0.div_euclid(12), (m0.rem_euclid(12) + 1) as u32);
        let dim = {
            let next = if m == 12 { days_from_civil(y + 1, 1, 1) } else { days_from_civil(y, m + 1, 1) };
            (next - days_from_civil(y, m, 1)) as u32
        };
        self.cur = (y, m, self.cur.2.min(dim));
        self.sel_item = 0;
    }

    fn ok(&mut self, m: impl Into<String>) {
        self.status = Some((m.into(), true));
    }
    fn fail(&mut self, m: impl Into<String>) {
        self.status = Some((m.into(), false));
    }

    fn day_start(&self, days: i64) -> i64 {
        let (y, m, d) = civil(days);
        self.port.local_to_unix(y, m, d, 0, 0, 0)
    }

    /// Everything on one day, soonest first: events, and alarms when they are shown.
    pub fn items(&self, days: i64) -> Vec<Item> {
        let (from, to) = (self.day_start(days), self.day_start(days + 1));
        let mut v: Vec<(i64, Item)> = Vec::new();
        for o in self.port.events_in(from, to) {
            let (when, sub) = if o.all_day {
                ("all day".to_string(), String::new())
            } else {
                let s = self.port.local(o.start);
                let e = self.port.local(o.end);
                (format!("{:02}:{:02}", s.hour, s.minute), if o.end > o.start { format!("until {:02}:{:02}", e.hour, e.minute) } else { String::new() })
            };
            let mut sub = sub;
            if o.repeat != Repeat::None {
                sub = format!("{}{}repeats {}", sub, if sub.is_empty() { "" } else { " · " }, o.repeat.label());
            }
            if let Some(r) = o.remind {
                sub = format!("{}{}reminder {} min before", sub, if sub.is_empty() { "" } else { " · " }, r);
            }
            v.push((o.start, Item { alarm: false, id: o.id, when, title: o.title, sub, off: false, by_assistant: o.by == "assistant" }));
        }
        if self.show_alarms {
            for a in self.port.alarms_in(from, to) {
                let l = self.port.local(a.at);
                v.push((a.at, Item { alarm: true, id: a.id, when: format!("{:02}:{:02}", l.hour, l.minute), title: a.label, sub: format!("alarm · {}", a.days), off: !a.enabled, by_assistant: false }));
            }
        }
        v.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.title.cmp(&b.1.title)));
        v.into_iter().map(|x| x.1).collect()
    }

    fn event_form(&self) -> Form {
        let (y, m, d) = self.cur;
        Form::new("New event")
            .text("Title", "", "what is it?")
            .text("Date", &format!("{y}-{m:02}-{d:02}"), "YYYY-MM-DD")
            .text("Starts at", "09:00", "HH:MM, empty for an all-day event")
            .text("Minutes", "60", "how long")
            .choice("Repeat", &["once", "daily", "weekly", "monthly", "yearly"], 0)
            .text("Remind", "10", "minutes before; empty for none")
            .text("Notes", "", "optional")
    }

    fn alarm_form(&self) -> Form {
        Form::new("New alarm").text("Time", "07:00", "HH:MM, or 7:00am").text("Label", "", "what is it for?").choice("Rings", &["once", "daily", "weekdays", "weekends"], 0).text("Or on days", "", "optional: mon,wed,fri")
    }

    fn submit_event(&mut self, f: &Form) -> Result<(), String> {
        let title = f.value(0);
        let time = f.value(2);
        let when = if time.is_empty() { f.value(1) } else { format!("{} {}", f.value(1), time) };
        let (start, all_day) = parse_local(&Zone(&*self.port), &when)?;
        let minutes = if all_day || f.value(3).is_empty() { 0 } else { f.value(3).parse::<u32>().map_err(|_| "Minutes must be a number".to_string())? };
        let remind = if f.value(5).is_empty() { None } else { Some(f.value(5).parse::<u32>().map_err(|_| "Remind must be a number of minutes".to_string())?) };
        let e = self.port.add_event(&title, start, minutes, all_day, Repeat::ALL[f.choice_idx(4).min(4)], &f.value(6), remind)?;
        self.port.audit("calendar.add", &e.title);
        let l = self.port.local(e.start + if all_day { 3600 } else { 0 });
        self.cur = (l.year, l.month, l.day);
        Ok(())
    }

    fn submit_alarm(&mut self, f: &Form) -> Result<(), String> {
        let (h, m) = parse_hm(&f.value(0)).ok_or("The time must look like 07:30 or 7:30am")?;
        let days = if f.value(3).is_empty() { [0u8, 0x7f, 0b0111110, 0b1000001][f.choice_idx(2).min(3)] } else { parse_days(&f.value(3))? };
        let a = self.port.add_alarm(&f.value(1), h, m, days)?;
        self.port.audit("alarm.add", &a.label);
        Ok(())
    }

    fn delete(&mut self, it: &Item) {
        let r = if it.alarm { self.port.remove_alarm(&it.id) } else { self.port.remove_event(&it.id) };
        match r {
            Ok(()) => {
                self.port.audit(if it.alarm { "alarm.delete" } else { "calendar.delete" }, &it.title);
                self.ok(format!("Deleted “{}”.", it.title));
            }
            Err(e) => self.fail(e),
        }
        self.sel_item = 0;
        self.sel_alarm = 0;
    }

    fn open_form(&mut self) {
        self.mem = DialogMemory::new();
        self.mode = if self.tab == Tab::Calendar { Mode::Event(self.event_form()) } else { Mode::Alarm(self.alarm_form()) };
    }

    fn switch_alarm(&mut self, i: usize) {
        if let Some(a) = self.port.alarms().get(i) {
            if let Err(e) = self.port.set_alarm_enabled(&a.id, !a.enabled) {
                self.fail(e);
            }
        }
    }

    /// The form was submitted: keep the answer, or keep the form open with the reason.
    fn finish_form(&mut self) {
        let alarm = matches!(self.mode, Mode::Alarm(_));
        let form = match std::mem::replace(&mut self.mode, Mode::Browse) {
            Mode::Event(f) | Mode::Alarm(f) => f,
            _ => return,
        };
        let r = if alarm { self.submit_alarm(&form) } else { self.submit_event(&form) };
        match r {
            Ok(()) => self.ok(if alarm { "Alarm set." } else { "Event added." }),
            Err(e) => {
                let mut form = form;
                form.error = Some(e);
                self.mode = if alarm { Mode::Alarm(form) } else { Mode::Event(form) };
            }
        }
    }

    fn confirm_item(&mut self) {
        if let Mode::Confirm(it, _) = std::mem::replace(&mut self.mode, Mode::Browse) {
            self.delete(&it);
        }
    }

    fn event_in_form(&mut self, ev: &UiEvent) {
        let out = {
            let (Mode::Event(f) | Mode::Alarm(f)) = &mut self.mode else { return };
            match ev {
                UiEvent::Key(k) => f.key(*k),
                UiEvent::KeyMod(UiKey::Char('s' | 'S'), m) if m.ctrl && !m.alt => FormOut::Submit,
                UiEvent::KeyMod(UiKey::Tab, m) if m.shift && !m.ctrl && !m.alt => f.key(UiKey::Up),
                UiEvent::Text(t) => {
                    f.insert(t);
                    FormOut::None
                }
                UiEvent::Wheel(n) => {
                    self.mem.wheel(*n);
                    FormOut::None
                }
                UiEvent::Action(a) => match *a {
                    A_SAVE => FormOut::Submit,
                    A_CANCEL => FormOut::Cancel,
                    n if (A_FIELD..A_CHOICE_PREV).contains(&n) => {
                        f.focus_at((n - A_FIELD) as usize);
                        FormOut::None
                    }
                    n if (A_CHOICE_PREV..A_CHOICE_NEXT).contains(&n) => {
                        f.step_choice((n - A_CHOICE_PREV) as usize, false);
                        FormOut::None
                    }
                    n if n >= A_CHOICE_NEXT && n < A_CHOICE_NEXT + (A_CHOICE_NEXT - A_CHOICE_PREV) => {
                        f.step_choice((n - A_CHOICE_NEXT) as usize, true);
                        FormOut::None
                    }
                    _ => FormOut::None,
                },
                _ => FormOut::None,
            }
        };
        match out {
            FormOut::Cancel => self.mode = Mode::Browse,
            FormOut::Submit => self.finish_form(),
            FormOut::None => {}
        }
    }

    fn event_in_confirm(&mut self, ev: &UiEvent) {
        let Mode::Confirm(_, d) = &mut self.mode else { return };
        let r = match ev {
            UiEvent::Key(UiKey::Char('y')) => DialogEvent::Answer("confirm".into()),
            UiEvent::Key(k) => d.key(*k),
            UiEvent::Action(a) if d.owns(*a) => d.action(*a),
            _ => DialogEvent::None,
        };
        match r {
            DialogEvent::Answer(a) if a == "confirm" => self.confirm_item(),
            DialogEvent::Answer(_) | DialogEvent::Cancel => self.mode = Mode::Browse,
            DialogEvent::None | DialogEvent::Button(_) => {}
        }
    }

    /// The wheel, a trackpad's steps and a finger's drag move the list of the tab: the day's plan or the alarms (positive: towards the first).
    fn scroll_list(&mut self, n: i32) {
        let (len, fit, top) = if self.tab == Tab::Calendar { (self.items(self.days()).len(), self.plan_fit, &mut self.plan_top) } else { (self.port.alarms().len(), self.alarm_fit, &mut self.alarm_top) };
        let max = len.saturating_sub(fit.max(1));
        *top = (*top as i64 - steps(n)).clamp(0, max as i64) as usize;
    }

    fn event_in_browse(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Action(a) => match *a {
                A_TAB_CAL => self.tab = Tab::Calendar,
                A_TAB_CLOCK => self.tab = Tab::Clock,
                A_PREV_MONTH => self.shift_month(-1),
                A_NEXT_MONTH => self.shift_month(1),
                A_TODAY => self.today(),
                A_TOGGLE_ALARMS => self.show_alarms = !self.show_alarms,
                A_NEW_EVENT => {
                    self.mem = DialogMemory::new();
                    self.mode = Mode::Event(self.event_form());
                }
                A_NEW_ALARM => {
                    self.mem = DialogMemory::new();
                    self.mode = Mode::Alarm(self.alarm_form());
                }
                n if (A_SWITCH..A_SWITCH + 100).contains(&n) => self.switch_alarm((n - A_SWITCH) as usize),
                n if (A_DAY..A_DAY + DAYS_SHOWN).contains(&n) => {
                    // a day on the month grid
                    let first = days_from_civil(self.cur.0, self.cur.1, 1);
                    let grid0 = first - weekday_mon0(first) as i64;
                    self.set_days(grid0 + (n - A_DAY) as i64);
                }
                n if (A_ITEM..A_ITEM + 100).contains(&n) => self.sel_item = (n - A_ITEM) as usize,
                n if (A_ALARM_ROW..A_ALARM_ROW + 100).contains(&n) => self.sel_alarm = (n - A_ALARM_ROW) as usize,
                _ => {}
            },
            UiEvent::Wheel(n) => self.scroll_list(*n),
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::PageUp) => self.shift_month(-1),
            UiEvent::Key(UiKey::PageDown) => self.shift_month(1),
            UiEvent::Key(UiKey::Tab) => self.tab = if self.tab == Tab::Calendar { Tab::Clock } else { Tab::Calendar },
            UiEvent::Key(UiKey::Char('n')) => self.open_form(),
            UiEvent::Key(UiKey::Char('a')) if self.tab == Tab::Calendar => self.show_alarms = !self.show_alarms,
            UiEvent::Key(k) if self.tab == Tab::Calendar => match k {
                UiKey::Left => self.set_days(self.days() - 1),
                UiKey::Right => self.set_days(self.days() + 1),
                UiKey::Up => self.set_days(self.days() - 7),
                UiKey::Down => self.set_days(self.days() + 7),
                UiKey::Char('t') => self.today(),
                UiKey::Enter => {
                    let n = self.items(self.days()).len();
                    self.sel_item = if n == 0 { 0 } else { (self.sel_item + 1) % n };
                    self.plan_top = reveal(self.plan_top, self.plan_fit, self.sel_item);
                }
                UiKey::Char('d') | UiKey::Delete => {
                    if let Some(it) = self.items(self.days()).get(self.sel_item).cloned() {
                        self.mode = confirm_mode(it);
                    }
                }
                _ => {}
            },
            UiEvent::Key(k) => match k {
                UiKey::Up => {
                    self.sel_alarm = self.sel_alarm.saturating_sub(1);
                    self.alarm_top = reveal(self.alarm_top, self.alarm_fit, self.sel_alarm);
                }
                UiKey::Down => {
                    self.sel_alarm = (self.sel_alarm + 1).min(self.port.alarms().len().saturating_sub(1));
                    self.alarm_top = reveal(self.alarm_top, self.alarm_fit, self.sel_alarm);
                }
                UiKey::Char(' ') | UiKey::Enter => self.switch_alarm(self.sel_alarm),
                UiKey::Char('d') | UiKey::Delete => {
                    if let Some(a) = self.port.alarms().get(self.sel_alarm) {
                        self.mode = confirm_mode(Item { alarm: true, id: a.id.clone(), when: format!("{:02}:{:02}", a.hour, a.minute), title: a.label.clone(), sub: String::new(), off: !a.enabled, by_assistant: false });
                    }
                }
                _ => {}
            },
            _ => {}
        }
        Flow::Stay
    }
}

impl UiApp for CalendarApp {
    fn id(&self) -> &'static str {
        ID
    }
    fn title(&self) -> String {
        "Calendar".into()
    }
    fn wants_keyboard(&self) -> bool {
        matches!(&self.mode, Mode::Event(f) | Mode::Alarm(f) if f.focused_is_text())
    }
    /// Page Up and Page Down change the month, Ctrl+S saves a form and Shift+Tab goes back a field (the older tile's keys).
    fn wants_all_keys(&self) -> bool {
        true
    }
    /// The host sends pointer moves so a day of the month can be lit under the pointer (F-SDK-2494).
    fn wants_hover(&self) -> bool {
        true
    }
    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        tool_specs()
    }

    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        CalendarApp::run_tool(self, tool, args_json)
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if self.lazy && matches!(ev, UiEvent::Tick) {
            self.lazy = false;
            self.today();
        }
        match &self.mode {
            Mode::Event(_) | Mode::Alarm(_) => {
                self.event_in_form(ev);
                Flow::Stay
            }
            Mode::Confirm(..) => {
                self.event_in_confirm(ev);
                Flow::Stay
            }
            Mode::Browse => self.event_in_browse(ev),
        }
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let m = cx.metrics();
        let th = cx.colors_with_accent(ACCENT);
        let (w, h) = c.size();
        let area = Rect::new(0.0, 0.0, w, h);
        c.gradient(area, th.bg_top, th.bg_bottom);
        let x = m.font(PAD_X);
        let bw = (w - 2.0 * x).max(0.0);
        let mut y = m.font(PAD_TOP);
        y = self.draw_header(c, &th, &m, x, y, bw);
        if let Some((msg, ok)) = self.status.clone() {
            let t = fit(c, m.size(TypeRole::Small), &msg, TextStyle::Regular, bw);
            c.text(x, y - m.font(PAD_TOP) + m.gap(Space::Xxs), m.size(TypeRole::Small), if ok { th.ok } else { th.err }, &t, TextStyle::Regular);
            y += m.font(STATUS_H);
        }
        let body = Rect::new(x, y, bw, (h - y - m.font(BODY_BOTTOM)).max(0.0));
        match self.tab {
            Tab::Calendar => self.draw_calendar(c, &th, &m, body),
            Tab::Clock => self.draw_clock(c, &th, &m, body),
        }
        match &self.mode {
            Mode::Event(f) | Mode::Alarm(f) => form_dialog(f, &self.mem, &m).draw(c, &th, &m, area),
            Mode::Confirm(_, d) => d.draw(c, &th, &m, area),
            Mode::Browse => {}
        }
    }
}

impl CalendarApp {
    /// The tabs and the buttons beside them; returns the y where the body begins.
    fn draw_header(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, w: f32) -> f32 {
        let th_h = m.font(TAB_H).max(m.min_target());
        let size = m.size(TypeRole::Label);
        let mut tx = x;
        for (label, action, on) in [("Calendar", A_TAB_CAL, self.tab == Tab::Calendar), ("Clock & alarms", A_TAB_CLOCK, self.tab == Tab::Clock)] {
            let tw = c.measure(size, label, TextStyle::Bold) + 2.0 * m.font(TAB_PAD);
            let r = Rect::new(tx, y, tw, th_h);
            widgets::surface(c, th, m, r, if on { th.card_sel } else { th.card }, Radius::Lg, false);
            if on {
                c.rect(Rect::new(r.x + r.w * 0.3, r.y + r.h - m.line(Line::Thick) - m.line(Line::Hair), r.w * 0.4, m.line(Line::Thick)), th.accent);
            }
            c.text(r.x + m.font(TAB_PAD), r.y + (r.h - size) / 2.0, size, if on { th.accent } else { th.muted }, label, TextStyle::Bold);
            c.hit(r, Hit::new(action, label, Role::Tab).with_state(if on { Hit::SELECTED } else { 0 }));
            tx += tw + m.gap(Space::Md);
        }
        let tabs_w = tx - x - m.gap(Space::Md);
        let btn = |c: &mut dyn Canvas, label: &str| c.measure(m.size(TypeRole::Label), label, TextStyle::Bold) + 2.0 * m.gap(Space::Lg) + 2.0 * m.gap(Space::Xxs) + m.font(BTN_PAD);
        let mut y_out = y;
        let mut rx = x + w;
        if self.tab == Tab::Calendar {
            let l = "+ Event (n)";
            let bw = btn(c, l);
            let l2 = if self.show_alarms { "Alarms: shown (a)" } else { "Alarms: hidden (a)" };
            let bw2 = btn(c, l2);
            // the two buttons share the row with the tabs only when they fit beside them; else they take a row of their own under the tabs
            let own_row = bw + bw2 + m.gap(Space::Md) > w - tabs_w - m.gap(Space::Md);
            let by = if own_row { y + th_h.max(m.font(OWN_ROW)) } else { y };
            widgets::button(c, th, m, Rect::new(rx - bw, by, bw, th_h), l, A_NEW_EVENT, true);
            rx -= bw + m.gap(Space::Md);
            widgets::button(c, th, m, Rect::new(rx - bw2, by, bw2, th_h), l2, A_TOGGLE_ALARMS, false);
            if own_row {
                y_out = by;
            }
        } else {
            let l = "+ Alarm (n)";
            let bw = btn(c, l);
            // the button takes a row of its own under the tabs when it does not fit beside them (the old tile hid the second tab instead)
            let own_row = bw > w - tabs_w - m.gap(Space::Md);
            let by = if own_row { y + th_h.max(m.font(OWN_ROW)) } else { y };
            widgets::button(c, th, m, Rect::new(rx - bw, by, bw, th_h), l, A_NEW_ALARM, true);
            if own_row {
                y_out = by;
            }
        }
        y_out + m.font(HEADER_H).max(th_h + m.gap(Space::Md))
    }

    fn draw_calendar(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, body: Rect) {
        let now = self.port.now_unix();
        let today = {
            let l = self.port.local(now);
            days_from_civil(l.year, l.month, l.day)
        };
        let label = m.size(TypeRole::Label);
        // with no room for the day's plan beside it (it is not drawn then) the month takes the whole width
        let grid_w = if body.w * PLAN_SHARE - m.font(PAD_X) * 0.75 >= m.font(PLAN_MIN_W) { (body.w * (1.0 - PLAN_SHARE)).min(m.font(GRID_MAX_W)) } else { body.w };
        let (y, mo) = (self.cur.0, self.cur.1);
        // month header: the buttons at the right, the name in the room left of them
        let title = format!("{} {}", MONTHS[mo as usize - 1], y);
        let mut hx = body.x + grid_w;
        let bh = m.min_target().max(m.font(TAB_H));
        for (l, action) in [("›", A_NEXT_MONTH), ("Today", A_TODAY), ("‹", A_PREV_MONTH)] {
            let bw = (c.measure(label, l, TextStyle::Bold) + 2.0 * m.gap(Space::Lg) + 2.0 * m.gap(Space::Xxs)).max(m.min_target());
            hx -= bw + m.gap(Space::Sm);
            widgets::button(c, th, m, Rect::new(hx, body.y, bw, bh), l, action, false);
        }
        let big = m.size(TypeRole::Display);
        let title = fit(c, big, &title, TextStyle::Bold, (hx - body.x - m.gap(Space::Md)).max(m.font(CELL_MIN_H)));
        c.text(body.x, body.y + m.gap(Space::Xs), big, th.text, &title, TextStyle::Bold);
        let gy = body.y + m.font(MONTH_TOP).max(bh + m.gap(Space::Md));
        let cw = grid_w / WEEK;
        let cap = m.size(TypeRole::Caption);
        for (i, d) in WEEKDAYS.iter().enumerate() {
            // the day names shrink to their first letter when the column is narrower than the word
            let d: &str = if c.measure(cap, d, TextStyle::Bold) + m.gap(Space::Md) + m.gap(Space::Xxs) > cw { &d[..1] } else { d };
            c.text(body.x + i as f32 * cw + m.gap(Space::Md), gy, cap, th.dim, d, TextStyle::Bold);
        }
        let first = days_from_civil(y, mo, 1);
        let grid0 = first - weekday_mon0(first) as i64;
        let ch = ((body.h - m.font(MONTH_TOP) - m.font(CELL_TOP)) / MONTH_ROWS).clamp(m.font(CELL_MIN_H), m.font(CELL_MAX_H));
        let (from, to) = (self.day_start(grid0), self.day_start(grid0 + DAYS_SHOWN as i64));
        let events = self.port.events_in(from, to);
        let alarms = if self.show_alarms { self.port.alarms_in(from, to) } else { vec![] };
        let day_of = |t: i64| {
            let l = self.port.local(t);
            days_from_civil(l.year, l.month, l.day)
        };
        let cur_days = self.days();
        let gap = m.font(CELL_GAP);
        let radius = m.radius(Radius::Md);
        let clip = Rect::new(body.x, body.y, body.w, body.h);
        c.clipped(clip, &mut |c: &mut dyn Canvas| {
            for i in 0..DAYS_SHOWN as i64 {
                let (col, row) = ((i % 7) as f32, (i / 7) as f32);
                let r = Rect::new(body.x + col * cw + gap / 2.0, gy + m.font(CELL_TOP) + row * ch, cw - gap, ch - gap);
                let days = grid0 + i;
                let (_, mm, dd) = civil(days);
                let sel = days == cur_days;
                // F-SDK-2494: the day under the pointer is lit like the selected one (the older tile did); remove with `wants_hover`
                let lit = sel || m.pointer.hover == Some(A_DAY + i as u32);
                widgets::surface(c, th, m, r, if lit { th.card_sel } else { th.card }, Radius::Md, false);
                if sel {
                    c.outline(r, radius, m.line(Line::Normal), th.accent);
                }
                c.hit(r, Hit::new(A_DAY + i as u32, format!("{dd} {}", MONTHS[mm as usize - 1]), Role::Button).with_state(if sel { Hit::SELECTED } else { 0 }));
                if days == today {
                    c.outline(r, radius, m.line(Line::Thick), th.accent);
                }
                let in_month = mm == mo;
                let pad = m.gap(Space::Md) + m.gap(Space::Xxs) / 2.0;
                c.text(r.x + pad, r.y + m.gap(Space::Sm), label, if in_month { th.text } else { th.dim }, &dd.to_string(), if sel || days == today { TextStyle::Bold } else { TextStyle::Regular });
                let n_ev = events.iter().filter(|o| day_of(o.start) <= days && days <= day_of((o.end - 1).max(o.start))).count();
                let dot = m.font(DOT_R);
                for k in 0..n_ev.min(4) {
                    circle(c, r.x + m.font(DOT_X) + k as f32 * m.font(DOT_SPACE), r.y + r.h - m.font(DOT_Y), dot, if in_month { th.accent } else { th.dim });
                }
                if n_ev > 4 {
                    c.text(r.x + m.font(DOT_X) + MAX_DOTS * m.font(DOT_SPACE) - m.gap(Space::Xs), r.y + r.h - m.font(DOT_PLUS_Y), cap, th.muted, "+", TextStyle::Bold);
                }
                if alarms.iter().any(|a| a.enabled && day_of(a.at) == days) {
                    // an alarm clock: a ring with two small feet
                    let (cx0, cy0) = (r.x + r.w - m.font(BELL_X), r.y + m.font(BELL_Y));
                    let col = if in_month { th.amber } else { th.dim };
                    let rr = m.font(DOT_R * 1.5);
                    ring(c, cx0, cy0, rr, m.line(Line::Normal), col);
                    c.line(cx0, cy0, cx0, cy0 - rr * 0.6, m.line(Line::Normal), col);
                    c.line(cx0 - rr * 1.1, cy0 - rr * 1.1, cx0 - rr * 0.65, cy0 - rr * 1.45, m.line(Line::Normal), col);
                    c.line(cx0 + rr * 1.1, cy0 - rr * 1.1, cx0 + rr * 0.65, cy0 - rr * 1.45, m.line(Line::Normal), col);
                }
            }
        });
        // the chosen day's plan
        let px = body.x + grid_w + m.font(PAD_X) * 0.75;
        let pw = body.x + body.w - px;
        if pw < m.font(PLAN_MIN_W) {
            return;
        }
        let (cy_, cm, cd) = self.cur;
        let wd = weekday_mon0(cur_days);
        // the long date is fitted to the pane, with an ellipsis as the last resort, so how wide today's names are never decides whether the heading overflows
        let long = format!("{} {} {}", LONG_WEEKDAYS[wd as usize], cd, MONTHS[cm as usize - 1]);
        let ph = m.size(TypeRole::Title);
        let heading = fit(c, ph, &long, TextStyle::Bold, pw);
        c.text(px, body.y + m.gap(Space::Xs), ph, th.text, &heading, TextStyle::Bold);
        c.text(px, body.y + m.font(PLAN_DAY_SIZE) * 1.5, m.size(TypeRole::Small), th.muted, &format!("{cy_}{}", if cur_days == today { "  ·  today" } else { "" }), TextStyle::Regular);
        let items = self.items(cur_days);
        self.sel_item = self.sel_item.min(items.len().saturating_sub(1));
        let mut iy = body.y + m.font(PLAN_DAY_SIZE) * PLAN_ROWS_AT;
        if items.is_empty() {
            // F-SDK-7904: the icon of the empty day above the words (a glow behind it, the calendar icon on it); to remove: delete these four lines
            let (isz, icx) = (m.font(ITEM_H) * EMPTY_ICON_SHARE, px + pw / 2.0);
            let icy = iy + m.font(ITEM_H) * HALF;
            c.radial_glow(icx, icy, isz, with_alpha(th.accent, EMPTY_GLOW_ALPHA), with_alpha(th.accent, 0));
            c.icon("calendar", Rect::new(icx - isz * HALF, icy - isz * HALF, isz, isz), th.muted);
            let t = fit(c, m.size(TypeRole::Large), "Nothing planned", TextStyle::Bold, pw);
            let tw = c.measure(m.size(TypeRole::Large), &t, TextStyle::Bold);
            c.text(px + ((pw - tw) / 2.0).max(0.0), iy + m.font(ITEM_H), m.size(TypeRole::Large), th.text, &t, TextStyle::Bold);
            let hint = fit(c, m.size(TypeRole::Small), "Press N to add an event, or ask the assistant to plan it.", TextStyle::Regular, pw);
            let hw = c.measure(m.size(TypeRole::Small), &hint, TextStyle::Regular);
            c.text(px + ((pw - hw) / 2.0).max(0.0), iy + m.font(ITEM_H) + m.font(PLAN_DAY_SIZE) * 1.5, m.size(TypeRole::Small), th.muted, &hint, TextStyle::Regular);
        }
        let rh = m.font(ITEM_H).max(m.min_target() + m.gap(Space::Sm));
        let fit_n = (((body.y + body.h - iy) / rh).floor() as usize).max(1);
        self.plan_fit = fit_n;
        self.plan_top = self.plan_top.min(items.len().saturating_sub(fit_n));
        for (i, it) in items.iter().enumerate().skip(self.plan_top).take(fit_n) {
            let r = Rect::new(px, iy, pw, rh - m.font(ROW_GAP));
            let sel = i == self.sel_item;
            widgets::surface(c, th, m, r, if sel { th.card_sel } else { th.card }, Radius::Md, false);
            if sel {
                c.outline(r, m.radius(Radius::Md), m.line(Line::Normal), with_alpha(th.accent, SELECTED_EDGE));
            }
            c.hit(r, Hit::new(A_ITEM + i as u32, it.title.clone(), Role::ListItem).with_state(if sel { Hit::SELECTED } else { 0 }));
            let col = if it.alarm { th.amber } else { th.accent };
            let col = if it.off { th.dim } else { col };
            c.rect(Rect::new(r.x, r.y + m.gap(Space::Md), m.gap(Space::Xs), r.h - 2.0 * m.gap(Space::Md)), col);
            let body_size = m.size(TypeRole::Body);
            c.text(r.x + m.font(PAD_X) * 0.6, r.y + m.gap(Space::Md), body_size, col, &it.when, TextStyle::Bold);
            let tw = c.measure(body_size, &it.when, TextStyle::Bold);
            let ts = m.size(TypeRole::Label);
            let title = fit(c, ts, &it.title, TextStyle::Bold, (r.w - tw - m.font(PAD_X) * 2.5).max(0.0));
            c.text(r.x + m.font(PAD_X) * 1.1 + tw, r.y + m.gap(Space::Sm), ts, if it.off { th.dim } else { th.text }, &title, TextStyle::Bold);
            let mut sub = it.sub.clone();
            if it.off {
                sub = format!("{sub} · off");
            }
            if it.by_assistant {
                sub = format!("{sub}{}planned by the assistant", if sub.is_empty() { "" } else { " · " });
            }
            let sub = fit(c, cap, &sub, TextStyle::Regular, (r.w - m.font(PAD_X) * 1.2).max(0.0));
            c.text(r.x + m.font(PAD_X) * 0.6, r.y + m.font(PAD_X) * 1.3, cap, th.muted, &sub, TextStyle::Regular);
            iy += rh;
        }
        if items.len() > self.plan_top + fit_n {
            c.text(px, iy, cap, th.dim, &format!("+{} more", items.len() - self.plan_top - fit_n), TextStyle::Regular);
        }
    }

    fn draw_clock(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, body: Rect) {
        let now = self.port.now_unix();
        let l = self.port.local(now);
        // the clock face
        // with no room for the alarms beside it (they are not drawn then) the clock takes the whole width and is centred in it
        let beside = (body.w * CLOCK_SHARE).min(m.font(CLOCK_MAX_W));
        let left_w = if body.w - beside - m.font(PAD_X) < m.font(ALARMS_MIN_W) { body.w } else { beside };
        let r = (left_w.min(body.h - m.font(PAD_X) * FACE_MARGIN) / 2.0 - m.gap(Space::Lg)).max(m.font(PAD_X) * FACE_MIN);
        let (ccx, ccy) = (body.x + left_w / 2.0, body.y + r + m.font(PAD_TOP) * 1.4);
        // F-SDK-7904: a soft glow of the accent behind the face (the older tile drew it; one `Canvas::radial_glow`). To remove: delete this line.
        c.radial_glow(ccx, ccy, r + m.gap(Space::Lg) * CLOCK_GLOW_REACH, with_alpha(th.accent, CLOCK_GLOW_ALPHA), with_alpha(th.accent, 0));
        circle(c, ccx, ccy, r + m.gap(Space::Md), th.well);
        ring(c, ccx, ccy, r + m.gap(Space::Md), m.line(Line::Hair), with_alpha(th.accent, 70));
        ring(c, ccx, ccy, r, m.line(Line::Thick) * 1.25, th.accent);
        let inset = m.gap(Space::Sm);
        for i in 0..60 {
            let a = i as f32 * std::f32::consts::TAU / SECONDS;
            let (sn, cs) = a.sin_cos();
            let (len, wd, col) = if i % 5 == 0 { (r * 0.12, m.line(Line::Thick) * 1.5, th.text) } else { (r * 0.05, m.line(Line::Normal) * 1.5, th.dim) };
            c.line(ccx + sn * (r - inset), ccy - cs * (r - inset), ccx + sn * (r - inset - len), ccy - cs * (r - inset - len), wd, col);
        }
        let hand = |c: &mut dyn Canvas, frac: f32, len: f32, wd: f32, col: Color| {
            let a = frac * std::f32::consts::TAU;
            c.line(ccx, ccy, ccx + a.sin() * len, ccy - a.cos() * len, wd, col);
        };
        hand(c, ((l.hour % 12) as f32 + l.minute as f32 / SECONDS) / HOURS, r * 0.5, m.line(Line::Thick) * 2.5, th.text);
        hand(c, (l.minute as f32 + l.second as f32 / SECONDS) / SECONDS, r * 0.76, m.line(Line::Thick) * 1.75, th.accent);
        hand(c, l.second as f32 / SECONDS, r * 0.84, m.line(Line::Normal) * 0.9, th.magenta);
        circle(c, ccx, ccy, m.gap(Space::Sm), th.magenta);
        let ty = ccy + r + m.font(PAD_X) * 0.9;
        let t = format!("{:02}:{:02}:{:02}", l.hour, l.minute, l.second);
        let big = m.font(CLOCK_TIME_SIZE);
        let tw = c.measure(big, &t, TextStyle::Bold);
        c.text(ccx - tw / 2.0, ty, big, th.text, &t, TextStyle::Bold);
        let d = format!("{}, {} {} {}", SUNDAY_FIRST[l.weekday as usize % 7], l.day, MONTHS[l.month as usize - 1], l.year);
        let ds = m.font(DATE_SIZE);
        let dw = c.measure(ds, &d, TextStyle::Regular);
        c.text(ccx - dw / 2.0, ty + big * 1.2, ds, th.muted, &d, TextStyle::Regular);
        let z = format!("{} (UTC{}{:02}:{:02})", l.abbrev, if l.offset < 0 { '-' } else { '+' }, l.offset.abs() / 3600, l.offset.abs() % 3600 / 60);
        let zs = m.size(TypeRole::Small);
        let zw = c.measure(zs, &z, TextStyle::Regular);
        c.text(ccx - zw / 2.0, ty + big * 1.2 + ds * 1.5, zs, th.dim, &z, TextStyle::Regular);
        // the alarms
        let px = body.x + left_w + m.font(PAD_X);
        let pw = body.x + body.w - px;
        if pw < m.font(ALARMS_MIN_W) {
            return;
        }
        let title = m.size(TypeRole::Title);
        c.text(px, body.y + m.gap(Space::Xs), title, th.text, "Alarms", TextStyle::Bold);
        let bs = m.size(TypeRole::Body);
        match self.port.next_alarm() {
            Some(a) => {
                let mins = (a.at - now + 59) / 60;
                let left = if mins >= 60 * 24 { format!("{}d {}h", mins / 1440, mins % 1440 / 60) } else if mins >= 60 { format!("{}h {}m", mins / 60, mins % 60) } else { format!("{mins} min") };
                let s = fit(c, bs, &format!("Next: “{}” in {left}", a.label), TextStyle::Bold, pw);
                c.text(px, body.y + title * 1.6, bs, th.amber, &s, TextStyle::Bold);
            }
            None => {
                c.text(px, body.y + title * 1.6, bs, th.muted, "No alarm is set.", TextStyle::Regular);
            }
        }
        let alarms = self.port.alarms();
        self.sel_alarm = self.sel_alarm.min(alarms.len().saturating_sub(1));
        let rh = m.font(ALARM_H).max(m.min_target() + m.gap(Space::Sm));
        let mut y = body.y + title * ALARM_ROWS_AT;
        let fit_n = (((body.y + body.h - y) / rh).floor() as usize).max(1);
        self.alarm_fit = fit_n;
        self.alarm_top = self.alarm_top.min(alarms.len().saturating_sub(fit_n));
        if alarms.is_empty() {
            let s = fit(c, m.size(TypeRole::Label), "Press N to set one, or ask the assistant: \"wake me at 6:30 on weekdays\".", TextStyle::Regular, pw);
            c.text(px, y + m.gap(Space::Sm), m.size(TypeRole::Label), th.muted, &s, TextStyle::Regular);
        }
        for (i, a) in alarms.iter().enumerate().skip(self.alarm_top).take(fit_n) {
            let r = Rect::new(px, y, pw, rh - m.font(ROW_GAP));
            let sel = i == self.sel_alarm;
            widgets::surface(c, th, m, r, if sel { th.card_sel } else { th.card }, Radius::Lg, false);
            if sel {
                c.outline(r, m.radius(Radius::Lg), m.line(Line::Normal), with_alpha(th.accent, SELECTED_EDGE));
            }
            c.hit(r, Hit::new(A_ALARM_ROW + i as u32, a.label.clone(), Role::ListItem).with_state(if sel { Hit::SELECTED } else { 0 }));
            let tcol = if a.enabled { th.text } else { th.dim };
            let ts = format!("{:02}:{:02}", a.hour, a.minute);
            let tsize = m.font(ALARM_TIME_SIZE);
            c.text(r.x + m.gap(Space::Xl), r.y + m.gap(Space::Md), tsize, tcol, &ts, TextStyle::Bold);
            let tw = c.measure(tsize, &ts, TextStyle::Bold);
            let room = (r.w - tw - m.font(SWITCH_W) - m.font(PAD_X) * ROW_RESERVE).max(0.0);
            let label = fit(c, m.size(TypeRole::Label), &a.label, TextStyle::Bold, room);
            c.text(r.x + m.gap(Space::Xl) * 2.0 + tw, r.y + m.gap(Space::Md), m.size(TypeRole::Label), tcol, &label, TextStyle::Bold);
            let sub = format!("{}{}", a.days_label(), if a.by == "assistant" { " · set by the assistant" } else { "" });
            let sub = fit(c, cap_size(m), &sub, TextStyle::Regular, room);
            c.text(r.x + m.gap(Space::Xl) * 2.0 + tw, r.y + m.gap(Space::Md) + m.size(TypeRole::Label) * 1.4, cap_size(m), th.muted, &sub, TextStyle::Regular);
            // the on/off switch
            let (sw, sh) = (m.font(SWITCH_W), m.font(SWITCH_H));
            let (sx, sy) = (r.x + r.w - sw - m.gap(Space::Xl), r.y + r.h / 2.0 - sh / 2.0);
            c.rrect(Rect::new(sx, sy, sw, sh), sh / 2.0, if a.enabled { th.amber } else { th.well });
            c.outline(Rect::new(sx, sy, sw, sh), sh / 2.0, m.line(Line::Hair), th.border);
            let kr = sh / 2.0 - m.line(Line::Thick);
            circle(c, if a.enabled { sx + sw - sh / 2.0 } else { sx + sh / 2.0 }, sy + sh / 2.0, kr, th.text);
            let pad = m.gap(Space::Sm);
            let hh = (sh + 2.0 * pad).max(m.min_target());
            c.hit(Rect::new(sx - pad, sy + sh / 2.0 - hh / 2.0, sw + 2.0 * pad, hh), Hit::new(A_SWITCH + i as u32, format!("{} alarm switch", a.label), Role::Button).with_state(if a.enabled { Hit::CHECKED } else { 0 }));
            y += rh;
        }
    }
}

fn cap_size(m: &Metrics) -> f32 {
    m.size(TypeRole::Caption)
}

/// The question before a delete: a Material dialog (answers `confirm` and `cancel`; `y` still confirms).
fn confirm_mode(it: Item) -> Mode {
    let d = Dialog::ask(A_CONFIRM, &format!("Delete the {} “{}”?", if it.alarm { "alarm" } else { "event" }, it.title), "Press y to confirm, or Esc to cancel.", "Delete", true);
    Mode::Confirm(it, d)
}

/// The new event or alarm form: a Material dialog whose body is the app's fields (a body that scrolls when the pane is short, and follows the field
/// that has the keyboard); the footer is Cancel and Save, the error line sits above it.
fn form_dialog(f: &Form, mem: &DialogMemory, m: &Metrics) -> Dialog {
    mem.body_size_hint(f.fields.len() as f32 * field_pitch(m));
    let (form, memory) = (f.clone(), mem.clone());
    let mut d = Dialog::with_footer(A_FORM, f.title, Footer::SaveCancel).modal_strict().custom(move |c, th, m, r| draw_fields(c, th, m, r.w, &form, &memory)).remember(mem);
    d.set_error(f.error.as_deref());
    d
}

/// How far apart the fields of a form are: a label, a box and a gap.
fn field_pitch(m: &Metrics) -> f32 {
    m.size(TypeRole::Small) * 1.6 + m.font(FIELD_H).max(m.min_target()) + m.gap(Space::Md)
}

/// The fields of a form from the top left of the body, `w` wide; returns the height used.
fn draw_fields(c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32, f: &Form, mem: &DialogMemory) -> f32 {
    let label = m.size(TypeRole::Small);
    let fh = m.font(FIELD_H).max(m.min_target());
    let pitch = field_pitch(m);
    let mut fy = 0.0;
    for (i, fl) in f.fields.iter().enumerate() {
        let focused = i == f.focus;
        if focused {
            mem.reveal(i, fy, pitch);
        }
        c.text(0.0, fy, label, if focused { th.text } else { th.muted }, fl.label, TextStyle::Bold);
        let r = Rect::new(0.0, fy + label * 1.5, w, fh);
        widgets::input_box(c, th, m, r, focused);
        let size = m.size(TypeRole::Label);
        let ty = r.y + ((r.h - size) / 2.0).max(0.0);
        let tp = m.gap(Space::Md) + m.gap(Space::Xxs);
        match &fl.kind {
            Kind::Choice(opts) => {
                let t = fit(c, size, &format!("◀  {}  ▶", opts.get(fl.choice).copied().unwrap_or("")), TextStyle::Regular, (r.w - 2.0 * tp).max(0.0));
                c.text(r.x + tp, ty, size, th.text, &t, TextStyle::Regular);
                // the left half steps back, the right half steps forward
                c.hit(Rect::new(r.x, r.y, r.w / 2.0, r.h), Hit::new(A_CHOICE_PREV + i as u32, format!("{} previous", fl.label), Role::Button));
                c.hit(Rect::new(r.x + r.w / 2.0, r.y, r.w / 2.0, r.h), Hit::new(A_CHOICE_NEXT + i as u32, format!("{} next", fl.label), Role::Button).with_value(opts.get(fl.choice).copied().unwrap_or("")));
            }
            Kind::Text => {
                let room = (r.w - 2.0 * tp).max(0.0);
                if fl.value.is_empty() {
                    let t = fit(c, size, fl.hint, TextStyle::Regular, room);
                    c.text(r.x + tp, ty, size, th.dim, &t, TextStyle::Regular);
                    if focused {
                        c.rect(Rect::new(r.x + tp, ty, m.line(Line::Thick), size * 1.2), th.accent);
                    }
                } else {
                    // the part before the caret is kept in view: a long value is cut at its left
                    let chars: Vec<char> = fl.value.chars().collect();
                    let caret = fl.caret.min(chars.len());
                    let mut start = 0;
                    while start < caret && c.measure(size, &chars[start..caret].iter().collect::<String>(), TextStyle::Regular) > room - m.gap(Space::Md) {
                        start += 1;
                    }
                    let mut end = chars.len();
                    while end > caret && c.measure(size, &chars[start..end].iter().collect::<String>(), TextStyle::Regular) > room {
                        end -= 1;
                    }
                    let shown_text: String = chars[start..end].iter().collect();
                    c.text(r.x + tp, ty, size, th.text, &shown_text, TextStyle::Regular);
                    if focused {
                        let cw = c.measure(size, &chars[start..caret].iter().collect::<String>(), TextStyle::Regular);
                        c.rect(Rect::new(r.x + tp + cw, ty, m.line(Line::Thick), size * 1.2), th.accent);
                    }
                }
                c.hit(r, Hit::new(A_FIELD + i as u32, fl.label, Role::Field).with_value(fl.value.clone()));
            }
        }
        fy += pitch;
    }
    fy
}

#[cfg(test)]
mod tests;
