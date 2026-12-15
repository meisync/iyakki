//! Desktop widgets on the home screen (Q-HARI-WIDGETS): a column of glass cards at the right edge, drawn ONLY when the person switched them
//! on in Settings -> Desktop widgets (off by default; with both switches off this file draws and reserves nothing, so every existing frame is
//! unchanged). The card drawing (glass, analogue clock, month, today, quote rows) is ported from the sign-in scene of 1fbd65979 (the original author)
//! ; the data is not: the shell never reaches the network. The quotes come from the core as one JSON text
//! (`ServicesHandle::stock_bar_json`), and the switches are read from the person's settings file (`iyakki_shared::quotes`).
//! To remove the feature: delete this file, its `mod`, the `wid` field of `Shell`, and the two calls in `draw_launcher` and `sync_look`.

use super::*;
use iyakki_shared::quotes as q;

/// The column's width at the base scale, including the gap to the screen edge.
pub(super) const COLUMN: f32 = 300.0;
/// Narrower screens show no widgets (the icons come first).
pub(super) const MIN_WIDTH: u32 = 1000;
const RED: [u8; 4] = [255, 84, 72, 255];
const WHITE: [u8; 4] = [255, 255, 255, 255];
const GREY: [u8; 4] = [168, 172, 184, 255];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

/// The cards, in the order they are drawn down the column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Card {
    Clock,
    Today,
    Calendar,
    Stocks,
    /// Recent headlines of the watched companies (D-STOCK-NEWS-1; only with the news switch).
    News,
    /// The morning brief: the analysts' view per symbol, a button to make one now, and the fixed line "Not advice" (D-STOCK-BRIEF-1).
    Brief,
}

impl Card {
    /// The height at the base scale (the stock panel's is its minimum: it takes what is left, up to [`STOCKS_MAX`]).
    fn height(self) -> f32 {
        match self {
            Card::Clock => 168.0,
            Card::Today => 108.0,
            Card::Calendar => 176.0,
            Card::Stocks => 200.0,
            Card::News => 190.0,
            Card::Brief => 190.0,
        }
    }
}
const STOCKS_MAX: f32 = 340.0;
const GAP: f32 = 12.0;

#[cfg(test)]
/// Which cards fit in `room` (base-scale height), and how tall each is. The stock bar is kept first when it is on, then the clock, today and the
/// calendar; the result is in drawing order. Pure.
pub(super) fn plan(room: f32, board: bool, bar: bool) -> Vec<(Card, f32)> {
    plan_with(room, board, bar, false)
}

#[cfg(test)]
/// [`plan`] with the news card: it comes right after the stock panel in priority and is drawn under it, and it needs the stock bar.
pub(super) fn plan_with(room: f32, board: bool, bar: bool, news: bool) -> Vec<(Card, f32)> {
    plan_all(room, board, bar, news, false)
}

/// [`plan_with`] with the brief card, which follows the news card in priority and needs the stock bar too.
pub(super) fn plan_all(room: f32, board: bool, bar: bool, news: bool, brief: bool) -> Vec<(Card, f32)> {
    let mut want: Vec<Card> = Vec::new();
    if bar {
        want.push(Card::Stocks);
        if news {
            want.push(Card::News);
        }
        if brief {
            want.push(Card::Brief);
        }
    }
    if board {
        want.extend([Card::Clock, Card::Today, Card::Calendar]);
    }
    let mut used = 0.0;
    let mut kept: Vec<Card> = Vec::new();
    for c in want {
        let need = c.height() + if kept.is_empty() { 0.0 } else { GAP };
        if used + need <= room + 0.5 {
            used += need;
            kept.push(c);
        }
    }
    let mut out: Vec<(Card, f32)> = [Card::Clock, Card::Today, Card::Calendar, Card::Stocks, Card::News, Card::Brief].into_iter().filter(|c| kept.contains(c)).map(|c| (c, c.height())).collect();
    // the stock panel is the one that grows into the room that is left
    if let Some(st) = out.iter_mut().find(|(c, _)| *c == Card::Stocks) {
        st.1 = (st.1 + (room - used).max(0.0)).min(STOCKS_MAX);
    }
    out
}

/// What the core said about the bar, parsed from its JSON text.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Bar {
    pub state: String,
    pub line: String,
    pub rows: Vec<(String, Option<(f64, f64, f64)>)>,
    pub news_on: bool,
    pub news_line: String,
    pub news: Vec<NewsRow>,
    pub brief_on: bool,
    pub brief_at: String,
    pub brief_day: String,
    pub brief_line: String,
    pub brief_lines: Vec<String>,
    /// The labelled one-line mood of the headlines by the chat model (empty: the switch is off or no line is held).
    pub brief_mood: String,
    /// `HH:MM` of the last good stock fetch (empty: none yet), whether a fetch runs now, and the same for the news card.
    pub updated_at: String,
    pub busy: bool,
    pub news_updated_at: String,
    pub news_failed: bool,
}

/// One headline as the core sent it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct NewsRow {
    pub symbol: String,
    pub headline: String,
    pub source: String,
    pub age: String,
    pub url: String,
    /// The story's own summary (the core caps it); empty when there is none.
    pub summary: String,
}

/// The line that says when the card was last made true: `Updated 14:05` (the clock time of the last GOOD fetch, never invented), `Refreshing\u{2026}` while a
/// fetch runs, or `Not updated: <reason>` when the last fetch failed (the numbers then shown are the old ones). Empty when there is nothing to say. Pure.
pub(super) fn stamp_line(updated_at: &str, failed: bool, reason: &str, busy: bool) -> String {
    if busy {
        "Refreshing\u{2026}".into()
    } else if failed {
        format!("Not updated: {reason}")
    } else if updated_at.is_empty() {
        String::new()
    } else {
        format!("Updated {updated_at}")
    }
}

/// Only the host of a web address (no path, no query, no user): what the reader shows of a link. `None` for anything that is not http(s) with a host. Pure.
pub(super) fn url_host(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"))?;
    let auth = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = auth.rsplit('@').next().unwrap_or("");
    let host = host.split(':').next().unwrap_or("");
    if host.is_empty() || host.chars().any(|c| c.is_control() || c == ' ') {
        None
    } else {
        Some(host.to_string())
    }
}

