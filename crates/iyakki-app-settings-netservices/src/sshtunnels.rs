//! Settings -> SSH tunnels as a `SettingsPanel` (deep link `tab:sshtunnels`, administrators): see a web page that sits behind a front-facing SSH host.
//! A list of tunnels, each with its own state, that can be added, edited, enabled, disabled, deleted (after asking), tested and retried. A tunnel listens
//! on 127.0.0.1 only; the page shows the address the Browser should open. A host is trusted only after its fingerprint was shown and confirmed; a changed
//! host key is refused (the port's rule). The test runs on the port's worker: the page starts it and looks for the answer on every heartbeat.
//!
//! Keys: Up and Down choose, `a` add, `e` edit, `x` enable or disable, `d` or Delete delete (asks), `T` test, `r` retry, `c` copy the address, `k` copy the
//! public key, Esc leaves.

use iyakki_settings_panel::{Gate, Open, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::tokens::Space;

use crate::cards::{self, CardSpec};
use crate::connlog;
use iyakki_ui_sdk::cards::Tone as BadgeTone;
use crate::draw::{Ink, Tone};
use crate::kit::{Frame, Got, A_FORM};
use crate::ports::{KeyChoice, LinkState, SshTunnelsPort, TunnelDraft, TunnelRow};
use iyakki_ui_sdk::toolargs::Args;
use crate::{AREA, GROUP};

/// The words the search finds the page by (the old `Tab::keywords`).
pub const KEYWORDS: &str = "ssh tunnel tunnels bastion jump host port forward socks proxy intranet internal web page behind vpn local forward remote site corp enable disable key fingerprint";

/// How often the page looks again by itself while it is open (milliseconds).
const REFRESH_MS: u64 = 2000;
const KINDS: [&str; 2] = ["One page (local forward)", "Any site (SOCKS proxy)"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    /// A control of the card at this index: it acts on THAT card.
    At(usize, Sub),
    /// "Logs": show the connection logs of the tunnels, or go back to the cards.
    Logs,
    Add,
    Edit,
    Toggle,
    Delete,
    Test,
    Retry,
    CopyUrl,
    CopyKey,
    /// F-SDK-6301: copy the shown (masked) lines of the chosen tunnel's log.
    CopyLog,
    /// F-SDK-6301: read the chosen tunnel's log again (after the core did not answer).
    LogAgain,
}

/// What a control of a card does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sub {
    Switch,
    Body,
    Menu,
    Edit,
    Test,
    Retry,
    Delete,
    CopyLog,
    LogAgain,
    ShowCommand,
    CopyUrl,
    CopyKey,
}

/// What the first page of the tunnel form collected (a form holds eight fields at most, so the tunnel is asked in two steps).
#[derive(Clone, Debug, PartialEq, Eq)]
struct First {
    id: Option<String>,
    name: String,
    host: String,
    port: u16,
    user: String,
    jump: String,
    key: KeyChoice,
    /// What the second page starts from (the tunnel being edited).
    old: Option<TunnelRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum FormKind {
    /// First page: a new tunnel, or the tunnel with this id.
    Edit(Option<String>),
    /// Second page: what to reach.
    Reach(First),
    /// Trust the key of this host.
    Trust(String, u16),
}

pub struct SshTunnelsPanel {
    port: Box<dyn SshTunnelsPort>,
    fr: Frame<Act, FormKind>,
    rows: Vec<TunnelRow>,
    last: Option<u64>,
    /// The tunnel whose delete is asked about.
    deleting: Option<String>,
    /// The cards whose details are open (by id).
    expanded: Vec<String>,
    /// The card whose menu is open.
    menu: Option<String>,
    logs_open: bool,
}

impl SshTunnelsPanel {
    pub fn new(port: Box<dyn SshTunnelsPort>) -> SshTunnelsPanel {
        let rows = port.tunnels();
        SshTunnelsPanel { port, fr: Frame::new(), rows, last: None, deleting: None, expanded: Vec::new(), menu: None, logs_open: false }
    }

    pub fn status(&self) -> Option<&(bool, String)> {
        self.fr.status()
    }

    pub fn selected(&self) -> usize {
        self.fr.sel
    }

    pub fn form_open(&self) -> bool {
        self.fr.form_open()
    }

    pub fn asking(&self) -> bool {
        self.fr.asking()
    }

