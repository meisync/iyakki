//! The Git and SSH keys page as a `SettingsPanel` (deep link `tab:git`, also `tab:gitkeys`; the item `git:add` opens "Connect Git or Gitea"): the
//! connections to git hosts, SSH keys kept in the person's vault (made here or imported), which key or token each host uses and the hosts whose keys
//! were trusted. The private half of a key is never shown and never written to a file: the page only ever holds a public key. The work (the vault, the key
//! service, the tests of a connection) is the port's; see `docs/GIT-AND-SSH.md`.
//!
//! Keys: Up and Down choose a row, `a` add a connection, `T` test it, `e` edit, `m` make it the default, `R` remove it, `n` generate a key, `i` import,
//! `c` copy the public key, `q` a QR code of it (F-SDK-391), `u` unlock, `d` delete a key, `h` host to key, `t` token, `x` remove a host rule, `f` forget a known host, Esc leaves.
//!
//! The wizard "Connect Git or Gitea" (F-SDK-7804) is five steps here: the kind and name, where the host is, how to sign in, a test of the host's own API
//! before anything is stored (`GitKeysPort::start_test_spec`; a failed test can still go on with Next anyway), and the name and email the commits carry
//! (`GitKeysPort::set_commit_identity`, asked only when a name is given; the default port says it cannot yet). The last step's Save stores the connection.
//! Esc goes back one step and ends the wizard on the first; nothing is stored, no token kept, until the Save. The Platform services shortcut (choose the
//! Gitea of this computer's cluster) is not here yet, and neither is pinning the certificate the host showed. Editing a connection is still one form (`ConnSpec`).
//! The QR code of the public key is drawn since 2026-12-02 (`q`, over `GitKeysPort::qr_of`).

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::modal::{Dialog, DialogEvent};
use iyakki_ui_sdk::modalform::{FormEvent, ModalForm};
use iyakki_ui_sdk::scrollarea::ScrollArea;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::tokens::Space;

use crate::draw::{Ink, Tone};
use crate::ports::{ConnSpec, GitKeysPort, GitRow};
use crate::{AREA, GROUP};

/// The words the search finds the page by (the old page's).
pub const KEYWORDS: &str = "git ssh key keys ed25519 github gitlab gitea clone repository repositories token deploy key known hosts fingerprint public key qr passphrase agent";

const A_SCROLL: u32 = 100;
const A_FORM: u32 = 2000;
const A_ASK: u32 = 2100;
const A_DYN: u32 = 3000;
const REFRESH_MS: u64 = 1000;
const KINDS: [&str; 4] = ["GitHub", "GitLab", "Gitea or Forgejo", "Another git server"];

/// The forms of the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GitForm {
    NewKey,
    ImportKey,
    Passphrase(String),
    DeleteKey(String),
    HostKey,
    Token,
    /// Type the connection's name to remove it (the token goes from the vault): its id and name.
    RemoveConn(String, String),
    /// Edit a connection (`Some`); a new one is the wizard.
    Conn(Option<String>),
    /// F-SDK-7804: the wizard "Connect Git or Gitea", at this step (0 to 3).
    Wizard(usize),
}

/// F-SDK-7804: the fourth step's test of a connection that is not saved yet.
#[derive(Clone, Debug, PartialEq, Eq)]
enum WizTest {
    Idle,
    Running,
    /// The answer of the host: did it pass, and the sentence.
    Done(bool, String),
    /// The port cannot test before saving (the sentence says why).
    Unavailable(String),
}

/// What the wizard holds while it is open: the steps so far and the test. The token lives here only until the last step or Esc on the first.
struct Wizard {
    spec: ConnSpec,
    test: WizTest,
    /// F-SDK-7804 (fifth step): the name and the email the commits of this computer carry (both empty: not asked of the port).
    ident: (String, String),
}

/// The wizard's steps (0 based): kind and name, address and account, sign in, the test of the host's API (step four), and the name and email of commits
/// (step five), whose Save stores the connection.
const WIZ_STEPS: usize = 5;
const TEST_STEP: usize = 3;
const IDENT_STEP: usize = 4;

#[derive(Clone, Debug, PartialEq, Eq)]
enum GitAsk {
    RemoveRule(String),
    Forget(String, u16),
}

#[derive(Clone, Copy, Debug)]
enum Act {
    Select(usize),
    AddConn,
    Test,
    Edit,
    MakeDefault,
    RemoveConn,
    NewKey,
    ImportKey,
    CopyPublic,
    /// Show or hide the QR code of the chosen key's public half (F-SDK-391).
    ShowQr,
    Unlock,
    DeleteKey,
    HostKey,
    Token,
    RemoveRule,
    Forget,
}

