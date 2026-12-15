//! What the third slice of GIT adds to a clone (rows F-SDK-1522, F-SDK-1182, F-SDK-1184): the branches page (the local branches, create and switch), the page of parts
//! (hunks) of a changed file to stage, the commit and amend forms (a summary, a paragraph, a sign-off line), and the jobs that need the network (fetch, pull, push and the
//! clone of a repository of a host). Every one of them is planned by the port first and shown as a card; only a yes starts it. A job runs under the port and the app asks
//! how it stands about twice a second; a host key it has not seen before is a question to the person; "Stop waiting" lets go of it (the port says what that means).

use iyakki_ui_sdk::canvas::{fit, Canvas, TextStyle};
use iyakki_ui_sdk::diffview::DiffView;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::git::{BranchRow, GitOp, JobState, NetOp};
use iyakki_ui_sdk::listview::{Item, ListStyle, ListView, Select};
use iyakki_ui_sdk::dialogparts::{Footer, FooterButton, FooterRole};
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::size::{Metrics, TypeRole};
use iyakki_ui_sdk::theme::Theme;
use iyakki_ui_sdk::tokens::Space;

use super::{cut, GitApp, Modal, MsgKind, Screen, A_DLG, A_FORM, ROW_EM};

pub(crate) const BRANCH_BASE: u32 = 16_000;
pub(crate) const HUNK_BASE: u32 = 17_000;
pub(crate) const MORE_BASE: u32 = 18_000;
pub(crate) const A_MORE_ACTIONS: u32 = 70;
pub(crate) const A_NEW_BRANCH: u32 = 76;
pub(crate) const A_SWITCH: u32 = 77;
pub(crate) const A_STAGE_PARTS: u32 = 78;
pub(crate) const A_STOP_WAITING: u32 = 79;

/// The parts page needs room for its two header lines and this many control heights of list.
const LIST_NEED_ROWS: f32 = 2.0;
/// How often a job or a read that is on its way is asked about again, in milliseconds.
const POLL_MS: u64 = 400;
/// The most lines of a job's output the app keeps.
const JOB_LINES: usize = 200;
/// The most characters of the preview of a part (hunk) in its row.
const PART_CHARS: usize = 70;

/// What the app waits for while a read of a clone is on its way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Waiting {
    Clones,
    Clone(String),
    /// A write of this clone (stage, commit, branch...) is on its way; the op is in `pending_write`.
    Write(String),
}

/// The job that runs or ran last.
#[derive(Default)]
pub(crate) struct JobView {
    pub active: bool,
    pub title: String,
    pub lines: Vec<String>,
    pub last_poll: u64,
}

/// The parts of the changed file that are being chosen.
pub(crate) struct Parts {
    pub path: String,
    pub list: ListView,
    pub count: usize,
}

pub(crate) fn message_form(kind: MsgKind) -> ModalForm {
    let (title, note, summary_required) = match kind {
        MsgKind::Commit => ("Commit message", "A summary, then details on free lines.", true),
        MsgKind::Amend => ("Amend the last commit", "An empty summary keeps the message.", false),
    };
    let f = ModalForm::new(A_FORM, title).with_note(note).with_submit("Review").with_enter_submits().text("Summary", "", "");
    let f = if summary_required { f.required() } else { f };
    f.multiline("Details", "", 3, "")
}

/// The message the form's fields make: the summary, then a blank line and the paragraph.
pub(crate) fn message_of(f: &ModalForm) -> String {
    let (summary, details) = (f.value(0), f.value(1));
    if details.is_empty() {
        summary
    } else if summary.is_empty() {
        details
    } else {
        format!("{summary}\n\n{details}")
    }
}

impl GitApp {
    // ---- the commit and the amend
    pub(crate) fn start_amend(&mut self) {
        if self.screen != Screen::Clone || self.tab() != super::Tab::Changes {
            return;
        }
        self.status = None;
        self.filter_focus = false;
        self.modal = Modal::Message(Box::new(message_form(MsgKind::Amend)), MsgKind::Amend);
    }

