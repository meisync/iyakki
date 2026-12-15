//! Settings -> Skills as a `SettingsPanel` (deep link `tab:skills`): reusable instructions the assistant follows when a request matches them. A skill is a
//! short Markdown file with a name, a description and trigger words at the top. The person adds one from the clipboard, writes one in a form or imports a
//! file they may read, and deletes theirs. The shared skills are added and deleted only by someone the policy allows (a refusal is audited as
//! `settings.denied`). Adding is audited as `skills.add` and deleting as `skills.delete`, with the scope and the name. A person without the skills
//! permission sees a line that says so. Keys: `c` add from the clipboard, `C` share the clipboard, `a` write one, `i` import a file, `d` delete.

use iyakki_settings_panel::Gate;
use iyakki_ui_sdk::assistant::ToolSpec;
use iyakki_ui_sdk::canvas::Canvas;
use iyakki_ui_sdk::modalform::ModalForm;

use crate::draw::Ink;
use iyakki_settings_panel::cards::{self as cards, CardSpec, Ink as CInk, Tone as CTone};
use iyakki_settings_panel::rows::{self, Control, Group, Row as SRow};
use iyakki_ui_sdk::cards::Tone as BadgeTone;
use crate::page::{note, Acts, Body, Meta, Modals, Pg, Status, A_MODAL};
use crate::ports::{SkillRow, SkillsPort};

/// The words the search finds the page by.
pub const KEYWORDS: &str = "skills instructions prompts reusable assistant behaviour markdown triggers shared clipboard import";

pub type SkillsPanel = Pg<Skills>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Pick(usize),
    Menu(usize),
    /// Delete the skill of card `i`.
    Del(usize),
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
    menu: Option<usize>,
    port: Box<dyn SkillsPort>,
    sel: usize,
    status: Status,
}

pub fn panel(port: Box<dyn SkillsPort>) -> SkillsPanel {
    let meta = Meta { id: "skills", aliases: &[], title: "Skills", keywords: KEYWORDS, gate: Gate::EVERYONE, port: "SkillsPort", deep_links: &[], tools: tools };
    Pg::new(meta, crate::AREA, crate::GROUP, Skills { port, sel: 0, menu: None, status: None })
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

    fn close_menu(&mut self) -> bool {
        self.menu.take().is_some()
    }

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
            Act::Menu(i) => self.menu = if self.menu == Some(i) { None } else { Some(i) },
            Act::Del(i) => {
                self.sel = i;
                self.menu = None;
                self.act(Act::Delete, m);
            }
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
        let ci = CInk { th: ink.th, m: ink.m };
        let mut y = ink.status(c, 0.0, 0.0, w, &st);
        if !self.port.allowed() {
            return note(c, ink, y, w, "Skills are not enabled for your account. Ask an administrator.");
        }
        let list = self.port.list();
        self.sel = self.sel.min(list.len().saturating_sub(1));
        let mut add = vec![
            SRow::new("Add from the clipboard", "Copy a skill (Markdown with name and description at the top) first.", Control::Chevron, acts.reg(Act::Clip(false))),
            SRow::new("Write a skill", "", Control::Chevron, acts.reg(Act::New)),
            SRow::new("Import a file", "", Control::Chevron, acts.reg(Act::Import)),
        ];
        if self.port.may_share() {
            add.push(SRow::new("Share the clipboard", "Add it for everyone on this computer.", Control::Chevron, acts.reg(Act::Clip(true))));
        }
        y = rows::draw(ci, c, 0.0, y, w, &Group::new("Add a skill", add));
        if list.is_empty() {
            return note(c, ink, y, w, "No skills yet. A skill is a short Markdown file with instructions the assistant follows when a request matches it.");
        }
        for (i, sk) in list.iter().enumerate() {
            let mut details = vec![(format!("Triggers: {}", if sk.triggers.is_empty() { "(none)".to_string() } else { sk.triggers.join(", ") }), CTone::Muted)];
            details.push((sk.body.clone(), CTone::Text));
            let spec = CardSpec {
                name: sk.name.clone(),
                badges: vec![(Self::scope_word(sk.shared).to_string(), BadgeTone::Neutral)],
                state: sk.description.clone(),
                tone: CTone::Muted,
                switch: None,
                body: acts.reg(Act::Pick(i)),
                buttons: Vec::new(),
                menu: acts.reg(Act::Menu(i)),
                menu_items: vec![("Delete".into(), acts.reg(Act::Del(i)), true)],
                menu_open: self.menu == Some(i),
                expanded: i == self.sel,
                focused: i == self.sel,
                details,
                progress: None,
            };
            y = cards::draw(ci, c, 0.0, y, w, &spec);
        }
        y
    }
}
