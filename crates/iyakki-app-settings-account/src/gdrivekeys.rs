//! Settings -> Google service accounts as a `SettingsPanel` (deep link `tab:googledrivekeys`, F-SDK-9950g): the keys of the Google service accounts the Files app can open as places. WHAT: each key is
//! one JSON text kept only in the person's own vault under `cloud/google-drive/service-account/<label>` (the names the core reads); the page lists the labels with their on or off flag (the vault
//! entry's own flag is the account's switch), adds a key through a masked dialog (a label and the key typed or pasted in a masked field), turns each on or off after a question and deletes each
//! after a question. A key is never drawn, said, echoed in an error or put in an audit line (the audit holds the vault name). Chat: `google_service_accounts_status` (free, labels only),
//! `google_service_account_add`, `google_service_account_switch` and `google_service_account_remove` (ask: they put the dialog or the question on the person's screen; the assistant never types,
//! sees or receives a key). WHY a page of its own: the keys were put into the vault by hand on the Vault page (docs/development/GOOGLE-DRIVE-SETUP.md, 5b). It uses the Vault port only.
//! HOW to remove: delete this file, `gdrivekeys_tests.rs` and their lines in `lib.rs`.

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;

use crate::cards::{self, CardSpec};
use crate::draw::{Ink, Tone};
use crate::page::{Acts, Modals, Out, Shell};
use crate::ports::{Secret, VaultPort};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "google drive service account key json label files cloud credentials shared folder";
/// The vault folder the core reads the keys from (`iyakki-agent` `gdrive_sa.rs`).
pub const PREFIX: &str = "cloud/google-drive/service-account/";

const A_FORM: u32 = 2100;
/// A service account key file is about 2.4 KB; this leaves room and still bounds what the vault is asked to keep.
const MAX_KEY: usize = 16 * 1024;
const MAX_LABEL: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Add,
    /// The row at this place in the list: turn it on or off.
    Switch(usize),
    Delete(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Key,
    Off,
    On,
    Delete,
}

pub struct GoogleKeysPanel {
    shell: Shell<Act>,
    modals: Modals<Kind>,
    st: State,
}

struct State {
    port: Box<dyn VaultPort>,
    status: Option<(bool, String)>,
    /// The labels of the last drawn list (an action number is a place in it) and the label a question is about.
    rows: Vec<(String, bool)>,
    target: Option<String>,
}

impl GoogleKeysPanel {
    pub fn new(port: Box<dyn VaultPort>) -> GoogleKeysPanel {
        GoogleKeysPanel { shell: Shell::default(), modals: Modals::default(), st: State { port, status: None, rows: Vec::new(), target: None } }
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.st.status.as_ref()
    }

    pub fn modal_open(&self) -> bool {
        self.modals.is_open()
    }
}

fn key_form() -> ModalForm {
    ModalForm::new(A_FORM, "Add a Google service account key")
        .with_note("A label of your own (lowercase letters, numerals, - and _) and the whole JSON key file of the service account. The key is kept only in your vault, never shown again, and never typed by the assistant.")
        .text("Label", "", "for example team-drive")
        .required()
        .secret("Key (JSON)", "paste the whole key file")
        .required()
}

/// A label that makes a valid vault name part.
fn label_ok(l: &str) -> bool {
    !l.is_empty() && l.len() <= MAX_LABEL && l.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_') && !l.starts_with(['-', '_'])
}

/// Does the text look like a Google service account key file: a JSON object with the type, the email and the private key. A light check on the words (nothing of the text is quoted back); the
/// core checks the key for real when the place is first opened and says why in words.
fn looks_like_key(t: &str) -> bool {
    let t = t.trim();
    let flat: String = t.chars().filter(|c| !c.is_whitespace()).collect();
    t.starts_with('{') && t.ends_with('}') && flat.contains("\"type\":\"service_account\"") && flat.contains("\"client_email\":\"") && flat.contains("\"private_key\":\"")
}

impl State {
    /// The labels and their flags, or the reason the vault cannot be read.
    fn list(&self) -> Result<Vec<(String, bool)>, String> {
        let mut v: Vec<(String, bool)> = self.port.entries(false)?.into_iter().filter_map(|e| e.name.strip_prefix(PREFIX).filter(|l| !l.is_empty() && !l.contains('/')).map(|l| (l.to_string(), e.enabled))).collect();
        v.sort();
        Ok(v)
    }

