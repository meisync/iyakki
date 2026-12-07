//! Settings -> Domains as a `SettingsPanel` (deep link `tab:domains`, administrators): give services a name. The route table (host or wildcard, path prefix,
//! where it goes, http / https / passthrough, WebSocket, who may reach it) with add, edit and remove, the services found on the local k3s (and this device's
//! own) to fill a route's port from, the listener as a service (on or off, ports, status and the last errors), the firewall opening as a step of its own, and
//! the certificates kept in the vault. The rules and the checker are the port's (`docs/DOMAINS.md`); the look at the cluster runs on the port's worker and
//! the page reads its answer on every heartbeat.
//!
//! Keys: Up and Down choose, `a` add, `e` edit, `d` or Delete remove (asks), `x` listener on or off, `p` ports, `f` firewall opening, `t` trial certificate,
//! `i` import a certificate, `r` look at the cluster again, Esc leaves.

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
use crate::draw::{Ink, Tone};
use iyakki_ui_sdk::cards::Tone as BadgeTone;
use iyakki_ui_sdk::settingrows::{self, Control, Group, Row};
use crate::kit::{Frame, Got, A_FORM};
use crate::ports::{CertPick, DomainsPort, ListenerChange, RouteDraft, RouteRow, Scheme, SendChoice, SendKind};
use crate::{AREA, GROUP};

/// The words the search finds the page by (the old `Tab::keywords`).
pub const KEYWORDS: &str = "domain domains name names dns hostname host local mdns store.local route routes reverse proxy listener port nodeport service k3s certificate https websocket wildcard";

/// How often the listener's checks run while the page is open (milliseconds).
const REFRESH_MS: u64 = 4000;
const NONE: &str = "Choose a route first.";
/// F-SDK-7498: what the page says when the core did not serve the domains (not the same as no routes).
const ROUTES_NOT_SERVED: &str = "Cannot read the routes from the core: the core did not serve this. This does not mean there are none. Choose Look again to ask again.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    /// A control of the card at this index: it acts on THAT route.
    At(usize, Sub),
    Add,
    Edit,
    Delete,
    Listener,
    Ports,
    Firewall,
    Trial,
    Import,
    Look,
}

/// What a control of a route's card does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sub {
    Body,
    Menu,
    Edit,
    Trial,
    Remove,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum FormKind {
    /// First page: a new route, or the route being edited (a form holds eight fields at most, so a route is asked in two steps).
    Where(Option<RouteRow>),
    /// Second page: how it is served.
    Serve(Where),
    Listener,
    Firewall,
    Import,
}

/// What the first page of the route form collected.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Where {
    edit: Option<RouteRow>,
    host: String,
    path: String,
    send: String,
    forced: Option<Scheme>,
    local_port: u16,
    peer_addr: String,
    peer_port: u16,
}

pub struct DomainsPanel {
    port: Box<dyn DomainsPort>,
    fr: Frame<Act, FormKind>,
    rows: Vec<RouteRow>,
    last: Option<u64>,
    asked: bool,
    /// The choices of the open route form, in the order of its "Send to" list, and of its certificate list.
    sends: Vec<SendChoice>,
    certs: Vec<String>,
    deleting: Option<(String, String)>,
    /// The cards whose details are open (by host and path), and the one whose menu is open.
    expanded: Vec<String>,
    menu: Option<String>,
}

fn key_of(r: &RouteRow) -> String {
    format!("{}{}", r.host, r.path)
}

/// The name of a route's card: the host, and the path when there is one.
fn card_name(r: &RouteRow) -> String {
    if r.path == "/" || r.path.is_empty() {
        r.host.clone()
    } else {
        format!("{}{}", r.host, r.path)
    }
}

