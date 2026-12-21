//! The hosts of GIT on the SDK (row F-SDK-1181): the connections the person made, the repositories each one lists (a table with a sort by a header and a filter), and one
//! repository with its files, README, branches, tags, issues, pull requests and details, read only. Everything comes through the [`GitPort`]: the app never sees a token
//! or an address of the network, and every read is a [`Load`] that turns from `Loading` to `Ready` or `Failed` while the app asks again about twice a second, so a slow host
//! never holds the screen. Cloning a repository of a host is planned and run like the other jobs (see `net.rs`).

use iyakki_ui_sdk::canvas::{fit, Canvas, Hit, Role, TextStyle};
use iyakki_ui_sdk::chatview::wrap;
use iyakki_ui_sdk::event::UiKey;
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::git::{fmt_time, CommentRow, FileRow, FileView, HostRow, IssueRow, Load, RefRow, Refs, RepoRow};
use iyakki_ui_sdk::listview::{Item, ListStyle, ListView, Select};
use iyakki_ui_sdk::richtext::RichText;
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::table::{Column, Row, SortDir, Table};
use iyakki_ui_sdk::tabs::TabStrip;
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;

use iyakki_ui_sdk::modal::Dialog;
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

use super::{GitApp, Modal, Screen, A_BACK, A_DLG, ROW_EM};

pub(crate) const HOSTS_BASE: u32 = 10_000;
pub(crate) const REPOS_BASE: u32 = 11_000;
pub(crate) const REPO_TABS: u32 = 12_000;
pub(crate) const REPO_LIST: u32 = 13_000;
pub(crate) const REFS_LIST: u32 = 14_000;
pub(crate) const TEXT_SCROLL: u32 = 15_000;
pub(crate) const A_MORE_REPOS: u32 = 60;
pub(crate) const A_FILTER_REPOS: u32 = 61;
pub(crate) const A_UP: u32 = 62;
pub(crate) const A_README: u32 = 63;
pub(crate) const A_CLONE_REPO: u32 = 64;
pub(crate) const A_OPEN_HOSTS: u32 = 65;
pub(crate) const A_COPY_CLONE: u32 = 66;
pub(crate) const A_COPY_WEB: u32 = 67;
pub(crate) const A_OPEN_WEB: u32 = 68;
pub(crate) const A_COPY_SSH: u32 = 69;
/// F-SDK-9975b: the button that asks whether the README's pictures at a web address may be fetched.
pub(crate) const A_WEB_PICTURES: u32 = 74;
/// F-SDK-7484: the button that reads the next page of issues or pull requests (the `m` key does the same).
pub(crate) const A_MORE_ISSUES: u32 = 75;

/// How often a read that is on its way is asked again, in milliseconds.
const POLL_MS: u64 = 500;
/// The most characters of a description or a subject a row keeps.
const ROW_CHARS: usize = 160;
/// The most lines of a file the app keeps and draws.
pub const MAX_FILE_LINES: usize = 5000;
const NAME_COL: &str = "Name";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RepoTab {
    Files,
    Branches,
    Tags,
    Issues,
    Pulls,
    Details,
}

const TABS: [(RepoTab, &str); 6] = [(RepoTab::Files, "Files"), (RepoTab::Branches, "Branches"), (RepoTab::Tags, "Tags"), (RepoTab::Issues, "Issues"), (RepoTab::Pulls, "Pull requests"), (RepoTab::Details, "Details")];

/// What the text page shows.
pub(crate) enum TextSource {
    File { path: String, size: u64 },
    Issue(IssueRow),
}

pub(crate) struct TextPage {
    pub title: String,
    pub source: TextSource,
    pub body: Load<FileView>,
    /// A README drawn as Markdown (F-SDK-7484): made once its text is in, only for a file named README. The plain lines stay in `body`.
    pub md: Option<RichText>,
    /// The comments of an issue or a pull request, read through the port when the page opens (F-SDK-7484).
    pub comments: Load<Vec<CommentRow>>,
    /// F-SDK-9975b: the pictures of the README the port has answered for (done), the ones whose fetch is still on its way (the port is asked again on the next beats), how many web pictures wait for
    /// the person's yes, and whether the person said yes for this README.
    pub pics_done: Vec<usize>,
    pub pics_busy: Vec<usize>,
    pub web_waiting: usize,
    pub web_ok: bool,
}

/// The action numbers the README's Markdown uses (the widget takes `iyakki_ui_sdk::richtext::ACTIONS` from here).
pub(crate) const MD_ACTIONS: u32 = 16_000;

/// F-SDK-9975b: an address that is on the web (the port fetches it only after the person's yes).
fn is_web_address(a: &str) -> bool {
    let l = a.trim().to_ascii_lowercase();
    l.starts_with("https://") || l.starts_with("http://") || l.starts_with("//")
}

/// Whether a file is the README of its directory (the one drawn as Markdown).
/// F-SDK-9975: how many pictures of one README are asked of the port.
const MAX_README_PICTURES: usize = 8;

fn is_readme(path: &str) -> bool {
    path.rsplit('/').next().map(|n| n.to_lowercase().starts_with("readme")).unwrap_or(false)
}

pub(crate) struct HostState {
    pub rows: Vec<HostRow>,
    pub list: ListView,
    pub host: Option<HostRow>,
    pub repos: Vec<RepoRow>,
    pub page: usize,
    pub more: bool,
    pub repos_load: Load<()>,
    pub table: Table,
    pub filter: String,
    pub filtering: bool,
    pub repo: Option<RepoRow>,
    pub tabs: TabStrip,
    pub tab: RepoTab,
    /// The directory open in Files (empty: the root).
    pub path: String,
    pub dir: Load<Vec<FileRow>>,
    pub files: ListView,
    pub refs: Load<Refs>,
    pub branch_list: ListView,
    pub tag_list: ListView,
    pub issues: Load<Vec<IssueRow>>,
    pub issue_list: ListView,
    pub pulls: Load<Vec<IssueRow>>,
    pub pull_list: ListView,
    /// F-SDK-7484: the page of issues and of pull requests read last, and whether the host may have another (a full page was the last answer).
    pub issue_page: usize,
    pub issue_more: bool,
    pub pull_page: usize,
    pub pull_more: bool,
    pub text: Option<TextPage>,
    pub scroll: ScrollArea,
    pub last_poll: u64,
}

fn tab_labels() -> Vec<&'static str> {
    TABS.iter().map(|t| t.1).collect()
}

