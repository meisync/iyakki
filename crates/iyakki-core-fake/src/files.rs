//! Files of made-up homes for tests (the `Files` facet): `(user, path) -> entry`, with the same checks as the real one.

use std::collections::BTreeMap;
use std::sync::Mutex;

use iyakki_core_api::files::{check_net_share, NetShareAsk, NetShareInfo, NetShareRequest, MAX_NET_SHARES_ASKED, MAX_NET_SHARES_RUNNING, PickBook, check_change, check_rel, is_hidden, join, parent, sort_entries, ChangeBook, FileChange, FileEntry, Files, Listing, MAX_LIST, MAX_READ};

#[derive(Clone)]
enum Node {
    Dir,
    File(String),
    /// A file that is not text (a client's upload).
    Bytes(Vec<u8>),
}

#[derive(Default)]
pub struct FakeFileTree {
    nodes: Mutex<BTreeMap<(String, String), Node>>,
    book: ChangeBook,
    /// F-SDK-9965: the picked-file tickets (the rules are the trait's own defaults).
    picks: PickBook,
    /// F-SDK-9966 (a FAKE of the real manager in `iyakki-agent::foldershare`): the share cards waiting and the shares running; no socket is opened.
    shares: Mutex<FakeShares>,
    /// F-SDK-9910 (a FAKE of the cloud drive door): one made-up Google Drive for every person of the fake.
    pub cloud: crate::clouddrive::FakeCloudDrive,
    /// F-SDK-9580 (a FAKE of the object storage door): the made-up stores of every person of the fake; the test saves one with `objects.add_store`.
    pub objects: crate::objectdoor::FakeObjectStore,
    /// F-SDK-9900 (a FAKE of the host door): the real engine over the fake's own files; the test (the connector) offers a folder with `door_offer`.
    pub door: iyakki_core_api::hostdoor_engine::HostDoor,
    /// What was moved to the trash, `(user, old path)`.
    trash: Mutex<Vec<(String, String)>>,
    /// F-SDK-9904 (a FAKE of the real scope in `iyakki-agent::appfiles_real`): the home folders each SDK app was allowed, `(user, app) -> folders`, and the grant questions waiting,
    /// `(user, call) -> (app, folder)`. The fake's own folder of an app is a single empty folder `document`; the real core's is a folder on disk.
    app_grants: Mutex<BTreeMap<(String, String), Vec<String>>>,
    app_asks: Mutex<BTreeMap<(String, String), (String, String)>>,
    app_n: Mutex<u32>,
    /// F-SDK-9571 (a FAKE of the real rows of `iyakki-approot`): what each person's apps keep, as the usage rows and the gathered rows by view word.
    app_data: Mutex<BTreeMap<String, FakeAppData>>,
}

#[derive(Default, Clone)]
struct FakeAppData {
    usage: Vec<iyakki_core_api::files::AppDataUsage>,
    rows: Vec<(String, iyakki_core_api::files::AppDataRow)>,
}

#[derive(Default)]
struct FakeShares {
    n: u32,
    asked: Vec<(String, String, NetShareRequest)>,
    running: Vec<(String, NetShareInfo)>,
    ended: Vec<(String, NetShareInfo)>,
}

