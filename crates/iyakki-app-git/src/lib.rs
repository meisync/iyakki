//! GIT on the UI SDK (owner decision 2026-11-26: every app uses the SDK; moved from the native tile `iyakki-tile-git`): the repositories on this computer,
//! where each one stands (branch, ahead and behind, the changed files), its log, and the diff of a changed file or of a commit (F-SDK-947), and since the
//! second slice (F-SDK-1520) the writes that stay on this computer: stage, unstage and commit. Every write asks: the port PLANS it, the person answers a
//! Material dialog that lists the files and the message, and only a yes RUNS it (the app never writes by a key alone).
//!
//! The third slice adds, in the same way: a commit with a paragraph and a sign-off line, amend the last commit (never after it was pushed), the branches page (create and
//! switch), the parts (hunks) of a file to stage (`net.rs`); fetch, pull, push and the clone of a repository of a host as jobs the port runs and the app watches, with a
//! question for a host key it has not seen (`net.rs`); the hosts the person connected, their repositories as a table with sort and filter, and one repository with its files,
//! README, branches, tags, issues, pull requests and details, read only (`hosts.rs`); and the reads of a clone that never hold the screen (a spinner and Stop waiting).
//!
//! Written only against `iyakki-ui-sdk`: everything comes through a [`GitPort`] (the shell's over the person's Repositories folder and the AI IDE's
//! workspaces; [`MemGit`] in tests and in the browser preview). Three levels: the clones, one clone (Changes and History), one diff. A wide pane keeps
//! the list of clones on the left at every level; a narrow one shows one level at a time with a Back button.
//!
//! * Up and Down choose a row, Enter opens it (a clone, then a changed file or a commit), Esc goes back one level and out of the app from the list.
//! * `/` or a tap on Search puts the keys in the search of the list (a printable key is only a search key after that); Esc clears it and gives the keys back.
//! * Left and Right (or `1` and `2`) change between Changes and History, `r` reads again, `m` loads older commits, `c` copies the diff.
//! * The wheel, a trackpad, a finger and the bar scroll a diff; the wheel goes to the list or the diff under the pointer.
//! * Changes: `s` stages the chosen file, `u` unstages it, `a` stages every changed file, `c` writes a commit message and then asks; each shows its card first.

use iyakki_ui_sdk::app::{Flow, UiApp};
use iyakki_ui_sdk::canvas::{fit, Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::diffview::{DiffLayout, DiffView};
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
pub use iyakki_ui_sdk::git::MemGit;
use iyakki_ui_sdk::git::{BranchRow, Change, CloneInfo, Commit, CopilotItem, GitOp, GitPort, Load, NetOp, Working, LOG_PAGE};
use iyakki_ui_sdk::listview::{Item, ListView, Select};
use iyakki_ui_sdk::modal::Dialog;
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::scrollroute::ScrollRoute;
use iyakki_ui_sdk::size::{SizeClass, TypeRole};
use iyakki_ui_sdk::tabs::TabStrip;
use iyakki_ui_sdk::tokens::Space;
use iyakki_ui_sdk::widgets::{self, ButtonSpec};

mod address;
mod chat_tools;
mod hosts;
mod net;

use address::{A_CLONE_ADDRESS, A_OPEN_WORKSPACE};

pub use chat_tools::tool_specs;
pub use hosts::{size_text, RepoTab};

use hosts::{HostState, A_OPEN_HOSTS};
use net::{message_form, JobView, Parts, Waiting, A_MORE_ACTIONS, A_NEW_BRANCH, A_STAGE_PARTS, A_STOP_WAITING, A_SWITCH};

/// The app id (the shell and the policy know GIT by this id too).
pub const ID: &str = "git";

/// One line of key help for the header.
pub const HINT: &str = "Enter open · Esc back · / search · Left/Right changes or history · s stage · u unstage · a stage all · c commit · e amend · b branches · f fetch · l pull · p push · h hosts · r read again";

/// The lines of the help popup.
pub const HELP: [&str; 9] = [
    "Up, Down · choose a repository, then a changed file or a commit. Enter opens it; Esc goes back one level and out of the app from the list.",
    "/ · type in the search of the list (or tap Search); Esc clears it and gives the keys back.",
    "Left, Right (or 1 and 2) · change between Changes (what differs from the last commit) and History (the commits of the branch).",
    "r · read the repository again. m · load older commits.",
    "c · copy the diff. The wheel, a trackpad, a finger and the bar scroll it; Up, Down, Page Up and Page Down too.",
    "On Changes: s stages the chosen file, u takes it out of the next commit again, a stages every changed file, c asks for a message and commits what is staged. Each one shows what it will do and waits for your yes.",
    "A commit is not pushed. e amends the last commit (never one that is already on the host), x chooses parts of a changed file to stage, b opens the branches (n makes one, Enter switches).",
    "f fetches, l pulls (fast-forward only) and p pushes the open repository; each shows what it will do and waits for your yes. A host you have not seen before shows its key first. Esc or Stop waiting lets go of a job that runs.",
    "h opens the hosts you connected: choose one for its repositories (/ filters, a tap on a header sorts, m loads more), then a repository for its files, README, branches, tags, issues, pull requests and details; C clones it (asks first).",
];

const A_BACK: u32 = 1;
const A_REFRESH: u32 = 2;
const A_COPY: u32 = 3;
const A_MORE: u32 = 4;
const A_STAGE: u32 = 5;
const A_UNSTAGE: u32 = 6;
const A_STAGE_ALL: u32 = 7;
const A_COMMIT: u32 = 8;
const A_CLONES_HOSTS: u32 = 9;
// KI-14301: these two sat at 11 and 12, inside the tab strip's range (A_TABS 10 and the 24 numbers after it), so the strip took the press. 36 and 37 are free (60 to 69 are the host screens' numbers).
const A_DIFF_LAYOUT: u32 = 36;
const A_DIFF_WRAP: u32 = 37;
/// F-SDK-5950: "Apply to my branch" on a Copilot cloud result's diff.
const A_COPILOT_APPLY: u32 = 90;
const A_FORM: u32 = 800;
const A_DLG: u32 = 1500;
const A_TABS: u32 = 10;
const CLONES_BASE: u32 = 100;
const ITEMS_BASE: u32 = 300;
const DIFF_BASE: u32 = 500;

/// The scroll regions of the page (`ScrollRoute`).
const REGION_CLONES: u8 = 1;
const REGION_PANE: u8 = 2;

/// A line of text is this many text heights high.
const ROW_EM: f32 = 1.4;
/// The share of the width the list of clones takes on a wide pane (at most `LIST_EM` text heights).
const LIST_SHARE: f32 = 0.32;
const LIST_EM: f32 = 26.0;
/// The most characters of a commit subject or a path a list row keeps.
const LABEL_CHARS: usize = 120;
/// The list needs room for the search field, one row and the count line: this many control heights, the count line and the panel's padding twice.
const LIST_CONTROLS: f32 = 3.0;

/// The three levels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Clones,
    Clone,
    Diff,
    Branches,
    Parts,
    /// The actions of the open clone that do not fit in the top row.
    More,
    Hosts,
    Repos,
    Repo,
    Text,
}