pub struct GitPanel {
    port: Box<dyn GitKeysPort>,
    rows: Vec<GitRow>,
    sel: usize,
    scroll: Option<ScrollArea>,
    acts: Vec<Act>,
    form: Option<(ModalForm, GitForm)>,
    wiz: Option<Wizard>,
    ask: Option<(Dialog, GitAsk)>,
    status: Option<(bool, String)>,
    testing: Option<String>,
    open: Option<Open>,
    last_read: Option<u64>,
    /// The QR code of the chosen key's public half while it is shown (made once by the port when it was asked for; a move to another row hides it).
    qr: Option<crate::ports::Qr>,
}

impl GitPanel {
    pub fn new(port: Box<dyn GitKeysPort>) -> GitPanel {
        let rows = port.rows();
        GitPanel { port, rows, sel: 0, scroll: Some(ScrollArea::new(A_SCROLL)), acts: Vec::new(), form: None, wiz: None, ask: None, status: None, testing: None, open: None, last_read: None, qr: None }
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.status.as_ref()
    }

    pub fn rows(&self) -> &[GitRow] {
        &self.rows
    }

    /// The form that is open, if any.
    pub fn form_open(&self) -> Option<&GitForm> {
        self.form.as_ref().map(|f| &f.1)
    }

    /// The red sentence of the open form, if it has one.
    pub fn form_error(&self) -> Option<&str> {
        self.form.as_ref().and_then(|f| f.0.error())
    }

    /// The words under the title of the open form (the wizard's last step says what is about to be saved and what the test said).
    pub fn form_note(&self) -> Option<&str> {
        self.form.as_ref().map(|f| f.0.note.as_str())
    }

    pub fn modal_open(&self) -> bool {
        self.form.is_some() || self.ask.is_some()
    }

    /// Read the port again (the page does it by itself every second and after every change).
    pub fn reload(&mut self) {
        self.refresh();
    }

    fn refresh(&mut self) {
        self.rows = self.port.rows();
        self.sel = self.sel.min(self.rows.len().saturating_sub(1));
    }

    fn say(&mut self, ok: bool, t: impl Into<String>) {
        self.status = Some((ok, t.into()));
    }

    fn current(&self) -> Option<GitRow> {
        self.rows.get(self.sel).cloned()
    }

    fn done(&mut self, r: Result<String, String>) -> bool {
        let ok = r.is_ok();
        match r {
            Ok(m) => self.say(true, m),
            Err(e) => self.say(false, e),
        }
        self.refresh();
        ok
    }

    fn open_form(&mut self, kind: GitForm) {
        let user = "me";
        let f = match &kind {
            GitForm::NewKey => ModalForm::new(A_FORM, "Generate an SSH key (ed25519)").text("Name", "", "lower-case: github, work, gitea").text("Comment", &format!("{user}@iyakki"), "shown at the end of the public key"),
            GitForm::ImportKey => ModalForm::new(A_FORM, "Import an SSH key")
                .text("Name", "", "lower-case: github, work, gitea")
                .path("Private key (paste it, or Browse for the file)", "", "-----BEGIN OPENSSH PRIVATE KEY----- ... or /path/to/id_ed25519")
                .secret("Passphrase of the key (empty if it has none)", "")
                .choice("A passphrase is", &["asked once per session", "kept in my vault"], 0, ""),
            GitForm::Passphrase(id) => ModalForm::new(A_FORM, &format!("Passphrase of {id}")).secret("Passphrase", "").choice("The passphrase is", &["asked once per session", "kept in my vault"], 0, ""),
            GitForm::DeleteKey(id) => ModalForm::new(A_FORM, &format!("Delete the key {id}")).text(&format!("Type {id} to delete it from your vault"), "", id),
            GitForm::HostKey => {
                let ids = self.port.key_ids();
                if ids.is_empty() {
                    self.say(false, "Make or import a key first (n or i).");
                    return;
                }
                let mut opts: Vec<&str> = vec!["(no key)"];
                opts.extend(ids.iter().map(String::as_str));
                let host = match self.current() {
                    Some(GitRow::Host { host, .. }) | Some(GitRow::Known { host, .. }) => host,
                    _ => String::new(),
                };
                ModalForm::new(A_FORM, "Which key does a git host use?").text("Host", &host, "github.com, gitlab.com, git.example.org").choice("Key", &opts, 1.min(opts.len() - 1), "")
            }
            GitForm::Token => {
                let host = match self.current() {
                    Some(GitRow::Host { host, .. }) | Some(GitRow::Known { host, .. }) => host,
                    _ => String::new(),
                };
                ModalForm::new(A_FORM, "A token for a git host (https addresses)").text("Host", &host, "github.com, gitlab.com, git.example.org").text("User name", "", "empty: git (GitHub accepts any name with a token)").secret("Token", "a personal access token; it is kept in your vault")
            }
            GitForm::RemoveConn(_, name) => ModalForm::new(A_FORM, &format!("Remove the connection {name}")).text(&format!("Type {name} to remove it (its token is deleted from your vault)"), "", name),
            GitForm::Wizard(n) => self.wizard_form(*n),
            GitForm::Conn(id) => {
                let cur = id.as_ref().and_then(|i| self.rows.iter().find_map(|r| if let GitRow::Conn { id: x, name, detail, .. } = r { (x == i).then(|| (name.clone(), detail.clone())) } else { None }));
                let (name, url) = cur.map(|(n, d)| (n, d.split(" . ").next().unwrap_or("").to_string())).unwrap_or_default();
                ModalForm::new(A_FORM, if id.is_some() { "Edit the connection" } else { "Connect Git or Gitea" })
                    .with_note("A token is kept in your vault and never shown again; leave the token empty on an edit to keep the one you have.")
                    .text("Name", &name, "work, home gitea")
                    .choice("Kind", &KINDS, 0, "")
                    .text("Address", &url, "https://github.com, https://git.example.org")
                    .text("Account", "", "your user name on the host (optional)")
                    .choice("Sign in with", &["a token", "an SSH key"], 0, "")
                    .secret("Token", "a personal access token")
                    .text("SSH key", "", "the name of a key of this page")
            }
        };
        self.form = Some((f, kind));
    }