impl HostState {
    pub fn new() -> HostState {
        HostState {
            rows: Vec::new(),
            list: ListView::new(HOSTS_BASE, Select::Single),
            host: None,
            repos: Vec::new(),
            page: 0,
            more: false,
            repos_load: Load::Idle,
            table: Table::new(REPOS_BASE, Select::Single, vec![Column::weight(NAME_COL, NAME_COL, 1.0)]),
            filter: String::new(),
            filtering: false,
            repo: None,
            tabs: TabStrip::tabs(REPO_TABS, &tab_labels()),
            tab: RepoTab::Files,
            path: String::new(),
            dir: Load::Idle,
            files: ListView::new(REPO_LIST, Select::Single),
            refs: Load::Idle,
            branch_list: ListView::new(REFS_LIST, Select::Single),
            tag_list: ListView::new(REFS_LIST + 100, Select::Single),
            issues: Load::Idle,
            issue_list: ListView::new(REFS_LIST + 200, Select::Single),
            pulls: Load::Idle,
            pull_list: ListView::new(REFS_LIST + 300, Select::Single),
            issue_page: 1,
            issue_more: false,
            pull_page: 1,
            pull_more: false,
            text: None,
            scroll: ScrollArea::new(TEXT_SCROLL),
            last_poll: 0,
        }
    }
}

/// The rows of the Issues and Pull requests lists (F-SDK-7484: built again when a page is added).
fn issue_items(rows: &[IssueRow]) -> Vec<Item> {
    rows.iter().map(|i| Item::new(&i.number.to_string(), &cut(&format!("#{} {}", i.number, i.title), ROW_CHARS)).with_detail(&format!("{} \u{b7} {}", i.state, i.author))).collect()
}

fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

fn dot(h: &HostRow) -> String {
    match h.tested {
        Some(true) => "worked".into(),
        Some(false) => "did not work".into(),
        None => "not tested".into(),
    }
}

/// The test dot of a connection card (F-SDK-4801, as the old tile drew it): swatch 2 (ok colour) after a good test, 4 (error colour)
/// after a failed one, 8 (muted) when never tested. The colours come from the look, never from this app.
fn test_dot(h: &HostRow) -> u8 {
    match h.tested {
        Some(true) => 2,
        Some(false) => 4,
        None => 8,
    }
}

fn age(secs: u64) -> String {
    if secs == 0 {
        String::new()
    } else {
        fmt_time(secs)
    }
}

impl GitApp {
    // ---- the hosts
    /// Read the connections and show them.
    pub fn open_hosts(&mut self) {
        self.hosts.rows = self.port.hosts();
        let items: Vec<Item> = self
            .hosts
            .rows
            .iter()
            .map(|h| Item::new(&h.id, &h.name).with_swatch(test_dot(h)).with_detail(&format!("{} \u{b7} {}", h.kind, dot(h))).with_sub(&format!("{} \u{b7} {}", h.host, h.auth)))
            .collect();
        self.hosts.list = ListView::new(HOSTS_BASE, Select::Single);
        self.hosts.list.style = ListStyle::Cards;
        self.hosts.list.set_items(items);
        let _ = self.hosts.list.take_activated();
        self.screen = Screen::Hosts;
        self.status = None;
        self.filter_focus = false;
    }

    pub fn host_rows(&self) -> &[HostRow] {
        &self.hosts.rows
    }

    /// The connection open now.
    pub fn open_host_name(&self) -> Option<&str> {
        self.hosts.host.as_ref().map(|h| h.name.as_str())
    }

    pub fn repo_rows(&self) -> &[RepoRow] {
        &self.hosts.repos
    }

    pub fn repo_name(&self) -> Option<&str> {
        self.hosts.repo.as_ref().map(|r| r.full_name.as_str())
    }

    pub fn repo_tab(&self) -> RepoTab {
        self.hosts.tab
    }

    pub fn repo_path(&self) -> &str {
        &self.hosts.path
    }

    pub fn repo_filter(&self) -> &str {
        &self.hosts.filter
    }

    /// Whether a read of a host is on its way.
    pub fn host_loading(&self) -> bool {
        let h = &self.hosts;
        matches!(h.repos_load, Load::Loading) || self.tab_load_loading() || h.text.as_ref().is_some_and(|t| matches!(t.body, Load::Loading))
    }

    fn tab_load_loading(&self) -> bool {
        let h = &self.hosts;
        if self.screen != Screen::Repo {
            return false;
        }
        match h.tab {
            RepoTab::Files => matches!(h.dir, Load::Loading),
            RepoTab::Branches | RepoTab::Tags => matches!(h.refs, Load::Loading),
            RepoTab::Issues => matches!(h.issues, Load::Loading),
            RepoTab::Pulls => matches!(h.pulls, Load::Loading),
            RepoTab::Details => false,
        }
    }

    /// Open a connection: its repositories are read (the first page).
    pub fn open_host(&mut self, id: &str) {
        let Some(h) = self.hosts.rows.iter().find(|h| h.id == id).cloned() else { return };
        if !h.browsable {
            self.say(&format!("{} has no API to list repositories: clone from its address in the usual Git screen.", h.name), false);
            return;
        }
        self.hosts.host = Some(h);
        self.hosts.repos.clear();
        self.hosts.page = 0;
        self.hosts.more = false;
        self.hosts.filter.clear();
        self.hosts.filtering = false;
        self.hosts.table = Table::new(REPOS_BASE, Select::Single, repo_columns());
        self.hosts.repos_load = Load::Idle;
        self.screen = Screen::Repos;
        self.status = None;
        self.ask_repos(1);
    }

    fn ask_repos(&mut self, page: usize) {
        let Some(h) = self.hosts.host.clone() else { return };
        self.hosts.page = page;
        match self.port.host_repos(&h.id, page) {
            Load::Ready(p) => {
                self.hosts.repos_load = Load::Ready(());
                self.hosts.more = p.more;
                if page == 1 {
                    self.hosts.repos = p.rows;
                } else {
                    self.hosts.repos.extend(p.rows);
                }
                self.fill_repos();
            }
            Load::Failed(e) => {
                self.hosts.repos_load = Load::Failed(e.clone());
                self.say(&e, false);
            }
            _ => self.hosts.repos_load = Load::Loading,
        }
    }

    pub fn more_repos(&mut self) {
        if self.hosts.more && !matches!(self.hosts.repos_load, Load::Loading) {
            let next = self.hosts.page + 1;
            self.ask_repos(next);
        }
    }

    pub fn set_repo_filter(&mut self, text: &str) {
        self.hosts.filter = text.chars().take(80).collect();
        self.fill_repos();
    }

    fn fill_repos(&mut self) {
        let words: Vec<String> = self.hosts.filter.to_lowercase().split_whitespace().map(String::from).collect();
        let rows: Vec<Row> = self
            .hosts
            .repos
            .iter()
            .filter(|r| {
                let hay = format!("{} {} {}", r.full_name, r.description, r.license).to_lowercase();
                words.iter().all(|w| hay.contains(w.as_str()))
            })
            .map(|r| {
                let name = if r.private { format!("{} (private)", r.full_name) } else { r.full_name.clone() };
                let stars = r.stars.map(|s| s.to_string()).unwrap_or_default();
                Row::new(&r.full_name, &[name.as_str(), &cut(&r.description, ROW_CHARS), &age(r.updated), &stars])
            })
            .collect();
        self.hosts.table.set_rows(rows);
    }