/// F-SDK-9999m: the labelled mood line with the time the core made it (`As of 14:05.`); an older core serves no time.
fn mood_with_time(mood: String, at: String) -> String {
    if mood.is_empty() || at.is_empty() { mood } else { format!("{mood} As of {at}.") }
}

pub(super) fn parse_bar(text: &str) -> Bar {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else { return Bar::default() };
    let rows = v["rows"].as_array().map(|a| a.iter().map(|r| (r["symbol"].as_str().unwrap_or("").to_string(), r["price"].as_f64().map(|p| (p, r["change"].as_f64().unwrap_or(0.0), r["pct"].as_f64().unwrap_or(0.0))))).collect()).unwrap_or_default();
    let t = |x: &serde_json::Value, k: &str| x[k].as_str().unwrap_or("").to_string();
    let news = v["news"]["items"].as_array().map(|a| a.iter().map(|n| NewsRow { symbol: t(n, "symbol"), headline: t(n, "headline"), source: t(n, "source"), age: t(n, "age"), url: t(n, "url"), summary: t(n, "summary") }).collect()).unwrap_or_default();
    Bar { state: v["state"].as_str().unwrap_or("off").to_string(), line: v["line"].as_str().unwrap_or("").to_string(), rows, news_on: v["news"]["on"].as_bool().unwrap_or(false), news_line: t(&v["news"], "line"), news, brief_on: v["brief"]["on"].as_bool().unwrap_or(false), brief_at: t(&v["brief"], "at"), brief_day: t(&v["brief"]["latest"], "day"), brief_line: t(&v["brief"], "line"), brief_mood: mood_with_time(t(&v["brief"], "mood"), t(&v["brief"], "mood_at")), brief_lines: v["brief"]["latest"]["lines"].as_array().map(|a| a.iter().filter_map(|l| l.as_str().map(str::to_string)).collect()).unwrap_or_default(), updated_at: t(&v, "updated_at"), busy: v["busy"].as_bool().unwrap_or(false), news_updated_at: t(&v["news"], "updated_at"), news_failed: v["news"]["failed"].as_bool().unwrap_or(false) }
}

/// The remembered answers: the person's switches (read from their file about once a second) and the bar (asked of the core every few seconds).
#[derive(Default)]
pub(super) struct Cache {
    person: Option<(u64, String, q::Person)>,
    bar: Option<(u64, Bar)>,
    /// Where the headlines were drawn last, with their addresses (a tap on one opens it in the Browser tile).
    news_hits: Vec<(R, String)>,
    /// Where the Brief card's button was drawn last.
    brief_btn: Option<R>,
    /// Where the refresh buttons of the Stocks and the News card were drawn last.
    refresh_btn: [Option<R>; 2],
    /// Where the `+` of the Stocks card was drawn last, and the Add symbol prompt (what is typed, the words of the last refusal) with the places of its parts.
    add_btn: Option<R>,
    add: Option<(String, String)>,
    add_card: Option<R>,
    add_settings_btn: Option<R>,
    /// The headline whose summary is open in the reader, and where its Close button was drawn.
    reader: Option<NewsRow>,
    reader_close: Option<R>,
}

impl Shell {
    /// The person's switches; read again when a second has passed or the person changed.
    fn wid_person(&self) -> q::Person {
        let Some(user) = self.session.as_ref().map(|s| s.user.clone()) else { return q::Person::default() };
        let mut c = self.wid.borrow_mut();
        let stale = c.person.as_ref().is_none_or(|(at, u, _)| *u != user || self.tick.saturating_sub(*at) >= 30);
        if stale {
            c.person = Some((self.tick, user.clone(), q::person(self.env.services.dir(), &user)));
        }
        c.person.as_ref().map(|p| p.2.clone()).unwrap_or_default()
    }

    /// Forget what was read (a test, or the page just changed a switch).
    #[allow(dead_code)]
    pub(super) fn wid_forget(&self) {
        *self.wid.borrow_mut() = Cache::default();
    }

    /// Whether any widget is wanted and the screen is wide enough for the column.
    pub(super) fn wid_cards(&self, w: u32, h: u32, s: f32) -> Vec<(Card, f32)> {
        if w < MIN_WIDTH || self.session.is_none() || !matches!(self.screen, Screen::Launcher) || crate::theme::is_high_contrast() {
            return Vec::new();
        }
        let p = self.wid_person();
        if !p.widgets && !p.stock_bar {
            return Vec::new();
        }
        let _ = s;
        let (top, bottom) = self.wid_band(h, s);
        plan_all((bottom - top) / launcher::dock_scale(s), p.widgets, p.stock_bar, p.news && p.consent.is_some(), p.brief)
    }

    /// The vertical band of the column: from under the top bar to above the page dots.
    fn wid_band(&self, h: u32, s: f32) -> (f32, f32) {
        let r = launcher::machine_rect(w_of(self), h, s);
        (r.y, r.y + r.h)
    }

    /// The width reserved at the right edge of the launcher (0 when nothing is shown), at the base scale, for the launcher's inset.
    pub(super) fn wid_reserved(&self) -> f32 {
        let (w, h) = self.size;
        let s = scale_for(w, h);
        if self.wid_cards(w, h, s).is_empty() {
            0.0
        } else {
            COLUMN
        }
    }

    /// Ask the core for the bar every five seconds while it is on (a background round is the core's, never ours).
    fn wid_bar(&self) -> Bar {
        let Some(user) = self.session.as_ref().map(|s| s.user.clone()) else { return Bar::default() };
        let mut c = self.wid.borrow_mut();
        // every five seconds, every second while a fetch runs (so the time appears as soon as it is made)
        let every = if c.bar.as_ref().is_some_and(|(_, b)| b.busy) { 30 } else { 150 };
        if c.bar.as_ref().is_none_or(|(at, _)| self.tick.saturating_sub(*at) >= every) {
            let b = parse_bar(&self.env.services.stock_bar_json(&user));
            c.bar = Some((self.tick, b));
        }
        c.bar.as_ref().map(|b| b.1.clone()).unwrap_or_default()
    }

    /// Put an answer of the core in the cache (a test).
    #[cfg(test)]
    pub(super) fn wid_set_bar(&self, b: Bar) {
        self.wid.borrow_mut().bar = Some((self.tick, b));
    }

    /// Where the headlines were drawn in the last frame and where each leads (a test).
    #[cfg(test)]
    pub(super) fn wid_news_hits(&self) -> Vec<(R, String)> {
        self.wid.borrow().news_hits.clone()
    }

