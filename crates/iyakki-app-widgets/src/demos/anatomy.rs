//! The Dialogs page: the Material-style variants (alert, confirm, destructive confirm, list choice, form, full screen, strict, long text, each with its
//! entry and exit transition), every footer preset, every size, the busy, error, long-title, tall-body and form states of a dialog of three regions, a
//! confirmation built by hand from the same parts (header, form row, button row: "do not ask again"), and a grid that shows every footer preset in
//! every theme with every skin so that one screenshot proves them.

use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::cx::{Hover, UiCx};
use iyakki_ui_sdk::effects::{self, State, Transitions, Variant};
use iyakki_ui_sdk::dialogparts::{ButtonRow, Footer, FooterButton, FooterRole, Header, Panel};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::formrows::{FormRow, FormRows, Value};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::look::Chrome;
use iyakki_ui_sdk::modal::{scrim, Dialog, DialogEvent, DialogSize};
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::skin::{self, Class, Skin};
use iyakki_ui_sdk::stylesheet;
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::{Line, Radius, Space, Tokens};
use iyakki_ui_sdk::widgets;

use super::{button_row, is_long, paragraph, Ctx, Demo, BASE, LONG_TEXT};
use crate::model::{EFFECTS, GRID};

const PRESET0: u32 = BASE;
const SIZE0: u32 = BASE + 10;
const OPEN_BUSY: u32 = BASE + 20;
const OPEN_ERROR: u32 = BASE + 21;
const OPEN_LONG: u32 = BASE + 22;
const OPEN_TALL: u32 = BASE + 23;
const OPEN_FORM: u32 = BASE + 24;
const OPEN_ASK: u32 = BASE + 25;
const OPEN_RICH: u32 = BASE + 26;
/// The Material variants (F-SDK-811).
const MAT0: u32 = BASE + 30;
const MATERIAL: [&str; 8] = ["Alert", "Confirm", "Destructive confirm", "List choice", "Form dialog", "Full screen", "Strict (scrim ignored)", "Long text"];
/// The dialog of three regions owns the range from here (its form body sits behind its own numbers).
const DIALOG: u32 = BASE + 100;
/// The hand-built confirmation.
const ASK: u32 = BASE + 400;
const GRID_SCROLL: u32 = BASE + 500;

const PRESETS: [(&str, &str); 6] = [("OK", "ok"), ("Yes / No", "yes_no"), ("Save / Cancel", "save_cancel"), ("Confirm / Cancel", "confirm_cancel"), ("Close", "close"), ("Delete / Keep (danger)", "custom")];
const SIZES: [(&str, DialogSize); 4] = [("Small", DialogSize::Small), ("Medium", DialogSize::Medium), ("Large", DialogSize::Large), ("Sheet", DialogSize::Sheet)];
/// The busy state ends by itself after this many heartbeats (30 a second).
const BUSY_TICKS: u32 = 90;
/// The narrowest a grid cell is, in text sizes, before the grid goes to one column, and the columns of a wide one.
const CELL_EM: f32 = 18.0;
const GRID_COLS: usize = 3;
/// The bars of the sample level display, and the heights they rise to (shares of the display).
const SAMPLE_BARS: usize = 10;
const BAR_SHARES: [f32; SAMPLE_BARS] = [0.3, 0.55, 0.8, 0.5, 0.95, 0.65, 0.4, 0.75, 0.5, 0.25];

fn footer_of(key: &str) -> Footer {
    match key {
        "ok" => Footer::Ok,
        "yes_no" => Footer::YesNo,
        "save_cancel" => Footer::SaveCancel,
        "confirm_cancel" => Footer::ConfirmCancel,
        "close" => Footer::CloseOnly,
        _ => Footer::Custom(vec![FooterButton::new("Delete", "delete", FooterRole::Danger).with_key_hint("Tab"), FooterButton::new("Keep", "keep", FooterRole::Primary)]),
    }
}

/// The confirmation of the docs: a panel, a header, a check row and a button row, put together by hand from the parts the dialog itself uses.
struct Ask {
    rows: FormRows,
    focus: usize,
}

