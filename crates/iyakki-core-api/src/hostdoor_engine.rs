//! The host door engine (F-SDK-9900): the grant of ONE offered folder of a connected window's computer, the listing and reading through it, and the copy QUEUE.
//!
//! * The connector OFFERS a folder with a one-time handle ([`HostDoor::offer`]); the person's yes on the card (the computer and the folder named) opens the door. Until then, nothing is listed.
//!   One folder at a time: a new offer lets the old one go at once and cancels what waited on it. Nothing is read in the background: the connector is asked only when a call needs it.
//! * A copy asks first (what, how many files, how many bytes, which way); nothing starts before the yes. After the yes it WAITS in the queue: one runs at a time, the person can force-start a
//!   waiting one, pause, resume and cancel. Each change of state is one audit line by names and sizes, never contents.
//! * The queue is poll-driven (`DoorReq::Step`, one file per running job per call) like the Host files copy; a background pump in the core is a next slice.
//! * The Files app's own transfer job (`iyakki-app-files::transfer::Job`) is a single job of the app, not a queue; this is the queue (states queued, running, paused, cancelled, done, failed).
//!
//! The lock is held during a connector call: a slow connector stalls this door only (every person's state is in one map); fine for one folder per person, noted for the pump slice.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};

use crate::files::{check_rel, join, parent, FileChange, Files, MAX_DEPTH};
use crate::hostdoor::*;

type Sink = Arc<dyn Fn(&str, &str) + Send + Sync>;

#[derive(Clone, Debug)]
enum Step {
    Dir(String),
    File { src: String, dst: String },
}

struct Plan {
    direction: Direction,
    exists: Exists,
    steps: Vec<Step>,
    files: usize,
    bytes: u64,
    title: String,
    card: String,
}

struct Grant {
    computer: String,
    folder: String,
    conn: Arc<dyn DoorConnector>,
    card: Option<String>,
    active: bool,
}

struct Job {
    id: u64,
    state: JobState,
    plan: Plan,
    next: usize,
    done_files: usize,
    done_bytes: u64,
    outcome: String,
}

/// F-SDK-9950e: a save in pieces the person said yes to (`total` bytes in all) and a question that still waits.
struct Save {
    total: u64,
}

#[derive(Default)]
struct UserDoor {
    saves: HashMap<String, Save>,
    save_asks: Vec<(String, String, u64)>,
    grant: Option<Grant>,
    pending: Vec<(String, Plan)>,
    jobs: Vec<Job>,
}

#[derive(Default)]
struct State {
    users: HashMap<String, UserDoor>,
    used_handles: HashSet<String>,
    next_job: u64,
    next_call: u64,
    audit: Vec<String>,
}

#[derive(Default)]
pub struct HostDoor {
    st: Mutex<State>,
    sink: Mutex<Option<Sink>>,
}

fn size_words(b: u64) -> String {
    if b < 1024 {
        format!("{b} B")
    } else if b < 1024 * 1024 {
        format!("{} KB", b / 1024)
    } else {
        format!("{} MB", b / (1024 * 1024))
    }
}

fn plural(n: usize) -> String {
    format!("{n} file{}", if n == 1 { "" } else { "s" })
}

fn plain_name(n: &str) -> bool {
    !n.is_empty() && n != "." && n != ".." && !n.contains('/') && !n.contains('\\') && !n.chars().any(char::is_control) && n.len() <= crate::files::MAX_NAME
}

fn last(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

/// `a.txt` taken: `a (2).txt`, then `a (3).txt` ...
fn keep_both_name(name: &str, n: u32) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 => format!("{} ({n}){}", &name[..i], &name[i..]),
        _ => format!("{name} ({n})"),
    }
}

/// One side of a copy as the walk sees it: the person's files or the offered folder.
struct Side<'a> {
    user: &'a str,
    files: &'a dyn Files,
    conn: &'a dyn DoorConnector,
    mine: bool,
}