    /// Where the Brief card's button was drawn in the last frame (a test).
    #[cfg(test)]
    pub(super) fn wid_brief_button(&self) -> Option<R> {
        self.wid.borrow().brief_btn
    }

    /// Where the refresh buttons were drawn in the last frame: stocks, news (a test).
    #[cfg(test)]
    pub(super) fn wid_refresh_buttons(&self) -> (Option<R>, Option<R>) {
        let c = self.wid.borrow();
        (c.refresh_btn[0], c.refresh_btn[1])
    }

    /// Where the `+` was drawn in the last frame (a test).
    #[cfg(test)]
    pub(super) fn wid_add_button(&self) -> Option<R> {
        self.wid.borrow().add_btn
    }

    /// The Add symbol prompt, when open: what is typed and the words of the last refusal (a test).
    #[cfg(test)]
    pub(super) fn wid_add_prompt(&self) -> Option<(String, String)> {
        self.wid.borrow().add.clone()
    }

    /// Where the prompt's Settings button was drawn in the last frame (a test).
    #[cfg(test)]
    pub(super) fn wid_add_settings_button(&self) -> Option<R> {
        self.wid.borrow().add_settings_btn
    }

    /// Whether the Add symbol prompt is open: it owns every key, so the home screen's own letter keys (move, group, startup list) stand aside.
    pub(super) fn wid_add_open(&self) -> bool {
        self.wid.borrow().add.is_some()
    }

    /// The headline open in the reader (a test).
    #[cfg(test)]
    pub(super) fn wid_reader(&self) -> Option<NewsRow> {
        self.wid.borrow().reader.clone()
    }

    /// Where the reader's Close button was drawn in the last frame (a test).
    #[cfg(test)]
    pub(super) fn wid_reader_close(&self) -> Option<R> {
        self.wid.borrow().reader_close
    }

    /// While the Add symbol prompt is open it owns the keys and the pointer (Esc only closes it; on the home screen Esc would sign the person out):
    /// letters are typed in capitals (up to 15), Enter adds the symbol through the core, Settings opens Settings, a press outside closes it.
    /// A refusal is said in the card in the core's words and the prompt stays.
    pub(super) fn wid_add_event(&mut self, ev: &Event) -> bool {
        if self.wid.borrow().add.is_none() || self.session.is_none() {
            return false;
        }
        match ev {
            Event::Key(Key::Esc) => self.wid_add_close(),
            Event::Key(Key::Enter) => {
                let typed = self.wid.borrow().add.as_ref().map(|a| a.0.clone()).unwrap_or_default();
                let user = self.session.as_ref().map(|s| s.user.clone()).unwrap_or_default();
                match self.env.services.stock_add_symbol(&user, &typed) {
                    Ok(m) => {
                        self.wid_add_close();
                        self.wid.borrow_mut().bar = None;
                        self.wid.borrow_mut().person = None;
                        self.say_info(m);
                    }
                    Err(e) => {
                        if let Some(a) = self.wid.borrow_mut().add.as_mut() {
                            a.1 = e;
                        }
                    }
                }
            }
            Event::Key(Key::Backspace) => {
                if let Some(a) = self.wid.borrow_mut().add.as_mut() {
                    a.0.pop();
                    a.1.clear();
                }
            }
            Event::Key(Key::Char(c)) if !c.is_whitespace() && !c.is_control() => {
                if let Some(a) = self.wid.borrow_mut().add.as_mut() {
                    if a.0.chars().count() < 15 {
                        a.0.extend(c.to_uppercase());
                    }
                    a.1.clear();
                }
            }
            Event::MouseDown(x, y) => {
                let (card, go) = {
                    let c = self.wid.borrow();
                    (c.add_card, c.add_settings_btn)
                };
                if go.is_some_and(|r| r.contains(*x, *y)) {
                    self.wid_add_close();
                    // straight to Settings, Desktop widgets (the stock list and the key live there)
                    self.jump_to("settings", "tab:widgets");
                } else if !card.is_some_and(|r| r.contains(*x, *y)) {
                    self.wid_add_close();
                }
            }
            _ => {}
        }
        mark_stale!(self);
        matches!(ev, Event::Key(_) | Event::MouseDown(..) | Event::MouseUp(..) | Event::MouseRight(..))
    }

    fn wid_add_close(&mut self) {
        let mut c = self.wid.borrow_mut();
        c.add = None;
        c.add_card = None;
        c.add_settings_btn = None;
    }

    /// Draw the Add symbol prompt over the home screen when it is open.
    pub(super) fn draw_wid_add(&self, g: &mut Gfx, s: f32) {
        if self.session.is_none() || !matches!(self.screen, Screen::Launcher) {
            return;
        }
        let Some((typed, err)) = self.wid.borrow().add.clone() else { return };
        let (w, h) = (g.width() as f32, g.height() as f32);
        let r = add_rect(w, h, s);
        let go = crate::theme::with_raw(|| draw_add(g, r, s, &typed, &err));
        let mut c = self.wid.borrow_mut();
        c.add_card = Some(r);
        c.add_settings_btn = Some(go);
    }

    /// While the reader is open it owns the keys and the pointer: Close, Esc, Enter or a press outside the card shut it; nothing reaches the screen
    /// under it (Esc on the home screen would sign the person out).
    pub(super) fn wid_reader_event(&mut self, ev: &Event) -> bool {
        if self.wid.borrow().reader.is_none() {
            return false;
        }
        let close = match ev {
            Event::Key(Key::Esc | Key::Enter | Key::Char(' ')) => true,
            Event::MouseDown(x, y) => {
                let c = self.wid.borrow().reader_close;
                c.is_none_or(|r| r.contains(*x, *y)) || !self.wid_reader_card().is_some_and(|r| r.contains(*x, *y))
            }
            _ => false,
        };
        if close {
            self.wid.borrow_mut().reader = None;
            self.wid.borrow_mut().reader_close = None;
            mark_stale!(self);
        }
        matches!(ev, Event::Key(_) | Event::MouseDown(..) | Event::MouseUp(..) | Event::MouseRight(..))
    }

    fn wid_reader_card(&self) -> Option<R> {
        let (w, h) = self.size;
        let s = scale_for(w, h);
        Some(reader_rect(w as f32, h as f32, s))
    }

