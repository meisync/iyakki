//! SETTINGS on the UI SDK: the thin host (`docs/development/SDK-MIGRATION-BIG-SCREENS-PLAN.md`, section 2.3). It lists the panels of the area crates in a
//! `TreeView` (an area is a branch, a page a leaf), searches them in a `ListView` over every panel's title, area and keywords, shows the chosen panel
//! beside the list (or instead of it on a narrow screen) and answers the deep links (`open("tab:<id>")`, and the items a panel lists).
//!
//! A page whose area has no panel yet (or a name the host does not know) is listed too: it shows one line, "is not in this version yet",
//! and a button "Open this page" that asks the shell to open the older screen on that page (the request `("settings-classic", "tab:<name>")`; the
//! app id is the shell's and is not shown to the person). The older screen stays
//! the default for everybody who has not chosen the SDK version.
//!
//! The host holds a [`Registry`]: [`SettingsHostApp::new`] gives the frozen one over in-memory fakes (the browser preview, the tests); the shell hands
//! over a registry whose areas have real ports ([`SettingsHostApp::with_registry`]).

use iyakki_settings_panel::Open;
use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{fit, Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::Select;
use iyakki_ui_sdk::scrollarea::OffsetCanvas;
use iyakki_ui_sdk::size::{SizeClass, TypeRole};
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::treeview::{Node, TreeView};
use iyakki_ui_sdk::widgets;

pub mod registry;
pub use registry::{Opened, Registry};

/// The app id the launcher, the dock and the policy know it by.
pub const ID: &str = "settings";
/// One line of key help for the header.
pub const HINT: &str = "Type to search. Enter opens a page. Esc goes back.";
/// The most pages a group shows before its "More (n)" row (the rest of the group sit behind it).
pub const PAGES_BEFORE_MORE: usize = 7;
/// Whether the host can show real pages: it can, over the registry the shell hands it.
pub const READY: bool = true;
/// The request id that asks the shell to open the classic Settings screen (not the SDK one) on a page.
pub const CLASSIC_APP: &str = "settings-classic";

/// Action numbers: the area tree, the search results, the "open in the classic Settings" button. Far above what a panel's page kit uses.
const A_TREE: u32 = 20_000;
const A_CLASSIC: u32 = 22_000;
/// The button that collapses the left list to an icon rail and back.
const A_RAIL: u32 = 21_900;

/// What the right side shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shown {
    Nothing,
    /// A panel of the registry (its index).
    Panel(usize),
    /// A page the classic Settings shows: the item the classic screen is asked to open (`tab:wifi`, `matrix:add`).
    Classic(String),
    /// A page the person's account may not use.
    Hidden(String),
}

/// The host app: the registry, the page the person asked for and the list.
pub struct SettingsHostApp {
    registry: Registry,
    asked: Option<(String, String)>,
    shown: Shown,
    admin: bool,
    cloud: bool,
    tree: TreeView,
    query: String,
    /// The keys go to the page on show (else to the list).
    page_focus: bool,
    /// F-SDK-7521: the search box has the keyboard (true at the start, after a tap, `/`, Esc or a typed letter; Tab leaves it for the host's keyboard walk).
    search_focus: bool,
    /// On a narrow screen: the page is on show, not the list.
    narrow_page: bool,
    /// Where the pointer was last (wide screen): the wheel goes to that side.
    pointer_x: f32,
    /// Side by side with a page open: whether the drag in progress began over the list (it stays with the side it began on).
    drag_left: bool,
    built_for: (bool, bool, usize),
    /// How many pages the list shows for this person (the footer count).
    pages: usize,
    /// The person's choice of the icon rail for the left list (None: the rail while the pane is wide but small, the names otherwise).
    rail: Option<bool>,
    /// Where the person's rail choice is kept between sessions (F-SET-60); none: it lasts while Settings is open.
    rail_pref: Option<Box<dyn RailPref>>,
}

/// The person's choice of the icon rail, kept between sessions (F-SET-60). The real one writes one small file in the person's own app folder
/// (`iyakki-apps`); no core call is added. `None` means the person never chose (the width rule decides).
pub trait RailPref {
    fn load(&mut self) -> Option<bool>;
    fn save(&mut self, rail: bool);
}