impl Side<'_> {
    fn list(&self, dir: &str) -> Result<Vec<DoorEntry>, String> {
        if self.mine {
            let l = self.files.list(self.user, dir)?;
            if l.truncated {
                return Err("A folder has more entries than can be listed: copy it in parts.".into());
            }
            Ok(l.entries.into_iter().map(|e| DoorEntry { name: e.name, is_dir: e.is_dir, size: e.size }).collect())
        } else {
            self.conn.list(dir)
        }
    }
    fn exists(&self, path: &str) -> Result<bool, String> {
        if self.mine {
            let name = last(path);
            Ok(self.files.list(self.user, &parent(path))?.entries.iter().any(|e| e.name == name))
        } else {
            self.conn.exists(path)
        }
    }
    fn mkdir(&self, path: &str) -> Result<(), String> {
        if self.mine {
            if self.exists(path)? {
                return Ok(());
            }
            self.files.apply(self.user, &FileChange::MakeDir { dir: parent(path), name: last(path).to_string() }).map(|_| ())
        } else {
            self.conn.mkdir(path)
        }
    }
    fn read(&self, path: &str) -> Result<Vec<u8>, String> {
        let b = if self.mine { self.files.read_bytes(self.user, path, MAX_DOOR_FILE)? } else { self.conn.read(path, MAX_DOOR_FILE)? };
        if b.len() > MAX_DOOR_FILE {
            return Err(format!("{path} is larger than {} MB", MAX_DOOR_FILE >> 20));
        }
        Ok(b)
    }
    fn write(&self, path: &str, bytes: &[u8], replace: bool) -> Result<(), String> {
        if self.mine {
            self.files.apply(self.user, &FileChange::SaveBytes { path: path.to_string(), bytes: bytes.to_vec() }).map(|_| ())
        } else {
            self.conn.write(path, bytes, replace)
        }
    }
}

#[derive(Default)]
struct Walk {
    steps: Vec<Step>,
    files: usize,
    bytes: u64,
    secret: usize,
    odd: usize,
    big: Vec<String>,
}

fn walk(side: &Side, w: &mut Walk, src: &str, dst: &str, depth: usize) -> Result<(), String> {
    if depth > MAX_DEPTH {
        return Err(format!("The folders go deeper than {MAX_DEPTH} levels: nothing was copied."));
    }
    w.steps.push(Step::Dir(dst.to_string()));
    for e in side.list(src)? {
        if !plain_name(&e.name) {
            w.odd += 1;
            continue;
        }
        if secret_kind(&e.name) {
            w.secret += 1;
            continue;
        }
        if w.files >= MAX_COPY_FILES {
            return Err(format!("More than {MAX_COPY_FILES} files: copy it in parts."));
        }
        let (s, d) = (join(src, &e.name), join(dst, &e.name));
        if e.is_dir {
            walk(side, w, &s, &d, depth + 1)?;
        } else if e.size as usize > MAX_DOOR_FILE {
            w.big.push(e.name);
        } else {
            w.steps.push(Step::File { src: s, dst: d });
            w.files += 1;
            w.bytes += e.size;
        }
    }
    Ok(())
}

impl HostDoor {
    pub fn new() -> HostDoor {
        HostDoor::default()
    }

    /// Where each audit line goes besides the in-memory list (the real core writes its audit log here).
    pub fn set_audit(&self, f: Sink) {
        *self.sink.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(f);
    }

    pub fn audit_lines(&self) -> Vec<String> {
        self.lock().audit.clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.st.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn log(&self, st: &mut State, user: &str, line: String) {
        if let Some(s) = self.sink.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref() {
            s(user, &line);
        }
        st.audit.push(format!("{user}: {line}"));
        if st.audit.len() > 500 {
            st.audit.remove(0);
        }
    }

    /// The connector offers the folder `folder` of the computer `computer` for `user`, with a one-time `handle`. The reply is the card the person answers; nothing is open before the yes.
    pub fn offer(&self, user: &str, computer: &str, folder: &str, handle: &str, conn: Arc<dyn DoorConnector>) -> Result<DoorReply, String> {
        let mut st = self.lock();
        if handle.len() < 16 || handle.len() > 128 || !handle.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err("The connector's handle is not acceptable (a one-time handle of 16 or more letters and digits).".into());
        }
        if !st.used_handles.insert(handle.to_string()) {
            return Err("That handle was used before: a handle works once.".into());
        }
        if !plain_name(computer) || !plain_name(folder) {
            return Err("The computer and the folder need plain names.".into());
        }
        self.drop_grant(&mut st, user, "another folder was offered");
        st.next_call += 1;
        let call = format!("door-{}", st.next_call);
        let words = format!("{computer} offers its folder \"{folder}\". If you say yes, IYAKKI can list and read only that folder (never anything outside it, and never keys or the .ssh folder), and every copy asks again before it starts. You can let it go at any time.");
        st.users.entry(user.to_string()).or_default().grant = Some(Grant { computer: computer.into(), folder: folder.into(), conn, card: Some(call.clone()), active: false });
        self.log(&mut st, user, format!("door.offer computer={computer} folder={folder}"));
        Ok(DoorReply::Card { call, words })
    }