    /// The names the table lists now (after the filter).
    pub fn shown_repos(&self) -> Vec<String> {
        self.hosts.table.shown()
    }

    pub fn sort_repos(&mut self, column: &str, dir: SortDir) -> bool {
        self.hosts.table.sort_by(column, dir)
    }

    // ---- one repository
    pub fn open_repo(&mut self, full: &str) {
        let Some(r) = self.hosts.repos.iter().find(|r| r.full_name == full).cloned() else { return };
        self.hosts.repo = Some(r);
        self.hosts.path.clear();
        self.hosts.text = None;
        self.hosts.dir = Load::Idle;
        self.hosts.refs = Load::Idle;
        self.hosts.issues = Load::Idle;
        self.hosts.pulls = Load::Idle;
        (self.hosts.issue_page, self.hosts.issue_more, self.hosts.pull_page, self.hosts.pull_more) = (1, false, 1, false);
        self.hosts.tabs = TabStrip::tabs(REPO_TABS, &tab_labels());
        self.hosts.tab = RepoTab::Files;
        self.screen = Screen::Repo;
        self.status = None;
        self.ask_tab();
    }

    pub fn choose_repo_tab(&mut self, t: RepoTab) {
        self.hosts.tab = t;
        let i = TABS.iter().position(|x| x.0 == t).unwrap_or(0);
        self.hosts.tabs.set_selected(i);
        let _ = self.hosts.tabs.take_changed();
        self.ask_tab();
    }

    fn host_id(&self) -> String {
        self.hosts.host.as_ref().map(|h| h.id.clone()).unwrap_or_default()
    }

    fn repo_full(&self) -> String {
        self.hosts.repo.as_ref().map(|r| r.full_name.clone()).unwrap_or_default()
    }

    fn default_ref(&self) -> String {
        self.hosts.repo.as_ref().map(|r| r.default_branch.clone()).unwrap_or_default()
    }

    /// Ask the port for what the open tab shows (again, while it is on its way).
    fn ask_tab(&mut self) {
        let (host, full, rf) = (self.host_id(), self.repo_full(), self.default_ref());
        match self.hosts.tab {
            RepoTab::Files => {
                if matches!(self.hosts.dir, Load::Idle | Load::Loading) {
                    let path = self.hosts.path.clone();
                    self.hosts.dir = self.port.repo_dir(&host, &full, &rf, &path);
                    if let Load::Ready(rows) = &self.hosts.dir {
                        let items: Vec<Item> = rows.iter().map(|f| Item::new(&f.path, &if f.dir { format!("{}/", f.name) } else { f.name.clone() }).with_detail(&if f.dir || f.size == 0 { String::new() } else { size_text(f.size) })).collect();
                        self.hosts.files = ListView::new(REPO_LIST, Select::Single);
                        self.hosts.files.set_items(items);
                        let _ = self.hosts.files.take_activated();
                    } else if let Load::Failed(e) = &self.hosts.dir {
                        let e = e.clone();
                        self.say(&e, false);
                    }
                }
            }
            RepoTab::Branches | RepoTab::Tags => {
                if matches!(self.hosts.refs, Load::Idle | Load::Loading) {
                    self.hosts.refs = self.port.repo_refs(&host, &full);
                    if let Load::Ready(r) = &self.hosts.refs {
                        let item = |x: &RefRow| Item::new(&x.name, &x.name).with_detail(&if x.default { "default".to_string() } else { age(x.when) }).with_sub(&cut(&format!("{} {}", x.sha.chars().take(7).collect::<String>(), x.subject), ROW_CHARS));
                        let (b, t) = (r.branches.iter().map(item).collect::<Vec<_>>(), r.tags.iter().map(item).collect::<Vec<_>>());
                        self.hosts.branch_list = ListView::new(REFS_LIST, Select::Single);
                        self.hosts.branch_list.style = ListStyle::Cards;
                        self.hosts.branch_list.set_items(b);
                        self.hosts.tag_list = ListView::new(REFS_LIST + 100, Select::Single);
                        self.hosts.tag_list.style = ListStyle::Cards;
                        self.hosts.tag_list.set_items(t);
                    } else if let Load::Failed(e) = &self.hosts.refs {
                        let e = e.clone();
                        self.say(&e, false);
                    }
                }
            }
            RepoTab::Issues | RepoTab::Pulls => {
                let pulls = self.hosts.tab == RepoTab::Pulls;
                let cur = if pulls { &self.hosts.pulls } else { &self.hosts.issues };
                if matches!(cur, Load::Idle | Load::Loading) {
                    let got = self.port.repo_issues(&host, &full, pulls);
                    if let Load::Ready(rows) = &got {
                        let items = issue_items(rows);
                        let (list, base) = if pulls { (&mut self.hosts.pull_list, REFS_LIST + 300) } else { (&mut self.hosts.issue_list, REFS_LIST + 200) };
                        *list = ListView::new(base, Select::Single);
                        list.set_items(items);
                        // a full first page means the host may have another (F-SDK-7484)
                        let more = rows.len() >= iyakki_ui_sdk::git::ISSUE_PAGE;
                        if pulls {
                            (self.hosts.pull_page, self.hosts.pull_more) = (1, more);
                        } else {
                            (self.hosts.issue_page, self.hosts.issue_more) = (1, more);
                        }
                    } else if let Load::Failed(e) = &got {
                        let e = e.clone();
                        self.say(&e, false);
                    }
                    if pulls {
                        self.hosts.pulls = got;
                    } else {
                        self.hosts.issues = got;
                    }
                }
            }
            RepoTab::Details => {}
        }
    }

    /// The numbers of the issues read so far (F-SDK-7484: what a test or a tool counts).
    pub fn issue_numbers(&self) -> Vec<u64> {
        match &self.hosts.issues {
            Load::Ready(r) => r.iter().map(|i| i.number).collect(),
            _ => Vec::new(),
        }
    }

    /// The numbers of the pull requests read so far.
    pub fn pull_numbers(&self) -> Vec<u64> {
        match &self.hosts.pulls {
            Load::Ready(r) => r.iter().map(|i| i.number).collect(),
            _ => Vec::new(),
        }
    }

    /// Whether the open tab (Issues or Pull requests) may have another page on the host.
    pub fn more_issues_offered(&self) -> bool {
        match self.hosts.tab {
            RepoTab::Issues => self.hosts.issue_more,
            RepoTab::Pulls => self.hosts.pull_more,
            _ => false,
        }
    }

