//! F-SDK-9910: Google Drive as a place of the one Files app, over the core. WHAT: [`CoreGoogleDrive`] is a `PlaceConnector` that is a THIN CLIENT of the core's cloud drive door
//! (`Files::cloud_drive`): every list, read, write, trash, share and upload is one request to the core, which owns the network, the OAuth steps and the tokens (the vault only). This file
//! holds no token, no client secret, no address of Google and no network; it turns the core's sentences into the places contract and keeps the sign-in address for the one moment the app
//! asks for it (the app shows the core's open-address card and opens the page only after Yes). The state of the place is read from the core at most every two seconds. WHY: the UI
//! program must not link the agent, and a vendor drive is one more `PlaceConnector`. HOW to remove: delete this file, its `mod` line and the `.with_open_address(...)` and connector lines
//! in `make_files`.

use std::cell::RefCell;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iyakki_core_api::clouddrive::{b64_decode, b64_encode, DriveReply, DriveReq, DriveStatus, GOOGLE, GOOGLE_SA, GOOGLE_SA_PREFIX, MAX_DRIVE_BYTES};
use iyakki_core_api::Core;
use iyakki_ui_sdk::files::{DirListing, EntryInfo};
use iyakki_ui_sdk::places::{Place, PlaceConnector, PlaceError, PlaceKind, PlaceState, RangeOpen};

/// The id of the place in the strip and in the chat tools.
pub const PLACE_ID: &str = "google-drive";
/// A file up to this size goes in one request; a bigger one goes in chunks (the core resumes after a cut).
const ONE_SHOT: usize = 4 << 20;
const CHUNK: usize = 1 << 20;
const FRESH: Duration = Duration::from_secs(2);

pub struct CoreGoogleDrive {
    core: Arc<dyn Core>,
    user: String,
    cache: RefCell<Option<(Instant, Result<DriveStatus, String>)>>,
    /// The address of the sign-in page, kept from `grant` until the app takes it.
    address: Option<String>,
    /// A sign-in was started here and has not ended.
    signing: bool,
    /// The provider name of the door: `google`, or `google-sa:<label>` for one service account (F-SDK-9910b).
    provider: String,
    /// A service account place: its label and email.
    sa: Option<(String, String)>,
    /// F-SDK-9978a: the sentence of the last listing of the top that found nothing shared (what to do), while it still holds.
    empty_note: Option<String>,
}

/// The core's sentence as the places contract has it.
fn to_err(e: String) -> PlaceError {
    if e == PlaceError::NotFound.sentence() {
        PlaceError::NotFound
    } else if e == PlaceError::Exists.sentence() {
        PlaceError::Exists
    } else if let Some(n) = e.strip_prefix("The upload continues from byte ").and_then(|r| r.trim_end_matches('.').parse::<u64>().ok()) {
        PlaceError::WrongOffset(n)
    } else if let Some(n) = e.strip_prefix("The read continues from byte ").and_then(|r| r.trim_end_matches('.').parse::<u64>().ok()) {
        PlaceError::WrongOffset(n)
    } else if e == iyakki_core_api::clouddrive::NO_CLOUD_DRIVE {
        PlaceError::Unavailable
    } else {
        PlaceError::Refused(e)
    }
}

impl CoreGoogleDrive {
    /// The place for this person, when the core serves cloud drives and the drive is set up, switched on or connected; otherwise nothing is added to the strip.
    pub fn probe(core: Arc<dyn Core>, user: &str) -> Option<CoreGoogleDrive> {
        let d = CoreGoogleDrive { core, user: user.to_string(), cache: RefCell::new(None), address: None, signing: false, provider: GOOGLE.into(), sa: None, empty_note: None };
        let s = d.status().ok()?;
        (s.configured || s.enabled || s.connected).then_some(d)
    }

    /// F-SDK-9910b: ONE place per service account (a key stored under `cloud/google-drive/service-account/<label>` in the vault), named with its label and its email; a switched-off account is a place that is not ready and asks for Allow (that is how the person or the assistant switches it on again, and `files_place_switch` with `place` off switches it off). Chosen over
    /// "one place with the accounts as folders" because each account has its own read-only or full access, its own token and its own switch, and a place is where the app keeps those apart.
    pub fn probe_accounts(core: Arc<dyn Core>, user: &str) -> Vec<CoreGoogleDrive> {
        let Ok(DriveReply::Accounts { accounts }) = core.files().cloud_drive(user, iyakki_app_files::ID, &DriveReq::Accounts { provider: GOOGLE_SA.into() }) else { return Vec::new() };
        accounts
            .into_iter()
            .map(|a| CoreGoogleDrive { core: core.clone(), user: user.to_string(), cache: RefCell::new(None), address: None, signing: false, provider: format!("{GOOGLE_SA_PREFIX}{}", a.label), sa: Some((a.label, a.email)), empty_note: None })
            .collect()
    }