fn lk<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl FakeFileTree {
    /// F-SDK-9571: the usage rows `user`'s apps report.
    pub fn put_app_usage(&self, user: &str, app: &str, used: u64, limit: Option<u64>) {
        lk(&self.app_data).entry(user.into()).or_default().usage.push(iyakki_core_api::files::AppDataUsage { app: app.into(), used, limit });
    }

    /// F-SDK-9571: one file of the gathered view `word` of `user` (the app and the path in the app's own folder).
    pub fn put_app_row(&self, user: &str, word: &str, app: &str, path: &str, size: u64) {
        lk(&self.app_data).entry(user.into()).or_default().rows.push((word.into(), iyakki_core_api::files::AppDataRow { app: app.into(), path: path.into(), size }));
    }

    /// A file with text; the folders above it are made.
    pub fn put_file(&self, user: &str, path: &str, text: &str) {
        let mut g = lk(&self.nodes);
        let mut p = parent(path);
        while !p.is_empty() {
            g.entry((user.into(), p.clone())).or_insert(Node::Dir);
            p = parent(&p);
        }
        g.insert((user.into(), path.into()), Node::File(text.into()));
    }

    /// A file with bytes that are not text (a picture); the folders above it are made. F-SDK-5600 test door.
    pub fn put_bytes(&self, user: &str, path: &str, bytes: &[u8]) {
        let mut g = lk(&self.nodes);
        let mut p = parent(path);
        while !p.is_empty() {
            g.entry((user.into(), p.clone())).or_insert(Node::Dir);
            p = parent(&p);
        }
        g.insert((user.into(), path.into()), Node::Bytes(bytes.to_vec()));
    }

    pub fn trashed(&self) -> Vec<(String, String)> {
        lk(&self.trash).clone()
    }

    pub fn text_of(&self, user: &str, path: &str) -> Option<String> {
        match lk(&self.nodes).get(&(user.to_string(), path.to_string())) {
            Some(Node::File(t)) => Some(t.clone()),
            _ => None,
        }
    }

    /// The bytes of a file (text or not), as saved.
    pub fn bytes_of(&self, user: &str, path: &str) -> Option<Vec<u8>> {
        match lk(&self.nodes).get(&(user.to_string(), path.to_string())) {
            Some(Node::File(t)) => Some(t.clone().into_bytes()),
            Some(Node::Bytes(b)) => Some(b.clone()),
            _ => None,
        }
    }

    /// A folder (or file) and everything below it disappears (a drive pulled out, a folder deleted by another program). F-SDK-9966 test door.
    pub fn remove_tree(&self, user: &str, path: &str) {
        let below = format!("{path}/");
        lk(&self.nodes).retain(|(u, p), _| !(u == user && (p == path || p.starts_with(&below))));
    }

    pub fn put_dir(&self, user: &str, path: &str) {
        lk(&self.nodes).insert((user.into(), path.into()), Node::Dir);
    }
}

impl FakeFileTree {
    /// The person takes the home permission of an app back (Settings, Apps access in the real core).
    pub fn app_revoke(&self, user: &str, app: &str) {
        lk(&self.app_grants).remove(&(user.to_string(), app.to_string()));
    }

    fn app_folders(&self, user: &str, app: &str) -> Vec<String> {
        lk(&self.app_grants).get(&(user.to_string(), app.to_string())).cloned().unwrap_or_default()
    }

    /// Where `path` of the app goes: `Ok(Some(home path))`, or `Ok(None)` for the app's own folder; Err when it names a part of the home the app was not given.
    fn app_resolve(&self, user: &str, app: &str, path: &str) -> Result<Option<String>, String> {
        check_rel(path)?;
        let folders = self.app_folders(user, app);
        if iyakki_core_api::files::BUILT_IN_FILE_APPS.contains(&app) && folders.iter().any(String::is_empty) {
            return Ok(Some(path.to_string()));
        }
        let no = || format!("{app} keeps its files in its own folder and has no permission for your files. It can ask you to allow a folder of your files.");
        let rest = if path == "Home" { Some("") } else { path.strip_prefix("Home/") };
        match rest {
            Some(r) if folders.iter().any(|f| f.is_empty() || r == f || r.starts_with(&format!("{f}/"))) => Ok(Some(r.to_string())),
            Some(_) if folders.is_empty() => Err(no()),
            Some(_) => Err(format!("{app} may not use that part of your files; it was allowed only the folders you chose.")),
            None => Ok(None),
        }
    }
}

