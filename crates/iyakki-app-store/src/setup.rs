//! The Setup page of STORE (row F-SDK-1083): the system's building blocks as cards (runtimes, the managed k3s node, model servers, voices, coding agents, firmware), what each says
//! about itself on this machine, and one button each; and two more pages, **Hardware** (graphics, camera, Mac firmware, the firmware the machine asks for) and **Services** (the managed
//! k3s node: state, start and stop). The page is there only when the port has a Setup (`StorePort::setup`).
//!
//! **Nothing is installed without a plan the person has read:** a button that installs shows the steps in order with their sizes (what it needs comes first) and the total, and only
//! its Install starts exactly that plan. A restricted firmware pack asks for the vendor's licence in a form first and starts nothing before "I accept". Every change is for
//! administrators; the port says so in a sentence. A restart that finishes a firmware install asks in a dialog. The app reads no machine and starts no job: all of it is the port's.

use iyakki_ui_sdk::setup::{SetupLicence, SetupPlan, SetupRemoval, SetupStep, SetupTone};
use iyakki_ui_sdk::storetile::{primary_for, progress_of, status_of_setup, tile_grid, tile_icon, StoreTile, TilePrimary, TileStatus};
use iyakki_ui_sdk::tabs::TabStrip;

use super::*;

/// The most cards the page gives a button of its own.
pub const MAX_SETUP_CARDS: usize = 64;
/// The most sections the page gives an "install what is missing" button.
const MAX_SETUP_SECTIONS: usize = 12;

/// The three pages of Setup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupTab {
    Software,
    Hardware,
    Services,
}

impl SetupTab {
    pub const ALL: [SetupTab; 3] = [SetupTab::Software, SetupTab::Hardware, SetupTab::Services];

    pub fn label(self) -> &'static str {
        match self {
            SetupTab::Software => "Software",
            SetupTab::Hardware => "Hardware",
            SetupTab::Services => "Services",
        }
    }
}

/// What the Show chip keeps: all the cards, what is on the machine, what is not, what is recommended, what has a newer version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupFilter {
    All,
    Installed,
    NotInstalled,
    Recommended,
    Updates,
}

impl SetupFilter {
    pub const ALL: [SetupFilter; 5] = [SetupFilter::All, SetupFilter::Installed, SetupFilter::NotInstalled, SetupFilter::Recommended, SetupFilter::Updates];

    pub fn label(self) -> &'static str {
        match self {
            SetupFilter::All => "All",
            SetupFilter::Installed => "Installed",
            SetupFilter::NotInstalled => "Not installed",
            SetupFilter::Recommended => "Recommended",
            SetupFilter::Updates => "Updates",
        }
    }

    pub fn next(self) -> SetupFilter {
        SetupFilter::ALL[(SetupFilter::ALL.iter().position(|f| *f == self).unwrap_or(0) + 1) % SetupFilter::ALL.len()]
    }

    /// The word the chat tool takes.
    pub fn parse(s: &str) -> Option<SetupFilter> {
        match s.trim().to_lowercase().replace(' ', "").as_str() {
            "" | "all" => Some(SetupFilter::All),
            "installed" => Some(SetupFilter::Installed),
            "notinstalled" | "missing" => Some(SetupFilter::NotInstalled),
            "recommended" => Some(SetupFilter::Recommended),
            "updates" => Some(SetupFilter::Updates),
            _ => None,
        }
    }
}

/// The strip that switches the three pages.
pub(crate) fn setup_tabs() -> TabStrip {
    TabStrip::segmented(A_SETUP_TABS, &SetupTab::ALL.map(SetupTab::label))
}

const NO_SETUP: &str = "This computer has no Setup page.";

impl StoreApp {
    /// Setup is one of the pages (the port has one).
    pub fn has_setup(&self) -> bool {
        self.setup.is_some()
    }

    /// Whether `id` is the word of a Setup card (the engine's own name for a Quick install item), read from the page as it stands now.
    pub(crate) fn is_setup_card(&mut self, id: &str) -> bool {
        if id.is_empty() || id.contains(':') {
            return false;
        }
        let Some(port) = self.setup.as_mut() else { return false };
        port.page().sections.iter().any(|s| s.cards.iter().any(|c| c.id.eq_ignore_ascii_case(id)))
    }

    pub fn setup_tab(&self) -> SetupTab {
        self.setup_tab
    }

    /// What the Software page shows now.
    pub fn setup_page(&self) -> &iyakki_ui_sdk::setup::SetupPage {
        &self.setup_page
    }

    /// The plan the person is reading, when one is.
    pub fn setup_plan_shown(&self) -> Option<&SetupPlan> {
        if let View::SetupPlan(p) = &self.view {
            Some(p)
        } else {
            None
        }
    }

    /// Read what the open page of Setup shows.
    pub(crate) fn load_setup(&mut self) {
        if self.section != Section::Setup {
            return;
        }
        let Some(port) = self.setup.as_mut() else { return };
        match self.setup_tab {
            SetupTab::Software => {
                self.setup_page = port.page();
                // a removal that ran on its own thread has an answer: said once
                if let Some((m, ok)) = self.setup_page.notice.take() {
                    self.say(m, ok);
                }
            }
            SetupTab::Hardware => self.setup_hw = port.hardware(),
            SetupTab::Services => self.setup_svc = port.services(),
        }
    }

    pub fn show_setup_tab(&mut self, t: SetupTab) {
        self.show_section(Section::Setup);
        self.setup_tab = t;
        self.setup_tabs.set_selected(SetupTab::ALL.iter().position(|x| *x == t).unwrap_or(0));
        self.scroll.to_top();
        self.load_setup();
    }

    // ---- events