    /// Read the next page of the open tab's issues or pull requests and add it under the ones shown (F-SDK-7484). Nothing is read when there is no next page; a
    /// host that fails is said in words and the pages already read stay (asking again reads the same page again). Read only.
    pub fn more_issues(&mut self) {
        if !self.more_issues_offered() {
            return;
        }
        let pulls = self.hosts.tab == RepoTab::Pulls;
        let (host, full) = (self.host_id(), self.repo_full());
        let page = if pulls { self.hosts.pull_page } else { self.hosts.issue_page } + 1;
        match self.port.repo_issues_more(&host, &full, pulls, page) {
            Load::Ready(new) => {
                let more = new.len() >= iyakki_ui_sdk::git::ISSUE_PAGE;
                let (load, list, p, m) = if pulls { (&mut self.hosts.pulls, &mut self.hosts.pull_list, &mut self.hosts.pull_page, &mut self.hosts.pull_more) } else { (&mut self.hosts.issues, &mut self.hosts.issue_list, &mut self.hosts.issue_page, &mut self.hosts.issue_more) };
                if let Load::Ready(rows) = load {
                    // a page that repeats a number already shown (the host moved while we read) adds only what is new
                    let fresh: Vec<IssueRow> = new.into_iter().filter(|n| !rows.iter().any(|o| o.number == n.number)).collect();
                    rows.extend(fresh);
                    let cursor = list.cursor_id().map(String::from);
                    list.set_items(issue_items(rows));
                    if let Some(id) = cursor {
                        list.cursor_to(&id);
                    }
                }
                *p = page;
                *m = more;
            }
            Load::Failed(e) => self.say(&e, false),
            _ => self.say("The host is still answering: ask again in a moment.", true),
        }
    }

    /// Open the entry under the cursor of the Files tab: a directory is entered, a file is shown.
    pub fn open_entry(&mut self, path: &str) {
        let Load::Ready(rows) = &self.hosts.dir else { return };
        let Some(f) = rows.iter().find(|f| f.path == path).cloned() else { return };
        if f.dir {
            self.hosts.path = f.path;
            self.hosts.dir = Load::Idle;
            self.ask_tab();
        } else {
            self.open_text(TextSource::File { path: f.path.clone(), size: f.size }, &f.path);
        }
    }

    fn open_text(&mut self, source: TextSource, title: &str) {
        let body = match &source {
            TextSource::File { .. } => Load::Loading,
            TextSource::Issue(_) => Load::Ready(FileView::Text(Vec::new())),
        };
        let comments = match &source {
            TextSource::Issue(i) if i.comments > 0 => Load::Loading,
            _ => Load::Ready(Vec::new()),
        };
        self.hosts.text = Some(TextPage { title: cut(title, ROW_CHARS), source, body, md: None, comments, pics_done: Vec::new(), pics_busy: Vec::new(), web_waiting: 0, web_ok: false });
        self.hosts.scroll = ScrollArea::new(TEXT_SCROLL);
        self.screen = Screen::Text;
        self.status = None;
        self.ask_text();
    }

    fn ask_text(&mut self) {
        let (host, full, rf) = (self.host_id(), self.repo_full(), self.default_ref());
        let Some(t) = self.hosts.text.as_mut() else { return };
        if let (TextSource::File { path, size }, Load::Loading) = (&t.source, &t.body) {
            let got = self.port.repo_file(&host, &full, &rf, path, *size);
            let failed = if let Load::Failed(e) = &got { Some(e.clone()) } else { None };
            if let Some(t) = self.hosts.text.as_mut() {
                t.body = got;
            }
            if let Some(e) = failed {
                self.say(&e, false);
            }
        }
        // the comments of an issue are read once, without holding the screen (`Loading` is asked again on the next beat)
        let number = match self.hosts.text.as_ref() {
            Some(TextPage { source: TextSource::Issue(i), comments: Load::Loading, .. }) => Some(i.number),
            _ => None,
        };
        if let Some(n) = number {
            let got = self.port.repo_issue_comments(&host, &full, n);
            if let Some(t) = self.hosts.text.as_mut() {
                t.comments = got;
            }
        }
        // a README that is in is read as Markdown
        if let Some(t) = self.hosts.text.as_mut() {
            if let (TextSource::File { path, .. }, Load::Ready(FileView::Text(lines)), None) = (&t.source, &t.body, &t.md) {
                if is_readme(path) {
                    let mut md = RichText::new(MD_ACTIONS);
                    md.set_text(&lines.join("\n"));
                    t.md = Some(md);
                }
            }
        }
        self.ask_readme_pictures();
    }

    /// F-SDK-9975 / F-SDK-9975b: the pictures of the README, asked of the port (the port decides what may be fetched), the first few only. A picture of the repository is asked once. A web address
    /// is asked only after the person said yes (the card of `Show web pictures`), and a fetch that is still on its way is asked again on the next beats: the open call never waits for it.
    pub(crate) fn ask_readme_pictures(&mut self) {
        let (host, full) = (self.host_id(), self.repo_full());
        let Some(t) = self.hosts.text.as_mut() else { return };
        let TextSource::File { path, .. } = &t.source else { return };
        let path = path.clone();
        let Some(md) = t.md.as_mut() else { return };
        let mut waiting = 0;
        for k in md.images().into_iter().take(MAX_README_PICTURES) {
            if t.pics_done.contains(&k) {
                continue;
            }
            let address = md.links().get(k).map(|l| l.url.clone()).unwrap_or_default();
            if is_web_address(&address) && !t.web_ok {
                waiting += 1;
                continue;
            }
            match self.port.readme_picture(&host, &full, &path, &address) {
                Some(img) => {
                    md.set_picture(k, img);
                    t.pics_done.push(k);
                    t.pics_busy.retain(|b| *b != k);
                }
                None if self.port.readme_picture_busy(&address) => {
                    if !t.pics_busy.contains(&k) {
                        t.pics_busy.push(k);
                    }
                }
                None => {
                    t.pics_done.push(k);
                    t.pics_busy.retain(|b| *b != k);
                }
            }
        }
        t.web_waiting = waiting;
    }

    /// The card that asks whether the web pictures of the README on the page may be fetched (nothing is fetched before its Yes).
    pub(crate) fn ask_web_pictures(&mut self) {
        let waiting = self.hosts.text.as_ref().map(|t| t.web_waiting).unwrap_or(0);
        if waiting == 0 {
            self.say("This README has no pictures at a web address waiting.", false);
            return;
        }
        let text = format!("{waiting} picture{} of this README {} at a web address. Each is fetched by this computer straight from its address (https only, never an address on your own network, at most 512 KB each) and the web site sees this computer's address. Nothing else is sent.", if waiting == 1 { "" } else { "s" }, if waiting == 1 { "is" } else { "are" });
        self.status = None;
        self.modal = Modal::WebPictures(Box::new(Dialog::confirm(A_DLG, "Show pictures from the web?", &text, "Show the pictures", false)));
    }

    /// The person said yes: this README's web pictures are fetched (on threads of the port), one after the other.
    pub(crate) fn web_pictures_yes(&mut self) {
        if let Some(t) = self.hosts.text.as_mut() {
            t.web_ok = true;
        }
        self.ask_readme_pictures();
        self.say("Fetching the pictures from the web: they appear as they arrive.", true);
    }