    fn call(&self, req: DriveReq) -> Result<DriveReply, String> {
        self.cache.borrow_mut().take();
        self.core.files().cloud_drive(&self.user, iyakki_app_files::ID, &req)
    }

    /// Tests: what a wait of [`FRESH`] does, without the wait: the kept status is out of date, the next question goes to the core.
    #[cfg(test)]
    fn status_ages_out(&self) {
        self.cache.borrow_mut().take();
    }

    fn status(&self) -> Result<DriveStatus, String> {
        if let Some((at, s)) = self.cache.borrow().as_ref() {
            if at.elapsed() < FRESH {
                return s.clone();
            }
        }
        let r = match self.core.files().cloud_drive(&self.user, iyakki_app_files::ID, &DriveReq::Status { provider: self.provider.clone() }) {
            Ok(DriveReply::Status(s)) => Ok(s),
            Ok(_) => Err("Google Drive answered in a way this version does not know.".to_string()),
            Err(e) => Err(e),
        };
        *self.cache.borrow_mut() = Some((Instant::now(), r.clone()));
        r
    }

    fn done(&self, r: Result<DriveReply, String>) -> Result<String, PlaceError> {
        match r.map_err(to_err)? {
            DriveReply::Done { words } => Ok(words),
            _ => Err(PlaceError::Refused("Google Drive answered in a way this version does not know.".into())),
        }
    }
}

impl PlaceConnector for CoreGoogleDrive {
    fn place(&self) -> Place {
        let state = match self.status() {
            Err(e) => PlaceState::Offline(e),
            Ok(s) if s.connected => PlaceState::Ready,
            Ok(s) if !s.configured => PlaceState::Offline(s.note),
            Ok(s) if s.waiting => PlaceState::Offline("waiting for you to finish signing in on Google's page".into()),
            Ok(_) => PlaceState::NeedsConsent(self.consent_card()),
        };
        match &self.sa {
            Some((label, email)) => Place { id: format!("google-sa-{label}"), kind: PlaceKind::Drive, name: format!("Google Drive: {label} ({email})"), state },
            None => Place { id: PLACE_ID.into(), kind: PlaceKind::Drive, name: "Google Drive".into(), state },
        }
    }

    fn consent_card(&self) -> String {
        if let Some((label, email)) = &self.sa {
            return format!("Files may list and read what is shared with the Google service account {label} ({email}) and nothing else. It is read only until you turn full access on for it (then it can add, rename and trash in folders shared as Editor). Its key stays in your vault; no page opens and nothing is shared except what you shared with that address in Google Drive.");
        }
        let access = if self.status().ok().is_some_and(|s| s.scope_words.contains("read-only")) { "only read" } else { "list, read, write, copy and move to the trash" };
        format!("Files may {access} files in your Google Drive and nothing else on your Google account. A link anyone can open is made only if you switch share links on and say yes each time. Google's own page opens in the Browser for you to sign in: IYAKKI never sees your Google password and keeps the sign-in only in your vault. Remove this drive deletes it and takes the access back at Google.")
    }

    fn grant(&mut self) -> Result<(), PlaceError> {
        let s = self.status().map_err(to_err)?;
        if !s.configured {
            return Err(PlaceError::Refused(s.note));
        }
        self.call(DriveReq::Switch { provider: self.provider.clone(), which: "place".into(), on: true }).map_err(to_err)?;
        if self.sa.is_some() {
            // no page to open: the core checks the key and gets a token now, so a wrong key or clock is said at once
            return match self.call(DriveReq::ConnectBegin { provider: self.provider.clone() }).map_err(to_err)? {
                DriveReply::Done { .. } => Ok(()),
                _ => Err(PlaceError::Refused("Google Drive answered in a way this version does not know.".into())),
            };
        }
        match self.call(DriveReq::ConnectBegin { provider: self.provider.clone() }).map_err(to_err)? {
            DriveReply::Connect { address, .. } => {
                self.address = Some(address);
                self.signing = true;
                Ok(())
            }
            _ => Err(PlaceError::Refused("Google Drive answered in a way this version does not know.".into())),
        }
    }