    pub(crate) fn setup_event(&mut self, ev: &UiEvent) -> Flow {
        if let Some(flow) = self.setup_search_event(ev) {
            return flow;
        }
        match ev {
            UiEvent::Key(UiKey::Esc) => {
                if self.setup_narrowed() && self.setup_tab == SetupTab::Software {
                    self.setup_clear();
                    return Flow::Stay;
                }
                return Flow::Back;
            }
            UiEvent::Key(UiKey::Char('/')) if self.setup_tab == SetupTab::Software => self.setup_box.set_focus(true),
            UiEvent::Key(UiKey::Char('f')) | UiEvent::Action(A_SETUP_FILTER) if self.setup_tab == SetupTab::Software => {
                self.setup_filter = self.setup_filter.next();
                self.scroll.to_top();
            }
            UiEvent::Key(UiKey::Char('c')) | UiEvent::Action(A_SETUP_CAT) if self.setup_tab == SetupTab::Software => self.cycle_setup_section(),
            UiEvent::Action(A_SETUP_CLEAR) => self.setup_clear(),
            UiEvent::Action(A_SETUP_ALLAI) => self.setup_show_all_ai(),
            UiEvent::Action(a) if self.setup_tabs.owns(*a) => {
                self.setup_tabs.action(*a);
                let t = SetupTab::ALL[self.setup_tabs.selected().min(SetupTab::ALL.len() - 1)];
                self.show_setup_tab(t);
            }
            UiEvent::Key(UiKey::Char(c @ '1'..='3')) => self.show_setup_tab(SetupTab::ALL[(*c as usize) - ('1' as usize)]),
            UiEvent::Key(UiKey::Char('a')) | UiEvent::Action(A_SETUP_ALL) => self.setup_plan_recommended(),
            UiEvent::Key(UiKey::Char('s')) | UiEvent::Action(A_SETUP_K3S_START) => self.setup_k3s(true),
            UiEvent::Action(A_SETUP_K3S_STOP) => self.setup_k3s(false),
            UiEvent::Action(A_SETUP_RESTART) => self.ask_restart(),
            UiEvent::Action(A_SETUP_DELCAM) => self.setup_delete_camera(),
            UiEvent::Action(a) if (A_SETUP_SECTION..A_SETUP_SECTION + MAX_SETUP_SECTIONS as u32).contains(a) => self.setup_plan_section((*a - A_SETUP_SECTION) as usize),
            UiEvent::Action(a) if (A_SETUP_CARD..A_SETUP_CARD + MAX_SETUP_CARDS as u32).contains(a) => {
                let id = self.setup_shown().into_iter().nth((*a - A_SETUP_CARD) as usize).map(|c| c.id.clone());
                if let Some(id) = id {
                    self.setup_press(&id);
                }
            }
            UiEvent::Action(a) if (A_SETUP_DETAIL..A_SETUP_DETAIL + MAX_SETUP_CARDS as u32).contains(a) => {
                let id = self.setup_shown().into_iter().nth((*a - A_SETUP_DETAIL) as usize).map(|c| c.id.clone());
                if let Some(id) = id {
                    self.setup_details(&id);
                }
            }
            UiEvent::Action(a) if self.setup_card_extra_action(*a) => {}
            other => {
                self.scroll.event(other);
            }
        }
        Flow::Stay
    }

    /// A card's extra button or its Remove (on the card's Details page since F-SDK-8620): true when the action was one of them.
    pub(crate) fn setup_card_extra_action(&mut self, a: u32) -> bool {
        if (A_SETUP_EXTRA..A_SETUP_EXTRA + (MAX_SETUP_CARDS * EXTRAS_PER_CARD) as u32).contains(&a) {
            let at = (a - A_SETUP_EXTRA) as usize;
            let pair = self.setup_shown().into_iter().nth(at / EXTRAS_PER_CARD).and_then(|c| c.extras.get(at % EXTRAS_PER_CARD).map(|e| (c.id.clone(), e.id.clone())));
            if let Some((card, extra)) = pair {
                self.setup_act(&card, &extra);
            }
            return true;
        }
        if (A_SETUP_REMOVE..A_SETUP_REMOVE + MAX_SETUP_CARDS as u32).contains(&a) {
            let id = self.setup_shown().into_iter().nth((a - A_SETUP_REMOVE) as usize).map(|c| c.id.clone());
            if let Some(id) = id {
                self.setup_plan_remove(&id);
            }
            return true;
        }
        false
    }

    /// The card's one button.
    pub fn setup_press(&mut self, id: &str) {
        let Some(port) = self.setup.as_mut() else { return self.say(NO_SETUP, false) };
        let r = port.press(id);
        self.handle_step(r);
    }

    /// One of a card's extra buttons (`extra` is an id from the card's `extras`).
    pub fn setup_act(&mut self, card: &str, extra: &str) {
        let Some(port) = self.setup.as_mut() else { return self.say(NO_SETUP, false) };
        let r = port.act(card, extra);
        self.handle_step(r);
    }

    /// While a plan is open its lines may still be read on a thread (the web engine's package card): ask again on the beat.
    pub(crate) fn refresh_plan(&mut self) {
        if !matches!(self.view, View::SetupPlan(_)) {
            return;
        }
        let Some(port) = self.setup.as_mut() else { return };
        let Some(now) = port.plan_now() else { return };
        let same = matches!(&self.view, View::SetupPlan(cur) if **cur == now);
        if !same {
            self.view = View::SetupPlan(Box::new(now));
        }
    }

    fn handle_step(&mut self, r: Result<SetupStep, String>) {
        match r {
            Ok(SetupStep::Done(m)) => {
                self.load_setup();
                self.say(m, true);
            }
            Ok(SetupStep::Plan(p)) => self.show_plan(p),
            Ok(SetupStep::Licence(l)) => self.open_licence_form(l),
            Ok(SetupStep::Open(app, item)) => self.request = Some((app, item)),
            Ok(SetupStep::RestartAsk) => self.ask_restart(),
            Err(e) => self.say(e, false),
        }
    }

    fn show_plan(&mut self, p: SetupPlan) {
        self.scroll.to_top();
        self.view = View::SetupPlan(Box::new(p));
    }

    pub fn setup_plan_recommended(&mut self) {
        let Some(port) = self.setup.as_mut() else { return self.say(NO_SETUP, false) };
        match port.plan_recommended() {
            Ok(p) => self.show_plan(p),
            Err(e) => self.say(e, false),
        }
    }

    pub fn setup_plan_section(&mut self, i: usize) {
        let Some(id) = self.setup_page.sections.get(i).map(|s| s.id.clone()) else { return };
        self.setup_plan_named(&id);
    }

    pub fn setup_plan_named(&mut self, section: &str) {
        let Some(port) = self.setup.as_mut() else { return self.say(NO_SETUP, false) };
        match port.plan_section(section) {
            Ok(p) => self.show_plan(p),
            Err(e) => self.say(e, false),
        }
    }

