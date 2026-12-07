//! A made-up cloud drive for the tests of apps (F-SDK-9910): the same door as the real core's (`Files::cloud_drive`), in memory, with the same rules the apps rely on (nothing before the
//! registration and the sign-in, a share link only behind its switch and its card and once, a delete that goes to the trash, chunks in order). It is NOT Google and speaks to no network; the
//! real code's protocol tests are against a fake Google server in `iyakki-agent`. Test handles: [`FakeCloudDrive::register`], [`FakeCloudDrive::finish_sign_in`], [`FakeCloudDrive::put`].

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use iyakki_core_api::clouddrive::{check_drive_req, DriveAccount, DriveEntry, DriveReply, DriveReq, DriveStatus, GOOGLE_SA, GOOGLE_SA_PREFIX, MAX_RANGE_BYTES};

#[derive(Default)]
struct Inner {
    registered: bool,
    enabled: bool,
    share: bool,
    readonly: bool,
    /// F-SDK-9950f: the access the saved sign-in was made with (set when the sign-in finishes); the status note says so while the switch differs.
    granted_readonly: bool,
    waiting: bool,
    connected: bool,
    /// path -> bytes (None is a folder)
    files: BTreeMap<String, Option<Vec<u8>>>,
    trashed: Vec<String>,
    asked: Vec<(String, String)>,
    uploads: BTreeMap<String, (String, u64, Vec<u8>)>,
    /// F-SDK-9950b: the opened ranged reads: session -> (path, the next byte)
    reads: BTreeMap<String, (String, u64)>,
    n: u32,
    pub log: Vec<String>,
    /// A service account made-up drive (F-SDK-9910b): its email; empty for the Google Drive of the OAuth sign-in.
    email: String,
}

#[derive(Default)]
pub struct FakeCloudDrive(Mutex<Inner>, Mutex<std::collections::BTreeMap<String, Arc<FakeCloudDrive>>>);

fn lk(m: &Mutex<Inner>) -> std::sync::MutexGuard<'_, Inner> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn parent_of(p: &str) -> &str {
    p.rsplit_once('/').map_or("", |x| x.0)
}

impl FakeCloudDrive {
    /// F-SDK-9910b: a made-up service account with its own key in the vault, switched on, read only until its full-access switch is on. Test handles of the returned drive: `put`, `bytes_of`, `trashed`.
    pub fn add_account(&self, label: &str, email: &str) -> Arc<FakeCloudDrive> {
        let a = Arc::new(FakeCloudDrive::default());
        {
            let mut i = lk(&a.0);
            i.registered = true;
            i.enabled = true;
            i.connected = true;
            i.readonly = true;
            i.email = email.into();
        }
        self.1.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(label.into(), a.clone());
        a
    }

    /// The owner's registration is in the vault.
    pub fn register(&self) {
        lk(&self.0).registered = true;
    }
    /// The person finished Google's page: the next poll says done.
    pub fn finish_sign_in(&self) {
        let mut i = lk(&self.0);
        i.waiting = false;
        i.connected = true;
        i.granted_readonly = i.readonly;
    }
    pub fn put(&self, path: &str, bytes: &[u8]) {
        let mut i = lk(&self.0);
        let mut p = parent_of(path).to_string();
        while !p.is_empty() {
            i.files.entry(p.clone()).or_insert(None);
            p = parent_of(&p).to_string();
        }
        i.files.insert(path.into(), Some(bytes.to_vec()));
    }
    pub fn bytes_of(&self, path: &str) -> Option<Vec<u8>> {
        lk(&self.0).files.get(path).cloned().flatten()
    }
    pub fn trashed(&self) -> Vec<String> {
        lk(&self.0).trashed.clone()
    }
    pub fn log(&self) -> Vec<String> {
        lk(&self.0).log.clone()
    }