impl Screen {
    /// The screens of the hosts: they use the whole width, with no list of clones beside them.
    fn is_host(self) -> bool {
        matches!(self, Screen::Hosts | Screen::Repos | Screen::Repo | Screen::Text)
    }
}

/// What the message form is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MsgKind {
    Commit,
    Amend,
}

/// Which list one clone shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Changes,
    History,
}

/// The question the person is answering, over the page.
enum Modal {
    None,
    /// The commit (or amend) message.
    Message(Box<ModalForm>, MsgKind),
    /// The name of a new branch.
    NewBranch(Box<ModalForm>),
    /// What a write will do, with Cancel and the main button.
    Ask(Box<Dialog>, GitOp),
    /// What a commit or an amend will do, with a button that also adds a sign-off line.
    AskSign(Box<Dialog>, GitOp),
    /// What a fetch, pull or push will do (the clone's id).
    Net(Box<Dialog>, NetOp, String),
    /// What a clone will do, with a button for the clone and one for the clone with its submodules.
    CloneForm(Box<Dialog>, NetOp, String),
    /// A host's key to compare.
    HostKey(Box<Dialog>),
    /// "Clone from address…": the form, and whether the person typed the folder name (until then it follows the address).
    CloneAddress(Box<ModalForm>, bool),
    /// What a clone from an address will do (its card), and the folder it makes.
    CloneAddressAsk(Box<Dialog>, NetOp, String),
    /// F-SDK-5950: what applying a Copilot cloud pull request to a new local branch will do (the task's id); the second yes after the diff was shown.
    CopilotApply(Box<Dialog>, String),
    /// "Open on the web" (F-SDK-7485): the address of the repository's page, asked before it goes to the browser. Remove with the button.
    OpenWeb(Box<Dialog>, String),
    /// F-SDK-9975b: the README's pictures at a web address, asked before any is fetched.
    WebPictures(Box<Dialog>),
}

pub struct GitApp {
    port: Box<dyn GitPort>,
    modal: Modal,
    /// The folder of the last clone from an address that ran well: the button after it opens it as an AI IDE workspace.
    cloned: Option<String>,
    screen: Screen,
    // ---- the clones
    clones: Vec<CloneInfo>,
    list: ListView,
    // ---- the open clone
    open: Option<CloneInfo>,
    working: Option<Working>,
    commits: Vec<Commit>,
    more: bool,
    tabs: TabStrip,
    items: ListView,
    // ---- the open diff
    diff: DiffView,
    /// Long lines wrapped (the default) or kept whole and moved sideways.
    diff_wrap: bool,
    diff_title: String,
    diff_note: Option<String>,
    /// F-SDK-5950: the Copilot cloud results of the open clone's More page, and the one whose diff is open (a diff of anything else has none).
    copilot: Vec<CopilotItem>,
    copilot_open: Option<String>,
    // ---- the page
    status: Option<(String, bool)>,
    filter_focus: bool,
    route: ScrollRoute,
    // ---- the third slice
    waiting: Option<Waiting>,
    /// The write that is on its way while `waiting` is `Waiting::Write` (F-SDK-2104).
    pending_write: Option<(CloneInfo, GitOp)>,
    last_read: u64,
    job: JobView,
    branches: Vec<BranchRow>,
    branch_list: ListView,
    parts: Option<Parts>,
    more_list: ListView,
    hosts: HostState,
    /// The clock of the last frame, for the spinner.
    now_ms: u64,
    /// What the app asks the shell to open (the browser on a repository's page, F-SDK-7485): the app id and the item, taken once by `take_request`.
    request: Option<(String, String)>,
}