    pub(crate) fn plan_event(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc | UiKey::Char('n')) | UiEvent::Action(A_CANCEL | A_BACK) => self.leave_plan(Some("Nothing was installed.")),
            UiEvent::Key(UiKey::Char('y') | UiKey::Enter) | UiEvent::Action(A_CONFIRM) => self.confirm_plan(),
            other => {
                self.scroll.event(other);
            }
        }
        Flow::Stay
    }

    pub(crate) fn leave_plan(&mut self, said: Option<&str>) {
        if let Some(p) = self.setup.as_mut() {
            p.cancel_plan();
        }
        self.scroll.to_top();
        self.view = View::Browse;
        self.load_setup();
        if let Some(s) = said {
            self.say(s, true);
        }
    }

    /// The person said Install on the plan.
    pub fn confirm_plan(&mut self) {
        if !matches!(self.view, View::SetupPlan(_)) {
            return;
        }
        let Some(port) = self.setup.as_mut() else { return };
        let r = port.confirm_plan();
        self.scroll.to_top();
        self.view = View::Browse;
        self.load_setup();
        match r {
            Ok(m) => self.say(m, true),
            Err(e) => self.say(e, false),
        }
    }

    fn open_licence_form(&mut self, l: SetupLicence) {
        let note = format!("{} is made by {}. Licence: {} Without it: {}. Nothing is downloaded or installed before you choose I accept.", l.title, l.vendor, l.licence, l.without);
        let mut f = ModalForm::new(A_FORM, &format!("{}: the vendor's licence", l.title)).with_submit("Go on").with_note(&note).choice("The licence", &["I do not accept", "I accept"], 0, "");
        if !l.routes.is_empty() {
            let mut names = vec!["Download them".to_string()];
            if l.folder_ok {
                names.push("From a folder or stick".into());
            }
            names.extend(l.routes.iter().map(|r| r.label.clone()));
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            f = f.choice("Where the files come from", &refs, 0, "");
        }
        if l.folder_ok {
            f = f.path(if l.routes.is_empty() { "Files from a folder or stick (empty: download them)" } else { "The folder or stick (only for a folder)" }, "", "/mnt/usb/firmware");
        }
        if let Some(o) = &l.option {
            f = f.choice(&o.label, &["No", "Yes"], 0, "");
        }
        let routes: Vec<String> = l.routes.iter().map(|r| r.id.clone()).collect();
        self.form = Some((FormFor::SetupLicence { id: l.id, folder_ok: l.folder_ok, routes, option: l.option.is_some() }, f));
    }

    pub(crate) fn submit_setup_licence(&mut self, id: &str, folder_ok: bool, routes: &[String], option: bool, form: &ModalForm) -> Result<String, String> {
        if form.choice_of(0) != 1 {
            return Err("Choose I accept to go on. Nothing was downloaded or installed.".into());
        }
        let mut at = 1;
        // the route: with extra routes it is a choice (download, folder, then the routes), without it is the folder field alone
        let mut route = String::new();
        if !routes.is_empty() {
            let pick = form.choice_of(at);
            at += 1;
            let all: Vec<&str> = ["download"].into_iter().chain(if folder_ok { Some("folder") } else { None }).chain(routes.iter().map(String::as_str)).collect();
            route = all.get(pick).copied().unwrap_or("download").to_string();
        }
        let folder = if folder_ok {
            at += 1;
            form.value(at - 1)
        } else {
            String::new()
        };
        if route.is_empty() {
            route = if folder.trim().is_empty() { "download".into() } else { "folder".into() };
        }
        let with_option = option && form.choice_of(at) == 1;
        let port = self.setup.as_mut().ok_or(NO_SETUP)?;
        port.accept_licence_with(id, &route, &folder, with_option)
    }

    /// The licence was accepted (the chat tool; the form's submit does the same).
    pub(crate) fn setup_accept(&mut self, id: &str, route: &str, folder: &str, with_option: bool) -> Result<String, String> {
        let route = if route.is_empty() && !folder.trim().is_empty() { "folder" } else { route };
        self.setup.as_mut().ok_or(NO_SETUP)?.accept_licence_with(id, route, folder, with_option)
    }

    /// The restart, once the asking tool was allowed (the dialog's Restart does the same).
    pub(crate) fn setup_restart_direct(&mut self) -> Result<String, String> {
        self.setup.as_mut().ok_or(NO_SETUP)?.restart()
    }

    pub fn setup_k3s(&mut self, start: bool) {
        let Some(port) = self.setup.as_mut() else { return self.say(NO_SETUP, false) };
        match port.k3s(start) {
            Ok(m) => {
                self.load_setup();
                self.say(m, true);
            }
            Err(e) => self.say(e, false),
        }
    }

    pub fn ask_restart(&mut self) {
        if self.setup.is_none() {
            return self.say(NO_SETUP, false);
        }
        self.dlg = Some(Dialog::ask(A_DIALOG, "Restart this machine now?", "A firmware install finishes after a restart. Save what you are doing first: every app is closed.", "Restart", true));
        self.confirm = Some(Ask::Restart);
    }

    pub(crate) fn restart_now(&mut self) {
        let Some(port) = self.setup.as_mut() else { return };
        match port.restart() {
            Ok(m) => self.say(m, true),
            Err(e) => self.say(e, false),
        }
        self.load_setup();
    }

    pub fn setup_delete_camera(&mut self) {
        let Some(port) = self.setup.as_mut() else { return self.say(NO_SETUP, false) };
        let r = port.delete_camera_download();
        self.load_setup();
        match r {
            Ok(m) => self.say(m, true),
            Err(e) => self.say(e, false),
        }
    }

    // ---- drawing

    pub(crate) fn draw_setup_page(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let mut used = self.setup_tabs.draw(c, th, m, area) + m.gap(Space::Md);
        if self.setup_tab == SetupTab::Software {
            // the search field is pinned above the scrolling page, so a tap on it and the text typed in it never move with the cards
            let h = self.setup_box.height(c, m, area.w);
            self.setup_box.draw(c, th, m, Rect::new(area.x, area.y + used, area.w, h));
            used += h + m.gap(Space::Md);
        }
        let room = Rect::new(area.x, area.y + used, area.w, (area.h - used).max(0.0));
        let mut scroll = std::mem::replace(&mut self.scroll, ScrollArea::new(A_SCROLL));
        scroll.draw(c, th, m, room, &mut |cc0, view| {
            let mut cc = HitClip::over(cc0, view, m.min_target());
            match self.setup_tab {
                SetupTab::Software => self.draw_setup_software(&mut cc, th, m, view.w),
                SetupTab::Hardware => self.draw_setup_hardware(&mut cc, th, m, view.w),
                SetupTab::Services => self.draw_setup_services(&mut cc, th, m, view.w),
            }
        });
        self.scroll = scroll;
    }

    fn flow(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, y: f32, w: f32, specs: &[ButtonSpec]) -> f32 {
        widgets::button_flow(c, th, m, Rect::new(0.0, y, w, 0.0), &neutral(specs)).bottom + m.gap(Space::Md)
    }

    fn draw_setup_software(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32) -> f32 {
        let gap = m.gap(Space::Sm);
        let p = &self.setup_page;
        let mut y = 0.0;
        if !p.admin {
            y = para(c, th, m, 0.0, y, w, TypeRole::Body, TEXT_WARN, TextStyle::Regular, "Only administrators change the machine: you can read this page.") + gap;
        }
        if !p.machine.is_empty() {
            y = para(c, th, m, 0.0, y, w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, &format!("This machine: {}", p.machine)) + gap;
        }
        if p.checking {
            y = para(c, th, m, 0.0, y, w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, "Reading what is installed…") + gap;
        }
        for l in &p.working {
            y = dotted(c, th, m, y, w, th.accent, TEXT_MAIN, TextStyle::Bold, l);
        }
        if p.restart_pending {
            y = para(c, th, m, 0.0, y, w, TypeRole::Body, TEXT_WARN, TextStyle::Bold, "A firmware install is finished and wants a restart.") + gap;
            y = self.flow(c, th, m, y, w, &[ButtonSpec::new("Restart to finish", A_SETUP_RESTART, true)]);
        }
        if p.recommended > 0 && p.admin {
            let label = format!("Install all recommended ({})", p.recommended);
            y = self.flow(c, th, m, y, w, &[ButtonSpec { key_hint: Some("a"), ..ButtonSpec::new(&label, A_SETUP_ALL, false) }]);
        }
        if !p.ai_line.is_empty() {
            y = para(c, th, m, 0.0, y, w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, &p.ai_line) + gap;
        }
        if !p.hidden_ai.is_empty() {
            y = para(c, th, m, 0.0, y, w, TypeRole::Small, TEXT_WARN, TextStyle::Regular, &p.hidden_ai) + gap;
            if p.admin {
                y = self.flow(c, th, m, y, w, &[ButtonSpec::new("Show all AI tools", A_SETUP_ALLAI, false)]);
            }
        }
        // the two chips (the search is the live field above the page)
        let show = format!("Show: {}", self.setup_filter.label());
        let cat_title = self.setup_cat.as_ref().and_then(|id| p.sections.iter().find(|s| s.id == *id)).map_or("All", |s| s.title.as_str());
        let cat = format!("Section: {cat_title}");
        let mut chips = vec![
            ButtonSpec { key_hint: Some("f"), ..ButtonSpec::new(&show, A_SETUP_FILTER, self.setup_filter != SetupFilter::All) },
            ButtonSpec { key_hint: Some("c"), ..ButtonSpec::new(&cat, A_SETUP_CAT, self.setup_cat.is_some()) },
        ];
        if self.setup_narrowed() {
            chips.push(ButtonSpec::new("Clear", A_SETUP_CLEAR, false));
        }
        y = self.flow(c, th, m, y, w, &chips);
        if self.setup_narrowed() {
            let all = p.card_count();
            y = para(c, th, m, 0.0, y, w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, &format!("{} of {all} shown", self.setup_shown().len())) + gap;
        }
        let mut n = 0usize;
        for (si, s) in p.sections.iter().enumerate() {
            let cards: Vec<&iyakki_ui_sdk::setup::SetupCard> = s.cards.iter().filter(|c| self.setup_passes(&s.id, &s.title, c)).collect();
            if cards.is_empty() && self.setup_narrowed() {
                continue;
            }
            y = heading(c, th, m, y + gap, w, &s.title);
            if !s.note.is_empty() {
                y = para(c, th, m, 0.0, y, w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, &s.note);
            }
            if p.admin && si < MAX_SETUP_SECTIONS {
                // Q-UX1 (owner 2026-12-03): the section's name goes on the button only when it fits; the section title above is whole either way
                let long = format!("Install what is missing in {}", s.title);
                let label = if label_fits(c, m, w, &long) { long } else { "Install what is missing".to_string() };
                y = self.flow(c, th, m, y, w, &[ButtonSpec::new(&label, A_SETUP_SECTION + si as u32, false)]);
            }
            // F-SDK-8620: the section's cards are tiles in a grid: an icon, the name, one line, the coloured status and ONE primary action; the rest is on Details
            let base = n;
            let texts: Vec<(String, String, String)> = cards
                .iter()
                .map(|card| {
                    // the old tile's words: "Running \u{b7} v1.31", "Update to 1.38", "Not installed", and its star as the word Recommended
                    let chip = [card.chip.clone(), card.version.clone(), if card.update.is_empty() { String::new() } else { format!("Update to {}", card.update) }, if card.recommended.is_empty() || !card.not_recommended.is_empty() || !card.update.is_empty() || card.chip != "Not installed" { String::new() } else { "Recommended".to_string() }].into_iter().chain((!card.not_recommended.is_empty()).then(|| "Not recommended".to_string())).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" \u{b7} ");
                    // a button that cannot be pressed says why where the description is
                    let about = if card.blocked { card.notes.first().map_or(card.about.clone(), |(t, _)| t.clone()) } else { card.about.clone() };
                    // KI-10301: a tool the hardware does not suit says so and why on its own card (Show all AI tools lists it)
                    let about = if card.not_recommended.is_empty() { about } else { format!("Not recommended: {}.", card.not_recommended.trim_end_matches('.')) };
                    let main = if card.button.chars().count() <= SHORT_BUTTON { format!("{} {}", card.button, card.title) } else { card.button.clone() };
                    (chip, about, main)
                })
                .collect();
            let tiles: Vec<StoreTile> = cards
                .iter()
                .zip(&texts)
                .enumerate()
                .map(|(i, (card, (chip, about, main)))| {
                    let k = base + i;
                    let state = status_of_setup(&card.chip, card.tone, &card.update);
                    let mut t = StoreTile::new(&card.title, state, A_SETUP_DETAIL + k as u32);
                    t.icon = tile_icon(&card.id, &s.id, "");
                    t.about = about;
                    t.status = chip;
                    t.progress = if state == TileStatus::Installing { progress_of(&card.chip) } else { None };
                    if k < MAX_SETUP_CARDS {
                        if let Some(label) = primary_for(state, &card.button) {
                            // a long button word is cut at the tile's width ("Read the licence and ..."): the tile says it short, the control keeps the whole name
                            let label = if label == "Read the licence and install" { "Read licence" } else { label };
                            t.primary = Some(TilePrimary { label, name: main, action: A_SETUP_CARD + k as u32, enabled: !card.blocked });
                        }
                    }
                    t
                })
                .collect();
            n += cards.len();
            let used = tile_grid(c, th, m, Rect::new(0.0, y + gap, w, 0.0), &tiles);
            y += gap + used + gap;
        }
        if p.sections.is_empty() && !p.checking {
            y = para(c, th, m, 0.0, y, w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, "Nothing to set up on this machine.");
        } else if n == 0 && self.setup_narrowed() {
            y = para(c, th, m, 0.0, y + gap, w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, "No card matches. Clear the search or the chips to see them all.");
        }
        y + gap
    }

    fn draw_setup_hardware(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32) -> f32 {
        let gap = m.gap(Space::Sm);
        let h = &self.setup_hw;
        let mut y = heading(c, th, m, 0.0, w, "This machine");
        let name = if h.machine.is_empty() { "unknown model".to_string() } else { h.machine.clone() };
        let ram = if h.ram_mb > 0 { format!(", {} GB of memory", h.ram_mb.div_ceil(1024)) } else { String::new() };
        y = para(c, th, m, 0.0, y, w, TypeRole::Body, TEXT_MAIN, TextStyle::Regular, &format!("{name}{ram}")) + gap;
        if h.cloud {
            y = para(c, th, m, 0.0, y, w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, "This is a cloud computer: it has no hardware cards of its own.") + gap;
        }
        if h.window {
            y = para(c, th, m, 0.0, y, w, TypeRole::Body, TEXT_WARN, TextStyle::Regular, "This is a desktop window of another computer: IYAKKI never installs a cluster here.") + gap;
        }
        y = heading(c, th, m, y, w, "Graphics");
        if h.graphics.is_empty() {
            y = para(c, th, m, 0.0, y, w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, "No graphics card with a compute path was found.");
        }
        for l in &h.graphics {
            y = para(c, th, m, 0.0, y, w, TypeRole::Body, TEXT_MAIN, TextStyle::Regular, l);
        }
        if !h.camera.is_empty() {
            y = heading(c, th, m, y + gap, w, "Camera");
            y = para(c, th, m, 0.0, y, w, TypeRole::Body, if h.camera_ok { TEXT_MAIN } else { TEXT_WARN }, TextStyle::Regular, &h.camera);
            if h.camera_kept > 0 {
                y = para(c, th, m, 0.0, y, w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, &format!("A download of {} is kept on this computer.", size_text(h.camera_kept)));
                y = self.flow(c, th, m, y + gap, w, &[ButtonSpec::new("Delete the camera download", A_SETUP_DELCAM, false)]);
            }
        }
        if !h.mac.is_empty() {
            y = heading(c, th, m, y + gap, w, "Mac firmware");
            y = para(c, th, m, 0.0, y, w, TypeRole::Body, TEXT_MAIN, TextStyle::Regular, &h.mac);
        }
        y = heading(c, th, m, y + gap, w, "Firmware");
        if h.firmware.is_empty() {
            y = para(c, th, m, 0.0, y, w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, "This machine asks for no firmware that is not there already.");
        }
        for l in &h.firmware {
            y = para(c, th, m, 0.0, y, w, TypeRole::Body, TEXT_MAIN, TextStyle::Regular, l);
        }
        y = para(c, th, m, 0.0, y + gap, w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, "Firmware cards are on the Software page; each asks for the vendor's licence before anything is fetched.");
        y + gap
    }

    fn draw_setup_services(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, w: f32) -> f32 {
        let gap = m.gap(Space::Sm);
        let s = &self.setup_svc;
        let mut y = heading(c, th, m, 0.0, w, "The managed cluster (k3s)");
        let state = if s.k3s.is_empty() { "Not installed" } else { s.k3s.as_str() };
        y = dotted(c, th, m, y, w, if s.k3s_running { th.ok } else { th.muted }, TEXT_MAIN, TextStyle::Bold, state);
        if !s.k3s_installed {
            y = para(c, th, m, 0.0, y, w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, "k3s is not installed. Install it from the Software page; the services that run in a cluster need it.") + gap;
        } else if s.can_change {
            let spec = if s.k3s_running { ButtonSpec::new("Stop k3s", A_SETUP_K3S_STOP, false) } else { ButtonSpec { key_hint: Some("s"), ..ButtonSpec::new("Start k3s", A_SETUP_K3S_START, true) } };
            y = self.flow(c, th, m, y + gap, w, &[spec]);
        } else {
            y = para(c, th, m, 0.0, y, w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, "Only administrators start or stop it.") + gap;
        }
        y = heading(c, th, m, y, w, "Add-ons and toolkits");
        if s.addons.is_empty() {
            y = para(c, th, m, 0.0, y, w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, "None are set up.");
        }
        for (name, state) in &s.addons {
            y = para(c, th, m, 0.0, y, w, TypeRole::Body, TEXT_MAIN, TextStyle::Regular, &format!("{name}: {state}"));
        }
        y + gap
    }

    pub(crate) fn plan_buttons(&self) -> Vec<Btn> {
        vec![btn("Install", A_CONFIRM, true, Some("y")), btn("Cancel", A_CANCEL, false, Some("Esc"))]
    }

    pub(crate) fn draw_plan(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, view_w: f32, plan: &SetupPlan) -> f32 {
        let gap = m.gap(Space::Sm);
        let mut y = self.draw_buttons(c, th, m, 0.0, view_w);
        y = heading(c, th, m, y, view_w, "What will run, in order");
        for l in &plan.lines {
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MAIN, TextStyle::Regular, l);
        }
        if !plan.review.is_empty() {
            y = heading(c, th, m, y + gap, view_w, "Read before you go on");
            for l in &plan.review {
                y = para(c, th, m, 0.0, y, view_w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, l);
            }
        }
        y = para(c, th, m, 0.0, y + gap, view_w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, "Nothing starts until you press Install. Progress is on the cards.");
        y + gap
    }
}

