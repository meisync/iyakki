//! The real phone behind the core's `phone` facet, in two parts (D-BT-PHONE-1, docs/development/BT-PHONE-PLAN.md):
//!
//! * [`FileAllowedStore`]: the person's allowed numbers and flow approvals in `<home>/.config/iyakki/phone-allowed.json` and
//!   `phone-flows.json`, mode 0600, folder 0700, written through a temporary file and a rename. No message text is ever stored.
//! * [`ProfilePhone`]: the [`PhoneLink`] over the three Bluetooth profiles ([`iyakki_devctl::phonewire`]: MAP for messages, HFP for calls, PBAP for
//!   names). The channels come from a [`Dialer`]. The real dialer (RFCOMM sockets after an SDP lookup) is NOT written: [`NoDialer`] says so in a
//!   sentence, so on a real computer every phone action answers "the Bluetooth channel to the phone is not built yet". Nothing here ran against a real phone.
//!
//! To remove: delete this file, its line in `lib.rs`, and the tests.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use iyakki_core_api::phone::{AllowedNumber, AllowedStore, CallInfo, FlowPhoneApproval, Message, PhoneContact, PhoneLink};
use iyakki_devctl::hfpat::CallStatus;
use iyakki_devctl::mapmsg::MsgKind;
use iyakki_devctl::phonewire::{Channel, HfpClient, MapClient, PbapClient};

type Chan = Box<dyn Channel + Send>;

/// Opens the channels to a phone.
pub trait Dialer: Send + Sync {
    fn paired(&self) -> Vec<String>;
    fn connected(&self, phone: &str) -> bool;
    /// An iPhone does not offer MAP to a computer.
    fn messages_supported(&self, phone: &str) -> bool;
    fn map(&self, phone: &str) -> Result<Chan, String>;
    fn hfp(&self, phone: &str) -> Result<Chan, String>;
    fn pbap(&self, phone: &str) -> Result<Chan, String>;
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

    fn hfp_client(&self) -> Result<HfpClient<Chan>, String> {
        let mut h = HfpClient::new(self.dialer.hfp(&self.phone()?)?);
        h.handshake()?;
        Ok(h)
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
        self.hfp_client()?.dial(to)
    }
    fn answer(&self) -> Result<(), String> {
        self.hfp_client()?.answer()
    }
    fn hangup(&self) -> Result<(), String> {
        self.hfp_client()?.hangup()
    }
    fn calls(&self) -> Result<Vec<CallInfo>, String> {
        Ok(self
            .hfp_client()?
            .calls()?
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

/// The person's list and flow approvals in their home folder.
pub struct FileAllowedStore {
    /// `<home>` of a person: given for each call, so one store serves every person of the computer.
    homes: Box<dyn Fn(&str) -> PathBuf + Send + Sync>,
}

impl FileAllowedStore {
    pub fn new(homes: impl Fn(&str) -> PathBuf + Send + Sync + 'static) -> FileAllowedStore {
        FileAllowedStore { homes: Box::new(homes) }
    }

    fn dir(&self, user: &str) -> PathBuf {
        (self.homes)(user).join(".config").join("iyakki")
    }

    fn read<T: serde::de::DeserializeOwned>(&self, user: &str, file: &str) -> Vec<T> {
        std::fs::read_to_string(self.dir(user).join(file)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    fn write<T: serde::Serialize>(&self, user: &str, file: &str, v: &[T]) -> Result<(), String> {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let d = self.dir(user);
        std::fs::create_dir_all(&d).map_err(|e| format!("cannot keep the list: {e}"))?;
        let _ = std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o700));
        let tmp = d.join(format!("{file}.tmp"));
        let text = serde_json::to_string_pretty(v).map_err(|e| e.to_string())?;
        {
            use std::io::Write;
            let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp).map_err(|e| format!("cannot keep the list: {e}"))?;
            f.write_all(text.as_bytes()).map_err(|e| format!("cannot keep the list: {e}"))?;
        }
        std::fs::rename(&tmp, d.join(file)).map_err(|e| format!("cannot keep the list: {e}"))
    }
}

impl AllowedStore for FileAllowedStore {
    fn load(&self, user: &str) -> Vec<AllowedNumber> {
        self.read(user, "phone-allowed.json")
    }
    fn save(&self, user: &str, list: &[AllowedNumber]) -> Result<(), String> {
        self.write(user, "phone-allowed.json", list)
    }
    fn load_flows(&self, user: &str) -> Vec<FlowPhoneApproval> {
        self.read(user, "phone-flows.json")
    }
    fn save_flows(&self, user: &str, list: &[FlowPhoneApproval]) -> Result<(), String> {
        self.write(user, "phone-flows.json", list)
    }
}


#[cfg(test)]
#[path = "phoneprofile_tests.rs"]
mod tests;