    fn lines(&self) -> Vec<String> {
        match self.list() {
            Ok(v) if v.is_empty() => vec!["No service account key is set.".to_string()],
            Ok(v) => v.into_iter().map(|(l, on)| format!("{l}: {}", if on { "on" } else { "off" })).collect(),
            Err(e) => vec![format!("Your vault cannot be read now: {e}")],
        }
    }

    fn act(&mut self, a: Act, m: &mut Modals<Kind>) {
        match a {
            Act::Add => m.open_form(Kind::Key, key_form()),
            Act::Switch(i) => {
                if let Some((l, on)) = self.rows.get(i).cloned() {
                    self.ask_switch(&l, !on, m);
                }
            }
            Act::Delete(i) => {
                if let Some((l, _)) = self.rows.get(i).cloned() {
                    self.ask_delete(&l, m);
                }
            }
        }
    }

    fn ask_switch(&mut self, label: &str, on: bool, m: &mut Modals<Kind>) {
        self.target = Some(label.to_string());
        if on {
            m.ask(Kind::On, &format!("Turn on {label}"), &format!("Turn the service account key {label} on? The Google Drive place of this account can be opened again."), "Turn on", false);
        } else {
            m.ask(Kind::Off, &format!("Turn off {label}"), &format!("Turn the service account key {label} off? Its Google Drive place stops working until you turn it on again. The key stays in your vault."), "Turn off", true);
        }
    }

    fn ask_delete(&mut self, label: &str, m: &mut Modals<Kind>) {
        self.target = Some(label.to_string());
        m.ask(Kind::Delete, &format!("Delete {label}"), &format!("Delete the service account key {label} from your vault? Its Google Drive place disappears from Files. This cannot be undone: you would have to add the key file again."), "Delete", true);
    }

    fn submit(&mut self, f: &ModalForm) -> Result<String, String> {
        let (label, key) = (f.raw(0).trim().to_string(), f.raw(1).trim().to_string());
        if !label_ok(&label) {
            return Err("Give the key a label of lowercase letters, numerals, - and _ (up to 40, not starting with - or _).".into());
        }
        if key.len() > MAX_KEY || !looks_like_key(&key) {
            return Err("That does not look like a Google service account key: paste the whole JSON file you downloaded from the Google Cloud page.".into());
        }
        let name = format!("{PREFIX}{label}");
        if self.port.names(false)?.iter().any(|n| *n == name) {
            return Err(format!("A key with the label {label} is already there: delete it first or choose another label."));
        }
        self.port.set_secret(false, &name, &Secret::new(&key))?;
        self.port.audit("vault.user.set", &name);
        Ok(format!("The key {label} is stored in your vault. Open Files: its Google Drive place is there once a folder is shared with its email address."))
    }

    fn set_flag(&mut self, on: bool) {
        let Some(label) = self.target.take() else { return };
        let name = format!("{PREFIX}{label}");
        self.status = Some(match self.port.set_enabled(false, &name, on) {
            Ok(_) => {
                self.port.audit(if on { "vault.user.enable" } else { "vault.user.disable" }, &name);
                (true, format!("The key {label} is {}.", if on { "on" } else { "off" }))
            }
            Err(e) => (false, e),
        });
    }