    /// The title and the words of the open question.
    pub fn question(&self) -> Option<String> {
        self.fr.ask_text()
    }

    /// The open form.
    pub fn form(&self) -> Option<&iyakki_ui_sdk::modalform::ModalForm> {
        self.fr.form_ref()
    }

    fn row(&self) -> Option<TunnelRow> {
        self.rows.get(self.fr.sel.min(self.rows.len().saturating_sub(1))).cloned()
    }

    fn refresh(&mut self) {
        self.rows = self.port.tunnels();
        self.fr.clamp_sel(self.rows.len());
    }

    fn admin(&mut self) -> bool {
        if self.port.is_admin() {
            return true;
        }
        self.fr.fail("Only an administrator can change SSH tunnels.");
        false
    }

    fn need_row(&mut self) -> Option<TunnelRow> {
        let r = self.row();
        if r.is_none() {
            self.fr.fail("Choose a tunnel first.");
        }
        r
    }

    fn act(&mut self, a: Act) {
        match a {
            Act::At(i, sub) => return self.at(i, sub),
            Act::Logs => {
                self.menu = None;
                self.logs_open = !self.logs_open;
                return;
            }
            _ => {}
        }
        // F-SDK-6301: the log only reads, so it is answered before the administrator check (the page itself is for administrators anyway)
        if matches!(a, Act::CopyLog | Act::LogAgain) {
            let Some(r) = self.need_row() else { return };
            let log = self.port.log(&r.id);
            if a == Act::CopyLog {
                let text = connlog::shown(log.as_deref().unwrap_or_default()).join("\n");
                self.port.copy(&text);
                return self.fr.ok(format!("Copied the last lines of the log of {}.", r.name));
            }
            let (ok, s) = connlog::reread_sentence(&log);
            return if ok { self.fr.ok(s) } else { self.fr.fail(s) };
        }
        if !self.admin() {
            return;
        }
        match a {
            Act::Add => self.open_edit(None),
            Act::Edit => {
                if let Some(r) = self.need_row() {
                    self.open_edit(Some(r));
                }
            }
            Act::Toggle => {
                let Some(r) = self.need_row() else { return };
                let on = !r.enabled;
                match self.port.set_enabled(&r.id, on) {
                    Ok(name) => {
                        self.fr.ok(if on { format!("{name} is enabled: it starts with this device and reconnects by itself.") } else { format!("{name} is disabled: it is stopped and kept, and will not start until you enable it.") });
                    }
                    Err(e) => self.fr.fail(e),
                }
                self.refresh();
            }
            Act::Delete => {
                let Some(r) = self.need_row() else { return };
                let msg = format!("Delete the tunnel \u{201c}{}\u{201d}? {}This cannot be undone.", r.name, if r.own_key { "Its key is deleted from your vault too. " } else { "" });
                self.deleting = Some(r.id);
                self.fr.ask(Act::Delete, "Delete this tunnel?", &msg, "Delete", true);
            }
            Act::Test => {
                let Some(r) = self.need_row() else { return };
                if self.port.testing().is_some() {
                    return self.fr.fail("A test is still running.");
                }
                match self.port.start_test(&r.id) {
                    Ok(()) => self.fr.ok(format!("Testing {}...", r.name)),
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::Retry => {
                let Some(r) = self.need_row() else { return };
                self.port.retry(&r.id);
                self.fr.ok(format!("Trying {} again.", r.name));
            }
            Act::CopyUrl => {
                let Some(r) = self.need_row() else { return };
                self.port.copy(&r.address);
                self.fr.ok(format!("Copied {}.", r.address));
            }
            Act::CopyKey => {
                match self.row().and_then(|r| self.port.public_key(&r.key)) {
                    Some(k) => {
                        self.port.copy(&k);
                        self.fr.ok("Copied the public key. Add it to the user's authorized keys on the SSH host.");
                    }
                    None => self.fr.fail("Choose a tunnel whose key exists first."),
                }
            }
            Act::At(..) | Act::Logs | Act::CopyLog | Act::LogAgain => {}
        }
    }

    /// A control of card `i`: the focus moves to that card and the old action runs on it.
    fn at(&mut self, i: usize, sub: Sub) {
        if i >= self.rows.len() {
            return;
        }
        self.fr.sel = i;
        let r = self.rows[i].clone();
        let was_menu = self.menu.take();
        match sub {
            Sub::Body => match self.expanded.iter().position(|e| *e == r.id) {
                Some(p) => {
                    self.expanded.remove(p);
                }
                None => self.expanded.push(r.id),
            },
            Sub::Menu => self.menu = if was_menu.as_deref() == Some(r.id.as_str()) { None } else { Some(r.id) },
            Sub::Switch => self.act(Act::Toggle),
            Sub::Edit => self.act(Act::Edit),
            Sub::Test => self.act(Act::Test),
            Sub::Retry => self.act(Act::Retry),
            Sub::Delete => self.act(Act::Delete),
            Sub::CopyLog => self.act(Act::CopyLog),
            Sub::LogAgain => self.act(Act::LogAgain),
            Sub::CopyUrl => self.act(Act::CopyUrl),
            Sub::CopyKey => self.act(Act::CopyKey),
            Sub::ShowCommand => {
                // the same tunnel as the command a person could type by hand (it only reads: nothing is run or copied)
                let jump = if r.jump.is_empty() { String::new() } else { format!(" -J {}", r.jump) };
                let fwd = if r.socks { format!("-D 127.0.0.1:{}", r.local_port) } else { format!("-L 127.0.0.1:{}:{}:{}", r.local_port, r.target_host, r.target_port) };
                self.fr.ok(format!("{} by hand: ssh -N {fwd}{jump} -p {} {}@{}", r.name, r.port, r.user, r.host));
            }
        }
    }

    fn set_expanded(&mut self, open: bool) {
        let Some(id) = self.rows.get(self.fr.sel).map(|r| r.id.clone()) else { return };
        self.expanded.retain(|e| *e != id);
        if open {
            self.expanded.push(id);
        }
    }

    /// Esc closes the menu or the logs first; only then it leaves the page.
    fn close_extras(&mut self) -> bool {
        let any = self.menu.is_some() || self.logs_open;
        self.menu = None;
        self.logs_open = false;
        any
    }

    fn open_edit(&mut self, edit: Option<TunnelRow>) {
        let keys = self.port.key_ids();
        let own = edit.as_ref().is_some_and(|t| t.own_key);
        let mut opts: Vec<String> = vec![if own { "Keep the key made for this tunnel".into() } else { "Make a new key for this tunnel".into() }];
        opts.extend(keys.iter().cloned());
        let opt_refs: Vec<&str> = opts.iter().map(String::as_str).collect();
        let t = edit.clone();
        let key_sel = match &t {
            Some(t) if !t.own_key => keys.iter().position(|k| *k == t.key).map_or(0, |i| i + 1),
            _ => 0,
        };
        let f = ModalForm::new(A_FORM, if edit.is_some() { "Edit SSH tunnel (1 of 2)" } else { "Add an SSH tunnel (1 of 2)" })
            .with_submit("Next")
            .text("Name", t.as_ref().map_or("", |t| &t.name), "for example: Intranet wiki")
            .text("SSH host (the front-facing one)", t.as_ref().map_or("", |t| &t.host), "bastion.example.org")
            .text("SSH port", &t.as_ref().map_or(22, |t| t.port).to_string(), "22")
            .text("User name on that host", t.as_ref().map_or("", |t| &t.user), "your user on the host")
            .text("Jump hosts before it (optional)", t.as_ref().map_or("", |t| &t.jump), "user@gate.example.org:22, user@gate2.example.org")
            .choice("Key", &opt_refs, key_sel, "");
        self.fr.open_form(f, FormKind::Edit(edit.map(|t| t.id)));
    }

    fn open_reach(&mut self, first: First) {
        let t = first.old.clone();
        let f = ModalForm::new(A_FORM, "What to reach (2 of 2)")
            .choice("What to reach", &KINDS, usize::from(t.as_ref().is_some_and(|t| t.socks)), "")
            .text("Page host (one page only)", t.as_ref().map_or("", |t| &t.target_host), "wiki.internal.example.org, as the SSH host sees it")
            .text("Page port (one page only)", &t.as_ref().filter(|t| t.target_port != 0).map_or(String::new(), |t| t.target_port.to_string()), "80, 443, 8080")
            .text("Port on this device", &t.as_ref().filter(|t| t.local_port != 0).map_or(String::new(), |t| t.local_port.to_string()), "empty: a free one is chosen (1024 or above)");
        self.fr.open_form(f, FormKind::Reach(first));
    }

    fn submit(&mut self, kind: FormKind, form: ModalForm) {
        if !self.port.is_admin() {
            self.fr.say(false, "Only an administrator can change SSH tunnels.");
            return;
        }
        match kind.clone() {
            FormKind::Trust(host, port) => {
                if form.choice_of(1) != 1 {
                    return self.fr.refuse(kind, form, "Nothing was trusted. Choose Yes only when the fingerprint matches the one the host's owner gave you.");
                }
                match self.port.trust(&host, port, form.value(0).trim()) {
                    Ok(m) => self.fr.ok(m),
                    Err(e) => self.fr.refuse(kind, form, &e),
                }
            }
            FormKind::Edit(id) => match self.first(&form, id) {
                Err(e) => self.fr.refuse(kind, form, &e),
                Ok(first) => self.open_reach(first),
            },
            FormKind::Reach(first) => match self.draft(&form, &first) {
                Err(e) => self.fr.refuse(kind, form, &e),
                Ok(d) => match self.port.save(&d) {
                    Err(e) => self.fr.refuse(kind, form, &e),
                    Ok(s) => {
                        if let Some(k) = &s.public_key {
                            self.port.copy(k);
                        }
                        self.fr.ok(format!(
                            "{} saved. Open {} in the Browser once it is connected.{}{}",
                            s.name,
                            s.address,
                            if s.new_key { " A new key was made and its public half copied: add it to the user's authorized keys on the host." } else { "" },
                            if s.enabled { "" } else { " It is disabled: press Test, then Enable." }
                        ));
                        self.refresh();
                    }
                },
            },
        }
    }

    fn first(&self, form: &ModalForm, id: Option<String>) -> Result<First, String> {
        let port = form.value(2).parse::<u16>().ok().filter(|n| *n > 0).ok_or("The SSH port is a number from 1 to 65535")?;
        let old = id.as_deref().and_then(|i| self.rows.iter().find(|r| r.id == i)).cloned();
        let own_kept = old.as_ref().is_some_and(|t| t.own_key);
        let keys = self.port.key_ids();
        let key = match (form.choice_of(5), own_kept) {
            (0, true) => KeyChoice::KeepOwn,
            (0, _) => KeyChoice::New,
            (n, _) => KeyChoice::Named(keys.get(n - 1).cloned().ok_or("Choose a key.")?),
        };
        let jump = form.value(4);
        parse_jumps(&jump)?;
        Ok(First { id, name: form.value(0), host: form.value(1), port, user: form.value(3), jump, key, old })
    }

    fn draft(&self, form: &ModalForm, f: &First) -> Result<TunnelDraft, String> {
        let num = |i: usize, what: &str, empty_ok: bool| -> Result<u16, String> {
            let v = form.value(i);
            if v.is_empty() && empty_ok {
                return Ok(0);
            }
            v.parse::<u16>().ok().filter(|n| *n > 0).ok_or_else(|| format!("{what} is a number from 1 to 65535"))
        };
        let socks = form.choice_of(0) == 1;
        Ok(TunnelDraft {
            id: f.id.clone(),
            name: f.name.clone(),
            host: f.host.clone(),
            port: f.port,
            user: f.user.clone(),
            jump: f.jump.clone(),
            socks,
            target_host: if socks { String::new() } else { form.value(1) },
            target_port: if socks { 0 } else { num(2, "The page port", false)? },
            local_port: num(3, "The port on this device", true)?,
            key: f.key.clone(),
        })
    }

    fn confirmed(&mut self) {
        let Some(id) = self.deleting.take() else { return };
        if !self.admin() {
            return;
        }
        match self.port.remove(&id) {
            Ok(done) => {
                self.fr.ok(format!("Deleted {}.", done.join(", ")));
            }
            Err(e) => self.fr.fail(e),
        }
        self.refresh();
    }

    fn heartbeat(&mut self, now: u64) {
        if self.last.is_none_or(|t| now.saturating_sub(t) >= REFRESH_MS) {
            self.last = Some(now);
            self.port.tick();
        }
        self.refresh();
        if let Some(a) = self.port.poll_test() {
            if a.ok {
                self.fr.ok(format!("{}: {}", a.name, a.lines.join(" ")));
            } else {
                self.fr.fail(format!("{}: {}", a.name, a.lines.join(" ")));
                if let (Some((host, port, fp, shown)), false) = (a.untrusted, self.fr.form_open()) {
                    let f = ModalForm::new(A_FORM, &format!("Trust the host {host}:{port}?"))
                        .text("Fingerprint it presents (compare with what its owner gave you)", &fp, &shown.join(", "))
                        .choice("Trust this host key", &["No, do not trust it", "Yes, it matches"], 0, "");
                    self.fr.open_form(f, FormKind::Trust(host, port));
                }
            }
        }
    }

    fn card_spec(&mut self, i: usize, r: &TunnelRow) -> CardSpec {
        let tone = match r.state {
            LinkState::Connected(_) => Tone::Good,
            LinkState::NeedsYou => Tone::Bad,
            LinkState::Connecting | LinkState::Retrying => Tone::Warn,
            _ => Tone::Text,
        };
        // the state is words with a sign, never a colour alone
        let sign = match r.state {
            LinkState::Connected(_) => "\u{25cf}",
            LinkState::NeedsYou => "!",
            LinkState::Connecting | LinkState::Retrying | LinkState::Starting => "\u{25d0}",
            LinkState::Disabled => "\u{25cb}",
        };
        let reach = if r.socks { format!("127.0.0.1:{} (SOCKS) via {}", r.local_port, r.route) } else { format!("127.0.0.1:{} to {}:{} via {}", r.local_port, r.target_host, r.target_port, r.route) };
        let mut state = format!("{sign} {} \u{b7} {reach}", r.status_line);
        if let Some(e) = &r.error {
            state.push_str(&format!(" \u{2014} {e}"));
        }
        let open = if r.socks { format!("SOCKS5 proxy for the Browser: 127.0.0.1:{} (c copies {}).", r.local_port, r.address) } else { format!("Open {} in the Browser (c copies it).", r.address) };
        let mut details = vec![(open, Tone::Text), (format!("Status: {}.", r.status_line), Tone::Muted)];
        if let Some(e) = &r.error {
            details.push((e.clone(), if r.needs_you { Tone::Bad } else { Tone::Warn }));
        }
        details.push((format!("Key {} (kept in your vault; its private half never leaves memory). Listens on 127.0.0.1 only.", r.key), Tone::Muted));
        let reg = |s: &mut Self, sub: Sub| s.fr.reg(Act::At(i, sub));
        let (body, switch, menu) = (reg(self, Sub::Body), reg(self, Sub::Switch), reg(self, Sub::Menu));
        let stopped = !matches!(r.state, LinkState::Connected(_));
        let buttons = vec![("Edit".to_string(), reg(self, Sub::Edit), false), ("Retry".to_string(), reg(self, Sub::Retry), stopped && r.enabled), ("Test".to_string(), reg(self, Sub::Test), false)];
        let menu_items = vec![
            ("Delete".to_string(), reg(self, Sub::Delete), true),
            ("Copy log".to_string(), reg(self, Sub::CopyLog), false),
            ("Show command".to_string(), reg(self, Sub::ShowCommand), false),
            ("Copy URL".to_string(), reg(self, Sub::CopyUrl), false),
            ("Copy key".to_string(), reg(self, Sub::CopyKey), false),
        ];
        CardSpec {
            name: r.name.clone(),
            badges: vec![(if r.socks { "SOCKS" } else { "page" }.to_string(), BadgeTone::Neutral)],
            state,
            tone,
            switch: Some((r.enabled, switch)),
            body,
            buttons,
            menu,
            menu_items,
            menu_open: self.menu.as_deref() == Some(r.id.as_str()),
            expanded: self.expanded.contains(&r.id),
            focused: i == self.fr.sel.min(self.rows.len().saturating_sub(1)),
            details,
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let rows = self.rows.clone();
        let mut y = ink.status(c, 0.0, 0.0, w, &self.fr.status_clone());
        if let Some(b) = self.port.busy() {
            y = ink.para(c, 0.0, y, w, &b, TypeRole::Body, Tone::Warn, TextStyle::Bold);
        }
        let (add, logs) = (self.fr.reg(Act::Add), self.fr.reg(Act::Logs));
        y = cards::header(ink, c, 0.0, y, w, add, logs, if self.logs_open { "Tunnels" } else { "Logs" });
        if let Some(id) = self.port.testing() {
            let name = rows.iter().find(|r| r.id == id).map(|r| r.name.clone()).unwrap_or_default();
            y = ink.para(c, 0.0, y, w, &format!("Testing {name}..."), TypeRole::Small, Tone::Warn, TextStyle::Regular);
        }
        if rows.is_empty() {
            y = ink.para(c, 0.0, y, w, "No tunnels yet. Press + Add to make one.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        } else if self.logs_open {
            for (i, r) in rows.iter().enumerate() {
                y = ink.section(c, 0.0, y, w, &r.name);
                let (copy, again) = (self.fr.reg(Act::At(i, Sub::CopyLog)), self.fr.reg(Act::At(i, Sub::LogAgain)));
                y = connlog::draw(c, ink, y, w, &self.port.log(&r.id), copy, again);
            }
        } else {
            for (i, r) in rows.iter().enumerate() {
                let spec = self.card_spec(i, r);
                y = cards::draw(ink, c, 0.0, y, w, &spec);
            }
        }
        y += ink.m.gap(Space::Md);
        y = ink.para(c, 0.0, y, w, "Open a web page that sits behind an SSH host. Only this computer can use the tunnel. You bring your own host and key; nothing is built in.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        ink.para(c, 0.0, y, w, "Add the tunnel, choose Test (you confirm a new server once; a changed key is refused), then switch it on. Enabled tunnels start with this device and reconnect by themselves.", TypeRole::Small, Tone::Muted, TextStyle::Regular)
    }
}

/// `user@host:port, user@host` is checked the way the manager reads it: a port that is not a number is refused.
fn parse_jumps(text: &str) -> Result<(), String> {
    for w in text.split(',').map(str::trim).filter(|w| !w.is_empty()) {
        let rest = w.split_once('@').map_or(w, |(_, r)| r);
        if let Some((_, p)) = rest.rsplit_once(':') {
            p.parse::<u16>().map_err(|_| format!("`{p}` is not a port in the jump host `{w}`"))?;
        }
    }
    Ok(())
}

impl SettingsPanel for SshTunnelsPanel {
    fn id(&self) -> &'static str {
        "sshtunnels"
    }
    fn title(&self) -> String {
        "SSH tunnels".into()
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
        Gate::ADMIN
    }
    fn port(&self) -> &'static str {
        "SshTunnelsPort"
    }
    fn summary(&self) -> Option<String> {
        let rows = self.port.tunnels();
        let up = rows.iter().filter(|r| matches!(r.state, LinkState::Connected(_))).count();
        Some(format!("{} tunnel{}, {up} connected", rows.len(), if rows.len() == 1 { "" } else { "s" }))
    }
    fn take_open(&mut self) -> Option<Open> {
        self.fr.take_open()
    }
    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the list, and enable, disable and delete by the tunnel's id (the port audits each, as for the keys). Adding and editing take a form with a key
    /// choice and the question about a host key, so the core's own tools do those; the page says so in words.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        let admin = |p: &Self| if p.port.is_admin() { Ok(()) } else { Err("Only an administrator can change the SSH tunnels.".to_string()) };
        match tool {
            "ssh_tunnel_list" => {
                let rows = self.port.tunnels();
                if rows.is_empty() {
                    return Ok("There are no SSH tunnels.".into());
                }
                Ok(rows.iter().map(|r| format!("{} (id {}): {}, through {}, the Browser opens {}{}", r.name, r.id, r.status_line, r.route, r.address, r.error.as_ref().map(|e| format!(" ({e})")).unwrap_or_default())).collect::<Vec<_>>().join("\n"))
            }
            "ssh_tunnel_enable" | "ssh_tunnel_disable" => {
                admin(self)?;
                let on = tool == "ssh_tunnel_enable";
                let id = Args::parse(args_json)?.str("id").ok_or("Say the tunnel's id (see ssh_tunnel_list).")?.to_string();
                if let Some(r) = self.port.tunnels().iter().find(|r| r.id == id) {
                    if r.enabled == on {
                        return Ok(format!("{} is already {}.", r.name, if on { "enabled" } else { "disabled" }));
                    }
                }
                self.port.set_enabled(&id, on).map(|name| format!("{name} is {}.", if on { "enabled: it starts now and reconnects by itself" } else { "disabled: it is stopped and kept" }))
            }
            "ssh_tunnel_delete" => {
                admin(self)?;
                let id = Args::parse(args_json)?.str("id").ok_or("Say the tunnel's id (see ssh_tunnel_list).")?.to_string();
                Ok(format!("Deleted {}.", self.port.remove(&id)?.join(", ")))
            }
            "ssh_tunnel_add" | "ssh_tunnel_edit" => Err("A tunnel is made with a form on the page (a key choice and the question about the host key), so the core's own tool of the same name does it.".into()),
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        let id = r#"{"type":"object","properties":{"id":{"type":"string"}},"required":["id"]}"#;
        vec![
            ToolSpec::new("ssh_tunnel_list", "List the SSH tunnels (Settings, SSH tunnels) with their state and the address the Browser opens. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("ssh_tunnel_add", "Add an SSH tunnel to a page or a SOCKS proxy behind a front-facing SSH host (it starts disabled).", r#"{"type":"object","properties":{"name":{"type":"string"},"host":{"type":"string"},"port":{"type":"integer"},"user":{"type":"string"},"target_host":{"type":"string"},"target_port":{"type":"integer"},"socks":{"type":"boolean"}},"required":["name","host","user"]}"#, true),
            ToolSpec::new("ssh_tunnel_edit", "Change an SSH tunnel.", r#"{"type":"object","properties":{"id":{"type":"string"},"name":{"type":"string"},"host":{"type":"string"},"port":{"type":"integer"}},"required":["id"]}"#, true),
            ToolSpec::new("ssh_tunnel_enable", "Enable an SSH tunnel: it starts with this device and reconnects by itself.", id, true),
            ToolSpec::new("ssh_tunnel_disable", "Disable an SSH tunnel: it is stopped and kept.", id, true),
            ToolSpec::new("ssh_tunnel_delete", "Delete an SSH tunnel (and the key made for it).", id, true),
        ]
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        if let UiEvent::Tick = ev {
            self.heartbeat(cx.now_ms);
            return Flow::Stay;
        }
        match self.fr.route(ev) {
            Got::Leave => return if self.close_extras() { Flow::Stay } else { Flow::Back },
            Got::Act(a) => self.act(a),
            Got::Confirmed(_) => self.confirmed(),
            Got::Submitted(k, f) => self.submit(k, f),
            Got::Browse => self.fr.fail("Type the path: there is no file picker here."),
            Got::Key(k) => {
                let len = self.rows.len();
                match k {
                    UiKey::Up => self.fr.move_sel(-1, len),
                    UiKey::Down => self.fr.move_sel(1, len),
                    UiKey::Delete => self.act(Act::Delete),
                    UiKey::Enter | UiKey::Char(' ') => self.act(Act::Toggle),
                    UiKey::Right => self.set_expanded(true),
                    UiKey::Left => self.set_expanded(false),
                    UiKey::Char(c) => match c {
                        'L' => self.act(Act::Logs),
                        'a' => self.act(Act::Add),
                        'e' => self.act(Act::Edit),
                        'x' => self.act(Act::Toggle),
                        'd' => self.act(Act::Delete),
                        'T' => self.act(Act::Test),
                        'r' => self.act(Act::Retry),
                        'c' => self.act(Act::CopyUrl),
                        'k' => self.act(Act::CopyKey),
                        _ => {}
                    },
                    other => self.fr.scroll_key(other),
                }
            }
            Got::Tick | Got::Nothing => {}
        }
        Flow::Stay
    }

    fn view(&mut self, canvas: &mut dyn Canvas, cx: &UiCx) {
        let (w, h) = canvas.size();
        let th = *cx.colors();
        let m = cx.metrics();
        let ink = Ink { th: &th, m: &m };
        let g = m.gutter();
        self.refresh();
        let area = Rect::new(g, 0.0, (w - 2.0 * g).max(0.0), h);
        let mut sc = self.fr.begin();
        sc.draw(canvas, &th, &m, area, &mut |c, v| self.body(c, ink, v.w));
        self.fr.end(sc);
        self.fr.overlays(canvas, &th, &m);
    }
}