    /// Let go of the grant (the connector is told), cancel the jobs that waited on it and forget the questions.
    fn drop_grant(&self, st: &mut State, user: &str, why: &str) {
        let mut lines = Vec::new();
        if let Some(u) = st.users.get_mut(user) {
            if let Some(g) = u.grant.take() {
                g.conn.release();
                lines.push(format!("door.revoke computer={} folder={} ({why})", g.computer, g.folder));
            }
            u.pending.clear();
            u.saves.clear();
            u.save_asks.clear();
            for j in u.jobs.iter_mut().filter(|j| !j.state.finished()) {
                j.state = JobState::Cancelled;
                j.outcome = format!("Cancelled: the folder was let go. {} copied before that stay where they are.", plural(j.done_files));
                lines.push(format!("job.cancel id={} (the folder was let go)", j.id));
            }
        }
        for l in lines {
            self.log(st, user, l);
        }
    }

    /// F-SDK-9977: the background pump. WHAT: one step of every running copy of every person whose folder is open, with no request from a Files window, so a copy goes on while no window
    /// ticks. The number is how many persons had a running copy that was stepped (0: nothing ran, and the connector was asked nothing). WHY here: the same `step` a window's
    /// `Queue`/`Step` request makes, so the audit lines, the pause, the cancel and the let-go rules are one code path. The caller (the core's own timer) decides how often.
    pub fn pump(&self, files: &dyn Files) -> usize {
        let mut st = self.lock();
        let mut users: Vec<String> = st.users.iter().filter(|(_, u)| u.grant.as_ref().is_some_and(|g| g.active) && u.jobs.iter().any(|j| j.state == JobState::Running)).map(|(n, _)| n.clone()).collect();
        users.sort();
        for u in &users {
            self.step(&mut st, files, u);
        }
        users.len()
    }

    pub fn call(&self, files: &dyn Files, user: &str, app: &str, req: &DoorReq) -> Result<DoorReply, String> {
        if app != ONLY_APP {
            let mut st = self.lock();
            self.log(&mut st, user, format!("door.refused app={app}: only the Files app uses the computer's folder"));
            return Err("Only the Files app can use the computer's folder.".into());
        }
        check_door_req(req)?;
        let mut st = self.lock();
        match req {
            DoorReq::Status => Ok(DoorReply::Status(Self::status(&st, user))),
            DoorReq::OfferAnswer { call, approve } => self.offer_answer(&mut st, user, call, *approve),
            DoorReq::Revoke => {
                if st.users.get(user).is_none_or(|u| u.grant.is_none()) {
                    return Ok(DoorReply::Done { words: "No folder of a computer is offered.".into() });
                }
                self.drop_grant(&mut st, user, "you let it go");
                Ok(DoorReply::Done { words: "The folder was let go.".into() })
            }
            DoorReq::List { dir } => {
                let conn = Self::open_conn(&st, user)?;
                let (mut entries, mut skipped) = (Vec::new(), 0);
                for e in conn.list(dir)? {
                    if !plain_name(&e.name) || secret_kind(&e.name) {
                        skipped += 1;
                    } else {
                        entries.push(e);
                    }
                }
                entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
                Ok(DoorReply::Listing { dir: dir.clone(), entries, skipped })
            }
            DoorReq::Read { path, max } => {
                let conn = Self::open_conn(&st, user)?;
                let b = conn.read(path, *max)?;
                if b.len() > *max {
                    return Err(format!("{path} is larger than {} bytes: nothing was read.", max));
                }
                self.log(&mut st, user, format!("door.read {path} {} bytes", b.len()));
                Ok(DoorReply::Data { b64: b64_encode(&b) })
            }
            DoorReq::CopyAsk { direction, paths, dest, exists } => self.copy_ask(&mut st, files, user, *direction, paths, dest, *exists),
            DoorReq::CopyAnswer { call, approve } => self.copy_answer(&mut st, user, call, *approve),
            DoorReq::Queue => Ok(DoorReply::Queue { jobs: Self::jobs(&st, user) }),
            DoorReq::Step => {
                self.step(&mut st, files, user);
                Ok(DoorReply::Queue { jobs: Self::jobs(&st, user) })
            }
            DoorReq::Pause { job } => self.change_job(&mut st, user, *job, "pause"),
            DoorReq::Resume { job } => self.change_job(&mut st, user, *job, "resume"),
            DoorReq::Cancel { job } => self.change_job(&mut st, user, *job, "cancel"),
            DoorReq::RunNow { job } => self.change_job(&mut st, user, *job, "run_now"),
            DoorReq::Append { path, offset, total, b64 } => self.append(&mut st, user, path, *offset, *total, b64),
            DoorReq::AppendAnswer { call, approve } => self.append_answer(&mut st, user, call, *approve),
            DoorReq::Finish { path } => self.finish_save(&mut st, user, path),
            DoorReq::Discard { path } => self.discard_save(&mut st, user, path),
        }
    }

