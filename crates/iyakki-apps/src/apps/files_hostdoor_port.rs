//! F-SDK-9900: "This computer" as a place of the one Files app, over the core's host door. WHAT: [`CoreHostDoor`] is a `HostDoorPort`, a THIN CLIENT of the core's one call
//! `Files::host_door`: the offer card, the listing, the reads, the copy card, the queue and its Pause, Resume, Cancel and Run now are requests to the core, which holds the folder's grant,
//! the rules and the audit. This file holds no path of the window's computer and no byte of a file besides the one a request carries. WHY: the UI program must not link the agent, and the
//! Files app depends on the SDK only. HOW to remove: delete this file, its `mod` line and the `.with_host_door(...)` line in `make_files`.

use std::sync::Arc;

use iyakki_core_api::hostdoor::{b64_decode, Direction, DoorJob, DoorReply, DoorReq, Exists, JobState};
use iyakki_core_api::Core;
use iyakki_ui_sdk::files::{DirListing, EntryInfo};
use iyakki_ui_sdk::hostdoor::{DoorAction, DoorExists, DoorJobState, DoorJobView, DoorState, HostDoorPort};

pub struct CoreHostDoor {
    core: Arc<dyn Core>,
    user: String,
}

const ODD: &str = "The core answered in a way this version does not know.";

impl CoreHostDoor {
    /// The port for this person, only when the core serves the door AND a folder of the window's computer is offered now (otherwise the strip shows nothing extra).
    pub fn probe(core: Arc<dyn Core>, user: &str) -> Option<CoreHostDoor> {
        let d = CoreHostDoor { core, user: user.to_string() };
        d.state().ok().filter(|s| s.offered)?;
        Some(d)
    }

    fn call(&self, req: DoorReq) -> Result<DoorReply, String> {
        self.core.files().host_door(&self.user, iyakki_app_files::ID, &req)
    }

    fn words(&self, req: DoorReq) -> Result<String, String> {
        match self.call(req)? {
            DoorReply::Done { words } | DoorReply::Card { words, .. } => Ok(words),
            _ => Err(ODD.into()),
        }
    }
}

fn view(j: DoorJob) -> DoorJobView {
    DoorJobView {
        id: j.id,
        state: match j.state {
            JobState::Queued => DoorJobState::Queued,
            JobState::Running => DoorJobState::Running,
            JobState::Paused => DoorJobState::Paused,
            JobState::Cancelled => DoorJobState::Cancelled,
            JobState::Done => DoorJobState::Done,
            JobState::Failed => DoorJobState::Failed,
        },
        inbound: j.direction == Direction::In,
        files: j.files,
        bytes: j.bytes,
        done_files: j.done_files,
        done_bytes: j.done_bytes,
        words: j.words,
    }
}