    /// The op a filled message form asks for.
    pub(crate) fn op_of(kind: MsgKind, f: &ModalForm) -> GitOp {
        let msg = message_of(f);
        match kind {
            MsgKind::Commit => GitOp::Commit(msg),
            MsgKind::Amend => GitOp::Amend { message: Some(msg).filter(|m| !m.is_empty()), signoff: false },
        }
    }

    // ---- the answer to the open question
    /// The person's answer (a key, a tap, text) to the question that is open.
    pub(crate) fn modal_event(&mut self, ev: &UiEvent) {
        match std::mem::replace(&mut self.modal, Modal::None) {
            Modal::None => {}
            Modal::Message(mut f, kind) => match form_event(&mut f, ev) {
                FormEvent::Cancel => self.say("Cancelled. Nothing was changed.", true),
                FormEvent::Submit => {
                    let op = Self::op_of(kind, &f);
                    let Some(c) = self.open.clone() else { return };
                    match self.port.plan(&c.id, &op) {
                        Ok(plan) => {
                            let more = message_of(&f).lines().count().saturating_sub(1);
                            let rest = if more > 0 { format!("\nand {more} more line{} below it.", if more == 1 { "" } else { "s" }) } else { String::new() };
                            let text = format!("{}{rest}\n\nThe second button adds a Signed-off-by line with your name and e-mail from your Git settings.", plan.text());
                            let buttons = vec![
                                FooterButton::new("Cancel", "cancel", FooterRole::Secondary).with_key_hint("Esc"),
                                FooterButton::new(&format!("{} and sign off", plan.confirm), "sign", FooterRole::Secondary),
                                FooterButton::new(&plan.confirm, "go", FooterRole::Primary),
                            ];
                            self.modal = Modal::AskSign(Box::new(Dialog::with_footer(A_DLG, &plan.title, Footer::Custom(buttons)).text(&text)), op);
                        }
                        Err(e) => {
                            f.set_error(Some(&e));
                            self.modal = Modal::Message(f, kind);
                        }
                    }
                }
                _ => self.modal = Modal::Message(f, kind),
            },
            Modal::NewBranch(mut f) => match form_event(&mut f, ev) {
                FormEvent::Cancel => self.say("Cancelled. Nothing was changed.", true),
                FormEvent::Submit => {
                    let op = GitOp::CreateBranch(f.value(0));
                    let Some(c) = self.open.clone() else { return };
                    match self.port.plan(&c.id, &op) {
                        Ok(plan) => self.modal = Modal::Ask(Box::new(Dialog::confirm(A_DLG, &plan.title, &plan.text(), &plan.confirm, false)), op),
                        Err(e) => {
                            f.set_error(Some(&e));
                            self.modal = Modal::NewBranch(f);
                        }
                    }
                }
                _ => self.modal = Modal::NewBranch(f),
            },
            Modal::Ask(mut d, op) => match dialog_event(&mut d, ev) {
                DialogEvent::Button(1) => self.run_op(op),
                DialogEvent::Button(_) | DialogEvent::Cancel | DialogEvent::Answer(_) => self.say("Cancelled. Nothing was changed.", true),
                DialogEvent::None => self.modal = Modal::Ask(d, op),
            },
            Modal::AskSign(mut d, op) => match dialog_event(&mut d, ev) {
                DialogEvent::Answer(a) if a == "go" => self.run_op(op),
                DialogEvent::Answer(a) if a == "sign" => self.run_op(op.signed()),
                DialogEvent::Button(_) | DialogEvent::Cancel | DialogEvent::Answer(_) => self.say("Cancelled. Nothing was changed.", true),
                DialogEvent::None => self.modal = Modal::AskSign(d, op),
            },
            Modal::Net(mut d, op, id) => match dialog_event(&mut d, ev) {
                DialogEvent::Button(1) => self.start_job(&id, &op),
                DialogEvent::Button(_) | DialogEvent::Cancel | DialogEvent::Answer(_) => self.say("Cancelled. Nothing was sent.", true),
                DialogEvent::None => self.modal = Modal::Net(d, op, id),
            },
            Modal::CloneForm(mut d, op, id) => match dialog_event(&mut d, ev) {
                DialogEvent::Answer(a) if a == "clone" || a == "submodules" => {
                    let op = match op {
                        NetOp::Clone { host, full, .. } => NetOp::Clone { host, full, submodules: a == "submodules" },
                        other => other,
                    };
                    self.start_job(&id, &op);
                }
                DialogEvent::Button(_) | DialogEvent::Cancel | DialogEvent::Answer(_) => self.say("Cancelled. Nothing was copied.", true),
                DialogEvent::None => self.modal = Modal::CloneForm(d, op, id),
            },
            Modal::CopilotApply(mut d, task) => match dialog_event(&mut d, ev) {
                DialogEvent::Button(1) => self.copilot_apply_yes(&task),
                DialogEvent::Button(_) | DialogEvent::Cancel | DialogEvent::Answer(_) => self.say("Nothing was applied.", true),
                DialogEvent::None => self.modal = Modal::CopilotApply(d, task),
            },
            Modal::OpenWeb(mut d, url) => match dialog_event(&mut d, ev) {
                DialogEvent::Button(1) => self.hand_to_browser(&url),
                DialogEvent::Button(_) | DialogEvent::Cancel | DialogEvent::Answer(_) => self.say("Nothing was opened.", true),
                DialogEvent::None => self.modal = Modal::OpenWeb(d, url),
            },
            Modal::WebPictures(mut d) => match dialog_event(&mut d, ev) {
                DialogEvent::Button(1) => self.web_pictures_yes(),
                DialogEvent::Button(_) | DialogEvent::Cancel | DialogEvent::Answer(_) => self.say("No picture was fetched.", true),
                DialogEvent::None => self.modal = Modal::WebPictures(d),
            },
            Modal::CloneAddress(f, touched) => self.address_form_event(f, touched, ev),
            Modal::CloneAddressAsk(d, op, folder) => self.address_ask_event(d, op, folder, ev),
            Modal::HostKey(mut d) => match dialog_event(&mut d, ev) {
                DialogEvent::Button(1) => {
                    self.port.decide_host(true);
                    self.job.last_poll = 0;
                }
                DialogEvent::Button(_) | DialogEvent::Cancel | DialogEvent::Answer(_) => {
                    self.port.decide_host(false);
                    self.job.last_poll = 0;
                }
                DialogEvent::None => self.modal = Modal::HostKey(d),
            },
        }
    }

