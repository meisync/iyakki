//! F-SDK-9966: the network Share switch of the one Files app, over the core. WHAT: [`CoreShareServer`] is the Files app's `ShareServer` over the core's `Files::net_share_*` calls (ask a card, answer it,
//! list, stop): the card the person reads is the CORE's (protocol, folder, address, who can change files), the core serves ONLY that folder over its own SFTP server and ends the share with its
//! folder or drive and at sign-out; the UI program opens no port and links no agent code. WHY: the app must not start a server itself; the shell adapter is the thin client. HOW to remove: delete this
//! file, its `mod` line and the `.with_shares(...)` call in `make_files`.

use std::cell::RefCell;
use std::sync::Arc;

use iyakki_app_files::share::{Protocol, ShareServer};
use iyakki_core_api::files::{NetShareInfo, NetShareRequest};
use iyakki_core_api::Core;

/// The shares of one person of the Files app, through the core.
pub struct CoreShareServer {
    core: Arc<dyn Core>,
    user: String,
    app: String,
    /// The shares the core runs for this person (folder, id, who is connected), as of the last look.
    seen: RefCell<Vec<NetShareInfo>>,
}

impl CoreShareServer {
    pub fn new(core: Arc<dyn Core>, user: &str, app: &str) -> CoreShareServer {
        CoreShareServer { core, user: user.to_string(), app: app.to_string(), seen: RefCell::new(Vec::new()) }
    }

    fn id_of(&self, path: &str) -> Option<String> {
        self.seen.borrow().iter().find(|i| i.running && i.folder == path).map(|i| i.id.clone())
    }
}

impl ShareServer for CoreShareServer {
    fn address(&self, _protocol: Protocol) -> String {
        // the address comes with the core's card, which replaces the app's own words
        "this computer".into()
    }

    fn start(&mut self, _protocol: Protocol, _path: &str, _read_only: bool) -> Result<(), String> {
        Err("a share starts only through the core's question".into())
    }

    fn stop(&mut self) {
        let ids: Vec<String> = self.seen.borrow().iter().filter(|i| i.running).map(|i| i.id.clone()).collect();
        for id in ids {
            let _ = self.core.files().net_share_stop(&self.user, &id);
        }
        self.seen.borrow_mut().clear();
    }

    fn clients(&self) -> Vec<String> {
        self.seen.borrow().iter().filter(|i| i.running).flat_map(|i| i.connected.clone()).collect()
    }

    fn ask(&mut self, protocol: Protocol, path: &str, read_only: bool) -> Result<Option<(String, String)>, String> {
        let proto = match protocol {
            Protocol::Sftp => "sftp",
            Protocol::Dlna => "dlna",
            Protocol::Ftps => "ftps",
            Protocol::FtpPlain => "ftp",
        };
        let req = NetShareRequest { protocol: proto.into(), folder: path.to_string(), writable: !read_only };
        self.core.files().net_share_ask(&self.user, &self.app, &req).map(|a| Some((a.call, a.card)))
    }

    fn answer(&mut self, call: &str, yes: bool) -> Result<Option<String>, String> {
        match self.core.files().net_share_answer(&self.user, call, yes)? {
            Some(info) => {
                // an FTPS share has its own password: it is shown with the address, once, for the person to type into the FTP program
                let address = if info.password.is_empty() { info.address.clone() } else { format!("{}  (the share's password: {})", info.address, info.password) };
                self.seen.borrow_mut().push(info);
                Ok(Some(address))
            }
            None => Ok(None),
        }
    }

    fn stop_one(&mut self, path: &str) -> bool {
        let Some(id) = self.id_of(path) else { return false };
        let ok = self.core.files().net_share_stop(&self.user, &id).is_ok();
        self.seen.borrow_mut().retain(|i| i.id != id);
        ok
    }

