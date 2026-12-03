//! FILES: the one Files app for every place files live (F-SDK-5900), first two slices. WHAT: a strip of places (the person's own files first, then each connector the person
//! switched on: a host computer, a server, object storage, a cloud drive), and under it the place that is chosen. The person's own files are the SDK's `FilesView` (the whole
//! Files tile: folders, preview, new folder, rename, delete with the core's question). Any other place shows its consent card first (what the app may reach, in plain words, and
//! Allow or Not now); once allowed it lists its folders and files with Up, and a folder opens on a tap. Nothing here reaches a machine, a network or a token: every place is a
//! [`iyakki_ui_sdk::places::PlaceConnector`] the host hands in (a vendor connector is one more implementation, parked), and the person's own files are a `FilesPort`.
//! Keys: `1` to `9` choose a place, Up and Down move in a place's list, Enter opens, Backspace or Esc goes up and then leaves. Chat tools: `files_places` (free) lists the places and
//! their state; `files_place_allow` (asks) says yes on a place's consent card.
//! NOT yet (the next slices of F-SDK-5900, in the row): copy and move between two places with a progress job, share, search, the host and remote and object-storage places as
//! connectors, and removing the three older apps. HOW to remove: delete this crate and its lines in the workspace `Cargo.toml` and `dist/scripts/crate-layers.txt`.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{fit, Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::files::{join, parent, FilesPort};
use iyakki_ui_sdk::filesview::FilesView;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::listview::{Item, ListView, Select};
use iyakki_ui_sdk::places::{Place, PlaceConnector, PlaceState, Places, SharedFiles};
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::toolargs::Args;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets::{self, ButtonSpec};
use iyakki_ui_sdk::cards::{progress_bar, Tone};

use transfer::{Ctx, Job, Plan};

/// The app id the dock, the launcher and the policy use.
pub const ID: &str = "files";
/// The most places the strip carries (the rest are reached by the keys and the chat tool).
pub const MAX_PLACES: usize = 16;

const A_PLACE: u32 = 10;
const A_ALLOW: u32 = 40;
const A_NOT_NOW: u32 = 41;
const A_UP: u32 = 42;
const A_COPY: u32 = 43;
const A_MOVE: u32 = 44;
const A_PASTE: u32 = 45;
const A_SHARE: u32 = 46;
const A_SEARCH: u32 = 47;
const A_YES: u32 = 48;
const A_NO: u32 = 49;
/// The most steps of a job done in one tick (the window keeps answering between ticks).
const STEPS_PER_TICK: usize = 8;
const A_LIST: u32 = 200;
const A_OWN: u32 = 2000;

pub struct FilesApp {
    places: Places,
    own: FilesView,
    /// The chosen place (index in [`Places::list`]; 0 is the person's own files).
    sel: usize,
    /// The folder open in a connector place.
    dir: String,
    list: ListView,
    /// What the last action did or why not, in a sentence.
    note: Option<(String, bool)>,
    /// The person's own files, as the transfer calls need them.
    shared: SharedFiles,
    /// What Copy or Move marked: (place id, path, is a move).
    clip: Option<(String, String, bool)>,
    /// The plan waiting for the person's Yes or No.
    question: Option<Plan>,
    job: Option<Job>,
    /// A search: the text typed so far, whether it is being typed, and the paths found (shown in the list).
    search: Option<Search>,
}

struct Search {
    typing: bool,
    text: String,
    found: bool,
}

impl FilesApp {
    /// The app over the person's own files and the connectors that are switched on.
    pub fn new(own: Box<dyn FilesPort>, connectors: Vec<Box<dyn PlaceConnector>>) -> FilesApp {
        let shared = SharedFiles::new(own);
        let mut places = Places::new(Box::new(shared.clone()));
        let mut note = None;
        for c in connectors.into_iter().take(MAX_PLACES - 1) {
            if !places.add(c) {
                note = Some(("A place with the same name was left out.".to_string(), false));
            }
        }
        let mut list = ListView::new(A_LIST, Select::Single);
        list.pick.searchable = false;
        FilesApp { places, own: FilesView::new(Box::new(shared.clone()), A_OWN), sel: 0, dir: String::new(), list, note, shared, clip: None, question: None, job: None, search: None }
    }

