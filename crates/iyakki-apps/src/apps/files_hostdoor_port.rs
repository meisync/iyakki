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
}