impl DomainsPanel {
    pub fn new(port: Box<dyn DomainsPort>) -> DomainsPanel {
        let rows = port.routes();
        DomainsPanel { port, fr: Frame::new(), rows, last: None, asked: false, sends: Vec::new(), certs: Vec::new(), deleting: None, expanded: Vec::new(), menu: None }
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

    fn refresh(&mut self) {
        self.rows = self.port.routes();
        self.fr.clamp_sel(self.rows.len());
    }

    fn row(&mut self) -> Option<RouteRow> {
        let r = self.rows.get(self.fr.sel).cloned();
        if r.is_none() {
            self.fr.fail(NONE);
        }
        r
    }

    fn admin(&mut self) -> bool {
        if self.port.is_admin() {
            return true;
        }
        self.fr.fail("Only an administrator can change domains.");
        false
    }

    fn look(&mut self) {
        self.asked = true;
        self.port.discover();
    }

    fn change(&mut self, c: ListenerChange) -> Result<String, String> {
        self.port.set_listener(&c)
    }

    /// A control of card `i`: the focus moves to that card first and the old action runs on it.
    fn at(&mut self, i: usize, sub: Sub) {
        let Some(r) = self.rows.get(i).cloned() else { return };
        self.fr.sel = i;
        let k = key_of(&r);
        let was_menu = self.menu.take();
        match sub {
            Sub::Body => match self.expanded.iter().position(|e| *e == k) {
                Some(p) => {
                    self.expanded.remove(p);
                }
                None => self.expanded.push(k),
            },
            Sub::Menu => self.menu = if was_menu.as_deref() == Some(k.as_str()) { None } else { Some(k) },
            Sub::Edit => self.act(Act::Edit),
            Sub::Trial => self.act(Act::Trial),
            Sub::Remove => self.act(Act::Delete),
        }
    }

    fn set_expanded(&mut self, open: bool) {
        let Some(k) = self.rows.get(self.fr.sel).map(key_of) else { return };
        self.expanded.retain(|e| *e != k);
        if open {
            self.expanded.push(k);
        }
    }

    fn act(&mut self, a: Act) {
        if let Act::At(i, sub) = a {
            return self.at(i, sub);
        }
        self.menu = None;
        if a == Act::Look {
            self.look();
            return self.fr.ok("Looking at the cluster again.");
        }
        if !self.admin() {
            return;
        }
        let cfg = self.port.listener();
        match a {
            Act::Add => self.open_route(None),
            Act::Edit => {
                if let Some(r) = self.row() {
                    self.open_route(Some(r));
                }
            }
            Act::Delete => {
                let Some(r) = self.row() else { return };
                let msg = format!("Remove the route {}{}? The listener stops serving the name at once. Certificates stay in your vault.", r.host, r.path);
                self.deleting = Some((r.host, r.path));
                self.fr.ask(Act::Delete, "Remove this route?", &msg, "Remove", true);
            }
            Act::Listener => {
                let on = !cfg.enabled;
                match self.change(ListenerChange { enabled: Some(on), ..Default::default() }) {
                    Ok(line) => self.fr.ok(if on { format!("{line}. It listens on this device only until you open the firewall (f).") } else { "The listener is off: the ports are closed and the firewall opening is removed.".to_string() }),
                    Err(e) => self.fr.fail(e),
                }
            }
            Act::Ports => {
                let f = ModalForm::new(A_FORM, "Ports of the domain listener")
                    .text("http port", &cfg.http_port.to_string(), "8080 (default); 1024 and up, or 80 after approval")
                    .text("https port", &cfg.https_port.to_string(), "8443 (default); 1024 and up, or 443 after approval")
                    .choice("I approve the standard ports 80 and 443 (they need the right to bind low ports)", &["No", "Yes, I approve"], 0, "");
                self.fr.open_form(f, FormKind::Listener);
            }
            Act::Firewall => {
                if !cfg.enabled {
                    return self.fr.fail("Switch the listener on first (x). Opening the firewall is a separate step.");
                }
                let f = ModalForm::new(A_FORM, &format!("Open ports {} and {} to the local network?", cfg.http_port, cfg.https_port))
                    .choice("Firewall opening (local network only, never the internet)", &["Closed", "Open to the local network"], usize::from(cfg.firewall), "")
                    .choice("Until", &["No end time", "1 hour", "8 hours", "24 hours"], 0, "");
                self.fr.open_form(f, FormKind::Firewall);
            }
            Act::Trial => {
                let Some(r) = self.row() else { return };
                match self.port.trial_cert(&r.host, &r.path) {
                    Ok(name) => {
                        let mut msg = format!("A self-signed trial certificate \"{name}\" for {} is in your vault. Browsers do not trust it and show a warning.", r.host);
                        if r.scheme == Scheme::Https {
                            msg.push_str(" The route uses it now.");
                        }
                        self.fr.ok(msg);
                    }
                    Err(e) => self.fr.fail(e),
                }
                self.refresh();
            }
            Act::Import => {
                let host = self.rows.get(self.fr.sel).map(|r| r.host.clone()).unwrap_or_default();
                let f = ModalForm::new(A_FORM, "Import a certificate you have")
                    .text("Name in the vault", "", "for example: my-store (lower case letters, digits, -)")
                    .text("Host it is for", &host, "store.example.org")
                    .path("Certificate file (PEM chain)", "", "/path/to/fullchain.pem")
                    .path("Private key file (PEM)", "", "/path/to/privkey.pem");
                self.fr.open_form(f, FormKind::Import);
            }
            Act::At(..) | Act::Look => {}
        }
    }

    fn open_route(&mut self, edit: Option<RouteRow>) {
        self.sends = self.port.send_choices();
        let send_refs: Vec<&str> = self.sends.iter().map(|s| s.label.as_str()).collect();
        let t = edit.clone();
        let pick = t.as_ref().and_then(|t| self.sends.iter().position(|s| s.key == t.send)).unwrap_or(0);
        let services = match self.port.discovered() {
            Some(Err(e)) => format!("Cluster services not listed: {e}"),
            None => "Looking at the cluster for services...".to_string(),
            _ => "Services found on the local cluster are in the list.".to_string(),
        };
        let f = ModalForm::new(A_FORM, if edit.is_some() { "Edit domain route (1 of 2)" } else { "Add a domain route (1 of 2)" })
            .with_submit("Next")
            .text("Name (host)", t.as_ref().map_or("", |t| &t.host), "store.local, app.example.org or *.example.org")
            .text("Path prefix", t.as_ref().map_or("/", |t| &t.path), "/")
            .choice(&format!("Send to ({services})"), &send_refs, pick, "")
            .text("Port on this device (when the first choice is picked)", &t.as_ref().filter(|t| t.local_port != 0).map_or(String::new(), |t| t.local_port.to_string()), "30580 is the private store")
            .text("Address over a VPN and its port (when that choice is picked)", t.as_ref().map_or("", |t| &t.peer), "10.8.0.4:8080: a private address inside a VPN network");
        self.fr.open_form(f, FormKind::Where(edit));
    }

    /// The first page: where the name goes. What is wrong with it is said before the second page is asked.
    fn where_to(&self, edit: Option<RouteRow>, form: &ModalForm) -> Result<Where, String> {
        let pick = form.choice_of(2).min(self.sends.len().saturating_sub(1));
        let send = self.sends.get(pick).cloned().ok_or("Choose where it goes.")?;
        let (mut local_port, mut peer_addr, mut peer_port) = (0u16, String::new(), 0u16);
        match send.kind {
            SendKind::TypedPort => local_port = form.value(3).parse::<u16>().ok().filter(|p| *p > 0).ok_or("Type the port on this device (a number from 1 to 65535), or pick a service in the list.")?,
            SendKind::TypedPeer => {
                let text = form.value(4);
                let (addr, port) = text.rsplit_once(':').ok_or("Type the VPN address and its port at the end of the form, like 10.8.0.4:8080.")?;
                peer_port = port.trim().parse::<u16>().ok().filter(|p| *p > 0).ok_or("The port on the peer is a number from 1 to 65535.")?;
                peer_addr = addr.trim().to_string();
            }
            SendKind::Fixed => {}
        }
        Ok(Where { edit, host: form.value(0).to_ascii_lowercase(), path: form.value(1), send: send.key, forced: send.scheme, local_port, peer_addr, peer_port })
    }

    fn open_serve(&mut self, w: Where) {
        // F-SDK-7498: a call that failed is not an empty list. The form does not open with a guessed list; the page says the core did not answer.
        let listed = match self.port.certs() {
            Ok(rows) => rows,
            Err(_) => return self.fr.fail("Cannot read the certificates from the core: the core did not answer. Nothing is saved; try again in a moment."),
        };
        let mut certs: Vec<String> = vec![String::new(), "trial".into()];
        certs.extend(listed.into_iter().map(|c| c.name));
        let labels: Vec<String> = certs.iter().enumerate().map(|(i, c)| match i { 0 => "None (plain http or passthrough)".to_string(), 1 => "Make a trial self-signed certificate".to_string(), _ => format!("Vault certificate {c}") }).collect();
        let cert_refs: Vec<&str> = labels.iter().map(String::as_str).collect();
        let t = w.edit.clone();
        let cert_sel = t.as_ref().and_then(|t| t.cert.as_ref()).and_then(|c| certs.iter().position(|x| x == c)).unwrap_or(0);
        let scheme = match t.as_ref().map(|t| t.scheme) {
            Some(Scheme::Https) => 1,
            Some(Scheme::Passthrough) => 2,
            _ => 0,
        };
        let f = ModalForm::new(A_FORM, "How it is served (2 of 2)")
            .choice("Served as", &["Plain http", "https with a certificate", "TLS passed through untouched"], scheme, "")
            .choice("Certificate (https only)", &cert_refs, cert_sel, "")
            .choice("WebSocket passes through", &["Yes", "No"], usize::from(t.as_ref().is_some_and(|t| !t.websocket)), "")
            .choice("Who may reach it", &["People of this device (the listener cannot check; the firewall decides)", "Anyone who can reach the port"], usize::from(t.as_ref().is_some_and(|t| t.public)), "");
        self.certs = certs;
        self.fr.open_form(f, FormKind::Serve(w));
    }

    fn route_draft(&self, w: &Where, form: &ModalForm) -> Result<RouteDraft, String> {
        let mut scheme = match form.choice_of(0) {
            1 => Scheme::Https,
            2 => Scheme::Passthrough,
            _ => Scheme::Http,
        };
        if w.forced == Some(Scheme::Passthrough) {
            scheme = Scheme::Passthrough;
        }
        let cert = match (scheme, self.certs.get(form.choice_of(1)).cloned().unwrap_or_default()) {
            (Scheme::Https, c) if c.is_empty() => return Err("An https route needs a certificate: pick a vault one or make a trial one.".into()),
            (Scheme::Https, c) if c == "trial" => CertPick::Trial,
            (Scheme::Https, c) => CertPick::Vault(c),
            _ => CertPick::None,
        };
        let old = w.edit.as_ref().map(|r| (r.host.clone(), r.path.clone()));
        Ok(RouteDraft { old, host: w.host.clone(), path: w.path.clone(), send: w.send.clone(), local_port: w.local_port, peer_addr: w.peer_addr.clone(), peer_port: w.peer_port, scheme, cert, websocket: form.choice_of(2) == 0, public: form.choice_of(3) == 1 })
    }

    fn submit(&mut self, kind: FormKind, form: ModalForm) {
        if !self.port.is_admin() {
            return self.fr.fail("Only an administrator can change domains.");
        }
        let r: Result<String, String> = match kind.clone() {
            FormKind::Listener => {
                let port = |i: usize, what: &str| form.value(i).trim().parse::<u16>().map_err(|_| format!("The {what} port is a number from 1 to 65535"));
                match (port(0, "http"), port(1, "https")) {
                    (Ok(h), Ok(s)) => self.change(ListenerChange { http_port: Some(h), https_port: Some(s), standard_ports_approved: form.choice_of(2) == 1, ..Default::default() }).map(|l| format!("Saved. {l}")),
                    (Err(e), _) | (_, Err(e)) => Err(e),
                }
            }
            FormKind::Firewall => {
                let open = form.choice_of(0) == 1;
                let hours = [None, Some(1), Some(8), Some(24)][form.choice_of(1).min(3)];
                self.change(ListenerChange { firewall: Some(open), firewall_hours: hours, ..Default::default() }).map(|l| if open { format!("{l}. Other computers on the local network can reach the routes now. Switching the listener off closes it again.") } else { l })
            }
            FormKind::Import => self.port.import_cert(form.value(0).trim(), form.value(1).trim(), &form.value(2), &form.value(3)).map(|line| format!("Kept in your vault as \"{}\": {line}. The key file you picked is still on disk: delete it when you no longer need it there.", form.value(0).trim())),
            FormKind::Where(edit) => match self.where_to(edit, &form) {
                Err(e) => Err(e),
                Ok(w) => {
                    self.open_serve(w);
                    return;
                }
            },
            FormKind::Serve(w) => match self.route_draft(&w, &form) {
                Err(e) => Err(e),
                Ok(d) => self.port.save_route(&d).map(|m| if d.host.ends_with(".local") { format!("{m} The name ends in .local, so it is announced on your network while it runs, as long as Announce this device is on (Settings, Network).") } else { m }),
            },
        };
        match r {
            Ok(m) => self.fr.ok(m),
            Err(e) => self.fr.refuse(kind, form, &e),
        }
        self.refresh();
    }

    fn confirmed(&mut self) {
        let Some((host, path)) = self.deleting.take() else { return };
        if !self.admin() {
            return;
        }
        match self.port.remove_route(&host, &path) {
            Ok(r) => self.fr.ok(format!("Removed {r}.")),
            Err(e) => self.fr.fail(e),
        }
        self.refresh();
    }

    fn card_spec(&mut self, i: usize, r: &RouteRow, running: bool) -> CardSpec {
        let mut badges = vec![(r.scheme.word().to_string(), BadgeTone::Neutral)];
        if r.host.ends_with(".local") && running {
            badges.push(("announced".into(), BadgeTone::Accent));
        }
        let mut tone = Tone::Text;
        if let Some(cs) = &r.cert_state {
            if cs.starts_with("valid for") {
                badges.push(("certificate ok".into(), BadgeTone::Ok));
            } else {
                badges.push(("certificate problem".into(), BadgeTone::Err));
                tone = Tone::Bad;
            }
        }
        let state = format!("\u{2192} {}", r.target_text);
        let mut details = vec![(format!("Sends {}{} to {}.", r.host, r.path, r.target_text), Tone::Text), (format!("Who may reach it: {}.", r.access_text), Tone::Muted), (format!("WebSocket: {}.", if r.websocket { "passes through" } else { "not passed" }), Tone::Muted)];
        if let Some(cs) = &r.cert_state {
            details.push((format!("Certificate: {cs}."), Tone::Muted));
        }
        let reg = |s: &mut Self, sub: Sub| s.fr.reg(Act::At(i, sub));
        let (body, menu, edit) = (reg(self, Sub::Body), reg(self, Sub::Menu), reg(self, Sub::Edit));
        let menu_items = vec![("Trial certificate".to_string(), reg(self, Sub::Trial), false), ("Remove".to_string(), reg(self, Sub::Remove), true)];
        CardSpec {
            name: card_name(r),
            badges,
            state,
            tone,
            switch: None,
            body,
            buttons: vec![("Edit".to_string(), edit, true)],
            menu,
            menu_items,
            menu_open: self.menu.as_deref() == Some(key_of(r).as_str()),
            expanded: self.expanded.contains(&key_of(r)),
            focused: i == self.fr.sel.min(self.rows.len().saturating_sub(1)),
            details,
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32) -> f32 {
        let rows = self.rows.clone();
        let st = self.port.listener();
        let mut y = ink.status(c, 0.0, 0.0, w, &self.fr.status_clone());
        if let Some(b) = self.port.busy() {
            y = ink.para(c, 0.0, y, w, &b, TypeRole::Body, Tone::Warn, TextStyle::Bold);
        }
        y = ink.para(c, 0.0, y, w, "Give a service a name, like store.local.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        let (add, look) = (self.fr.reg(Act::Add), self.fr.reg(Act::Look));
        y = cards::header(ink, c, 0.0, y, w, add, look, "Look again");
        if !self.port.served() {
            // F-SDK-7498: the core did not serve the domains: not the same as "no routes yet"
            y = ink.para(c, 0.0, y, w, ROUTES_NOT_SERVED, TypeRole::Body, Tone::Bad, TextStyle::Bold);
        } else if rows.is_empty() {
            y = ink.para(c, 0.0, y, w, "No names yet. Choose Add to give a service a name, for example store.local.", TypeRole::Body, Tone::Muted, TextStyle::Regular);
        }
        for (i, r) in rows.iter().enumerate() {
            let spec = self.card_spec(i, r, st.running);
            y = cards::draw(ink, c, 0.0, y, w, &spec);
        }
        y += ink.m.gap(Space::Md);
        // the listener: a section with its switch on the heading and one row per setting
        let (lis, ports, fw, imp) = (self.fr.reg(Act::Listener), self.fr.reg(Act::Ports), self.fr.reg(Act::Firewall), self.fr.reg(Act::Import));
        let fw_value = if st.firewall { if st.firewall_until { "Open until the end time" } else { "Open to the local network" } } else { "Closed" };
        let mut lrows = vec![
            Row::new("Ports", Some(&format!("Listener: {}", st.line)), Control::Value(format!("{} and {}", st.http_port, st.https_port)), ports),
            Row::new("Firewall", Some(if st.firewall { "Other computers on the local network can reach the names." } else { "Nothing is opened: other computers cannot reach the names." }), Control::Value(fw_value.into()), fw),
        ];
        let found = match self.port.discovered() {
            None => ("Looking...".to_string(), "Looking at the cluster for services...".to_string()),
            Some(Ok(n)) => (format!("{n} found"), format!("{n} service(s) found on the local cluster; they are offered when you add a name.")),
            Some(Err(e)) => ("Not listed".to_string(), format!("Cluster services not listed: {e}")),
        };
        lrows.push(Row::new("Services on the cluster", Some(&found.1), Control::Value(found.0), look));
        let g = Group::new("Domain listener", lrows).with_toggle(st.enabled, lis);
        y += settingrows::group(c, ink.th, ink.m, Rect::new(0.0, y, w, 0.0), &g);
        for e in &st.last_errors {
            y = ink.para(c, 0.0, y, w, &format!("Problem: {e}"), TypeRole::Small, Tone::Bad, TextStyle::Regular);
        }
        for (h, why) in &st.refused {
            y = ink.para(c, 0.0, y, w, &format!("{h} is not served over https: {why}"), TypeRole::Small, Tone::Bad, TextStyle::Regular);
        }
        // the certificates in the vault
        let mut crow: Vec<Row> = Vec::new();
        let mut note: Option<String> = None;
        match self.port.certs() {
            Ok(cs) => {
                for r in &cs {
                    crow.push(Row::new(&r.line, Some("Kept in your vault"), Control::Chevron, 0));
                }
                if cs.is_empty() {
                    note = Some("No certificates in the vault yet.".into());
                }
            }
            Err(e) => note = Some(format!("Certificates: {e}")),
        }
        crow.push(Row::new("Import a certificate", Some(note.as_deref().unwrap_or("A certificate and key file you have")), Control::Chevron, imp));
        let g = Group::new("Certificates", crow);
        y += settingrows::group(c, ink.th, ink.m, Rect::new(0.0, y, w, 0.0), &g);
        y
    }
}

impl SettingsPanel for DomainsPanel {
    fn id(&self) -> &'static str {
        "domains"
    }
    fn title(&self) -> String {
        "Domains".into()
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
        "DomainsPort"
    }
    fn summary(&self) -> Option<String> {
        let n = self.port.routes().len();
        Some(format!("{n} route{}, listener {}", if n == 1 { "" } else { "s" }, self.port.listener().line))
    }
    fn take_open(&mut self) -> Option<Open> {
        self.fr.take_open()
    }
    fn runs_tools(&self) -> bool {
        true
    }
    /// F-SDK-2900: the reading. A core that did not serve the domains is said so (F-SDK-7498), not an empty list. Adding or removing a route and the listener
    /// ask on the page (a form, a question, the firewall step), so the core's own tools of the same names do those.
    fn run_tool(&mut self, tool: &str, _args_json: &str) -> Result<String, String> {
        match tool {
            "domains_list" => {
                if !self.port.served() {
                    return Err(ROUTES_NOT_SERVED.into());
                }
                let l = self.port.listener();
                let mut out = vec![format!("Listener: {}", l.line)];
                let rows = self.port.routes();
                if rows.is_empty() {
                    out.push("No routes yet.".into());
                }
                out.extend(rows.iter().map(|r| format!("{}{} -> {} ({}, {})", r.host, r.path, r.target_text, r.scheme.word(), r.access_text)));
                if let Ok(certs) = self.port.certs() {
                    out.extend(certs.iter().map(|c| c.line.clone()));
                }
                Ok(out.join("\n"))
            }
            "domain_route_add" | "domain_route_remove" | "domains_listener_set" => Err("This asks on the page (a form, a question or the firewall step), so the core's own tool of the same name does it.".into()),
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("domains_list", "List the domain routes, the listener and the certificates in the vault (Settings, Domains). Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("domain_route_add", "Add a domain route: a name (host and path) served by the listener and sent to a port on this device, a service of the cluster or an SSH tunnel.", r#"{"type":"object","properties":{"host":{"type":"string"},"path":{"type":"string"},"port":{"type":"integer"},"scheme":{"type":"string"}},"required":["host","port"]}"#, true),
            ToolSpec::new("domain_route_remove", "Remove a domain route; the listener stops serving the name at once.", r#"{"type":"object","properties":{"host":{"type":"string"},"path":{"type":"string"}},"required":["host"]}"#, true),
            ToolSpec::new("domains_listener_set", "Switch the domain listener on or off, set its ports, or open or close its firewall opening (local network only).", r#"{"type":"object","properties":{"enabled":{"type":"boolean"},"http_port":{"type":"integer"},"https_port":{"type":"integer"},"firewall":{"type":"boolean"}}}"#, true),
        ]
    }

    fn event(&mut self, ev: &UiEvent, cx: &mut UiCx) -> Flow {
        match self.fr.route(ev) {
            Got::Leave => {
                if self.menu.take().is_some() {
                    return Flow::Stay;
                }
                return Flow::Back;
            }
            Got::Act(a) => self.act(a),
            Got::Confirmed(_) => self.confirmed(),
            Got::Submitted(k, f) => self.submit(k, f),
            Got::Browse => self.fr.fail("Type the path of the file: there is no file picker here."),
            Got::Tick => {
                if !self.asked {
                    self.look();
                }
                if self.last.is_none_or(|t| cx.now_ms.saturating_sub(t) >= REFRESH_MS) {
                    self.last = Some(cx.now_ms);
                    for line in self.port.tick() {
                        self.fr.ok(line);
                    }
                }
                self.refresh();
            }
            Got::Key(k) => {
                let len = self.rows.len();
                match k {
                    UiKey::Up => self.fr.move_sel(-1, len),
                    UiKey::Down => self.fr.move_sel(1, len),
                    UiKey::Delete => self.act(Act::Delete),
                    UiKey::Enter => self.act(Act::Edit),
                    UiKey::Right => self.set_expanded(true),
                    UiKey::Left => self.set_expanded(false),
                    UiKey::Char(c) => match c {
                        'a' => self.act(Act::Add),
                        'e' => self.act(Act::Edit),
                        'd' => self.act(Act::Delete),
                        'x' => self.act(Act::Listener),
                        'p' => self.act(Act::Ports),
                        'f' => self.act(Act::Firewall),
                        't' => self.act(Act::Trial),
                        'i' => self.act(Act::Import),
                        'r' => self.act(Act::Look),
                        _ => {}
                    },
                    other => self.fr.scroll_key(other),
                }
            }
            Got::Nothing => {}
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