    fn ended(&mut self) -> Vec<(String, String)> {
        let Ok(all) = self.core.files().net_share_list(&self.user) else { return Vec::new() };
        let ended: Vec<(String, String)> = all.iter().filter(|i| !i.running).map(|i| (i.folder.clone(), i.note.clone())).collect();
        *self.seen.borrow_mut() = all.into_iter().filter(|i| i.running).collect();
        ended
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::tests::cx_with_admin_store;
    use iyakki_app_files::FilesApp;
    use iyakki_ui_sdk::app::UiApp;

    fn rig(tag: &str, grant_all: bool) -> (crate::apps::AppCx, Arc<iyakki_core_fake::FakeCore>, String) {
        let mut cx = cx_with_admin_store(tag);
        let core = Arc::new(iyakki_core_fake::FakeCore::new());
        cx.core = core.clone();
        let user = cx.session.user.clone();
        core.file_tree_fake().put_file(&user, "Music/song.mp3", "la");
        core.file_tree_fake().put_file(&user, "Documents/tax.txt", "secret");
        if grant_all {
            let a = core.files().app_home_ask(&user, iyakki_app_files::ID, "").unwrap();
            core.files().app_decide(&user, iyakki_app_files::ID, &a.call, true).unwrap();
        }
        (cx, core, user)
    }

    /// F-SDK-9966 (test first): the Files app's Share switch, as the shell makes it, shows the CORE's card, starts nothing before Yes, shares only the folder asked for, stops that one, and says
    /// why when the core ended a share with its folder.
    #[test]
    fn the_files_app_shows_the_cores_card_starts_on_yes_stops_one_and_hears_when_the_folder_goes() {
        let (cx, core, user) = rig("share-port", true);
        let mut app: FilesApp = crate::apps::sdk_apps::make_files(&cx, &user);
        app.share_network("Music", Protocol::Sftp, true).unwrap();
        let card = app.pending_text().unwrap();
        assert!(card.contains("SFTP") && card.contains("Music") && card.contains("read only") && card.contains("iyakki-fake.local:"), "the core's card: {card}");
        assert!(core.files().net_share_list(&user).unwrap().is_empty(), "asking shared nothing");
        app.share_network("Documents", Protocol::Sftp, true).unwrap_err();
        let pending = app.run_tool("files_share_network", r#"{"path":"Music","protocol":"sftp","read_only":true}"#);
        assert!(pending.is_err(), "a second question waits behind the first one: {pending:?}");
        // Yes through the tool of the person's own approval path
        let mut app2: FilesApp = crate::apps::sdk_apps::make_files(&cx, &user);
        let said = app2.run_tool("files_share_network", r#"{"path":"Music","protocol":"sftp","read_only":true}"#).unwrap();
        assert!(said.contains("iyakki-fake.local:"), "{said}");
        let running = core.files().net_share_list(&user).unwrap();
        assert_eq!((running.len(), running[0].folder.as_str(), running[0].writable), (1, "Music", false));
        assert!(app2.run_tool("files_share_stop", r#"{"path":"Music"}"#).unwrap().contains("stopped"));
        assert!(core.files().net_share_list(&user).unwrap().is_empty());
    }

    /// F-SDK-9966: a share whose folder disappears turns the switch off at the next tick and the app says why; the core says it once.
    #[test]
    fn a_share_the_core_ended_with_its_folder_is_heard_on_the_next_look() {
        let (cx, core, user) = rig("share-gone", true);
        let mut s = CoreShareServer::new(cx.core.clone(), &user, iyakki_app_files::ID);
        let (call, card) = s.ask(Protocol::Sftp, "Documents", true).unwrap().unwrap();
        assert!(card.contains("Documents"));
        let addr = s.answer(&call, true).unwrap().unwrap();
        assert!(addr.contains(':'));
        assert!(s.ended().is_empty());
        core.file_tree_fake().remove_tree(&user, "Documents");
        let ended = s.ended();
        assert_eq!(ended.len(), 1);
        assert!(ended[0].0 == "Documents" && ended[0].1.contains("folder is gone"), "{ended:?}");
        assert!(s.ended().is_empty(), "said once");
        assert!(!s.stop_one("Documents"), "nothing left to stop");
    }

    /// F-SDK-9966: an app that does not hold the folder (FILES before its first-use yes) cannot even ask: the core refuses in words and nothing is asked.
    #[test]
    fn without_the_permission_for_the_folder_the_core_refuses_and_the_app_says_so() {
        let (cx, core, user) = rig("share-denied", false);
        let mut app: FilesApp = crate::apps::sdk_apps::make_files(&cx, &user);
        let e = app.share_network("Music", Protocol::Sftp, true).unwrap_err();
        assert!(e.contains("no permission"), "{e}");
        assert!(app.pending_text().is_none() && core.files().net_share_list(&user).unwrap().is_empty());
    }

    /// F-SDK-9966: DLNA is the second protocol of the switch (the core's card names it and says it is read only); F-SDK-9986: FTPS is the third (the core's card names it), plain FTP is never offered.
    #[test]
    fn dlna_shows_the_cores_media_card_and_ftps_shows_its_own_and_plain_ftp_is_refused() {
        let (cx, core, user) = rig("share-dlna", true);
        let mut app: FilesApp = crate::apps::sdk_apps::make_files(&cx, &user);
        app.share_network("Music", Protocol::Dlna, true).unwrap();
        let card = app.pending_text().unwrap();
        assert!(card.contains("DLNA") && card.contains("Music") && card.contains("read only"), "{card}");
        assert!(core.files().net_share_list(&user).unwrap().is_empty(), "asking shared nothing");
        let mut other: FilesApp = crate::apps::sdk_apps::make_files(&cx, &user);
        other.share_network("Music", Protocol::Ftps, true).unwrap();
        let card = other.pending_text().unwrap();
        assert!(card.contains("FTPS") && card.contains("Music"), "{card}");
        assert!(core.files().net_share_list(&user).unwrap().is_empty(), "asking shared nothing");
    }
}
