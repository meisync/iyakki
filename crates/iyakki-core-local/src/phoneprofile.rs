//! The real phone behind the core's `phone` facet, in two parts (D-BT-PHONE-1, docs/development/BT-PHONE-PLAN.md):
//!
//! * [`FileAllowedStore`]: the person's allowed numbers and flow approvals in `<home>/.config/iyakki/phone-allowed.json` and
//!   `phone-flows.json`, mode 0600, folder 0700, written through a temporary file and a rename. No message text is ever stored.
//! * [`ProfilePhone`]: the [`PhoneLink`] over the three Bluetooth profiles ([`iyakki_devctl::phonewire`]: MAP for messages, HFP for calls, PBAP for
//!   names). The channels come from a [`Dialer`]. The real dialer ([`crate::phonelink::LinkDialer`]: SDP lookup, RFCOMM sockets, the kept hands-free
//!   session) is in `phonelink`; [`NoDialer`] stays for a computer without Bluetooth channels. Nothing here ran against a real phone.
//!
//! To remove: delete this file, its line in `lib.rs`, and the tests.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use iyakki_core_api::phone::{AllowedNumber, AllowedStore, CallInfo, FlowPhoneApproval, Message, PhoneContact, PhoneLink};
use iyakki_devctl::hfpat::CallStatus;
use iyakki_devctl::mapmsg::MsgKind;
use iyakki_devctl::btlink::HfpShared;
use iyakki_devctl::phonewire::{Channel, HfpClient, MapClient, PbapClient};

pub type Chan = Box<dyn Channel + Send>;

/// Opens the channels to a phone.
pub trait Dialer: Send + Sync {
    fn paired(&self) -> Vec<String>;
    fn connected(&self, phone: &str) -> bool;
    /// An iPhone does not offer MAP to a computer.
    fn messages_supported(&self, phone: &str) -> bool;
    fn map(&self, phone: &str) -> Result<Chan, String>;
    fn hfp(&self, phone: &str) -> Result<Chan, String>;
    fn pbap(&self, phone: &str) -> Result<Chan, String>;
    /// The hands-free session of the phone, with its service-level connection made. A dialer that keeps the session open (the real one) gives
    /// the same one every time; the default opens a channel and connects for each call.
    fn hfp_session(&self, phone: &str) -> Result<HfpShared, String> {
        let mut h = HfpClient::new(self.hfp(phone)?);
        h.handshake()?;
        Ok(Arc::new(Mutex::new(h)))
    }
}

/// The dialer of a computer whose RFCOMM channel code is not written yet.
pub struct NoDialer;

const NOT_BUILT: &str = "the Bluetooth channel to the phone is not built yet (messages, calls and names are written but not connected)";

impl Dialer for NoDialer {
    fn paired(&self) -> Vec<String> {
        Vec::new()
    }
    fn connected(&self, _: &str) -> bool {
        false
    }
    fn messages_supported(&self, _: &str) -> bool {
        true
    }
    fn map(&self, _: &str) -> Result<Chan, String> {
        Err(NOT_BUILT.into())
    }
    fn hfp(&self, _: &str) -> Result<Chan, String> {
        Err(NOT_BUILT.into())
    }
    fn pbap(&self, _: &str) -> Result<Chan, String> {
        Err(NOT_BUILT.into())
    }
}

pub struct ProfilePhone {
    dialer: Arc<dyn Dialer>,
    chosen: Mutex<Option<String>>,
}

impl ProfilePhone {
    pub fn new(dialer: Arc<dyn Dialer>) -> ProfilePhone {
        ProfilePhone { dialer, chosen: Mutex::new(None) }
    }

    fn phone(&self) -> Result<String, String> {
        self.chosen().ok_or_else(|| "no phone is chosen".to_string())
    }

    fn map_client(&self) -> Result<MapClient<Chan>, String> {
        let mut m = MapClient::new(self.dialer.map(&self.phone()?)?);
        m.connect()?;
        Ok(m)
    }

    fn hfp_session(&self) -> Result<HfpShared, String> {
        self.dialer.hfp_session(&self.phone()?)
    }

    fn with_hfp<T>(&self, f: impl FnOnce(&mut HfpClient<Chan>) -> Result<T, String>) -> Result<T, String> {
        let s = self.hfp_session()?;
        let mut g = s.lock().unwrap_or_else(|e| e.into_inner());
        f(&mut g)
    }
}