impl Files for FakeFileTree {
    fn app_data_usage(&self, user: &str) -> Result<Vec<iyakki_core_api::files::AppDataUsage>, String> {
        let mut v = lk(&self.app_data).get(user).map(|d| d.usage.clone()).unwrap_or_default();
        v.sort_by(|a, b| b.used.cmp(&a.used).then_with(|| a.app.cmp(&b.app)));
        Ok(v)
    }
    fn app_data_view(&self, user: &str, word: &str, max: usize) -> Result<(Vec<iyakki_core_api::files::AppDataRow>, usize), String> {
        iyakki_core_api::files::check_app_data_view(word, max)?;
        let all: Vec<_> = lk(&self.app_data).get(user).map(|d| d.rows.iter().filter(|(w, _)| w == word).map(|(_, r)| r.clone()).collect()).unwrap_or_default();
        let left = all.len().saturating_sub(max);
        Ok((all.into_iter().take(max).collect(), left))
    }
    fn app_list(&self, user: &str, app: &str, dir: &str) -> Result<Listing, String> {
        match self.app_resolve(user, app, dir)? {
            Some(h) => self.list(user, &h).map(|mut l| {
                l.dir = dir.to_string();
                l
            }),
            None if dir.is_empty() => {
                let mut entries = vec![FileEntry { name: "document".into(), is_dir: true, size: 0, modified: None }];
                if !self.app_folders(user, app).is_empty() {
                    entries.push(FileEntry { name: "Home".into(), is_dir: true, size: 0, modified: None });
                }
                Ok(Listing { dir: String::new(), entries, truncated: false })
            }
            None => Err("that is not there".into()),
        }
    }
    fn app_read_text(&self, user: &str, app: &str, path: &str, max: usize) -> Result<String, String> {
        match self.app_resolve(user, app, path)? {
            Some(h) => self.read_text(user, &h, max),
            None => Err("that file cannot be read".into()),
        }
    }
    fn app_change(&self, user: &str, app: &str, change: &FileChange) -> Result<iyakki_core_api::ChangeAsk, String> {
        let home = |p: &str| -> Result<String, String> { self.app_resolve(user, app, p)?.ok_or_else(|| "the fake keeps no own folder to change".to_string()) };
        let moved = match change.clone() {
            FileChange::MakeDir { dir, name } => FileChange::MakeDir { dir: home(&dir)?, name },
            FileChange::Rename { path, new_name } => FileChange::Rename { path: home(&path)?, new_name },
            FileChange::Trash { path } => FileChange::Trash { path: home(&path)? },
            FileChange::Save { path, text } => FileChange::Save { path: home(&path)?, text },
            FileChange::SaveBytes { .. } => return Err("an app saves text only".into()),
        };
        self.change(user, &moved)
    }
    fn app_decide(&self, user: &str, app: &str, call: &str, approve: bool) -> Result<String, String> {
        let waiting = lk(&self.app_asks).get(&(user.to_string(), call.to_string())).cloned();
        match waiting {
            Some((a, folder)) if a == app => {
                lk(&self.app_asks).remove(&(user.to_string(), call.to_string()));
                if !approve {
                    return Ok("Nothing was allowed.".into());
                }
                lk(&self.app_grants).entry((user.to_string(), app.to_string())).or_default().push(folder.clone());
                Ok(format!("{app} may now use {}.", if folder.is_empty() { "all your files".to_string() } else { format!("your folder {folder}") }))
            }
            Some(_) => Err("there is no such question waiting".into()),
            None => self.decide(user, call, approve),
        }
    }
    fn app_files_state(&self, user: &str, app: &str) -> Result<iyakki_core_api::files::AppFilesState, String> {
        Ok(iyakki_core_api::files::AppFilesState { folders: self.app_folders(user, app), built_in: iyakki_core_api::files::BUILT_IN_FILE_APPS.contains(&app) })
    }
    fn app_home_ask(&self, user: &str, app: &str, folder: &str) -> Result<iyakki_core_api::ChangeAsk, String> {
        check_rel(folder)?;
        let mut n = lk(&self.app_n);
        *n += 1;
        let call = format!("g{n}");
        lk(&self.app_asks).insert((user.to_string(), call.clone()), (app.to_string(), folder.to_string()));
        let what = if folder.is_empty() { "ALL your files".to_string() } else { format!("your files in the folder {folder}") };
        Ok(iyakki_core_api::ChangeAsk { call, summary: format!("{app} asks to see and change {what}. Every change still asks you first. You can take this back in Settings, Apps.") })
    }

