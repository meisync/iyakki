//! Settings, Desktop widgets (Q-HARI-WIDGETS; the widgets are based on 1fbd65979 of the original widgets). Everyone's own choice, OFF by default.
//!
//! * The widget board (clock, calendar, today on the home screen): a switch. Nothing leaves the computer.
//! * The stock bar: a switch, a watch list, the person's own Finnhub key (typed here once into a masked field, kept in THEIR vault, never shown or
//!   audited) and a consent card. The symbols of the watch list leave the computer to finnhub.io, so the bar cannot be switched on before the
//!   person has said yes here; no chat tool gives the yes or types the key. Everything goes through [`WidgetsPort`].

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::cards::Tone;
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};

use crate::draw::Tone as CardTone;
use crate::listcards::{self, ItemCard, Slot};
use crate::kit::{Btn, Ev, Kit, Section, Spec, A_MODAL};
use crate::ports::{KeyState, Secret, WidgetsPort, MAX_WATCH};
use crate::{AREA, GROUP};

const NO: &str = "No: nothing goes to Finnhub";
const YES: &str = "Yes: send my watch list's symbols to Finnhub";

enum Modal {
    None,
    Key(ModalForm),
    Consent(ModalForm),
    Symbols(ModalForm),
}

pub struct WidgetsPanel {
    port: Box<dyn WidgetsPort>,
    kit: Kit,
    modal: Modal,
    menu: bool,
    shown: bool,
}

impl WidgetsPanel {
    pub fn new(port: Box<dyn WidgetsPort>) -> WidgetsPanel {
        let mut p = WidgetsPanel { port, kit: Kit::new(), modal: Modal::None, menu: false, shown: false };
        p.sync();
        p
    }

    pub fn kit(&self) -> &Kit {
        &self.kit
    }

    fn sync(&mut self) {
        let s = self.port.state();
        self.kit.set(vec![Section::new("Widget board", vec![Spec::switch("widgets", "Show the widget board on the home screen", "Clock, calendar and today. Nothing leaves this computer.", s.widgets)])]);
        self.kit.set_buttons(Vec::new());
        self.kit.lead = Vec::new();
    }

    /// The stock bar as a card: its state in words, the switch, the main button by state and the menu (the ids are the page's buttons).
    fn stock_card(&self) -> ItemCard {
        let s = self.port.state();
        let (state, tone) = match (s.stock_bar, s.consent.is_some(), &s.key) {
            (true, _, _) => ("On. The symbols of your watch list go to finnhub.io.".to_string(), CardTone::Good),
            (false, false, _) => ("Off. Needs your yes before anything is sent.".to_string(), CardTone::Warn),
            (false, true, KeyState::Missing) => ("Off. Needs your Finnhub key.".to_string(), CardTone::Warn),
            (false, true, KeyState::Locked) => ("Off. Your vault is locked: unlock it to use the key.".to_string(), CardTone::Warn),
            (false, true, KeyState::Stored) => ("Off. Ready: switch it on.".to_string(), CardTone::Text),
        };
        let mut details = vec!["Quotes of your watch list from Finnhub. Off by default: the symbols go to finnhub.io (outside this computer) only after your yes.".to_string()];
        details.push(format!("Your yes: {}.", s.consent.as_deref().map_or("not given".to_string(), |d| format!("given on {d}"))));
        details.push(format!("Finnhub key: {}.", match s.key {
            KeyState::Stored => "stored in your vault".to_string(),
            KeyState::Missing => words::NEEDS_KEY.to_string(),
            KeyState::Locked => "your vault is locked: unlock it to add or use the key".to_string(),
        }));
        details.push(format!("Watch list ({} of {MAX_WATCH}): {}.", s.symbols.len(), s.symbols.join(", ")));
        let main = if s.consent.is_none() { "Consent card" } else if s.key == KeyState::Missing { "Finnhub key" } else { "Watch list" };
        ItemCard { name: "Stock bar".into(), badges: vec!["Finnhub".into()], state, tone, menu: self.stock_menu().into_iter().map(|(l, id, d)| (l.to_string(), id, d)).collect(), details, main: Some(main.into()), switch: Some(s.stock_bar) }
    }

    fn stock_menu(&self) -> Vec<(&'static str, &'static str, bool)> {
        let s = self.port.state();
        let main = self.main_id();
        let mut m = Vec::new();
        if s.consent.is_some() {
            m.push(("Take my yes back", "consent", false));
        }
        if s.key == KeyState::Stored {
            m.push(("Remove my key", "forget", true));
        } else if main != "key" {
            m.push(("Finnhub key", "key", false));
        }
        if main != "symbols" {
            m.push(("Watch list", "symbols", false));
        }
        m
    }