impl HostDoorPort for CoreHostDoor {
    fn state(&self) -> Result<DoorState, String> {
        match self.call(DoorReq::Status)? {
            DoorReply::Status(s) => {
                // the words of the card are the core's: asked again by the offer answer's own call id, so only the call is kept here
                let card_words = if s.waiting_card.is_some() { format!("{} offers its folder \"{}\". If you say yes, IYAKKI can list and read only that folder (never anything outside it, and never keys or the .ssh folder), and every copy asks again before it starts. You can let it go at any time.", s.computer, s.folder) } else { String::new() };
                Ok(DoorState { offered: s.offered, active: s.active, computer: s.computer, folder: s.folder, card_call: s.waiting_card, card_words, note: s.note })
            }
            _ => Err(ODD.into()),
        }
    }
    fn answer_offer(&self, call: &str, yes: bool) -> Result<String, String> {
        self.words(DoorReq::OfferAnswer { call: call.into(), approve: yes })
    }
    fn revoke(&self) -> Result<String, String> {
        self.words(DoorReq::Revoke)
    }
    fn list(&self, dir: &str) -> Result<DirListing, String> {
        match self.call(DoorReq::List { dir: dir.into() })? {
            DoorReply::Listing { dir, entries, .. } => Ok(DirListing { dir, entries: entries.into_iter().map(|e| EntryInfo { name: e.name, is_dir: e.is_dir, size: e.size }).collect(), truncated: false }),
            _ => Err(ODD.into()),
        }
    }
    fn read(&self, path: &str) -> Result<Vec<u8>, String> {
        match self.call(DoorReq::Read { path: path.into(), max: iyakki_core_api::hostdoor::MAX_DOOR_FILE })? {
            DoorReply::Data { b64 } => b64_decode(&b64).ok_or_else(|| ODD.to_string()),
            _ => Err(ODD.into()),
        }
    }
    fn copy_ask(&self, inbound: bool, paths: &[String], dest: &str, exists: DoorExists) -> Result<(String, String), String> {
        let exists = match exists {
            DoorExists::Fail => Exists::Fail,
            DoorExists::KeepBoth => Exists::KeepBoth,
            DoorExists::Replace => Exists::Replace,
        };
        match self.call(DoorReq::CopyAsk { direction: if inbound { Direction::In } else { Direction::Out }, paths: paths.to_vec(), dest: dest.into(), exists })? {
            DoorReply::Card { call, words } => Ok((call, words)),
            _ => Err(ODD.into()),
        }
    }
    fn copy_answer(&self, call: &str, yes: bool) -> Result<String, String> {
        self.words(DoorReq::CopyAnswer { call: call.into(), approve: yes })
    }
    fn jobs(&self) -> Result<Vec<DoorJobView>, String> {
        match self.call(DoorReq::Queue)? {
            DoorReply::Queue { jobs } => Ok(jobs.into_iter().map(view).collect()),
            _ => Err(ODD.into()),
        }
    }
    fn step(&self) -> Result<Vec<DoorJobView>, String> {
        match self.call(DoorReq::Step)? {
            DoorReply::Queue { jobs } => Ok(jobs.into_iter().map(view).collect()),
            _ => Err(ODD.into()),
        }
    }
    fn control(&self, job: u64, action: DoorAction) -> Result<String, String> {
        self.words(match action {
            DoorAction::Pause => DoorReq::Pause { job },
            DoorAction::Resume => DoorReq::Resume { job },
            DoorAction::Cancel => DoorReq::Cancel { job },
            DoorAction::RunNow => DoorReq::RunNow { job },
        })
    }
}

/// F-SDK-9950e: the Files app's `LocalSink` over the core's host door: a big download lands in the folder the window's computer offered, in pieces of at most 4 MB, as `name.part` until the last
/// piece, then `Finish` gives it its name (never over a file that is there). The yes of the person reaches the core as the answer to the core's own card (`allow`); this holds no path and no byte.
pub struct CoreLocalSink {
    host: CoreHostDoor,
    label: String,
    totals: std::collections::HashMap<String, u64>,
}

impl CoreLocalSink {
    /// The sink for this person, only while a folder is offered AND accepted.
    pub fn probe(core: Arc<dyn Core>, user: &str) -> Option<CoreLocalSink> {
        let host = CoreHostDoor { core, user: user.to_string() };
        let st = host.state().ok().filter(|s| s.offered && s.active)?;
        Some(CoreLocalSink { host, label: format!("the folder \"{}\" of {}", st.folder, st.computer), totals: Default::default() })
    }
}