    // ---- F-SDK-7804: the wizard

    fn open_wizard(&mut self) {
        self.wiz = Some(Wizard { spec: ConnSpec { id: None, name: String::new(), kind: 0, url: String::new(), account: String::new(), method: 0, token: String::new(), key: String::new() }, test: WizTest::Idle, ident: (String::new(), String::new()) });
        self.form = Some((self.wizard_form(0), GitForm::Wizard(0)));
    }

    /// The form of a step, filled from what the wizard holds.
    fn wizard_form(&self, step: usize) -> ModalForm {
        let Some(w) = &self.wiz else { return ModalForm::new(A_FORM, "Connect Git or Gitea") };
        let title = |what: &str| format!("Connect Git or Gitea \u{b7} step {} of {WIZ_STEPS} \u{b7} {what}", step + 1);
        match step {
            0 => ModalForm::new(A_FORM, &title("what kind of host")).with_submit("Next").choice("Kind", &KINDS, w.spec.kind.min(KINDS.len() - 1), "").text("Name", &w.spec.name, "work, home gitea"),
            1 => ModalForm::new(A_FORM, &title("where it is")).with_submit("Next").text("Address", &w.spec.url, "https://github.com, https://git.example.org").text("Account", &w.spec.account, "your user name on the host (optional)"),
            2 => ModalForm::new(A_FORM, &title("how you sign in"))
                .with_note("A token is kept in your vault and never shown again.")
                .with_submit("Next")
                .choice("Sign in with", &["a token", "an SSH key"], w.spec.method.min(1), "")
                .secret("Token", "a personal access token")
                .text("SSH key", &w.spec.key, "the name of a key of this page"),
            IDENT_STEP => ModalForm::new(A_FORM, &title("name and email of commits"))
                .with_note("The commits this computer makes carry this name and email. Leave both empty to keep the git settings as they are.")
                .with_submit("Save")
                .text("Name", &w.ident.0, "Ada Lovelace")
                .text("Email", &w.ident.1, "ada@example.org"),
            _ => {
                // the test step (TEST_STEP): what the host's own API said, and the way on
                let s = &w.spec;
                let mut note = format!("{} ({}) at {}{}. Signed in with {}.", s.name, KINDS[s.kind.min(KINDS.len() - 1)], s.url, if s.account.is_empty() { String::new() } else { format!(" as {}", s.account) }, if s.method == 0 { "a token".to_string() } else { format!("the SSH key {}", s.key) });
                if s.url.starts_with("http://") {
                    note.push_str(" Warning: this address is plain http, so the token would cross the network unencrypted.");
                }
                let (line, label) = match &w.test {
                    WizTest::Idle | WizTest::Running => ("Asking the host's own API\u{2026}".to_string(), "Next"),
                    WizTest::Done(true, t) => (format!("The test passed: {t}"), "Next"),
                    WizTest::Done(false, t) => (format!("The test did not pass: {t}"), "Next anyway"),
                    WizTest::Unavailable(t) => (format!("Not tested: {t}"), "Next"),
                };
                note.push(' ');
                note.push_str(&line);
                ModalForm::new(A_FORM, &title("test")).with_note(&note).with_submit(label)
            }
        }
    }