impl StoreApp {
    /// The cards the page is narrowed to are fewer than all of them.
    pub fn setup_narrowed(&self) -> bool {
        !self.setup_query.is_empty() || self.setup_filter != SetupFilter::All || self.setup_cat.is_some()
    }

    /// Does the card stay under the search, the Show chip and the section chip? (An installed card is one the engine found on the machine, its own or not.)
    fn setup_passes(&self, section: &str, section_title: &str, c: &iyakki_ui_sdk::setup::SetupCard) -> bool {
        if self.setup_cat.as_ref().is_some_and(|s| s != section) {
            return false;
        }
        let there = matches!(c.tone, SetupTone::Good | SetupTone::Warn);
        let ok = match self.setup_filter {
            SetupFilter::All => true,
            SetupFilter::Installed => there,
            SetupFilter::NotInstalled => !there,
            SetupFilter::Recommended => !c.recommended.is_empty(),
            SetupFilter::Updates => !c.update.is_empty(),
        };
        if !ok {
            return false;
        }
        let hay = format!("{} {} {} {section_title}", c.title, c.about, c.id).to_lowercase();
        self.setup_query.to_lowercase().split_whitespace().all(|w| hay.contains(w))
    }

    /// The cards the buttons count over, in page order.
    pub(crate) fn setup_shown(&self) -> Vec<&iyakki_ui_sdk::setup::SetupCard> {
        self.setup_page.sections.iter().flat_map(|s| s.cards.iter().filter(move |c| self.setup_passes(&s.id, &s.title, c))).collect()
    }