impl iyakki_app_files::download::LocalSink for CoreLocalSink {
    fn label(&self) -> String {
        self.label.clone()
    }
    fn held(&mut self, name: &str) -> Result<u64, String> {
        let part = format!("{name}{}", iyakki_core_api::hostdoor::PART_END);
        Ok(self.host.list("")?.entries.into_iter().find(|e| e.name == part).map_or(0, |e| e.size))
    }
    fn allow(&mut self, name: &str, size: u64) -> Result<(), String> {
        let held = self.held(name)?;
        match self.host.call(DoorReq::Append { path: name.into(), offset: held, total: size, b64: String::new() })? {
            DoorReply::Card { call, .. } => {
                self.host.words(DoorReq::AppendAnswer { call, approve: true })?;
            }
            DoorReply::Done { .. } => {}
            _ => return Err(ODD.into()),
        }
        self.totals.insert(name.to_string(), size);
        Ok(())
    }
    fn append(&mut self, name: &str, offset: u64, bytes: &[u8]) -> Result<(), String> {
        let total = *self.totals.get(name).ok_or("This file was not allowed yet: start the download again.")?;
        self.host.words(DoorReq::Append { path: name.into(), offset, total, b64: iyakki_core_api::hostdoor::b64_encode(bytes) }).map(|_| ())
    }
    fn finish(&mut self, name: &str) -> Result<String, String> {
        self.totals.remove(name);
        self.host.words(DoorReq::Finish { path: name.into() })
    }
    fn discard(&mut self, name: &str) {
        self.totals.remove(name);
        let _ = self.host.words(DoorReq::Discard { path: name.into() });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::tests::cx_with_admin_store;
    use iyakki_app_files::FilesApp;
    use iyakki_core_api::hostdoor::{DoorConnector, DoorEntry};
    use iyakki_core_api::Files as _;
    use iyakki_ui_sdk::app::UiApp;

    struct OneFile;
    impl DoorConnector for OneFile {
        fn list(&self, _dir: &str) -> Result<Vec<DoorEntry>, String> {
            Ok(vec![DoorEntry { name: "a.txt".into(), is_dir: false, size: 2 }])
        }
        fn read(&self, _path: &str, _max: usize) -> Result<Vec<u8>, String> {
            Ok(b"hi".to_vec())
        }
        fn exists(&self, _path: &str) -> Result<bool, String> {
            Ok(false)
        }
        fn write(&self, _path: &str, _bytes: &[u8], _replace: bool) -> Result<(), String> {
            Ok(())
        }
        fn mkdir(&self, _path: &str) -> Result<(), String> {
            Ok(())
        }
    }

    fn rig(tag: &str) -> (crate::apps::AppCx, Arc<iyakki_core_fake::FakeCore>, String) {
        let mut cx = cx_with_admin_store(tag);
        let core = Arc::new(iyakki_core_fake::FakeCore::new());
        cx.core = core.clone();
        let user = cx.session.user.clone();
        (cx, core, user)
    }

    /// F-SDK-9900 (test first): no offered folder, no place; an offer that waits shows the core's card and Allow opens it; a copy asks, queues and runs through the core's queue.
    #[test]
    fn this_computer_appears_only_while_a_folder_is_offered_and_a_copy_goes_through_the_cores_queue() {
        let (cx, core, user) = rig("hd-place");
        let door = &core.file_tree_fake().door;
        assert!(CoreHostDoor::probe(cx.core.clone(), &user).is_none(), "nothing offered, nothing to show");
        assert_eq!(crate::apps::sdk_apps::make_files(&cx, &user).place_names(), ["My files"]);
        door.offer(&user, "Ann's laptop", "Photos", "one-time-handle-00000009", Arc::new(OneFile)).unwrap();
        let mut app: FilesApp = crate::apps::sdk_apps::make_files(&cx, &user);
        assert_eq!(app.place_names(), ["My files", "This computer"]);
        let p = CoreHostDoor::probe(cx.core.clone(), &user).unwrap();
        let st = p.state().unwrap();
        assert!(st.offered && !st.active && st.card_call.is_some() && st.card_words.contains("Ann's laptop"));
        assert!(p.list("").is_err(), "nothing is listed before the yes");
        p.answer_offer(&st.card_call.unwrap(), true).unwrap();
        assert_eq!(p.list("").unwrap().entries[0].name, "a.txt");
        assert_eq!(p.read("a.txt").unwrap(), b"hi");
        let (call, card) = p.copy_ask(true, &["a.txt".to_string()], "Uploads", DoorExists::Fail).unwrap();
        assert!(card.contains("Nothing starts before you say yes"), "{card}");
        assert!(p.jobs().unwrap().is_empty());
        p.copy_answer(&call, true).unwrap();
        for _ in 0..4 {
            p.step().unwrap();
        }
        let j = p.jobs().unwrap();
        assert_eq!((j[0].state, j[0].done_files), (DoorJobState::Done, 1), "{j:?}");
        assert!(core.file_tree_fake().list(&user, "Uploads").unwrap().entries.iter().any(|e| e.name == "a.txt"));
        // the tools go the same way
        assert!(app.run_tool("hostdoor_offer_status", "{}").unwrap().contains("open"));
    }

    /// F-SDK-9977 (test first): Files opened BEFORE the connector offers a folder gets "This computer" a few beats after the offer, without reopening.
    #[test]
    fn a_folder_offered_after_files_was_opened_joins_the_strip_on_the_beats() {
        use iyakki_ui_sdk::desktop::{Arrangement, MemDock, MemWallpaper};
        let (cx, core, user) = rig("hd-late");
        let door = &core.file_tree_fake().door;
        let app: FilesApp = crate::apps::sdk_apps::make_files(&cx, &user);
        let mut h = iyakki_ui_sdk::host::Host::new(app, iyakki_ui_sdk::look::Look::default(), Arrangement::single(800, 480), Box::new(MemDock::knowing(&[iyakki_app_files::ID])), Box::new(MemWallpaper::default()));
        assert_eq!(h.app.place_names(), ["My files"]);
        door.offer(&user, "Ann's laptop", "Photos", "one-time-handle-00000019", Arc::new(OneFile)).unwrap();
        for _ in 0..12 {
            h.event(&iyakki_ui_sdk::event::UiEvent::Tick);
        }
        assert_eq!(h.app.place_names(), ["My files", "This computer"]);
    }

    /// A folder of the window's computer that can save in pieces.
    #[derive(Default)]
    struct SaveFolder {
        files: std::sync::Mutex<std::collections::BTreeMap<String, Vec<u8>>>,
    }
    impl DoorConnector for SaveFolder {
        fn list(&self, _dir: &str) -> Result<Vec<DoorEntry>, String> {
            Ok(self.files.lock().unwrap().iter().map(|(n, b)| DoorEntry { name: n.clone(), is_dir: false, size: b.len() as u64 }).collect())
        }
        fn read(&self, _path: &str, _max: usize) -> Result<Vec<u8>, String> {
            Err("no".into())
        }
        fn exists(&self, path: &str) -> Result<bool, String> {
            Ok(self.files.lock().unwrap().contains_key(path))
        }
        fn write(&self, _p: &str, _b: &[u8], _r: bool) -> Result<(), String> {
            Ok(())
        }
        fn mkdir(&self, _path: &str) -> Result<(), String> {
            Ok(())
        }
        fn append(&self, path: &str, _offset: u64, bytes: &[u8]) -> Result<(), String> {
            self.files.lock().unwrap().entry(path.to_string()).or_default().extend_from_slice(bytes);
            Ok(())
        }
        fn rename_new(&self, from: &str, to: &str) -> Result<(), String> {
            let mut f = self.files.lock().unwrap();
            let b = f.remove(from).ok_or("no such file")?;
            f.insert(to.to_string(), b);
            Ok(())
        }
        fn remove(&self, path: &str) -> Result<(), String> {
            self.files.lock().unwrap().remove(path);
            Ok(())
        }
    }

    /// F-SDK-9950e (test first): the Files app's sink over the core's door: no sink while nothing is offered or the yes is missing; the yes goes to the core as its card's answer; pieces, finish and discard reach the folder.
    #[test]
    fn the_downloads_sink_saves_in_pieces_through_the_cores_door_and_exists_only_while_a_folder_is_open() {
        use iyakki_app_files::download::LocalSink;
        let (cx, core, user) = rig("hd-sink");
        let door = &core.file_tree_fake().door;
        assert!(CoreLocalSink::probe(cx.core.clone(), &user).is_none(), "no folder offered, no sink");
        let folder = Arc::new(SaveFolder::default());
        let DoorReply::Card { call, .. } = door.offer(&user, "Ann's laptop", "Photos", "one-time-handle-00000010", folder.clone()).unwrap() else { panic!() };
        assert!(CoreLocalSink::probe(cx.core.clone(), &user).is_none(), "an offer that waits for the yes is no sink");
        CoreHostDoor::probe(cx.core.clone(), &user).unwrap().answer_offer(&call, true).unwrap();
        let mut s = CoreLocalSink::probe(cx.core.clone(), &user).unwrap();
        assert!(s.label().contains("Photos") && s.label().contains("Ann's laptop"), "{}", s.label());
        assert_eq!(s.held("big.bin").unwrap(), 0);
        assert!(s.append("big.bin", 0, b"abc").is_err(), "no piece before the yes reached the core");
        assert!(folder.files.lock().unwrap().is_empty());
        s.allow("big.bin", 6).unwrap();
        s.append("big.bin", 0, b"abc").unwrap();
        assert_eq!(s.held("big.bin").unwrap(), 3);
        // a new sink (the window was closed) asks the core again and goes on from what the part holds
        let mut s2 = CoreLocalSink::probe(cx.core.clone(), &user).unwrap();
        s2.allow("big.bin", 6).unwrap();
        s2.append("big.bin", 3, b"def").unwrap();
        let w = s2.finish("big.bin").unwrap();
        assert!(w.contains("big.bin"), "{w}");
        assert_eq!(folder.files.lock().unwrap().get("big.bin").unwrap(), b"abcdef");
        // a download that did not arrive intact is thrown away
        s2.allow("bad.bin", 4).unwrap();
        s2.append("bad.bin", 0, b"zz").unwrap();
        s2.discard("bad.bin");
        assert!(!folder.files.lock().unwrap().contains_key("bad.bin.part"));
        // the door let go: the sink says so in words
        CoreHostDoor::probe(cx.core.clone(), &user).unwrap().revoke().unwrap();
        assert!(s2.allow("x.bin", 1).unwrap_err().contains("No folder"));
        // and the Files app shows Download only while a folder is open
        assert!(CoreLocalSink::probe(cx.core.clone(), &user).is_none());
    }
}