impl Ask {
    fn new() -> Ask {
        let mut rows = FormRows::new(ASK + 8);
        rows.set_rows(vec![FormRow::check("again", "Do not ask again", false)]);
        Ask { rows, focus: 0 }
    }

    fn buttons() -> Vec<FooterButton> {
        Footer::Custom(vec![FooterButton::new("Cancel", "cancel", FooterRole::Secondary), FooterButton::new("Delete", "delete", FooterRole::Danger)]).buttons()
    }

    fn no_more(&self) -> bool {
        matches!(self.rows.value("again"), Some(Value::Bool(true)))
    }

    /// `Some(answer id)` when the person decided.
    fn event(&mut self, ev: &UiEvent) -> Option<&'static str> {
        match ev {
            UiEvent::Action(a) if self.rows.owns(*a) => {
                self.rows.action(*a);
                None
            }
            UiEvent::Action(a) if *a == ASK + 1 => Some("cancel"),
            UiEvent::Action(a) if *a == ASK + 2 => Some("delete"),
            UiEvent::Key(UiKey::Esc) => Some("cancel"),
            UiEvent::Key(UiKey::Enter) => Some(if self.focus == 0 { "cancel" } else { "delete" }),
            UiEvent::Key(UiKey::Tab | UiKey::Left | UiKey::Right) => {
                self.focus = 1 - self.focus;
                None
            }
            UiEvent::Key(UiKey::Char(' ')) => {
                self.rows.key(UiKey::Char(' '));
                None
            }
            _ => None,
        }
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        scrim(c, th, area, ASK);
        let (pad, sm) = (m.gap(Space::Lg), m.gap(Space::Sm));
        let w = m.em(20.0).min(area.w);
        let iw = (w - 2.0 * pad).max(0.0);
        let header = Header::new("Delete the draft?");
        let hl = header.layout(c, m, iw, 2, 0);
        let btns = Self::buttons();
        let row = ButtonRow::layout(c, m, iw, &btns);
        let ss = m.size(TypeRole::Body);
        let lines = iyakki_ui_sdk::chatview::wrap(c, ss, TextStyle::Regular, "It goes to the bin and can be brought back for thirty days.", iw);
        let body_h = lines.len() as f32 * m.leading(ss);
        let check_h = m.control_h();
        let h = hl.h + sm + body_h + sm + check_h + sm + row.h;
        let panel = Panel::centered(m, area, w, h);
        panel.paint(c, th, m);
        let (x, mut y) = (panel.inner.x, panel.inner.y);
        header.draw(c, th, m, x, y, panel.inner.w, &hl, ASK, ASK);
        y += hl.h + sm;
        for l in &lines {
            c.text(x, y, ss, th.muted, l, TextStyle::Regular);
            y += m.leading(ss);
        }
        y += sm;
        self.rows.draw(c, th, m, Rect::new(x, y, panel.inner.w, check_h));
        y += check_h + sm;
        row.draw(c, th, m, x, y, &btns, ASK + 1, Some(self.focus), false);
    }
}

pub(super) struct AnatomyDemo {
    grid: bool,
    /// The effects sheet: the same controls in three skins, hover eased by the host's time.
    effects: bool,
    fx: Transitions,
    long: bool,
    open: Option<(Dialog, String)>,
    /// A dialog that was answered and is still fading out.
    leaving: Option<Dialog>,
    busy_left: u32,
    ask: Option<Ask>,
    result: String,
    scroll: ScrollArea,
}

impl AnatomyDemo {
    pub(super) fn new(state: &str) -> AnatomyDemo {
        AnatomyDemo { grid: state == GRID, effects: state == EFFECTS, fx: Transitions::new(), long: is_long(state), open: None, leaving: None, busy_left: 0, ask: None, result: "Nothing opened yet.".into(), scroll: ScrollArea::new(GRID_SCROLL) }
    }

    fn title(&self, s: &str) -> String {
        if self.long {
            format!("{s}: {LONG_TEXT}")
        } else {
            s.to_string()
        }
    }