    /// A press on a refresh button asks the core to fetch now (the core says the gates and the ten-second rule in words); a press on a headline opens
    /// its summary in the reader (no page is opened by itself).
    pub(super) fn wid_pointer(&mut self, ev: &Event) -> bool {
        let Event::MouseDown(x, y) = ev else { return false };
        if !matches!(self.screen, Screen::Launcher) || self.session.is_none() {
            return false;
        }
        // the Brief card's button asks the core for a brief now; the core says in words when it cannot
        let btn = self.wid.borrow().brief_btn;
        if btn.is_some_and(|r| r.contains(*x, *y)) {
            let user = self.session.as_ref().map(|s| s.user.clone()).unwrap_or_default();
            match self.env.services.stock_brief_now(&user) {
                Ok(m) => self.say_info(m),
                Err(e) => self.say(e),
            }
            mark_stale!(self);
            return true;
        }
        let plus = self.wid.borrow().add_btn;
        if plus.is_some_and(|r| r.contains(*x, *y)) {
            self.wid.borrow_mut().add = Some((String::new(), String::new()));
            mark_stale!(self);
            return true;
        }
        let which = self.wid.borrow().refresh_btn.iter().position(|r| r.is_some_and(|r| r.contains(*x, *y)));
        if let Some(i) = which {
            let user = self.session.as_ref().map(|s| s.user.clone()).unwrap_or_default();
            match self.env.services.stock_refresh_now(&user, if i == 0 { "stocks" } else { "news" }) {
                Ok(m) => self.say_info(m),
                Err(e) => self.say(e),
            }
            // ask the core again soon: the answer carries the busy state, then the new time
            self.wid.borrow_mut().bar = None;
            mark_stale!(self);
            return true;
        }
        let idx = self.wid.borrow().news_hits.iter().position(|(r, _)| r.contains(*x, *y));
        let Some(i) = idx else { return false };
        let row = self.wid_bar().news.get(i).cloned();
        if let Some(n) = row {
            self.wid.borrow_mut().reader = Some(n);
        }
        mark_stale!(self);
        true
    }

    /// Draw the column (nothing when no card is wanted or fits).
    pub(super) fn draw_widgets(&self, g: &mut Gfx, s: f32) {
        let (w, h) = (g.width(), g.height());
        let cards = self.wid_cards(w, h, s);
        if cards.is_empty() {
            return;
        }
        let d = launcher::dock_scale(s);
        let (top, _) = self.wid_band(h, s);
        let right = w as f32 - look_impl::params_for(&self.look, self.dock_apps().len()).inset_r * d;
        let cw = (COLUMN - 20.0) * d;
        let x = right - cw - 16.0 * d;
        let now = self.clock.local();
        let mut y = top;
        self.wid.borrow_mut().news_hits.clear();
        self.wid.borrow_mut().brief_btn = None;
        self.wid.borrow_mut().refresh_btn = [None, None];
        self.wid.borrow_mut().add_btn = None;
        crate::theme::with_raw(|| {
            for (card, hh) in &cards {
                let r = R::new(x, y, cw, hh * d);
                glass(g, r, s);
                match card {
                    Card::Clock => w_clock(g, r, s, &now),
                    Card::Today => w_today(g, r, s, &now),
                    Card::Calendar => w_calendar(g, r, s, &now),
                    Card::Stocks => {
                        let bar = self.wid_bar();
                        draw_stocks(g, r, s, &bar);
                        let b = draw_refresh(g, r, s, "Refresh stocks", bar.busy);
                        let plus = draw_plus(g, r, s, "Add symbol");
                        let mut c = self.wid.borrow_mut();
                        c.refresh_btn[0] = Some(b);
                        c.add_btn = Some(plus);
                    }
                    Card::Brief => {
                        let b = draw_brief(g, r, s, &self.wid_bar());
                        self.wid.borrow_mut().brief_btn = b;
                    }
                    Card::News => {
                        let bar = self.wid_bar();
                        let hits = draw_news(g, r, s, &bar);
                        let b = draw_refresh(g, r, s, "Refresh news", bar.busy);
                        let mut c = self.wid.borrow_mut();
                        c.news_hits.extend(hits);
                        c.refresh_btn[1] = Some(b);
                    }
                }
                y += hh * d + GAP * d;
            }
        });
    }

    /// The reader over the home screen: the headline in full, its source and age, the summary wrapped whole, the host of its link, and Close.
    pub(super) fn draw_wid_reader(&self, g: &mut Gfx, s: f32) {
        let Some(n) = self.wid.borrow().reader.clone() else { return };
        let (w, h) = (g.width() as f32, g.height() as f32);
        let r = reader_rect(w, h, s);
        let close = crate::theme::with_raw(|| draw_reader(g, r, s, &n));
        self.wid.borrow_mut().reader_close = Some(close);
    }
}

/// Where the reader card sits: centred, up to 560 wide and 440 tall at the base scale, never wider than the screen less a margin.
pub(super) fn reader_rect(w: f32, h: f32, s: f32) -> R {
    let rw = (560.0 * s).min(w - 32.0 * s).max(100.0);
    let rh = (440.0 * s).min(h - 32.0 * s).max(100.0);
    R::new((w - rw) / 2.0, (h - rh) / 2.0, rw, rh)
}