fn cut(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

impl GitApp {
    /// The app over a port; it reads the clones at once.
    pub fn new(port: Box<dyn GitPort>) -> GitApp {
        let mut app = GitApp {
            port,
            modal: Modal::None,
            cloned: None,
            screen: Screen::Clones,
            clones: Vec::new(),
            list: ListView::new(CLONES_BASE, Select::Single),
            open: None,
            working: None,
            commits: Vec::new(),
            more: false,
            tabs: TabStrip::segmented(A_TABS, &["Changes", "History"]),
            items: ListView::new(ITEMS_BASE, Select::Single),
            diff: {
                let mut d = DiffView::new(DIFF_BASE);
                d.set_word_marks(true);
                d.set_syntax(true);
                d
            },
            diff_wrap: true,
            diff_title: String::new(),
            diff_note: None,
            copilot: Vec::new(),
            copilot_open: None,
            status: None,
            filter_focus: false,
            route: ScrollRoute::new(),
            waiting: None,
            pending_write: None,
            last_read: 0,
            job: JobView::default(),
            branches: Vec::new(),
            branch_list: ListView::new(net::BRANCH_BASE, Select::Single),
            parts: None,
            more_list: ListView::new(net::MORE_BASE, Select::Single),
            hosts: HostState::new(),
            now_ms: 0,
            request: None,
        };
        app.items.pick.searchable = false;
        app.reload();
        app
    }

    /// An app over a port that does not answer: what a host shows before it has the core (it says so in words).
    pub fn empty() -> GitApp {
        let p = MemGit::new();
        p.fail_next("The repositories are not available now.");
        GitApp::new(Box::new(p))
    }

    // ---- what a test or the shell may read
    pub fn screen(&self) -> Screen {
        self.screen
    }
    pub fn tab(&self) -> Tab {
        if self.tabs.selected() == 0 { Tab::Changes } else { Tab::History }
    }
    /// The names on the list of clones now (after the search).
    pub fn shown(&self) -> Vec<String> {
        self.list.shown()
    }
    pub fn clone_names(&self) -> Vec<String> {
        self.clones.iter().map(|c| c.name.clone()).collect()
    }
    /// The name of the open clone.
    pub fn open_name(&self) -> Option<&str> {
        self.open.as_ref().map(|c| c.name.as_str())
    }
    pub fn working(&self) -> Option<&Working> {
        self.working.as_ref()
    }
    pub fn commits(&self) -> &[Commit] {
        &self.commits
    }
    pub fn status(&self) -> Option<&(String, bool)> {
        self.status.as_ref()
    }
    pub fn diff_title(&self) -> &str {
        &self.diff_title
    }
    /// The open diff as plain text (what Copy puts in the copy slot).
    pub fn diff_text(&self) -> String {
        self.diff.text()
    }
    /// (files, added lines, removed lines) of the open diff.
    pub fn diff_summary(&self) -> (usize, u32, u32) {
        self.diff.summary()
    }

    /// Whether a question is open over the page.
    pub fn asking(&self) -> bool {
        !matches!(self.modal, Modal::None)
    }

    /// The title of the question open now (`Commit message`, or the verb of the write the card asks about).
    pub fn question(&self) -> Option<String> {
        match &self.modal {
            Modal::None => None,
            Modal::Message(f, _) | Modal::NewBranch(f) => Some(f.title.clone()),
            Modal::Ask(_, op) | Modal::AskSign(_, op) => Some(op.verb().to_string()),
            Modal::Net(_, op, _) | Modal::CloneForm(_, op, _) => Some(op.verb().to_string()),
            Modal::HostKey(_) => Some("host key".to_string()),
            Modal::CloneAddress(f, _) => Some(f.title.clone()),
            Modal::CloneAddressAsk(_, op, _) => Some(op.verb().to_string()),
            Modal::OpenWeb(..) => Some("open on the web".to_string()),
            Modal::WebPictures(..) => Some("web pictures".to_string()),
            Modal::CopilotApply(..) => Some("apply copilot".to_string()),
        }
    }

    fn say(&mut self, text: &str, good: bool) {
        self.status = Some((cut(text, 300), good));
    }

    // ---- the clones
    /// Read the clones again (the open clone too, when there is one).
    pub fn reload(&mut self) {
        self.reload_inner();
    }

    fn reload_inner(&mut self) {
        match self.port.clones_load() {
            Load::Ready(rows) => {
                self.waiting = None;
                self.status = None;
                self.clones = rows;
            }
            Load::Failed(e) => {
                self.waiting = None;
                self.say(&e, false);
            }
            _ => {
                self.waiting = Some(Waiting::Clones);
                return;
            }
        }
        let items = self.clones.iter().map(|c| Item::new(&c.id, &c.name).with_detail(&c.branch)).collect();
        self.list.set_items(items);
        if let Some(o) = self.open.clone() {
            if self.clones.iter().any(|c| c.id == o.id) {
                self.read_clone(&o);
            } else {
                self.open = None;
                self.screen = Screen::Clones;
            }
        }
    }

    /// Read where one clone stands and the first page of its log (as reads that do not hold the screen: a slow disk shows a spinner and Stop waiting).
    fn read_clone(&mut self, c: &CloneInfo) {
        self.reread_branches(&c.id);
        let w = self.port.working_load(&c.id);
        let l = self.port.log_load(&c.id, 0, LOG_PAGE);
        if matches!(w, Load::Loading) || matches!(l, Load::Loading) {
            self.waiting = Some(Waiting::Clone(c.id.clone()));
            return;
        }
        self.waiting = None;
        self.working = match w {
            Load::Ready(w) => Some(w),
            Load::Failed(e) => {
                self.say(&e, false);
                None
            }
            _ => None,
        };
        match l {
            Load::Ready((v, more)) => {
                self.commits = v;
                self.more = more;
            }
            Load::Failed(e) => {
                self.say(&e, false);
                self.commits.clear();
                self.more = false;
            }
            _ => {}
        }
        self.fill_items();
        self.reread_branches(&c.id);
    }

    /// KI-10101 / KI-12104: the Branches page shows what is there now (after a branch is made or switched, and on Refresh), not what it read when it opened.
    /// Called before the slow reads of the clone too, so a read that is still on its way does not leave the page as it was.
    fn reread_branches(&mut self, id: &str) {
        if self.screen == Screen::Branches {
            if let Ok(rows) = self.port.branches(id) {
                self.set_branches(rows);
            }
        }
    }

    fn open_clone(&mut self, id: &str) {
        let Some(c) = self.clones.iter().find(|c| c.id == id).cloned() else { return };
        self.status = None;
        self.open = Some(c.clone());
        self.read_clone(&c);
        self.screen = Screen::Clone;
        self.filter_focus = false;
    }

    /// The rows of the list under the tabs: the changed files, or the commits.
    fn fill_items(&mut self) {
        let items: Vec<Item> = match self.tab() {
            Tab::Changes => self
                .working
                .as_ref()
                .map(|w| {
                    w.changes
                        .iter()
                        .map(|ch| {
                            let mark = match (ch.staged, ch.unstaged) {
                                (true, true) => " staged + more",
                                (true, false) => " staged",
                                _ => "",
                            };
                            Item::new(&ch.path, &cut(&ch.path, LABEL_CHARS)).with_detail(&format!("{}{}", ch.kind.letter(), mark))
                        })
                        .collect()
                })
                .unwrap_or_default(),
            Tab::History => self.commits.iter().map(|c| Item::new(&c.sha, &cut(&c.subject(), LABEL_CHARS)).with_detail(&format!("{} · {}", c.short(), c.author))).collect(),
        };
        self.items.pick.searchable = self.tab() == Tab::History;
        self.items.pick.set_filter("");
        self.items.set_items(items);
    }

    fn change_tab(&mut self) {
        self.filter_focus = false;
        self.fill_items();
    }

    fn older_commits(&mut self) {
        let Some(c) = self.open.clone() else { return };
        if !self.more {
            return;
        }
        match self.port.log(&c.id, self.commits.len(), LOG_PAGE) {
            Ok((v, more)) => {
                self.commits.extend(v);
                self.more = more;
                self.fill_items();
            }
            Err(e) => self.say(&e, false),
        }
    }

    /// Open the diff of the row under the cursor of the open clone's list.
    fn open_diff(&mut self, id: &str) {
        let Some(c) = self.open.clone() else { return };
        let (title, res) = match self.tab() {
            Tab::Changes => (id.to_string(), self.port.change_diff(&c.id, id)),
            Tab::History => {
                let t = self.commits.iter().find(|k| k.sha == id).map(|k| format!("{} {}", k.short(), k.subject())).unwrap_or_else(|| id.to_string());
                (t, self.port.commit_diff(&c.id, id))
            }
        };
        match res {
            Ok(d) => {
                self.diff_note = d.files.is_empty().then(|| if d.too_large { "This change is too large to show here.".to_string() } else { "Git shows no lines for this change (a new, empty or binary file).".to_string() });
                self.diff.set(d);
                self.diff_title = cut(&title, LABEL_CHARS);
                self.copilot_open = None;
                self.screen = Screen::Diff;
                self.filter_focus = false;
            }
            Err(e) => self.say(&e, false),
        }
    }

    /// F-SDK-5950: show a Copilot cloud pull request's diff, read-only, labelled with where it comes from. "Apply to my branch" is its own yes.
    pub fn open_copilot(&mut self, task: &str) {
        let Some(item) = self.copilot.iter().find(|i| i.task == task).cloned().or_else(|| self.port.copilot_tasks().into_iter().find(|i| i.task == task)) else {
            return self.say("That Copilot result is not there any more.", false);
        };
        match self.port.copilot_diff(task) {
            Ok(d) => {
                self.diff_note = d.files.is_empty().then(|| if d.too_large { "This change is too large to show here.".to_string() } else { "Git shows no lines for this change (a new, empty or binary file).".to_string() });
                self.diff.set(d);
                self.diff_title = cut(&item.label(), LABEL_CHARS);
                self.copilot_open = Some(task.to_string());
                self.screen = Screen::Diff;
                self.filter_focus = false;
                self.status = None;
            }
            Err(e) => self.say(&e, false),
        }
    }

    /// The card for "Apply to my branch": what it will do, and that the person's branch and files stay as they are.
    fn ask_copilot_apply(&mut self) {
        let (Some(c), Some(task)) = (self.open.clone(), self.copilot_open.clone()) else { return };
        match self.port.copilot_plan(&c.id, &task) {
            Ok(plan) => {
                self.status = None;
                self.modal = Modal::CopilotApply(Box::new(Dialog::confirm(A_DLG, &plan.title, &plan.text(), &plan.confirm, false)), task);
            }
            Err(e) => self.say(&e, false),
        }
    }

    fn copilot_apply_yes(&mut self, task: &str) {
        let Some(c) = self.open.clone() else { return };
        match self.port.copilot_apply(&c.id, task) {
            Ok(t) => {
                self.screen = Screen::Clone;
                self.copilot_open = None;
                self.write_done(&c, Ok(t));
            }
            Err(e) => self.say(&e, false),
        }
    }

    // ---- the writes: plan, ask, run

    /// The changed file under the cursor of the Changes list.
    fn cursor_change(&self) -> Option<&Change> {
        if self.screen != Screen::Clone || self.tab() != Tab::Changes {
            return None;
        }
        let id = self.items.cursor_id()?;
        self.working.as_ref()?.changes.iter().find(|c| c.path == id)
    }

    fn any(&self, f: impl Fn(&Change) -> bool) -> bool {
        self.working.as_ref().is_some_and(|w| w.changes.iter().any(f))
    }

    /// Ask the port what an op comes to and put the card in front of the person; a refusal is said in words and nothing opens.
    fn ask(&mut self, op: GitOp) {
        let Some(c) = self.open.clone() else { return };
        match self.port.plan(&c.id, &op) {
            Ok(plan) => {
                self.status = None;
                self.modal = Modal::Ask(Box::new(Dialog::confirm(A_DLG, &plan.title, &plan.text(), &plan.confirm, false)), op);
            }
            Err(e) => self.say(&e, false),
        }
    }

    fn stage_cursor(&mut self, stage: bool) {
        let Some(ch) = self.cursor_change() else { return self.say("Choose a changed file first.", false) };
        let path = ch.path.clone();
        self.ask(if stage { GitOp::Stage(vec![path]) } else { GitOp::Unstage(vec![path]) });
    }

    fn start_commit(&mut self) {
        if self.screen != Screen::Clone || self.tab() != Tab::Changes {
            return;
        }
        if !self.any(|c| c.staged) {
            return self.say("Nothing is staged: stage the files to commit first.", false);
        }
        self.status = None;
        self.filter_focus = false;
        self.modal = Modal::Message(Box::new(message_form(MsgKind::Commit)), MsgKind::Commit);
    }

    /// The person said yes: do it, read the clone again and say what happened.
    fn run_op(&mut self, op: GitOp) {
        let Some(c) = self.open.clone() else { return };
        match self.port.run_load(&c.id, &op) {
            Load::Idle => {}
            Load::Loading => {
                self.pending_write = Some((c.clone(), op));
                self.waiting = Some(Waiting::Write(c.id));
            }
            Load::Ready(t) => self.write_done(&c, Ok(t)),
            Load::Failed(e) => self.write_done(&c, Err(e)),
        }
    }

    /// The beat asks again for a write that was on its way.
    pub(crate) fn poll_write(&mut self) {
        let Some((c, op)) = self.pending_write.clone() else {
            self.waiting = None;
            return;
        };
        match self.port.run_load(&c.id, &op) {
            Load::Idle | Load::Loading => {}
            Load::Ready(t) => {
                self.waiting = None;
                self.pending_write = None;
                self.write_done(&c, Ok(t));
            }
            Load::Failed(e) => {
                self.waiting = None;
                self.pending_write = None;
                self.write_done(&c, Err(e));
            }
        }
    }

    fn write_done(&mut self, c: &CloneInfo, res: Result<String, String>) {
        self.read_clone(c);
        match res {
            Ok(t) => self.say(&t, true),
            Err(e) => self.say(&e, false),
        }
    }

    fn copy_diff(&mut self) {
        if self.screen == Screen::Diff && !self.diff.is_empty() {
            let t = self.diff.text();
            self.port.copy(&t);
            self.say("Diff copied.", true);
        }
    }

    fn back(&mut self) -> Flow {
        self.filter_focus = false;
        match self.screen {
            Screen::Diff | Screen::Branches | Screen::Parts | Screen::More => {
                self.copilot_open = None;
                self.screen = Screen::Clone;
            }
            Screen::Clone => self.screen = Screen::Clones,
            Screen::Hosts | Screen::Repos | Screen::Repo | Screen::Text => self.back_host(),
            Screen::Clones => return Flow::Back,
        }
        Flow::Stay
    }

    /// The list the keys go to now.
    fn active_list(&mut self) -> &mut ListView {
        if self.screen == Screen::Clones { &mut self.list } else { &mut self.items }
    }

    // ---- keys
    fn key(&mut self, k: UiKey) -> Flow {
        if self.filter_focus {
            match k {
                UiKey::Esc if self.active_list().pick.filter().is_empty() => self.filter_focus = false,
                other => {
                    self.active_list().key(other);
                }
            }
            return Flow::Stay;
        }
        if k == UiKey::Esc && (self.waiting.is_some() || self.job.active) {
            self.stop_waiting();
            return Flow::Stay;
        }
        if self.screen.is_host() {
            if k == UiKey::Esc && !self.hosts.filtering {
                return self.back();
            }
            self.key_hosts(k);
            return Flow::Stay;
        }
        match (self.screen, k) {
            (_, UiKey::Esc) => return self.back(),
            (_, UiKey::Char('C')) => self.open_clone_address(),
            (Screen::More, k) => self.key_more(k),
            (Screen::Branches, k) => self.key_branches(k),
            (Screen::Parts, k) => self.key_parts(k),
            (Screen::Clones, UiKey::Char('h')) => self.open_hosts(),
            (Screen::Clone, UiKey::Char('m')) if self.tab() == Tab::Changes => self.open_more(),
            (Screen::Clone, UiKey::Char('b')) => self.open_branches(),
            (Screen::Clone, UiKey::Char('f')) => self.begin_net(NetOp::Fetch),
            (Screen::Clone, UiKey::Char('l')) => self.begin_net(NetOp::Pull),
            (Screen::Clone, UiKey::Char('p')) => self.begin_net(NetOp::Push),
            (Screen::Clone, UiKey::Char('e')) if self.tab() == Tab::Changes => self.start_amend(),
            (Screen::Clone, UiKey::Char('x')) if self.tab() == Tab::Changes => self.parts_cursor(),
            (Screen::Diff, UiKey::Char('v')) => self.set_diff_view(Some(self.diff.layout() != DiffLayout::Side), None),
            (Screen::Diff, UiKey::Char('w')) => self.set_diff_view(None, Some(!self.diff_wrapped())),
            (Screen::Diff, k) => {
                self.diff.event(&UiEvent::Key(k));
            }
            (Screen::Clone, UiKey::Left | UiKey::Right) => {
                if self.tabs.key(k) {
                    let _ = self.tabs.take_changed();
                    self.change_tab();
                }
            }
            (_, UiKey::Up | UiKey::Down) => {
                self.active_list().key(k);
            }
            (Screen::Clones, UiKey::Enter) => {
                if let Some(id) = self.list.cursor_id().map(str::to_string) {
                    self.open_clone(&id);
                }
            }
            (Screen::Clone, UiKey::Enter) => {
                if let Some(id) = self.items.cursor_id().map(str::to_string) {
                    self.open_diff(&id);
                }
            }
            (_, UiKey::Char('/')) if self.screen == Screen::Clones || self.tab() == Tab::History => self.filter_focus = true,
            (_, UiKey::Char('r')) => self.reload(),
            (Screen::Clone, UiKey::Char('1')) => self.pick_tab(0),
            (Screen::Clone, UiKey::Char('2')) => self.pick_tab(1),
            (Screen::Clone, UiKey::Char('m')) => self.older_commits(),
            (Screen::Clone, UiKey::Char('s')) if self.tab() == Tab::Changes => self.stage_cursor(true),
            (Screen::Clone, UiKey::Char('u')) if self.tab() == Tab::Changes => self.stage_cursor(false),
            (Screen::Clone, UiKey::Char('a')) if self.tab() == Tab::Changes => self.ask(GitOp::StageAll),
            (Screen::Clone, UiKey::Char('c')) => self.start_commit(),
            _ => {}
        }
        Flow::Stay
    }

    /// Show the Changes list (the tab an amend or the parts of a file act on).
    pub(crate) fn pick_tab_changes(&mut self) {
        if self.tab() != Tab::Changes {
            self.pick_tab(0);
        }
    }

    /// Choose the parts of the changed file under the cursor.
    fn parts_cursor(&mut self) {
        match self.cursor_change().map(|c| c.path.clone()) {
            Some(p) => self.open_parts(&p),
            None => self.say("Choose a changed file first.", false),
        }
    }

    fn pick_tab(&mut self, i: usize) {
        self.tabs.set_selected(i);
        self.change_tab();
    }

    fn action(&mut self, a: u32) -> Flow {
        if self.more_list.owns(a) && self.screen == Screen::More {
            self.more_list.action(a);
            if let Some(id) = self.more_list.take_activated() {
                self.do_more(&id);
            }
            return Flow::Stay;
        }
        if self.branch_list.owns(a) && self.screen == Screen::Branches {
            self.branch_list.action(a);
            let _ = self.branch_list.take_activated();
            return Flow::Stay;
        }
        if let Some(p) = self.parts.as_mut().filter(|p| p.list.owns(a) && self.screen == Screen::Parts) {
            p.list.action(a);
            let _ = p.list.take_activated();
            return Flow::Stay;
        }
        if self.action_hosts(a) {
            return Flow::Stay;
        }
        if self.list.owns(a) {
            if a == CLONES_BASE {
                // a tap on the Search field puts the keys there
                self.filter_focus = true;
                self.screen = Screen::Clones;
            } else {
                self.list.action(a);
                if let Some(id) = self.list.take_activated() {
                    self.open_clone(&id);
                }
            }
            return Flow::Stay;
        }
        if self.items.owns(a) {
            if a == ITEMS_BASE {
                self.filter_focus = true;
            } else {
                self.items.action(a);
                if let Some(id) = self.items.take_activated() {
                    self.open_diff(&id);
                }
            }
            return Flow::Stay;
        }
        if self.tabs.owns(a) {
            if self.tabs.action(a) {
                let _ = self.tabs.take_changed();
                self.change_tab();
            }
            return Flow::Stay;
        }
        if self.diff.owns(a) {
            self.diff.event(&UiEvent::Action(a));
            return Flow::Stay;
        }
        match a {
            A_BACK => return self.back(),
            A_REFRESH => self.reload(),
            A_COPY => self.copy_diff(),
            A_COPILOT_APPLY => self.ask_copilot_apply(),
            A_DIFF_LAYOUT => self.set_diff_view(Some(self.diff.layout() != DiffLayout::Side), None),
            A_DIFF_WRAP => self.set_diff_view(None, Some(!self.diff_wrapped())),
            A_MORE => self.older_commits(),
            A_STAGE => self.stage_cursor(true),
            A_UNSTAGE => self.stage_cursor(false),
            A_STAGE_ALL => self.ask(GitOp::StageAll),
            A_COMMIT => self.start_commit(),
            A_CLONES_HOSTS | A_OPEN_HOSTS => self.open_hosts(),
            A_MORE_ACTIONS => self.open_more(),
            A_NEW_BRANCH => self.start_new_branch(),
            A_SWITCH => self.switch_cursor(),
            A_STAGE_PARTS => self.stage_parts(),
            A_STOP_WAITING => self.stop_waiting(),
            A_CLONE_ADDRESS => self.open_clone_address(),
            A_OPEN_WORKSPACE => self.open_cloned_as_workspace(),
            _ => {}
        }
        Flow::Stay
    }
}

// ---- drawing

impl GitApp {
    /// The buttons of the top row.
    fn top_buttons(&self, class: SizeClass) -> Vec<(String, u32)> {
        let mut v: Vec<(String, u32)> = Vec::new();
        let wide = class != SizeClass::Compact;
        let mut add = |l: &str, a: u32| v.push((l.to_string(), a));
        match self.screen {
            s if s.is_host() => {
                for (l, a) in self.host_buttons() {
                    v.push((l, a));
                }
            }
            Screen::Branches => {
                add("Back", A_BACK);
                add("New branch", A_NEW_BRANCH);
                add("Switch", A_SWITCH);
            }
            Screen::Parts => {
                add("Back", A_BACK);
                add("Stage chosen parts", A_STAGE_PARTS);
            }
            _ => {
                if self.screen == Screen::Diff || (self.screen == Screen::Clone && !wide) {
                    add("Back", A_BACK);
                }
                if self.screen == Screen::Clones {
                    add("Hosts", A_CLONES_HOSTS);
                }
                if self.screen == Screen::Diff && !self.diff.is_empty() {
                    add("Copy diff", A_COPY);
                    if self.copilot_open.is_some() {
                        add("Apply to my branch", A_COPILOT_APPLY);
                    }
                    add(if self.diff.layout() == DiffLayout::Side { "One column" } else { "Side by side" }, A_DIFF_LAYOUT);
                    add(if self.diff_wrapped() { "Keep long lines whole" } else { "Wrap long lines" }, A_DIFF_WRAP);
                }
                if self.screen == Screen::Clone && self.tab() == Tab::History && self.more {
                    add("Older commits", A_MORE);
                }
                if self.screen == Screen::Clone && self.tab() == Tab::Changes {
                    match self.cursor_change() {
                        Some(c) if c.unstaged => add("Stage", A_STAGE),
                        Some(c) if c.staged => add("Unstage", A_UNSTAGE),
                        _ => {}
                    }
                    if self.any(|c| c.unstaged) {
                        add("Stage all", A_STAGE_ALL);
                    }
                    if self.any(|c| c.staged) {
                        add("Commit", A_COMMIT);
                    }
                }
                if self.screen == Screen::Clone {
                    add("More", A_MORE_ACTIONS);
                }
                if self.screen == Screen::More {
                    add("Back", A_BACK);
                }
            }
        }
        if !self.screen.is_host() && !self.job.active {
            v.push(("Clone from address…".to_string(), A_CLONE_ADDRESS));
        }
        if self.cloned.is_some() && !self.job.active {
            v.push(("Open as AI IDE workspace".to_string(), A_OPEN_WORKSPACE));
        }
        if self.job.active || self.waiting.is_some() {
            v.push(("Stop waiting".to_string(), A_STOP_WAITING));
        }
        if !self.screen.is_host() {
            v.push(("Refresh".to_string(), A_REFRESH));
        }
        v
    }

    /// The least height a list is worth drawing at (what does not fit is left out, never drawn outside the pane).
    fn list_need(&self, m: &iyakki_ui_sdk::size::Metrics) -> f32 {
        m.control_h() * LIST_CONTROLS + m.size(TypeRole::Caption) + 2.0 * m.gap(Space::Md)
    }

    fn draw_clones(&mut self, c: &mut dyn Canvas, cx: &UiCx, area: Rect) {
        let (th, m) = (*cx.colors(), cx.metrics());
        if self.clones.is_empty() {
            widgets::panel(c, &th, &m, area);
            let inner = area.inset(m.gap(Space::Md));
            let size = m.size(TypeRole::Body);
            let t = fit(c, size, "No repositories on this computer yet.", TextStyle::Bold, inner.w);
            c.text(inner.x, inner.y, size, th.text, &t, TextStyle::Bold);
            let t = fit(c, size, "Clone one from the Git hosts, or ask in chat.", TextStyle::Regular, inner.w);
            c.text(inner.x, inner.y + size * ROW_EM, size, th.muted, &t, TextStyle::Regular);
            return;
        }
        if area.h < self.list_need(&m) {
            return;
        }
        self.list.pick.filter_ring = self.filter_focus && self.screen == Screen::Clones;
        self.list.draw(c, &th, &m, area);
        self.route.region(REGION_CLONES, area);
    }

    fn draw_clone(&mut self, c: &mut dyn Canvas, cx: &UiCx, area: Rect) {
        let (th, m) = (*cx.colors(), cx.metrics());
        let (large, body, cap) = (m.size(TypeRole::Large), m.size(TypeRole::Body), m.size(TypeRole::Caption));
        let mut y = area.y;
        if let Some(o) = &self.open {
            let t = fit(c, large, &o.name, TextStyle::Bold, area.w);
            c.text(area.x, y, large, th.text, &t, TextStyle::Bold);
            y += large * ROW_EM;
            let current = self.working.as_ref().map_or(o.branch.as_str(), |w| w.branch.as_str());
            let branch = if current.is_empty() { "no branch checked out".to_string() } else { format!("on {current}") };
            let line = match &self.working {
                Some(w) if !w.upstream.is_empty() => format!("{branch} · tracks {}", w.upstream),
                _ => branch,
            };
            let t = fit(c, body, &line, TextStyle::Regular, area.w);
            c.text(area.x, y, body, th.muted, &t, TextStyle::Regular);
            y += body * ROW_EM;
            if let Some(w) = &self.working {
                let (text, col) = match (w.ahead, w.behind) {
                    (0, 0) if w.upstream.is_empty() => (String::new(), th.muted),
                    // never "up to date" when nothing could be compared (KI-3904): say so and what to do
                    (0, 0) if w.upstream_gone => (format!("{} is not known here: Fetch to look for what changed", w.upstream), th.amber),
                    (0, 0) => ("up to date with its upstream".to_string(), th.ok),
                    (a, 0) => (format!("{a} commit{} to push", if a == 1 { "" } else { "s" }), th.amber),
                    (0, b) => (format!("{b} commit{} to pull", if b == 1 { "" } else { "s" }), th.amber),
                    (a, b) => (format!("{a} ahead, {b} behind: pull before you push"), th.amber),
                };
                if !text.is_empty() {
                    let t = fit(c, body, &text, TextStyle::Regular, area.w);
                    c.text(area.x, y, body, col, &t, TextStyle::Regular);
                    y += body * ROW_EM;
                }
            }
            if !o.remote.is_empty() {
                let t = fit(c, cap, &o.remote, TextStyle::Regular, area.w);
                c.text(area.x, y, cap, th.dim, &t, TextStyle::Regular);
                y += cap * ROW_EM;
            }
        }
        y += m.gap(Space::Sm);
        if area.bottom() - y < m.control_h() {
            return;
        }
        let used = self.tabs.draw(c, &th, &m, Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0)));
        y += used + m.gap(Space::Md);
        let room = Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0));
        if room.h < self.list_need(&m) {
            return;
        }
        let empty = self.items.items().is_empty();
        if empty && self.tab() == Tab::Changes {
            let t = match &self.working {
                Some(_) => "No changes: the working copy matches the last commit.",
                None if self.waiting.is_some() => "Reading this repository\u{2026}",
                None => "The state of this repository could not be read.",
            };
            let t = fit(c, body, t, TextStyle::Regular, room.w);
            c.text(room.x, room.y, body, th.muted, &t, TextStyle::Regular);
            return;
        }
        if let Some(w) = &self.working {
            if w.more > 0 && self.tab() == Tab::Changes {
                // the list shows the first changed files; the rest are only counted
                let t = fit(c, cap, &format!("{} more changed files are not listed.", w.more), TextStyle::Regular, room.w);
                c.text(room.x, room.bottom() - cap, cap, th.amber, &t, TextStyle::Regular);
            }
        }
        self.items.pick.filter_ring = self.filter_focus;
        self.items.draw(c, &th, &m, room);
        self.route.region(REGION_PANE, room);
    }

    /// The question over the page, if one is open.
    fn draw_modal(&self, c: &mut dyn Canvas, cx: &UiCx, w: f32, h: f32) {
        let (th, m) = (*cx.colors(), cx.metrics());
        let all = Rect::new(0.0, 0.0, w, h);
        match &self.modal {
            Modal::None => {}
            Modal::Message(f, _) | Modal::NewBranch(f) | Modal::CloneAddress(f, _) => { f.run(cx.now_ms); f.draw(c, &th, &m, all); },
            Modal::CloneAddressAsk(d, _, _) | Modal::OpenWeb(d, _) | Modal::CopilotApply(d, _) | Modal::WebPictures(d) => { d.run(cx.now_ms); d.draw(c, &th, &m, all); },
            Modal::Ask(d, _) | Modal::AskSign(d, _) | Modal::Net(d, _, _) | Modal::HostKey(d) | Modal::CloneForm(d, _, _) => { d.run(cx.now_ms); d.draw(c, &th, &m, all); },
        }
    }

    fn diff_wrapped(&self) -> bool {
        self.diff_wrap
    }

    /// Choose the diff's layout (side by side or one column) and whether long lines wrap; what is `None` stays as it is.
    pub fn set_diff_view(&mut self, side: Option<bool>, wrap: Option<bool>) {
        if let Some(side) = side {
            self.diff.set_layout(if side { DiffLayout::Side } else { DiffLayout::Unified });
        }
        if let Some(w) = wrap {
            self.diff_wrap = w;
            self.diff.set_wrap(w);
        }
    }

    fn draw_diff(&mut self, c: &mut dyn Canvas, cx: &UiCx, area: Rect) {
        let (th, m) = (*cx.colors(), cx.metrics());
        let (body, cap) = (m.size(TypeRole::Body), m.size(TypeRole::Caption));
        let t = fit(c, body, &self.diff_title, TextStyle::Bold, area.w);
        c.text(area.x, area.y, body, th.text, &t, TextStyle::Bold);
        let mut y = area.y + body * ROW_EM;
        let (files, add, del) = self.diff.summary();
        let s = if files == 0 { String::new() } else { format!("{files} file{} · +{add} -{del}", if files == 1 { "" } else { "s" }) };
        if !s.is_empty() {
            let t = fit(c, cap, &s, TextStyle::Regular, area.w);
            c.text(area.x, y, cap, th.muted, &t, TextStyle::Regular);
            y += cap * ROW_EM;
        }
        y += m.gap(Space::Sm);
        let room = Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0));
        widgets::panel(c, &th, &m, room);
        let inner = room.inset(m.gap(Space::Md));
        if let Some(n) = &self.diff_note {
            let t = fit(c, body, n, TextStyle::Regular, inner.w);
            c.text(inner.x, inner.y, body, th.muted, &t, TextStyle::Regular);
            return;
        }
        self.diff.draw(c, &th, &m, inner);
        self.route.region(REGION_PANE, inner);
    }
}