/// An in-memory [`RailPref`] for tests; clones share the one value, as two sessions of one person share one file.
#[derive(Clone, Default)]
pub struct MemRailPref(std::rc::Rc<std::cell::Cell<Option<bool>>>);

impl MemRailPref {
    pub fn get(&self) -> Option<bool> {
        self.0.get()
    }
    pub fn put(&self, v: Option<bool>) {
        self.0.set(v);
    }
}

impl RailPref for MemRailPref {
    fn load(&mut self) -> Option<bool> {
        self.0.get()
    }
    fn save(&mut self, rail: bool) {
        self.0.set(Some(rail));
    }
}

impl SettingsHostApp {
    /// Keep the rail choice in `pref`: the saved choice is read now and every later choice is written at once.
    pub fn with_rail_pref(mut self, mut pref: Box<dyn RailPref>) -> SettingsHostApp {
        self.rail = pref.load();
        self.rail_pref = Some(pref);
        self
    }

    /// Side by side with a page open: a long press, a drag or a swipe belongs to the list when it began over the list. A drag stays with the
    /// side it began on, wherever the finger goes. The page gets the rest (and the taps, as before).
    fn gesture_is_left(&mut self, g: &iyakki_ui_sdk::event::Gesture, left_w: f32) -> bool {
        use iyakki_ui_sdk::event::Gesture as G;
        match g {
            G::DragStart { x, .. } => {
                self.drag_left = *x < left_w;
                self.drag_left
            }
            G::LongPress { x, .. } => *x < left_w,
            G::Drag { .. } | G::DragEnd { .. } => self.drag_left,
            _ => false,
        }
    }

    pub fn new() -> SettingsHostApp {
        SettingsHostApp::with_registry(Registry::new())
    }

    /// The host over this registry (the shell's: real ports where an area has them, no panels where it has none).
    pub fn with_registry(registry: Registry) -> SettingsHostApp {
        let mut app = SettingsHostApp {
            registry,
            asked: None,
            shown: Shown::Nothing,
            admin: true,
            cloud: false,
            tree: {
                // the left list is a side navigation as the Ubuntu Settings one is: icons, thin lines between the groups, a rounded highlight
                let mut t = TreeView::new(A_TREE, Select::Single);
                t.side_nav = true;
                t
            },
            query: String::new(),
            page_focus: false,
            search_focus: true,
            narrow_page: false,
            pointer_x: 0.0,
            drag_left: false,
            built_for: (false, false, usize::MAX),
            pages: 0,
            rail: None,
            rail_pref: None,
        };
        app.rebuild();
        app
    }

    /// The same, for the shell's placeholder tile (the maker the shell holds before the person opens it).
    pub fn empty() -> SettingsHostApp {
        SettingsHostApp::new()
    }

