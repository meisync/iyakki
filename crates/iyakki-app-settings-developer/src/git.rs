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
//! Esc goes back one step and ends the wizard on the first; nothing is stored, no token kept, until the Save. The first step also offers "Gitea on this computer's cluster": it ends
//! the wizard and opens Platform services (the list of the cluster's Gitea instances inside the wizard is not here; pinning the certificate the host showed neither). Editing a connection is still one form (`ConnSpec`).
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
use iyakki_ui_sdk::toolargs::Args;

use crate::draw::{Ink, Tone};
use iyakki_settings_panel::cards::{self as cards, CardSpec, Ink as CInk, Tone as CTone};
use iyakki_settings_panel::rows::{self, Control as CControl, Group, Row as SRow};
use iyakki_ui_sdk::cards::Tone as BadgeTone;
use crate::ports::{host_and_port, CertView, ClusterInstance, ConnSpec, GitKeysPort, GitRow, Pin};
use crate::{AREA, GROUP};

/// The words the search finds the page by (the old page's).
pub const KEYWORDS: &str = "git ssh key keys ed25519 github gitlab gitea clone repository repositories token deploy key known hosts fingerprint public key qr passphrase agent";

const A_SCROLL: u32 = 100;
const A_FORM: u32 = 2000;
const A_ASK: u32 = 2100;
const A_DYN: u32 = 3000;
const REFRESH_MS: u64 = 1000;
const KINDS: [&str; 4] = ["GitHub", "GitLab", "Gitea or Forgejo", "Another git server"];
/// F-SDK-7804: the wizard's first step also offers this row (index `KINDS.len()`): the Gitea of this computer's cluster is installed and found in Platform services.
const WIZ_KINDS: [&str; 5] = ["GitHub", "GitLab", "Gitea or Forgejo", "Another git server", "Gitea on this computer's cluster"];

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
    /// F-SDK-7804: the cluster's Gitea instances the second step lists (empty: the ordinary steps) and the one chosen. A cluster connection has three steps: the kind and
    /// name, the instance, the commits; its token is the one in the vault, so nothing is typed and no test is asked here (the card's Test does it after saving).
    instances: Vec<ClusterInstance>,
    chosen: usize,
    /// D-FABLE-10: the certificate the server showed after a test that did not pass over https (what the person may look at and trust on purpose).
    cert: Option<CertView>,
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
    /// D-FABLE-10: trust this one certificate of this one host and port.
    PinCert(CertView),
}

/// What a button of a row's card does (the old action of the same name).
#[derive(Clone, Copy, Debug)]
enum Verb {
    Test,
    Edit,
    MakeDefault,
    RemoveConn,
    CopyPublic,
    ShowQr,
    Unlock,
    DeleteKey,
    Token,
    RemoveRule,
    Forget,
}