impl UiApp for GitApp {
    /// The browser on a repository's page, once the person said yes (F-SDK-7485).
    fn take_request(&mut self) -> Option<(String, String)> {
        self.request.take()
    }
    fn tool_specs(&self) -> Vec<iyakki_ui_sdk::assistant::ToolSpec> {
        chat_tools::tool_specs()
    }
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        GitApp::run_tool(self, tool, args_json)
    }
    fn id(&self) -> &'static str {
        ID
    }

    fn title(&self) -> String {
        "Git".into()
    }

    fn hint(&self) -> String {
        HINT.into()
    }

    fn help(&self) -> Vec<String> {
        HELP.iter().map(|s| s.to_string()).collect()
    }

    /// The keyboard walk (F-SDK-284, F-SDK-7495, lane W4-W2 2026-12-02): Tab and Shift+Tab move a focus ring over the buttons and tabs, Enter or Space press the
    /// focused one. Key decision: the screen uses no Tab key of its own, and the host does not offer the walk while a text field has the keyboard (`wants_keyboard`), so
    /// the filter, a commit message, a new branch and a clone address keep their keys. Remove this method (and the test `the_keyboard_walk_reaches_every_button_and_tab`)
    /// to turn the walk off.
    fn wants_walk(&self) -> bool {
        true
    }

    fn wants_keyboard(&self) -> bool {
        self.filter_focus || (self.hosts.filtering && self.screen == Screen::Repos) || matches!(self.modal, Modal::Message(..) | Modal::NewBranch(_) | Modal::CloneAddress(..))
    }

    fn wants_hover(&self) -> bool {
        true
    }

    fn wants_touch(&self) -> bool {
        true
    }

    fn wants_all_keys(&self) -> bool {
        true
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        self.route.track(ev, cx.hover.at);
        if self.asking() && !matches!(ev, UiEvent::Tick) {
            self.modal_event(ev);
            return Flow::Stay;
        }
        match ev {
            UiEvent::Tick => {
                self.now_ms = cx.now_ms;
                self.tick(cx.now_ms);
            }
            UiEvent::Key(k) => return self.key(*k),
            UiEvent::Action(a) => return self.action(*a),
            UiEvent::Text(t) => {
                if self.screen == Screen::Repos && self.hosts.filtering {
                    let f = format!("{}{}", self.hosts.filter, t);
                    self.set_repo_filter(&f);
                } else if self.filter_focus {
                    self.active_list().text(t);
                }
            }
            UiEvent::Wheel(n) if self.screen != Screen::Clones && self.screen != Screen::Clone && self.screen != Screen::Diff => self.wheel_other(*n),
            UiEvent::Gesture(g) if self.screen != Screen::Clones && self.screen != Screen::Clone && self.screen != Screen::Diff => self.gesture_other(g),
            UiEvent::Pointer(_) if self.screen == Screen::Text => {
                self.hosts.scroll.event(ev);
            }
            UiEvent::Wheel(n) => {
                if *n != 0 {
                    match (self.route.wheel_target(), self.screen) {
                        (Some(REGION_CLONES), _) | (None, Screen::Clones) => self.list.wheel(*n),
                        (_, Screen::Diff) => {
                            self.diff.wheel(*n);
                        }
                        _ => self.items.wheel(*n),
                    }
                }
            }
            UiEvent::Gesture(g) => match (self.route.gesture_target(g), self.screen) {
                (Some(REGION_CLONES), _) => {
                    self.list.gesture(g);
                }
                (Some(REGION_PANE), Screen::Diff) => {
                    self.diff.gesture(g);
                }
                (Some(REGION_PANE), _) => {
                    self.items.gesture(g);
                }
                _ => {}
            },
            UiEvent::Pointer(_) if self.screen == Screen::Diff => {
                self.diff.event(ev);
            }
            _ => {}
        }
        Flow::Stay
    }

    fn view(&mut self, c: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = c.size();
        let th = *cx.colors();
        let m = cx.metrics();
        c.gradient(Rect::new(0.0, 0.0, w, h), th.bg_top, th.bg_bottom);
        self.route.begin_frame();
        let g = m.gutter();
        let (x, width) = (g, (w - 2.0 * g).max(0.0));
        let gap = m.gap(Space::Md);
        let class = cx.size_class();
        let mut y = gap;
        let buttons = self.top_buttons(class);
        let specs: Vec<ButtonSpec> = buttons.iter().map(|(l, a)| ButtonSpec::new(l, *a, false)).collect();
        self.now_ms = cx.now_ms;
        y = widgets::button_flow(c, &th, &m, Rect::new(x, y, width, (h - y).max(0.0)), &specs).bottom + gap;
        if let Some((text, good)) = self.status.clone() {
            let cap = m.size(TypeRole::Caption);
            let t = fit(c, cap, &text, TextStyle::Regular, width);
            c.text(x, y, cap, if good { th.ok } else { th.err }, &t, TextStyle::Regular);
            y += cap * ROW_EM + gap / 2.0;
        }
        y = self.draw_busy(c, &th, &m, x, y, width, cx.now_ms);
        let area = Rect::new(x, y, width, (h - y - g).max(0.0));
        if self.screen.is_host() {
            self.draw_hosts(c, &th, &m, area);
            self.draw_modal(c, cx, w, h);
            return;
        }
        if class == SizeClass::Compact {
            match self.screen {
                Screen::Clones => self.draw_clones(c, cx, area),
                Screen::Clone => self.draw_clone(c, cx, area),
                Screen::Diff => self.draw_diff(c, cx, area),
                Screen::Branches => self.draw_branches(c, &th, &m, area),
                Screen::Parts => self.draw_parts(c, &th, &m, area),
                Screen::More => self.draw_more(c, &th, &m, area),
                _ => {}
            }
            self.draw_modal(c, cx, w, h);
            return;
        }
        let lw = (area.w * LIST_SHARE).min(m.size(TypeRole::Body) * LIST_EM);
        self.draw_clones(c, cx, Rect::new(area.x, area.y, lw, area.h));
        let right = Rect::new(area.x + lw + gap, area.y, (area.w - lw - gap).max(0.0), area.h);
        match self.screen {
            Screen::Clones => {
                let size = m.size(TypeRole::Body);
                let t = fit(c, size, "Choose a repository.", TextStyle::Regular, right.w);
                c.text(right.x, right.y, size, th.muted, &t, TextStyle::Regular);
            }
            Screen::Clone => self.draw_clone(c, cx, right),
            Screen::Diff => self.draw_diff(c, cx, right),
            Screen::Branches => self.draw_branches(c, &th, &m, right),
            Screen::Parts => self.draw_parts(c, &th, &m, right),
            Screen::More => self.draw_more(c, &th, &m, right),
            _ => {}
        }
        self.draw_modal(c, cx, w, h);
    }
}