    /// The ids of the cards the page shows now (a test and the chat read them).
    pub fn setup_shown_ids(&self) -> Vec<String> {
        self.setup_shown().iter().map(|c| c.id.clone()).collect()
    }

    pub fn setup_clear(&mut self) {
        self.setup_query.clear();
        self.setup_box.clear();
        self.setup_filter = SetupFilter::All;
        self.setup_cat = None;
        self.scroll.to_top();
    }

    /// Narrow the cards (the chat tool and the chips both): `section` is a section id or empty.
    pub fn setup_narrow(&mut self, query: &str, filter: SetupFilter, section: &str) -> Result<String, String> {
        if !section.is_empty() && !self.setup_page.sections.iter().any(|s| s.id == section) {
            let ids: Vec<&str> = self.setup_page.sections.iter().map(|s| s.id.as_str()).collect();
            return Err(format!("There is no section called \"{section}\": it is one of {}.", ids.join(", ")));
        }
        self.setup_query = query.trim().to_string();
        self.setup_box.set(&self.setup_query);
        self.setup_filter = filter;
        self.setup_cat = (!section.is_empty()).then(|| section.to_string());
        self.scroll.to_top();
        Ok(format!("{} of {} cards shown.", self.setup_shown().len(), self.setup_page.card_count()))
    }