    /// What the README's Markdown reported: a link or a code block goes to the copy slot (the app opens no address from a README).
    fn readme_event(&mut self, ev: iyakki_ui_sdk::richtext::RichEvent) {
        use iyakki_ui_sdk::richtext::RichEvent;
        match ev {
            RichEvent::Link { url, .. } => {
                self.port.copy(&url);
                self.say(&format!("Copied the link {url}"), true);
            }
            RichEvent::CopyCode(t) | RichEvent::Copy(t) => {
                self.port.copy(&t);
                self.say("Copied the code.", true);
            }
            _ => {}
        }
    }

    /// The README of the directory open in Files, when it has one.
    pub fn readme_path(&self) -> Option<String> {
        let Load::Ready(rows) = &self.hosts.dir else { return None };
        rows.iter().find(|f| !f.dir && f.name.to_lowercase().starts_with("readme")).map(|f| f.path.clone())
    }

    pub fn open_readme(&mut self) {
        match self.readme_path() {
            Some(p) => self.open_entry(&p),
            None => self.say("This directory has no README.", false),
        }
    }

    pub fn open_issue(&mut self, number: &str, pulls: bool) {
        let list = if pulls { &self.hosts.pulls } else { &self.hosts.issues };
        let Load::Ready(rows) = list else { return };
        let Some(i) = rows.iter().find(|i| i.number.to_string() == number).cloned() else { return };
        let title = format!("{} #{} {}", if i.pr { "Pull request" } else { "Issue" }, i.number, i.title);
        self.open_text(TextSource::Issue(i), &title);
    }

    /// The text page as plain lines (what a test or a tool reads): a file's lines, or an issue's facts and its body.
    pub fn text_lines(&self) -> Vec<String> {
        let Some(t) = &self.hosts.text else { return Vec::new() };
        match (&t.source, &t.body) {
            (TextSource::Issue(i), _) => {
                let mut v = vec![format!("{} \u{b7} {} \u{b7} {} comment{}", i.state, i.author, i.comments, if i.comments == 1 { "" } else { "s" })];
                if !i.labels.is_empty() {
                    v.push(format!("Labels: {}", i.labels.join(", ")));
                }
                v.push(String::new());
                v.extend(i.body.lines().map(String::from));
                match &t.comments {
                    Load::Ready(c) if !c.is_empty() => {
                        v.push(String::new());
                        v.push(format!("Comments ({})", c.len()));
                        for r in c {
                            v.push(String::new());
                            v.push(format!("{} \u{b7} {}", r.author, fmt_time(r.when)));
                            v.extend(r.body.lines().map(String::from));
                        }
                    }
                    Load::Failed(e) => {
                        v.push(String::new());
                        v.push(format!("The comments could not be read: {e}"));
                    }
                    Load::Loading => {
                        v.push(String::new());
                        v.push("Reading the comments\u{2026}".into());
                    }
                    _ => {}
                }
                v
            }
            (_, Load::Ready(FileView::Text(l))) => l.clone(),
            (_, Load::Ready(FileView::Binary { what, size })) => vec![format!("This is {what} ({}): it is not shown as text.", size_text(*size))],
            (_, Load::Ready(FileView::Picture { size, original, .. })) => vec![format!("This is a picture, {} by {} pixels ({}).", original.0, original.1, size_text(*size))],
            (_, Load::Ready(FileView::TooBig(n))) => vec![format!("This file is {} and larger than the app reads.", size_text(*n))],
            (_, Load::Failed(e)) => vec![e.clone()],
            _ => vec!["Reading\u{2026}".into()],
        }
    }

    pub fn text_title(&self) -> Option<&str> {
        self.hosts.text.as_ref().map(|t| t.title.as_str())
    }

    /// Ask again for whatever is on its way (the heartbeat; at most twice a second).
    pub(crate) fn poll_hosts(&mut self, now: u64) {
        if self.hosts.last_poll != 0 && now.saturating_sub(self.hosts.last_poll) < POLL_MS {
            return;
        }
        self.hosts.last_poll = now.max(1);
        match self.screen {
            Screen::Repos if matches!(self.hosts.repos_load, Load::Loading) => {
                let p = self.hosts.page.max(1);
                self.ask_repos(p);
            }
            Screen::Repo => self.ask_tab(),
            Screen::Text => self.ask_text(),
            _ => {}
        }
    }

    /// Back one level of the host screens; the answer is false from the list of connections (the app goes back to the clones).
    pub(crate) fn back_host(&mut self) {
        match self.screen {
            Screen::Text => self.screen = Screen::Repo,
            Screen::Repo => {
                if self.hosts.tab == RepoTab::Files && !self.hosts.path.is_empty() {
                    let up = self.hosts.path.rsplit_once('/').map(|x| x.0.to_string()).unwrap_or_default();
                    self.hosts.path = up;
                    self.hosts.dir = Load::Idle;
                    self.ask_tab();
                } else {
                    self.screen = Screen::Repos;
                }
            }
            Screen::Repos => self.screen = Screen::Hosts,
            _ => self.screen = Screen::Clones,
        }
    }

    pub(crate) fn key_hosts(&mut self, k: UiKey) {
        match self.screen {
            Screen::Hosts => match k {
                UiKey::Enter => {
                    if let Some(id) = self.hosts.list.cursor_id().map(String::from) {
                        self.open_host(&id);
                    }
                }
                other => {
                    self.hosts.list.key(other);
                }
            },
            Screen::Repos => {
                if self.hosts.filtering {
                    match k {
                        UiKey::Esc => {
                            self.set_repo_filter("");
                            self.hosts.filtering = false;
                        }
                        UiKey::Enter => self.hosts.filtering = false,
                        UiKey::Backspace => {
                            let mut f = self.hosts.filter.clone();
                            f.pop();
                            self.set_repo_filter(&f);
                        }
                        UiKey::Char(c) => {
                            let f = format!("{}{}", self.hosts.filter, c);
                            self.set_repo_filter(&f);
                        }
                        UiKey::Up | UiKey::Down => {
                            self.hosts.table.key(k);
                        }
                        _ => {}
                    }
                    return;
                }
                if self.hosts.table.key(k) {
                    if let Some(id) = self.hosts.table.take_activated() {
                        self.open_repo(&id);
                    }
                    return;
                }
                match k {
                    UiKey::Char('/') => self.hosts.filtering = true,
                    UiKey::Char('m') => self.more_repos(),
                    UiKey::Char('r') => self.open_host_again(),
                    _ => {}
                }
            }
            Screen::Repo => {
                if self.hosts.tabs.key(k) {
                    self.repo_tab_changed();
                    return;
                }
                match k {
                    UiKey::Char(d @ '1'..='6') => self.choose_repo_tab(TABS[d as usize - '1' as usize].0),
                    UiKey::Char('C') => self.begin_clone_open(),
                    UiKey::Char('R') => self.open_readme(),
                    UiKey::Char('m') => self.more_issues(),
                    UiKey::Enter => self.activate_repo_row(),
                    other => {
                        self.repo_list_mut().key(other);
                    }
                }
            }
            Screen::Text => {
                self.hosts.scroll.key(k);
            }
            _ => {}
        }
    }