    /// The app before the core answers (the launcher's first frame): My files with nothing behind them.
    pub fn empty() -> FilesApp {
        FilesApp::new(Box::new(iyakki_ui_sdk::files::MemFiles::unavailable()), Vec::new())
    }

    /// The names of the places, in the order of the strip.
    pub fn place_names(&self) -> Vec<String> {
        self.places.list().into_iter().map(|p| p.name).collect()
    }

    /// The chosen place.
    pub fn chosen(&self) -> Place {
        self.places.list().into_iter().nth(self.sel).expect("the own files are always there")
    }

    /// The folder open in the chosen place (`""` is its top; always `""` for the person's own files, which keep their own folder).
    pub fn folder(&self) -> &str {
        &self.dir
    }

    pub fn note(&self) -> Option<&(String, bool)> {
        self.note.as_ref()
    }

    /// The names the list of the chosen connector place shows.
    pub fn names(&self) -> Vec<String> {
        self.list.items().iter().map(|i| i.label.clone()).collect()
    }

    pub fn own_view(&self) -> &FilesView {
        &self.own
    }

    fn say(&mut self, t: impl Into<String>, ok: bool) {
        self.note = Some((t.into(), ok));
    }

    /// The plan that waits for the person's Yes or No.
    pub fn question(&self) -> Option<&Plan> {
        self.question.as_ref()
    }

    /// A copy or move is running.
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// The place and folder the person is looking at.
    fn here(&self) -> (String, String) {
        if self.sel == 0 {
            ("own".to_string(), self.own.dir.clone())
        } else {
            (self.chosen().id, self.dir.clone())
        }
    }

    /// The place and path of the entry the person picked (the selected row of My files, the cursor row of a connector list or of the search results).
    fn selection(&self) -> Option<(String, String)> {
        if self.sel == 0 && !self.found() {
            return self.own.selected_path().map(|p| ("own".to_string(), p));
        }
        let id = self.list.cursor_id()?;
        let place = if self.sel == 0 { "own".to_string() } else { self.chosen().id };
        let path = if let Some(p) = id.strip_prefix("s:") {
            p.to_string()
        } else {
            join(&self.dir, id.split_once(':')?.1)
        };
        Some((place, path))
    }

    fn found(&self) -> bool {
        self.search.as_ref().is_some_and(|s| s.found)
    }

    /// Mark the picked entry for a copy or a move.
    fn mark(&mut self, mv: bool) {
        match self.selection() {
            Some((place, path)) => {
                let name = path.rsplit('/').next().unwrap_or(&path).to_string();
                self.say(format!("{} marked for {}. Open the place and folder it should go to, then press Paste here.", name, if mv { "a move" } else { "a copy" }), true);
                self.clip = Some((place, path, mv));
            }
            None => self.say("Pick a file or folder first.", false),
        }
    }

    /// Plan the paste of the mark into the folder the person is looking at; the plan becomes the question.
    fn paste(&mut self) {
        let Some((from, path, mv)) = self.clip.clone() else { return };
        let (to, dir) = self.here();
        let planned = plan_in(&mut self.places, &mut self.shared, &from, &path, &to, &dir, mv);
        match planned {
            Ok(p) => {
                self.question = Some(p);
                self.note = None;
            }
            Err(e) => self.say(e, false),
        }
    }

    fn answer(&mut self, yes: bool) {
        let Some(plan) = self.question.take() else { return };
        if yes {
            self.job = Some(Job::new(plan));
        } else {
            self.say("Nothing was copied: you said no.", true);
        }
    }

    /// A few steps of the running job; at its end the sentence, and the lists read again.
    fn run_job(&mut self) {
        let Some(mut job) = self.job.take() else { return };
        for _ in 0..STEPS_PER_TICK {
            if job.finished() {
                break;
            }
            job.step(&mut Ctx { places: &mut self.places, own: &mut self.shared });
        }
        if job.finished() {
            let ok = job.error().is_none();
            self.say(job.summary(), ok);
            if ok && job.plan().mv {
                self.clip = None;
            }
            self.own.reload();
            self.refill();
        } else {
            self.job = Some(job);
        }
    }