    fn read_bytes(&self, user: &str, path: &str, max: usize) -> Result<Vec<u8>, String> {
        let names = check_rel(path)?;
        if names.is_empty() || names.iter().any(|n| is_hidden(n)) {
            return Err("that is not there".into());
        }
        let b = self.bytes_of(user, path).ok_or("that is not there")?;
        if b.len() > max.min(iyakki_core_api::files::MAX_UPLOAD) {
            return Err("that file is too big to hand over".into());
        }
        Ok(b)
    }
    fn list(&self, user: &str, dir: &str) -> Result<Listing, String> {
        let names = check_rel(dir)?;
        if names.iter().any(|n| is_hidden(n)) {
            return Err("that is not there".into());
        }
        let g = lk(&self.nodes);
        if !dir.is_empty() && !matches!(g.get(&(user.to_string(), dir.to_string())), Some(Node::Dir)) {
            return Err("that is not there".into());
        }
        let mut entries: Vec<FileEntry> = g
            .iter()
            .filter(|((u, p), _)| u == user && parent(p) == dir && !p.is_empty() && p != dir)
            .filter_map(|((_, p), n)| {
                let name = p.rsplit('/').next().unwrap_or(p).to_string();
                (!is_hidden(&name)).then(|| match n {
                    Node::Dir => FileEntry { name, is_dir: true, size: 0, modified: Some(1) },
                    Node::File(t) => FileEntry { name, is_dir: false, size: t.len() as u64, modified: Some(1) },
                    Node::Bytes(b) => FileEntry { name, is_dir: false, size: b.len() as u64, modified: Some(1) },
                })
            })
            .collect();
        sort_entries(&mut entries);
        let truncated = entries.len() > MAX_LIST;
        entries.truncate(MAX_LIST);
        Ok(Listing { dir: dir.into(), entries, truncated })
    }

    fn read_text(&self, user: &str, path: &str, max: usize) -> Result<String, String> {
        let names = check_rel(path)?;
        if names.is_empty() || names.iter().any(|n| is_hidden(n)) {
            return Err("that is not there".into());
        }
        match lk(&self.nodes).get(&(user.to_string(), path.to_string())) {
            Some(Node::File(t)) if t.len() > max.min(MAX_READ) => Err(format!("that file is over {} KB, which is as much as can be shown", max.min(MAX_READ) / 1024)),
            Some(Node::File(t)) => Ok(t.clone()),
            Some(Node::Bytes(_)) => Err("that file is not text".into()),
            Some(Node::Dir) => Err("that is a folder, not a file".into()),
            None => Err("that file cannot be read".into()),
        }
    }

    fn book(&self) -> Option<&ChangeBook> {
        Some(&self.book)
    }

    fn cloud_drive(&self, _user: &str, app: &str, req: &iyakki_core_api::clouddrive::DriveReq) -> Result<iyakki_core_api::clouddrive::DriveReply, String> {
        self.cloud.call(app, req)
    }

    fn object_store(&self, _user: &str, app: &str, req: &iyakki_core_api::objectdoor::ObjectReq) -> Result<iyakki_core_api::objectdoor::ObjectReply, String> {
        self.objects.call(app, req)
    }

    fn host_door(&self, user: &str, app: &str, req: &iyakki_core_api::hostdoor::DoorReq) -> Result<iyakki_core_api::hostdoor::DoorReply, String> {
        self.door.call(self, user, app, req)
    }