    fn status(i: &Inner) -> DriveStatus {
        if !i.email.is_empty() {
            let on = i.enabled && i.registered;
            return DriveStatus { configured: i.registered, enabled: i.enabled, connected: on, waiting: false, account: i.email.clone(), scope_words: if on { if i.readonly { "read only: IYAKKI can see and read what is shared with this account but cannot change anything".into() } else { "full access: IYAKKI can read, add, rename and trash what is shared with this account as Editor".into() } } else { String::new() }, quota: String::new(), share_enabled: false, note: String::new() };
        }
        DriveStatus {
            configured: i.registered,
            enabled: i.enabled,
            connected: i.connected,
            waiting: i.waiting,
            account: if i.connected { "Test Person (test.person@example.invalid)".into() } else { String::new() },
            scope_words: if i.connected { if i.readonly { "read-only: IYAKKI can see and read your whole Google Drive but cannot change, add or delete anything".into() } else { "only files this app creates or you open with it".into() } } else { String::new() },
            quota: if i.connected { "1 GB of 15 GB used".into() } else { String::new() },
            share_enabled: i.share,
            note: if i.connected && i.readonly != i.granted_readonly { format!("The read-only switch changed: press Connect Google Drive to sign in again and allow {}.", if i.readonly { "read-only access" } else { "the default access" }) } else if i.registered { String::new() } else { "Google Drive is not set up yet: add google-drive-client-id and google-drive-client-secret to your vault.".into() },
        }
    }