    fn sign_out(&mut self) {
        let _ = self.remove();
    }

    fn list(&mut self, dir: &str) -> Result<DirListing, PlaceError> {
        self.empty_note = None;
        // F-SDK-9978a: a service account that nothing is shared with is not a refusal: the top is an empty list that says what to do
        let r = self.call(DriveReq::List { provider: self.provider.clone(), dir: dir.into() });
        if let (Err(e), Some((_, email)), true) = (&r, &self.sa, dir.is_empty()) {
            if e.starts_with("Nothing is shared with this service account") {
                self.empty_note = Some(format!("Nothing is shared with this account yet. Share a folder with {email}: in Google Drive open a folder, press Share and add that address as Viewer (or as Editor if full access is on), or add it as a member of a shared drive. Then open this place again."));
                return Ok(DirListing { dir: String::new(), entries: Vec::new(), truncated: false });
            }
        }
        match r.map_err(to_err)? {
            DriveReply::Listing { dir, entries, truncated } => Ok(DirListing { dir, entries: entries.into_iter().map(|e| EntryInfo { name: e.name, is_dir: e.is_dir, size: e.size }).collect(), truncated }),
            _ => Err(PlaceError::Refused("Google Drive answered in a way this version does not know.".into())),
        }
    }

    fn read(&mut self, path: &str) -> Result<Vec<u8>, PlaceError> {
        match self.call(DriveReq::Read { provider: self.provider.clone(), path: path.into(), max: MAX_DRIVE_BYTES }).map_err(to_err)? {
            DriveReply::Data { b64, .. } => b64_decode(&b64).ok_or_else(|| PlaceError::Refused("The core sent bytes that are not valid base64.".into())),
            _ => Err(PlaceError::Refused("Google Drive answered in a way this version does not know.".into())),
        }
    }

    fn write(&mut self, path: &str, bytes: &[u8], replace: bool) -> Result<(), PlaceError> {
        if bytes.len() <= ONE_SHOT {
            return self.done(self.call(DriveReq::Write { provider: self.provider.clone(), path: path.into(), b64: b64_encode(bytes), replace })).map(|_| ());
        }
        let s = self.upload_begin(path, bytes.len() as u64, replace)?;
        let mut off = 0u64;
        for piece in bytes.chunks(CHUNK) {
            off = self.upload_chunk(&s, off, piece)?;
        }
        self.upload_finish(&s)
    }

    fn make_dir(&mut self, path: &str) -> Result<(), PlaceError> {
        self.done(self.call(DriveReq::MakeDir { provider: self.provider.clone(), path: path.into() })).map(|_| ())
    }

    fn delete(&mut self, path: &str) -> Result<(), PlaceError> {
        self.delete_words(path).map(|_| ())
    }

    fn delete_words(&mut self, path: &str) -> Result<String, PlaceError> {
        self.done(self.call(DriveReq::Delete { provider: self.provider.clone(), path: path.into() }))
    }

    fn share_link(&mut self, _path: &str) -> Result<String, PlaceError> {
        // a link is made only after the drive's own card (see share_ask), never from this call
        Err(PlaceError::Refused("A Google Drive link is made only after its own question: use Share.".into()))
    }

    fn upload_begin(&mut self, path: &str, total: u64, replace: bool) -> Result<String, PlaceError> {
        match self.call(DriveReq::UploadBegin { provider: self.provider.clone(), path: path.into(), total, replace }).map_err(to_err)? {
            DriveReply::Session { id } => Ok(id),
            _ => Err(PlaceError::Refused("Google Drive answered in a way this version does not know.".into())),
        }
    }

    fn upload_chunk(&mut self, session: &str, offset: u64, bytes: &[u8]) -> Result<u64, PlaceError> {
        match self.call(DriveReq::UploadChunk { provider: self.provider.clone(), session: session.into(), offset, b64: b64_encode(bytes) }).map_err(to_err)? {
            DriveReply::Next { offset } => Ok(offset),
            _ => Err(PlaceError::Refused("Google Drive answered in a way this version does not know.".into())),
        }
    }