    fn open_host_again(&mut self) {
        if let Some(id) = self.hosts.host.as_ref().map(|h| h.id.clone()) {
            self.open_host(&id);
        }
    }

    pub(crate) fn repo_list_wheel(&mut self, n: i32) {
        self.repo_list_mut().wheel(n);
    }

    pub(crate) fn repo_list_gesture(&mut self, g: &iyakki_ui_sdk::event::Gesture) {
        self.repo_list_mut().gesture(g);
    }

    fn repo_list_mut(&mut self) -> &mut ListView {
        match self.hosts.tab {
            RepoTab::Files | RepoTab::Details => &mut self.hosts.files,
            RepoTab::Branches => &mut self.hosts.branch_list,
            RepoTab::Tags => &mut self.hosts.tag_list,
            RepoTab::Issues => &mut self.hosts.issue_list,
            RepoTab::Pulls => &mut self.hosts.pull_list,
        }
    }

    fn activate_repo_row(&mut self) {
        let id = self.repo_list_mut().cursor_id().map(String::from);
        let Some(id) = id else { return };
        match self.hosts.tab {
            RepoTab::Files => self.open_entry(&id),
            RepoTab::Issues => self.open_issue(&id, false),
            RepoTab::Pulls => self.open_issue(&id, true),
            _ => {}
        }
    }

    pub(crate) fn repo_tab_changed(&mut self) {
        if let Some(i) = self.hosts.tabs.take_changed() {
            if let Some((t, _)) = TABS.get(i) {
                self.choose_repo_tab(*t);
            }
        }
    }

    /// An action number of the host screens; true when it was theirs.
    pub(crate) fn action_hosts(&mut self, a: u32) -> bool {
        if self.hosts.list.owns(a) && self.screen == Screen::Hosts {
            self.hosts.list.action(a);
            if let Some(id) = self.hosts.list.take_activated() {
                self.open_host(&id);
            }
            return true;
        }
        if self.hosts.table.owns(a) {
            self.hosts.table.action(a);
            if let Some(id) = self.hosts.table.take_activated() {
                self.open_repo(&id);
            }
            return true;
        }
        if self.hosts.tabs.owns(a) {
            self.hosts.tabs.action(a);
            self.repo_tab_changed();
            return true;
        }
        for (list_base, tab) in [(REPO_LIST, RepoTab::Files), (REFS_LIST, RepoTab::Branches), (REFS_LIST + 100, RepoTab::Tags), (REFS_LIST + 200, RepoTab::Issues), (REFS_LIST + 300, RepoTab::Pulls)] {
            if tab == self.hosts.tab && (list_base..list_base + 100).contains(&a) && self.screen == Screen::Repo {
                let l = self.repo_list_mut();
                l.action(a);
                if let Some(id) = l.take_activated() {
                    match tab {
                        RepoTab::Files => self.open_entry(&id),
                        RepoTab::Issues => self.open_issue(&id, false),
                        RepoTab::Pulls => self.open_issue(&id, true),
                        _ => {}
                    }
                }
                return true;
            }
        }
        // F-SDK-7484: a tap on a link or on the Copy button of a code block of the README: the words go to the copy slot, nothing is opened
        if let Some(md) = self.hosts.text.as_mut().and_then(|t| t.md.as_mut()).filter(|m| m.owns(a)) {
            let ev = md.action(a);
            self.readme_event(ev);
            return true;
        }
        if self.hosts.scroll.owns(a) {
            self.hosts.scroll.action(a);
            return true;
        }
        match a {
            A_MORE_REPOS => self.more_repos(),
            A_MORE_ISSUES => self.more_issues(),
            A_FILTER_REPOS => self.hosts.filtering = true,
            A_UP => self.back_host(),
            A_README => self.open_readme(),
            A_CLONE_REPO => self.begin_clone_open(),
            A_COPY_CLONE => self.copy_address(false),
            A_COPY_WEB => self.copy_address(true),
            A_OPEN_WEB => self.ask_open_web(),
            A_WEB_PICTURES => self.ask_web_pictures(),
            A_COPY_SSH => self.copy_ssh_address(),
            A_OPEN_HOSTS => self.open_hosts(),
            _ => return false,
        }
        true
    }

    // ---- drawing
    /// The buttons of the host screens' top row.
    pub(crate) fn host_buttons(&self) -> Vec<(String, u32)> {
        let mut v: Vec<(String, u32)> = vec![("Back".into(), A_BACK)];
        match self.screen {
            Screen::Repos => {
                v.push((if self.hosts.filter.is_empty() { "Filter".into() } else { format!("Filter: {}", self.hosts.filter) }, A_FILTER_REPOS));
                if self.hosts.more {
                    v.push(("More repositories".into(), A_MORE_REPOS));
                }
            }
            Screen::Repo => {
                if self.hosts.tab == RepoTab::Files && !self.hosts.path.is_empty() {
                    v.push(("Up".into(), A_UP));
                }
                if self.hosts.tab == RepoTab::Files && self.readme_path().is_some() {
                    v.push(("README".into(), A_README));
                }
                if self.more_issues_offered() {
                    v.push((if self.hosts.tab == RepoTab::Pulls { "More pull requests" } else { "More issues" }.into(), A_MORE_ISSUES));
                }
                v.push(("Clone".into(), A_CLONE_REPO));
                v.push(("Copy clone address".into(), A_COPY_CLONE));
                v.push(("Copy web address".into(), A_COPY_WEB));
            }
            Screen::Text => {
                if self.hosts.text.as_ref().is_some_and(|t| t.web_waiting > 0) {
                    v.push(("Show web pictures".into(), A_WEB_PICTURES));
                }
            }
            _ => {}
        }
        v
    }

    /// The addresses of the open repository: the one to clone from and the one of its page on the host, from the connection's address.
    pub(crate) fn repo_addresses(&self) -> Option<(String, String)> {
        let (h, r) = (self.hosts.host.as_ref()?, self.hosts.repo.as_ref()?);
        let host = h.host.trim().trim_end_matches('/');
        if host.is_empty() || r.full_name.is_empty() {
            return None;
        }
        // The host's own answer keeps the scheme and the port of the connection (KI-26400); the name-only build is the fallback.
        let (own_clone, own_web) = (r.clone_url.trim(), r.web_url.trim());
        let base = if host.contains("://") { host.to_string() } else { format!("https://{host}") };
        let clone = if own_clone.is_empty() { format!("{base}/{}.git", r.full_name) } else { own_clone.to_string() };
        let page = if own_web.is_empty() { format!("{base}/{}", r.full_name) } else { own_web.to_string() };
        Some((clone, page))
    }

    /// Put the SSH clone address of the open repository, as its host gave it, in the copy slot and say so (F-SDK-7484); a host that gave none is said in words.
    pub(crate) fn copy_ssh_address(&mut self) {
        match self.hosts.repo.as_ref() {
            Some(r) if !r.ssh_url.is_empty() => {
                let t = r.ssh_url.clone();
                self.port.copy(&t);
                self.say(&format!("Copied {t}"), true);
            }
            Some(_) => self.say("This repository has no SSH address from its host.", false),
            None => self.say("Open a repository of a connection first.", false),
        }
    }