#[derive(Clone, Copy, Debug)]
enum Act {
    Select(usize),
    /// A button of the card of row `i`: the row is chosen, then the old action runs.
    On(usize, Verb),
    Menu(usize),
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
    /// KI-4000: a row the person chose (a click or an arrow key); the cursor resting on the first row is not a choice to delete.
    picked: bool,
    menu: Option<usize>,
    scroll: Option<ScrollArea>,
    acts: Vec<Act>,
    form: Option<(ModalForm, GitForm)>,
    /// The file chooser a Browse button of a path field opens (the shared SDK chooser, over the person's files the host gave).
    pick: iyakki_settings_panel::pick::Pick,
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
        GitPanel { port, rows, sel: 0, picked: false, menu: None, scroll: Some(ScrollArea::new(A_SCROLL)), acts: Vec::new(), form: None, pick: Default::default(), wiz: None, ask: None, status: None, testing: None, open: None, last_read: None, qr: None }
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
        let before = self.rows.len();
        self.rows = self.port.rows();
        if self.rows.len() != before {
            self.picked = false;
        }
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
        self.wiz = Some(Wizard { spec: ConnSpec { id: None, name: String::new(), kind: 0, url: String::new(), account: String::new(), method: 0, token: String::new(), key: String::new(), pin: None }, test: WizTest::Idle, ident: (String::new(), String::new()), instances: Vec::new(), chosen: 0, cert: None });
        self.form = Some((self.wizard_form(0), GitForm::Wizard(0)));
    }

    /// The form of a step, filled from what the wizard holds.
    fn wizard_form(&self, step: usize) -> ModalForm {
        let Some(w) = &self.wiz else { return ModalForm::new(A_FORM, "Connect Git or Gitea") };
        let cluster = !w.instances.is_empty();
        let title = |what: &str| {
            // a cluster connection has three steps: the kind, the instance, the commits
            let (n, of) = if cluster { (match step { 0 => 1, 1 => 2, _ => 3 }, 3) } else { (step + 1, WIZ_STEPS) };
            format!("Connect Git or Gitea \u{b7} step {n} of {of} \u{b7} {what}")
        };
        match step {
            1 if cluster => {
                let labels: Vec<String> = w.instances.iter().map(|i| if i.problem.is_empty() { format!("{} \u{b7} {}", i.title, i.url) } else { format!("{} \u{b7} {}", i.title, i.problem) }).collect();
                let view: Vec<&str> = labels.iter().map(String::as_str).collect();
                ModalForm::new(A_FORM, &title("which Gitea of your cluster"))
                    .with_note("These are the Gitea servers installed on this computer's cluster. Its token is already in your vault, so none is typed here.")
                    .with_submit("Next")
                    .choice("Gitea", &view, w.chosen.min(view.len().saturating_sub(1)), "")
            }
            0 => ModalForm::new(A_FORM, &title("what kind of host")).with_submit("Next").choice("Kind", &WIZ_KINDS, w.spec.kind.min(WIZ_KINDS.len() - 1), "").text("Name", &w.spec.name, "work, home gitea"),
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
                if let Some(p) = &s.pin {
                    note.push_str(&format!(" You trusted the certificate {} for {}:{} only; a different certificate there is refused.", p.fingerprint, p.host, p.port));
                } else if let Some(c) = &w.cert {
                    note.push_str(&format!(" This computer does not trust the certificate of {}:{} (fingerprint {}). Compare it with the one the server's owner gives you; to trust exactly this certificate for this host and port, ask for it with the t key on this step, or go back and fix the address.", c.host, c.port, c.fingerprint));
                }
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
            1 if !w.instances.is_empty() => {
                w.chosen = f.choice_of(0);
            }
            1 => {
                w.spec.url = f.value(0);
                w.spec.account = f.value(1);
                // a pin is for one host and port: another address drops it
                if let (Some(p), Some((h, po))) = (&w.spec.pin, host_and_port(&w.spec.url)) {
                    if (p.host.as_str(), p.port) != (h.as_str(), po) {
                        w.spec.pin = None;
                    }
                } else if host_and_port(&w.spec.url).is_none() {
                    w.spec.pin = None;
                }
                w.cert = None;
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
            1 if !w.instances.is_empty() => match w.instances.get(w.chosen) {
                Some(i) if !i.problem.is_empty() => Err(format!("{} cannot be used yet: {}.", i.title, i.problem)),
                Some(_) => Ok(()),
                None => Err("Choose a Gitea of your cluster.".into()),
            },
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
        // the Platform services shortcut: nothing is stored or tested, the wizard ends and the page that installs and lists the Gitea of the cluster opens
        if step == 0 && self.wiz.as_ref().is_some_and(|w| w.spec.kind == KINDS.len()) {
            // F-SDK-7804: when the port lists the cluster's Gitea instances, the wizard's second step is that list
            let list = self.port.cluster_instances();
            if !list.is_empty() {
                if let Err(e) = self.wizard_check(0) {
                    f.set_error(Some(&e));
                    self.form = Some((f, GitForm::Wizard(0)));
                    return;
                }
                if let Some(w) = self.wiz.as_mut() {
                    w.instances = list;
                    w.chosen = 0;
                }
                self.form = Some((self.wizard_form(1), GitForm::Wizard(1)));
                return;
            }
            self.wizard_end();
            self.open = Some(Open::Tab("platform".into()));
            self.say(true, "Install or find the Gitea of this computer's cluster in Platform services, then connect it with Add connection.");
            return;
        }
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
        // a cluster connection goes from its instance straight to the commits: the token is the vault's and the card's Test asks the host after saving
        if step == 1 && self.wiz.as_ref().is_some_and(|w| !w.instances.is_empty()) {
            self.form = Some((self.wizard_form(IDENT_STEP), GitForm::Wizard(IDENT_STEP)));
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
        let saved = match self.wiz.as_ref().and_then(|w| (!w.instances.is_empty()).then(|| w.instances.get(w.chosen).map(|i| i.instance.clone()))) {
            Some(Some(id)) => self.port.save_cluster_connection(&id, spec.name.trim()),
            Some(None) => Err("Choose a Gitea of your cluster.".into()),
            None => self.port.save_connection(&spec),
        };
        match saved {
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
        // a cluster connection has no steps 3 and 4: the commits step goes back to the instances
        let back = if step == IDENT_STEP && self.wiz.as_ref().is_some_and(|w| !w.instances.is_empty()) { 1 } else { step - 1 };
        if back == 0 {
            // the first step lists the plain kinds again
            if let Some(w) = self.wiz.as_mut() {
                w.instances.clear();
            }
        }
        self.form = Some((self.wizard_form(back), GitForm::Wizard(back)));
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
        let failed = r.is_err();
        w.test = match r {
            Ok(t) => WizTest::Done(true, t),
            Err(e) => WizTest::Done(false, e),
        };
        // a test that failed over https: look at the certificate the server shows (looking trusts nothing)
        if failed && w.spec.pin.is_none() && w.spec.url.trim().starts_with("https://") {
            w.cert = self.port.peer_certificate(w.spec.url.trim()).ok();
        }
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
                let spec = ConnSpec { id: id.clone(), name: f.value(0), kind: f.choice_of(1), url: f.value(2), account: f.value(3), method: f.choice_of(4), token: f.raw(5), key: f.value(6), pin: None };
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
            self.say(false, "Choose a connection first.");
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

    /// The connection a name (or its id) means; the words of the refusal list the connections there are.
    fn find_conn(&self, name: Option<&str>, names: &str) -> Result<(String, String, String), String> {
        let n = name.ok_or("Say the name of the connection.")?.trim().to_string();
        let found = self.rows.iter().find_map(|r| match r {
            GitRow::Conn { id, name: nm, detail, .. } if nm.eq_ignore_ascii_case(&n) || id.eq_ignore_ascii_case(&n) => Some((id.clone(), nm.clone(), detail.clone())),
            _ => None,
        });
        found.ok_or_else(|| format!("There is no connection called {n}. The connections are {}.", if names.is_empty() { "none" } else { names }))
    }

    /// The SSH key a name means; the refusal lists the keys there are.
    fn find_key(&self, name: Option<&str>) -> Result<String, String> {
        let n = name.ok_or("Say the name of the key.")?.trim().to_string();
        let ids: Vec<String> = self.rows.iter().filter_map(|r| if let GitRow::Key { id, .. } = r { Some(id.clone()) } else { None }).collect();
        if ids.iter().any(|k| *k == n) {
            return Ok(n);
        }
        Err(format!("There is no key called {n}. The keys are {}.", if ids.is_empty() { "none".to_string() } else { ids.join(", ") }))
    }

    fn act(&mut self, a: Act) {
        let cur = self.current();
        let choose = |what: &str| format!("Choose a {what} first.");
        match a {
            Act::Select(i) => {
                self.picked = true;
                self.sel = i.min(self.rows.len().saturating_sub(1));
                self.qr = None;
            }
            Act::Menu(i) => self.menu = if self.menu == Some(i) { None } else { Some(i) },
            Act::On(i, v) => {
                self.picked = true;
                self.sel = i.min(self.rows.len().saturating_sub(1));
                self.qr = None;
                self.menu = None;
                self.act(match v {
                    Verb::Test => Act::Test,
                    Verb::Edit => Act::Edit,
                    Verb::MakeDefault => Act::MakeDefault,
                    Verb::RemoveConn => Act::RemoveConn,
                    Verb::CopyPublic => Act::CopyPublic,
                    Verb::ShowQr => Act::ShowQr,
                    Verb::Unlock => Act::Unlock,
                    Verb::DeleteKey => Act::DeleteKey,
                    Verb::Token => Act::Token,
                    Verb::RemoveRule => Act::RemoveRule,
                    Verb::Forget => Act::Forget,
                });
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
                Some(GitRow::Key { id, .. }) if self.picked => self.open_form(GitForm::DeleteKey(id)),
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
            UiKey::Esc => return if self.menu.take().is_some() { Flow::Stay } else { Flow::Back },
            UiKey::Up | UiKey::Down if !self.rows.is_empty() => {
                let n = self.rows.len();
                self.picked = true;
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
                    GitAsk::PinCert(c) => {
                        if let Some(w) = self.wiz.as_mut() {
                            w.spec.pin = Some(Pin { host: c.host.clone(), port: c.port, fingerprint: c.fingerprint.clone() });
                            self.port.audit("git.pin", &format!("{}:{} {}", c.host, c.port, c.fingerprint));
                            self.form = Some((self.wizard_form(TEST_STEP), GitForm::Wizard(TEST_STEP)));
                        }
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
        if self.pick.active() {
            if let iyakki_settings_panel::pick::PickOut::Chosen(i, path) = self.pick.feed(ev) {
                if let Some((f, _)) = self.form.as_mut() {
                    f.set_value(i, &path);
                }
            }
            return true;
        }
        if let Some((f, kind)) = self.form.take() {
            // D-FABLE-10: on the test step, `t` asks whether to trust the certificate the server showed (a hard-ask card; nothing is pinned without a yes)
            if let (UiEvent::Key(UiKey::Char('t')), GitForm::Wizard(TEST_STEP)) = (ev, &kind) {
                if let Some(c) = self.wiz.as_ref().and_then(|w| w.cert.clone()).filter(|_| self.wiz.as_ref().is_some_and(|w| w.spec.pin.is_none())) {
                    let msg = format!("Trust the certificate of {}:{}? Its fingerprint is {}. Nobody else checks it: only say yes if you know this is the server you mean. It is trusted for this host and port only, and a different certificate there is refused later.", c.host, c.port, c.fingerprint);
                    self.ask = Some((Dialog::ask(A_ASK, "Trust this certificate?", &msg, "Yes, trust it", true), GitAsk::PinCert(c)));
                }
                self.form = Some((f, kind));
                return true;
            }
            let mut f = f;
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
                FormEvent::Browse(i) => {
                    // the shared chooser when the host gave the person's files; else the field stays a typed path
                    self.pick.begin(&f.label_of(i), &f.value(i), i);
                    self.form = Some((f, kind));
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
        let ci = CInk { th: ink.th, m: ink.m };
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        y = ink.para(c, 0.0, y, w, "Git hosts you connect to and the SSH keys for git over SSH, kept encrypted in your vault. A private key is never shown or written to a file.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        let add = vec![
            SRow::new("Add connection", "A git host (GitHub, GitLab, Gitea, Forgejo, other) and how you sign in.", CControl::Chevron, self.reg(Act::AddConn)),
            SRow::new("Generate key", "A new SSH key in your vault.", CControl::Chevron, self.reg(Act::NewKey)),
            SRow::new("Import key", "Bring in a key you already use.", CControl::Chevron, self.reg(Act::ImportKey)),
            SRow::new("Host to key", "Say which key a git host uses.", CControl::Chevron, self.reg(Act::HostKey)),
        ];
        y = rows::draw(ci, c, 0.0, y, w, &Group::new("Add", add));
        if self.rows.is_empty() {
            return ink.para(c, 0.0, y, w, "No connections or keys yet. Choose Add connection to connect Git or Gitea, or Import key to bring in a key you already use.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        let sel = self.sel.min(self.rows.len() - 1);
        let rows_ = self.rows.clone();
        for (i, r) in rows_.iter().enumerate() {
            let body = self.reg(Act::Select(i));
            let menu = self.reg(Act::Menu(i));
            let on = |v: Verb, s: &mut Self| s.reg(Act::On(i, v));
            let (name, badges, state, tone, buttons, menu_items, details): (String, Vec<(String, BadgeTone)>, String, CTone, Vec<(String, u32, bool)>, Vec<(String, u32, bool)>, Vec<(String, CTone)>) = match r {
                GitRow::Conn { name, detail, tested, default, notes, .. } => {
                    let mut b = vec![("connection".to_string(), BadgeTone::Neutral)];
                    if *default {
                        b.push(("default".into(), BadgeTone::Accent));
                    }
                    let (t, tone) = match tested {
                        Some(true) => ("Tested ok", CTone::Good),
                        Some(false) => ("Last test failed", CTone::Bad),
                        None => ("Not tested yet", CTone::Muted),
                    };
                    let mut m = vec![("Edit".to_string(), on(Verb::Edit, self), false)];
                    if !*default {
                        m.push(("Make default".to_string(), on(Verb::MakeDefault, self), false));
                    }
                    m.push(("Remove connection".to_string(), on(Verb::RemoveConn, self), true));
                    (name.clone(), b, format!("{t}. {detail}"), tone, vec![("Test".to_string(), on(Verb::Test, self), true)], m, notes.iter().map(|n| (n.clone(), CTone::Muted)).collect())
                }
                GitRow::Key { id, fingerprint, public, short, passphrase, remembered, used_by } => {
                    let used = if used_by.is_empty() { "not used by any host".to_string() } else { format!("used for {}", used_by.join(", ")) };
                    let lock = if *passphrase && !*remembered { " . locked (needs its passphrase)" } else { "" };
                    let mut m = vec![("QR of public key".to_string(), on(Verb::ShowQr, self), false)];
                    if *passphrase {
                        m.push(("Unlock".to_string(), on(Verb::Unlock, self), false));
                    }
                    m.push(("Delete key".to_string(), on(Verb::DeleteKey, self), true));
                    (id.clone(), vec![("SSH key".to_string(), BadgeTone::Neutral)], format!("{fingerprint} . {used}{lock}"), CTone::Muted, vec![("Copy public key".to_string(), on(Verb::CopyPublic, self), true)], m, vec![("Public key (add this to the git site)".to_string(), CTone::Text), (public.clone(), CTone::Good), (format!("Short form: {short}"), CTone::Muted)])
                }
                GitRow::Host { host, what, .. } => (host.clone(), vec![("host rule".to_string(), BadgeTone::Neutral)], what.clone(), CTone::Muted, Vec::new(), vec![("Token".to_string(), on(Verb::Token, self), false), ("Remove rule".to_string(), on(Verb::RemoveRule, self), true)], Vec::new()),
                GitRow::Known { host, port, kind, fingerprint } => (format!("trusted {}", if *port == 22 { host.clone() } else { format!("{host}:{port}") }), vec![("trusted host".to_string(), BadgeTone::Neutral)], format!("{kind} {fingerprint}"), CTone::Muted, Vec::new(), vec![("Forget host".to_string(), on(Verb::Forget, self), true)], Vec::new()),
            };
            let spec = CardSpec { name, badges, state, tone, switch: None, body, buttons, menu, menu_items, menu_open: self.menu == Some(i), expanded: i == sel, focused: i == sel, details, progress: None };
            y = cards::draw(ci, c, 0.0, y, w, &spec);
            if i == sel {
                if let (GitRow::Key { .. }, Some(q)) = (r, &self.qr) {
                    y = ink.qr(c, 0.0, y, w, q, "QR code of the public key");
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
        let none = r#"{"type":"object","properties":{}}"#;
        let name = r#"{"type":"object","properties":{"name":{"type":"string"}},"required":["name"]}"#;
        let host = r#"{"type":"object","properties":{"host":{"type":"string"}},"required":["host"]}"#;
        let generate = r#"{"type":"object","properties":{"name":{"type":"string"},"comment":{"type":"string"}},"required":["name"]}"#;
        let cluster = r#"{"type":"object","properties":{"instance":{"type":"string"},"name":{"type":"string"}},"required":["instance","name"]}"#;
        let host_key = r#"{"type":"object","properties":{"host":{"type":"string"},"key":{"type":"string"}},"required":["host"]}"#;
        let forget = r#"{"type":"object","properties":{"host":{"type":"string"},"port":{"type":"integer"}},"required":["host"]}"#;
        vec![
            ToolSpec::new("git_connections_status", "List the git connections (name, address, default, tested or not), the SSH keys in the vault (name, fingerprint, which connections use them), the host rules and the trusted hosts. Never a private key or a token.", none, false),
            ToolSpec::new("git_key_public", "The public half of each SSH key, for adding to a git host. Changes nothing.", none, false),
            ToolSpec::new("git_connection_test", "Test a git connection by name: the host's own API is asked with the saved sign-in. Starts the test and says so; the answer shows on the page.", name, false),
            ToolSpec::new("git_key_generate", "Make a new SSH key (ed25519) in the vault under a name. The person approves a card first.", generate, true),
            ToolSpec::new("git_key_delete", "Delete an SSH key from the vault by its name. The person approves a card first.", name, true),
            ToolSpec::new("git_host_key_set", "Say which SSH key a git host uses (an empty key removes the rule). The person approves a card first.", host_key, true),
            ToolSpec::new("git_host_rule_remove", "Remove the key rule and the token of a git host. The person approves a card first.", host, true),
            ToolSpec::new("git_known_forget", "Forget the trusted key of a host, so the next connection shows its fingerprint again and asks. The person approves a card first.", forget, true),
            ToolSpec::new("git_connection_default", "Make a git connection the default. The person approves a card first.", name, true),
            ToolSpec::new("git_connection_remove", "Remove a git connection by name (its token is deleted from the vault). The person approves a card first.", name, true),
            ToolSpec::new("git_token_set", "Save a token for a git host. The token is typed on the page, never in chat, so this tool says where to type it and changes nothing.", none, false),
            ToolSpec::new("git_key_import", "Import an SSH key. The key is pasted or chosen on the page, never in chat, so this tool says where and changes nothing.", none, false),
            ToolSpec::new("git_key_passphrase", "Unlock an SSH key with its passphrase. The passphrase is typed on the page, never in chat, so this tool says where and changes nothing.", none, false),
            ToolSpec::new("git_cluster_gitea_status", "List the Gitea servers installed on this computer's cluster (instance id, title, address, and why one cannot be used yet). Changes nothing; no token is shown.", none, false),
            ToolSpec::new("git_cluster_gitea_connect", "Connect a Gitea of this computer's cluster by its instance id under a name, with the token its record keeps in the vault (nothing is typed in chat). The person approves a card first.", cluster, true),
            ToolSpec::new("git_connection_save", "Add or edit a git connection. The form (address, sign-in, token) is filled in on the page, so this tool says where and changes nothing.", none, false),
        ]
    }

    fn runs_tools(&self) -> bool {
        true
    }

    /// F-SDK-2900: the page's lists as readings, and its changes through the port's own calls with the page's words. A name is checked against the rows
    /// the page shows; the approval card is the person's confirmation that the page asks for by typing the name. Secrets are never taken in chat.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        self.refresh();
        let a = Args::parse(args_json)?;
        let conn_names = || self.rows.iter().filter_map(|r| if let GitRow::Conn { name, .. } = r { Some(name.clone()) } else { None }).collect::<Vec<_>>().join(", ");
        match tool {
            "git_connections_status" => {
                let conns: Vec<String> = self
                    .rows
                    .iter()
                    .filter_map(|r| match r {
                        GitRow::Conn { name, detail, tested, default, .. } => Some(format!(
                            "{name} ({}){}{}",
                            detail.replace(" . ", ", "),
                            if *default { ", the default" } else { "" },
                            match tested {
                                Some(true) => ", tested and working",
                                Some(false) => ", the last test failed",
                                None => "",
                            }
                        )),
                        _ => None,
                    })
                    .collect();
                let keys: Vec<String> = self
                    .rows
                    .iter()
                    .filter_map(|r| match r {
                        GitRow::Key { id, fingerprint, passphrase, remembered, used_by, .. } => Some(format!(
                            "{id} ({fingerprint}, {}{})",
                            if *passphrase { if *remembered { "passphrase kept for this session" } else { "asks for its passphrase" } } else { "no passphrase" },
                            if used_by.is_empty() { String::new() } else { format!(", used by {}", used_by.join(", ")) }
                        )),
                        _ => None,
                    })
                    .collect();
                let rules: Vec<String> = self.rows.iter().filter_map(|r| if let GitRow::Host { host, what, .. } = r { Some(format!("{host} ({what})")) } else { None }).collect();
                let known: Vec<String> = self.rows.iter().filter_map(|r| if let GitRow::Known { host, port, fingerprint, .. } = r { Some(format!("{host}:{port} ({fingerprint})")) } else { None }).collect();
                let list = |v: Vec<String>| if v.is_empty() { "none".to_string() } else { v.join("; ") };
                Ok(format!("Connections: {}. Keys: {}. Host rules: {}. Trusted hosts: {}.", list(conns), list(keys), list(rules), list(known)))
            }
            "git_key_public" => {
                let keys: Vec<String> = self.rows.iter().filter_map(|r| if let GitRow::Key { id, public, .. } = r { Some(format!("{id}: {public}")) } else { None }).collect();
                Ok(if keys.is_empty() { "There are no SSH keys yet.".to_string() } else { keys.join("\n") })
            }
            "git_connection_test" => {
                let (id, name, detail) = self.find_conn(a.str("name"), &conn_names())?;
                if self.testing.is_some() {
                    return Err("A test is still running.".into());
                }
                let said = self.port.start_test(&id)?;
                self.port.audit("git.connect.test.start", &format!("{name} {}", detail.split(" . ").next().unwrap_or("")));
                self.testing = Some(id);
                self.say(true, said.clone());
                Ok(said)
            }
            "git_key_generate" => {
                let name = a.str("name").ok_or("Say the name of the new key.")?.trim().to_string();
                let comment = a.str("comment").map(str::to_string).unwrap_or_else(|| "me@iyakki".to_string());
                let r = self.port.generate(&name, &comment);
                self.done(r.clone());
                r
            }
            "git_key_delete" => {
                let id = self.find_key(a.str("name"))?;
                let r = self.port.delete_key(&id);
                self.done(r.clone());
                r
            }
            "git_host_key_set" => {
                let host = a.str("host").ok_or("Say the host, for example github.com.")?.trim().to_string();
                let key = a.str("key").unwrap_or("").trim().to_string();
                if !key.is_empty() {
                    self.find_key(Some(&key))?;
                }
                let r = self.port.set_host_key(&host, &key);
                self.done(r.clone());
                r
            }
            "git_host_rule_remove" => {
                let host = a.str("host").ok_or("Say the host.")?.trim().to_string();
                if !self.rows.iter().any(|r| matches!(r, GitRow::Host { host: h, .. } if *h == host)) {
                    return Err(format!("There is no key rule for {host}."));
                }
                let r = self.port.remove_host_rule(&host);
                self.done(r.clone());
                r
            }
            "git_known_forget" => {
                let host = a.str("host").ok_or("Say the host.")?.trim().to_string();
                let port = a.uint("port").unwrap_or(22) as u16;
                if !self.rows.iter().any(|r| matches!(r, GitRow::Known { host: h, port: p, .. } if *h == host && *p == port)) {
                    return Err(format!("{host} is not among the trusted hosts."));
                }
                let r = self.port.forget_known(&host, port);
                self.done(r.clone());
                r
            }
            "git_connection_default" => {
                let (id, _, _) = self.find_conn(a.str("name"), &conn_names())?;
                let r = self.port.set_default(&id);
                self.done(r.clone());
                r
            }
            "git_connection_remove" => {
                let (id, _, _) = self.find_conn(a.str("name"), &conn_names())?;
                let r = self.port.remove_connection(&id);
                self.done(r.clone());
                r
            }
            "git_cluster_gitea_status" => {
                let list = self.port.cluster_instances();
                if list.is_empty() {
                    return Ok("No Gitea of this computer's cluster is installed or found. Install one in Platform services.".into());
                }
                Ok(list.iter().map(|i| if i.problem.is_empty() { format!("{}: {} at {}", i.instance, i.title, i.url) } else { format!("{}: {}, cannot be used yet: {}", i.instance, i.title, i.problem) }).collect::<Vec<_>>().join("\n"))
            }
            "git_cluster_gitea_connect" => {
                let list = self.port.cluster_instances();
                let ids = list.iter().map(|i| i.instance.clone()).collect::<Vec<_>>().join(", ");
                let id = a.str("instance").ok_or("Say the instance id of the Gitea (see git_cluster_gitea_status).")?;
                let name = a.str("name").map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).ok_or("A connection needs a name.")?;
                let Some(i) = list.iter().find(|i| i.instance == id) else { return Err(format!("There is no Gitea {id} on this computer's cluster. The instances are {}.", if ids.is_empty() { "none".to_string() } else { ids })) };
                if !i.problem.is_empty() {
                    return Err(format!("{} cannot be used yet: {}.", i.title, i.problem));
                }
                let r = self.port.save_cluster_connection(&i.instance, &name);
                if r.is_ok() {
                    self.port.audit("git.connect.cluster", &format!("{name} {}", i.instance));
                }
                self.done(r.clone());
                r
            }
            "git_token_set" => Err("A token is typed on the page, never in chat: open this page, choose the host and use Token. It is kept in the vault.".into()),
            "git_key_import" => Err("An SSH key is pasted or chosen on the page, never in chat: open this page and use Import key.".into()),
            "git_key_passphrase" => Err("A passphrase is typed on the page, never in chat: open this page, choose the key and use Unlock in its menu.".into()),
            "git_connection_save" => Err("A connection is added or edited on the page, where the sign-in and the token are typed: open this page and use Add connection, or Edit on a connection.".into()),
            other => Err(format!("this page has no tool {other}")),
        }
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
        self.pick.draw(canvas, &th, &m);
    }
}