    fn upload_next(&mut self, session: &str) -> Result<u64, PlaceError> {
        match self.call(DriveReq::UploadNext { provider: self.provider.clone(), session: session.into() }).map_err(to_err)? {
            DriveReply::Next { offset } => Ok(offset),
            _ => Err(PlaceError::Refused("Google Drive answered in a way this version does not know.".into())),
        }
    }

    fn upload_finish(&mut self, session: &str) -> Result<(), PlaceError> {
        self.done(self.call(DriveReq::UploadFinish { provider: self.provider.clone(), session: session.into() })).map(|_| ())
    }

    fn connects(&self) -> bool {
        self.sa.is_none()
    }

    fn renames(&self) -> bool {
        true
    }

    fn allows_changes(&mut self) -> Result<(), PlaceError> {
        let Ok(s) = self.status() else { return Ok(()) };
        if !s.connected {
            return Ok(());
        }
        if self.sa.is_some() {
            if !s.scope_words.starts_with("full access") {
                return Err(PlaceError::Refused("This service account is read only: nothing can be changed here. Turn full access on for it (it asks you first) to allow changes.".into()));
            }
        } else if s.scope_words.contains("read-only") {
            return Err(PlaceError::Refused("Google Drive is connected read only: nothing can be changed here. Turn the read-only switch off, remove this drive and connect again to allow changes.".into()));
        }
        Ok(())
    }

    fn rename(&mut self, path: &str, new_name: &str) -> Result<String, PlaceError> {
        if new_name.is_empty() || new_name.contains('/') || !iyakki_ui_sdk::places::plain_path(new_name) {
            return Err(PlaceError::Refused("A new name is one plain name.".into()));
        }
        self.allows_changes()?;
        let to = iyakki_ui_sdk::files::join(&iyakki_ui_sdk::files::parent(path), new_name);
        self.done(self.call(DriveReq::Move { provider: self.provider.clone(), from: path.into(), to }))
    }

    fn move_within(&mut self, path: &str, to: &str) -> Result<String, PlaceError> {
        self.allows_changes()?;
        self.done(self.call(DriveReq::Move { provider: self.provider.clone(), from: path.into(), to: to.into() }))
    }

    fn read_open(&mut self, path: &str, resume_at: u64) -> Result<RangeOpen, PlaceError> {
        match self.call(DriveReq::ReadOpen { provider: self.provider.clone(), path: path.into(), resume_at }).map_err(to_err)? {
            DriveReply::ReadInfo { session, size, md5, .. } => Ok(RangeOpen { session, size, md5: Some(md5).filter(|m| !m.is_empty()) }),
            _ => Err(PlaceError::Refused("Google Drive answered in a way this version does not know.".into())),
        }
    }

    fn read_range(&mut self, session: &str, offset: u64, len: usize) -> Result<Vec<u8>, PlaceError> {
        match self.call(DriveReq::ReadRange { provider: self.provider.clone(), session: session.into(), offset, len }).map_err(to_err)? {
            DriveReply::Data { b64, .. } => b64_decode(&b64).ok_or_else(|| PlaceError::Refused("The core sent bytes that are not valid base64.".into())),
            _ => Err(PlaceError::Refused("Google Drive answered in a way this version does not know.".into())),
        }
    }

    fn empty_note(&mut self, dir: &str) -> Option<String> {
        if dir.is_empty() { self.empty_note.clone() } else { None }
    }

    fn sign_in_address(&mut self) -> Option<String> {
        self.address.take()
    }

    fn sign_in_cancel(&mut self) {
        self.signing = false;
        self.address = None;
        let _ = self.call(DriveReq::ConnectCancel { provider: self.provider.clone() });
    }

    fn poll_sign_in(&mut self) -> Option<Result<String, String>> {
        if !self.signing {
            return None;
        }
        match self.call(DriveReq::ConnectPoll { provider: self.provider.clone() }) {
            Ok(DriveReply::Poll { state, account, words }) => match state.as_str() {
                "done" => {
                    self.signing = false;
                    Some(Ok(account))
                }
                "failed" => {
                    self.signing = false;
                    Some(Err(words))
                }
                "idle" => {
                    self.signing = false;
                    None
                }
                _ => None,
            },
            Ok(_) => None,
            Err(e) => {
                self.signing = false;
                Some(Err(e))
            }
        }
    }