    /// "Open on the web" (F-SDK-7485): ask first, then hand the repository's page to the browser. The app never opens a page itself: the shell
    /// takes the request (`take_request`) and opens the Browser on it. To remove: delete this, `hand_to_browser`, `Modal::OpenWeb` and the button.
    pub(crate) fn ask_open_web(&mut self) {
        match self.repo_addresses() {
            Some((_, page)) => {
                let text = format!("{page}\n\nThe page opens in the Browser. Nothing is sent from this computer except the request for the page.");
                self.status = None;
                self.modal = Modal::OpenWeb(Box::new(Dialog::confirm(A_DLG, "Open this page?", &text, "Open in the browser", false)), page);
            }
            None => self.say("Open a repository of a connection first.", false),
        }
    }

    /// The person said yes (or the assistant's approval did): the shell is asked to open the Browser on `url`, taken once.
    pub(crate) fn hand_to_browser(&mut self, url: &str) {
        self.request = Some(("browser".to_string(), format!("newtab:{url}")));
        self.say(&format!("Opening {url} in the browser."), true);
    }

    /// Put the clone address (or the address of the repository's page) in the copy slot and say so.
    pub(crate) fn copy_address(&mut self, web: bool) {
        match self.repo_addresses() {
            Some((clone, page)) => {
                let t = if web { page } else { clone };
                self.port.copy(&t);
                self.say(&format!("Copied {t}"), true);
            }
            None => self.say("Open a repository of a connection first.", false),
        }
    }

    pub(crate) fn draw_hosts(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let body = m.size(TypeRole::Body);
        if area.h < self.list_need(m) {
            return;
        }
        match self.screen {
            Screen::Hosts => {
                if self.hosts.rows.is_empty() {
                    let t = fit(c, body, "No git host is connected. Connect one in Settings, Git hosts.", TextStyle::Regular, area.w);
                    c.text(area.x, area.y, body, th.muted, &t, TextStyle::Regular);
                    return;
                }
                self.hosts.list.draw(c, th, m, area);
            }
            Screen::Repos => self.draw_repos(c, th, m, area),
            Screen::Repo => self.draw_repo(c, th, m, area),
            Screen::Text => self.draw_text(c, th, m, area),
            _ => {}
        }
    }