    fn open_preset(&mut self, key: &str, size: DialogSize) {
        let d = Dialog::with_footer(DIALOG, &self.title("Dialog"), footer_of(key)).subtitle("Three regions: header, body, footer").icon("info").closable().size(size).text("The body holds the message. Esc answers like the cancel button; Enter presses the one the keyboard is on.");
        self.open = Some((d, format!("{key}/{size:?}")));
    }

    fn open_state(&mut self, a: u32) {
        let tall: Vec<String> = (1..=40).map(|i| format!("Line {i} of a body that is taller than the room")).collect();
        let refs: Vec<&str> = tall.iter().map(String::as_str).collect();
        let (d, what) = match a {
            OPEN_BUSY => {
                let mut d = Dialog::with_footer(DIALOG, "Saving", Footer::SaveCancel).closable().text("Writing the file to the other computer.");
                d.set_busy(Some("Writing 3 of 9 files"));
                self.busy_left = BUSY_TICKS;
                (d, "busy")
            }
            OPEN_ERROR => {
                let mut d = Dialog::with_footer(DIALOG, "Save the profile", Footer::SaveCancel).text("Keep the changes?");
                d.set_error(Some("The server refused the profile: try another name."));
                (d, "error")
            }
            OPEN_LONG => (Dialog::with_footer(DIALOG, &format!("{LONG_TEXT} {LONG_TEXT}"), Footer::ConfirmCancel).subtitle(LONG_TEXT).icon("info").closable().text("The title wraps to two lines and is cut; its full text is the name of its region."), "long title"),
            OPEN_TALL => (Dialog::with_footer(DIALOG, "A tall body", Footer::YesNo).closable().list(&refs), "tall body"),
            OPEN_RICH => (Dialog::with_footer(DIALOG, "Help", Footer::Ok).closable().rich("Read [the guide](https://example.org/guide) first.\n\nThe dialog keeps a pressed link for the app and opens nothing itself."), "rich body"),
            _ => (Dialog::with_footer(DIALOG, "Add a person", Footer::SaveCancel).form(ModalForm::new(0, "x").text("Name", "", "How people see them").required().number("Age", "30", Some(0.0), Some(120.0), "0 to 120").choice("Role", &["Admin", "Member", "Guest"], 1, "Use the arrows")), "form"),
        };
        self.open = Some((d, what.into()));
    }

    fn open_material(&mut self, a: u32, cx: &Ctx) {
        let long = format!("{LONG_TEXT} {LONG_TEXT} {LONG_TEXT} {LONG_TEXT} {LONG_TEXT}");
        let (d, what) = match (a - MAT0) as usize {
            0 => (Dialog::alert(DIALOG, "bell", &self.title("Disk is almost full"), "Free some space before you save again."), "alert"),
            1 => (Dialog::ask(DIALOG, &self.title("Discard the draft?"), "Your changes will be lost.", "Discard", false), "confirm"),
            2 => (Dialog::ask(DIALOG, &self.title("Delete the backup?"), "The backup and its index go away. This cannot be undone.", "Delete", true), "destructive confirm"),
            3 => (Dialog::choose(DIALOG, &self.title("Sound card"), &["Built-in speakers", "USB headset", "HDMI display", "Bluetooth speaker"]), "list choice"),
            4 => (Dialog::with_footer(DIALOG, "Rename the folder", Footer::SaveCancel).form(ModalForm::new(0, "x").text("Name", "Documents", "How it is shown").required()).modal_strict(), "form dialog"),
            5 => (Dialog::with_footer(DIALOG, "Edit the entry", Footer::SaveCancel).full_screen().subtitle("Fills a narrow pane; a panel on a wide one").text(&long), "full screen"),
            6 => (Dialog::ask(DIALOG, "Answer needed", "A tap on the scrim is ignored here; use a button or Esc.", "Continue", false).modal_strict(), "strict"),
            _ => (Dialog::ask(DIALOG, "A long supporting text", &long, "Got it", false), "long text"),
        };
        // the clock starts the entry transition; the first tick below is this event's time
        d.tick(cx.now_ms);
        self.open = Some((d, what.into()));
    }