    fn main_id(&self) -> &'static str {
        let s = self.port.state();
        if s.consent.is_none() {
            "consent"
        } else if s.key == KeyState::Missing {
            "key"
        } else {
            "symbols"
        }
    }

    fn changed(&mut self, what: &str, r: Result<String, String>) {
        match r {
            Ok(m) => {
                self.port.audit("settings.desktop_widgets", what);
                self.kit.say(m, true);
            }
            Err(e) => self.kit.say(e, false),
        }
    }

    fn change(&mut self, key: &str, v: i64) {
        match key {
            "widgets" => {
                let r = self.port.set_widgets(v != 0);
                self.changed(if v != 0 { "board on" } else { "board off" }, r);
            }
            "stock" => {
                let r = self.port.set_stock_bar(v != 0);
                self.changed(if v != 0 { "stock bar on" } else { "stock bar off" }, r);
            }
            _ => {}
        }
    }

    fn button(&mut self, id: &str) {
        let s = self.port.state();
        match id {
            "consent" => {
                if s.consent.is_some() {
                    match self.port.revoke_consent() {
                        Ok(()) => {
                            self.port.audit("settings.desktop_widgets", "consent taken back");
                            self.kit.say("Your yes is taken back. The stock bar is off and nothing goes to Finnhub.", true);
                        }
                        Err(e) => self.kit.say(e, false),
                    }
                } else {
                    self.modal = Modal::Consent(ModalForm::new(A_MODAL, "Send my watch list to Finnhub?").with_note(&s.card).choice("Your answer", &[NO, YES], 0, ""));
                }
            }
            "key" => {
                self.modal = Modal::Key(ModalForm::new(A_MODAL, "Your Finnhub key").with_note("Get a free key at finnhub.io (Finnhub's terms apply: its plans are for personal use). It is kept in your own vault, never in a file, and never shown again.").secret("API key", "paste the whole key"));
            }
            "forget" => {
                let r = self.port.forget_key();
                self.changed("key removed", r);
            }
            "symbols" => {
                self.modal = Modal::Symbols(ModalForm::new(A_MODAL, "Watch list").with_note(&format!("Up to {MAX_WATCH} symbols, separated by commas.")).text("Symbols", &s.symbols.join(", "), "for example AAPL, MSFT").required());
            }
            _ => {}
        }
    }

    fn modal_event(&mut self, ev: &UiEvent) -> bool {
        let m = std::mem::replace(&mut self.modal, Modal::None);
        let (mut f, kind) = match m {
            Modal::None => return false,
            Modal::Key(f) => (f, 0),
            Modal::Consent(f) => (f, 1),
            Modal::Symbols(f) => (f, 2),
        };
        let r = match ev {
            UiEvent::Action(a) if f.owns(*a) => f.action(*a),
            UiEvent::Key(k) => f.key(*k),
            UiEvent::Text(t) => f.text_in(t),
            UiEvent::Wheel(n) => {
                f.wheel(*n);
                FormEvent::None
            }
            _ => FormEvent::None,
        };
        match r {
            FormEvent::Submit => {
                let done: Result<String, String> = match kind {
                    0 => {
                        let key = Secret::new(f.raw(0).trim());
                        let r = self.port.set_key(&key);
                        if r.is_ok() {
                            self.port.audit("settings.desktop_widgets", "key stored");
                        }
                        r
                    }
                    1 => {
                        if f.choice_of(0) == 1 {
                            self.port.give_consent().map(|_| {
                                self.port.audit("settings.desktop_widgets", "consent given for the watch list");
                                "Your yes is kept. Now you can switch the stock bar on. Choose Take my yes back to undo it.".to_string()
                            })
                        } else {
                            Ok("Understood: nothing goes to Finnhub.".into())
                        }
                    }
                    _ => {
                        let typed: Vec<String> = f.value(0).split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                        let r = self.port.set_symbols(&typed);
                        if r.is_ok() {
                            self.port.audit("settings.desktop_widgets", "watch list changed");
                        }
                        r
                    }
                };
                match done {
                    Ok(m) => self.kit.say(m, true),
                    Err(e) => {
                        f.set_error(Some(&e));
                        self.kit.say(e, false);
                        self.modal = match kind {
                            0 => Modal::Key(f),
                            1 => Modal::Consent(f),
                            _ => Modal::Symbols(f),
                        };
                    }
                }
            }
            FormEvent::Cancel => {}
            _ => {
                self.modal = match kind {
                    0 => Modal::Key(f),
                    1 => Modal::Consent(f),
                    _ => Modal::Symbols(f),
                }
            }
        }
        true
    }

    /// The chat tools of the page. The yes and the key have none: the person gives both on this page.
    pub fn specs() -> Vec<ToolSpec> {
        let empty = "{\"type\":\"object\",\"properties\":{}}";
        vec![
            ToolSpec::new("desktop_widgets_status", "Say whether the widget board and the stock bar are on, the watch list, whether the person said yes and whether a Finnhub key is stored. Never shows the key.", empty, false),
            ToolSpec::new("desktop_widgets_set", "Turn the widget board or the stock bar on or off, or change the watch list. The person approves first; the yes to Finnhub and the key are the person's own, given on the page.", "{\"type\":\"object\",\"properties\":{\"widgets\":{\"type\":\"boolean\"},\"stock_bar\":{\"type\":\"boolean\"},\"symbols\":{\"type\":\"array\",\"items\":{\"type\":\"string\"}}}}", true),
        ]
    }
}