    fn draw_repos(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let (body, cap) = (m.size(TypeRole::Body), m.size(TypeRole::Caption));
        let mut y = area.y;
        let name = self.hosts.host.as_ref().map(|h| format!("{} \u{b7} {}", h.name, h.host)).unwrap_or_default();
        let t = fit(c, body, &name, TextStyle::Bold, area.w);
        c.text(area.x, y, body, th.text, &t, TextStyle::Bold);
        y += body * ROW_EM;
        let count = match &self.hosts.repos_load {
            Load::Loading => "Reading the repositories\u{2026}".to_string(),
            Load::Failed(e) => e.clone(),
            _ => format!("{} repositor{}{}", self.hosts.repos.len(), if self.hosts.repos.len() == 1 { "y" } else { "ies" }, if self.hosts.more { " so far" } else { "" }),
        };
        let col = if matches!(self.hosts.repos_load, Load::Failed(_)) { th.err } else { th.muted };
        let t = fit(c, cap, &count, TextStyle::Regular, area.w);
        c.text(area.x, y, cap, col, &t, TextStyle::Regular);
        y += cap * ROW_EM + m.gap(Space::Sm);
        if self.hosts.table.rows().is_empty() {
            if matches!(self.hosts.repos_load, Load::Ready(_)) {
                let msg = if self.hosts.filter.is_empty() { "This connection lists no repository." } else { "No repository matches the filter." };
                c.text(area.x, y, body, th.dim, msg, TextStyle::Regular);
            }
            return;
        }
        let rest = Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0));
        if rest.h >= self.list_need(m) {
            self.hosts.table.draw(c, th, m, rest);
        }
    }

    fn draw_repo(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let (large, body, cap) = (m.size(TypeRole::Large), m.size(TypeRole::Body), m.size(TypeRole::Caption));
        let mut y = area.y;
        if let Some(r) = &self.hosts.repo {
            let t = fit(c, large, &r.full_name, TextStyle::Bold, area.w);
            c.text(area.x, y, large, th.text, &t, TextStyle::Bold);
            y += large * ROW_EM;
            let mut facts: Vec<String> = Vec::new();
            facts.push(if r.private { "private".into() } else { "public".into() });
            if r.fork {
                facts.push("a fork".into());
            }
            if r.archived {
                facts.push("archived".into());
            }
            if let Some(s) = r.stars {
                facts.push(format!("{s} star{}", if s == 1 { "" } else { "s" }));
            }
            if !r.license.is_empty() {
                facts.push(r.license.clone());
            }
            let t = fit(c, cap, &facts.join(" \u{b7} "), TextStyle::Regular, area.w);
            c.text(area.x, y, cap, th.muted, &t, TextStyle::Regular);
            y += cap * ROW_EM + m.gap(Space::Sm);
        }
        if area.bottom() - y < m.control_h() {
            return;
        }
        y += self.hosts.tabs.draw(c, th, m, Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0))) + m.gap(Space::Md);
        let room = Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0));
        if room.h < self.list_need(m) {
            return;
        }
        let say_load = |c: &mut dyn Canvas, load_text: &str, col: [u8; 4]| {
            let t = fit(c, body, load_text, TextStyle::Regular, room.w);
            c.text(room.x, room.y, body, col, &t, TextStyle::Regular);
        };
        match self.hosts.tab {
            RepoTab::Files => match &self.hosts.dir {
                Load::Ready(rows) if rows.is_empty() => say_load(c, "This directory is empty.", th.muted),
                Load::Ready(_) => {
                    let path = if self.hosts.path.is_empty() { "/".to_string() } else { format!("/{}", self.hosts.path) };
                    let t = fit(c, cap, &path, TextStyle::Mono, room.w);
                    c.text(room.x, room.y, cap, th.dim, &t, TextStyle::Mono);
                    let list = Rect::new(room.x, room.y + cap * ROW_EM, room.w, (room.h - cap * ROW_EM).max(0.0));
                    self.hosts.files.draw(c, th, m, list);
                }
                Load::Failed(e) => say_load(c, e, th.err),
                _ => say_load(c, "Reading the files\u{2026}", th.dim),
            },
            RepoTab::Branches | RepoTab::Tags => match &self.hosts.refs {
                Load::Ready(r) => {
                    let (empty, list, what) = if self.hosts.tab == RepoTab::Branches { (r.branches.is_empty(), &mut self.hosts.branch_list, "branches") } else { (r.tags.is_empty(), &mut self.hosts.tag_list, "tags") };
                    if empty {
                        say_load(c, &format!("This repository has no {what}."), th.muted);
                    } else {
                        list.draw(c, th, m, room);
                    }
                }
                Load::Failed(e) => say_load(c, e, th.err),
                _ => say_load(c, "Reading\u{2026}", th.dim),
            },
            RepoTab::Issues | RepoTab::Pulls => {
                let pulls = self.hosts.tab == RepoTab::Pulls;
                let (load, list) = if pulls { (&self.hosts.pulls, &mut self.hosts.pull_list) } else { (&self.hosts.issues, &mut self.hosts.issue_list) };
                match load {
                    Load::Ready(rows) if rows.is_empty() => say_load(c, if pulls { "No pull requests." } else { "No issues." }, th.muted),
                    Load::Ready(_) => list.draw(c, th, m, room),
                    Load::Failed(e) => say_load(c, e, th.err),
                    _ => say_load(c, "Reading\u{2026}", th.dim),
                }
            }
            RepoTab::Details => {
                let Some(r) = &self.hosts.repo else { return };
                let mut yy = room.y;
                let mut rows: Vec<(&str, String)> = vec![("Description", if r.description.is_empty() { "none".into() } else { r.description.clone() }), ("Default branch", r.default_branch.clone()), ("License", if r.license.is_empty() { "none given".into() } else { r.license.clone() })];
                if let Some(k) = r.size_kb {
                    rows.push(("Size", size_text(k * 1024)));
                }
                if r.updated > 0 {
                    rows.push(("Updated", fmt_time(r.updated)));
                }
                let key_w = m.em(9.0);
                for (k, v) in rows {
                    let t = fit(c, body, k, TextStyle::Bold, key_w);
                    c.text(room.x, yy, body, th.dim, &t, TextStyle::Bold);
                    let lines = wrap(c, body, TextStyle::Regular, &v, (room.w - key_w).max(0.0));
                    for l in &lines {
                        c.text(room.x + key_w, yy, body, th.text, l, TextStyle::Regular);
                        yy += body * ROW_EM;
                    }
                    if lines.is_empty() {
                        yy += body * ROW_EM;
                    }
                }
                // the two things to do with the repository's page and address (F-SDK-7485, F-SDK-7484): here, not in the top row, which has no room for them
                // at a large text size on a phone. Remove with the actions `A_OPEN_WEB` and `A_COPY_SSH`.
                let mut specs = vec![ButtonSpec::new("Open on the web", A_OPEN_WEB, false)];
                if !r.ssh_url.is_empty() {
                    specs.push(ButtonSpec::new("Copy SSH address", A_COPY_SSH, false));
                }
                widgets::button_flow(c, th, m, Rect::new(room.x, yy + m.gap(Space::Md), room.w, (room.bottom() - yy - m.gap(Space::Md)).max(0.0)), &specs);
            }
        }
    }

    fn draw_text(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let (body, cap) = (m.size(TypeRole::Body), m.size(TypeRole::Caption));
        let mut y = area.y;
        let title = self.hosts.text.as_ref().map(|t| t.title.clone()).unwrap_or_default();
        let t = fit(c, body, &title, TextStyle::Bold, area.w);
        c.text(area.x, y, body, th.text, &t, TextStyle::Bold);
        y += body * ROW_EM + m.gap(Space::Sm);
        let mono = matches!(self.hosts.text.as_ref().map(|t| &t.source), Some(TextSource::File { .. })) && matches!(self.hosts.text.as_ref().map(|t| &t.body), Some(Load::Ready(FileView::Text(_))));
        let lines = self.text_lines();
        let area = Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0));
        // F-SDK-7484: a picture file is drawn, as large as the page allows with its shape kept, with what it is said under it
        if let Some(Load::Ready(FileView::Picture { pic, .. })) = self.hosts.text.as_ref().map(|t| &t.body) {
            let cap_h = m.leading(cap) * lines.len().max(1) as f32 + m.gap(Space::Sm);
            let (room_w, room_h) = (area.w, (area.h - cap_h).max(0.0));
            let (iw, ih) = (pic.0.width as f32, pic.0.height as f32);
            let k = (room_w / iw).min(room_h / ih).max(0.0);
            let (w, h) = (iw * k, ih * k);
            if w >= 1.0 && h >= 1.0 {
                c.image(Rect::new(area.x, area.y, w, h), &pic.0);
                c.hit(Rect::new(area.x, area.y, w, h), Hit::new(0, "The picture of the file", Role::Image));
            }
            let mut ty = area.y + h + m.gap(Space::Sm);
            for l in &lines {
                let t = fit(c, cap, l, TextStyle::Regular, area.w);
                c.text(area.x, ty, cap, th.text, &t, TextStyle::Regular);
                ty += m.leading(cap);
            }
            return;
        }
        let mut scroll = std::mem::replace(&mut self.hosts.scroll, ScrollArea::new(TEXT_SCROLL));
        // a README is drawn as Markdown (F-SDK-7484): no marker left on the screen, links and code blocks as the widget draws them
        if let Some(md) = self.hosts.text.as_mut().and_then(|t| t.md.as_mut()) {
            scroll.draw(c, th, m, area, &mut |cc, view| md.draw_in_scroll(cc, th, m, view, (area.x, area.y - view.top)));
            self.hosts.scroll = scroll;
            return;
        }
        scroll.draw(c, th, m, area, &mut |cc, view| {
            let mut yy = 0.0;
            for l in lines.iter().take(MAX_FILE_LINES) {
                if mono {
                    if yy + m.leading(cap) >= view.top && yy <= view.top + view.h {
                        let t = fit(cc, cap, l, TextStyle::Mono, view.w);
                        cc.text(0.0, yy, cap, th.text, &t, TextStyle::Mono);
                    }
                    yy += m.leading(cap);
                } else {
                    let rows = wrap(cc, body, TextStyle::Regular, l, view.w);
                    let rows = if rows.is_empty() { vec![String::new()] } else { rows };
                    let h = rows.len() as f32 * m.leading(body);
                    if yy + h >= view.top && yy <= view.top + view.h {
                        for (i, r) in rows.iter().enumerate() {
                            cc.text(0.0, yy + i as f32 * m.leading(body), body, th.text, r, TextStyle::Regular);
                        }
                    }
                    yy += h;
                }
            }
            yy
        });
        self.hosts.scroll = scroll;
    }
}

fn repo_columns() -> Vec<Column> {
    vec![Column::weight(NAME_COL, NAME_COL, 0.34), Column::weight("Description", "Description", 0.4).priority(2), Column::weight("Updated", "Updated", 0.16).priority(1), Column::weight("Stars", "Stars", 0.1).priority(1).right()]
}

/// `1.5 MB`, `900 B`: a size for a row.
pub fn size_text(bytes: u64) -> String {
    const K: f64 = 1024.0;
    let b = bytes as f64;
    if b < K {
        format!("{bytes} B")
    } else if b < K * K {
        format!("{:.1} KB", b / K)
    } else {
        format!("{:.1} MB", b / (K * K))
    }
}