    fn cycle_setup_section(&mut self) {
        let ids: Vec<String> = self.setup_page.sections.iter().map(|s| s.id.clone()).collect();
        self.setup_cat = match &self.setup_cat {
            None => ids.first().cloned(),
            Some(c) => ids.iter().position(|x| x == c).and_then(|i| ids.get(i + 1)).cloned(),
        };
        self.scroll.to_top();
    }

    /// Is the cursor in the search field of Setup, Software (the host shows the on-screen keyboard)?
    pub(crate) fn setup_search_focused(&self) -> bool {
        matches!(self.view, View::Browse) && self.section == Section::Setup && self.setup_tab == SetupTab::Software && self.setup_box.wants_keyboard() && self.dlg.is_none() && self.form.is_none()
    }

    /// The words in the search field of Setup (a test and the chat read them).
    pub fn setup_search_text(&self) -> String {
        self.setup_box.text()
    }

    /// The live search: while the cursor is in the field the keys are text (the command letters too), each edit narrows the cards at once, Enter leaves the field
    /// keeping the narrowing, Esc empties it and leaves, a tap on anything else leaves it and acts. `None`: the event is not the field's.
    fn setup_search_event(&mut self, ev: &UiEvent) -> Option<Flow> {
        if self.setup_tab != SetupTab::Software {
            return None;
        }
        if let UiEvent::Action(a) = ev {
            if self.setup_box.owns(*a) {
                self.setup_box.set_focus(true);
                return Some(Flow::Stay);
            }
            // a tap elsewhere leaves the field and acts as it always did
            self.setup_box.set_focus(false);
            return None;
        }
        if !self.setup_box.wants_keyboard() {
            return None;
        }
        match ev {
            UiEvent::Key(UiKey::Esc) => {
                self.setup_query.clear();
                self.setup_box.clear();
                self.setup_box.set_focus(false);
                self.scroll.to_top();
            }
            UiEvent::Key(UiKey::Tab) => self.setup_box.set_focus(false),
            UiEvent::Key(_) | UiEvent::Text(_) => {
                match self.setup_box.event(ev) {
                    Outcome::Submit(_) => self.setup_box.set_focus(false),
                    Outcome::Edited => {
                        self.setup_query = self.setup_box.text().replace('\n', " ").trim().to_string();
                        self.scroll.to_top();
                    }
                    _ => {}
                }
            }
            _ => return None,
        }
        Some(Flow::Stay)
    }

    pub fn setup_show_all_ai(&mut self) {
        let Some(port) = self.setup.as_mut() else { return self.say(NO_SETUP, false) };
        let r = port.set_show_all_ai(true);
        self.load_setup();
        match r {
            Ok(m) => self.say(m, true),
            Err(e) => self.say(e, false),
        }
    }
}

impl StoreApp {
    /// Read what removing the item does and show it. Nothing is removed.
    pub fn setup_plan_remove(&mut self, id: &str) {
        let Some(port) = self.setup.as_mut() else { return self.say(NO_SETUP, false) };
        match port.plan_remove(id) {
            Ok(r) => {
                self.setup_rm = (false, false);
                self.scroll.to_top();
                self.view = View::SetupRemove(Box::new(r));
            }
            Err(e) => self.say(e, false),
        }
    }

    pub(crate) fn remove_event(&mut self, ev: &UiEvent) -> Flow {
        let View::SetupRemove(r) = self.view.clone() else { return Flow::Stay };
        match ev {
            UiEvent::Key(UiKey::Esc | UiKey::Char('n')) | UiEvent::Action(A_CANCEL | A_BACK) => {
                self.scroll.to_top();
                self.view = View::Browse;
                self.load_setup();
                self.say("Nothing was removed.", true);
            }
            UiEvent::Key(UiKey::Char('d')) | UiEvent::Action(A_RM_DATA) => {
                if r.data.is_empty() && !r.data_required && r.data_dependants.is_empty() {
                    self.say(format!("{} keeps no data of its own: nothing more to delete.", r.title), false);
                } else {
                    self.setup_rm.0 = !self.setup_rm.0;
                }
            }
            UiEvent::Key(UiKey::Char('p')) | UiEvent::Action(A_RM_DEPS) => {
                if !r.needed_by.is_empty() {
                    self.setup_rm.1 = !self.setup_rm.1;
                }
            }
            UiEvent::Key(UiKey::Char('y')) | UiEvent::Action(A_CONFIRM) => self.ask_setup_remove(&r),
            other => {
                self.scroll.event(other);
            }
        }
        Flow::Stay
    }

    /// The Remove button: a removal that deletes the data asks once more, in a dialog that says it cannot be undone.
    fn ask_setup_remove(&mut self, r: &SetupRemoval) {
        let (delete_data, with_deps) = self.setup_rm;
        if let Some(why) = r.blocked(delete_data, with_deps) {
            self.say(why, false);
            return;
        }
        if !delete_data {
            self.setup_remove_now(&r.id, false, with_deps);
            return;
        }
        let frees = if r.frees.is_empty() { String::new() } else { format!(" It frees {}.", r.frees) };
        let text = format!("Delete {} and its data for good? The data cannot be brought back.{frees}", r.title);
        self.dlg = Some(Dialog::ask(A_DIALOG, &format!("Delete the data of {}?", r.title), &text, "Delete it", true));
        self.confirm = Some(Ask::SetupRemoveData { id: r.id.clone(), with_deps });
    }

    pub(crate) fn setup_remove_now(&mut self, id: &str, delete_data: bool, with_deps: bool) {
        let Some(port) = self.setup.as_mut() else { return self.say(NO_SETUP, false) };
        match port.remove(id, delete_data, with_deps) {
            Ok(m) => {
                self.scroll.to_top();
                self.view = View::Browse;
                self.load_setup();
                self.say(m, true);
            }
            Err(e) => self.say(e, false),
        }
    }

