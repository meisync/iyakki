//! Settings -> Cloud access as a `SettingsPanel` (deep link `tab:cloudaccess`, aliases `cloudroles`, `roles`): the roles manager of a cloud tenant (plan
//! `docs/development/CLOUD-MULTITENANT-PLAN.md`, 3a). It shows the signed-in account's tenant role, the tenant members, the namespaces this account may see (with
//! their members where it is one of them), the shared vault's provider and the tail of the audit trail. Every change goes through the port's one `apply`, which
//! decides who may do what; its refusals are shown as they are (audited as `settings.cloud_roles.refused`, a done change as `settings.cloud_roles`). Removing a
//! person, deleting a namespace and changing the shared vault ask first. The page does not rotate keys: it says they are to be rotated. Administrators only.
//! Keys: Up/Down choose, `m` add person, `n` new namespace, `a` add to namespace, `j` join, `x` remove person, `d` delete namespace, `v` shared vault, `o` make me
//! the owner.

use iyakki_settings_panel::{Gate, SettingsPanel};
use iyakki_ui_sdk::app::Flow;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::cx::UiCx;
use iyakki_ui_sdk::event::{UiEvent, UiKey};
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;
use iyakki_ui_sdk::toolargs::Args;

use crate::cards::{self, CardSpec};
use crate::draw::{Ink, Tone};
use iyakki_ui_sdk::geom::Rect;
use iyakki_ui_sdk::settingrows::{self, Group, Row};
use crate::page::{Acts, Modals, Out, Shell};
use crate::ports::{CloudRolesPort, NRole, RolesErr, RolesOp, RolesView, TRole};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "cloud access roles tenant members namespace owner admin editor viewer member people team invite add remove permission who can audit trail rotate keys shared vault";

const A_FORM: u32 = 2000;
const K_TENANT: u8 = 0;
const K_NS: u8 = 1;
const K_NSMEMBER: u8 = 2;
const K_VAULT: u8 = 3;
const K_SURE: u8 = 4;

/// One selectable row of the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Tenant(String, TRole),
    /// A namespace this account sees, with its role there (`None`: the name only, not joined).
    Ns(String, Option<NRole>),
    NsMember(String, String, NRole),
}

