//! Settings -> Google Drive as a `SettingsPanel` (deep link `tab:googledrive`, F-SDK-9950c): the two registration values of the sign-in way of Google Drive in the Files app, the client id and the
//! client secret of the person's own Google Cloud registration (docs/development/GOOGLE-DRIVE-SETUP.md). WHAT: the page says whether each is set (never a value, not even right after saving);
//! a masked dialog takes both and keeps them in the person's own vault under `google-drive-client-id` and `google-drive-client-secret` (the names the core reads); changing asks first when
//! something is already there; removing asks. The audit holds names only. Chat: `google_drive_registration_status` (free, never a value), `google_drive_registration_request` and
//! `google_drive_registration_remove` (ask: they put the dialog or the question on the person's screen; the assistant never types, sees or receives a value). WHY a page of its own: before this
//! the owner put the two entries in by hand on the Vault page. It uses the Vault port only. HOW to remove: delete this file, `googledrive_tests.rs` and their lines in `lib.rs`.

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
pub const KEYWORDS: &str = "google drive files cloud client id secret registration oauth sign in service account credentials";
/// The vault names the core reads for the sign-in way (`iyakki-agent` `gdrive.rs`).
pub const NAME_ID: &str = "google-drive-client-id";
pub const NAME_SECRET: &str = "google-drive-client-secret";

const A_FORM: u32 = 2000;
const MAX_VALUE: usize = 512;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Edit,
    Remove,
    Body,
    Menu,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// The form with the two masked fields.
    Values,
    /// The question before the form when something is already stored.
    Replace,
    Remove,
}

pub struct GoogleDrivePanel {
    shell: Shell<Act>,
    modals: Modals<Kind>,
    st: State,
}

struct State {
    port: Box<dyn VaultPort>,
    status: Option<(bool, String)>,
    menu: bool,
    shown: bool,
}

impl GoogleDrivePanel {
    pub fn new(port: Box<dyn VaultPort>) -> GoogleDrivePanel {
        GoogleDrivePanel { shell: Shell::default(), modals: Modals::default(), st: State { port, status: None, menu: false, shown: false } }
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.st.status.as_ref()
    }

    pub fn modal_open(&self) -> bool {
        self.modals.is_open()
    }
}

fn values_form() -> ModalForm {
    ModalForm::new(A_FORM, "Google Drive registration")
        .with_note("The two values of your own Google Cloud registration (Desktop app). They are kept only in your vault, never shown again, and never typed by the assistant.")
        .secret("Client ID", "ends in .apps.googleusercontent.com")
        .required()
        .secret("Client secret", "from the same Google Cloud page")
        .required()
}

impl State {
    /// (client id set, client secret set), or the reason the vault cannot be read.
    fn set_state(&self) -> Result<(bool, bool), String> {
        let n = self.port.names(false)?;
        Ok((n.iter().any(|x| x == NAME_ID), n.iter().any(|x| x == NAME_SECRET)))
    }

    fn lines(&self) -> Vec<String> {
        match self.set_state() {
            Ok((id, secret)) => vec![format!("Client id: {}", if id { "set" } else { "not set" }), format!("Client secret: {}", if secret { "set" } else { "not set" })],
            Err(e) => vec![format!("Your vault cannot be read now: {e}")],
        }
    }

    fn any_set(&self) -> bool {
        self.set_state().is_ok_and(|(a, b)| a || b)
    }

    fn act(&mut self, a: Act, m: &mut Modals<Kind>) {
        if a != Act::Menu {
            self.menu = false;
        }
        match a {
            Act::Body => self.shown = !self.shown,
            Act::Menu => self.menu = !self.menu,
            Act::Edit if self.any_set() => m.ask(Kind::Replace, "Replace the two values", "Replace the two values of your Google Drive registration? The old ones are overwritten and cannot be shown again.", "Replace", true),
            Act::Edit => m.open_form(Kind::Values, values_form()),
            Act::Remove => m.ask(Kind::Remove, "Remove the two values", "Remove the Google Drive client id and client secret from your vault? Google Drive in Files stops working until you set them again. This cannot be undone.", "Remove", true),
        }
    }