    fn share_picked(&mut self) {
        match self.selection() {
            Some((place, path)) => match transfer::share(&mut Ctx { places: &mut self.places, own: &mut self.shared }, &place, &path) {
                Ok(link) => self.say(format!("Link for {path}: {link}"), true),
                Err(e) => self.say(e, false),
            },
            None => self.say("Pick a file or folder first.", false),
        }
    }

    fn begin_search(&mut self) {
        self.search = Some(Search { typing: true, text: String::new(), found: false });
        self.note = None;
    }

    fn run_search(&mut self) {
        let Some(sr) = self.search.as_mut() else { return };
        let q = sr.text.clone();
        sr.typing = false;
        let (place, dir) = self.here();
        let f = transfer::search(&mut Ctx { places: &mut self.places, own: &mut self.shared }, &place, &dir, &q);
        let mut items: Vec<Item> = f.hits.iter().map(|h| Item::new(&format!("s:{h}"), h)).collect();
        if f.capped {
            items.push(Item::new("note:more", "(more matches than are shown)"));
        }
        if let Some(e) = &f.error {
            self.say(e.clone(), false);
        } else if items.is_empty() {
            self.say(format!("Nothing here has \"{q}\" in its name."), true);
        }
        if let Some(sr) = self.search.as_mut() {
            sr.found = !items.is_empty();
        }
        self.list.set_items(items);
    }

    fn end_search(&mut self) {
        self.search = None;
        self.refill();
    }

    fn choose(&mut self, i: usize) {
        if i >= self.places.list().len() || i == self.sel {
            return;
        }
        self.sel = i;
        self.dir.clear();
        self.note = None;
        self.search = None;
        self.refill();
    }

    /// Fill the list from the chosen connector place (nothing for the own files or a place that is not allowed).
    fn refill(&mut self) {
        if self.found() {
            return;
        }
        self.list.set_items(Vec::new());
        if self.sel == 0 {
            return;
        }
        let id = self.chosen().id;
        match self.places.open(&id, &self.dir) {
            Ok(l) => {
                let mut items: Vec<Item> = Vec::new();
                for e in &l.entries {
                    let label = if e.is_dir { format!("{}/", e.name) } else { format!("{} ({})", e.name, iyakki_ui_sdk::filesview::size_text(e.size)) };
                    items.push(Item::new(&format!("{}:{}", if e.is_dir { "d" } else { "f" }, e.name), &label));
                }
                if l.truncated {
                    items.push(Item::new("note:more", "(more entries than are shown)"));
                }
                self.list.set_items(items);
            }
            Err(iyakki_ui_sdk::places::PlaceError::NotAllowed) => {}
            Err(e) => self.say(e.sentence(), false),
        }
    }

    fn allow(&mut self) {
        let id = self.chosen().id;
        if self.sel == 0 {
            return;
        }
        match self.places.grant(&id) {
            Ok(()) => {
                self.say("Allowed. You can sign out of this place at any time.", true);
                self.dir.clear();
                self.refill();
            }
            Err(e) => self.say(e.sentence(), false),
        }
    }

    fn up(&mut self) -> bool {
        if self.sel == 0 || self.dir.is_empty() {
            return false;
        }
        self.dir = parent(&self.dir);
        self.refill();
        true
    }

    fn activate(&mut self, id: &str) {
        if let Some(path) = id.strip_prefix("s:") {
            // a search hit: go to the folder it is in and leave the search
            let up = parent(path);
            if self.sel == 0 {
                self.search = None;
                self.refill();
                self.say(format!("{path} is in {}.", if up.is_empty() { "the top".to_string() } else { up }), true);
                return;
            }
            self.search = None;
            self.dir = up;
            self.refill();
            let leaf = path.rsplit('/').next().unwrap_or(path);
            if !self.list.cursor_to(&format!("f:{leaf}")) {
                self.list.cursor_to(&format!("d:{leaf}"));
            }
        } else if let Some(name) = id.strip_prefix("d:") {
            self.dir = join(&self.dir, name);
            self.refill();
        } else if let Some(name) = id.strip_prefix("f:") {
            self.say(format!("{name} is picked: press Copy, Move or Share."), true);
        }
    }

