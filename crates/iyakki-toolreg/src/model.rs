//! The declaration types.

/// The separator between an app's id and its tool's own name in the name the assistant sees (`tales__tales_save`).
pub const SEPARATOR: &str = "__";

/// How a tool is approved: `Free` runs at once (a read), `Asks` shows the card every time, `NeverAuto` asks even in Auto mode and never rides on a session grant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Approval {
    Free,
    Asks,
    NeverAuto,
}

impl Approval {
    pub fn parse(s: &str) -> Option<Approval> {
        match s.trim().to_lowercase().as_str() {
            "free" => Some(Approval::Free),
            "asks" | "ask" => Some(Approval::Asks),
            "never-auto" | "never_auto" => Some(Approval::NeverAuto),
            _ => None,
        }
    }
    pub fn word(self) -> &'static str {
        match self {
            Approval::Free => "free",
            Approval::Asks => "asks",
            Approval::NeverAuto => "never-auto",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolDecl {
    /// The tool's own name (`tales_save`); the assistant sees `<app>__<name>` unless the tool is a core tool of the app ([`ToolDecl::core`]).
    pub name: String,
    /// One line, "use when the person asks to ..." (the first words of the description everywhere).
    pub purpose: String,
    /// Words and phrases a person uses for the wish (search hints, tool search).
    pub words: Vec<String>,
    /// The tool group by its label (`files`, `pictures`, `extra` ...); empty means the consumer's own rule.
    pub group: String,
    pub approval: Approval,
    /// JSON Schema text of the arguments (empty: the tool's own).
    pub schema: String,
    /// Always in the prompt (budgeted).
    pub always_load: bool,
    /// Capabilities the tool needs (`files:read` ...), shown on the tools page and checked by the broker.
    pub requires: Vec<String>,
    /// A chat tool the core itself offers for this app under its plain name (`tales_story_add`, `app_open`). Only built-in declarations may set it.
    pub core: bool,
}

impl ToolDecl {
    pub fn new(name: &str, purpose: &str) -> ToolDecl {
        ToolDecl { name: name.into(), purpose: purpose.into(), words: vec![], group: String::new(), approval: Approval::Free, schema: String::new(), always_load: false, requires: vec![], core: false }
    }
    pub fn words(mut self, w: &[&str]) -> ToolDecl {
        self.words = w.iter().map(|s| s.to_string()).collect();
        self
    }
    pub fn group(mut self, g: &str) -> ToolDecl {
        self.group = g.into();
        self
    }
    pub fn approval(mut self, a: Approval) -> ToolDecl {
        self.approval = a;
        self
    }
    pub fn schema(mut self, s: &str) -> ToolDecl {
        self.schema = s.into();
        self
    }
    pub fn always(mut self) -> ToolDecl {
        self.always_load = true;
        self
    }
    pub fn requires(mut self, r: &[&str]) -> ToolDecl {
        self.requires = r.iter().map(|s| s.to_string()).collect();
        self
    }
    pub fn core(mut self) -> ToolDecl {
        self.core = true;
        self
    }
    /// The name the assistant sees.
    pub fn exposed(&self, app: &str) -> String {
        if self.core {
            self.name.clone()
        } else {
            format!("{app}{SEPARATOR}{}", self.name)
        }
    }
    /// The `anthropic/searchHint` text: the words, then the purpose.
    pub fn search_hint(&self) -> String {
        let mut h = self.words.join(", ");
        if !self.purpose.is_empty() {
            if !h.is_empty() {
                h.push_str("; ");
            }
            h.push_str(&self.purpose);
        }
        h
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SkillDecl {
    /// Lowercase letters, digits and `-`; the skill is offered as `<app>-<id>`.
    pub id: String,
    pub title: String,
    /// The how-to the model reads (the text of the Markdown file; at most [`crate::MAX_SKILL_BYTES`]).
    pub markdown: String,
    pub triggers: Vec<String>,
    /// The app's tools (own names) the skill talks about; each must be declared by the same app.
    pub tools: Vec<String>,
    /// Offered whenever the app is open, besides when a trigger word is in the request.
    pub when_open: bool,
}

impl SkillDecl {
    pub fn new(id: &str, title: &str, markdown: &str) -> SkillDecl {
        SkillDecl { id: id.into(), title: title.into(), markdown: markdown.into(), triggers: vec![], tools: vec![], when_open: true }
    }
    pub fn triggers(mut self, t: &[&str]) -> SkillDecl {
        self.triggers = t.iter().map(|s| s.to_string()).collect();
        self
    }
    pub fn tools(mut self, t: &[&str]) -> SkillDecl {
        self.tools = t.iter().map(|s| s.to_string()).collect();
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct AppDecl {
    pub app: String,
    pub tools: Vec<ToolDecl>,
    pub skills: Vec<SkillDecl>,
}

impl AppDecl {
    pub fn new(app: &str) -> AppDecl {
        AppDecl { app: app.into(), tools: vec![], skills: vec![] }
    }
    pub fn tool(mut self, t: ToolDecl) -> AppDecl {
        self.tools.push(t);
        self
    }
    pub fn tool_list(mut self, t: Vec<ToolDecl>) -> AppDecl {
        self.tools.extend(t);
        self
    }
    pub fn skill(mut self, s: SkillDecl) -> AppDecl {
        self.skills.push(s);
        self
    }
}