    fn submit(&mut self, f: &ModalForm) -> Result<String, String> {
        let (id, secret) = (f.raw(0).trim().to_string(), f.raw(1).trim().to_string());
        if id.is_empty() {
            return Err("Enter the client id of your Google Cloud registration.".into());
        }
        if secret.is_empty() {
            return Err("Enter the client secret of your Google Cloud registration.".into());
        }
        if id.chars().any(char::is_whitespace) || secret.chars().any(char::is_whitespace) {
            return Err("A client id and a client secret have no spaces in them: copy each again from the Google Cloud page.".into());
        }
        if id.len() > MAX_VALUE || secret.len() > MAX_VALUE {
            return Err("That is too long for a client id or secret: copy it again from the Google Cloud page.".into());
        }
        // both or none: the id is stored last only once the secret is in
        self.port.set_secret(false, NAME_SECRET, &Secret::new(&secret))?;
        self.port.audit("vault.user.set", NAME_SECRET);
        self.port.set_secret(false, NAME_ID, &Secret::new(&id))?;
        self.port.audit("vault.user.set", NAME_ID);
        Ok("The two Google Drive values are stored in your vault. Open Files: the Google Drive place is there.".into())
    }

    fn remove(&mut self) {
        let mut said = Vec::new();
        for n in [NAME_ID, NAME_SECRET] {
            if self.set_state().is_ok_and(|(a, b)| if n == NAME_ID { a } else { b }) {
                match self.port.delete(false, n) {
                    Ok(_) => {
                        self.port.audit("vault.user.delete", n);
                        said.push(n);
                    }
                    Err(e) => {
                        self.status = Some((false, e));
                        return;
                    }
                }
            }
        }
        self.status = Some((true, if said.is_empty() { "Nothing was set.".into() } else { "The two Google Drive values were removed from your vault.".into() }));
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        y = ink.para(c, 0.0, y, w, "Lets Files open your Google Drive, with your own Google Cloud registration.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        let any = self.any_set();
        let (state, tone) = match self.set_state() {
            Ok((true, true)) => ("Set. Files can offer Google Drive.".to_string(), Tone::Good),
            Ok((false, false)) => ("Not set. Add the two values of your registration to use Google Drive in Files.".to_string(), Tone::Warn),
            Ok(_) => ("Half set. Set both values again.".to_string(), Tone::Warn),
            Err(e) => (format!("Your vault cannot be read now: {e}"), Tone::Bad),
        };
        let items = if any { vec![("Remove the two values".to_string(), acts.reg(Act::Remove), true)] } else { Vec::new() };
        let mut spec = CardSpec::new("Google Drive", &state, tone).badge("Files").body(acts.reg(Act::Body), self.shown).button(if any { "Change the two values" } else { "Set the two values" }, acts.reg(Act::Edit), true);
        if !items.is_empty() {
            spec = spec.menu(acts.reg(Act::Menu), self.menu, items);
        }
        spec = spec.detail("Create the registration once (docs/development/GOOGLE-DRIVE-SETUP.md), then put its two values here. They go only into your vault and are never shown again.");
        for l in self.lines() {
            spec = spec.detail(&l);
        }
        cards::draw(ink, c, 0.0, y, w, &spec)
    }
}

impl SettingsPanel for GoogleDrivePanel {
    fn id(&self) -> &'static str {
        "googledrive"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["google-drive", "gdrive"]
    }
    fn title(&self) -> String {
        "Google Drive".into()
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
    fn summary(&self) -> Option<String> {
        match self.st.set_state() {
            Ok((true, true)) => None,
            Ok(_) => Some("Google Drive: registration not set".into()),
            Err(_) => None,
        }
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("google_drive_registration_status", "Say whether the Google Drive client id and client secret are set in the person's vault. Never a value. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("google_drive_registration_request", "Ask the person to type the two Google Drive registration values (client id and client secret): a form opens on THEIR screen with masked fields. You never receive, type or ask for the values.", r#"{"type":"object","properties":{}}"#, true),
            ToolSpec::new("google_drive_registration_remove", "Ask the person whether to remove the two Google Drive registration values from their vault: a question opens on their screen and only their Remove deletes them.", r#"{"type":"object","properties":{}}"#, true),
        ]
    }
    fn runs_tools(&self) -> bool {
        true
    }
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        match tool {
            "google_drive_registration_status" => Ok(format!("{}. The values themselves are never said.", self.st.lines().join(". "))),
            "google_drive_registration_request" => {
                self.st.act(Act::Edit, &mut self.modals);
                Ok("A form is open on the person's screen: they type the client id and the client secret there. You never see them; say that they can press Save when done.".into())
            }
            "google_drive_registration_remove" => {
                if !self.st.any_set() {
                    return Err("Nothing is set: there is nothing to remove.".into());
                }
                self.st.act(Act::Remove, &mut self.modals);
                Ok("A question is open on the person's screen; only their Remove deletes the two values.".into())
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
                Out::Yes(Kind::Replace) => self.modals.open_form(Kind::Values, values_form()),
                Out::Yes(Kind::Remove) => self.st.remove(),
                Out::Yes(Kind::Values) | Out::No(_) | Out::None => {}
            }
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(UiKey::Esc) => return if std::mem::take(&mut self.st.menu) { Flow::Stay } else { Flow::Back },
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