    /// Who is looking: an administrator or not, and whether this machine runs in cloud mode (which hides the hardware pages).
    pub fn for_person(mut self, is_admin: bool, cloud_mode: bool) -> SettingsHostApp {
        self.admin = is_admin;
        self.cloud = cloud_mode;
        self.rebuild();
        self
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    /// The panel on show (its index), if any.
    pub fn shown(&self) -> Option<usize> {
        match self.shown {
            Shown::Panel(i) => Some(i),
            _ => None,
        }
    }

    /// The title of the panel at `i` (what the page shows above it; tests and screen readers).
    pub fn panel_title(&self, i: usize) -> String {
        self.registry.panels().get(i).map(|p| p.title()).unwrap_or_default()
    }

    /// What the right side shows.
    pub fn shown_page(&self) -> &Shown {
        &self.shown
    }

    /// The labels the list or the tree shows now (tests and screen readers).
    pub fn listed(&self) -> Vec<String> {
        self.tree.shown()
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    /// Build the left list: one branch per group of [`registry::GROUPS`], in order, each with its pages in the table's order. A group shows
    /// [`PAGES_BEFORE_MORE`] pages and a "More (n)" row for the rest. A panel or page that no group names goes under the group of its area.
    fn rebuild(&mut self) {
        self.built_for = (self.admin, self.cloud, self.registry.panels().len());
        let visible = self.registry.visible(self.admin, self.cloud);
        let mut groups: Vec<Vec<Node>> = registry::GROUPS.iter().map(|_| Vec::new()).collect();
        let mut placed = vec![false; self.registry.panels().len()];
        for (gi, (name, names)) in registry::GROUPS.iter().enumerate() {
            for page in names.iter() {
                if let Some(n) = self.entry(page, name, &visible, &mut placed) {
                    groups[gi].push(n);
                }
            }
        }
        // a panel no group names (none today: a test checks it), and a declared page no group names, go under their area's group
        for i in 0..self.registry.panels().len() {
            if visible.contains(&i) && !placed[i] {
                let gi = self.fallback_group(self.registry.panels()[i].area());
                groups[gi].push(self.panel_entry(i, registry::GROUPS[gi].0));
            }
        }
        for a in self.registry.areas() {
            for page in a.pages.iter() {
                if registry::group_of(page).is_none() && self.registry.find(page).is_none() {
                    let gi = self.fallback_group(a.area);
                    groups[gi].push(self.page_entry(page, registry::GROUPS[gi].0));
                }
            }
        }
        let mut roots = Vec::new();
        let mut pages = 0usize;
        for (gi, kids) in groups.into_iter().enumerate() {
            if kids.is_empty() {
                continue;
            }
            pages += kids.len();
            let name = registry::GROUPS[gi].0;
            roots.push(Node::branch(&format!("group:{name}"), name, kids).with_limit(PAGES_BEFORE_MORE));
        }
        self.pages = pages;
        self.tree.set_roots(roots);
        self.tree.expand_all();
        self.tree.cursor_to_first_leaf();
    }

    /// The list entry of one page of a group: its panel when it has one (none when the person may not use it), or its line when its area
    /// declares it and has no panel yet (none when nothing declares it). Marks the panel as placed.
    fn entry(&self, page: &str, group: &str, visible: &[usize], placed: &mut [bool]) -> Option<Node> {
        match self.registry.find(page) {
            Some(i) => {
                placed[i] = true;
                visible.contains(&i).then(|| self.panel_entry(i, group))
            }
            None => self.registry.is_declared(page).then(|| self.page_entry(page, group)),
        }
    }

    fn panel_entry(&self, i: usize, group: &str) -> Node {
        let p = &self.registry.panels()[i];
        Node::leaf(p.id(), &p.title()).with_icon(&self.icon_for(p.id())).with_keywords(&format!("{group} {} {}", area_label(p.area()), p.keywords()))
    }

    fn page_entry(&self, page: &str, group: &str) -> Node {
        let area = self.registry.areas().iter().find(|a| a.pages.contains(&page)).map_or("", |a| a.area);
        Node::leaf(page, &self.registry.page_title(page)).with_icon(&self.icon_for(page)).with_keywords(&format!("{group} {} {}", area_label(area), self.registry.page_keywords(page)))
    }

    /// The icon of a page: the table's, else the one of the page a panel's alias names, else the generic page icon.
    fn icon_for(&self, page: &str) -> String {
        registry::icon_of(page).or_else(|| self.registry.find(page).and_then(|i| registry::icon_of(self.registry.panels()[i].id()))).unwrap_or("settings").to_string()
    }

    /// The group a page of this area goes under when no group names it: the group of the area's first page that a group names, else the last.
    fn fallback_group(&self, area: &str) -> usize {
        let pages: &[&str] = self.registry.areas().iter().find(|a| a.area == area).map_or(&[], |a| a.pages);
        pages.iter().find_map(|p| registry::GROUPS.iter().position(|(_, names)| names.contains(p))).unwrap_or(registry::GROUPS.len() - 1)
    }

    /// The node of the list that is the page on show (its id), or None when no page is on show.
    fn in_use(&self) -> Option<String> {
        match &self.shown {
            Shown::Panel(i) => self.registry.panels().get(*i).map(|p| p.id().to_string()),
            Shown::Classic(item) => Some(item.strip_prefix("tab:").unwrap_or(item).to_string()),
            _ => None,
        }
    }

    /// Open the page `id` (a panel id or alias, or a declared page): its panel, or the classic line.
    fn open_page(&mut self, id: &str) {
        self.open_req(&Open::Tab(id.to_string()));
    }

    fn open_req(&mut self, req: &Open) {
        let item = match req {
            Open::Tab(id) => format!("tab:{id}"),
            Open::Item(i) => i.clone(),
            // another app: the shell opens it; the page on show stays
            Open::App(..) => {
                self.asked = Some(req.request());
                return;
            }
        };
        self.shown = match self.registry.open(req) {
            Opened::Panel(i) => {
                if self.registry.visible(self.admin, self.cloud).contains(&i) {
                    Shown::Panel(i)
                } else {
                    Shown::Hidden(self.registry.panels()[i].title())
                }
            }
            Opened::Declared(_) | Opened::Unknown => Shown::Classic(item),
        };
        self.page_focus = true;
        self.narrow_page = true;
        let id = self.in_use();
        self.tree.set_in_use(id.as_deref());
    }

    /// What the person did in the list or the tree: a page was chosen, or the search text changed.
    fn after_left(&mut self) {
        // the search text lives in the tree: a matching page keeps the area it sits under on the screen
        self.query = self.tree.pick.filter().to_string();
        if let Some(id) = self.tree.take_activated() {
            if let Some(group) = id.strip_prefix("group:") {
                self.tree.expand(&format!("group:{group}"));
            } else {
                self.open_page(&id);
            }
        }
    }

    /// Whether the left list is the icon rail: the person's choice, else while the pane is wide but small (the page gets the room).
    fn rail_on(&self, w: f32) -> bool {
        self.rail.unwrap_or(w < 720.0)
    }

    /// The height of the page's own title row above the panel (the panel is drawn that far below the top of the right side, through an offset canvas): the draw and the
    /// pointer events of the page both use it, so a place the page is told is a place in its own drawing (KI-42700: the slider tracks were missed by that much).
    fn page_head(m: &iyakki_ui_sdk::size::Metrics) -> f32 {
        let g = m.gutter();
        let size = m.size(TypeRole::Title);
        g + m.leading(size) + m.gap(Space::Sm)
    }

    fn left_width(&self, w: f32, em: f32) -> f32 {
        if self.rail_on(w) {
            (em * 4.2).max(60.0)
        } else {
            (w * 0.32).clamp(220.0, 360.0)
        }
    }

    fn wide(cx: &UiCx) -> bool {
        cx.size_class() != SizeClass::Compact
    }
}

impl Default for SettingsHostApp {
    fn default() -> Self {
        SettingsHostApp::new()
    }
}

/// "firewall-shares" as "Firewall shares".
fn area_label(area: &str) -> String {
    pretty(area)
}

pub(crate) fn pretty(name: &str) -> String {
    let t = name.replace(['-', '_'], " ");
    let mut c = t.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

impl UiApp for SettingsHostApp {
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Settings".to_string()
    }

    fn hint(&self) -> String {
        HINT.to_string()
    }

    /// KI-26600: the title of the page on show (what `iyakki dev state` calls `page`); empty while no page is open. A page the account may not use is
    /// not named (the screen says it is not offered, and the name would tell what the account cannot see).
    fn page(&self) -> String {
        match &self.shown {
            Shown::Panel(i) => self.registry.panels().get(*i).map(|p| p.title()).unwrap_or_default(),
            Shown::Classic(item) => self.registry.page_title(item.strip_prefix("tab:").unwrap_or(item)),
            Shown::Nothing | Shown::Hidden(_) => String::new(),
        }
    }

    /// F-SDK-7521: the search box has the keyboard, or a page has the keys (its own fields and keys); otherwise the host's walk does (Tab leaves the search).
    /// F-SDK-7495: F6 and Ctrl+Tab walk the buttons (the plain Tab belongs to the field or the page here).
    fn wants_walk_keys(&self) -> bool {
        true
    }

    fn wants_keyboard(&self) -> bool {
        self.search_focus || (self.page_focus && matches!(self.shown, Shown::Panel(_)))
    }

    /// F-SDK-7521: the host's keyboard walk (F-SDK-284) over the buttons of the screen, offered while the search box and the page do not have the keyboard.
    fn wants_walk(&self) -> bool {
        true
    }

    /// Home, End, Page Up and Page Down walk the areas tree and the search results.
    fn wants_all_keys(&self) -> bool {
        true
    }

    /// The host needs to know where the pointer is: the wheel scrolls the list under it, not the page that has the keys (KI-1057).
    fn wants_hover(&self) -> bool {
        true
    }

    /// A finger drags the areas tree and the search results (and a page's lists).
    fn wants_touch(&self) -> bool {
        true
    }
    /// F-SDK-740 (lane W6-1): a fast lift of a finger's drag over the page or the list goes on for a while.
    fn wants_fling(&self) -> bool {
        true
    }

    fn open_item(&mut self, item: &str) {
        if let Some(req) = Open::parse(item) {
            self.open_req(&req);
        }
    }

    /// The tools of the host: find a page by a word, open a page, and say what needs attention (the Overview's list). None of them changes a setting.
    fn tool_specs(&self) -> Vec<ToolSpec> {
        let mut specs = vec![
            ToolSpec::new("settings_search","Find Settings pages by a word or two (the title, the area or the words a page is known by). Says each page's id, title and area. Changes nothing.", r#"{"type":"object","properties":{"query":{"type":"string"}},"required":["query"]}"#, false),
            ToolSpec::new("settings_page_open", "Show one Settings page on the person's screen by its id (such as firewall, sound, time). Changes nothing but what is shown.", r#"{"type":"object","properties":{"page":{"type":"string"}},"required":["page"]}"#, false),
            ToolSpec::new("settings_attention_status", "Say what needs attention in Settings now and which page fixes each. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
        ];
        // F-SDK-2900: the tools of the page on show (its own words and its own approvals) come after the host's, and go when another page is shown.
        if let Shown::Panel(i) = self.shown {
            if let Some(p) = self.registry.panels().get(i).filter(|p| p.runs_tools()) {
                specs.extend(p.tool_specs());
            }
        }
        specs
    }

    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let args = Args::parse(args_json)?;
        match tool {
            "settings_search" => {
                let q = args.str("query").unwrap_or("").trim().to_string();
                if q.is_empty() {
                    return Err("Say a word to look for.".into());
                }
                let visible = self.registry.visible(self.admin, self.cloud);
                let mut found: Vec<String> = self.registry.search(&q).into_iter().filter(|i| visible.contains(i)).map(|i| {
                    let p = &self.registry.panels()[i];
                    format!("{} ({}, {})", p.id(), p.title(), registry::group_of(p.id()).unwrap_or(""))
                }).collect();
                let words: Vec<String> = q.split_whitespace().map(|w| w.to_lowercase()).collect();
                for a in self.registry.areas() {
                    for page in a.pages {
                        if self.registry.find(page).is_some() {
                            continue;
                        }
                        let hay = format!("{} {} {}", self.registry.page_title(page), area_label(a.area), self.registry.page_keywords(page)).to_lowercase();
                        if words.iter().all(|w| hay.contains(w.as_str())) {
                            found.push(format!("{page} ({}, {})", self.registry.page_title(page), registry::group_of(page).unwrap_or("")));
                        }
                    }
                }
                Ok(if found.is_empty() { format!("No Settings page matches \u{201C}{q}\u{201D}.") } else { format!("{} page(s): {}.", found.len(), found.join("; ")) })
            }
            "settings_page_open" => {
                let page = args.str("page").unwrap_or("").trim().trim_start_matches("tab:").to_string();
                if page.is_empty() {
                    return Err("Say the id of the page to open.".into());
                }
                if self.registry.find(&page).is_none() && !self.registry.declared_pages().contains(&page.as_str()) {
                    return Err(format!("There is no Settings page with the id {page}; settings_search finds ids."));
                }
                self.open_page(&page);
                Ok(match &self.shown {
                    Shown::Panel(i) => format!("Opened {}.", self.registry.panels()[*i].title()),
                    Shown::Hidden(t) => format!("{t} is not offered to this account, so it was not opened."),
                    _ => format!("{} is not in this version yet.", self.registry.page_title(&page)),
                })
            }
            "settings_attention_status" => match self.registry.find("overview").and_then(|i| self.registry.panels()[i].summary()) {
                Some(s) => Ok(s),
                None => Err("The Overview is not listed here.".into()),
            },
            // F-SDK-2900: a name that is not the host's goes to the page on show, if it offers that tool (a tool of a page that is not shown is refused)
            other => {
                if let Shown::Panel(i) = self.shown {
                    if let Some(p) = self.registry.panels_mut().get_mut(i).filter(|p| p.runs_tools()) {
                        if p.tool_specs().iter().any(|t| t.name == other) {
                            return p.run_tool(other, args_json);
                        }
                    }
                }
                Err(format!("this app has no tool {other}"))
            }
        }
    }

    fn take_request(&mut self) -> Option<(String, String)> {
        // a panel that wants another page asks the host with an `Open`
        if let Shown::Panel(i) = self.shown {
            if let Some(open) = self.registry.panels_mut().get_mut(i).and_then(|p| p.take_open()) {
                self.open_req(&open);
            }
        }
        self.asked.take()
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        let wide = Self::wide(cx);
        let left_w = self.left_width(cx.pane().w, cx.metrics().em(1.0));
        let on_page = |s: &SettingsHostApp| s.page_focus && matches!(s.shown, Shown::Panel(_));
        if let UiEvent::Pointer(p) = ev {
            self.pointer_x = p.x; // where the wheel is aimed, whichever page is shown
        }
        match ev {
            UiEvent::Action(a) if *a == A_RAIL => {
                let on = !self.rail_on(cx.pane().w);
                self.rail = Some(on);
                if let Some(p) = self.rail_pref.as_mut() {
                    p.save(on);
                }
                Flow::Stay
            }
            UiEvent::Action(a) if *a == A_CLASSIC => {
                if let Shown::Classic(item) = &self.shown {
                    self.asked = Some((CLASSIC_APP.to_string(), item.clone()));
                }
                Flow::Stay
            }
            UiEvent::Action(a) if self.tree.owns(*a) => {
                self.page_focus = false;
                self.search_focus = true; // a tap on the list or the search box: typing is a search again
                self.tree.action(*a);
                self.after_left();
                Flow::Stay
            }
            // F-SDK-7521: Tab leaves the search box (the host's walk takes the next Tab); Esc returns to it before it leaves Settings
            UiEvent::Key(UiKey::Tab) if self.search_focus && !on_page(self) => {
                self.search_focus = false;
                Flow::Stay
            }
            UiEvent::Key(UiKey::Esc) if !on_page(self) && !self.search_focus => {
                self.search_focus = true;
                Flow::Stay
            }
            UiEvent::Key(UiKey::Esc) if !on_page(self) => {
                if self.shown != Shown::Nothing && self.narrow_page && !wide {
                    self.narrow_page = false;
                    return Flow::Stay;
                }
                if !self.query.is_empty() {
                    self.tree.set_filter("");
                    self.after_left();
                    return Flow::Stay;
                }
                Flow::Back
            }
            UiEvent::Key(UiKey::Enter) if matches!(self.shown, Shown::Classic(_)) && self.page_focus => {
                if let Shown::Classic(item) = &self.shown {
                    self.asked = Some((CLASSIC_APP.to_string(), item.clone()));
                }
                Flow::Stay
            }
            // F-SDK-7521: `/` gives the keyboard back to the search without typing a slash
            UiEvent::Text(t) if !on_page(self) && !self.search_focus && t == "/" => {
                self.search_focus = true;
                Flow::Stay
            }
            UiEvent::Text(t) if !on_page(self) => {
                self.page_focus = false;
                self.search_focus = true; // a letter typed while the walk had the keyboard is not lost: it is a search
                self.tree.text(t);
                self.tree.cursor_to_first_leaf();
                self.after_left();
                Flow::Stay
            }
            UiEvent::Key(k) if !on_page(self) => {
                let used = self.tree.key(*k);
                if used {
                    self.after_left();
                }
                Flow::Stay
            }
            // side by side the wheel follows the pointer: over the list it scrolls the list even while the page has the keys
            UiEvent::Wheel(n) if !wide && !self.narrow_page || wide && self.pointer_x < left_w => {
                self.tree.wheel(*n);
                Flow::Stay
            }
            UiEvent::Gesture(g) if (!wide && !self.narrow_page) || (wide && (self.shown == Shown::Nothing || self.gesture_is_left(g, left_w))) => {
                let used = self.tree.gesture(g);
                let _ = used;
                Flow::Stay
            }
            other => {
                // everything else is the page's: shifted by the width of the list when the two sit side by side
                let Shown::Panel(i) = self.shown else { return Flow::Stay };
                if !wide && !self.narrow_page {
                    return Flow::Stay;
                }
                // the page is drawn right of the list (when they sit side by side) and below its own title row: a place the page is told is shifted by both
                let (dx, dy) = (if wide { left_w } else { 0.0 }, Self::page_head(&cx.metrics()));
                let shifted = match other {
                    UiEvent::Pointer(p) => {
                        let mut p = *p;
                        p.x -= dx;
                        p.y -= dy;
                        UiEvent::Pointer(p)
                    }
                    UiEvent::Gesture(iyakki_ui_sdk::event::Gesture::Tap { x, y }) => UiEvent::Gesture(iyakki_ui_sdk::event::Gesture::Tap { x: x - dx, y: y - dy }),
                    UiEvent::Gesture(iyakki_ui_sdk::event::Gesture::LongPress { x, y }) => UiEvent::Gesture(iyakki_ui_sdk::event::Gesture::LongPress { x: x - dx, y: y - dy }),
                    UiEvent::Gesture(iyakki_ui_sdk::event::Gesture::DragStart { x, y }) => UiEvent::Gesture(iyakki_ui_sdk::event::Gesture::DragStart { x: x - dx, y: y - dy }),
                    e => e.clone(),
                };
                // a tap in the page gives the page the keys (KI-13403: after the list had them, Esc in a page's open dialog left Settings instead of closing the dialog)
                // (KI-15201: a button of the page that reaches the host as an action, `dev input click` or a key on a focused button, gives the keys to the page as well)
                if matches!(other, UiEvent::Gesture(iyakki_ui_sdk::event::Gesture::Tap { .. }) | UiEvent::Action(_)) {
                    self.page_focus = true;
                    self.search_focus = false;
                }
                let Some(panel) = self.registry.panels_mut().get_mut(i) else { return Flow::Stay };
                match panel.event(&shifted, cx) {
                    Flow::Back => {
                        // the page's own Esc: back to the list
                        self.page_focus = false;
                        if !wide {
                            self.narrow_page = false;
                        }
                        Flow::Stay
                    }
                    f => f,
                }
            }
        }
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        if self.built_for.2 != self.registry.panels().len() {
            self.rebuild();
        }
        // the footer counts the pages: all of them, or the matching ones while searching; the page on show is listed even behind More
        let id = self.in_use();
        self.tree.set_in_use(id.as_deref());
        let matching = self.tree.rows().iter().filter(|r| r.branch.is_none() && !r.more).count();
        self.tree.foot_text = Some(if self.tree.pick.filter().is_empty() { format!("{} pages", self.pages) } else { format!("{matching} of {} pages", self.pages) });
        let (w, h) = canvas.size();
        let th = cx.colors();
        let m = cx.metrics();
        canvas.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        let wide = Self::wide(cx);
        let gap = m.gap(Space::Md);
        let (left, right) = if wide {
            let lw = self.left_width(w, m.em(1.0));
            // the one button that collapses the list to the icon rail (and back) sits above the list
            let bh = m.min_target();
            let rail = self.rail_on(w);
            let br = Rect::new(gap, gap, lw - gap, bh);
            canvas.rrect(br, m.radius(iyakki_ui_sdk::tokens::Radius::Sm), th.card);
            let glyph = if rail { "\u{00bb}" } else { "\u{00ab}" };
            let label = if rail { "Show page names" } else { "Collapse the list" };
            let size = m.size(TypeRole::Label);
            let text = if rail { glyph.to_string() } else { format!("{glyph}  {label}") };
            let tw = canvas.measure(size, &text, TextStyle::Bold).min(br.w);
            canvas.text(br.x + (br.w - tw) / 2.0, br.y + (br.h - size) / 2.0, size, th.text, &text, TextStyle::Bold);
            canvas.hit(br, iyakki_ui_sdk::canvas::Hit::new(A_RAIL, label, iyakki_ui_sdk::canvas::Role::Button));
            (Some(Rect::new(gap, gap + bh + gap, lw - gap, (h - 3.0 * gap - bh).max(0.0))), Some(Rect::new(lw, 0.0, w - lw, h)))
        } else if self.narrow_page {
            (None, Some(Rect::new(0.0, 0.0, w, h)))
        } else {
            (Some(Rect::new(gap, gap, w - 2.0 * gap, h - 2.0 * gap)), None)
        };
        if let Some(r) = left {
            self.tree.draw(canvas, th, &m, r);
        }
        let Some(r) = right else { return };
        match self.shown.clone() {
            Shown::Nothing => {
                let g = m.gutter();
                let size = m.size(TypeRole::Body);
                let line = fit(canvas, size, "Choose a page on the left.", TextStyle::Regular, (r.w - 2.0 * g).max(0.0));
                canvas.text(r.x + g, r.y + g, size, th.muted, &line, TextStyle::Regular);
            }
            Shown::Classic(item) => {
                let g = m.gutter();
                let size = m.size(TypeRole::Body);
                let name = item.strip_prefix("tab:").map_or_else(|| item.clone(), |n| self.registry.page_title(n));
                let text = format!("{name} is not in this version yet.");
                let line = fit(canvas, size, &text, TextStyle::Regular, (r.w - 2.0 * g).max(0.0));
                canvas.text(r.x + g, r.y + g, size, th.text, &line, TextStyle::Regular);
                let b = Rect::new(r.x + g, r.y + g + size * 2.5, (r.w - 2.0 * g).min(320.0), m.min_target());
                widgets::button(canvas, th, &m, b, "Open this page", A_CLASSIC, true);
            }
            Shown::Hidden(title) => {
                let g = m.gutter();
                let size = m.size(TypeRole::Body);
                let line = fit(canvas, size, &format!("{title} is not available for your account on this computer."), TextStyle::Regular, (r.w - 2.0 * g).max(0.0));
                canvas.text(r.x + g, r.y + g, size, th.muted, &line, TextStyle::Regular);
            }
            Shown::Panel(i) => {
                let Some(panel) = self.registry.panels_mut().get_mut(i) else { return };
                // the page's own title above the panel, with room above it (a panel draws from its own top edge, flush with the bar)
                let g = m.gutter();
                let size = m.size(TypeRole::Title);
                let head = Self::page_head(&m);
                let title = panel.title();
                let line = fit(canvas, size, &title, TextStyle::Bold, (r.w - 2.0 * g).max(0.0));
                canvas.text(r.x + g, r.y + g, size, th.text, &line, TextStyle::Bold);
                let body = Rect::new(r.x, r.y + head, r.w, (r.h - head).max(0.0));
                canvas.clipped(body, &mut |c| {
                    let mut sub = OffsetCanvas { inner: c, dx: body.x, dy: body.y, w: body.w, h: body.h };
                    panel.view(&mut sub, cx);
                });
            }
        }
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_s7;
#[cfg(test)]
mod tests_dialogs;
#[cfg(test)]
mod tests_walk;
#[cfg(test)]
mod tests_nav;
#[cfg(test)]
mod tests_sweep;
#[cfg(test)]
mod tests_shots;