/// Draw the reader and return the Close button. Nothing is cut with an ellipsis: the summary is wrapped over as many lines as it needs (the core
/// keeps it under 600 characters, which the card holds at the base scale); the host is the only part of the link that is shown.
pub(super) fn draw_reader(g: &mut Gfx, r: R, s: f32, n: &NewsRow) -> R {
    let pad = 20.0 * s;
    g.rect(0.0, 0.0, g.width() as f32, g.height() as f32, [0, 0, 0, 120]);
    glass(g, r, s);
    g.rrect(r.x, r.y, r.w, r.h, 22.0 * s, [12, 14, 22, 200]);
    let inner = r.w - pad * 2.0;
    let mut y = r.y + pad;
    for l in g.wrap(17.0 * s, &n.headline, Face::Bold, inner) {
        g.text(r.x + pad, y, 17.0 * s, WHITE, &l, Face::Bold);
        y += 22.0 * s;
    }
    y += 2.0 * s;
    let who = [n.symbol.as_str(), n.source.as_str(), n.age.as_str()].iter().filter(|t| !t.is_empty()).copied().collect::<Vec<_>>().join(" \u{b7} ");
    g.text(r.x + pad, y, 12.0 * s, GREY, &who, Face::Sans);
    y += 22.0 * s;
    let btn_h = 30.0 * s;
    let foot = r.y + r.h - pad;
    let body_bottom = foot - btn_h - 10.0 * s;
    let body = if n.summary.is_empty() { "No summary for this story".to_string() } else { n.summary.clone() };
    for l in g.wrap(14.0 * s, &body, Face::Sans, inner) {
        if y + 18.0 * s > body_bottom {
            break;
        }
        g.text(r.x + pad, y, 14.0 * s, if n.summary.is_empty() { GREY } else { WHITE }, &l, Face::Sans);
        y += 19.0 * s;
    }
    let btn = R::new(r.x + pad, foot - btn_h, 96.0 * s, btn_h);
    g.rrect(btn.x, btn.y, btn.w, btn.h, 8.0 * s, [255, 255, 255, 40]);
    centred(g, btn.x + btn.w / 2.0, btn.y + (btn.h - g.line_height(13.0 * s, Face::Bold)) / 2.0, 13.0 * s, WHITE, "Close", Face::Bold);
    g.hit(btn, Event::MouseDown((btn.x + btn.w / 2.0) as i32, (btn.y + btn.h / 2.0) as i32), "Close");
    if let Some(host) = url_host(&n.url) {
        let t = g.fit(12.0 * s, &host, Face::Sans, inner - btn.w - 12.0 * s);
        let tw = g.text_width(12.0 * s, &t, Face::Sans);
        g.text(r.x + r.w - pad - tw, btn.y + (btn.h - g.line_height(12.0 * s, Face::Sans)) / 2.0, 12.0 * s, GREY, &t, Face::Sans);
    }
    btn
}

/// The small refresh button at the top right of a card: a ring with an arrow head, 26 wide, named for the screen reader. Returns its place.
pub(super) fn draw_refresh(g: &mut Gfx, r: R, s: f32, name: &str, busy: bool) -> R {
    let b = R::new(r.x + r.w - 12.0 * s - 26.0 * s, r.y + 10.0 * s, 26.0 * s, 26.0 * s);
    let (cx, cy) = (b.x + b.w / 2.0, b.y + b.h / 2.0);
    let ink = if busy { GREY } else { WHITE };
    g.rrect(b.x, b.y, b.w, b.h, 8.0 * s, [255, 255, 255, if g.hovered(b) { 56 } else { 28 }]);
    g.ring(cx, cy, 6.5 * s, 1.8 * s, ink);
    // the arrow head at the top right of the ring
    g.line(cx + 6.5 * s, cy - 6.5 * s, cx + 6.5 * s, cy - 1.5 * s, 1.8 * s, ink);
    g.line(cx + 6.5 * s, cy - 6.5 * s, cx + 1.5 * s, cy - 6.5 * s, 1.8 * s, ink);
    g.hit(b, Event::MouseDown((b.x + b.w / 2.0) as i32, (b.y + b.h / 2.0) as i32), name);
    b
}

/// The small `+` of the Stocks card, left of its refresh button: 26 wide, named for the screen reader. Returns its place.
pub(super) fn draw_plus(g: &mut Gfx, r: R, s: f32, name: &str) -> R {
    let b = R::new(r.x + r.w - 12.0 * s - 26.0 * s - 8.0 * s - 26.0 * s, r.y + 10.0 * s, 26.0 * s, 26.0 * s);
    let (cx, cy) = (b.x + b.w / 2.0, b.y + b.h / 2.0);
    g.rrect(b.x, b.y, b.w, b.h, 8.0 * s, [255, 255, 255, if g.hovered(b) { 56 } else { 28 }]);
    g.line(cx - 6.0 * s, cy, cx + 6.0 * s, cy, 1.8 * s, WHITE);
    g.line(cx, cy - 6.0 * s, cx, cy + 6.0 * s, 1.8 * s, WHITE);
    g.hit(b, Event::MouseDown(cx as i32, cy as i32), name);
    b
}

/// Where the Add symbol prompt sits: centred, up to 380 wide and 190 tall at the base scale, never wider than the screen less a margin.
pub(super) fn add_rect(w: f32, h: f32, s: f32) -> R {
    let rw = (380.0 * s).min(w - 32.0 * s).max(100.0);
    let rh = (190.0 * s).min(h - 32.0 * s).max(100.0);
    R::new((w - rw) / 2.0, (h - rh) / 2.0, rw, rh)
}

/// Draw the Add symbol prompt: a title, one field showing what is typed (capitals, a caret), the words of the last refusal, and two buttons: the
/// hint to press Enter, and Settings (the full page with remove and the rest). Returns the Settings button.
pub(super) fn draw_add(g: &mut Gfx, r: R, s: f32, typed: &str, err: &str) -> R {
    let pad = 20.0 * s;
    g.rect(0.0, 0.0, g.width() as f32, g.height() as f32, [0, 0, 0, 120]);
    glass(g, r, s);
    g.rrect(r.x, r.y, r.w, r.h, 22.0 * s, [12, 14, 22, 200]);
    g.text(r.x + pad, r.y + pad, 17.0 * s, WHITE, "Add symbol", Face::Bold);
    let field = R::new(r.x + pad, r.y + pad + 30.0 * s, r.w - pad * 2.0, 34.0 * s);
    g.rrect(field.x, field.y, field.w, field.h, 8.0 * s, [255, 255, 255, 30]);
    let shown = if typed.is_empty() { "Type a symbol, for example PYPL".to_string() } else { format!("{typed}_") };
    g.text(field.x + 10.0 * s, field.y + (field.h - g.line_height(15.0 * s, Face::Sans)) / 2.0, 15.0 * s, if typed.is_empty() { GREY } else { WHITE }, &shown, Face::Sans);
    let msg = if err.is_empty() { "Press Enter to add it to your watch list".to_string() } else { err.to_string() };
    let lines = g.wrap(12.0 * s, &msg, Face::Sans, r.w - pad * 2.0);
    let mut y = field.y + field.h + 8.0 * s;
    for l in lines.iter().take(2) {
        g.text(r.x + pad, y, 12.0 * s, if err.is_empty() { GREY } else { RED }, l, Face::Sans);
        y += 16.0 * s;
    }
    let btn = R::new(r.x + pad, r.y + r.h - pad - 30.0 * s, 150.0 * s, 30.0 * s);
    g.rrect(btn.x, btn.y, btn.w, btn.h, 8.0 * s, [255, 255, 255, 40]);
    centred(g, btn.x + btn.w / 2.0, btn.y + (btn.h - g.line_height(13.0 * s, Face::Bold)) / 2.0, 13.0 * s, WHITE, "Open Settings", Face::Bold);
    g.hit(btn, Event::MouseDown((btn.x + btn.w / 2.0) as i32, (btn.y + btn.h / 2.0) as i32), "Settings");
    btn
}