    fn share_ask(&mut self, path: &str) -> Result<Option<(String, String)>, PlaceError> {
        match self.call(DriveReq::ShareAsk { provider: self.provider.clone(), path: path.into() }).map_err(to_err)? {
            DriveReply::Card { call, words } => Ok(Some((call, words))),
            _ => Err(PlaceError::Refused("Google Drive answered in a way this version does not know.".into())),
        }
    }

    fn share_answer(&mut self, call: &str, yes: bool) -> Result<Option<String>, PlaceError> {
        match self.call(DriveReq::ShareAnswer { provider: self.provider.clone(), call: call.into(), approve: yes }).map_err(to_err)? {
            DriveReply::Link { url } => Ok(Some(url)),
            DriveReply::Done { .. } => Ok(None),
            _ => Err(PlaceError::Refused("Google Drive answered in a way this version does not know.".into())),
        }
    }

    fn details(&mut self) -> Vec<String> {
        let Ok(s) = self.status() else { return Vec::new() };
        if !s.connected {
            return Vec::new();
        }
        if let Some((label, _)) = &self.sa {
            let full = s.scope_words.starts_with("full access");
            let mut v = vec![format!("Service account {label}: {} · access: {}", s.account, s.scope_words), format!("Full access is {} (read only by default; changes only in folders shared with the account as Editor).", if full { "on" } else { "off" })];
            if !s.note.is_empty() {
                v.push(s.note);
            }
            return v;
        }
        let mut v = vec![format!("Account: {} · access: {}", s.account, s.scope_words)];
        if !s.quota.is_empty() {
            v.push(format!("Space: {}", s.quota));
        }
        v.push(format!("Share links are {} (they always ask first). Delete moves to the Google Drive trash.", if s.share_enabled { "on" } else { "off" }));
        // F-SDK-9950f: the core's note while the read-only switch and the saved sign-in differ (it says: press Connect to sign in again), shown beside the Reconnect button
        if !s.note.is_empty() {
            v.push(s.note);
        }
        v
    }

    fn switch(&mut self, which: &str, on: bool) -> Result<String, PlaceError> {
        self.done(self.call(DriveReq::Switch { provider: self.provider.clone(), which: which.into(), on }))
    }