/// The words the owner asked for, kept in one place for the page and the bar.
mod words {
    pub const NEEDS_KEY: &str = "Add your Finnhub key in Settings to see quotes";
}

impl SettingsPanel for WidgetsPanel {
    fn id(&self) -> &'static str {
        "widgets"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["desktopwidgets", "stocks", "stockbar"]
    }
    fn title(&self) -> String {
        "Desktop widgets".into()
    }
    fn area(&self) -> &'static str {
        AREA
    }
    fn group(&self) -> &'static str {
        GROUP
    }
    fn keywords(&self) -> &'static str {
        "desktop widgets widget board clock calendar today stock bar stocks quotes finnhub watch list key consent yes home screen optional off by default"
    }
    fn gate(&self) -> Gate {
        Gate::EVERYONE
    }
    fn port(&self) -> &'static str {
        "WidgetsPort"
    }
    fn summary(&self) -> Option<String> {
        let s = self.port.state();
        Some(match (s.widgets, s.stock_bar) {
            (false, false) => "Desktop widgets: off".to_string(),
            (true, false) => "Widget board on".to_string(),
            (false, true) => "Stock bar on".to_string(),
            (true, true) => "Widget board and stock bar on".to_string(),
        })
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        WidgetsPanel::specs()
    }
    fn runs_tools(&self) -> bool {
        true
    }
    /// The status is read here; changing something asks the person, so the core's own tool of the same name does that.
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        match tool {
            "desktop_widgets_status" => {
                let s = self.port.state();
                Ok(format!(
                    "Widget board {}, stock bar {}, watch list {}. Your yes: {}. Finnhub key: {}.",
                    if s.widgets { "on" } else { "off" },
                    if s.stock_bar { "on" } else { "off" },
                    s.symbols.join(", "),
                    s.consent.as_deref().map_or("not given".to_string(), |d| format!("given on {d}")),
                    match s.key {
                        KeyState::Stored => "stored",
                        KeyState::Missing => "not stored",
                        KeyState::Locked => "vault locked",
                    }
                ))
            }
            "desktop_widgets_set" => Err("Changing the widgets asks the person, so the core's own tool of the same name does it.".into()),
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        // Esc closes an open card menu before it leaves the page
        if matches!(ev, UiEvent::Key(UiKey::Esc)) && std::mem::take(&mut self.menu) {
            return Flow::Stay;
        }
        if self.modal_event(ev) {
            self.sync();
            return Flow::Stay;
        }
        if let UiEvent::Action(a) = ev {
            match listcards::decode(*a) {
                Some(Slot::Menu(_)) => self.menu = !self.menu,
                Some(Slot::Body(_)) => self.shown = !self.shown,
                Some(Slot::Main(_)) => {
                    self.menu = false;
                    let id = self.main_id();
                    self.button(id);
                }
                Some(Slot::Switch(_)) => {
                    self.menu = false;
                    let on = self.port.state().stock_bar;
                    self.change("stock", i64::from(!on));
                }
                Some(Slot::Item(_, k)) => {
                    self.menu = false;
                    if let Some((_, id, _)) = self.stock_menu().get(k).copied() {
                        self.button(id);
                    }
                }
                None => {}
            }
            if listcards::decode(*a).is_some() {
                self.sync();
                return Flow::Stay;
            }
        }
        match self.kit.event(ev) {
            Ev::Back => return Flow::Back,
            Ev::Change(k, v) => self.change(&k, v),
            Ev::Button(b) => self.button(&b),
            Ev::None => {}
        }
        self.sync();
        Flow::Stay
    }
    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = canvas.size();
        let card = self.stock_card();
        let (menu, shown) = (self.menu.then_some(0), self.shown.then_some(0));
        self.kit.draw(canvas, cx, Rect::new(0.0, 0.0, w, h), &mut |c, cx, area| listcards::draw(c, cx, area.x, area.y, area.w, std::slice::from_ref(&card), 0, menu, shown));
        let area = Rect::new(0.0, 0.0, w, h);
        match &self.modal {
            Modal::None => {}
            Modal::Key(f) | Modal::Consent(f) | Modal::Symbols(f) => f.draw(canvas, cx.colors(), &cx.metrics(), area),
        }
    }
}