    pub(crate) fn draw_removal(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, view_w: f32, r: &SetupRemoval) -> f32 {
        let gap = m.gap(Space::Sm);
        let (delete_data, with_deps) = self.setup_rm;
        let blocked = r.blocked(delete_data, with_deps);
        let mut specs = vec![ButtonSpec { danger: true, enabled: blocked.is_none(), key_hint: Some("y"), ..ButtonSpec::new("Remove", A_CONFIRM, false) }, ButtonSpec { key_hint: Some("Esc"), ..ButtonSpec::new("Cancel", A_CANCEL, false) }];
        if !r.data.is_empty() || r.data_required || !r.data_dependants.is_empty() {
            specs.push(ButtonSpec { key_hint: Some("d"), ..ButtonSpec::new(if delete_data { "Also delete its data: yes" } else { "Also delete its data: no" }, A_RM_DATA, delete_data) });
        }
        if !r.needed_by.is_empty() {
            specs.push(ButtonSpec { key_hint: Some("p"), ..ButtonSpec::new(if with_deps { "Remove what needs it first: yes" } else { "Remove what needs it first: no" }, A_RM_DEPS, with_deps) });
        }
        let mut y = self.flow(c, th, m, 0.0, view_w, &specs);
        if let Some(why) = &blocked {
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_WARN, TextStyle::Bold, why) + gap;
        }
        y = heading(c, th, m, y, view_w, "What goes");
        for l in &r.goes {
            y = dotted(c, th, m, y, view_w, th.muted, TEXT_MAIN, TextStyle::Regular, l);
        }
        if delete_data && !r.data.is_empty() {
            y = heading(c, th, m, y + gap, view_w, "Also deleted (this cannot be undone)");
            for l in &r.data {
                y = dotted(c, th, m, y, view_w, th.err, TEXT_ERR, TextStyle::Regular, l);
            }
            if !r.frees.is_empty() {
                y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_ERR, TextStyle::Bold, &format!("Frees {}.", r.frees));
            }
        }
        y = heading(c, th, m, y + gap, view_w, "What stays");
        for l in &r.stays {
            y = dotted(c, th, m, y, view_w, th.ok, TEXT_MAIN, TextStyle::Regular, l);
        }
        if !r.data.is_empty() && !delete_data {
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, "Its data is kept. Choose Also delete its data to delete it too.");
        }
        for d in &r.needed_by {
            let inside = r.data_dependants.contains(d);
            let line = if inside { format!("{d} lives inside {} and is only its own data: removing it first deletes it, so Also delete its data is needed too (or remove it on its own card).", r.title) } else { format!("{d} needs this and is installed.") };
            y = para(c, th, m, 0.0, y + gap, view_w, TypeRole::Body, TEXT_WARN, TextStyle::Regular, &line);
        }
        for n in &r.notes {
            y = para(c, th, m, 0.0, y + gap, view_w, TypeRole::Small, TEXT_MUTED, TextStyle::Regular, n);
        }
        y + gap
    }
}

impl StoreApp {
    /// Show the facts and technical details of a card. Nothing changes.
    pub fn setup_details(&mut self, id: &str) {
        let Some(port) = self.setup.as_mut() else { return self.say(NO_SETUP, false) };
        match port.details(id) {
            Ok(d) => {
                self.scroll.to_top();
                self.view = View::SetupDetails(Box::new(d));
            }
            Err(e) => self.say(e, false),
        }
    }

    pub(crate) fn details_event(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Action(A_SETUP_CLUSTER) => self.choose_cluster(),
            UiEvent::Action(a) if (A_SETUP_CARD..A_SETUP_CARD + MAX_SETUP_CARDS as u32).contains(a) => {
                let id = self.setup_shown().into_iter().nth((*a - A_SETUP_CARD) as usize).map(|c| c.id.clone());
                if let Some(id) = id {
                    self.setup_press(&id);
                }
            }
            UiEvent::Action(a) if self.setup_card_extra_action(*a) => {}
            UiEvent::Key(UiKey::Esc | UiKey::Left) | UiEvent::Action(A_BACK) => {
                self.scroll.to_top();
                self.view = View::Browse;
                self.load_setup();
            }
            other => {
                self.scroll.event(other);
            }
        }
        Flow::Stay
    }

    /// Where the person chooses another cluster: the shell opens that page.
    fn choose_cluster(&mut self) {
        let Some(port) = self.setup.as_mut() else { return };
        let list = port.clusters();
        if !list.is_empty() {
            self.scroll.to_top();
            self.view = View::SetupClusters(list);
            return;
        }
        match port.manage_clusters() {
            Some(r) => self.request = Some(r),
            None => self.say("This computer has one cluster: there is nothing to choose.", false),
        }
    }

    pub(crate) fn draw_details(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, view_w: f32, d: &SetupDetails) -> f32 {
        let gap = m.gap(Space::Sm);
        let mut y = self.draw_buttons(c, th, m, 0.0, view_w);
        if d.deploys_to {
            y = self.flow(c, th, m, y, view_w, &[ButtonSpec::new("Choose another cluster", A_SETUP_CLUSTER, false)]);
        }
        // the card's other buttons live here, not on its tile (F-SDK-8620): its own extras and Remove
        let at = self.setup_shown().iter().position(|k| k.id == d.id);
        if let (Some(n), Some(card)) = (at, self.setup_page.card(&d.id)) {
            if n < MAX_SETUP_CARDS {
                let remove = format!("Remove {}", card.title);
                let main = if card.button.chars().count() <= SHORT_BUTTON { format!("{} {}", card.button, card.title) } else { card.button.clone() };
                let mut specs: Vec<ButtonSpec> = Vec::new();
                // KI-47004: a card that failed, or is not installed, offers its own button here too (the page had only Remove)
                if !card.button.is_empty() && !card.blocked && matches!(card.tone, SetupTone::Bad | SetupTone::Plain) {
                    specs.push(ButtonSpec::new(&main, A_SETUP_CARD + n as u32, false));
                }
                for (j, e) in card.extras.iter().enumerate().take(EXTRAS_PER_CARD) {
                    specs.push(ButtonSpec { danger: e.danger, ..ButtonSpec::new(&e.label, A_SETUP_EXTRA + (n * EXTRAS_PER_CARD + j) as u32, false) });
                }
                if card.can_remove {
                    specs.push(ButtonSpec { danger: true, ..ButtonSpec::new(&remove, A_SETUP_REMOVE + n as u32, false) });
                }
                if !specs.is_empty() {
                    y = self.flow(c, th, m, y, view_w, &specs);
                }
            }
        }
        if !d.about.is_empty() {
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MAIN, TextStyle::Regular, &d.about) + gap;
        }
        if !d.recommended.is_empty() {
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_WARN, TextStyle::Bold, &format!("Recommended: {}", d.recommended)) + gap;
        }
        y = heading(c, th, m, y, view_w, "Facts");
        for (k, v) in &d.rows {
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, &format!("{k}: {v}"));
        }
        for (t, bad) in &d.notes {
            y = para(c, th, m, 0.0, y + gap, view_w, TypeRole::Small, if *bad { TEXT_ERR } else { TEXT_WARN }, TextStyle::Regular, t);
        }
        y + gap
    }

    /// While an install or a removal runs and the Software page is open, read the page again every second (the progress moves); true when it did.
    pub(crate) fn refresh_setup_progress(&mut self, now_ms: u64) -> bool {
        if self.section != Section::Setup || self.setup_tab != SetupTab::Software || !matches!(self.view, View::Browse) || self.setup_page.working.is_empty() || self.dlg.is_some() || self.form.is_some() {
            return false;
        }
        if self.setup_beat.is_some_and(|t| now_ms.saturating_sub(t) < PROGRESS_MS) {
            return false;
        }
        self.setup_beat = Some(now_ms);
        self.load_setup();
        true
    }
}

