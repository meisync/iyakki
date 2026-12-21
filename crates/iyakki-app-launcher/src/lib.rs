//! LAUNCHER (EXPERIMENTAL, F-MOB-23): the Home of a client that shows SDK apps of an IYAKKI computer, a phone first.
//!
//! It shows the computer's own tiles: the same names, the same icons, the same groups in the same order as the Home on the computer's
//! screen, because the list is handed in by whoever shows this app (the shell makes it from the signed-in person's own Home, see
//! `iyakki-shell::shell_listapp`). There is no second list here. A group is a page; a group with more tiles than fit goes on on the next
//! page; a sweep left or right, the arrow keys or the two buttons turn the page. What waits for the person (the count each app reports,
//! which is where the AI IDE's inbox arrives) is a badge on its tile and one button that goes to the next tile that waits.
//!
//! The app opens nothing itself: a tap is handed back as the tile's key ([`LauncherApp::take_open`]) and the shell opens the app with
//! every check it makes on the computer (the role, hidden apps, the audit). A refusal comes back as a sentence ([`LauncherApp::say`]).
//!
//! No port, no storage, no chat tool of its own: it has no switch or setting (the order and the groups are the computer's Home layout,
//! changed there and by `home_layout_group`). To remove it: delete this crate, its workspace and layer lines and the `home` branch in
//! `shell_listapp.rs`.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{Dir, Gesture, UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::tokens::{Radius, Space};
use iyakki_ui_sdk::widgets;

pub mod chrome;

/// The app id.
pub const ID: &str = "launcher";

const A_PREV: u32 = 10;
const A_NEXT: u32 = 11;
const A_NEEDS: u32 = 12;
/// The action sheet of a tile (F-MOB-90): the dim part behind it and its Cancel close it, item `i` is `A_SHEET_ITEM0 + i`, and the yes of a question is `A_SHEET_YES`.
const A_SHEET_CLOSE: u32 = 20;
const A_SHEET_YES: u32 = 21;
const A_SHEET_ITEM0: u32 = 30;
/// The most items on a sheet, the most detail lines, the most lines of a question.
const MAX_ITEMS: usize = 6;
const MAX_DETAILS: usize = 4;
const MAX_ASK_LINES: usize = 8;
/// The key that opens the sheet of the tile the keyboard is on (the page sends it for the context-menu key and Shift+F10): a private-use character,
/// so it is never a letter somebody typed.
pub const MENU_KEY: char = '\u{E000}';
/// Tile `i` of the page on show is the action `A_TILE0 + i`.
const A_TILE0: u32 = 100;
/// The most tiles on one page and the most columns.
const MAX_PER_PAGE: usize = 60;
const MAX_COLS: usize = 6;
/// A tile is at least this many smallest targets wide; the icon takes this share of its cell and the glyph this share of the icon.
const CELL_TARGETS: f32 = 2.0;
const ICON_SHARE: f32 = 0.62;
const GLYPH_INSET: f32 = 0.2;
const HALF: f32 = 0.5;
/// A count over this is drawn as "99+".
const BADGE_MAX: u32 = 99;
/// The page slides in after a turn exactly as the computer's own Home does (`iyakki-shell::shell_home`: `SLIDE_MS`, the 0.12 of the width and
/// the cubic ease-out are the same three numbers): it starts this share of the width off to the side it came from and settles in this many
/// milliseconds. Time-based, so a slow frame skips ahead instead of stretching the slide.
pub const SLIDE_MS: u64 = 250;
const SLIDE_SHARE: f32 = 0.12;
/// The width of the action sheet in ems of a label (it is never wider than the pane less its margins).
const SHEET_EM: f32 = 26.0;
/// The most lines of a group's note.
const NOTE_LINES: usize = 4;

/// The slide's progress, 0 at the turn to 1 after [`SLIDE_MS`]: ease-out (fast first, settling softly), never backwards, never past 1.
pub fn slide_progress(elapsed_ms: u64) -> f32 {
    let t = (elapsed_ms.min(SLIDE_MS) as f32) / SLIDE_MS as f32;
    1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t)
}

/// One tile of the computer's Home.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct HomeTile {
    /// The computer's own key for the tile (`sys:chat`, `app:calc`): what is handed back on a tap.
    pub key: String,
    pub label: String,
    /// One of the SDK's icon names (`iyakki_ui_sdk::icons::NAMES`); another name draws the label's first letter.
    pub icon: String,
    /// The tile's own colour (alpha 0: the skin's accent).
    pub accent: [u8; 4],
    /// How many things wait for the person in this app (0: no badge).
    pub badge: u32,
    /// The app's status line, for a screen reader.
    pub line: String,
}