    fn state_line(p: &Place) -> String {
        match &p.state {
            PlaceState::Ready => String::new(),
            PlaceState::NeedsConsent(_) => "not allowed yet".into(),
            PlaceState::SignedOut => "signed out".into(),
            PlaceState::Offline(why) => format!("not reachable: {why}"),
        }
    }
}

impl UiApp for FilesApp {
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Files".into()
    }

    fn hint(&self) -> String {
        "1-9 choose a place · / search · Enter open · Backspace up · Esc back".into()
    }

    fn wants_keyboard(&self) -> bool {
        self.search.as_ref().is_some_and(|s| s.typing) || (self.sel == 0 && self.own.wants_keyboard())
    }

    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("files_places", "List the places files live in (the person's own files first, then each connected place) and whether each is allowed. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("files_copy", "Copy a file or folder from one place to a folder of another (or the same) place; `from` and `to` are place ids from files_places, `path` is in `from`, `dir` is the target folder (default the top). A name already there is refused. The person approves first.", r#"{"type":"object","properties":{"from":{"type":"string"},"path":{"type":"string"},"to":{"type":"string"},"dir":{"type":"string"}},"required":["from","path","to"]}"#, true),
            ToolSpec::new("files_move", "Move a file or folder like files_copy, then remove the original only after everything arrived. The person approves first.", r#"{"type":"object","properties":{"from":{"type":"string"},"path":{"type":"string"},"to":{"type":"string"},"dir":{"type":"string"}},"required":["from","path","to"]}"#, true),
            ToolSpec::new("files_share", "Get the share link of a file or folder in a connected place (not My files, which are shared on the Sharing page). The person approves first.", r#"{"type":"object","properties":{"place":{"type":"string"},"path":{"type":"string"}},"required":["place","path"]}"#, true),
            ToolSpec::new("files_search", "Find names containing `query` in a folder of a place and below it (at most 50 are listed). Changes nothing.", r#"{"type":"object","properties":{"place":{"type":"string"},"dir":{"type":"string"},"query":{"type":"string"}},"required":["place","query"]}"#, false),
            ToolSpec::new("files_place_allow", "Say yes on the consent card of one place (`place` is its id from files_places). The person approves a card first.", r#"{"type":"object","properties":{"place":{"type":"string"}},"required":["place"]}"#, true),
        ]
    }

    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        match tool {
            "files_places" => Ok(self.places.list().iter().map(|p| format!("{} ({}){}", p.id, p.name, if Self::state_line(p).is_empty() { String::new() } else { format!(": {}", Self::state_line(p)) })).collect::<Vec<_>>().join("\n")),
            "files_place_allow" => {
                let a = Args::parse(args_json)?;
                let id = a.str("place").ok_or("which place?")?.to_string();
                let i = self.places.list().iter().position(|p| p.id == id).ok_or_else(|| format!("there is no place {id}: see files_places"))?;
                if i == 0 {
                    return Err("the person's own files need no allowing".into());
                }
                self.choose(i);
                self.allow();
                match self.note() {
                    Some((t, true)) => Ok(t.clone()),
                    Some((t, false)) => Err(t.clone()),
                    None => Err("nothing happened".into()),
                }
            }
            "files_copy" | "files_move" => {
                let a = Args::parse(args_json)?;
                let (from, path, to) = (a.str("from").ok_or("from which place?")?.to_string(), a.str("path").ok_or("which path?")?.to_string(), a.str("to").ok_or("to which place?")?.to_string());
                let dir = a.str("dir").unwrap_or("").to_string();
                let mv = tool == "files_move";
                let p = plan_in(&mut self.places, &mut self.shared, &from, &path, &to, &dir, mv)?;
                let mut job = Job::new(p);
                // the tool's own approval is the person's yes; the job runs to its end here
                while !job.finished() {
                    job.step(&mut Ctx { places: &mut self.places, own: &mut self.shared });
                }
                self.own.reload();
                self.refill();
                match job.error() {
                    Some(e) => Err(e.to_string()),
                    None => Ok(job.summary()),
                }
            }
            "files_share" => {
                let a = Args::parse(args_json)?;
                let (place, path) = (a.str("place").ok_or("which place?")?.to_string(), a.str("path").ok_or("which path?")?.to_string());
                transfer::share(&mut Ctx { places: &mut self.places, own: &mut self.shared }, &place, &path)
            }
            "files_search" => {
                let a = Args::parse(args_json)?;
                let (place, query) = (a.str("place").ok_or("which place?")?.to_string(), a.str("query").ok_or("what to look for?")?.to_string());
                let f = transfer::search(&mut Ctx { places: &mut self.places, own: &mut self.shared }, &place, a.str("dir").unwrap_or(""), &query);
                if let Some(e) = f.error {
                    return Err(e);
                }
                Ok(if f.hits.is_empty() { "no names match".to_string() } else { format!("{}{}", f.hits.join("\n"), if f.capped { "\n(more matches than are listed)" } else { "" }) })
            }
            other => Err(format!("{other} is not a tool of FILES")),
        }
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if matches!(ev, UiEvent::Tick) {
            self.own.tick();
            self.run_job();
            return Flow::Stay;
        }
        // the question of a paste: Yes or No (Enter and Esc too); nothing else moves until it is answered
        if self.question.is_some() {
            match ev {
                UiEvent::Action(A_YES) | UiEvent::Key(UiKey::Enter) => self.answer(true),
                UiEvent::Action(A_NO) | UiEvent::Key(UiKey::Esc) => self.answer(false),
                _ => {}
            }
            return Flow::Stay;
        }
        // typing a search
        if self.search.as_ref().is_some_and(|s| s.typing) {
            match ev {
                UiEvent::Text(t) => {
                    if let Some(sr) = self.search.as_mut() {
                        sr.text.push_str(t);
                    }
                }
                UiEvent::Key(UiKey::Char(c)) => {
                    if let Some(sr) = self.search.as_mut() {
                        sr.text.push(*c);
                    }
                }
                UiEvent::Key(UiKey::Backspace) => {
                    if let Some(sr) = self.search.as_mut() {
                        sr.text.pop();
                    }
                }
                UiEvent::Key(UiKey::Enter) => self.run_search(),
                UiEvent::Key(UiKey::Esc) => self.end_search(),
                _ => {}
            }
            return Flow::Stay;
        }
        if self.search.is_some() && matches!(ev, UiEvent::Key(UiKey::Esc)) {
            self.end_search();
            return Flow::Stay;
        }
        // the person's own files take what their view takes first (a question of the core, a field, the preview)
        if self.sel == 0 && !self.found() {
            let used = match ev {
                UiEvent::Action(a) if self.own.owns(*a) => self.own.action(*a),
                UiEvent::Key(UiKey::Char(c)) if !c.is_ascii_digit() || self.own.wants_keyboard() => self.own.key(UiKey::Char(*c)),
                UiEvent::Key(k) if !matches!(k, UiKey::Char(_)) => self.own.key(*k),
                UiEvent::Text(t) => self.own.text(t),
                UiEvent::Wheel(n) => {
                    self.own.wheel(*n);
                    true
                }
                _ => false,
            };
            if used {
                return Flow::Stay;
            }
        }
        match ev {
            UiEvent::Action(a) if (A_PLACE..A_PLACE + MAX_PLACES as u32).contains(a) => self.choose((*a - A_PLACE) as usize),
            UiEvent::Action(A_ALLOW) => self.allow(),
            UiEvent::Action(A_NOT_NOW) => self.choose(0),
            UiEvent::Action(A_COPY) => self.mark(false),
            UiEvent::Action(A_MOVE) => self.mark(true),
            UiEvent::Action(A_PASTE) => self.paste(),
            UiEvent::Action(A_SHARE) => self.share_picked(),
            UiEvent::Action(A_SEARCH) => self.begin_search(),
            UiEvent::Key(UiKey::Char('/')) => self.begin_search(),
            UiEvent::Action(A_UP) => {
                self.up();
            }
            UiEvent::Action(a) if self.list.owns(*a) => {
                self.list.action(*a);
                if let Some(id) = self.list.take_activated() {
                    self.activate(&id);
                }
            }
            UiEvent::Key(UiKey::Char(c)) if c.is_ascii_digit() && *c != '0' => self.choose(*c as usize - '1' as usize),
            UiEvent::Key(UiKey::Esc) => {
                if !self.up() {
                    return Flow::Back;
                }
            }
            UiEvent::Key(UiKey::Backspace) => {
                if self.sel == 0 && !self.found() {
                    self.own.up();
                } else {
                    self.up();
                }
            }
            UiEvent::Key(k) if self.sel != 0 || self.found() => {
                self.list.key(*k);
                if let Some(id) = self.list.take_activated() {
                    self.activate(&id);
                }
            }
            UiEvent::Wheel(n) if self.sel != 0 || self.found() => self.list.wheel(*n),
            _ => {}
        }
        Flow::Stay
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = cx.colors();
        let m = cx.metrics();
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        let g = m.gutter();
        let gap = m.gap(Space::Md);
        let width = (w - 2.0 * g).max(0.0);
        let ts = m.size(TypeRole::Title);
        let mut top = gap;
        let t = fit(c, ts, "Files", TextStyle::Bold, width);
        c.text(g, top, ts, th.text, &t, TextStyle::Bold);
        top += m.leading(ts) + gap;
        // the strip of places: one button each while they fit (the rest by the keys and the chat tool)
        let bh = m.min_target();
        let mut x = g;
        let list = self.places.list();
        for (i, p) in list.iter().enumerate() {
            let bw = widgets::button_width(c, &m, &p.name);
            if x + bw > g + width && i > 0 {
                break;
            }
            widgets::button(c, th, &m, Rect::new(x, top, bw.min(width), bh), &p.name, A_PLACE + i as u32, i == self.sel);
            x += bw + gap;
        }
        top += bh + gap;
        let ready = self.sel == 0 || matches!(self.chosen().state, PlaceState::Ready);
        if ready {
            // Copy, Move, Share and Search act on the picked entry; Paste here appears once something is marked
            let mut specs = vec![ButtonSpec::new("Copy", A_COPY, false), ButtonSpec::new("Move", A_MOVE, false), ButtonSpec::new("Share", A_SHARE, false), ButtonSpec::new("Search", A_SEARCH, false)];
            if self.clip.is_some() {
                specs.push(ButtonSpec::new("Paste here", A_PASTE, true));
            }
            top = widgets::button_flow(c, th, &m, Rect::new(g, top, width, bh), &specs).bottom + gap;
            if let Some(sr) = &self.search {
                let line = fit(c, m.size(TypeRole::Body), &format!("Search in {}: {}{}", self.chosen().name, sr.text, if sr.typing { "_" } else { "" }), TextStyle::Regular, width);
                c.text(g, top, m.size(TypeRole::Body), th.text, &line, TextStyle::Regular);
                top += m.leading(m.size(TypeRole::Body)) + gap;
            }
            if let Some(job) = &self.job {
                let (done, all) = job.progress();
                let used = progress_bar(c, th, &m, Rect::new(g, top, width, bh), if job.plan().mv { "Moving" } else { "Copying" }, if all == 0 { 0.0 } else { done as f32 / all as f32 }, &format!("{done} of {all}"), Tone::Accent);
                top += used.h + gap;
            }
        }
        let room = Rect::new(g, top, width, (h - top - gap).max(0.0));
        if let Some(plan) = &self.question {
            let body = m.size(TypeRole::Body);
            let mut y = room.y;
            for line in wrap(c, body, &plan.question(), room.w) {
                c.text(room.x, y, body, th.text, &line, TextStyle::Regular);
                y += m.leading(body);
            }
            y += gap;
            let yw = widgets::button_width(c, &m, "Yes");
            widgets::button(c, th, &m, Rect::new(room.x, y, yw, bh), "Yes", A_YES, true);
            let nw = widgets::button_width(c, &m, "No");
            widgets::button(c, th, &m, Rect::new(room.x + yw + gap, y, nw, bh), "No", A_NO, false);
            return;
        }
        if self.sel == 0 && !self.found() {
            let keep = if self.note.is_some() { m.leading(m.size(TypeRole::Caption)) + gap } else { 0.0 };
            self.own.draw(c, th, &m, Rect::new(room.x, room.y, room.w, (room.h - keep).max(0.0)));
            self.draw_note(c, cx, room);
            return;
        }
        if self.sel == 0 {
            self.list.draw(c, th, &m, Rect::new(room.x, room.y, room.w, (room.h - m.leading(m.size(TypeRole::Caption)) - gap).max(0.0)));
            self.draw_note(c, cx, room);
            return;
        }
        let p = self.chosen();
        let body = m.size(TypeRole::Body);
        let small = m.size(TypeRole::Caption);
        match &p.state {
            PlaceState::NeedsConsent(card) => {
                let l = fit(c, ts, &format!("Allow {}?", p.name), TextStyle::Bold, room.w);
                c.text(room.x, room.y, ts, th.text, &l, TextStyle::Bold);
                let mut y = room.y + m.leading(ts) + gap;
                for line in wrap(c, body, card, room.w) {
                    c.text(room.x, y, body, th.text, &line, TextStyle::Regular);
                    y += m.leading(body);
                }
                y += gap;
                let aw = widgets::button_width(c, &m, "Allow");
                widgets::button(c, th, &m, Rect::new(room.x, y, aw, bh), "Allow", A_ALLOW, true);
                let nw = widgets::button_width(c, &m, "Not now");
                widgets::button(c, th, &m, Rect::new(room.x + aw + gap, y, nw, bh), "Not now", A_NOT_NOW, false);
            }
            PlaceState::Ready => {
                let path = if self.dir.is_empty() { p.name.clone() } else { format!("{} / {}", p.name, self.dir.replace('/', " / ")) };
                let l = fit(c, body, &path, TextStyle::Bold, room.w);
                c.text(room.x, room.y, body, th.text, &l, TextStyle::Bold);
                let mut y = room.y + m.leading(body) + gap / 2.0;
                if !self.dir.is_empty() {
                    let uw = widgets::button_width(c, &m, "Up");
                    widgets::button(c, th, &m, Rect::new(room.x, y, uw, bh), "Up", A_UP, false);
                    y += bh + gap / 2.0;
                }
                if self.names().is_empty() {
                    c.text(room.x, y, body, th.muted, "This folder is empty.", TextStyle::Regular);
                    y += m.leading(body);
                } else {
                    let rest = Rect::new(room.x, y, room.w, (room.bottom() - y - m.leading(small) - gap).max(0.0));
                    self.list.draw(c, th, &m, rest);
                }
                self.draw_note(c, cx, room);
            }
            other => {
                let line = Self::state_line(&Place { state: other.clone(), ..p.clone() });
                let l = fit(c, body, &format!("{}: {line}", p.name), TextStyle::Regular, room.w);
                c.text(room.x, room.y, body, th.muted, &l, TextStyle::Regular);
            }
        }
    }
}

impl FilesApp {
    fn draw_note(&self, c: &mut dyn Canvas, cx: &UiCx, room: Rect) {
        let Some((t, ok)) = &self.note else { return };
        let th = cx.colors();
        let m = cx.metrics();
        let s = m.size(TypeRole::Caption);
        let line = fit(c, s, t, TextStyle::Regular, room.w);
        c.text(room.x, room.bottom() - m.leading(s), s, if *ok { th.muted } else { th.err }, &line, TextStyle::Regular);
    }
}

/// Plan a copy or move over the app's places (a plain function so the borrow of the two fields is clear).
fn plan_in(places: &mut Places, shared: &mut SharedFiles, from: &str, path: &str, to: &str, dir: &str, mv: bool) -> Result<Plan, String> {
    transfer::plan(&mut Ctx { places, own: shared }, from, path, to, dir, mv)
}

/// Break a sentence into lines that fit `width` (words are never cut).
fn wrap(c: &mut dyn Canvas, size: f32, text: &str, width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let next = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if !cur.is_empty() && c.measure(size, &next, TextStyle::Regular) > width {
            lines.push(std::mem::take(&mut cur));
            cur = word.to_string();
        } else {
            cur = next;
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

pub mod transfer;
/// F-SDK-2466: the per-folder Share switch (asks first, names the address, FTP off by default, DLNA read only, stops on an unplug).
/// Pure: the server is behind the `ShareServer` port. HOW to remove: delete `share.rs`, `share_tests.rs` and these lines.
pub mod share;
#[cfg(test)]
mod share_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod transfer_tests;