    // ---- jobs that need the network
    /// Plan a fetch, pull or push of the open clone (or a clone of a repository) and put the card up; a refusal is said in words.
    pub fn begin_net(&mut self, op: NetOp) {
        if self.job.active {
            return self.say("Something is still running here; wait for it to finish.", false);
        }
        let id = match &op {
            NetOp::Clone { .. } => String::new(),
            _ => match &self.open {
                Some(c) => c.id.clone(),
                None => return self.say("Open a repository first.", false),
            },
        };
        match self.port.plan_net(&id, &op) {
            Ok(plan) => {
                self.status = None;
                self.modal = match &op {
                    NetOp::Clone { .. } => {
                        let buttons = vec![
                            FooterButton::new("Cancel", "cancel", FooterRole::Secondary).with_key_hint("Esc"),
                            FooterButton::new("Clone with submodules", "submodules", FooterRole::Secondary),
                            FooterButton::new("Clone", "clone", FooterRole::Primary),
                        ];
                        Modal::CloneForm(Box::new(Dialog::with_footer(A_DLG, &plan.title, Footer::Custom(buttons)).text(&plan.text())), op, id)
                    }
                    _ => Modal::Net(Box::new(Dialog::confirm(A_DLG, &plan.title, &plan.text(), &plan.confirm, false)), op, id),
                };
            }
            Err(e) => self.say(&e, false),
        }
    }

    /// The clone of the open repository of a host: plans it and asks.
    pub(crate) fn begin_clone_open(&mut self) {
        let (Some(h), Some(r)) = (self.hosts.host.as_ref(), self.hosts.repo.as_ref()) else { return };
        let op = NetOp::Clone { host: h.id.clone(), full: r.full_name.clone(), submodules: false };
        self.begin_net(op);
    }