    /// How many bytes the part file of `path` holds now (0 when it is not there), read from the folder's listing.
    fn held(conn: &dyn DoorConnector, part: &str) -> Result<u64, String> {
        let name = last(part);
        Ok(conn.list(&parent(part))?.into_iter().find(|e| e.name == name && !e.is_dir).map_or(0, |e| e.size))
    }

    fn append(&self, st: &mut State, user: &str, path: &str, offset: u64, total: u64, b64: &str) -> Result<DoorReply, String> {
        let conn = Self::open_conn(st, user)?;
        let u = st.users.get(user).ok_or("No folder of a computer is offered.")?;
        let Some(save) = u.saves.get(path) else {
            // the first piece asks first; asked again before the answer it is the same question
            if let Some((c, _, _)) = u.save_asks.iter().find(|(_, p, _)| p == path) {
                let g = u.grant.as_ref().ok_or("No folder of a computer is offered.")?;
                return Ok(DoorReply::Card { call: c.clone(), words: Self::save_card(path, total, &g.computer, &g.folder) });
            }
            if u.save_asks.len() >= MAX_PENDING_COPIES {
                return Err(format!("{MAX_PENDING_COPIES} saves are already waiting for your answer: answer them first."));
            }
            let g = u.grant.as_ref().ok_or("No folder of a computer is offered.")?;
            let words = Self::save_card(path, total, &g.computer, &g.folder);
            st.next_call += 1;
            let call = format!("save-{}", st.next_call);
            st.users.entry(user.to_string()).or_default().save_asks.push((call.clone(), path.to_string(), total));
            self.log(st, user, format!("door.append.asked {path} {total} bytes"));
            return Ok(DoorReply::Card { call, words });
        };
        if total != save.total {
            return Err(format!("The file was started as {} bytes, not {total}.", save.total));
        }
        let bytes = b64_decode(b64).ok_or("the piece is not plain base64")?;
        if offset + bytes.len() as u64 > total {
            return Err(format!("That is more than the {total} bytes the file was started with."));
        }
        let part = format!("{path}{PART_END}");
        let held = Self::held(conn.as_ref(), &part)?;
        if held != offset {
            return Err(format!("The part holds {held} bytes, not {offset}: continue from {held}."));
        }
        conn.append(&part, offset, &bytes)?;
        Ok(DoorReply::Done { words: format!("{} of {} saved.", size_words(offset + bytes.len() as u64), size_words(total)) })
    }

    fn save_card(path: &str, total: u64, computer: &str, folder: &str) -> String {
        format!("Save \"{path}\" ({}, {total} B) into the folder \"{folder}\" of {computer}? It is written there in pieces and gets its name only when the last piece arrived; a file that is already there is never replaced. Nothing is written before you say yes.", size_words(total))
    }

