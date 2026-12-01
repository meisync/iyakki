//! Settings -> Skills as a `SettingsPanel` (deep link `tab:skills`): reusable instructions the assistant follows when a request matches them. A skill is a
//! short Markdown file with a name, a description and trigger words at the top. The person adds one from the clipboard, writes one in a form or imports a
//! file they may read, and deletes theirs. The shared skills are added and deleted only by someone the policy allows (a refusal is audited as
//! `settings.denied`). Adding is audited as `skills.add` and deleting as `skills.delete`, with the scope and the name. A person without the skills
//! permission sees a line that says so. Keys: `c` add from the clipboard, `C` share the clipboard, `a` write one, `i` import a file, `d` delete.

use iyakki_settings_panel::Gate;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::{Canvas, TextStyle};
use iyakki_ui_sdk::modalform::ModalForm;
use iyakki_ui_sdk::size::TypeRole;

use crate::draw::{Ink, Tone};
use crate::page::{line, note, Acts, Body, Meta, Modals, Pg, Status, A_MODAL};
use crate::ports::{SkillRow, SkillsPort};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "skills instructions prompts reusable assistant behaviour markdown triggers shared clipboard import";

pub type SkillsPanel = Pg<Skills>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Pick(usize),
    Clip(bool),
    New,
    Import,
    Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    New,
    Import,
    Remove,
}

pub struct Skills {
    port: Box<dyn SkillsPort>,
    sel: usize,
    status: Status,
}

pub fn panel(port: Box<dyn SkillsPort>) -> SkillsPanel {
    let meta = Meta { id: "skills", aliases: &[], title: "Skills", keywords: KEYWORDS, gate: Gate::EVERYONE, port: "SkillsPort", deep_links: &[], tools: tools };
    Pg::new(meta, crate::AREA, crate::GROUP, Skills { port, sel: 0, status: None })
}