    fn net_share_ask(&self, user: &str, app: &str, req: &NetShareRequest) -> Result<NetShareAsk, String> {
        check_net_share(req)?;
        // the app must hold the folder itself: ALL the files, or a folder that holds this one
        let held = self.app_folders(user, app);
        if !held.iter().any(|g| g.is_empty() || req.folder == *g || req.folder.starts_with(&format!("{g}/"))) {
            return Err(format!("{app} has no permission for the folder {}: allow it in Settings, Apps", req.folder));
        }
        match lk(&self.nodes).get(&(user.to_string(), req.folder.clone())) {
            Some(Node::Dir) => {}
            _ => return Err(format!("{} is not a folder you can share", req.folder)),
        }
        let mut g = lk(&self.shares);
        if g.asked.iter().filter(|(u, _, _)| u == user).count() >= MAX_NET_SHARES_ASKED {
            return Err(format!("{MAX_NET_SHARES_ASKED} share cards are already waiting for your answer"));
        }
        g.n += 1;
        let call = format!("s{}", g.n);
        g.asked.push((user.to_string(), call.clone(), req.clone()));
        let who = if req.writable { "Everyone who logs in with your key can CHANGE the files in this folder." } else { "The share is read only: nobody can change files." };
        let how = match req.protocol.as_str() {
            "dlna" => "to the players on your local network (DLNA)",
            "ftps" => "over FTPS (encrypted FTP, your own password)",
            _ => "over SFTP",
        };
        Ok(NetShareAsk { call, card: format!("Share the folder \"{}\" {how} at iyakki-fake.local:{}? {who}", req.folder, 2200 + g.n) })
    }
    fn net_share_answer(&self, user: &str, call: &str, approve: bool) -> Result<Option<NetShareInfo>, String> {
        let mut g = lk(&self.shares);
        let i = g.asked.iter().position(|(u, c, _)| u == user && c == call).ok_or("there is no such question waiting")?;
        let (_, _, req) = g.asked.remove(i);
        if !approve {
            return Ok(None);
        }
        if g.running.iter().filter(|(u, _)| u == user).count() >= MAX_NET_SHARES_RUNNING {
            return Err(format!("at most {MAX_NET_SHARES_RUNNING} folders can be shared at once: stop one first"));
        }
        g.n += 1;
        let info = NetShareInfo { id: format!("n{}", g.n), protocol: req.protocol.clone(), folder: req.folder, address: format!("iyakki-fake.local:{}", 2200 + g.n), writable: req.writable, connected: Vec::new(), running: true, note: String::new(), password: String::new() };
        g.running.push((user.to_string(), info.clone()));
        Ok(Some(info))
    }
    fn net_share_list(&self, user: &str) -> Result<Vec<NetShareInfo>, String> {
        // a share ends once with its folder
        let gone: Vec<String> = {
            let nodes = lk(&self.nodes);
            lk(&self.shares).running.iter().filter(|(u, i)| u == user && !matches!(nodes.get(&(u.clone(), i.folder.clone())), Some(Node::Dir))).map(|(_, i)| i.id.clone()).collect()
        };
        let mut g = lk(&self.shares);
        for id in gone {
            if let Some(p) = g.running.iter().position(|(_, i)| i.id == id) {
                let (u, mut i) = g.running.remove(p);
                i.running = false;
                i.note = format!("The share of {} stopped because its folder is gone.", i.folder);
                g.ended.push((u, i));
            }
        }
        let mut out: Vec<NetShareInfo> = g.running.iter().filter(|(u, _)| u == user).map(|(_, i)| i.clone()).collect();
        let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut g.ended).into_iter().partition(|(u, _)| u == user);
        g.ended = rest;
        out.extend(mine.into_iter().map(|(_, i)| i));
        Ok(out)
    }
    fn net_share_stop(&self, user: &str, id: &str) -> Result<String, String> {
        let mut g = lk(&self.shares);
        let p = g.running.iter().position(|(u, i)| u == user && i.id == id).ok_or("that folder is not shared")?;
        let (_, i) = g.running.remove(p);
        Ok(format!("Stopped sharing {}.", i.folder))
    }

    fn pick_book(&self) -> Option<&PickBook> {
        Some(&self.picks)
    }

    fn apply(&self, user: &str, c: &FileChange) -> Result<String, String> {
        check_change(c)?;
        let mut g = lk(&self.nodes);
        let key = |p: &str| (user.to_string(), p.to_string());
        let hidden = |p: &str| p.split('/').any(is_hidden);
        let dir_ok = |g: &BTreeMap<(String, String), Node>, d: &str| d.is_empty() || matches!(g.get(&(user.to_string(), d.to_string())), Some(Node::Dir));
        match c {
            FileChange::MakeDir { dir, name } => {
                if hidden(dir) || !dir_ok(&g, dir) {
                    return Err("that is not a folder you can use".into());
                }
                let p = join(dir, name);
                if g.contains_key(&key(&p)) {
                    return Err(format!("`{name}` is already there"));
                }
                g.insert(key(&p), Node::Dir);
                Ok(format!("Made the folder `{name}`."))
            }
            FileChange::Rename { path, new_name } => {
                if hidden(path) || !g.contains_key(&key(path)) {
                    return Err("that is not there".into());
                }
                let to = join(&parent(path), new_name);
                if g.contains_key(&key(&to)) {
                    return Err(format!("`{new_name}` is already there"));
                }
                let prefix = format!("{path}/");
                let moved: Vec<(String, Node)> = g.iter().filter(|((u, p), _)| u == user && (p == path || p.starts_with(&prefix))).map(|((_, p), n)| (p.clone(), n.clone())).collect();
                for (p, n) in moved {
                    g.remove(&key(&p));
                    g.insert(key(&format!("{to}{}", &p[path.len()..])), n);
                }
                Ok(format!("Renamed to `{new_name}`."))
            }
            FileChange::Trash { path } => {
                if hidden(path) || !g.contains_key(&key(path)) {
                    return Err("that is not there".into());
                }
                let prefix = format!("{path}/");
                g.retain(|(u, p), _| !(u == user && (p == path || p.starts_with(&prefix))));
                lk(&self.trash).push((user.to_string(), path.clone()));
                Ok(format!("Moved `{}` to the trash.", path.rsplit('/').next().unwrap_or(path)))
            }
            FileChange::SaveBytes { path, bytes } => {
                let dir = parent(path);
                if hidden(path) || !dir_ok(&g, &dir) || matches!(g.get(&key(path)), Some(Node::Dir)) {
                    return Err("that is not a place a file can be saved".into());
                }
                g.insert(key(path), Node::Bytes(bytes.clone()));
                Ok(format!("Saved `{}`.", path.rsplit('/').next().unwrap_or(path)))
            }
            FileChange::Save { path, text } => {
                let dir = parent(path);
                if hidden(path) || !dir_ok(&g, &dir) || matches!(g.get(&key(path)), Some(Node::Dir)) {
                    return Err("that is not a place a file can be saved".into());
                }
                g.insert(key(path), Node::File(text.clone()));
                Ok(format!("Saved `{}`.", path.rsplit('/').next().unwrap_or(path)))
            }
        }
    }
}