    fn remove(&mut self) {
        let Some(label) = self.target.take() else { return };
        let name = format!("{PREFIX}{label}");
        self.status = Some(match self.port.delete(false, &name) {
            Ok(_) => {
                self.port.audit("vault.user.delete", &name);
                (true, format!("The key {label} was deleted from your vault."))
            }
            Err(e) => (false, e),
        });
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        y = ink.para(c, 0.0, y, w, "A Google service account is a robot account with its own email address: share a Google Drive folder with it and the Files app lists that folder as a place. Each key goes only into your vault and is never shown again. Create the account and its key once (docs/development/GOOGLE-DRIVE-SETUP.md).", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        self.rows = self.list().unwrap_or_default();
        match self.list() {
            Err(e) => y = ink.para(c, 0.0, y, w, &format!("Your vault cannot be read now: {e}"), TypeRole::Body, Tone::Bad, TextStyle::Bold),
            Ok(v) if v.is_empty() => y = ink.para(c, 0.0, y, w, "No service account key is set.", TypeRole::Body, Tone::Text, TextStyle::Bold),
            Ok(_) => {}
        }
        // one card per key (F-SET cards): the switch turns it on or off, Delete asks first; the key itself is never on a card
        for (i, (l, on)) in self.rows.clone().into_iter().enumerate() {
            let (state, tone) = if on { ("on: its Google Drive place can be opened".to_string(), Tone::Good) } else { ("off: its Google Drive place is switched off".to_string(), Tone::Muted) };
            let spec = CardSpec::new(&l, &state, tone).badge("service account").switch(on, acts.reg(Act::Switch(i))).button("Delete", acts.reg(Act::Delete(i)), false);
            y = cards::draw(ink, c, 0.0, y, w, &spec);
        }
        ink.buttons(c, 0.0, y, w, &[("Add a key".to_string(), acts.reg(Act::Add), self.rows.is_empty())])
    }
}

impl SettingsPanel for GoogleKeysPanel {
    fn id(&self) -> &'static str {
        "googledrivekeys"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["google-service-accounts", "service-accounts"]
    }
    fn title(&self) -> String {
        "Google service accounts".into()
    }
    fn area(&self) -> &'static str {
        crate::AREA
    }
    fn group(&self) -> &'static str {
        crate::GROUP
    }
    fn keywords(&self) -> &'static str {
        KEYWORDS
    }
    fn gate(&self) -> Gate {
        Gate::EVERYONE
    }
    fn port(&self) -> &'static str {
        "VaultPort"
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        let label = r#"{"type":"object","properties":{"label":{"type":"string"}},"required":["label"]}"#;
        vec![
            ToolSpec::new("google_service_accounts_status", "List the labels of the Google service account keys in the person's vault and whether each is on or off. Never a key. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("google_service_account_add", "Ask the person to add a Google service account key: a form opens on THEIR screen with a label field and a masked key field. You never receive, type or ask for the key; tell them they can press Save when done.", r#"{"type":"object","properties":{}}"#, true),
            ToolSpec::new("google_service_account_switch", "Ask the person whether to turn one Google service account key (by label) on or off: a question opens on their screen and only their yes changes it.", r#"{"type":"object","properties":{"label":{"type":"string"},"on":{"type":"boolean"}},"required":["label","on"]}"#, true),
            ToolSpec::new("google_service_account_remove", "Ask the person whether to delete one Google service account key (by label) from their vault: a question opens on their screen and only their Delete removes it.", label, true),
        ]
    }
    fn runs_tools(&self) -> bool {
        true
    }
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let a = iyakki_ui_sdk::toolargs::Args::parse(args_json).unwrap_or_else(|_| iyakki_ui_sdk::toolargs::Args::parse("{}").expect("an empty object"));
        let label_of = |this: &State| -> Result<String, String> {
            let l = a.str("label").unwrap_or("").to_string();
            if this.list()?.iter().any(|(x, _)| *x == l) {
                Ok(l)
            } else {
                Err("There is no key with that label: ask for the status to see the labels.".into())
            }
        };
        match tool {
            "google_service_accounts_status" => Ok(format!("{}. The keys themselves are never said.", self.st.lines().join(". "))),
            "google_service_account_add" => {
                self.st.act(Act::Add, &mut self.modals);
                Ok("A form is open on the person's screen: they type the label and paste the key there. You never see the key; say that they can press Save when done.".into())
            }
            "google_service_account_switch" => {
                let l = label_of(&self.st)?;
                let on = a.bool("on").ok_or("Say whether to turn it on (true) or off (false).")?;
                self.st.ask_switch(&l, on, &mut self.modals);
                Ok("A question is open on the person's screen; only their yes changes the key.".into())
            }
            "google_service_account_remove" => {
                let l = label_of(&self.st)?;
                self.st.ask_delete(&l, &mut self.modals);
                Ok("A question is open on the person's screen; only their Delete removes the key.".into())
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if self.modals.is_open() {
            match self.modals.feed(ev) {
                Out::Submit(k, mut f) => match self.st.submit(&f) {
                    Ok(m) => {
                        f.clear_secrets();
                        self.st.status = Some((true, m));
                    }
                    Err(e) => self.modals.reopen(k, f, &e),
                },
                Out::Yes(Kind::Off) => self.st.set_flag(false),
                Out::Yes(Kind::On) => self.st.set_flag(true),
                Out::Yes(Kind::Delete) => self.st.remove(),
                Out::Yes(Kind::Key) | Out::No(_) | Out::None => {}
            }
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            other => {
                if let Some(a) = self.shell.event(other) {
                    self.st.act(a, &mut self.modals);
                }
            }
        }
        Flow::Stay
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let st = &mut self.st;
        self.shell.draw(canvas, cx, &mut |c, ink, w, acts| st.body(c, ink, w, acts));
        self.modals.draw(canvas, cx);
    }
}