    fn append_answer(&self, st: &mut State, user: &str, call: &str, approve: bool) -> Result<DoorReply, String> {
        let u = st.users.get_mut(user).ok_or("There is no such question waiting.")?;
        let i = u.save_asks.iter().position(|(c, _, _)| c == call).ok_or("There is no such question waiting.")?;
        let (_, path, total) = u.save_asks.remove(i);
        if !approve {
            self.log(st, user, format!("door.append.no {path}"));
            return Ok(DoorReply::Done { words: "Not saved: you said no.".into() });
        }
        st.users.entry(user.to_string()).or_default().saves.insert(path.clone(), Save { total });
        self.log(st, user, format!("door.append.yes {path}"));
        Ok(DoorReply::Done { words: format!("Saving \"{path}\" is allowed: send the pieces in order.") })
    }

    fn finish_save(&self, st: &mut State, user: &str, path: &str) -> Result<DoorReply, String> {
        let conn = Self::open_conn(st, user)?;
        let total = st.users.get(user).and_then(|u| u.saves.get(path)).map(|s| s.total).ok_or("No save of that name was started (or you did not say yes).")?;
        let part = format!("{path}{PART_END}");
        let held = Self::held(conn.as_ref(), &part)?;
        if held != total {
            return Err(format!("The part holds {held} of {total} bytes: the file is not whole yet, so it was not named."));
        }
        let (dir, name) = (parent(path), last(path).to_string());
        let mut target = path.to_string();
        let mut n = 2;
        while conn.exists(&target)? {
            target = join(&dir, &keep_both_name(&name, n));
            n += 1;
            if n > 99 {
                return Err(format!("{path}: too many files of that name."));
            }
        }
        conn.rename_new(&part, &target)?;
        if let Some(u) = st.users.get_mut(user) {
            u.saves.remove(path);
        }
        self.log(st, user, format!("door.append.done {target} {total} bytes"));
        Ok(DoorReply::Done { words: format!("Saved as {target} ({}).", size_words(total)) })
    }

    fn discard_save(&self, st: &mut State, user: &str, path: &str) -> Result<DoorReply, String> {
        let conn = Self::open_conn(st, user)?;
        let part = format!("{path}{PART_END}");
        if Self::held(conn.as_ref(), &part)? > 0 || conn.exists(&part)? {
            conn.remove(&part)?;
        }
        if let Some(u) = st.users.get_mut(user) {
            u.saves.remove(path);
        }
        self.log(st, user, format!("door.append.discard {path}"));
        Ok(DoorReply::Done { words: "The part was thrown away.".into() })
    }

    fn open_conn(st: &State, user: &str) -> Result<Arc<dyn DoorConnector>, String> {
        match st.users.get(user).and_then(|u| u.grant.as_ref()) {
            None => Err("No folder of a computer is offered. Pick a folder in the connector first.".into()),
            Some(g) if !g.active => Err("The offered folder waits for your yes: answer the card first.".into()),
            Some(g) => Ok(g.conn.clone()),
        }
    }

    fn status(st: &State, user: &str) -> DoorStatus {
        let mut s = DoorStatus::default();
        let Some(u) = st.users.get(user) else {
            s.note = "No folder of a computer is offered.".into();
            return s;
        };
        s.queued = u.jobs.iter().filter(|j| j.state == JobState::Queued).count();
        s.running = u.jobs.iter().filter(|j| j.state == JobState::Running).count();
        s.paused = u.jobs.iter().filter(|j| j.state == JobState::Paused).count();
        match &u.grant {
            None => s.note = "No folder of a computer is offered.".into(),
            Some(g) => {
                s.offered = true;
                s.active = g.active;
                s.computer = g.computer.clone();
                s.folder = g.folder.clone();
                s.waiting_card = g.card.clone();
                s.note = if g.active { format!("The folder \"{}\" of {} is open.", g.folder, g.computer) } else { "Waiting for your yes on the card.".into() };
            }
        }
        s
    }

    fn offer_answer(&self, st: &mut State, user: &str, call: &str, approve: bool) -> Result<DoorReply, String> {
        let waiting = st.users.get(user).and_then(|u| u.grant.as_ref()).and_then(|g| g.card.clone());
        if waiting.as_deref() != Some(call) {
            return Err("There is no such question waiting.".into());
        }
        if !approve {
            self.drop_grant(st, user, "you said no");
            return Ok(DoorReply::Done { words: "Not opened: you said no.".into() });
        }
        let g = st.users.get_mut(user).and_then(|u| u.grant.as_mut()).ok_or("There is no such question waiting.")?;
        g.card = None;
        g.active = true;
        let (c, f) = (g.computer.clone(), g.folder.clone());
        self.log(st, user, format!("door.granted computer={c} folder={f}"));
        Ok(DoorReply::Done { words: format!("The folder \"{f}\" of {c} is open for you. Nothing is read until you ask.") })
    }