    /// Put the answers of a step into what the wizard holds (what is typed is kept when the person goes back).
    fn wizard_take(&mut self, f: &ModalForm, step: usize) {
        let Some(w) = self.wiz.as_mut() else { return };
        match step {
            0 => {
                w.spec.kind = f.choice_of(0);
                w.spec.name = f.value(1);
            }
            1 => {
                w.spec.url = f.value(0);
                w.spec.account = f.value(1);
            }
            2 => {
                w.spec.method = f.choice_of(0);
                w.spec.token = f.raw(1);
                w.spec.key = f.value(2);
            }
            IDENT_STEP => {
                w.ident = (f.value(0), f.value(1));
            }
            _ => {}
        }
    }

    /// The step's own checks, in words; the first that fails is the form's red line and nothing moves.
    fn wizard_check(&self, step: usize) -> Result<(), String> {
        let Some(w) = &self.wiz else { return Ok(()) };
        let s = &w.spec;
        match step {
            0 if s.name.trim().is_empty() => Err("A connection needs a name.".into()),
            1 if s.url.trim().is_empty() => Err("Write the address of the host.".into()),
            1 if !(s.url.trim().starts_with("https://") || s.url.trim().starts_with("http://")) || s.url.contains(char::is_whitespace) => Err("Write the address with its scheme: it starts with http:// or https:// and has no spaces.".into()),
            2 if s.method == 0 && s.token.trim().is_empty() => Err("A token connection needs its token (or choose an SSH key).".into()),
            2 if s.method == 1 && s.key.trim().is_empty() => Err("Write the name of a key of this page.".into()),
            IDENT_STEP if !w.ident.1.trim().is_empty() && !w.ident.1.trim().contains('@') => Err("The email needs an @, as in ada@example.org.".into()),
            IDENT_STEP if w.ident.0.trim().is_empty() && !w.ident.1.trim().is_empty() => Err("Write the name the commits carry, or leave the email empty too.".into()),
            _ => Ok(()),
        }
    }

    /// A step was submitted: the next step, or at the last the save.
    fn wizard_submit(&mut self, mut f: ModalForm, step: usize) {
        self.wizard_take(&f, step);
        if let Err(e) = self.wizard_check(step) {
            f.set_error(Some(&e));
            self.form = Some((f, GitForm::Wizard(step)));
            return;
        }
        // the test step waits for its answer: nothing moves on while the host's API has not said
        if step == TEST_STEP && matches!(self.wiz.as_ref().map(|w| &w.test), Some(WizTest::Idle | WizTest::Running)) {
            f.set_error(Some("Wait for the test to answer."));
            self.form = Some((f, GitForm::Wizard(step)));
            return;
        }
        if step < IDENT_STEP {
            if step + 1 == TEST_STEP {
                self.wizard_start_test();
            }
            self.form = Some((self.wizard_form(step + 1), GitForm::Wizard(step + 1)));
            return;
        }
        // the fifth step: the commit identity first (when a name is given; the port may refuse, and then nothing is stored), then the connection
        let ident = self.wiz.as_ref().map(|w| w.ident.clone()).unwrap_or_default();
        if !ident.0.trim().is_empty() {
            if let Err(e) = self.port.set_commit_identity(ident.0.trim(), ident.1.trim()) {
                f.set_error(Some(&e));
                self.form = Some((f, GitForm::Wizard(step)));
                return;
            }
        }
        let Some(spec) = self.wiz.as_ref().map(|w| w.spec.clone()) else { return };
        match self.port.save_connection(&spec) {
            Ok(m) => {
                self.wizard_end();
                self.say(true, m);
                self.refresh();
            }
            Err(e) => {
                f.set_error(Some(&e));
                self.form = Some((f, GitForm::Wizard(step)));
            }
        }
    }

    fn wizard_start_test(&mut self) {
        let Some(spec) = self.wiz.as_ref().map(|w| w.spec.clone()) else { return };
        let r = self.port.start_test_spec(&spec);
        if let Some(w) = self.wiz.as_mut() {
            w.test = match r {
                Ok(_) => {
                    self.port.audit("git.connect.test.start", &format!("{} {}", spec.name, spec.url));
                    WizTest::Running
                }
                Err(e) => WizTest::Unavailable(e),
            };
        }
    }

    /// Esc: one step back (what was typed is kept), and on the first step the end of the wizard.
    fn wizard_back(&mut self, f: ModalForm, step: usize) {
        self.wizard_take(&f, step);
        if step == 0 {
            self.wizard_end();
            self.say(true, "Nothing was changed.");
            return;
        }
        // a test made on the way forward stays for the steps after it; going back over the test step asks it again
        if step <= TEST_STEP {
            if let Some(w) = self.wiz.as_mut() {
                w.test = WizTest::Idle;
            }
        }
        self.form = Some((self.wizard_form(step - 1), GitForm::Wizard(step - 1)));
    }