impl GitApp {
    /// The wheel on a screen that is not the clones, a clone or a diff.
    fn wheel_other(&mut self, n: i32) {
        match self.screen {
            Screen::Branches => self.branch_list.wheel(n),
            Screen::More => self.more_list.wheel(n),
            Screen::Parts => {
                if let Some(p) = self.parts.as_mut() {
                    p.list.wheel(n);
                }
            }
            Screen::Hosts => self.hosts.list.wheel(n),
            Screen::Repos => self.hosts.table.wheel(n),
            Screen::Repo => self.repo_list_wheel(n),
            Screen::Text => {
                self.hosts.scroll.wheel(n);
            }
            _ => {}
        }
    }

    fn gesture_other(&mut self, g: &iyakki_ui_sdk::event::Gesture) {
        match self.screen {
            Screen::Branches => {
                self.branch_list.gesture(g);
            }
            Screen::More => {
                self.more_list.gesture(g);
            }
            Screen::Parts => {
                if let Some(p) = self.parts.as_mut() {
                    p.list.gesture(g);
                }
            }
            Screen::Hosts => {
                self.hosts.list.gesture(g);
            }
            Screen::Repos => {
                self.hosts.table.gesture(g);
            }
            Screen::Repo => self.repo_list_gesture(g),
            Screen::Text => {
                self.hosts.scroll.gesture(g);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod chat_tests;
#[cfg(test)]
mod copilot_tests;
#[cfg(test)]
mod more_tests;
#[cfg(test)]
mod address_tests;
#[cfg(test)]
mod tests;