fn tools() -> Vec<ToolSpec> {
    let name = r#"{"type":"object","properties":{"name":{"type":"string"}},"required":["name"]}"#;
    vec![
        ToolSpec::new("skills_list", "List the skills the person may use (their own and the shared ones). Changes nothing.", r#"{"type":"object","properties":{}}"#, false),
        ToolSpec::new("skill_add", "Add a skill from Markdown. The text is shown and the person approves first.", r#"{"type":"object","properties":{"markdown":{"type":"string"},"shared":{"type":"boolean"}},"required":["markdown"]}"#, true),
        ToolSpec::new("skill_remove", "Delete a skill. The person approves first.", name, true),
    ]
}

impl Skills {
    fn scope_word(shared: bool) -> &'static str {
        if shared {
            "shared"
        } else {
            "user"
        }
    }

    fn add(&mut self, markdown: &str, shared: bool) -> Result<String, String> {
        if shared && !self.port.may_share() {
            self.port.audit("settings.denied", "skills.shared");
            return Err("You may not edit the shared skills.".into());
        }
        let sk = self.port.add(markdown, shared)?;
        self.port.audit("skills.add", &format!("{}:{}", Self::scope_word(shared), sk.name));
        Ok(format!("Saved {} skill `{}`.", Self::scope_word(shared), sk.name))
    }

    fn scope_choice(&self, f: ModalForm, label: &str) -> ModalForm {
        if self.port.may_share() {
            f.choice(label, &["Mine", "Shared with everyone"], 0, "")
        } else {
            f.choice(label, &["Mine"], 0, "")
        }
    }

    fn current(&self) -> Option<SkillRow> {
        self.port.list().into_iter().nth(self.sel)
    }
}

impl Body for Skills {
    type Act = Act;
    type Kind = Kind;

    fn status_mut(&mut self) -> &mut Status {
        &mut self.status
    }

    fn key(&mut self, c: char) -> Option<Act> {
        match c {
            'c' => Some(Act::Clip(false)),
            'C' => Some(Act::Clip(true)),
            'a' => Some(Act::New),
            'i' => Some(Act::Import),
            'd' => Some(Act::Delete),
            _ => None,
        }
    }

    fn act(&mut self, a: Act, m: &mut Modals<Kind>) {
        if !self.port.allowed() {
            return self.say(false, "Skills are not enabled for your account.");
        }
        match a {
            Act::Pick(i) => self.sel = i,
            Act::Clip(shared) => match self.port.clipboard() {
                None => self.say(false, "The clipboard is empty. Copy a skill (Markdown with name and description at the top) first."),
                Some(t) => {
                    let r = self.add(&t, shared);
                    match r {
                        Ok(s) => self.say(true, s),
                        Err(e) => self.say(false, e),
                    }
                }
            },
            Act::New => {
                let f = ModalForm::new(A_MODAL, "New skill").text("Name", "", "lowercase-with-dashes").required().text("Description", "", "when should the assistant use it?").text("Triggers", "", "words that suggest it, comma separated").text("Instructions", "", "what the assistant should do").required();
                m.open_form(Kind::New, self.scope_choice(f, "Scope"));
            }
            Act::Import => {
                let f = ModalForm::new(A_MODAL, "Import skill file").path("File path", "", "/path/to/skill.md").required();
                m.open_form(Kind::Import, self.scope_choice(f, "Scope"));
            }
            Act::Delete => {
                let Some(sk) = self.current() else { return };
                if sk.shared && !self.port.may_share() {
                    self.port.audit("settings.denied", "skills.shared");
                    return self.say(false, "Only operators and administrators can delete shared skills.");
                }
                m.ask(Kind::Remove, "Delete skill", &format!("Delete the {} skill \u{201C}{}\u{201D}?", Self::scope_word(sk.shared), sk.name), "Delete", true);
            }
        }
    }

    fn submit(&mut self, k: Kind, f: &ModalForm, _m: &mut Modals<Kind>) -> Result<String, String> {
        match k {
            Kind::New => {
                let md = format!("---\nname: {}\ndescription: {}\ntriggers: {}\n---\n{}\n", f.value(0), f.value(1), f.value(2), f.value(3));
                self.add(&md, f.choice_of(4) == 1)
            }
            Kind::Import => {
                let md = self.port.read_file(&f.value(0))?;
                self.add(&md, f.choice_of(1) == 1)
            }
            Kind::Remove => Ok(String::new()),
        }
    }

    fn yes(&mut self, k: Kind, _m: &mut Modals<Kind>) {
        if k != Kind::Remove {
            return;
        }
        let Some(sk) = self.current() else { return };
        match self.port.remove(&sk.name, sk.shared) {
            Ok(s) => {
                self.port.audit("skills.delete", &format!("{}:{}", Self::scope_word(sk.shared), sk.name));
                self.sel = 0;
                self.say(true, s);
            }
            Err(e) => self.say(false, e),
        }
    }

    fn summary(&self) -> Option<String> {
        self.port.allowed().then(|| format!("{} skill(s)", self.port.list().len()))
    }

    fn body(&mut self, c: &mut dyn Canvas, ink: Ink, w: f32, acts: &mut Acts<Act>) -> f32 {
        let st = self.status.clone();
        let mut y = ink.status(c, 0.0, 0.0, w, &st);
        if !self.port.allowed() {
            return note(c, ink, y, w, "Skills are not enabled for your account. Ask an administrator.");
        }
        let list = self.port.list();
        self.sel = self.sel.min(list.len().saturating_sub(1));
        let mut b = vec![("Add from the clipboard".to_string(), acts.reg(Act::Clip(false)), true), ("Write a skill".to_string(), acts.reg(Act::New), false), ("Import a file".to_string(), acts.reg(Act::Import), false)];
        if self.port.may_share() {
            b.push(("Share the clipboard".to_string(), acts.reg(Act::Clip(true)), false));
        }
        if !list.is_empty() {
            b.push(("Delete".to_string(), acts.reg(Act::Delete), false));
        }
        y = ink.buttons(c, 0.0, y, w, &b);
        if list.is_empty() {
            return note(c, ink, y, w, "No skills yet. A skill is a short Markdown file with instructions the assistant follows when a request matches it. Copy one and choose Add from the clipboard, or write one here.");
        }
        for (i, sk) in list.iter().enumerate() {
            let id = acts.reg(Act::Pick(i));
            y = ink.tap(c, 0.0, y, w, &format!("{}  [{}]  {}", sk.name, Self::scope_word(sk.shared), sk.description), Tone::Text, id, Some(i == self.sel));
        }
        if let Some(sk) = list.get(self.sel) {
            y = line(c, ink, y, w, "Triggers", &if sk.triggers.is_empty() { "(none)".to_string() } else { sk.triggers.join(", ") }, Tone::Muted);
            y = ink.para(c, 0.0, y, w, &sk.body, TypeRole::Small, Tone::Text, TextStyle::Mono);
        }
        y
    }
}