    /// The person said yes: start the job and watch it.
    fn start_job(&mut self, id: &str, op: &NetOp) {
        if let Err(e) = self.start_job_now(id, op) {
            self.say(&e, false);
        }
    }

    /// Start the job at the port and watch it; the refusal of the port is the answer.
    pub(crate) fn start_job_now(&mut self, id: &str, op: &NetOp) -> Result<(), String> {
        self.cloned = None;
        self.port.start_net(id, op)?;
        self.job = JobView { active: true, title: format!("{}\u{2026}", capital(op.verb())), lines: Vec::new(), last_poll: 0 };
        self.status = None;
        Ok(())
    }

    /// Ask how the job stands (the heartbeat; at most about twice a second) and the reads of a clone that are on their way.
    pub(crate) fn tick(&mut self, now: u64) {
        if self.job.active && (self.job.last_poll == 0 || now.saturating_sub(self.job.last_poll) >= POLL_MS) {
            self.job.last_poll = now.max(1);
            match self.port.job() {
                JobState::Idle => self.job.active = false,
                JobState::Running { title, lines } => {
                    self.job.title = title;
                    let skip = lines.len().saturating_sub(JOB_LINES);
                    self.job.lines = lines.into_iter().skip(skip).collect();
                }
                JobState::HostKey(a) => {
                    if matches!(self.modal, Modal::None) {
                        let mut text = format!("You have not connected to {}{} before. It presents:\n", a.host, if a.port == 22 { String::new() } else { format!(":{}", a.port) });
                        for k in &a.fingerprints {
                            text.push_str(&format!("\n{k}"));
                        }
                        text.push_str("\n\nCompare this fingerprint with the one the site publishes or your server's owner gave you. Trust it only if it is the same: nothing is sent to the host before that.");
                        self.modal = Modal::HostKey(Box::new(Dialog::confirm(A_DLG, &format!("A new host: {}", a.host), &text, "Trust this host", false)));
                    }
                }
                JobState::Done { title, result } => {
                    self.job.active = false;
                    if result.is_err() {
                        self.cloned = None;
                    }
                    self.job.title = title;
                    // the clones are read again first (that clears the line), then the sentence is said
                    self.reload();
                    match result {
                        Ok(m) => self.say(&m, true),
                        Err(e) => self.say(&e, false),
                    }
                }
            }
        }
        if let Some(w) = self.waiting.clone() {
            if now.saturating_sub(self.last_read) >= POLL_MS || self.last_read == 0 {
                self.last_read = now.max(1);
                match w {
                    Waiting::Clones => self.reload_inner(),
                    Waiting::Write(_) => self.poll_write(),
                    Waiting::Clone(id) => {
                        if let Some(c) = self.clones.iter().find(|c| c.id == id).cloned() {
                            self.read_clone(&c);
                        } else {
                            self.waiting = None;
                        }
                    }
                }
            }
        }
        self.poll_hosts(now);
    }

    /// Let go of what is on its way (the person pressed Stop waiting): the reads, and the job when one runs.
    pub fn stop_waiting(&mut self) {
        if self.waiting.take().is_some() {
            self.pending_write = None;
            self.port.cancel_reads();
            self.say("Stopped waiting. Nothing was changed.", true);
        }
        if self.job.active {
            let said = self.port.cancel_job();
            self.job.active = false;
            self.say(if said.is_empty() { "Stopped waiting." } else { &said }, true);
        }
    }

    pub fn job_active(&self) -> bool {
        self.job.active
    }

    pub fn job_title(&self) -> &str {
        &self.job.title
    }

    pub fn job_lines(&self) -> &[String] {
        &self.job.lines
    }

    pub fn waiting_for_read(&self) -> bool {
        self.waiting.is_some()
    }