    pub fn call(&self, app: &str, req: &DriveReq) -> Result<DriveReply, String> {
        if app != "files" {
            return Err("Only the Files app can use Google Drive.".into());
        }
        check_drive_req(req)?;
        let p = req.provider();
        // a made-up service account answers for itself; only the top drive finds an account by its label
        let is_account = !lk(&self.0).email.is_empty();
        if is_account {
            // fall through to the account's own answers
        } else if p == GOOGLE_SA {
            let book = self.1.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let accounts: Vec<DriveAccount> = book
                .iter()
                .map(|(l, a)| {
                    let i = lk(&a.0);
                    DriveAccount { label: l.clone(), email: i.email.clone(), enabled: i.enabled, full_access: !i.readonly, note: String::new() }
                })
                .collect();
            return Ok(DriveReply::Accounts { accounts });
        }
        else if let Some(label) = p.strip_prefix(GOOGLE_SA_PREFIX) {
            let acc = self.1.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(label).cloned();
            return match acc {
                Some(a) => a.call(app, req),
                None => Err("This account has no key in your vault any more.".into()),
            };
        }
        let mut i = lk(&self.0);
        let sa = !i.email.is_empty();
        i.log.push(format!("{req:?}").chars().take(80).collect());
        let need = |i: &Inner| if i.connected { Ok(()) } else { Err("Google Drive is not connected. Press Connect Google Drive.".to_string()) };
        let writable = |i: &Inner| if i.readonly { Err("Google Drive is connected read only: nothing can be changed here.".to_string()) } else { Ok(()) };
        let done = |w: &str| Ok(DriveReply::Done { words: w.into() });
        match req {
            DriveReq::Status { .. } => Ok(DriveReply::Status(Self::status(&i))),
            DriveReq::Switch { which, on, .. } => {
                match which.as_str() {
                    "place" => {
                        i.enabled = *on;
                        if sa {
                            i.connected = *on && i.registered;
                        }
                    }
                    "share" if sa => return Err("the switches of a service account are place and fullaccess".into()),
                    "share" => i.share = *on,
                    "fullaccess" if sa => i.readonly = !*on,
                    "fullaccess" => return Err("full access is a switch of a service account place only".into()),
                    _ if sa => return Err("the switches of a service account are place and fullaccess".into()),
                    _ => i.readonly = *on,
                }
                done("Done.")
            }
            DriveReq::ConnectBegin { .. } if sa => {
                i.enabled = true;
                i.connected = i.registered;
                if !i.registered {
                    return Err("This account has no key in your vault any more.".into());
                }
                Ok(DriveReply::Done { words: format!("Connected as {}.", i.email) })
            }
            DriveReq::ConnectBegin { .. } => {
                if !i.registered {
                    return Err("Google Drive is not set up yet: add google-drive-client-id and google-drive-client-secret to your vault.".into());
                }
                i.waiting = true;
                Ok(DriveReply::Connect { address: "https://accounts.example/o/oauth2/v2/auth?client=fake".into(), card: "Connect Google Drive: Google's own sign-in page opens in the Browser.".into() })
            }
            DriveReq::Accounts { .. } => Err("the list of service accounts is asked with the provider google-sa".into()),
            DriveReq::ConnectPoll { .. } if sa => Ok(DriveReply::Poll { state: "idle".into(), account: String::new(), words: String::new() }),
            DriveReq::ConnectPoll { .. } => Ok(if i.connected {
                DriveReply::Poll { state: "done".into(), account: "Test Person (test.person@example.invalid)".into(), words: String::new() }
            } else if i.waiting {
                DriveReply::Poll { state: "waiting".into(), account: String::new(), words: String::new() }
            } else {
                DriveReply::Poll { state: "idle".into(), account: String::new(), words: String::new() }
            }),
            DriveReq::ConnectCancel { .. } => {
                i.waiting = false;
                done("The sign-in was cancelled.")
            }
            DriveReq::SignOut { .. } if sa => {
                i.connected = false;
                i.enabled = false;
                i.readonly = true;
                done("The service account is switched off and its access token was dropped. Its key is still in your vault.")
            }
            DriveReq::SignOut { .. } => {
                i.connected = false;
                i.waiting = false;
                done("Google Drive is disconnected: the access was revoked at Google and the saved sign-in was deleted from your vault.")
            }
            DriveReq::List { dir, .. } => {
                need(&i)?;
                if !dir.is_empty() && !matches!(i.files.get(dir), Some(None)) {
                    return Err("That is not there.".into());
                }
                // the top of a service account with nothing shared with it: the core's own refusal sentence, as the real core says it
                if sa && dir.is_empty() && !i.files.keys().any(|p| parent_of(p).is_empty() && !p.is_empty()) {
                    return Err("Nothing is shared with this service account yet. In Google Drive, open a folder, press Share and add the account's email address (shown above) as Viewer, or as Editor if you turned full access on. A shared drive works too: add the email address as a member of it.".into());
                }
                let mut entries: Vec<DriveEntry> = i.files.iter().filter(|(p, _)| parent_of(p) == dir && !p.is_empty()).map(|(p, b)| DriveEntry { name: p.rsplit('/').next().unwrap_or(p).into(), is_dir: b.is_none(), size: b.as_ref().map_or(0, |b| b.len() as u64), modified: None }).collect();
                entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
                Ok(DriveReply::Listing { dir: dir.clone(), entries, truncated: false })
            }
            DriveReq::Read { path, max, .. } => {
                need(&i)?;
                match i.files.get(path) {
                    Some(Some(b)) if b.len() > *max => Err("That file is bigger than a read here allows.".into()),
                    Some(Some(b)) => Ok(DriveReply::Data { b64: iyakki_shared_b64(b), note: String::new() }),
                    _ => Err("That is not there.".into()),
                }
            }
            DriveReq::ReadOpen { path, resume_at, .. } => {
                need(&i)?;
                let Some(Some(b)) = i.files.get(path).cloned() else { return Err("That is not there.".into()) };
                if *resume_at > b.len() as u64 {
                    return Err(format!("{path} holds {} bytes: a read cannot continue from byte {resume_at}.", b.len()));
                }
                i.n += 1;
                let id = format!("rd{}", i.n);
                i.reads.insert(id.clone(), (path.clone(), *resume_at));
                Ok(DriveReply::ReadInfo { session: id, size: b.len() as u64, md5: String::new(), note: String::new() })
            }
            DriveReq::ReadRange { session, offset, len, .. } => {
                let (path, next) = i.reads.get(session).cloned().ok_or("That read is not open any more: open the file again.")?;
                if *offset != next {
                    return Err(format!("The read continues from byte {next}."));
                }
                let Some(Some(b)) = i.files.get(&path).cloned() else { return Err("That is not there.".into()) };
                let end = (next as usize + (*len).min(MAX_RANGE_BYTES)).min(b.len());
                let piece = b[next as usize..end].to_vec();
                if end == b.len() {
                    i.reads.remove(session);
                } else {
                    i.reads.insert(session.clone(), (path, end as u64));
                }
                Ok(DriveReply::Data { b64: iyakki_shared_b64(&piece), note: String::new() })
            }
            DriveReq::Write { path, b64, replace, .. } => {
                need(&i)?;
                writable(&i)?;
                if i.files.contains_key(path) && !replace {
                    return Err("There is already a file with that name.".into());
                }
                let bytes = decode(b64)?;
                drop(i);
                self.put(path, &bytes);
                done("Saved.")
            }
            DriveReq::MakeDir { path, .. } => {
                need(&i)?;
                writable(&i)?;
                if i.files.contains_key(path) {
                    return Err("There is already a file with that name.".into());
                }
                i.files.insert(path.clone(), None);
                done("Made the folder.")
            }
            DriveReq::Delete { path, .. } => {
                need(&i)?;
                writable(&i)?;
                if i.files.remove(path).is_none() {
                    return Err("That is not there.".into());
                }
                i.trashed.push(path.clone());
                done("Moved it to the Google Drive trash. It stays there for 30 days.")
            }
            DriveReq::Move { from, to, .. } | DriveReq::Copy { from, to, .. } => {
                need(&i)?;
                writable(&i)?;
                let Some(b) = i.files.get(from).cloned() else { return Err("That is not there.".into()) };
                if i.files.contains_key(to) {
                    return Err("There is already a file with that name.".into());
                }
                i.files.insert(to.clone(), b);
                if matches!(req, DriveReq::Move { .. }) {
                    i.files.remove(from);
                }
                done("Done.")
            }
            DriveReq::ShareAsk { .. } if sa => Err("A service account does not make share links: share the folder with the people in Google Drive.".into()),
            DriveReq::ShareAsk { path, .. } => {
                need(&i)?;
                if !i.share {
                    return Err("The share-link switch for Google Drive is off. Turn it on first, then ask again.".into());
                }
                if !i.files.contains_key(path) {
                    return Err("That is not there.".into());
                }
                i.n += 1;
                let call = format!("sh{}", i.n);
                i.asked.push((call.clone(), path.clone()));
                Ok(DriveReply::Card { call, words: format!("Make a link to {path} on Google Drive that anyone who has the link can read, without signing in?") })
            }
            DriveReq::ShareAnswer { call, approve, .. } => {
                let Some(k) = i.asked.iter().position(|(c, _)| c == call) else { return Err("That question is not waiting any more.".into()) };
                let (_, path) = i.asked.remove(k);
                if !approve {
                    return done("Nothing was shared.");
                }
                Ok(DriveReply::Link { url: format!("https://drive.google.com/open?id=fake-{}", path.replace('/', "-")) })
            }
            DriveReq::UploadBegin { path, total, replace, .. } => {
                need(&i)?;
                writable(&i)?;
                if i.files.contains_key(path) && !replace {
                    return Err("There is already a file with that name.".into());
                }
                i.n += 1;
                let id = format!("up{}", i.n);
                i.uploads.insert(id.clone(), (path.clone(), *total, Vec::new()));
                Ok(DriveReply::Session { id })
            }
            DriveReq::UploadChunk { session, offset, b64, .. } => {
                let bytes = decode(b64)?;
                let u = i.uploads.get_mut(session).ok_or("That is not there.")?;
                if *offset != u.2.len() as u64 {
                    return Err(format!("The upload continues from byte {}.", u.2.len()));
                }
                u.2.extend_from_slice(&bytes);
                Ok(DriveReply::Next { offset: u.2.len() as u64 })
            }
            DriveReq::UploadNext { session, .. } => i.uploads.get(session).map(|u| DriveReply::Next { offset: u.2.len() as u64 }).ok_or_else(|| "That is not there.".to_string()),
            DriveReq::UploadFinish { session, .. } => {
                let (path, total, got) = i.uploads.get(session).cloned().ok_or("That is not there.")?;
                if got.len() as u64 != total {
                    return Err(format!("{} of {} bytes arrived: send the rest first.", got.len(), total));
                }
                i.uploads.remove(session);
                drop(i);
                self.put(&path, &got);
                done("Saved.")
            }
        }
    }
}

fn decode(s: &str) -> Result<Vec<u8>, String> {
    iyakki_core_api::clouddrive::b64_decode(s).ok_or_else(|| "the bytes are not valid base64".to_string())
}

fn iyakki_shared_b64(b: &[u8]) -> String {
    iyakki_core_api::clouddrive::b64_encode(b)
}

/// The open-address call of the fake core (F-SDK-3904 as the real core serves it, with a fixed clock): the SAME checks and one-use cards (`OpenBook`), no audit. Added for the tests of apps that
/// open a provider's sign-in page (F-SDK-9910); before it the fake core opened nothing.
#[derive(Default)]
pub struct FakeOpenAddress(iyakki_core_api::openaddr::OpenBook);

impl iyakki_core_api::openaddr::OpenAddress for FakeOpenAddress {
    fn ask(&self, user: &str, app: &str, address: &str) -> Result<iyakki_core_api::openaddr::AddressCard, String> {
        self.0.ask(user, app, address, 1_000)
    }
    fn answer(&self, user: &str, id: &str, allow: bool) -> Result<Option<String>, String> {
        self.0.answer(user, id, allow, 1_000)
    }
}
