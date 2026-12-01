//! Settings -> Secret providers as a `SettingsPanel` (deep link `tab:secretproviders`): external vaults (HashiCorp Vault or OpenBao, 1Password Connect) that hold
//! secrets for the person; their secrets are used anywhere a reference is accepted, as `ext:<alias>/<path>#<field>`. Administrators add and remove providers;
//! anyone may test one. The access token is typed in a masked field and goes to the port once as a [`Secret`]: the combination is checked first, then the token is
//! stored in the system vault, then the provider is saved (audited as `settings.secret_provider.save`, with the alias only). A test runs in the port and the page
//! reads its result on every beat. Keys: `a` add, `d` remove (asks), `t` test, Up and Down choose, Esc leaves.

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;

use crate::draw::{Ink, Tone};
use crate::page::{Acts, Modals, Out, Shell};
use crate::ports::{ProviderKind, ProviderSpec, Secret, SecretProvidersPort};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "vault external hashicorp provider secrets";

const A_FORM: u32 = 2000;

/// A provider alias: lowercase letters, digits, `-` and `_`, starting with a letter.
pub fn valid_provider_id(a: &str) -> bool {
    a.chars().next().is_some_and(|c| c.is_ascii_lowercase()) && a.len() <= 40 && a.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Add,
    Remove,
    Test,
    Pick(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Add,
    Remove,
}

pub struct SecretProvidersPanel {
    shell: Shell<Act>,
    modals: Modals<Kind>,
    st: State,
}

struct State {
    port: Box<dyn SecretProvidersPort>,
    sel: usize,
    status: Option<(bool, String)>,
    removing: String,
    testing: bool,
}

impl SecretProvidersPanel {
    pub fn new(port: Box<dyn SecretProvidersPort>) -> SecretProvidersPanel {
        SecretProvidersPanel { shell: Shell::default(), modals: Modals::default(), st: State { port, sel: 0, status: None, removing: String::new(), testing: false } }
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.st.status.as_ref()
    }

    pub fn modal_open(&self) -> bool {
        self.modals.is_open()
    }
}

impl State {
    fn say(&mut self, ok: bool, t: impl Into<String>) {
        self.status = Some((ok, t.into()));
    }

    fn admin(&mut self) -> bool {
        if self.port.is_admin() {
            return true;
        }
        self.say(false, "Only an administrator can add or remove a provider.");
        false
    }

    fn act(&mut self, a: Act, m: &mut Modals<Kind>) {
        let list = self.port.providers();
        match a {
            Act::Pick(i) => self.sel = i,
            Act::Add if self.admin() => {
                let f = ModalForm::new(A_FORM, "Add external secret provider")
                    .text("Alias (lowercase id)", "", "e.g. corp-vault, used as ext:corp-vault/path#field")
                    .required()
                    .choice("Type", &["HashiCorp Vault / OpenBao (KV v2)", "1Password Connect"], 0, "")
                    .text("Address", "", "https://vault.example.com:8200")
                    .required()
                    .secret("Access token", "stored in the system vault")
                    .required()
                    .text("KV mount (HashiCorp)", "secret", "secret")
                    .text("Namespace (HashiCorp, optional)", "", "");
                m.open_form(Kind::Add, f);
            }
            Act::Remove if self.admin() => {
                if let Some(p) = list.get(self.sel) {
                    self.removing = p.alias.clone();
                    m.ask(Kind::Remove, "Remove provider", &format!("Remove secret provider \u{201C}{}\u{201D}?", p.alias), "Remove", true);
                }
            }
            Act::Test => {
                let Some(p) = list.get(self.sel) else { return };
                match self.port.start_test(&p.alias) {
                    Ok(()) => {
                        self.testing = true;
                        self.say(true, format!("Testing {}...", p.alias));
                    }
                    Err(e) => self.say(false, e),
                }
            }
            _ => {}
        }
    }

    fn submit(&mut self, f: &ModalForm) -> Result<String, String> {
        if !self.port.is_admin() {
            return Err("Only an administrator can add or remove a provider.".into());
        }
        let (alias, addr, mount, ns) = (f.value(0), f.value(2), f.value(4), f.value(5));
        let token = Secret::new(&f.raw(3));
        if !valid_provider_id(&alias) {
            return Err("Alias: lowercase letters, digits, - and _; must start with a letter.".into());
        }
        if token.is_empty() {
            return Err("An access token is required.".into());
        }
        let key_name = format!("{alias}-token");
        let spec = ProviderSpec {
            alias: alias.clone(),
            kind: if f.choice_of(1) == 0 { ProviderKind::Hashicorp } else { ProviderKind::Onepassword },
            addr,
            mount: if mount.is_empty() { "secret".into() } else { mount },
            namespace: if ns.is_empty() { None } else { Some(ns) },
            token_ref: format!("vault:{key_name}"),
        };
        // validate the combination before storing the token
        self.port.check(&spec)?;
        self.port.store_token(&key_name, &token)?;
        self.port.save(&spec)?;
        self.port.audit("settings.secret_provider.save", &alias);
        Ok("Saved secret provider.".into())
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let list = self.port.providers();
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        y = ink.para(c, 0.0, y, w, "External vaults. Use their secrets anywhere a reference is accepted:  ext:<alias>/<path>#<field>", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        let mut b: Vec<(String, u32, bool)> = Vec::new();
        if self.port.is_admin() {
            b.push(("Add provider".into(), acts.reg(Act::Add), true));
        }
        b.push(("Test".into(), acts.reg(Act::Test), false));
        if self.port.is_admin() {
            b.push(("Delete".into(), acts.reg(Act::Remove), false));
        }
        y = ink.buttons(c, 0.0, y, w, &b);
        if list.is_empty() {
            return ink.para(c, 0.0, y, w, "None configured. Choose Add provider to connect HashiCorp Vault / OpenBao or 1Password Connect.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        for (i, p) in list.iter().enumerate() {
            let (label, detail) = match p.kind {
                ProviderKind::Hashicorp => ("HashiCorp/OpenBao", format!("{}  mount {}{}", p.addr, p.mount, p.namespace.as_ref().map(|n| format!("  ns {n}")).unwrap_or_default())),
                ProviderKind::Onepassword => ("1Password Connect", p.addr.clone()),
            };
            let id = acts.reg(Act::Pick(i));
            y = ink.tap(c, 0.0, y, w, &format!("{}: {label}  {detail}", p.alias), Tone::Text, id, Some(i == self.sel));
        }
        y
    }
}

impl SettingsPanel for SecretProvidersPanel {
    fn id(&self) -> &'static str {
        "secretproviders"
    }
    fn title(&self) -> String {
        "Secret providers".into()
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
        "SecretProvidersPort"
    }
    fn summary(&self) -> Option<String> {
        let n = self.st.port.providers().len();
        (n > 0).then(|| format!("{n} external secret provider(s)"))
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![ToolSpec::new("secret_providers_status", "List the external secret providers (alias, type and address; never a token). Changes nothing. A token is typed by the person on their screen, never in the chat.", r#"{"type":"object","properties":{}}"#, false)]
    }

    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if let UiEvent::Tick = ev {
            if self.st.testing {
                if let Some((alias, r)) = self.st.port.poll_test() {
                    self.st.testing = false;
                    match r {
                        Ok(()) => self.st.say(true, format!("{alias}: reachable, token accepted")),
                        Err(e) => self.st.say(false, format!("{alias}: {e}")),
                    }
                }
            }
            return Flow::Stay;
        }
        if self.modals.is_open() {
            match self.modals.feed(ev) {
                Out::Submit(k, mut f) => match self.st.submit(&f) {
                    Ok(m) => {
                        f.clear_secrets();
                        self.st.say(true, m);
                    }
                    Err(e) => self.modals.reopen(k, f, &e),
                },
                Out::Yes(Kind::Remove) => {
                    if self.st.admin() {
                        let a = self.st.removing.clone();
                        match self.st.port.remove(&a) {
                            Ok(m) => {
                                self.st.sel = 0;
                                self.st.say(true, m);
                            }
                            Err(e) => self.st.say(false, e),
                        }
                    }
                }
                Out::Yes(_) | Out::No(_) | Out::None => {}
            }
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(UiKey::Esc) => return Flow::Back,
            UiEvent::Key(UiKey::Up) => self.st.sel = self.st.sel.saturating_sub(1),
            UiEvent::Key(UiKey::Down) => self.st.sel = (self.st.sel + 1).min(self.st.port.providers().len().saturating_sub(1)),
            UiEvent::Key(UiKey::Char(ch)) => {
                let a = match ch {
                    'a' => Act::Add,
                    'd' => Act::Remove,
                    't' => Act::Test,
                    _ => return Flow::Stay,
                };
                self.st.act(a, &mut self.modals);
            }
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