/// How often the page is read while something installs, in milliseconds.
const PROGRESS_MS: u64 = 1000;

/// A button label this short gets the card's name after it ("Install Ollama").
const SHORT_BUTTON: usize = 10;

/// Does a button with this label fit across the page (`w`)? A button is never wider than the page, so a longer one is cut (Q-UX1).
fn label_fits(c: &mut dyn Canvas, m: &Metrics, w: f32, label: &str) -> bool {
    widgets::button_width(c, m, label) <= w
}

/// The chat tools of Setup: free reads and asking tools for everything that changes the machine (same functions as the buttons).
pub(crate) fn setup_text(app: &mut StoreApp, what: &str) -> Result<String, String> {
    let port = app.setup.as_mut().ok_or(NO_SETUP)?;
    match what {
        "hardware" => {
            let h = port.hardware();
            let mut out = vec![format!("{}{}", if h.machine.is_empty() { "Unknown model" } else { &h.machine }, if h.ram_mb > 0 { format!(", {} MB of memory", h.ram_mb) } else { String::new() })];
            out.extend(h.graphics.iter().cloned());
            if !h.camera.is_empty() {
                out.push(h.camera.clone());
            }
            if !h.mac.is_empty() {
                out.push(h.mac.clone());
            }
            out.extend(h.firmware.iter().cloned());
            if h.window {
                out.push("A desktop window of another computer: no cluster is installed here.".into());
            }
            Ok(out.join("\n"))
        }
        "services" => {
            let s = port.services();
            let mut out = vec![format!("k3s: {}{}", if s.k3s.is_empty() { "Not installed" } else { &s.k3s }, if s.can_change { " (you can start or stop it)" } else { "" })];
            out.extend(s.addons.iter().map(|(n, st)| format!("{n}: {st}")));
            Ok(out.join("\n"))
        }
        "" | "cards" | "software" => {
            let p = port.page();
            let mut out = vec![format!("This machine: {}.{}", p.machine, if p.admin { "" } else { " (read only: you are not an administrator)" })];
            for s in &p.sections {
                out.push(format!("{} (section id {}):", s.title, s.id));
                for card in &s.cards {
                    let mut line = format!("  {}: {} - {}", card.id, card.title, card.chip);
                    if !card.recommended.is_empty() {
                        line.push_str(&format!(" (recommended: {})", card.recommended));
                    }
                    if !card.button.is_empty() {
                        line.push_str(&format!(" [button: {}]", card.button));
                    }
                    if !card.extras.is_empty() {
                        line.push_str(&format!(" [more: {}]", card.extras.iter().map(|e| format!("{} ({})", e.id, e.label)).collect::<Vec<_>>().join(", ")));
                    }
                    out.push(line);
                }
            }
            if p.restart_pending {
                out.push("A restart is wanted to finish a firmware install.".into());
            }
            Ok(out.join("\n"))
        }
        _ => Err("`what` is cards, hardware or services".into()),
    }
}

// ---- Where installs go: the clusters of the person (F-SDK-3404). The page lists them with a mark on the one in use; a choice asks first and is the port's (an administrator's, audited).

impl StoreApp {
    /// Open the page of the clusters (the same as the Choose another cluster button of a card's details).
    pub fn setup_clusters(&mut self) {
        if self.setup.is_none() {
            return self.say(NO_SETUP, false);
        }
        self.choose_cluster();
    }

    /// The Use button of a cluster: a question first, nothing changes before the yes.
    pub fn ask_use_cluster(&mut self, id: &str) {
        let View::SetupClusters(list) = &self.view else { return self.say("Open the clusters page first.", false) };
        let Some(c) = list.iter().find(|c| c.id == id).cloned() else { return self.say("There is no such cluster.", false) };
        if c.active {
            return self.say(format!("Installs already go to {}.", c.name), false);
        }
        let body = format!("Software you install from Setup will be deployed to the {} cluster “{}” instead of the one in use now. Nothing already installed moves. The change is logged.", c.kind, c.name);
        self.dlg = Some(Dialog::ask(A_DIALOG, &format!("Install to “{}” from now on?", c.name), &body, "Use it", false));
        self.confirm = Some(Ask::SetupCluster { id: c.id, name: c.name });
    }

    pub(crate) fn use_cluster_now(&mut self, id: &str, _name: &str) {
        let Some(port) = self.setup.as_mut() else { return };
        let r = port.use_cluster(id);
        let list = port.clusters();
        if !list.is_empty() && matches!(self.view, View::SetupClusters(_)) {
            self.view = View::SetupClusters(list);
        }
        match r {
            Ok(m) => self.say(m, true),
            Err(e) => self.say(e, false),
        }
    }

    pub(crate) fn clusters_event(&mut self, ev: &UiEvent) -> Flow {
        match ev {
            UiEvent::Key(UiKey::Esc | UiKey::Left) | UiEvent::Action(A_BACK) => {
                self.scroll.to_top();
                self.view = View::Browse;
                self.load_setup();
            }
            UiEvent::Action(A_SETUP_MANAGE_CLUSTERS) => {
                if let Some(port) = self.setup.as_mut() {
                    self.request = port.manage_clusters();
                }
            }
            UiEvent::Action(a) if (A_SETUP_USE_CLUSTER..A_SETUP_USE_CLUSTER + MAX_SETUP_CARDS as u32).contains(a) => {
                let id = match &self.view {
                    View::SetupClusters(l) => l.get((*a - A_SETUP_USE_CLUSTER) as usize).map(|c| c.id.clone()),
                    _ => None,
                };
                if let Some(id) = id {
                    self.ask_use_cluster(&id);
                }
            }
            other => {
                self.scroll.event(other);
            }
        }
        Flow::Stay
    }

    pub(crate) fn draw_clusters(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, view_w: f32, list: &[SetupCluster]) -> f32 {
        let gap = m.gap(Space::Sm);
        let mut y = self.flow(c, th, m, 0.0, view_w, &[ButtonSpec::new("Manage clusters...", A_SETUP_MANAGE_CLUSTERS, false)]);
        y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MUTED, TextStyle::Regular, "Software you install from Setup is deployed to the cluster in use. Choosing another one asks first and is logged.") + gap;
        for (i, cl) in list.iter().enumerate().take(MAX_SETUP_CARDS) {
            let gpu = cl.gpu.as_deref().map(|g| format!(" · {g}")).unwrap_or_default();
            let line = format!("{} · {} · {}{}{}", cl.name, cl.kind, cl.state, gpu, if cl.active { " · in use" } else { "" });
            y = para(c, th, m, 0.0, y, view_w, TypeRole::Body, TEXT_MAIN, if cl.active { TextStyle::Bold } else { TextStyle::Regular }, &line);
            if !cl.active {
                y = self.flow(c, th, m, y, view_w, &[ButtonSpec::new(&format!("Use {}", cl.name), A_SETUP_USE_CLUSTER + i as u32, false)]);
            }
            y += gap;
        }
        y
    }
}