    fn finish(&mut self, id: &str, cx: &mut Ctx) {
        let what = self.open.as_ref().map(|(_, w)| w.clone()).unwrap_or_default();
        self.result = format!("{what}: answered {id:?}.");
        cx.say(self.result.clone());
        if let Some((d, _)) = self.open.take() {
            d.dismiss(cx.now_ms);
            self.leaving = Some(d);
        }
    }
}

impl Demo for AnatomyDemo {
    fn event(&mut self, ev: &UiEvent, cx: &mut Ctx) -> bool {
        if let Some(ask) = &mut self.ask {
            if let Some(id) = ask.event(ev) {
                self.result = format!("hand-built confirmation: {id}{}", if ask.no_more() { ", do not ask again was ticked" } else { "" });
                cx.say(self.result.clone());
                self.ask = None;
            }
            return true;
        }
        if let Some((d, _)) = &mut self.open {
            let r = match ev {
                UiEvent::Action(a) => d.action(*a),
                UiEvent::Key(k) => d.key(*k),
                UiEvent::KeyMod(k, m) => d.key_mod(*k, m.shift),
                UiEvent::Text(t) => {
                    d.text_in(t);
                    DialogEvent::None
                }
                UiEvent::Wheel(n) => {
                    d.wheel(*n);
                    DialogEvent::None
                }
                UiEvent::Pointer(p) => {
                    d.pointer(p);
                    DialogEvent::None
                }
                UiEvent::Gesture(g) => {
                    d.gesture(g);
                    DialogEvent::None
                }
                _ => DialogEvent::None,
            };
            if let Some(l) = d.take_link() {
                // the app asks the core through its port (F-SDK-3904); a host without one says the old line
                cx.link = Some(l);
            }
            match r {
                DialogEvent::Answer(id) => self.finish(&id, cx),
                DialogEvent::Cancel | DialogEvent::Button(_) => self.finish("cancel", cx),
                DialogEvent::None => {}
            }
            return true;
        }
        if self.grid || self.effects {
            return self.scroll.event(ev);
        }
        match ev {
            UiEvent::Action(a) if (PRESET0..PRESET0 + PRESETS.len() as u32).contains(a) => self.open_preset(PRESETS[(*a - PRESET0) as usize].1, DialogSize::Medium),
            UiEvent::Action(a) if (SIZE0..SIZE0 + SIZES.len() as u32).contains(a) => self.open_preset("save_cancel", SIZES[(*a - SIZE0) as usize].1),
            UiEvent::Action(a @ (OPEN_BUSY | OPEN_ERROR | OPEN_LONG | OPEN_TALL | OPEN_FORM | OPEN_RICH)) => self.open_state(*a),
            UiEvent::Action(OPEN_ASK) => self.ask = Some(Ask::new()),
            UiEvent::Action(a) if (MAT0..MAT0 + MATERIAL.len() as u32).contains(a) => self.open_material(*a, cx),
            _ => return false,
        }
        true
    }

    fn tick(&mut self, cx: &mut Ctx) {
        for d in self.open.iter().map(|(d, _)| d).chain(self.leaving.iter()) {
            d.tick(cx.now_ms);
        }
        if self.busy_left > 0 {
            self.busy_left -= 1;
            if self.busy_left == 0 {
                if let Some((d, _)) = &mut self.open {
                    d.set_busy(None);
                }
            }
        }
    }