    /// The wizard is over (saved or cancelled): the token it held is dropped.
    fn wizard_end(&mut self) {
        if let Some(mut w) = self.wiz.take() {
            w.spec.token.clear();
        }
        if let Some((mut f, _)) = self.form.take() {
            f.clear_secrets();
        }
    }

    /// The test of the unsaved connection answered: the last step shows it.
    fn wizard_tested(&mut self, r: Result<String, String>) {
        let Some(w) = self.wiz.as_mut() else { return };
        if w.test != WizTest::Running {
            return;
        }
        w.test = match r {
            Ok(t) => WizTest::Done(true, t),
            Err(e) => WizTest::Done(false, e),
        };
        if let Some((f, GitForm::Wizard(n))) = &self.form {
            if *n == TEST_STEP {
                let _ = f;
                self.form = Some((self.wizard_form(TEST_STEP), GitForm::Wizard(TEST_STEP)));
            }
        }
    }

    /// Submit the open form; an error stays on the form, a success closes it.
    fn submit(&mut self, mut f: ModalForm, kind: GitForm) {
        if let GitForm::Wizard(step) = kind {
            self.wizard_submit(f, step);
            return;
        }
        let r: Result<String, String> = match &kind {
            GitForm::NewKey => self.port.generate(&f.value(0), &f.value(1)),
            GitForm::ImportKey => self.port.import(&f.value(0), &f.raw(1), &f.raw(2), f.choice_of(3) == 1),
            GitForm::Passphrase(id) => self.port.unlock(id, &f.raw(0), f.choice_of(1) == 1),
            GitForm::DeleteKey(id) => {
                if f.value(0) != *id {
                    Err(format!("Type {id} exactly to delete the key."))
                } else {
                    self.port.delete_key(id)
                }
            }
            GitForm::HostKey => {
                let ids = self.port.key_ids();
                let idx = f.choice_of(1);
                let key = if idx == 0 { String::new() } else { ids.get(idx - 1).cloned().unwrap_or_default() };
                self.port.set_host_key(&f.value(0), &key)
            }
            GitForm::Token => self.port.set_token(&f.value(0), &f.value(1), &f.raw(2)),
            GitForm::RemoveConn(id, name) => {
                if f.value(0) != *name {
                    Err(format!("Type {name} exactly to remove the connection."))
                } else {
                    self.port.remove_connection(id)
                }
            }
            GitForm::Wizard(_) => Err("The wizard saves on its last step.".into()),
            GitForm::Conn(id) => {
                let spec = ConnSpec { id: id.clone(), name: f.value(0), kind: f.choice_of(1), url: f.value(2), account: f.value(3), method: f.choice_of(4), token: f.raw(5), key: f.value(6) };
                self.port.save_connection(&spec)
            }
        };
        match r {
            Ok(m) => {
                f.clear_secrets();
                self.say(true, m);
                self.refresh();
            }
            Err(e) => {
                f.set_error(Some(&e));
                self.form = Some((f, kind));
            }
        }
    }

    fn start_test(&mut self) {
        let Some(GitRow::Conn { id, name, detail, .. }) = self.current() else {
            self.say(false, "Choose a connection first (Up/Down).");
            return;
        };
        if self.testing.is_some() {
            self.say(false, "A test is still running.");
            return;
        }
        match self.port.start_test(&id) {
            Ok(m) => {
                self.port.audit("git.connect.test.start", &format!("{name} {}", detail.split(" . ").next().unwrap_or("")));
                self.testing = Some(id);
                self.say(true, m);
            }
            Err(e) => self.say(false, e),
        }
    }