    #[allow(clippy::too_many_arguments)]
    fn copy_ask(&self, st: &mut State, files: &dyn Files, user: &str, direction: Direction, paths: &[String], dest: &str, exists: Exists) -> Result<DoorReply, String> {
        let conn = Self::open_conn(st, user)?;
        let u = st.users.get(user).ok_or("No folder of a computer is offered.")?;
        if u.pending.len() >= MAX_PENDING_COPIES {
            return Err(format!("{MAX_PENDING_COPIES} copies are already waiting for your answer: answer them first."));
        }
        let g = u.grant.as_ref().ok_or("No folder of a computer is offered.")?;
        let (computer, folder) = (g.computer.clone(), g.folder.clone());
        let (src_side, dst_side) = match direction {
            Direction::In => (Side { user, files, conn: conn.as_ref(), mine: false }, Side { user, files, conn: conn.as_ref(), mine: true }),
            Direction::Out => (Side { user, files, conn: conn.as_ref(), mine: true }, Side { user, files, conn: conn.as_ref(), mine: false }),
        };
        let _ = &dst_side;
        let mut w = Walk::default();
        // the destination folders first, one step per missing level
        let mut acc = String::new();
        for part in check_rel(dest)? {
            acc = join(&acc, part);
            w.steps.push(Step::Dir(acc.clone()));
        }
        for p in paths {
            let name = last(p);
            let entry = src_side.list(&parent(p))?.into_iter().find(|e| e.name == name).ok_or_else(|| format!("{p} is not there."))?;
            let dst = join(dest, name);
            if entry.is_dir {
                walk(&src_side, &mut w, p, &dst, 0)?;
            } else if entry.size as usize > MAX_DOOR_FILE {
                w.big.push(name.to_string());
            } else {
                w.steps.push(Step::File { src: p.clone(), dst });
                w.files += 1;
                w.bytes += entry.size;
            }
            if w.files > MAX_COPY_FILES {
                return Err(format!("More than {MAX_COPY_FILES} files: copy it in parts."));
            }
        }
        if w.files == 0 {
            return Err(format!("There is nothing to copy{}.", if w.big.is_empty() { String::new() } else { format!(": {} too big (over {} MB)", w.big.join(", "), MAX_DOOR_FILE >> 20) }));
        }
        let (from, to) = match direction {
            Direction::In => (format!("the folder \"{folder}\" of {computer}"), if dest.is_empty() { "your files".to_string() } else { format!("your files, folder {dest}") }),
            Direction::Out => ("your files".to_string(), format!("the folder \"{folder}\" of {computer}{}", if dest.is_empty() { String::new() } else { format!(", folder {dest}") })),
        };
        let first = paths.first().map(String::as_str).unwrap_or("");
        let title = format!("Copy {} ({}) from {from} to {to}", plural(w.files), size_words(w.bytes));
        let mut card = format!("{title}?");
        let mut notes = Vec::new();
        if w.secret > 0 {
            notes.push(format!("{} never sent (keys and the ssh folder)", plural(w.secret)));
        }
        if !w.big.is_empty() {
            notes.push(format!("{} too big (over {} MB): {}", plural(w.big.len()), MAX_DOOR_FILE >> 20, w.big.join(", ")));
        }
        if w.odd > 0 {
            notes.push(format!("{} with an odd name left out", plural(w.odd)));
        }
        if !notes.is_empty() {
            card.push_str(&format!(" Left out: {}.", notes.join("; ")));
        }
        card.push_str(match exists {
            Exists::Fail => " A name that is already there stops the copy.",
            Exists::KeepBoth => " A name that is already there is kept and the new file gets another name.",
            Exists::Replace => " A name that is already there is replaced.",
        });
        card.push_str(" Nothing starts before you say yes; then it waits in the queue and you can pause or cancel it.");
        st.next_call += 1;
        let call = format!("copy-{}", st.next_call);
        let dir = match direction {
            Direction::In => "in",
            Direction::Out => "out",
        };
        let line = format!("copy.asked {dir} files={} bytes={} first={first} dest={dest}", w.files, w.bytes);
        let plan = Plan { direction, exists, steps: w.steps, files: w.files, bytes: w.bytes, title, card: card.clone() };
        st.users.entry(user.to_string()).or_default().pending.push((call.clone(), plan));
        self.log(st, user, line);
        Ok(DoorReply::Card { call, words: card })
    }