    fn draw(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect, _h: Hover, cx: &UiCx) {
        widgets::panel(c, th, m, area);
        let inner = area.inset(m.gap(Space::Md));
        if self.effects {
            self.draw_effects(c, m, inner, cx);
        } else if self.grid {
            self.draw_grid(c, m, inner, cx);
        } else {
            let mut y = inner.y;
            let presets: Vec<(&str, u32)> = PRESETS.iter().enumerate().map(|(i, (l, _))| (*l, PRESET0 + i as u32)).collect();
            let sizes: Vec<(&str, u32)> = SIZES.iter().enumerate().map(|(i, (l, _))| (*l, SIZE0 + i as u32)).collect();
            let material: Vec<(&str, u32)> = MATERIAL.iter().enumerate().map(|(i, l)| (*l, MAT0 + i as u32)).collect();
            let states = [("Busy", OPEN_BUSY), ("Error line", OPEN_ERROR), ("Long title", OPEN_LONG), ("Tall body", OPEN_TALL), ("Form body", OPEN_FORM), ("Rich body with a link", OPEN_RICH), ("By hand: do not ask again", OPEN_ASK)];
            for set in [&material[..], &presets[..], &sizes[..], &states[..]] {
                let used = button_row(c, th, m, Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(0.0)), set);
                y += used + m.gap(Space::Sm);
            }
            paragraph(c, th, m, Rect::new(inner.x, y, inner.w, (inner.bottom() - y).max(0.0)), &self.result, TypeRole::Body, true);
        }
        if self.leaving.as_ref().is_some_and(|d| d.is_closed(m)) {
            self.leaving = None;
        }
        if let Some(d) = &self.leaving {
            d.draw(c, th, m, area);
        }
        if let Some((d, _)) = &self.open {
            d.draw(c, th, m, area);
        }
        if let Some(a) = &mut self.ask {
            a.draw(c, th, m, area);
        }
    }

    fn uses_esc(&self) -> bool {
        self.open.is_some() || self.ask.is_some()
    }

    fn wants_hover(&self) -> bool {
        self.effects
    }

    fn wants_keyboard(&self) -> bool {
        self.open.as_ref().is_some_and(|(d, _)| d.form_ref().is_some())
    }

    fn note(&self) -> String {
        self.result.clone()
    }
}

impl AnatomyDemo {
    /// Every footer preset in every theme with every skin: rows are the themes (Dark, Light, High contrast and a custom one read from data), columns are
    /// the skins; each cell is a small panel with the six footers, drawn with that cell's own colours and chrome.
    fn draw_grid(&mut self, c: &mut dyn Canvas, m: &Metrics, area: Rect, cx: &UiCx) {
        let mut themes: Vec<(String, Theme)> = skin::builtin_themes().into_iter().map(|(_, n, t)| (n.to_string(), t)).collect();
        if let Ok(t) = skin::parse_theme(skin::SAMPLE_THEME) {
            themes.push(("Dusk (custom)".into(), t));
        }
        let cols = if area.w >= GRID_COLS as f32 * m.em(CELL_EM) { GRID_COLS } else { 1 };
        let (gap, pad) = (m.gap(Space::Sm), m.gap(Space::Md));
        let base_look = cx.look().clone();
        let (scale, touch, ty) = (m.text_scale, m.touch, m.type_style);
        let th_here = *cx.colors();
        self.scroll.draw(c, &th_here, m, area, &mut |cc, view| {
            let cell_w = ((view.w - gap * (cols as f32 - 1.0)) / cols as f32).max(0.0);
            let mut y = 0.0;
            let mut row_h = 0.0f32;
            let mut n = 0;
            for (tn, t) in &themes {
                for ch in Chrome::ALL {
                    let look = skin::compose(&base_look, t, *ch);
                    let mc = Metrics::new(cell_w, view.h, 1.0, scale, touch).with_tokens(Tokens::of(&look)).with_type(ty).with_skin(Skin::of(&look));
                    let th = look.theme;
                    let col = n % cols;
                    let x = col as f32 * (cell_w + gap);
                    let (cs, sm) = (mc.size(TypeRole::Caption), mc.gap(Space::Sm));
                    let iw = (cell_w - 2.0 * pad).max(0.0);
                    // the height of the cell: its caption, then a label and a row of buttons for each preset
                    let rows: Vec<(String, Vec<FooterButton>, ButtonRow)> = PRESETS
                        .iter()
                        .map(|(label, key)| {
                            let b = footer_of(key).buttons();
                            let r = ButtonRow::layout(cc, &mc, iw, &b);
                            (label.to_string(), b, r)
                        })
                        .collect();
                    let h = pad + mc.leading(cs) + sm + rows.iter().map(|(_, _, r)| mc.leading(cs) + r.h + sm).sum::<f32>() + pad;
                    let cell = Rect::new(x, y, cell_w, h);
                    cc.gradient(cell, th.bg_top, th.bg_bottom);
                    let panel = Rect::new(cell.x + sm, cell.y + sm, (cell.w - 2.0 * sm).max(0.0), (cell.h - 2.0 * sm).max(0.0));
                    widgets::surface_class(cc, &th, &mc, panel, th.panel, Radius::Lg, true, Class::Dialog);
                    let name = format!("{tn} theme, {} skin", ch.key());
                    let cap = fit(cc, cs, &format!("{tn} · {}", ch.key()), TextStyle::Bold, iw);
                    cc.text(panel.x + pad, panel.y + pad, cs, th.text, &cap, TextStyle::Bold);
                    cc.hit(Rect::new(panel.x, panel.y, panel.w, mc.leading(cs) + pad), Hit::new(0, name, Role::Text).with_value(PRESETS.iter().map(|(l, _)| *l).collect::<Vec<_>>().join(", ")));
                    let mut ry = panel.y + pad + mc.leading(cs) + sm;
                    for (label, b, r) in &rows {
                        let word = fit(cc, cs, label, TextStyle::Regular, iw);
                        cc.text(panel.x + pad, ry, cs, th.muted, &word, TextStyle::Regular);
                        ry += mc.leading(cs);
                        r.draw_picture(cc, &th, &mc, panel.x + pad, ry, b);
                        ry += r.h + sm;
                    }
                    row_h = row_h.max(h);
                    n += 1;
                    if col + 1 == cols {
                        y += row_h + gap;
                        row_h = 0.0;
                    }
                }
            }
            if row_h > 0.0 {
                y += row_h + gap;
            }
            y
        });
    }
}