    fn remove(&mut self) -> Option<Result<String, PlaceError>> {
        self.signing = false;
        self.address = None;
        let r = self.done(self.call(DriveReq::SignOut { provider: self.provider.clone() }));
        if r.is_ok() {
            let _ = self.call(DriveReq::Switch { provider: self.provider.clone(), which: "place".into(), on: false });
        }
        Some(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::tests::cx_with_admin_store;
    use iyakki_app_files::FilesApp;
    use iyakki_ui_sdk::app::UiApp;

    fn rig(tag: &str) -> (crate::apps::AppCx, Arc<iyakki_core_fake::FakeCore>, String) {
        let mut cx = cx_with_admin_store(tag);
        let core = Arc::new(iyakki_core_fake::FakeCore::new());
        cx.core = core.clone();
        let user = cx.session.user.clone();
        (cx, core, user)
    }

    fn drive(core: &Arc<iyakki_core_fake::FakeCore>) -> &iyakki_core_fake::FakeCloudDrive {
        &core.file_tree_fake().cloud
    }

    /// F-SDK-9910 (test first): with no registration there is no Google Drive place; once the owner's registration is in the vault the place appears and says what it needs.
    #[test]
    fn the_place_appears_only_once_the_registration_is_in_and_goes_through_connect_to_ready() {
        let (cx, core, user) = rig("gd-place");
        assert!(CoreGoogleDrive::probe(cx.core.clone(), &user).is_none(), "nothing to show before the registration");
        let app: FilesApp = crate::apps::sdk_apps::make_files(&cx, &user);
        assert_eq!(app.place_names(), ["My files"]);
        drive(&core).register();
        let mut d = CoreGoogleDrive::probe(cx.core.clone(), &user).expect("registered");
        assert!(matches!(d.place().state, PlaceState::NeedsConsent(ref c) if c.contains("Google's own page opens in the Browser") && c.contains("never sees your Google password")));
        assert!(d.list("").is_err(), "nothing is listed before the sign-in");
        d.grant().unwrap();
        let address = d.sign_in_address().unwrap();
        assert!(address.starts_with("https://accounts.example/"), "{address}");
        assert!(d.sign_in_address().is_none(), "the address is handed over once");
        assert!(matches!(d.place().state, PlaceState::Offline(ref w) if w.contains("finish signing in")));
        assert!(d.poll_sign_in().is_none(), "still waiting");
        drive(&core).finish_sign_in();
        assert_eq!(d.poll_sign_in(), Some(Ok("Test Person (test.person@example.invalid)".into())));
        d.status_ages_out();
        assert_eq!(d.place().state, PlaceState::Ready);
        assert!(d.details().iter().any(|l| l.contains("Account: Test Person") && l.contains("only files this app creates")));
        assert!(d.details().iter().any(|l| l.contains("Space: 1 GB of 15 GB used")));
    }

    /// F-SDK-9950f (test first): when the read-only switch no longer matches the sign-in, the place's lines carry the core's note (sign in again) beside the Reconnect button; with the two
    /// equal there is no such line.
    #[test]
    fn the_status_note_of_a_switch_that_no_longer_matches_the_sign_in_is_shown_with_the_account_lines() {
        let (cx, core, user) = rig("gd-note");
        drive(&core).register();
        drive(&core).finish_sign_in();
        let mut d = CoreGoogleDrive::probe(cx.core.clone(), &user).unwrap();
        assert!(!d.details().iter().any(|l| l.contains("sign in again")), "matching: no note: {:?}", d.details());
        d.switch("readonly", true).unwrap();
        let lines = d.details();
        assert!(lines.iter().any(|l| l.contains("sign in again") && l.contains("read-only")), "{lines:?}");
        assert!(lines.iter().any(|l| l.starts_with("Account: ")), "the account lines stay: {lines:?}");
        assert!(!lines.iter().any(|l| l.contains("token") || l.contains("secret")), "{lines:?}");
    }

    /// The contract of a place over the core: list, read, write (small and chunked), folders, trash words, share only behind the card, errors as the places contract has them.
    #[test]
    fn the_connector_lists_reads_writes_in_one_shot_and_in_chunks_trashes_in_words_and_maps_errors() {
        let (cx, core, user) = rig("gd-files");
        drive(&core).register();
        drive(&core).finish_sign_in();
        drive(&core).put("Trips/rome.txt", b"pasta");
        let mut d = CoreGoogleDrive::probe(cx.core.clone(), &user).unwrap();
        let l = d.list("").unwrap();
        assert_eq!(l.entries.iter().map(|e| (e.name.as_str(), e.is_dir)).collect::<Vec<_>>(), [("Trips", true)]);
        assert_eq!(d.read("Trips/rome.txt").unwrap(), b"pasta");
        assert_eq!(d.read("Trips/nope.txt").unwrap_err(), PlaceError::NotFound);
        d.write("a.txt", b"one", false).unwrap();
        assert_eq!(d.write("a.txt", b"two", false).unwrap_err(), PlaceError::Exists);
        d.write("a.txt", b"two", true).unwrap();
        assert_eq!(drive(&core).bytes_of("a.txt").unwrap(), b"two");
        let big: Vec<u8> = (0..(5 << 20)).map(|i| (i % 251) as u8).collect();
        d.write("big.bin", &big, false).unwrap();
        assert_eq!(drive(&core).bytes_of("big.bin").unwrap(), big, "a big file crossed in chunks");
        let s = d.upload_begin("c.bin", 4, false).unwrap();
        d.upload_chunk(&s, 0, b"ab").unwrap();
        assert_eq!(d.upload_chunk(&s, 0, b"zz").unwrap_err(), PlaceError::WrongOffset(2), "the core's sentence maps to the resume offset");
        assert_eq!(d.upload_next(&s).unwrap(), 2);
        d.upload_chunk(&s, 2, b"cd").unwrap();
        d.upload_finish(&s).unwrap();
        d.make_dir("New").unwrap();
        let w = d.delete_words("a.txt").unwrap();
        assert!(w.contains("trash") && w.contains("30 days"), "{w}");
        assert_eq!(drive(&core).trashed(), ["a.txt"]);
        // a link only behind its switch and its card, once
        assert!(matches!(d.share_ask("Trips/rome.txt").unwrap_err(), PlaceError::Refused(w) if w.contains("share-link switch")));
        assert!(d.share_link("Trips/rome.txt").is_err(), "never a link without the card");
        d.switch("share", true).unwrap();
        let (call, words) = d.share_ask("Trips/rome.txt").unwrap().unwrap();
        assert!(words.contains("anyone"));
        assert_eq!(d.share_answer(&call, false).unwrap(), None);
        let (call2, _) = d.share_ask("Trips/rome.txt").unwrap().unwrap();
        assert!(d.share_answer(&call2, true).unwrap().unwrap().starts_with("https://drive.google.com/"));
        assert!(d.share_answer(&call2, true).is_err());
    }

    /// The whole app as the shell builds it: the strip has Google Drive after registration, Allow shows the core's card, Yes opens the page through the shell's queue, the tick opens the place.
    #[test]
    fn the_files_app_as_the_shell_builds_it_connects_google_drive_through_the_cores_cards() {
        let (cx, core, user) = rig("gd-app");
        drive(&core).register();
        let mut app: FilesApp = crate::apps::sdk_apps::make_files(&cx, &user);
        assert_eq!(app.place_names(), ["My files", "Google Drive"]);
        let said = app.run_tool("files_place_allow", r#"{"place":"google-drive"}"#).unwrap();
        assert!(said.contains("card is on the Files screen"), "{said}");
        let card = app.pending_text().unwrap();
        assert!(card.contains("accounts.example"), "the core's own card names the host: {card}");
        assert!(iyakki_shared::appopen::take(&user).is_none(), "nothing opens before Yes");
        let mut host = iyakki_ui_sdk::host::Host::new(app, iyakki_ui_sdk::look::Look::default(), iyakki_ui_sdk::desktop::Arrangement::single(800, 480), Box::new(iyakki_ui_sdk::desktop::MemDock::knowing(&["files"])), Box::new(iyakki_ui_sdk::desktop::MemWallpaper::default()));
        let l = host.record();
        let yes = l.ops.iter().find_map(|o| if let iyakki_ui_sdk::list::Op::Hit(_, h) = o { (h.name == "Yes").then_some(h.action) } else { None }).expect("a Yes button");
        host.event(&iyakki_ui_sdk::event::UiEvent::Action(yes));
        assert_eq!(iyakki_shared::appopen::take(&user).map(|x| x.0), Some("browser".to_string()), "after Yes the shell opens the Browser");
        drive(&core).finish_sign_in();
        host.event(&iyakki_ui_sdk::event::UiEvent::Tick);
        assert!(host.app.note().is_some_and(|(t, ok)| *ok && t.contains("Connected as Test Person")), "{:?}", host.app.note());
    }

    /// F-SDK-9910b (test first): each Google service account of the vault is its own place with its own access; it is read only until its full-access switch is on, and a switched-off one asks for Allow.
    #[test]
    fn each_service_account_is_its_own_place_read_only_until_full_access_and_a_switched_off_one_asks_for_allow() {
        let (cx, core, user) = rig("gd-sa");
        assert!(CoreGoogleDrive::probe_accounts(cx.core.clone(), &user).is_empty(), "no key, no place");
        let work = drive(&core).add_account("work", "work@p.iam.example");
        work.put("Plans/a.txt", b"hi");
        let _fam = drive(&core).add_account("family", "fam@p.iam.example");
        let mut app: FilesApp = crate::apps::sdk_apps::make_files(&cx, &user);
        assert_eq!(app.place_names(), ["My files", "Google Drive: family (fam@p.iam.example)", "Google Drive: work (work@p.iam.example)"]);
        let mut accts = CoreGoogleDrive::probe_accounts(cx.core.clone(), &user);
        let mut d = accts.pop().unwrap();
        assert_eq!(d.place().id, "google-sa-work");
        assert_eq!(d.place().state, PlaceState::Ready);
        assert_eq!(d.list("").unwrap().entries.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["Plans"]);
        assert_eq!(d.read("Plans/a.txt").unwrap(), b"hi");
        assert!(matches!(d.write("Plans/b.txt", b"x", false).unwrap_err(), PlaceError::Refused(w) if w.contains("read only")));
        d.status_ages_out();
        let facts = d.details().join("\n");
        assert!(facts.contains("Service account work") && facts.contains("work@p.iam.example") && facts.contains("Full access is off"), "{facts}");
        assert!(!facts.contains("Share links"), "a service account has no share links");
        // the app's tool is the person's approval: full access on, then a change works
        let said = app.run_tool("files_place_switch", r#"{"place":"google-sa-work","which":"fullaccess","on":true}"#).unwrap();
        assert!(!said.is_empty());
        d.write("Plans/b.txt", b"x", false).unwrap();
        assert_eq!(work.bytes_of("Plans/b.txt").unwrap(), b"x");
        assert!(d.consent_card().contains("work@p.iam.example") && !d.consent_card().contains("Google's own page opens"));
        // switched off: the place is not ready any more and nothing lists; Allow switches it on again; the key is never touched
        let w = d.remove().unwrap().unwrap();
        assert!(w.contains("switched off"), "{w}");
        d.status_ages_out();
        assert!(matches!(d.place().state, PlaceState::NeedsConsent(_)));
        assert!(d.list("").is_err());
        d.grant().unwrap();
        d.status_ages_out();
        assert_eq!(d.place().state, PlaceState::Ready);
        let off = app.run_tool("files_place_switch", r#"{"place":"google-sa-work","which":"place","on":false}"#).unwrap();
        assert!(!off.is_empty());
        assert_eq!(CoreGoogleDrive::probe_accounts(cx.core.clone(), &user).len(), 2, "a switched-off account is still listed, so it can be switched on");
    }

    /// F-SDK-9950a / b / 9978a / 9950d (test first): rename and move go through the door as one call each and a read-only grant refuses in words; a big file is read in ranges through the door;
    /// a service account with nothing shared lists as an empty top that says what to do (the place stays ready); only the sign-in way is signed in through a page.
    #[test]
    fn the_connector_renames_moves_and_reads_in_ranges_and_an_unshared_account_is_an_empty_top_with_a_sentence() {
        let (cx, core, user) = rig("gd-drive2");
        drive(&core).register();
        drive(&core).finish_sign_in();
        drive(&core).put("Docs/a.txt", b"x");
        drive(&core).put("Archive/keep.txt", b"k");
        let mut d = CoreGoogleDrive::probe(cx.core.clone(), &user).unwrap();
        assert!(d.connects() && d.renames());
        assert!(d.rename("Docs/a.txt", "b.txt").unwrap().len() > 2);
        assert_eq!(drive(&core).bytes_of("Docs/b.txt").unwrap(), b"x");
        assert!(matches!(d.rename("Docs/b.txt", "x/y").unwrap_err(), PlaceError::Refused(w) if w.contains("one plain name")));
        d.move_within("Docs/b.txt", "Archive/b.txt").unwrap();
        assert_eq!(drive(&core).bytes_of("Archive/b.txt").unwrap(), b"x");
        // a big file in ranges, then a resume
        let data: Vec<u8> = (0..(9 << 20) + 77).map(|i| (i % 253) as u8).collect();
        drive(&core).put("big.bin", &data);
        let o = d.read_open("big.bin", 0).unwrap();
        assert_eq!(o.size, data.len() as u64);
        let mut got = Vec::new();
        while (got.len() as u64) < o.size {
            let piece = d.read_range(&o.session, got.len() as u64, 4 << 20).unwrap();
            assert!(piece.len() <= 4 << 20);
            got.extend(piece);
        }
        assert!(got == data);
        let o = d.read_open("big.bin", 4 << 20).unwrap();
        assert_eq!(d.read_range(&o.session, 0, 10).unwrap_err(), PlaceError::WrongOffset(4 << 20), "the core's sentence maps to the resume offset");
        // the read-only grant refuses in words and the place says so before a card
        d.switch("readonly", true).unwrap();
        d.status_ages_out();
        let e = d.allows_changes().unwrap_err();
        assert!(matches!(&e, PlaceError::Refused(w) if w.contains("read only") && !w.contains('{')), "{e:?}");
        assert!(matches!(d.rename("Archive/b.txt", "c.txt").unwrap_err(), PlaceError::Refused(w) if w.contains("read only")));
        assert!(drive(&core).bytes_of("Archive/c.txt").is_none());
        // a service account with nothing shared
        let _empty = drive(&core).add_account("work", "work@p.iam.example");
        let mut a = CoreGoogleDrive::probe_accounts(cx.core.clone(), &user).pop().unwrap();
        assert!(!a.connects(), "a key signs in without a page");
        let l = a.list("").unwrap();
        assert!(l.entries.is_empty());
        assert_eq!(a.place().state, PlaceState::Ready, "not a refusal");
        let note = a.empty_note("").unwrap();
        assert!(note.contains("Share a folder with work@p.iam.example"), "{note}");
        assert!(a.empty_note("Plans").is_none());
    }
}