/// One group of the computer's Home: a page here.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct HomeGroup {
    pub id: String,
    pub label: String,
    pub tiles: Vec<HomeTile>,
}

/// The computer's Home as data.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct HomeData {
    /// The computer's name.
    pub machine: String,
    pub groups: Vec<HomeGroup>,
}

impl HomeData {
    /// Everything that waits for the person, over all tiles.
    pub fn needs_me(&self) -> u32 {
        self.groups.iter().flat_map(|g| &g.tiles).fold(0u32, |n, t| n.saturating_add(t.badge))
    }

    /// The sentence the Home's button says (F-MOB-196): the same words the phone's inbox uses, from the SDK's one function.
    pub fn waiting_line(&self, at_machine: u32) -> String {
        iyakki_ui_sdk::agentinbox::waiting_phrase(self.needs_me(), at_machine)
    }

    /// A made-up Home for previews and the touch check.
    pub fn demo() -> HomeData {
        let t = |key: &str, label: &str, icon: &str, badge: u32| HomeTile { key: key.into(), label: label.into(), icon: icon.into(), accent: [0; 4], badge, line: String::new() };
        HomeData {
            machine: "Demo computer".into(),
            groups: vec![
                HomeGroup { id: "home".into(), label: "Ask & Create".into(), tiles: vec![t("sys:chat", "CHAT", "chat", 0), t("sys:ai-ide", "AI IDE", "ide", 2), t("sys:tales", "TALES", "tales", 0), t("sys:voice", "VOICE", "mic", 0), t("sys:learn", "LEARN", "learn", 0)] },
                HomeGroup { id: "work".into(), label: "Build".into(), tiles: vec![t("sys:cli", "CLI", "cli", 0), t("sys:edit", "EDIT", "edit", 0), t("sys:files", "FILES", "data", 0), t("sys:git", "GIT", "git", 0)] },
                HomeGroup { id: "web-media".into(), label: "Media".into(), tiles: vec![t("sys:browser", "BROWSER", "browser", 0), t("sys:radio", "RADIO", "radio", 0)] },
            ],
        }
    }
}

/// One step on the action sheet of a tile.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SheetItem {
    /// What is handed back when it is chosen (`forget`, `view:mobile`).
    pub id: String,
    pub label: String,
    /// Drawn in the error colour: a step that destroys something.
    pub danger: bool,
    /// A question to answer first and the label of its yes button: the step is handed back only after the yes.
    pub ask: Option<(String, String)>,
}

impl SheetItem {
    pub fn new(id: &str, label: &str) -> SheetItem {
        SheetItem { id: id.into(), label: label.chars().filter(|c| !c.is_control()).collect(), danger: false, ask: None }
    }
    pub fn danger(mut self) -> SheetItem {
        self.danger = true;
        self
    }
    /// Ask `question` first; its yes button says `yes`, its Cancel does nothing.
    pub fn confirm(mut self, question: &str, yes: &str) -> SheetItem {
        self.ask = Some((question.chars().filter(|c| !c.is_control()).collect(), yes.chars().filter(|c| !c.is_control()).collect()));
        self
    }
}

/// What a long press on a tile opens: a title, a few lines of facts, and the steps.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct TileMenu {
    pub title: String,
    pub lines: Vec<String>,
    pub items: Vec<SheetItem>,
}

/// The sheet that is open: the tile it belongs to and the step being asked about.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Sheet {
    key: String,
    asking: Option<usize>,
}

/// The Home of a client. See the crate text.
pub struct LauncherApp {
    data: HomeData,
    page: usize,
    /// Tiles on one page, from the last frame (the pane's size decides it).
    cap: usize,
    open: Option<String>,
    note: String,
    /// The Home is shown under the top bar of [`chrome::Chrome`], which already names the computer: the head is the group alone (F-MOB-40).
    under_bar: bool,
    /// One quiet sentence for a group (its id, the sentence), drawn under the group's name: what to do on a page that needs a word
    /// ("Connect to a computer": where its code is).
    notes: Vec<(String, String)>,
    /// The page turned a moment ago: the way (true: forward) and the host's clock then. The page slides in from that side.
    slide: Option<(bool, u64)>,
    /// The menus of tiles (the tile's key, its menu), the tiles of the last frame (where, key, action), the open sheet, the step chosen on it
    /// (tile key, step id) and whether it opened since the page was last told (F-MOB-90).
    menus: Vec<(String, TileMenu)>,
    seen: Vec<(Rect, String, u32)>,
    /// The control the keyboard walk was on at the last frame.
    walk_on: Option<u32>,
    sheet: Option<Sheet>,
    picked: Option<(String, String)>,
    sheet_opened: bool,
}

