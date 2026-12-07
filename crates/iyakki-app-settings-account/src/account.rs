//! Settings -> Account as a `SettingsPanel` (deep link `tab:account`): who is signed in, the person's own limits (role, file quota, memory, the apps allowed) and
//! the change of the password. The three passwords are typed in masked fields and go to the port as [`Secret`]s, once; the audit line (`account.password`) holds
//! no password. The text size, theme and wallpaper cards of the old page belong to the Appearance page now: a button here sends the person there. Key `p` changes
//! the password, `a` opens Appearance, Esc leaves.

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;

use crate::cards::{self, CardSpec};
use crate::draw::{Ink, Tone};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::settingrows::{self, Group, Row};
use crate::page::{Acts, Modals, Out, Shell};
use crate::ports::{AccountPort, Secret};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "password profile sign out user login text size font bigger smaller larger name theme themes dark light colour color contrast appearance look high contrast";

const A_FORM: u32 = 2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Password,
    Appearance,
    Body,
    Menu,
}

pub struct AccountPanel {
    shell: Shell<Act>,
    modals: Modals<u8>,
    st: State,
}

struct State {
    port: Box<dyn AccountPort>,
    status: Option<(bool, String)>,
    open: Option<Open>,
    menu: bool,
    expanded: bool,
}

impl AccountPanel {
    pub fn new(port: Box<dyn AccountPort>) -> AccountPanel {
        AccountPanel { shell: Shell::default(), modals: Modals::default(), st: State { port, status: None, open: None, menu: false, expanded: false } }
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.st.status.as_ref()
    }

    pub fn modal_open(&self) -> bool {
        self.modals.is_open()
    }
}

impl State {
    fn act(&mut self, a: Act, m: &mut Modals<u8>) {
        match a {
            Act::Password => m.open_form(0, ModalForm::new(A_FORM, "Change password").secret("Current password", "").secret("New password (min 8)", "").secret("Repeat new password", "")),
            Act::Appearance => self.open = Some(Open::Tab("appearance".into())),
            Act::Body => self.expanded = !self.expanded,
            Act::Menu => self.menu = !self.menu,
        }
    }

    fn submit(&mut self, f: &ModalForm) -> Result<String, String> {
        let (old, new, again) = (Secret::new(&f.raw(0)), Secret::new(&f.raw(1)), Secret::new(&f.raw(2)));
        if new != again {
            return Err("The new passwords don't match.".into());
        }
        let said = self.port.change_password(&old, &new)?;
        self.port.audit("account.password", "");
        Ok(said)
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let f = self.port.facts();
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        y = ink.para(c, 0.0, y, w, "Who is signed in on this computer, and the limits that go with it.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        let mut spec = CardSpec::new(&f.user, "Signed in", Tone::Good).badge(&f.role).body(acts.reg(Act::Body), self.expanded).button("Change password", acts.reg(Act::Password), true).menu(acts.reg(Act::Menu), self.menu, vec![("Text size, theme and wallpaper".to_string(), acts.reg(Act::Appearance), false)]);
        spec = spec.detail(&format!("Apps: {}", f.apps.join(", "))).detail("Changing the password re-keys your personal vault for you.").detail("If an administrator resets your password, your personal vault cannot be recovered: that is on purpose, so nobody else can read it.");
        y = cards::draw(ink, c, 0.0, y, w, &spec);
        let rows = vec![Row::say("Your files", &format!("up to {} MiB", f.vfs_quota_mb)), Row::say("Each program", &format!("up to {} MiB of memory", f.max_memory_mb))];
        y + settingrows::group(c, ink.th, ink.m, Rect::new(0.0, y, w, 0.0), &Group::new("Limits", rows))
    }
}

impl SettingsPanel for AccountPanel {
    fn id(&self) -> &'static str {
        "account"
    }
    fn title(&self) -> String {
        "Account".into()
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
        "AccountPort"
    }
    fn summary(&self) -> Option<String> {
        let f = self.st.port.facts();
        Some(format!("Signed in as {} ({})", f.user, f.role))
    }
    fn take_open(&mut self) -> Option<Open> {
        self.st.open.take()
    }
    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the one tool reads the same facts the page shows (who, the role, the limits, the apps). A password is typed on the person's screen and never
    /// goes through a tool, so there is no setter to run.
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        match tool {
            "account_status" => {
                let f = self.st.port.facts();
                Ok(format!("Signed in as {} ({}). Files: up to {} MiB. Each program: up to {} MiB of memory. Apps: {}.", f.user, f.role, f.vfs_quota_mb, f.max_memory_mb, f.apps.join(", ")))
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![ToolSpec::new("account_status", "Say who is signed in, the role, the file and memory limits and the apps allowed. Changes nothing. A password is never changed through the chat: the person types it on their screen.", r#"{"type":"object","properties":{}}"#, false)]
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
                Out::Yes(_) | Out::No(_) | Out::None => {}
            }
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(UiKey::Esc) => return if std::mem::take(&mut self.st.menu) { Flow::Stay } else { Flow::Back },
            UiEvent::Key(UiKey::Char('p')) => self.st.act(Act::Password, &mut self.modals),
            UiEvent::Key(UiKey::Char('a')) => self.st.act(Act::Appearance, &mut self.modals),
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