    fn copy_answer(&self, st: &mut State, user: &str, call: &str, approve: bool) -> Result<DoorReply, String> {
        let u = st.users.get_mut(user).ok_or("There is no such question waiting.")?;
        let i = u.pending.iter().position(|(c, _)| c == call).ok_or("There is no such question waiting.")?;
        let (_, plan) = u.pending.remove(i);
        if !approve {
            self.log(st, user, format!("copy.answered no files={}", plan.files));
            return Ok(DoorReply::Done { words: "Not copied: you said no.".into() });
        }
        st.next_job += 1;
        let id = st.next_job;
        let _ = &plan.card;
        let files = plan.files;
        let u = st.users.entry(user.to_string()).or_default();
        u.jobs.push(Job { id, state: JobState::Queued, plan, next: 0, done_files: 0, done_bytes: 0, outcome: String::new() });
        while u.jobs.len() > MAX_JOBS {
            match u.jobs.iter().position(|j| j.state.finished()) {
                Some(p) => {
                    u.jobs.remove(p);
                }
                None => break,
            }
        }
        self.log(st, user, format!("copy.answered yes files={files}"));
        self.log(st, user, format!("job.queued id={id}"));
        let ahead = self.promote(st, user);
        let u = &st.users[user];
        let me = u.jobs.iter().find(|j| j.id == id).map(|j| j.state).unwrap_or(JobState::Queued);
        let words = if me == JobState::Running {
            format!("Copy {id} is running.")
        } else {
            format!("Copy {id} is queued ({ahead} ahead). Press Run now to start it first.")
        };
        Ok(DoorReply::Done { words })
    }

    /// Start the first queued job when none runs. Returns how many jobs are ahead of a queued job now (running or queued earlier).
    fn promote(&self, st: &mut State, user: &str) -> usize {
        let mut started = None;
        if let Some(u) = st.users.get_mut(user) {
            if !u.jobs.iter().any(|j| j.state == JobState::Running) {
                if let Some(j) = u.jobs.iter_mut().find(|j| j.state == JobState::Queued) {
                    j.state = JobState::Running;
                    started = Some(j.id);
                }
            }
        }
        if let Some(id) = started {
            self.log(st, user, format!("job.running id={id}"));
        }
        st.users.get(user).map(|u| u.jobs.iter().filter(|j| matches!(j.state, JobState::Running | JobState::Queued)).count().saturating_sub(1)).unwrap_or(0)
    }