impl LauncherApp {
    pub fn new(data: HomeData) -> LauncherApp {
        LauncherApp { data, page: 0, cap: MAX_PER_PAGE, open: None, note: String::new(), under_bar: false, notes: Vec::new(), slide: None, menus: Vec::new(), seen: Vec::new(), walk_on: None, sheet: None, picked: None, sheet_opened: false }
    }

    /// The Home under the OS top bar ([`chrome::Chrome`]): the bar names the computer, so the head here is the group and the place alone.
    pub fn under_bar(mut self) -> LauncherApp {
        self.under_bar = true;
        self
    }

    /// One quiet sentence under the name of the group `id` (an empty sentence takes it away).
    pub fn set_group_note(&mut self, id: &str, sentence: &str) {
        self.notes.retain(|(g, _)| g != id);
        let clean: String = sentence.chars().filter(|c| !c.is_control()).collect();
        if !clean.is_empty() {
            self.notes.push((id.to_string(), clean));
        }
    }

    /// Give the tile `key` a menu: a long press on it (or the context-menu key with the keyboard on it) opens the sheet. An empty menu takes it away.
    pub fn set_tile_menu(&mut self, key: &str, menu: TileMenu) {
        self.menus.retain(|(k, _)| k != key);
        if !menu.items.is_empty() {
            let clean = |s: &str| -> String { s.chars().filter(|c| !c.is_control()).collect() };
            let menu = TileMenu { title: clean(&menu.title), lines: menu.lines.iter().take(MAX_DETAILS).map(|l| clean(l)).collect(), items: menu.items.into_iter().take(MAX_ITEMS).collect() };
            self.menus.push((key.to_string(), menu));
        }
        self.sheet_still_there();
    }

    /// The key of the tile whose sheet is open.
    pub fn sheet_of(&self) -> Option<String> {
        self.sheet.as_ref().map(|s| s.key.clone())
    }

    /// The step the person chose on a sheet, once: the tile's key and the step's id. A step with a question comes only after its yes.
    pub fn take_picked(&mut self) -> Option<(String, String)> {
        self.picked.take()
    }

    /// True once after a sheet opened (the page gives a short vibration if the phone can).
    pub fn take_sheet_opened(&mut self) -> bool {
        std::mem::take(&mut self.sheet_opened)
    }

    /// A sheet whose tile or menu is gone is closed.
    fn sheet_still_there(&mut self) {
        let keep = self.sheet.as_ref().is_some_and(|s| self.menus.iter().any(|(k, _)| *k == s.key) && self.data.groups.iter().any(|g| g.tiles.iter().any(|t| t.key == s.key)));
        if !keep {
            self.sheet = None;
        }
    }

    fn open_sheet(&mut self, key: &str) -> bool {
        if self.sheet.is_none() && self.menus.iter().any(|(k, _)| k == key) {
            self.sheet = Some(Sheet { key: key.to_string(), asking: None });
            self.sheet_opened = true;
            self.note.clear();
            true
        } else {
            false
        }
    }

    /// Events while a sheet is open: only its own actions and Esc count; the Home under it waits.
    fn sheet_event(&mut self, ev: &UiEvent) {
        let Some(sheet) = self.sheet.clone() else { return };
        let Some(menu) = self.menus.iter().find(|(k, _)| *k == sheet.key).map(|(_, m)| m.clone()) else {
            self.sheet = None;
            return;
        };
        match ev {
            UiEvent::Key(UiKey::Esc) => self.sheet = None,
            UiEvent::Action(A_SHEET_CLOSE) => self.sheet = None,
            UiEvent::Action(A_SHEET_YES) => {
                if let Some(item) = sheet.asking.and_then(|i| menu.items.get(i)) {
                    self.picked = Some((sheet.key.clone(), item.id.clone()));
                    self.sheet = None;
                }
            }
            UiEvent::Action(a) if *a >= A_SHEET_ITEM0 && ((*a - A_SHEET_ITEM0) as usize) < menu.items.len() && sheet.asking.is_none() => {
                let i = (*a - A_SHEET_ITEM0) as usize;
                if menu.items[i].ask.is_some() {
                    self.sheet = Some(Sheet { asking: Some(i), ..sheet });
                } else {
                    self.picked = Some((sheet.key.clone(), menu.items[i].id.clone()));
                    self.sheet = None;
                }
            }
            _ => {}
        }
    }