    // ---- the actions that do not fit in the top row
    /// The page of the open clone's other actions: branches, fetch, pull, push, amend and the parts of a file.
    pub fn open_more(&mut self) {
        if self.open.is_none() {
            return;
        }
        let remote = self.open.as_ref().is_some_and(|o| !o.remote.is_empty());
        let mut items = vec![Item::new("branches", "Branches").with_sub("The local branches: make one, switch to one")];
        if remote {
            items.push(Item::new("fetch", "Fetch").with_sub("Ask the host what is new; the working copy does not change"));
            items.push(Item::new("pull", "Pull").with_sub("Bring in the host's new commits, fast-forward only"));
            items.push(Item::new("push", "Push").with_sub("Send this branch to the host, never forced"));
        }
        items.push(Item::new("amend", "Amend the last commit").with_sub("Add what is staged to it or change its message (never after it was pushed)"));
        items.push(Item::new("parts", "Stage parts of the chosen file").with_sub("Choose the parts (hunks) of a changed file to put in the next commit"));
        // F-SDK-5950: the pull requests the Copilot cloud agent opened for the person
        self.copilot = self.port.copilot_tasks();
        for i in &self.copilot {
            items.push(Item::new(&format!("copilot:{}", i.task), &format!("Copilot, mirror PR #{}: {}", i.number, i.title)).with_sub(&format!("+{} -{}, checks: {}; shows its diff to review", i.additions, i.deletions, i.ci)));
        }
        items.push(Item::new("open_ide", "Open in the AI IDE").with_sub("Make this clone a workspace of the AI IDE"));
        self.more_list = ListView::new(MORE_BASE, Select::Single);
        self.more_list.style = ListStyle::Cards;
        self.more_list.set_items(items);
        let _ = self.more_list.take_activated();
        self.screen = Screen::More;
        self.status = None;
        self.filter_focus = false;
    }

    pub(crate) fn key_more(&mut self, k: UiKey) {
        match k {
            UiKey::Enter => {
                if let Some(id) = self.more_list.cursor_id().map(String::from) {
                    self.do_more(&id);
                }
            }
            other => {
                self.more_list.key(other);
                let _ = self.more_list.take_activated();
            }
        }
    }

    /// Do what a row of the page of actions names; the page closes first so a card or a refusal shows over the clone.
    pub(crate) fn do_more(&mut self, id: &str) {
        self.screen = Screen::Clone;
        match id {
            "branches" => self.open_branches(),
            t if t.starts_with("copilot:") => self.open_copilot(&t["copilot:".len()..]),
            "fetch" => self.begin_net(NetOp::Fetch),
            "pull" => self.begin_net(NetOp::Pull),
            "push" => self.begin_net(NetOp::Push),
            "amend" => {
                self.pick_tab_changes();
                self.start_amend();
            }
            "parts" => {
                self.pick_tab_changes();
                self.parts_cursor();
            }
            "open_ide" => self.open_current_as_workspace(),
            _ => {}
        }
    }