    fn act(&mut self, a: Act) {
        let cur = self.current();
        let choose = |what: &str| format!("Choose a {what} first (Up/Down).");
        match a {
            Act::Select(i) => {
                self.sel = i.min(self.rows.len().saturating_sub(1));
                self.qr = None;
            }
            Act::AddConn => self.open_wizard(),
            Act::Test => self.start_test(),
            Act::Edit => match cur {
                Some(GitRow::Conn { id, .. }) => self.open_form(GitForm::Conn(Some(id))),
                _ => self.say(false, choose("connection")),
            },
            Act::MakeDefault => match cur {
                Some(GitRow::Conn { id, .. }) => {
                    let r = self.port.set_default(&id);
                    self.done(r);
                }
                _ => self.say(false, choose("connection")),
            },
            Act::RemoveConn => match cur {
                Some(GitRow::Conn { id, name, .. }) => self.open_form(GitForm::RemoveConn(id, name)),
                _ => self.say(false, choose("connection")),
            },
            Act::NewKey => self.open_form(GitForm::NewKey),
            Act::ImportKey => self.open_form(GitForm::ImportKey),
            Act::CopyPublic => match cur {
                Some(GitRow::Key { public, .. }) => {
                    self.port.copy(&public);
                    self.say(true, "Copied the public key. Paste it into GitHub (Settings, SSH and GPG keys), Gitea, GitLab or the server's authorized_keys.");
                }
                _ => self.say(false, choose("key")),
            },
            Act::ShowQr => match cur {
                Some(GitRow::Key { public, .. }) => {
                    if self.qr.take().is_none() {
                        match self.port.qr_of(&public) {
                            Some(q) => self.qr = Some(q),
                            None => self.say(false, "A QR code could not be made for this key; copy the public key (c) instead."),
                        }
                    }
                }
                _ => self.say(false, choose("key")),
            },
            Act::Unlock => match cur {
                Some(GitRow::Key { id, passphrase: true, .. }) => self.open_form(GitForm::Passphrase(id)),
                Some(GitRow::Key { .. }) => self.say(true, "This key has no passphrase."),
                _ => self.say(false, choose("key")),
            },
            Act::DeleteKey => match cur {
                Some(GitRow::Key { id, .. }) => self.open_form(GitForm::DeleteKey(id)),
                _ => self.say(false, choose("key")),
            },
            Act::HostKey => self.open_form(GitForm::HostKey),
            Act::Token => self.open_form(GitForm::Token),
            Act::RemoveRule => match cur {
                Some(GitRow::Host { host, .. }) => {
                    self.ask = Some((Dialog::ask(A_ASK, "Remove the rule?", &format!("Remove the key rule and the token of {host}?"), "Remove", true), GitAsk::RemoveRule(host)));
                }
                _ => self.say(false, choose("host rule")),
            },
            Act::Forget => match cur {
                Some(GitRow::Known { host, port, .. }) => {
                    self.ask = Some((Dialog::ask(A_ASK, "Forget this host?", &format!("Forget the key of {host}? The next connection shows its fingerprint again and asks."), "Forget", true), GitAsk::Forget(host, port)));
                }
                _ => self.say(false, choose("known host")),
            },
        }
    }

    fn key(&mut self, k: UiKey) -> Flow {
        let a = match k {
            UiKey::Esc => return Flow::Back,
            UiKey::Up | UiKey::Down if !self.rows.is_empty() => {
                let n = self.rows.len();
                self.sel = if k == UiKey::Down { (self.sel + 1).min(n - 1) } else { self.sel.saturating_sub(1) };
                self.qr = None;
                return Flow::Stay;
            }
            UiKey::Up | UiKey::Down | UiKey::PageUp | UiKey::PageDown => {
                if let Some(s) = self.scroll.as_mut() {
                    s.key(k);
                }
                return Flow::Stay;
            }
            UiKey::Char('a') => Act::AddConn,
            UiKey::Char('T') => Act::Test,
            UiKey::Char('e') => Act::Edit,
            UiKey::Char('m') => Act::MakeDefault,
            UiKey::Char('R') => Act::RemoveConn,
            UiKey::Char('n') => Act::NewKey,
            UiKey::Char('i') => Act::ImportKey,
            UiKey::Char('c') => Act::CopyPublic,
            UiKey::Char('q') => Act::ShowQr,
            UiKey::Char('u') => Act::Unlock,
            UiKey::Char('d') => Act::DeleteKey,
            UiKey::Delete => match self.current() {
                Some(GitRow::Conn { .. }) => Act::RemoveConn,
                _ => Act::DeleteKey,
            },
            UiKey::Char('h') => Act::HostKey,
            UiKey::Char('t') => Act::Token,
            UiKey::Char('x') => Act::RemoveRule,
            UiKey::Char('f') => Act::Forget,
            _ => return Flow::Stay,
        };
        self.act(a);
        Flow::Stay
    }