    fn jobs(st: &State, user: &str) -> Vec<DoorJob> {
        st.users
            .get(user)
            .map(|u| {
                u.jobs
                    .iter()
                    .map(|j| DoorJob {
                        id: j.id,
                        state: j.state,
                        direction: j.plan.direction,
                        files: j.plan.files,
                        bytes: j.plan.bytes,
                        done_files: j.done_files,
                        done_bytes: j.done_bytes,
                        words: if j.state.finished() { j.outcome.clone() } else { j.plan.title.clone() },
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    fn change_job(&self, st: &mut State, user: &str, id: u64, what: &str) -> Result<DoorReply, String> {
        let u = st.users.get_mut(user).ok_or_else(|| format!("There is no copy number {id}."))?;
        let j = u.jobs.iter_mut().find(|j| j.id == id).ok_or_else(|| format!("There is no copy number {id}."))?;
        if j.state.finished() {
            return Err(format!("Copy {id} is already {}.", j.state.word()));
        }
        let words = match (what, j.state) {
            ("pause", JobState::Paused) => return Err(format!("Copy {id} is already paused.")),
            ("pause", _) => {
                j.state = JobState::Paused;
                format!("Copy {id} is paused after {}. Resume it when you want.", plural(j.done_files))
            }
            ("resume", JobState::Paused) => {
                j.state = JobState::Queued;
                format!("Copy {id} goes on where it stopped.")
            }
            ("resume", _) => return Err(format!("Copy {id} is not paused.")),
            ("cancel", _) => {
                j.state = JobState::Cancelled;
                j.outcome = format!("Cancelled. {} copied before that stay where they are; nothing else is copied.", plural(j.done_files));
                j.outcome.clone()
            }
            ("run_now", JobState::Running) => return Ok(DoorReply::Done { words: format!("Copy {id} is already running.") }),
            ("run_now", _) => {
                j.state = JobState::Running;
                format!("Copy {id} runs now, also while others run or wait.")
            }
            _ => return Err("Unknown action.".into()),
        };
        self.log(st, user, format!("job.{what} id={id}"));
        if what != "run_now" {
            self.promote(st, user);
        }
        Ok(DoorReply::Done { words })
    }

    /// One step of every running job.
    fn step(&self, st: &mut State, files: &dyn Files, user: &str) {
        let Some(conn) = st.users.get(user).and_then(|u| u.grant.as_ref()).filter(|g| g.active).map(|g| g.conn.clone()) else { return };
        let ids: Vec<u64> = st.users.get(user).map(|u| u.jobs.iter().filter(|j| j.state == JobState::Running).map(|j| j.id).collect()).unwrap_or_default();
        for id in ids {
            let mut lines = Vec::new();
            if let Some(j) = st.users.get_mut(user).and_then(|u| u.jobs.iter_mut().find(|j| j.id == id)) {
                if j.state == JobState::Running {
                    Self::step_job(j, files, user, conn.as_ref());
                    match j.state {
                        JobState::Done => lines.push(format!("job.done id={id} files={} bytes={}", j.done_files, j.done_bytes)),
                        JobState::Failed => lines.push(format!("job.failed id={id} {}", j.outcome)),
                        _ => {}
                    }
                }
            }
            for l in lines {
                self.log(st, user, l);
            }
        }
        self.promote(st, user);
    }

    fn step_job(j: &mut Job, files: &dyn Files, user: &str, conn: &dyn DoorConnector) {
        let (src_side, dst_side) = match j.plan.direction {
            Direction::In => (Side { user, files, conn, mine: false }, Side { user, files, conn, mine: true }),
            Direction::Out => (Side { user, files, conn, mine: true }, Side { user, files, conn, mine: false }),
        };
        let Some(step) = j.plan.steps.get(j.next).cloned() else {
            return Self::finish(j);
        };
        let r: Result<(), String> = match &step {
            Step::Dir(d) => dst_side.mkdir(d),
            Step::File { src, dst } => (|| {
                let bytes = src_side.read(src)?;
                let (target, replace) = match (dst_side.exists(dst)?, j.plan.exists) {
                    (false, _) => (dst.clone(), false),
                    (true, Exists::Replace) => (dst.clone(), true),
                    (true, Exists::Fail) => return Err(format!("{dst} is already there; nothing was replaced.")),
                    (true, Exists::KeepBoth) => {
                        let (dir, name) = (parent(dst), last(dst).to_string());
                        let mut n = 2;
                        loop {
                            let cand = join(&dir, &keep_both_name(&name, n));
                            if !dst_side.exists(&cand)? {
                                break (cand, false);
                            }
                            n += 1;
                            if n > 99 {
                                return Err(format!("{dst}: too many copies of that name."));
                            }
                        }
                    }
                };
                dst_side.write(&target, &bytes, replace)?;
                j.done_files += 1;
                j.done_bytes += bytes.len() as u64;
                Ok(())
            })(),
        };
        match r {
            Ok(()) => {
                j.next += 1;
                if j.next >= j.plan.steps.len() {
                    Self::finish(j);
                }
            }
            Err(e) => {
                let at = match &step {
                    Step::Dir(d) | Step::File { dst: d, .. } => d.clone(),
                };
                j.state = JobState::Failed;
                j.outcome = format!("Stopped at {at}: {e} {} copied before that stay where they are.", plural(j.done_files));
            }
        }
    }

    fn finish(j: &mut Job) {
        j.state = JobState::Done;
        j.outcome = format!("Copied {} ({}).", plural(j.done_files), size_words(j.done_bytes));
    }
}