    /// Go to the first page (the top bar's Home).
    pub fn go_first(&mut self, now_ms: u64) {
        if self.page != 0 {
            self.page = 0;
            self.slide = Some((false, now_ms));
        }
    }

    /// Whether the app asks for frames now (a slide is on): the same answer as `UiApp::wants_frames`, for a host that holds the app by its type.
    pub fn wants_frames_now(&self) -> bool {
        self.slide.is_some()
    }

    /// True while the page is still sliding in at the host's clock `now_ms`.
    pub fn sliding(&self, now_ms: u64) -> bool {
        self.slide.is_some_and(|(_, t0)| now_ms.saturating_sub(t0) < SLIDE_MS)
    }

    /// The note of the group on show, if it has one.
    fn note_here(&self) -> Option<&str> {
        let (gi, _, _) = self.layout().get(self.page).copied()?;
        let id = &self.data.groups.get(gi)?.id;
        self.notes.iter().find(|(g, _)| g == id).map(|(_, s)| s.as_str())
    }

    /// A newer list from the computer. The page on show stays when it still exists.
    pub fn set_data(&mut self, data: HomeData) {
        self.data = data;
        self.page = self.page.min(self.pages() - 1);
        self.sheet_still_there();
    }

    pub fn data(&self) -> &HomeData {
        &self.data
    }

    /// The key of the tile the person tapped, once.
    pub fn take_open(&mut self) -> Option<String> {
        self.open.take()
    }

    /// Show a sentence (why an app did not open) until the person's next action.
    pub fn say(&mut self, sentence: &str) {
        self.note = sentence.chars().filter(|c| !c.is_control()).collect();
    }

    pub fn page(&self) -> usize {
        self.page
    }

    /// The pages at the size of the last frame: each group that has tiles, cut into as many pages as it needs. At least one.
    pub fn pages(&self) -> usize {
        self.layout().len().max(1)
    }

    /// Each page as (group, first tile, tile count).
    fn layout(&self) -> Vec<(usize, usize, usize)> {
        let cap = self.cap.max(1);
        let mut out = Vec::new();
        for (gi, g) in self.data.groups.iter().enumerate() {
            let mut at = 0;
            while at < g.tiles.len() {
                let n = (g.tiles.len() - at).min(cap);
                out.push((gi, at, n));
                at += n;
            }
        }
        out
    }

    fn step(&mut self, forward: bool, now_ms: u64) {
        let last = self.pages() - 1;
        let to = if forward { (self.page + 1).min(last) } else { self.page.saturating_sub(1) };
        if to != self.page {
            self.page = to;
            self.slide = Some((forward, now_ms));
        }
    }

    /// Go to the next page (after this one, then from the start) that has a tile with something waiting.
    fn next_waiting(&mut self) {
        let pages = self.layout();
        let n = pages.len();
        for k in 1..=n {
            let p = (self.page + k) % n;
            let (gi, at, count) = pages[p];
            if self.data.groups[gi].tiles[at..at + count].iter().any(|t| t.badge > 0) {
                self.page = p;
                self.slide = None;
                return;
            }
        }
    }
}