    fn modal_event(&mut self, ev: &UiEvent) -> bool {
        if let Some((mut d, a)) = self.ask.take() {
            let r = match ev {
                UiEvent::Key(k) => d.key(*k),
                UiEvent::Action(x) if d.owns(*x) => d.action(*x),
                // a long message scrolls like any body: the wheel, a trackpad, a finger and the bar
                UiEvent::Wheel(n) => {
                    d.wheel(*n);
                    DialogEvent::None
                }
                UiEvent::Gesture(g) => {
                    d.gesture(g);
                    DialogEvent::None
                }
                UiEvent::Pointer(p) => {
                    d.pointer(p);
                    DialogEvent::None
                }
                _ => DialogEvent::None,
            };
            match r {
                DialogEvent::Answer(ans) if ans == "confirm" => match a {
                    GitAsk::RemoveRule(h) => {
                        let r = self.port.remove_host_rule(&h);
                        self.done(r);
                    }
                    GitAsk::Forget(h, p) => {
                        let r = self.port.forget_known(&h, p);
                        if r.is_ok() {
                            self.port.audit("git.host.forget", &format!("{h}:{p}"));
                        }
                        self.done(r);
                    }
                },
                DialogEvent::Answer(_) | DialogEvent::Cancel => {}
                DialogEvent::None | DialogEvent::Button(_) => self.ask = Some((d, a)),
            }
            return true;
        }
        if let Some((mut f, kind)) = self.form.take() {
            let r = match ev {
                UiEvent::Key(k) => f.key(*k),
                UiEvent::Text(t) => f.text_in(t),
                UiEvent::Wheel(n) => {
                    f.wheel(*n);
                    iyakki_ui_sdk::modalform::FormEvent::None
                }
                UiEvent::Action(x) if f.owns(*x) => f.action(*x),
                _ => FormEvent::None,
            };
            match r {
                FormEvent::Submit => self.submit(f, kind),
                FormEvent::Cancel => {
                    if let GitForm::Wizard(step) = kind {
                        self.wizard_back(f, step);
                    } else {
                        f.clear_secrets();
                        self.say(true, "Nothing was changed.");
                    }
                }
                _ => self.form = Some((f, kind)),
            }
            return true;
        }
        false
    }