fn w_of(sh: &Shell) -> u32 {
    sh.size.0
}

/// Glass of a card: a dark rounded rectangle, a faint sheen and a rim (from the original `widget_glass`).
fn glass(g: &mut Gfx, r: R, s: f32) {
    let rad = 22.0 * s;
    g.rrect(r.x, r.y + 3.0 * s, r.w, r.h, rad, [0, 0, 0, 26]);
    g.rrect(r.x, r.y, r.w, r.h, rad, [12, 14, 22, 92]);
    g.rrect(r.x, r.y, r.w, r.h, rad, [255, 255, 255, 14]);
    g.rrect_gradient(r.x, r.y, r.w, r.h * 0.45, rad, &[(0.0, [255, 255, 255, 30]), (1.0, [255, 255, 255, 0])]);
    g.rrect_outline(r.x, r.y, r.w, r.h, rad, 1.0 * s, [255, 255, 255, 64]);
}

fn centred(g: &mut Gfx, cx: f32, y: f32, size: f32, c: [u8; 4], t: &str, face: Face) {
    let tw = g.text_width(size, t, face);
    g.text(cx - tw / 2.0, y, size, c, t, face);
}

fn days_in(year: i64, month: u32) -> u32 {
    match month {
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// The analogue clock: a white face with its numbers, the hands, and a thin orange second hand (the original design).
fn w_clock(g: &mut Gfx, r: R, s: f32, t: &iyakki_clock::Local) {
    let (cx, cy) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
    let rad = r.w.min(r.h) * 0.42;
    g.circle(cx, cy, rad, [250, 250, 252, 255]);
    for i in 0..60 {
        let a = i as f32 / 60.0 * std::f32::consts::TAU;
        let (inner, wd) = if i % 5 == 0 { (rad * 0.90, 1.6 * s) } else { (rad * 0.94, 1.0 * s) };
        g.line(cx + a.sin() * inner, cy - a.cos() * inner, cx + a.sin() * rad * 0.97, cy - a.cos() * rad * 0.97, wd, [70, 70, 78, if i % 5 == 0 { 255 } else { 120 }]);
    }
    let size = rad * 0.2;
    for n in 1..=12 {
        let a = n as f32 / 12.0 * std::f32::consts::TAU;
        let label = n.to_string();
        let tw = g.text_width(size, &label, Face::Bold);
        let lh = g.line_height(size, Face::Bold);
        g.text(cx + a.sin() * rad * 0.7 - tw / 2.0, cy - a.cos() * rad * 0.7 - lh / 2.0, size, [20, 20, 24, 255], &label, Face::Bold);
    }
    let sec = t.second as f32;
    let min = t.minute as f32 + sec / 60.0;
    let hour = (t.hour % 12) as f32 + min / 60.0;
    let hand = |g: &mut Gfx, frac: f32, len: f32, wd: f32, c: [u8; 4]| {
        let a = frac * std::f32::consts::TAU;
        g.line(cx - a.sin() * len * 0.12, cy + a.cos() * len * 0.12, cx + a.sin() * len, cy - a.cos() * len, wd, c);
    };
    hand(g, hour / 12.0, rad * 0.5, 4.2 * s, [18, 18, 22, 255]);
    hand(g, min / 60.0, rad * 0.78, 3.0 * s, [18, 18, 22, 255]);
    hand(g, sec / 60.0, rad * 0.86, 1.3 * s, [255, 149, 0, 255]);
    g.circle(cx, cy, 3.4 * s, [18, 18, 22, 255]);
    g.circle(cx, cy, 1.8 * s, [255, 149, 0, 255]);
}

/// This month: its name, the days of the week and the dates, today in a red disc (the original design).
fn w_calendar(g: &mut Gfx, r: R, s: f32, t: &iyakki_clock::Local) {
    let pad = r.w * 0.08;
    let month = MONTHS[(t.month.clamp(1, 12) - 1) as usize].to_uppercase();
    g.text(r.x + pad, r.y + pad * 0.9, 11.5 * s, RED, &month, Face::Bold);
    let cw = (r.w - pad * 2.0) / 7.0;
    let top = r.y + pad * 0.9 + 22.0 * s;
    let row_h = (r.h - (top - r.y) - pad * 0.7) / 7.0;
    let size = (row_h * 0.6).min(13.0 * s);
    for (i, d) in ["S", "M", "T", "W", "T", "F", "S"].iter().enumerate() {
        centred(g, r.x + pad + cw * (i as f32 + 0.5), top, size, GREY, d, Face::Bold);
    }
    let first = ((t.weekday as i64 - (t.day as i64 - 1)).rem_euclid(7)) as usize;
    for day in 1..=days_in(t.year, t.month) {
        let slot = first + day as usize - 1;
        let (col, row) = (slot % 7, slot / 7 + 1);
        let cx = r.x + pad + cw * (col as f32 + 0.5);
        let y = top + row_h * row as f32;
        let label = day.to_string();
        if day == t.day {
            let lh = g.line_height(size, Face::Bold);
            g.circle(cx, y + lh / 2.0, row_h * 0.5, RED);
            centred(g, cx, y, size, WHITE, &label, Face::Bold);
        } else {
            centred(g, cx, y, size, if col == 0 || col == 6 { GREY } else { WHITE }, &label, Face::Bold);
        }
    }
}

/// Today: the weekday in red, the date large, the month and year (the original design; the zone line is left out of the shorter card).
fn w_today(g: &mut Gfx, r: R, s: f32, t: &iyakki_clock::Local) {
    let pad = r.w * 0.08;
    g.text(r.x + pad, r.y + pad * 0.8, 11.5 * s, RED, &DAYS[(t.weekday % 7) as usize].to_uppercase(), Face::Bold);
    g.text(r.x + pad, r.y + pad * 0.8 + 14.0 * s, r.h * 0.38, WHITE, &t.day.to_string(), Face::Sans);
    let month = format!("{} {}", MONTHS[(t.month.clamp(1, 12) - 1) as usize], t.year);
    let month = g.fit(13.0 * s, &month, Face::Bold, r.w / 2.0 - pad);
    g.text(r.x + r.w / 2.0, r.y + r.h * 0.58, 13.0 * s, WHITE, &month, Face::Bold);
}

/// A price as "1,234.56".
pub(super) fn fmt_price(p: f64) -> String {
    let digits = (p.abs().trunc() as i64).to_string();
    let mut grouped = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    format!("{}{grouped}.{:02}", if p < 0.0 { "-" } else { "" }, ((p.abs().fract() * 100.0).round() as i64).min(99))
}

/// The stock panel: a title, one line that says what is going on (the core's words), then a row per symbol with the price and a green or red
/// percentage pill (the original design). With no key or no yes it says so in words and shows no rows.
/// How many symbol rows a stock panel of height `h` has room for (title, the sentence under it, then rows of 30), at scale `s` with `sub_lines` sentence lines.
/// Pure. (Owner bug 2026-12-04: a sixth symbol was added and never seen: the rows that did not fit were dropped with nothing said.)
pub(super) fn stock_rows_fit(h: f32, s: f32, sub_lines: usize) -> usize {
    let pad = 18.0 * s;
    let top = pad * 0.8 + 24.0 * s + sub_lines as f32 * 16.0 * s + 6.0 * s;
    let room = h - pad * 0.5 - top;
    if room <= 0.0 {
        0
    } else {
        (room / (30.0 * s)).floor() as usize
    }
}

/// Which rows are drawn and how many are left out: when not all fit, the last place says `+N more` instead of a row, so a symbol that is on the list but
/// has no room is counted, never hidden. Pure.
pub(super) fn clip_rows(total: usize, fit: usize) -> (usize, usize) {
    if total <= fit {
        (total, 0)
    } else if fit == 0 {
        (0, total)
    } else {
        (fit - 1, total - (fit - 1))
    }
}

pub(super) fn draw_stocks(g: &mut Gfx, r: R, s: f32, bar: &Bar) {
    let pad = 18.0 * s;
    g.text(r.x + pad, r.y + pad * 0.8, 17.0 * s, WHITE, "Stocks", Face::Bold);
    // the time of the last good fetch sits in the title row, left of the refresh button; a failed fetch is said under the title (the old numbers stay, in grey)
    let failed = bar.state == "error";
    if !failed {
        title_stamp(g, r, s, "Stocks", &stamp_line(&bar.updated_at, false, "", bar.busy), 34.0);
    }
    let sub = if failed { stamp_line("", true, &bar.line, false) } else if bar.state == "live" { "Live from Finnhub".to_string() } else if bar.line.is_empty() { "Getting prices".to_string() } else { bar.line.clone() };
    let lines = g.wrap(12.0 * s, &sub, Face::Sans, r.w - pad * 2.0);
    let mut y = r.y + pad * 0.8 + 24.0 * s;
    for l in lines.iter().take(3) {
        g.text(r.x + pad, y, 12.0 * s, GREY, l, Face::Sans);
        y += 16.0 * s;
    }
    y += 6.0 * s;
    let row_h = 30.0 * s;
    let (shown, more) = clip_rows(bar.rows.len(), stock_rows_fit(r.h, s, lines.len().min(3)));
    for (sym, quote) in bar.rows.iter().take(shown) {
        g.rect(r.x + pad, y + row_h - 1.0, r.w - pad * 2.0, 1.0, [255, 255, 255, 24]);
        let ty = y + (row_h - g.line_height(14.0 * s, Face::Bold)) / 2.0;
        g.text(r.x + pad, ty, 14.0 * s, WHITE, sym, Face::Bold);
        match quote {
            Some((price, _chg, pct)) => {
                let up = *pct >= 0.0;
                let pill_w = 64.0 * s;
                let pill = R::new(r.x + r.w - pad - pill_w, y + 4.0 * s, pill_w, row_h - 8.0 * s);
                g.rrect(pill.x, pill.y, pill.w, pill.h, 7.0 * s, if up { [48, 209, 88, 230] } else { [255, 69, 58, 230] });
                centred(g, pill.x + pill.w / 2.0, pill.y + (pill.h - g.line_height(12.0 * s, Face::Bold)) / 2.0, 12.0 * s, WHITE, &format!("{}{:.2}%", if up { "+" } else { "" }, pct), Face::Bold);
                let p = fmt_price(*price);
                let pw = g.text_width(14.0 * s, &p, Face::Bold);
                g.text(pill.x - 10.0 * s - pw, ty, 14.0 * s, if failed { GREY } else { WHITE }, &p, Face::Bold);
            }
            None => {
                g.text(r.x + r.w - pad - 14.0 * s, ty, 14.0 * s, GREY, "\u{2014}", Face::Sans);
            }
        }
        y += row_h;
    }
    if more > 0 {
        let t = format!("+{more} more on the list");
        g.text(r.x + pad, y + (row_h - g.line_height(12.0 * s, Face::Sans)) / 2.0, 12.0 * s, GREY, &t, Face::Sans);
    }
}

/// The short status in the title row of a card, right-aligned and ending left of the refresh button and `reserve` more (the `+` of the Stocks card);
/// nothing when there is none.
fn title_stamp(g: &mut Gfx, r: R, s: f32, title: &str, text: &str, reserve: f32) {
    if text.is_empty() {
        return;
    }
    let pad = 18.0 * s;
    let left = r.x + pad + g.text_width(17.0 * s, title, Face::Bold) + 8.0 * s;
    let right = r.x + r.w - 12.0 * s - 26.0 * s - 8.0 * s - reserve * s;
    let t = g.fit(11.0 * s, text, Face::Sans, (right - left).max(10.0 * s));
    let tw = g.text_width(11.0 * s, &t, Face::Sans);
    g.text(right - tw, r.y + pad * 0.8 + 4.0 * s, 11.0 * s, GREY, &t, Face::Sans);
}

/// How many headline rows a news card of height `h` has room for (title, one sentence line, then rows of 28). Pure.
pub(super) fn news_rows_fit(h: f32, s: f32) -> usize {
    let pad = 18.0 * s;
    let top = pad * 0.8 + 24.0 * s + 6.0 * s;
    let room = h - pad * 0.5 - top;
    if room <= 0.0 {
        0
    } else {
        (room / (28.0 * s)).floor() as usize
    }
}

/// The news card: a title, then one single-line row per headline `SYMBOL · headline · source · 2h`, as many as fit; with none, one sentence of why
/// (the core's words). Returns where each row was drawn and its address, for taps.
pub(super) fn draw_news(g: &mut Gfx, r: R, s: f32, bar: &Bar) -> Vec<(R, String)> {
    let pad = 18.0 * s;
    g.text(r.x + pad, r.y + pad * 0.8, 17.0 * s, WHITE, "News", Face::Bold);
    if !bar.news_failed {
        title_stamp(g, r, s, "News", &stamp_line(&bar.news_updated_at, false, "", bar.busy), 0.0);
    }
    let mut y = r.y + pad * 0.8 + 24.0 * s + 6.0 * s;
    let mut hits = Vec::new();
    // a failed round: one line says so under the title, and the headlines that stay are the old ones (grey)
    let mut room_h = r.h;
    if bar.news_failed && !bar.news.is_empty() {
        let l = g.fit(11.0 * s, &stamp_line("", true, &bar.news_line, false), Face::Sans, r.w - pad * 2.0);
        g.text(r.x + pad, y - 4.0 * s, 11.0 * s, GREY, &l, Face::Sans);
        y += 16.0 * s;
        room_h -= 16.0 * s;
    }
    if bar.news.is_empty() {
        let say = if bar.news_failed { stamp_line("", true, &bar.news_line, false) } else if bar.news_line.is_empty() { "No recent news for your symbols".to_string() } else { bar.news_line.clone() };
        for l in g.wrap(12.0 * s, &say, Face::Sans, r.w - pad * 2.0).iter().take(3) {
            g.text(r.x + pad, y, 12.0 * s, GREY, l, Face::Sans);
            y += 16.0 * s;
        }
        return hits;
    }
    let row_h = 28.0 * s;
    let fit = news_rows_fit(room_h, s);
    for n in bar.news.iter().take(fit) {
        // only the headline is shortened: the symbol, the source and the age always show
        let (head, tail) = (format!("{} \u{b7} ", n.symbol), format!(" \u{b7} {} \u{b7} {}", n.source, n.age));
        let room = r.w - pad * 2.0 - g.text_width(12.0 * s, &head, Face::Sans) - g.text_width(12.0 * s, &tail, Face::Sans);
        let line = format!("{head}{}{tail}", g.fit(12.0 * s, &n.headline, Face::Sans, room.max(10.0 * s)));
        g.text(r.x + pad, y + (row_h - g.line_height(12.0 * s, Face::Sans)) / 2.0, 12.0 * s, if bar.news_failed { GREY } else { WHITE }, &line, Face::Sans);
        g.rect(r.x + pad, y + row_h - 1.0, r.w - pad * 2.0, 1.0, [255, 255, 255, 24]);
        hits.push((R::new(r.x + pad * 0.5, y, r.w - pad, row_h), n.url.clone()));
        y += row_h;
    }
    hits
}

/// The brief card: a title with the day, one line per symbol (`AAPL · Analysts: Buy · 14 of 20`), the button "Brief now" and the fixed line "Not advice".
/// With no brief yet it says when one is made. Returns the button's place.
pub(super) fn draw_brief(g: &mut Gfx, r: R, s: f32, bar: &Bar) -> Option<R> {
    let pad = 18.0 * s;
    g.text(r.x + pad, r.y + pad * 0.8, 17.0 * s, WHITE, "Brief", Face::Bold);
    if !bar.brief_day.is_empty() {
        let tw = g.text_width(11.0 * s, &bar.brief_day, Face::Sans);
        g.text(r.x + r.w - pad - tw, r.y + pad * 0.8 + 4.0 * s, 11.0 * s, GREY, &bar.brief_day, Face::Sans);
    }
    let mut y = r.y + pad * 0.8 + 24.0 * s;
    let btn_h = 26.0 * s;
    let foot = r.y + r.h - pad * 0.6;
    let lines_bottom = foot - btn_h - 8.0 * s;
    if bar.brief_lines.is_empty() {
        let say = if !bar.brief_line.is_empty() { bar.brief_line.clone() } else if bar.brief_at.is_empty() { "No brief yet".to_string() } else { format!("Made every day from {}", bar.brief_at) };
        for l in g.wrap(12.0 * s, &say, Face::Sans, r.w - pad * 2.0).iter().take(3) {
            g.text(r.x + pad, y, 12.0 * s, GREY, l, Face::Sans);
            y += 16.0 * s;
        }
    } else {
        for l in &bar.brief_lines {
            if y + 16.0 * s > lines_bottom {
                break;
            }
            let l = g.fit(12.0 * s, l, Face::Sans, r.w - pad * 2.0);
            g.text(r.x + pad, y, 12.0 * s, WHITE, &l, Face::Sans);
            y += 18.0 * s;
        }
    }
    // F-SDK-9999m: the mood line of the chat model, one muted line with its label, only when the core serves one
    if !bar.brief_mood.is_empty() {
        let mut my = y + 2.0 * s;
        for l in g.wrap(10.0 * s, &bar.brief_mood, Face::Sans, r.w - pad * 2.0).iter().take(2) {
            if my + 12.0 * s > lines_bottom + 4.0 * s {
                break;
            }
            g.text(r.x + pad, my, 10.0 * s, GREY, l, Face::Sans);
            my += 12.0 * s;
        }
    }
    let by = foot - btn_h;
    let btn = R::new(r.x + pad, by, 96.0 * s, btn_h);
    g.rrect(btn.x, btn.y, btn.w, btn.h, 8.0 * s, [255, 255, 255, 40]);
    centred(g, btn.x + btn.w / 2.0, btn.y + (btn.h - g.line_height(12.0 * s, Face::Bold)) / 2.0, 12.0 * s, WHITE, "Brief now", Face::Bold);
    let tw = g.text_width(11.0 * s, "Not advice", Face::Sans);
    g.text(r.x + r.w - pad - tw, btn.y + (btn.h - g.line_height(11.0 * s, Face::Sans)) / 2.0, 11.0 * s, GREY, "Not advice", Face::Sans);
    Some(btn)
}