    pub(crate) fn draw_more(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let body = m.size(TypeRole::Body);
        if area.h < self.list_need(m) {
            return;
        }
        let name = self.open.as_ref().map(|o| o.name.clone()).unwrap_or_default();
        let t = fit(c, body, &format!("More for {name}"), TextStyle::Bold, area.w);
        c.text(area.x, area.y, body, th.text, &t, TextStyle::Bold);
        let y = area.y + body * ROW_EM + m.gap(Space::Sm);
        self.more_list.draw(c, th, m, Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0)));
    }

    // ---- the branches
    pub fn open_branches(&mut self) {
        let Some(c) = self.open.clone() else { return };
        match self.port.branches(&c.id) {
            Ok(rows) => {
                self.set_branches(rows);
                self.screen = Screen::Branches;
                self.status = None;
                self.filter_focus = false;
            }
            Err(e) => self.say(&e, false),
        }
    }

    pub(crate) fn set_branches(&mut self, rows: Vec<BranchRow>) {
        let items: Vec<Item> = rows
            .iter()
            .map(|b| {
                let mut tags: Vec<&str> = Vec::new();
                if b.current {
                    tags.push("current");
                }
                if b.default {
                    tags.push("default");
                }
                Item::new(&b.name, &b.name).with_detail(&tags.join(" \u{b7} ")).with_sub(&cut(&b.subject, super::LABEL_CHARS)).with_active(b.current)
            })
            .collect();
        self.branches = rows;
        self.branch_list = ListView::new(BRANCH_BASE, Select::Single);
        self.branch_list.style = ListStyle::Cards;
        self.branch_list.set_items(items);
        let _ = self.branch_list.take_activated();
    }

    pub fn branch_rows(&self) -> &[BranchRow] {
        &self.branches
    }

    pub(crate) fn start_new_branch(&mut self) {
        let f = ModalForm::new(A_FORM, "New branch").with_note("The name of the branch. It starts where this one is and the changed files come along.").with_submit("Review").text("Name", "", "feature/search").required();
        self.modal = Modal::NewBranch(Box::new(f));
        self.status = None;
    }

    pub(crate) fn switch_cursor(&mut self) {
        match self.branch_list.cursor_id().map(String::from) {
            Some(n) => self.ask(GitOp::SwitchBranch(n)),
            None => self.say("Choose a branch first.", false),
        }
    }

    pub(crate) fn key_branches(&mut self, k: UiKey) {
        match k {
            UiKey::Enter | UiKey::Char('w') => self.switch_cursor(),
            UiKey::Char('n') => self.start_new_branch(),
            other => {
                self.branch_list.key(other);
                let _ = self.branch_list.take_activated();
            }
        }
    }

    // ---- the parts of a file
    /// Read the parts (hunks) of the unstaged changes of the file under the cursor and let the person choose.
    pub fn open_parts(&mut self, path: &str) {
        let Some(c) = self.open.clone() else { return };
        match self.port.unstaged_diff(&c.id, path) {
            Ok(d) => {
                let mut items: Vec<Item> = Vec::new();
                for f in &d.files {
                    let mut n = 0usize;
                    let mut cur: Option<(String, String)> = None;
                    let flush = |cur: &mut Option<(String, String)>, items: &mut Vec<Item>, n: &mut usize| {
                        if let Some((head, first)) = cur.take() {
                            items.push(Item::new(&n.to_string(), &cut(&format!("Part {}: {head}", *n + 1), super::LABEL_CHARS)).with_sub(&cut(&first, PART_CHARS)));
                            *n += 1;
                        }
                    };
                    for l in &f.lines {
                        match l.kind {
                            iyakki_ui_sdk::git::LineKind::Hunk => {
                                flush(&mut cur, &mut items, &mut n);
                                cur = Some((l.text.clone(), String::new()));
                            }
                            iyakki_ui_sdk::git::LineKind::Add | iyakki_ui_sdk::git::LineKind::Del => {
                                if let Some((_, first)) = cur.as_mut() {
                                    if first.is_empty() {
                                        *first = l.text.clone();
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                    flush(&mut cur, &mut items, &mut n);
                }
                if items.is_empty() {
                    return self.say("This file has no separate parts to stage: stage the whole file.", false);
                }
                let count = items.len();
                let mut list = ListView::new(HUNK_BASE, Select::Multi);
                list.set_items(items);
                self.parts = Some(Parts { path: path.to_string(), list, count });
                self.screen = Screen::Parts;
                self.status = None;
            }
            Err(e) => self.say(&e, false),
        }
    }

    pub fn part_count(&self) -> usize {
        self.parts.as_ref().map_or(0, |p| p.count)
    }

    pub(crate) fn stage_parts(&mut self) {
        let Some(p) = self.parts.as_ref() else { return };
        let mut hunks: Vec<usize> = p.list.selection().iter().filter_map(|s| s.parse().ok()).collect();
        hunks.sort_unstable();
        if hunks.is_empty() {
            return self.say("Choose at least one part first.", false);
        }
        let path = p.path.clone();
        self.ask(GitOp::StageHunks { path, hunks });
    }

    pub(crate) fn key_parts(&mut self, k: UiKey) {
        match k {
            UiKey::Char('s') | UiKey::Enter => self.stage_parts(),
            UiKey::Char(' ') => {
                if let Some(p) = self.parts.as_mut() {
                    if let Some(id) = p.list.cursor_id().map(String::from) {
                        p.list.pick.toggle(&id);
                    }
                }
            }
            other => {
                if let Some(p) = self.parts.as_mut() {
                    p.list.key(other);
                    let _ = p.list.take_activated();
                }
            }
        }
    }

    // ---- drawing
    pub(crate) fn draw_branches(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let body = m.size(TypeRole::Body);
        if area.h < self.list_need(m) {
            return;
        }
        let name = self.open.as_ref().map(|o| o.name.clone()).unwrap_or_default();
        let t = fit(c, body, &format!("Branches of {name}"), TextStyle::Bold, area.w);
        c.text(area.x, area.y, body, th.text, &t, TextStyle::Bold);
        let y = area.y + body * ROW_EM + m.gap(Space::Sm);
        if self.branches.is_empty() {
            let t = fit(c, body, "This repository has no local branch yet.", TextStyle::Regular, area.w);
            c.text(area.x, y, body, th.muted, &t, TextStyle::Regular);
            return;
        }
        self.branch_list.draw(c, th, m, Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0)));
    }

    pub(crate) fn draw_parts(&mut self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, area: Rect) {
        let (body, cap) = (m.size(TypeRole::Body), m.size(TypeRole::Caption));
        if area.h < m.control_h() * LIST_NEED_ROWS + body + cap {
            return;
        }
        let Some(p) = self.parts.as_mut() else { return };
        let t = fit(c, body, &format!("Parts of {}", p.path), TextStyle::Bold, area.w);
        c.text(area.x, area.y, body, th.text, &t, TextStyle::Bold);
        let mut y = area.y + body * ROW_EM;
        let chosen = p.list.selection().len();
        let t = fit(c, cap, &format!("{chosen} of {} chosen \u{b7} Space chooses, s stages the chosen parts", p.count), TextStyle::Regular, area.w);
        c.text(area.x, y, cap, th.muted, &t, TextStyle::Regular);
        y += cap * ROW_EM + m.gap(Space::Sm);
        p.list.draw(c, th, m, Rect::new(area.x, y, area.w, (area.bottom() - y).max(0.0)));
    }

    /// The line over the page while something is on its way: what, how it goes and how to stop waiting.
    pub(crate) fn draw_busy(&self, c: &mut dyn Canvas, th: &Theme, m: &Metrics, x: f32, y: f32, width: f32, now_ms: u64) -> f32 {
        let cap = m.size(TypeRole::Caption);
        let what = if self.job.active {
            let last = self.job.lines.last().cloned().unwrap_or_default();
            format!("{} {}", self.job.title, last)
        } else if self.waiting.is_some() {
            "Reading".to_string()
        } else if self.host_loading() {
            "Reading the host".to_string()
        } else {
            return y;
        };
        let dots = ".".repeat(((now_ms / DOT_MS) % DOT_CYCLE) as usize);
        let t = fit(c, cap, &format!("{}{dots}", what.trim_end_matches('\u{2026}')), TextStyle::Regular, width);
        c.text(x, y, cap, th.accent, &t, TextStyle::Regular);
        y + cap * ROW_EM + m.gap(Space::Xs)
    }

    /// The parts of a clone's open diff for a test: how many hunks the diff view shows.
    pub fn diff_view(&self) -> &DiffView {
        &self.diff
    }
}

/// A moving spinner: one more dot every this many milliseconds, up to `DOT_CYCLE`.
const DOT_MS: u64 = 350;
const DOT_CYCLE: u64 = 4;

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

pub(crate) fn form_event(f: &mut ModalForm, ev: &UiEvent) -> FormEvent {
    match ev {
        UiEvent::Action(a) if f.owns(*a) => f.action(*a),
        UiEvent::Key(k) => f.key(*k),
        UiEvent::KeyMod(k, m) => f.key_mod(*k, m.shift),
        UiEvent::Text(t) => f.text_in(t),
        UiEvent::Wheel(n) => {
            f.wheel(*n);
            FormEvent::None
        }
        _ => FormEvent::None,
    }
}

pub(crate) fn dialog_event(d: &mut Dialog, ev: &UiEvent) -> DialogEvent {
    match ev {
        UiEvent::Action(a) if d.owns(*a) => d.action(*a),
        UiEvent::Key(k) => d.key(*k),
        UiEvent::KeyMod(k, m) => d.key_mod(*k, m.shift),
        UiEvent::Wheel(n) => {
            d.wheel(*n);
            DialogEvent::None
        }
        _ => DialogEvent::None,
    }
}