impl UiApp for LauncherApp {
    fn id(&self) -> &'static str {
        ID
    }
    fn title(&self) -> String {
        "Home".into()
    }
    fn hint(&self) -> String {
        "Left Right other page · tap opens · Esc leaves".into()
    }
    /// Tab walks the tiles and the page buttons (the host's focus ring): Home has no key of its own for a tile.
    fn wants_walk(&self) -> bool {
        true
    }
    /// Frames are wanted only while the page slides in.
    fn wants_frames(&self) -> bool {
        self.slide.is_some()
    }
    /// A heartbeat changes the picture only while the page slides in.
    fn changed_by_tick(&self) -> bool {
        self.slide.is_some()
    }
    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        let now = cx.now_ms;
        if self.sheet.is_some() {
            self.sheet_event(ev);
            return Flow::Stay;
        }
        match ev {
            UiEvent::Gesture(Gesture::LongPress { x, y }) => {
                let key = self.seen.iter().find(|(r, _, _)| r.contains(*x, *y)).map(|(_, k, _)| k.clone());
                if let Some(k) = key {
                    self.open_sheet(&k);
                }
            }
            UiEvent::Key(UiKey::Char(MENU_KEY)) => {
                let key = self.walk_on.and_then(|f| self.seen.iter().find(|(_, _, a)| *a == f).map(|(_, k, _)| k.clone()));
                if let Some(k) = key {
                    self.open_sheet(&k);
                }
            }
            UiEvent::Action(a) => {
                self.note.clear();
                match *a {
                    A_PREV => self.step(false, now),
                    A_NEXT => self.step(true, now),
                    A_NEEDS => self.next_waiting(),
                    a if a >= A_TILE0 && ((a - A_TILE0) as usize) < MAX_PER_PAGE => {
                        let i = (a - A_TILE0) as usize;
                        if let Some((gi, at, n)) = self.layout().get(self.page).copied() {
                            if let Some(t) = self.data.groups[gi].tiles[at..at + n].get(i).filter(|t| !t.key.is_empty()) {
                                self.open = Some(t.key.clone());
                            }
                        }
                    }
                    _ => {}
                }
            }
            UiEvent::Gesture(Gesture::Swipe(Dir::Left)) | UiEvent::Key(UiKey::Right) => self.step(true, now),
            UiEvent::Gesture(Gesture::Swipe(Dir::Right)) | UiEvent::Key(UiKey::Left) => self.step(false, now),
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            _ => {}
        }
        Flow::Stay
    }
    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let (th, m) = (cx.colors(), cx.metrics());
        let g = m.gutter();
        let inner_w = (w - CELL_TARGETS * g).max(0.0);
        let gap = m.gap(Space::Sm);
        let needs = self.data.needs_me();
        // the heights of what is above and below the tiles, before anything is drawn: they decide how many tiles fit
        let (title_size, line_size, label_size) = (m.size(TypeRole::Large), m.size(TypeRole::Label), m.size(TypeRole::Small));
        let control_h = m.control_h();
        // the tiles' own measures first: they say how much room a row needs
        let cell_min = CELL_TARGETS * m.min_target();
        let cols = (((inner_w + gap) / (cell_min + gap)).floor() as usize).clamp(1, MAX_COLS);
        let cell_w = (inner_w - gap * (cols as f32 - 1.0)) / cols as f32;
        let label_h = m.leading(label_size);
        let pad = m.gap(Space::Xs);
        let mut icon = (cell_w * ICON_SHARE).min(cell_min);
        let mut cell_h = (icon + label_h + CELL_TARGETS * pad).max(m.min_target());
        let foot_y = h - g - control_h;
        // under the top bar the computer's name is on the bar: the head is the group's line alone
        let title_h = if self.under_bar { m.leading(title_size) + gap } else { m.leading(title_size) + m.leading(line_size) + gap };
        let said_h = if self.note.is_empty() { 0.0 } else { m.leading(label_size) + gap };
        let mut note_lines: Vec<String> = match self.note_here() {
            Some(n) => iyakki_ui_sdk::chatview::wrap(c, label_size, TextStyle::Regular, n, inner_w).into_iter().take(NOTE_LINES).collect(),
            None => Vec::new(),
        };
        let mut show_needs = needs > 0;
        let head_of = |lines: usize, needs_shown: bool| title_h + said_h + if lines > 0 { lines as f32 * m.leading(label_size) + gap } else { 0.0 } + if needs_shown { control_h + gap } else { 0.0 };
        let room_of = |head: f32| foot_y - gap - (g + head);
        // a low pane (a phone held sideways, a large text size): the tiles come first. The one button of what waits gives way when a whole
        // row would not fit under it (the counts stay on the tiles)
        if show_needs && room_of(head_of(0, true)) < cell_h {
            show_needs = false;
        }
        // how many tiles a page holds is decided WITHOUT the group's note, so every page holds the same number and the count of pages
        // does not change from page to page
        let plain_h = room_of(head_of(0, show_needs));
        let mut rows = if plain_h > 0.0 { ((plain_h + gap) / (cell_h + gap)).floor() as usize } else { 0 };
        if rows == 0 && plain_h >= m.min_target() {
            // one row that is lower than a full cell: the icon gives way, the name stays
            rows = 1;
            cell_h = plain_h;
            icon = (cell_h - label_h - CELL_TARGETS * pad).max(0.0);
        }
        self.cap = (cols * rows).clamp(1, MAX_PER_PAGE);
        let pages = self.layout();
        let count = pages.len().max(1);
        self.page = self.page.min(count - 1);
        // the note is drawn only when this page's own tiles still fit under it
        if !note_lines.is_empty() {
            let here = pages.get(self.page).map_or(0, |p| p.2);
            let need_rows = here.div_ceil(cols).max(1) as f32;
            if room_of(head_of(note_lines.len(), show_needs)) < need_rows * cell_h + (need_rows - 1.0) * gap {
                note_lines.clear();
            }
        }
        let head_h = head_of(note_lines.len(), show_needs);
        let grid_top = g + head_h;

        // the slide: how far the page still is from rest (0 when nothing moves or the skin is still), and the end of it
        let moving = iyakki_ui_sdk::motion::moves(th, &m);
        let shift = match self.slide {
            Some((forward, t0)) if moving && cx.now_ms.saturating_sub(t0) < SLIDE_MS => (if forward { 1.0 } else { -1.0 }) * (1.0 - slide_progress(cx.now_ms.saturating_sub(t0))) * SLIDE_SHARE * w,
            Some(_) => {
                self.slide = None;
                0.0
            }
            None => 0.0,
        };

        // the head: the computer (unless the top bar names it), the group, where we are
        let mut y = g;
        let place = format!("{} of {count}", self.page + 1);
        let place_w = c.measure(line_size, &place, TextStyle::Regular);
        if self.under_bar {
            if let Some((gi, _, _)) = pages.get(self.page) {
                let label = fit(c, title_size, &self.data.groups[*gi].label, TextStyle::Bold, (inner_w - place_w - gap).max(0.0));
                c.text(g, y, title_size, th.text, &label, TextStyle::Bold);
            }
            if place_w <= inner_w {
                c.text(g + inner_w - place_w, y + (m.leading(title_size) - m.leading(line_size)).max(0.0) * HALF, line_size, th.muted, &place, TextStyle::Regular);
            }
            y += m.leading(title_size) + gap;
        } else {
            let machine = fit(c, title_size, &self.data.machine, TextStyle::Bold, inner_w);
            c.text(g, y, title_size, th.text, &machine, TextStyle::Bold);
            y += m.leading(title_size);
            if let Some((gi, _, _)) = pages.get(self.page) {
                let label = fit(c, line_size, &self.data.groups[*gi].label, TextStyle::Regular, (inner_w - place_w - gap).max(0.0));
                c.text(g, y, line_size, th.muted, &label, TextStyle::Regular);
            }
            if place_w <= inner_w {
                c.text(g + inner_w - place_w, y, line_size, th.muted, &place, TextStyle::Regular);
            }
            y += m.leading(line_size) + gap;
        }
        if !note_lines.is_empty() {
            for line in &note_lines {
                let shown = fit(c, label_size, line, TextStyle::Regular, inner_w);
                c.text(g, y, label_size, th.muted, &shown, TextStyle::Regular);
                y += m.leading(label_size);
            }
            y += gap;
        }
        if show_needs {
            widgets::button(c, th, &m, Rect::new(g, y, inner_w, control_h), &iyakki_ui_sdk::agentinbox::waiting_phrase(needs, 0), A_NEEDS, true);
            y += control_h + gap;
        }
        if !self.note.is_empty() {
            let note = fit(c, label_size, &self.note, TextStyle::Regular, inner_w);
            c.text(g, y, label_size, th.err, &note, TextStyle::Regular);
        }

        // the tiles of this page
        self.seen.clear();
        self.walk_on = cx.hover.focus;
        match pages.get(self.page).copied() {
            Some((gi, at, n)) if rows > 0 => {
                for (i, t) in self.data.groups[gi].tiles[at..at + n].iter().enumerate() {
                    // the control is where the tile comes to rest; only its picture slides (a finger that lands mid-slide meets the tile it sees settle)
                    let rest = Rect::new(g + (i % cols) as f32 * (cell_w + gap), grid_top + (i / cols) as f32 * (cell_h + gap), cell_w, cell_h);
                    let cell = Rect::new(rest.x + shift, rest.y, cell_w, cell_h);
                    let face = Rect::new(cell.x + (cell_w - icon) * HALF, cell.y + pad, icon, icon);
                    if icon > 0.0 {
                        widgets::surface(c, th, &m, face, th.card, Radius::Lg, false);
                        let ink = if t.accent[3] == 0 { th.accent } else { cx.accent(t.accent).colour };
                        let inset = icon * GLYPH_INSET;
                        let glyph = Rect::new(face.x + inset, face.y + inset, icon - CELL_TARGETS * inset, icon - CELL_TARGETS * inset);
                        if iyakki_ui_sdk::icons::NAMES.contains(&t.icon.as_str()) {
                            c.icon(&t.icon, glyph, ink);
                        } else if let Some(first) = t.label.chars().next() {
                            // a tile without one of our icons (a Store app): its first letter
                            let letter = first.to_uppercase().to_string();
                            let lw = c.measure(title_size, &letter, TextStyle::Bold);
                            c.text(face.x + (icon - lw) * HALF, face.y + (icon - m.leading(title_size)) * HALF, title_size, ink, &letter, TextStyle::Bold);
                        }
                    }
                    if t.badge > 0 {
                        let text = if t.badge > BADGE_MAX { format!("{BADGE_MAX}+") } else { t.badge.to_string() };
                        let size = m.size(TypeRole::Caption);
                        let (bw, bh) = ((c.measure(size, &text, TextStyle::Bold) + CELL_TARGETS * pad).min(cell_w), m.leading(size));
                        let r = Rect::new((face.x + icon - bw * HALF).min(cell.x + cell_w - bw).max(cell.x), cell.y, bw, bh);
                        c.rrect(r, bh * HALF, th.err);
                        c.text(r.x + pad, r.y, size, th.bg_top, &text, TextStyle::Bold);
                    }
                    let name = fit(c, label_size, &t.label, TextStyle::Regular, cell_w);
                    let nw = c.measure(label_size, &name, TextStyle::Regular);
                    c.text(cell.x + (cell_w - nw).max(0.0) * HALF, face.y + icon + pad, label_size, th.text, &name, TextStyle::Regular);
                    let said = if t.label.is_empty() { "App" } else { t.label.as_str() };
                    self.seen.push((rest, t.key.clone(), A_TILE0 + i as u32));
                    // under an open sheet the tiles answer nothing (the sheet's dim part takes the finger)
                    if self.sheet.is_none() {
                        c.hit(rest, Hit::new(A_TILE0 + i as u32, said, Role::Button));
                    }
                }
            }
            Some(_) => {}
            None => {
                let none = fit(c, line_size, "No apps to show here.", TextStyle::Regular, inner_w);
                c.text(g, grid_top, line_size, th.muted, &none, TextStyle::Regular);
            }
        }

        // the foot: the two page buttons and a dot for each page, when there is more than one page and room for them
        if count > 1 && foot_y > grid_top {
            let (prev_w, next_w) = (widgets::button_width(c, &m, "Previous").max(m.min_target()), widgets::button_width(c, &m, "Next").max(m.min_target()));
            if prev_w + next_w + gap <= inner_w {
                widgets::button(c, th, &m, Rect::new(g, foot_y, prev_w, control_h), "Previous", A_PREV, false);
                widgets::button(c, th, &m, Rect::new(g + inner_w - next_w, foot_y, next_w, control_h), "Next", A_NEXT, false);
                let dot = m.gap(Space::Sm);
                let run = count as f32 * dot + (count as f32 - 1.0) * dot;
                let room = inner_w - prev_w - next_w - CELL_TARGETS * gap;
                if run <= room {
                    let mut x = g + prev_w + gap + (room - run) * HALF;
                    for p in 0..count {
                        c.rrect(Rect::new(x, foot_y + (control_h - dot) * HALF, dot, dot), dot * HALF, if p == self.page { th.accent } else { th.border });
                        x += CELL_TARGETS * dot;
                    }
                }
            }
        }
        self.draw_sheet(c, cx);
    }
}