    fn reg(&mut self, a: Act) -> u32 {
        self.acts.push(a);
        A_DYN + (self.acts.len() as u32 - 1)
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let gap = ink.m.gap(Space::Md);
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        for l in [
            "Connections: a git host you use (GitHub, GitLab, a Gitea or Forgejo server, any other) with how you sign in, tested against the host's own API. The AI IDE offers the same list to connect a project. Tokens live in your vault and are never shown again.",
            "Keys for git over SSH are made here or imported, and kept encrypted in your vault. The private half is never shown and never written to a file: git gets it from a small key service in memory only while a clone, fetch or pull runs, and every use is logged (host and key name).",
            "Add the public half to the git site once. A new host's fingerprint is shown and confirmed before the first connection; a changed host key is refused.",
        ] {
            y = ink.para(c, 0.0, y, w, l, TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
        let mut b: Vec<(String, u32, bool)> = Vec::new();
        for (label, a, primary) in [
            ("Add connection", Act::AddConn, true),
            ("Test", Act::Test, false),
            ("Edit", Act::Edit, false),
            ("Make default", Act::MakeDefault, false),
            ("Remove connection", Act::RemoveConn, false),
            ("Generate key", Act::NewKey, false),
            ("Import key", Act::ImportKey, false),
            ("Copy public key", Act::CopyPublic, false),
            ("QR of public key", Act::ShowQr, false),
            ("Unlock", Act::Unlock, false),
            ("Delete key", Act::DeleteKey, false),
            ("Host to key", Act::HostKey, true),
            ("Token", Act::Token, false),
            ("Remove rule", Act::RemoveRule, false),
            ("Forget host", Act::Forget, false),
        ] {
            let id = self.reg(a);
            b.push((label.into(), id, primary));
        }
        y = ink.buttons(c, 0.0, y, w, &b) + gap;
        if self.rows.is_empty() {
            return ink.para(c, 0.0, y, w, "No connections or keys yet. Press a to connect Git or Gitea, n to make an SSH key, or i to import one you already use.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        let sel = self.sel.min(self.rows.len() - 1);
        let rows = self.rows.clone();
        for (i, r) in rows.iter().enumerate() {
            let id = self.reg(Act::Select(i));
            y = ink.pick(c, 0.0, y, w, &r.label(), i == sel, id);
            let detail = match r {
                GitRow::Conn { detail, tested, default, .. } => format!("{detail} . {}{}", match tested { Some(true) => "tested ok", Some(false) => "last test failed", None => "not tested yet (T)" }, if *default { " . default" } else { "" }),
                GitRow::Key { fingerprint, used_by, passphrase, remembered, .. } => format!("{fingerprint} . {}{}", if used_by.is_empty() { "not used by any host".to_string() } else { format!("used for {}", used_by.join(", ")) }, if *passphrase { if *remembered { " . passphrase in vault" } else { " . passphrase asked" } } else { "" }),
                GitRow::Host { what, .. } => what.clone(),
                GitRow::Known { kind, fingerprint, .. } => format!("{kind} {fingerprint}"),
            };
            y = ink.line(c, ink.m.gap(Space::Md), y, w - ink.m.gap(Space::Md), &detail, Tone::Muted, TextStyle::Regular);
            if i == sel {
                match r {
                    GitRow::Key { id, public, short, .. } => {
                        y = ink.para(c, 0.0, y, w, &format!("Public key of {id} (add this to the git site)"), TypeRole::Small, Tone::Text, TextStyle::Bold);
                        y = ink.para(c, 0.0, y, w, public, TypeRole::Small, Tone::Good, TextStyle::Mono);
                        y = ink.para(c, 0.0, y, w, &format!("short form: {short}   .   press c to copy, q for a QR code"), TypeRole::Small, Tone::Muted, TextStyle::Regular);
                        if let Some(q) = &self.qr {
                            y = ink.qr(c, 0.0, y, w, q, "QR code of the public key");
                        }
                    }
                    GitRow::Conn { notes, .. } => {
                        for n in notes {
                            y = ink.para(c, 0.0, y, w, n, TypeRole::Small, Tone::Muted, TextStyle::Regular);
                        }
                    }
                    _ => {}
                }
            }
        }
        y
    }
}

impl SettingsPanel for GitPanel {
    fn id(&self) -> &'static str {
        "gitkeys"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["git"]
    }
    fn title(&self) -> String {
        "Git and SSH keys".into()
    }
    fn area(&self) -> &'static str {
        AREA
    }
    fn group(&self) -> &'static str {
        GROUP
    }
    fn keywords(&self) -> &'static str {
        KEYWORDS
    }
    fn gate(&self) -> Gate {
        // the old page was listed for accounts allowed the AI IDE: that is the host's policy test, not a role
        Gate::EVERYONE
    }
    fn port(&self) -> &'static str {
        "GitKeysPort"
    }
    fn summary(&self) -> Option<String> {
        let rows = self.port.rows();
        let keys = rows.iter().filter(|r| matches!(r, GitRow::Key { .. })).count();
        let conns = rows.iter().filter(|r| matches!(r, GitRow::Conn { .. })).count();
        Some(format!("{conns} connection(s), {keys} SSH key(s)"))
    }
    fn deep_links(&self) -> &'static [&'static str] {
        &["git:add"]
    }
    fn open_item(&mut self, item: &str) {
        if item == "git:add" {
            self.open_wizard();
        }
    }
    fn take_open(&mut self) -> Option<Open> {
        self.open.take()
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        // the old page had no chat tool of its own for keys (the AI IDE reads the list through the git service); nothing is added here
        Vec::new()
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        if let UiEvent::Tick = ev {
            if let Some((id, r)) = self.port.poll_test() {
                if id.is_empty() && self.wiz.is_some() {
                    self.wizard_tested(r);
                    return Flow::Stay;
                }
                if self.testing.as_deref() == Some(id.as_str()) {
                    self.testing = None;
                }
                let ok = r.is_ok();
                self.say(ok, r.unwrap_or_else(|e| e));
                self.refresh();
            }
            let now = cx.now_ms;
            if self.last_read.is_none_or(|t| now.saturating_sub(t) >= REFRESH_MS) {
                self.last_read = Some(now);
                self.refresh();
            }
            return Flow::Stay;
        }
        if self.modal_event(ev) {
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(k) => return self.key(*k),
            UiEvent::Action(a) => {
                let a = *a;
                if self.scroll.as_ref().is_some_and(|s| s.owns(a)) {
                    if let Some(s) = self.scroll.as_mut() {
                        s.action(a);
                    }
                } else if a >= A_DYN {
                    if let Some(act) = self.acts.get((a - A_DYN) as usize).copied() {
                        self.act(act);
                    }
                }
            }
            other => {
                if let Some(s) = self.scroll.as_mut() {
                    s.event(other);
                }
            }
        }
        Flow::Stay
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = canvas.size();
        let th = *cx.colors();
        let m = cx.metrics();
        let ink = Ink { th: &th, m: &m };
        let g = m.gutter();
        self.acts.clear();
        let area = Rect::new(g, 0.0, (w - 2.0 * g).max(0.0), h);
        let mut sc = self.scroll.take().unwrap_or_else(|| ScrollArea::new(A_SCROLL));
        sc.draw(canvas, &th, &m, area, &mut |c, v| self.body(c, ink, v.w));
        self.scroll = Some(sc);
        let full = Rect::new(0.0, 0.0, w, h);
        if let Some((d, _)) = &self.ask {
            d.draw(canvas, &th, &m, full);
        }
        if let Some((f, _)) = &self.form {
            f.draw(canvas, &th, &m, full);
        }
    }
}