impl AnatomyDemo {
    /// The effects sheet: the same controls (a main button, a button, a card, a selected row, a tab and a level display) in the classic skin, the
    /// futuristic skin and the skin read from the CSS-like text of [`stylesheet::SAMPLE_SHEET`] (with its own theme). A pointer over a control
    /// eases its hover look in over the host's time; with reduced motion, in High contrast and in the classic skin nothing eases or lights.
    fn draw_effects(&mut self, c: &mut dyn Canvas, m: &Metrics, area: Rect, cx: &UiCx) {
        let th_here = *cx.colors();
        let sheet = stylesheet::parse(stylesheet::SAMPLE_SHEET);
        let (sheet_theme, sheet_skin, sheet_note) = match &sheet {
            Ok(s) => (s.theme.unwrap_or(th_here), s.skin, "The third column is read from this text (theme and skin):".to_string()),
            Err(e) => (th_here, Skin::classic(), format!("The sample text was refused: {}", e.first().map_or(String::new(), |x| x.to_string()))),
        };
        let cols: Vec<(&str, Theme, Skin)> = vec![("classic", th_here, Skin::classic()), ("futuristic", th_here, Skin::futuristic()), ("from text", sheet_theme, sheet_skin)];
        let wide = area.w >= GRID_COLS as f32 * m.em(CELL_EM);
        let shown: Vec<usize> = if wide { (0..cols.len()).collect() } else { vec![1] };
        let gap = m.gap(Space::Sm);
        let cell_w = ((area.w - gap * (shown.len() as f32 - 1.0)) / shown.len() as f32).max(0.0);
        let base_look = cx.look().clone();
        let (scale, touch, ty) = (m.text_scale, m.touch, m.type_style);
        let mut used = 0.0f32;
        let (now, hover_at) = (cx.now_ms, cx.hover.at);
        let fx = &mut self.fx;
        c.clipped(area, &mut |cc| {
            for (n, &i) in shown.iter().enumerate() {
                let (name, th, sk) = &cols[i];
                let look = skin::compose(&base_look, th, sk.chrome);
                let mc = Metrics::new(cell_w, area.h, 1.0, scale, touch).with_tokens(Tokens::of(&look)).with_type(ty).with_skin(*sk);
                let th = look.theme;
                let x = area.x + n as f32 * (cell_w + gap);
                let dur = effects::motion_ms(&mc, &th);
                let cap = mc.size(TypeRole::Caption);
                let mut y = area.y;
                let title = fit(cc, cap, &format!("{name} skin"), TextStyle::Bold, cell_w);
                cc.text(x, y, cap, th_here.muted, &title, TextStyle::Bold);
                y += mc.leading(cap) + gap;
                let pad = mc.gap(Space::Md);
                let hh = mc.min_target();
                let hot = |r: Rect| hover_at.is_some_and(|(px, py)| r.contains(px, py));
                // (label, class, variant, state at rest, plain fill, height, hover look wanted)
                let rows: [(&str, Class, Variant, State, [u8; 4], f32, bool); 5] = [
                    ("Main button", Class::Button, Variant::Primary, State::Rest, th.accent, hh, true),
                    ("Button", Class::Button, Variant::Any, State::Rest, th.button, hh, true),
                    ("Card", Class::Card, Variant::Any, State::Rest, th.card, hh * 1.5, true),
                    ("Selected row", Class::Row, Variant::Any, State::Selected, th.card_sel, hh, false),
                    ("Selected tab", Class::Tab, Variant::Any, State::Selected, th.card_sel, hh, false),
                ];
                for (k, (label, class, variant, rest_state, plain, h, hoverable)) in rows.iter().enumerate() {
                    let r = Rect::new(x, y, cell_w, *h);
                    let key = (i * 16 + k) as u32;
                    let level = if *hoverable { fx.level(key, hot(r), now, dur) } else { 0.0 };
                    let rest = effects::visual(&mc, &th, *class, *variant, *rest_state, *plain, mc.skin.glow_of(*class));
                    let hov = effects::visual(&mc, &th, *class, *variant, State::Hover, *plain, mc.skin.glow_of(*class));
                    let v = effects::Visual::mix(&rest, &hov, level);
                    let rd = effects::paint(cc, &mc, &v, th.accent, r, mc.tokens.radius_for(Radius::Md, r.h), *plain);
                    cc.outline(r, rd, mc.line(Line::Hair), th.border);
                    let ink = if *variant == Variant::Primary { iyakki_ui_sdk::skins::label_on(&th, *plain) } else { th.text };
                    let size = mc.size(TypeRole::Label);
                    let t = fit(cc, size, label, TextStyle::Bold, (r.w - 2.0 * pad).max(0.0));
                    cc.text(r.x + pad, r.y + ((r.h - size) / 2.0).max(0.0), size, ink, &t, TextStyle::Bold);
                    cc.hit(r, Hit::new(0, format!("{name} skin, {label}"), Role::Button).with_value(format!("effects {:.0}%", level * 100.0)));
                    y += r.h + gap;
                }
                // the level display: the accent pair of the skin from end to end, each bar with the skin's own shade and glow
                let (lo, hi) = effects::accent_pair(&mc, &th);
                let bars = Rect::new(x, y, cell_w, (area.bottom() - y).clamp(0.0, mc.min_target() * 2.0));
                let slot = bars.w / SAMPLE_BARS as f32;
                for (b, share) in BAR_SHARES.iter().enumerate() {
                    let bw = (slot - mc.line(Line::Thick)).max(1.0);
                    let bh = bars.h * share;
                    let t = b as f32 / (SAMPLE_BARS - 1) as f32;
                    let col = [0, 1, 2, 3].map(|ch| (f32::from(lo[ch]) + (f32::from(hi[ch]) - f32::from(lo[ch])) * t) as u8);
                    effects::bar(cc, &mc, &th, Rect::new(bars.x + b as f32 * slot, bars.bottom() - bh, bw, bh), mc.line(Line::Normal), col);
                }
                cc.hit(bars, Hit::new(0, format!("{name} skin, level display"), Role::Text));
                used = used.max(y + bars.h - area.y);
            }
        });
        let ty_y = area.y + used + gap;
        if ty_y < area.bottom() {
            let text = format!("{sheet_note}\n{}", stylesheet::SAMPLE_SHEET);
            paragraph(c, &th_here, m, Rect::new(area.x, ty_y, area.w, (area.bottom() - ty_y).max(0.0)), &text, TypeRole::Caption, true);
        }
    }
}