impl PhoneLink for ProfilePhone {
    fn phones(&self) -> Vec<String> {
        self.dialer.paired()
    }
    fn chosen(&self) -> Option<String> {
        self.chosen.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    fn choose(&self, name: &str) -> Result<String, String> {
        let f = self.dialer.paired().into_iter().find(|p| p.eq_ignore_ascii_case(name.trim())).ok_or_else(|| format!("{} is not a paired phone", name.trim()))?;
        *self.chosen.lock().unwrap_or_else(|e| e.into_inner()) = Some(f.clone());
        Ok(f)
    }
    fn connected(&self) -> bool {
        self.chosen().is_some_and(|p| self.dialer.connected(&p))
    }
    fn messages_supported(&self) -> bool {
        self.chosen().is_none_or(|p| self.dialer.messages_supported(&p))
    }
    fn messages(&self, max: usize) -> Result<Vec<Message>, String> {
        let mut m = self.map_client()?;
        let list = m.list_messages("inbox", max.clamp(1, 50) as u16)?;
        let mut out = Vec::new();
        for e in list.into_iter().take(max) {
            let body = m.message(&e.handle).map(|b| b.text).unwrap_or_else(|_| e.subject.clone());
            let text = if e.kind == MsgKind::Mms { format!("{body} (MMS: attachments are not shown)") } else { body };
            out.push(Message { id: e.handle, number: e.sender_number, name: e.sender_name, text, when: e.datetime, incoming: !e.sent, mms: e.kind == MsgKind::Mms, read: e.read });
        }
        Ok(out)
    }
    fn send_sms(&self, to: &str, text: &str) -> Result<(), String> {
        self.map_client()?.push_sms(to, text)
    }
    fn dial(&self, to: &str) -> Result<(), String> {
        self.with_hfp(|h| h.dial(to))
    }
    fn answer(&self) -> Result<(), String> {
        self.with_hfp(|h| h.answer())
    }
    fn hangup(&self) -> Result<(), String> {
        self.with_hfp(|h| h.hangup())
    }
    fn calls(&self) -> Result<Vec<CallInfo>, String> {
        Ok(self
            .with_hfp(|h| h.calls())?
            .into_iter()
            .map(|c| CallInfo { number: c.number, name: String::new(), incoming: c.incoming, state: if c.status == CallStatus::Incoming { "incoming".into() } else { c.status.word().into() } })
            .collect())
    }
    fn contacts(&self) -> Result<Vec<PhoneContact>, String> {
        let mut p = PbapClient::new(self.dialer.pbap(&self.phone()?)?);
        p.connect()?;
        Ok(p.contacts(500)?.into_iter().map(|c| PhoneContact { name: c.name, numbers: c.numbers }).collect())
    }
}

/// The person's list and flow approvals, in the CORE's own data folder (`<data>/phone/<person>/`), outside every file scope of an app or the agent: they cannot write the list that says which numbers a
/// text or a call may go to (H4, security review 2026-12-09). Mode 0600 in a 0700 folder; a change is written to a new random-named file, synced, then moved over the old one.
pub struct FileAllowedStore {
    data: PathBuf,
}

/// A person's name as a folder name: not empty, no slash, no dot-dot, no control character.
fn safe_name(user: &str) -> Result<&str, String> {
    if user.is_empty() || user == "." || user == ".." || user.len() > 128 || user.chars().any(|c| c == '/' || c == '\\' || c.is_control()) {
        return Err("that account name cannot be used for the list of numbers".into());
    }
    Ok(user)
}

fn random_suffix() -> String {
    use std::io::Read;
    let mut b = [0u8; 8];
    // the system's random source; without it the clock and the process still make the name new every time (create_new refuses an old one)
    if std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).is_err() {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        b = ((t as u64) ^ u64::from(std::process::id())).to_le_bytes();
    }
    b.iter().map(|x| format!("{x:02x}")).collect()
}

impl FileAllowedStore {
    pub fn new(data: PathBuf) -> FileAllowedStore {
        FileAllowedStore { data }
    }

    fn dir(&self, user: &str) -> Result<PathBuf, String> {
        Ok(self.data.join("phone").join(safe_name(user)?))
    }

    fn read<T: serde::de::DeserializeOwned>(&self, user: &str, file: &str) -> Result<Vec<T>, String> {
        let path = self.dir(user)?.join(file);
        match std::fs::read_to_string(&path) {
            Ok(t) => serde_json::from_str(&t).map_err(|_| format!("{file} cannot be read (it is damaged): fix or remove it in the core's data folder, then ask again")),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(format!("{file} cannot be read: {e}")),
        }
    }

    fn write<T: serde::Serialize>(&self, user: &str, file: &str, v: &[T]) -> Result<(), String> {
        use std::io::Write;
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let words = |e: std::io::Error| format!("cannot keep the list: {e}");
        let d = self.dir(user)?;
        std::fs::create_dir_all(&d).map_err(words)?;
        let _ = std::fs::set_permissions(self.data.join("phone"), std::fs::Permissions::from_mode(0o700));
        std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700)).map_err(words)?;
        let text = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
        let tmp = d.join(format!(".{file}.{}.tmp", random_suffix()));
        let res = (|| {
            // create_new: a name somebody planted (a link, a file) is refused, never written through
            let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp)?;
            f.write_all(text.as_bytes())?;
            f.sync_all()?;
            std::fs::rename(&tmp, d.join(file))?;
            // the folder entry itself reaches the disk too
            std::fs::File::open(&d)?.sync_all()
        })();
        if res.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        res.map_err(words)
    }
}

impl AllowedStore for FileAllowedStore {
    fn load(&self, user: &str) -> Vec<AllowedNumber> {
        self.load_checked(user).unwrap_or_default()
    }
    fn load_checked(&self, user: &str) -> Result<Vec<AllowedNumber>, String> {
        self.read(user, "phone-allowed.json")
    }
    fn save(&self, user: &str, list: &[AllowedNumber]) -> Result<(), String> {
        self.write(user, "phone-allowed.json", list)
    }
    fn load_flows(&self, user: &str) -> Vec<FlowPhoneApproval> {
        self.load_flows_checked(user).unwrap_or_default()
    }
    fn load_flows_checked(&self, user: &str) -> Result<Vec<FlowPhoneApproval>, String> {
        self.read(user, "phone-flows.json")
    }
    fn save_flows(&self, user: &str, list: &[FlowPhoneApproval]) -> Result<(), String> {
        self.write(user, "phone-flows.json", list)
    }
}

#[cfg(test)]
#[path = "phoneprofile_tests.rs"]
mod tests;