/// The rows an account is shown. Tenant members are listed to owners and administrators; namespace members only of a namespace the account is in (the others show
/// their name, so people can be added, and nothing more).
pub fn items(v: &RolesView) -> Vec<Item> {
    let mut out = Vec::new();
    let Some(mine) = v.mine else { return out };
    if mine >= TRole::Admin {
        let mut people: Vec<_> = v.tenant.iter().collect();
        people.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        out.extend(people.into_iter().map(|(n, r)| Item::Tenant(n.clone(), *r)));
    }
    for ns in &v.namespaces {
        out.push(Item::Ns(ns.name.clone(), ns.role));
        if ns.role.is_some() {
            let mut people: Vec<_> = ns.members.iter().collect();
            people.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            out.extend(people.into_iter().map(|(n, r)| Item::NsMember(ns.name.clone(), n.clone(), *r)));
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Sure {
    RemoveTenant(String),
    RemoveNs(String, String),
    DeleteNs(String),
    Vault(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    Pick(usize),
    AddPerson,
    NewNs,
    AddToNs,
    Join,
    RemovePerson,
    DeleteNs,
    Vault,
    Owner,
    /// A card's own buttons: its "More" menu and the actions that name THAT card.
    MenuAt(usize),
    JoinAt(usize),
    RemoveAt(usize),
    AddToAt(usize),
    DeleteAt(usize),
}

pub struct CloudRolesPanel {
    shell: Shell<Act>,
    modals: Modals<u8>,
    st: State,
}

struct State {
    port: Box<dyn CloudRolesPort>,
    status: Option<(bool, String)>,
    sel: usize,
    /// The namespace the open form adds a person to.
    ns_for: String,
    sure: Option<Sure>,
    menu: Option<usize>,
}

impl CloudRolesPanel {
    pub fn new(port: Box<dyn CloudRolesPort>) -> CloudRolesPanel {
        CloudRolesPanel { shell: Shell::default(), modals: Modals::default(), st: State { port, status: None, sel: 0, ns_for: String::new(), sure: None, menu: None } }
    }
    pub fn status(&self) -> Option<&(bool, String)> {
        self.st.status.as_ref()
    }
    pub fn modal_open(&self) -> bool {
        self.modals.is_open()
    }
    pub fn selected(&self) -> usize {
        self.st.sel
    }
}

impl State {
    fn say(&mut self, ok: bool, t: impl Into<String>) {
        self.status = Some((ok, t.into()));
    }

    fn view(&self) -> Result<Option<RolesView>, String> {
        self.port.load()
    }

    /// A change asked by a chat tool: the signed-in administrator only (refused and audited like a tap), then the same `apply`; the sentence of what was done,
    /// or the refusal, comes back as the tool's answer and is shown on the page too.
    fn apply_tool(&mut self, op: RolesOp) -> Result<String, String> {
        if !self.port.is_admin() {
            self.port.audit("settings.denied", "Cloud access");
            self.say(false, "Only administrators can change this.");
            return Err("Only administrators can change this.".into());
        }
        self.apply(op);
        match self.status.clone() {
            Some((true, t)) => Ok(t),
            Some((false, t)) => Err(t),
            None => Err("Nothing was changed.".into()),
        }
    }

    /// What the page lists, as one answer for the assistant (same rows: tenant members to owners and administrators, namespaces with their members where joined).
    fn status_text(&self) -> Result<String, String> {
        let Some(v) = self.view()? else { return Ok("No roles on this machine yet; the first owner is made on the Cloud access page.".into()) };
        let Some(mine) = v.mine else { return Ok(format!("{} is not a member of this tenant.", v.me)) };
        let mut out = vec![format!("{}: {} of this tenant", v.me, mine.word())];
        for i in items(&v) {
            out.push(match i {
                Item::Tenant(n, r) => format!("{n}: {}", r.word()),
                Item::Ns(n, Some(r)) => format!("namespace {n}: you are {}", r.word()),
                Item::Ns(n, None) => format!("namespace {n}: you are not in it"),
                Item::NsMember(ns, n, r) => format!("{ns} member {n}: {}", r.word()),
            });
        }
        Ok(out.join("; ") + ".")
    }

    fn mv(&mut self, d: i32) {
        let n = self.view().ok().flatten().map_or(0, |v| items(&v).len());
        self.sel = (self.sel as i32 + d).clamp(0, n.saturating_sub(1) as i32) as usize;
    }

    fn apply(&mut self, op: RolesOp) {
        match self.port.apply(op) {
            Ok(a) => {
                self.port.audit("settings.cloud_roles", &a.change);
                match a.trail_error {
                    None => self.say(true, a.change),
                    Some(e) => self.say(false, format!("Saved, but the audit trail could not be written: {e}")),
                }
            }
            Err(RolesErr::Refused(e)) => {
                self.port.audit("settings.cloud_roles.refused", &e);
                self.say(false, format!("Refused: {e}."));
            }
            Err(RolesErr::Failed(e)) => self.say(false, e),
        }
        let n = self.view().ok().flatten().map_or(0, |v| items(&v).len());
        self.sel = self.sel.min(n.saturating_sub(1));
    }

    fn act(&mut self, a: Act, m: &mut Modals<u8>) {
        if let Act::Pick(i) = a {
            self.sel = i;
            return;
        }
        if let Act::MenuAt(i) = a {
            self.sel = i;
            self.menu = if self.menu == Some(i) { None } else { Some(i) };
            return;
        }
        self.menu = None;
        let a = match a {
            Act::JoinAt(i) => {
                self.sel = i;
                Act::Join
            }
            Act::RemoveAt(i) => {
                self.sel = i;
                Act::RemovePerson
            }
            Act::AddToAt(i) => {
                self.sel = i;
                Act::AddToNs
            }
            Act::DeleteAt(i) => {
                self.sel = i;
                Act::DeleteNs
            }
            other => other,
        };
        if !self.port.is_admin() {
            self.port.audit("settings.denied", "Cloud access");
            return self.say(false, "Only administrators can change this.");
        }
        if a == Act::Vault {
            m.open_form(K_VAULT, ModalForm::new(A_FORM, "Shared vault provider").text("builtin, or: external ADDRESS PATH TOKEN-SECRET-NAME [MOUNT] [NAMESPACE]", "", "never a token, only the NAME of the secret that holds it"));
            return;
        }
        let view = match self.view() {
            Ok(v) => v,
            Err(_) => return self.say(false, "The roles file cannot be read."),
        };
        let Some(view) = view else {
            if a == Act::Owner {
                match self.port.make_owner() {
                    Ok((me, said)) => {
                        self.port.audit("settings.cloud_roles", &said);
                        self.say(true, format!("{me} is the owner of this machine's tenant."));
                    }
                    Err(e) => self.say(false, e),
                }
            } else {
                self.say(false, "This machine has no roles yet: choose Make me the owner first.");
            }
            return;
        };
        if a == Act::Owner {
            return self.say(false, "The roles exist already; the owner cannot be made again.");
        }
        let sel = items(&view).get(self.sel).cloned();
        let ns_of = |s: &Option<Item>| match s {
            Some(Item::Ns(n, _)) | Some(Item::NsMember(n, ..)) => Some(n.clone()),
            _ => None,
        };
        match a {
            Act::AddPerson => m.open_form(K_TENANT, ModalForm::new(A_FORM, "Add to the tenant").text("Name", "", "one name").choice("Role", &["member", "admin", "owner"], 0, "")),
            Act::NewNs => m.open_form(K_NS, ModalForm::new(A_FORM, "New namespace").text("Namespace name", "", "one name")),
            Act::AddToNs => match ns_of(&sel) {
                Some(ns) => {
                    m.open_form(K_NSMEMBER, ModalForm::new(A_FORM, &format!("Add to namespace {ns}")).text("Name", "", "one name").choice("Role", &["editor", "admin", "viewer"], 0, ""));
                    self.ns_for = ns;
                }
                None => self.say(false, "Choose a namespace first."),
            },
            Act::Join => match ns_of(&sel) {
                Some(ns) => self.apply(RolesOp::AddNsMember { ns, name: view.me.clone(), role: NRole::Editor }),
                None => self.say(false, "Choose a namespace first."),
            },
            Act::RemovePerson => match sel {
                Some(Item::Tenant(who, _)) => {
                    m.ask(K_SURE, "Remove person", &question(&Sure::RemoveTenant(who.clone())), "Yes, remove", true);
                    self.sure = Some(Sure::RemoveTenant(who));
                }
                Some(Item::NsMember(ns, who, _)) => {
                    let s = Sure::RemoveNs(ns, who);
                    m.ask(K_SURE, "Remove person", &question(&s), "Yes, remove", true);
                    self.sure = Some(s);
                }
                _ => self.say(false, "Choose a person to remove."),
            },
            Act::DeleteNs => match sel {
                Some(Item::Ns(ns, _)) => {
                    let s = Sure::DeleteNs(ns);
                    m.ask(K_SURE, "Delete namespace", &question(&s), "Yes, remove", true);
                    self.sure = Some(s);
                }
                _ => self.say(false, "Choose a namespace to delete."),
            },
            Act::Pick(_) | Act::Vault | Act::Owner | Act::MenuAt(_) | Act::JoinAt(_) | Act::RemoveAt(_) | Act::AddToAt(_) | Act::DeleteAt(_) => {}
        }
    }

    /// A form was filled in. `Err` puts the form back with the reason; the other answers close it.
    fn submit(&mut self, kind: u8, f: &mut ModalForm, m: &mut Modals<u8>) -> Result<(), String> {
        let text = f.value(0).trim().to_string();
        if kind == K_VAULT {
            return match self.port.vault_check(&text) {
                Ok(q) => {
                    self.sure = Some(Sure::Vault(text));
                    m.ask(K_SURE, "Shared vault", &q, "Yes, change it", true);
                    Ok(())
                }
                Err(e) => {
                    if e.contains("looks like a token") {
                        f.set_value(0, "");
                    }
                    Err(e)
                }
            };
        }
        if text.is_empty() || text.split_whitespace().count() != 1 {
            return Err("Type one name.".into());
        }
        match kind {
            K_NS => self.apply(RolesOp::AddNamespace(text)),
            K_TENANT => {
                let role = [TRole::Member, TRole::Admin, TRole::Owner][f.choice_of(1).min(2)];
                self.apply(RolesOp::AddTenant(text, role));
            }
            _ => {
                let role = [NRole::Editor, NRole::Admin, NRole::Viewer][f.choice_of(1).min(2)];
                let ns = self.ns_for.clone();
                self.apply(RolesOp::AddNsMember { ns, name: text, role });
            }
        }
        Ok(())
    }

    fn confirmed(&mut self) {
        let Some(s) = self.sure.take() else { return };
        match s {
            Sure::RemoveTenant(who) => self.apply(RolesOp::RemoveTenant(who)),
            Sure::RemoveNs(ns, name) => self.apply(RolesOp::RemoveNsMember { ns, name }),
            Sure::DeleteNs(ns) => self.apply(RolesOp::DeleteNamespace(ns)),
            Sure::Vault(text) => match self.port.vault_save(&text) {
                Ok(d) => {
                    self.port.audit(&d.action, &d.detail);
                    self.say(true, d.said);
                }
                Err(e) => self.say(false, e),
            },
        }
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let mut y = ink.status(c, 0.0, 0.0, w, &self.status.clone());
        let view = match self.view() {
            Err(e) => return ink.para(c, 0.0, y, w, &e, TypeRole::Body, Tone::Bad, TextStyle::Regular),
            Ok(None) => {
                y = ink.para(c, 0.0, y, w, "No roles on this machine yet.", TypeRole::Body, Tone::Text, TextStyle::Bold);
                y = ink.para(c, 0.0, y, w, "Make me the owner makes you the first owner of this computer's cloud space (once). Owners can then add people here. The server checks roles, not this page.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
                let b = vec![("Make me the owner".to_string(), acts.reg(Act::Owner), true)];
                return ink.buttons(c, 0.0, y, w, &b);
            }
            Ok(Some(v)) => v,
        };
        let Some(mine) = view.mine else {
            y = ink.para(c, 0.0, y, w, &format!("{} is not a member of this tenant.", view.me), TypeRole::Body, Tone::Text, TextStyle::Bold);
            return ink.para(c, 0.0, y, w, "No access: the lists are not shown to someone outside the tenant. An owner or administrator adds you.", TypeRole::Small, Tone::Muted, TextStyle::Regular);
        };
        y = ink.para(c, 0.0, y, w, &format!("{}: {} of this tenant", view.me, mine.word()), TypeRole::Body, Tone::Text, TextStyle::Bold);
        let help = if mine >= TRole::Admin { "Owners and administrators add people and namespaces; only a namespace's administrators add people to it." } else { "You see the namespaces you are in. Only owners and administrators see the member list." };
        y = ink.para(c, 0.0, y, w, help, TypeRole::Small, Tone::Muted, TextStyle::Regular);
        y = ink.buttons(c, 0.0, y, w, &[("Add person".to_string(), acts.reg(Act::AddPerson), true), ("New namespace".to_string(), acts.reg(Act::NewNs), false)]);
        let list = items(&view);
        let sel = self.sel.min(list.len().saturating_sub(1));
        if list.is_empty() {
            y = ink.para(c, 0.0, y, w, if mine >= TRole::Admin { "Nothing here yet: add a person or a namespace." } else { "You are in no namespace yet." }, TypeRole::Small, Tone::Muted, TextStyle::Regular);
        }
        let mut prev: Option<bool> = None;
        for (i, it) in list.iter().enumerate() {
            let tenant = matches!(it, Item::Tenant(..));
            if prev != Some(tenant) {
                y += settingrows::group(c, ink.th, ink.m, Rect::new(0.0, y, w, 0.0), &Group::new(if tenant { "Tenant members" } else { "Namespaces" }, vec![]));
                prev = Some(tenant);
            }
            let menu_open = self.menu == Some(i);
            let menu = acts.reg(Act::MenuAt(i));
            let spec = match it {
                Item::Tenant(n, r) => CardSpec::new(n, "Member of this tenant", Tone::Text).body(acts.reg(Act::Pick(i)), false).badge(r.word()).menu(menu, menu_open, vec![("Remove person".to_string(), acts.reg(Act::RemoveAt(i)), true)]),
                Item::Ns(n, Some(r)) => CardSpec::new(n, &format!("Namespace. You are {}.", r.word()), Tone::Good).body(acts.reg(Act::Pick(i)), false).badge("namespace").menu(menu, menu_open, vec![("Add to namespace".to_string(), acts.reg(Act::AddToAt(i)), false), ("Delete namespace".to_string(), acts.reg(Act::DeleteAt(i)), true)]),
                Item::Ns(n, None) => CardSpec::new(n, "Namespace you are not in. Join adds you, and is recorded.", Tone::Muted)
                    .body(acts.reg(Act::Pick(i)), false)
                    .badge("not a member")
                    .button("Join", acts.reg(Act::JoinAt(i)), true)
                    .menu(menu, menu_open, vec![("Add to namespace".to_string(), acts.reg(Act::AddToAt(i)), false), ("Delete namespace".to_string(), acts.reg(Act::DeleteAt(i)), true)]),
                Item::NsMember(ns, n, r) => CardSpec::new(&format!("{ns}/{n}"), &format!("Member of namespace {ns}"), Tone::Text).body(acts.reg(Act::Pick(i)), false).badge(r.word()).menu(menu, menu_open, vec![("Remove person".to_string(), acts.reg(Act::RemoveAt(i)), true)]),
            };
            y = cards::draw(ink, c, 0.0, y, w, &spec.focused(i == sel));
        }
        y += settingrows::group(c, ink.th, ink.m, Rect::new(0.0, y, w, 0.0), &Group::new("Team secrets", vec![Row::go("Shared vault", &self.port.vault_line(), acts.reg(Act::Vault))]));
        let trail = self.port.trail();
        if let Some(why) = self.port.trail_unreadable() {
            // F-SDK-7498: a trail that could not be read is said, never shown as no trail
            y = ink.para(c, 0.0, y, w, &format!("The audit trail could not be read: {why}"), TypeRole::Small, Tone::Warn, TextStyle::Regular);
        } else if !trail.is_empty() {
            y = ink.para(c, 0.0, y, w, "Audit trail (latest last)", TypeRole::Small, Tone::Muted, TextStyle::Bold);
            for l in trail.iter().rev().take(5).rev() {
                y = ink.para(c, 0.0, y, w, &l.replace('\t', "  "), TypeRole::Caption, Tone::Muted, TextStyle::Mono);
            }
        }
        y
    }
}

/// The question before a removal. It does not claim that keys were rotated: this page only changes the lists.
fn question(s: &Sure) -> String {
    match s {
        Sure::RemoveTenant(who) => format!("Remove {who} from the tenant? They leave every namespace too. Their keys are to be rotated and their sessions ended; this page only changes the lists, the vault service does the rotation."),
        Sure::RemoveNs(ns, who) => format!("Remove {who} from namespace {ns}? The namespace's key is to be rotated and their sessions there ended; this page only changes the lists, the vault service does the rotation."),
        Sure::DeleteNs(ns) => format!("Delete namespace {ns}? Its member list goes with it."),
        Sure::Vault(_) => "Change the shared vault?".into(),
    }
}

impl SettingsPanel for CloudRolesPanel {
    fn id(&self) -> &'static str {
        "cloudroles"
    }
    fn aliases(&self) -> &'static [&'static str] {
        &["cloudaccess", "roles"]
    }
    fn title(&self) -> String {
        "Cloud access".into()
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
        Gate::ADMIN
    }
    fn port(&self) -> &'static str {
        "CloudRolesPort"
    }
    fn summary(&self) -> Option<String> {
        match self.st.port.load() {
            Ok(Some(v)) => v.mine.map(|r| format!("Cloud access: {} of this tenant", r.word())),
            Ok(None) => Some("No roles on this machine yet".into()),
            Err(_) => None,
        }
    }
    fn runs_tools(&self) -> bool {
        true
    }
    fn tool_specs(&self) -> Vec<ToolSpec> {
        vec![
            ToolSpec::new("cloud_access_status", "List this tenant's members and the namespaces this account sees, with roles. Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
            ToolSpec::new("cloud_access_add_person", "Add one person to the tenant as member (default) or admin (administrators). Owners, removals, deleting a namespace and the shared vault are done on the page.", r#"{"type":"object","properties":{"name":{"type":"string"},"role":{"type":"string"}},"required":["name"]}"#, true),
            ToolSpec::new("cloud_access_add_namespace", "Make a new namespace (administrators).", r#"{"type":"object","properties":{"name":{"type":"string"}},"required":["name"]}"#, true),
        ]
    }

    /// F-SDK-525: the page's own tools run here. A change goes through the same `apply` as the page's forms (one place decides who may do what), is audited the
    /// same way and, where the page would say a refusal, the tool answers with it as an error.
    fn run_tool(&mut self, tool: &str, args_json: &str) -> Result<String, String> {
        match tool {
            "cloud_access_status" => self.st.status_text(),
            "cloud_access_add_person" => {
                let a = Args::parse(args_json)?;
                let name = one_name(a.str("name"))?;
                let role = match a.str("role").map(|r| r.trim().to_lowercase()).as_deref() {
                    None | Some("") | Some("member") => TRole::Member,
                    Some("admin") => TRole::Admin,
                    Some("owner") => return Err("An owner is made on the Cloud access page, not by a tool.".into()),
                    Some(other) => return Err(format!("Role {other:?} is not one of member or admin.")),
                };
                self.st.apply_tool(RolesOp::AddTenant(name, role))
            }
            "cloud_access_add_namespace" => {
                let name = one_name(Args::parse(args_json)?.str("name"))?;
                self.st.apply_tool(RolesOp::AddNamespace(name))
            }
            other => Err(format!("this page has no tool {other}")),
        }
    }
    fn event(&mut self, ev: &UiEvent, _cx: &mut UiCx) -> Flow {
        if self.modals.is_open() {
            match self.modals.feed(ev) {
                Out::Submit(k, mut f) => {
                    if let Err(e) = self.st.submit(k, &mut f, &mut self.modals) {
                        self.modals.reopen(k, f, &e);
                    }
                }
                Out::Yes(_) => self.st.confirmed(),
                Out::No(_) => {
                    self.st.sure = None;
                    self.st.say(true, "Nothing was changed.");
                }
                Out::None => {}
            }
            return Flow::Stay;
        }
        match ev {
            UiEvent::Key(UiKey::Esc) => return if self.st.menu.take().is_some() { Flow::Stay } else { Flow::Back },
            UiEvent::Key(UiKey::Up) => self.st.mv(-1),
            UiEvent::Key(UiKey::Down) => self.st.mv(1),
            UiEvent::Key(UiKey::Char(c)) if "mnajxdov".contains(*c) => {
                let a = match c {
                    'm' => Act::AddPerson,
                    'n' => Act::NewNs,
                    'a' => Act::AddToNs,
                    'j' => Act::Join,
                    'x' => Act::RemovePerson,
                    'd' => Act::DeleteNs,
                    'o' => Act::Owner,
                    _ => Act::Vault,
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

/// One name from a tool's argument: present, not empty, one word (the page's own form rule).
fn one_name(v: Option<&str>) -> Result<String, String> {
    let t = v.unwrap_or("").trim();
    if t.is_empty() || t.split_whitespace().count() != 1 {
        return Err("Type one name.".into());
    }
    Ok(t.to_string())
}