impl LauncherApp {
    /// The action sheet over the pane, at the bottom where a thumb reaches: the dim part behind it (a tap there closes it), the title, a few
    /// facts, one button for each step and Cancel; or, while a step asks, the question with its yes and Cancel. When the pane is low (a phone
    /// held sideways, a large text size) the facts go first, then the buttons go side by side.
    fn draw_sheet(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let Some(sheet) = self.sheet.clone() else { return };
        let Some(menu) = self.menus.iter().find(|(k, _)| *k == sheet.key).map(|(_, m)| m.clone()) else { return };
        let (w, h) = c.size();
        let (th, m) = (cx.colors(), cx.metrics());
        let (g, gap, pad) = (m.gutter(), m.gap(Space::Sm), m.gap(Space::Md));
        let (title_size, label_size) = (m.size(TypeRole::Large), m.size(TypeRole::Label));
        let pw = (w - CELL_TARGETS * g).min(m.em(SHEET_EM)).max(0.0);
        let inner = (pw - CELL_TARGETS * pad).max(0.0);
        let bh = m.control_h();
        let asking = sheet.asking.and_then(|i| menu.items.get(i));
        // what each button says: (label, action, danger, primary)
        let buttons: Vec<(String, u32, bool, bool)> = match asking {
            Some(item) => vec![(item.ask.as_ref().map_or("OK".to_string(), |a| a.1.clone()), A_SHEET_YES, true, false), ("Cancel".to_string(), A_SHEET_CLOSE, false, true)],
            None => menu.items.iter().enumerate().map(|(i, it)| (it.label.clone(), A_SHEET_ITEM0 + i as u32, it.danger, false)).chain(std::iter::once(("Cancel".to_string(), A_SHEET_CLOSE, false, true))).collect(),
        };
        let question: Vec<String> = match asking.and_then(|i| i.ask.as_ref()) {
            Some((q, _)) => iyakki_ui_sdk::chatview::wrap(c, label_size, TextStyle::Regular, q, inner).into_iter().take(MAX_ASK_LINES).collect(),
            None => Vec::new(),
        };
        let facts: Vec<String> = if asking.is_some() { Vec::new() } else { menu.lines.clone() };
        // three tries: facts and one column, facts and two columns, no facts and two columns
        let room = (h - CELL_TARGETS * g).max(0.0);
        let plan = |with_facts: bool, cols: usize| -> f32 {
            let rows = buttons.len().div_ceil(cols);
            let mut y = pad + m.leading(title_size) + gap;
            if with_facts && !facts.is_empty() {
                y += facts.len() as f32 * m.leading(label_size) + gap;
            }
            y += question.len() as f32 * m.leading(label_size) + if question.is_empty() { 0.0 } else { gap };
            y + rows as f32 * bh + (rows as f32 - 1.0) * gap + pad
        };
        let (show_facts, cols) = [(true, 1usize), (true, 2), (false, 2)].into_iter().find(|(f, n)| plan(*f, *n) <= room).unwrap_or((false, 2));
        let total = plan(show_facts, cols).min(room.max(0.0));
        let top = (h - g - total).max(g.min(h));
        let panel = Rect::new((w - pw) * HALF, top, pw, total);
        iyakki_ui_sdk::modal::scrim(c, th, Rect::new(0.0, 0.0, w, h), A_SHEET_CLOSE);
        widgets::surface(c, th, &m, panel, th.card, Radius::Lg, true);
        let mut y = panel.y + pad;
        let title = fit(c, title_size, if menu.title.is_empty() { "Computer" } else { &menu.title }, TextStyle::Bold, inner);
        c.text(panel.x + pad, y, title_size, th.text, &title, TextStyle::Bold);
        y += m.leading(title_size) + gap;
        if show_facts && !facts.is_empty() {
            for f in &facts {
                let line = fit(c, label_size, f, TextStyle::Regular, inner);
                c.text(panel.x + pad, y, label_size, th.muted, &line, TextStyle::Regular);
                y += m.leading(label_size);
            }
            y += gap;
        }
        if !question.is_empty() {
            for q in &question {
                c.text(panel.x + pad, y, label_size, th.text, q, TextStyle::Regular);
                y += m.leading(label_size);
            }
            y += gap;
        }
        let bw = (inner - gap * (cols as f32 - 1.0)) / cols as f32;
        for (i, (label, action, danger, primary)) in buttons.iter().enumerate() {
            let r = Rect::new(panel.x + pad + (i % cols) as f32 * (bw + gap), y + (i / cols) as f32 * (bh + gap), bw, bh);
            let mut spec = widgets::ButtonSpec::new(label, *action, *primary);
            spec.danger = *danger;
            widgets::button_with(c, th, &m, r, &spec);
        }
    }
}