#[cfg(test)]
mod bytes_tests {
    use super::*;

    #[test]
    fn a_clients_bytes_wait_for_the_answer_are_kept_whole_and_come_back_and_another_person_never_sees_them() {
        let t = FakeFileTree::default();
        t.put_dir("amy", "in");
        let ask = t.change("amy", &FileChange::SaveBytes { path: "in/p.bin".into(), bytes: vec![0, 255, 7] }).unwrap();
        assert!(t.read_bytes("amy", "in/p.bin", 10).is_err(), "nothing is saved before the answer");
        assert_eq!(t.decide("amy", &ask.call, true).unwrap(), "Saved `p.bin`.");
        assert_eq!(t.read_bytes("amy", "in/p.bin", 10).unwrap(), vec![0, 255, 7]);
        assert!(t.read_bytes("amy", "in/p.bin", 2).is_err() && t.read_bytes("bob", "in/p.bin", 10).is_err() && t.read_bytes("amy", "../x", 10).is_err());
        assert_eq!(t.list("amy", "in").unwrap().entries[0].size, 3);
        assert!(t.read_text("amy", "in/p.bin", 10).is_err(), "a file that is not text is not read as text");
        let no = t.change("amy", &FileChange::SaveBytes { path: "in/q.bin".into(), bytes: vec![1] }).unwrap();
        assert_eq!(t.decide("amy", &no.call, false).unwrap(), "Not changed: you said no.");
        assert!(t.change("amy", &FileChange::SaveBytes { path: "in/big".into(), bytes: vec![0; iyakki_core_api::files::MAX_UPLOAD + 1] }).is_err());
    }
}
