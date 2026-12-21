//! The registry: the checks, the store and the questions the consumers ask.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{OnceLock, RwLock};

use serde_json::Value;

use crate::{
    Approval, AppDecl, SkillDecl, ToolDecl, MAX_ALWAYS_FROM_PACKAGES, MAX_ALWAYS_PER_APP, MAX_ALWAYS_TOTAL, MAX_PURPOSE_CHARS, MAX_SKILLS_PER_APP, MAX_SKILL_BYTES, MAX_TOOLS_PER_APP, MAX_WORDS,
    MAX_WORD_CHARS, SEPARATOR,
};

/// Who handed the declaration in: the code of a built-in app (compile time), or an installed, signed package (its `app.json`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Builtin,
    Package,
}

pub struct Found<'a> {
    pub app: &'a str,
    pub tool: &'a ToolDecl,
}

/// App ids a package can never take: they would look like the core's own or another protocol's tools.
const RESERVED: [&str; 6] = ["mcp", "utcp", "core", "approve", "shell", "iyakki"];

fn word_ok(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn lower_id_ok(s: &str, max: usize) -> bool {
    !s.is_empty() && s.len() <= max && s.starts_with(|c: char| c.is_ascii_lowercase() || c.is_ascii_digit()) && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Every reason the declaration does not fit (empty when it does).
fn check(d: &AppDecl, source: Source) -> Vec<String> {
    let mut e: Vec<String> = Vec::new();
    let app = &d.app;
    if !word_ok(app) || app.len() > 32 || app.contains(SEPARATOR) || (source == Source::Package && RESERVED.contains(&app.as_str())) {
        e.push(format!("app id `{app}`: letters, digits, _ and - (at most 32, no double underscore, not one of the reserved names)"));
    }
    if d.tools.len() > MAX_TOOLS_PER_APP {
        e.push(format!("{app}: more than {MAX_TOOLS_PER_APP} tools"));
    }
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut always = 0;
    for t in &d.tools {
        let who = format!("{app}: tool `{}`", t.name);
        let exposed = t.exposed(app);
        if !word_ok(&t.name) || exposed.len() > 64 {
            e.push(format!("{who}: a tool name is letters, digits, _ and -, and with the app's id at most 64 characters"));
        }
        if !seen.insert(exposed) {
            e.push(format!("{who}: declared twice"));
        }
        if t.core && source == Source::Package {
            e.push(format!("{who}: only a built-in app may offer a core tool under its plain name (core: false)"));
        }
        if t.purpose.trim().is_empty() || t.purpose.chars().count() > MAX_PURPOSE_CHARS {
            e.push(format!("{who}: the purpose is required and at most {MAX_PURPOSE_CHARS} characters"));
        } else if t.purpose.contains('\n') {
            e.push(format!("{who}: the purpose must be one line"));
        }
        if t.words.len() > MAX_WORDS || t.words.iter().any(|w| w.trim().is_empty() || w.chars().count() > MAX_WORD_CHARS) {
            e.push(format!("{who}: at most {MAX_WORDS} search words of at most {MAX_WORD_CHARS} characters"));
        }
        if !t.group.is_empty() && !lower_id_ok(&t.group, 24) {
            e.push(format!("{who}: the group is a lowercase label such as files or pictures"));
        }
        if !t.schema.is_empty() && !serde_json::from_str::<Value>(&t.schema).is_ok_and(|v| v.is_object()) {
            e.push(format!("{who}: the schema is not a JSON object"));
        }
        if t.requires.len() > 8 || t.requires.iter().any(|r| r.is_empty() || r.len() > 48 || !r.chars().all(|c| c.is_ascii_alphanumeric() || ":_.*-".contains(c))) {
            e.push(format!("{who}: requires names at most 8 capabilities like files:read"));
        }
        always += usize::from(t.always_load);
    }
    if always > MAX_ALWAYS_PER_APP {
        e.push(format!("{app}: {always} always-loaded tools, at most {MAX_ALWAYS_PER_APP} per app"));
    }
    if d.skills.len() > MAX_SKILLS_PER_APP {
        e.push(format!("{app}: more than {MAX_SKILLS_PER_APP} skills"));
    }
    let mut ids: BTreeSet<&str> = BTreeSet::new();
    for s in &d.skills {
        let who = format!("{app}: skill `{}`", s.id);
        if !lower_id_ok(&s.id, 47usize.saturating_sub(app.len())) {
            e.push(format!("{app}: skill id `{}`: lowercase letters, digits and -, and `{app}-id` at most 48 characters", s.id));
        } else if !ids.insert(&s.id) {
            e.push(format!("{who}: declared twice"));
        }
        if s.title.trim().is_empty() || s.title.chars().count() > 80 {
            e.push(format!("{who}: a title of at most 80 characters is required"));
        }
        if s.markdown.trim().is_empty() {
            e.push(format!("{who}: the text is empty"));
        } else if !s.markdown.is_ascii() {
            e.push(format!("{who}: the text must be ASCII"));
        } else if s.markdown.len() > MAX_SKILL_BYTES {
            e.push(format!("{who}: the text is larger than {MAX_SKILL_BYTES} bytes"));
        }
        if s.triggers.len() > MAX_WORDS || s.triggers.iter().any(|w| w.trim().is_empty() || w.chars().count() > MAX_WORD_CHARS) {
            e.push(format!("{who}: at most {MAX_WORDS} trigger words of at most {MAX_WORD_CHARS} characters"));
        }
        for t in &s.tools {
            if !d.tools.iter().any(|x| &x.name == t) {
                e.push(format!("{who}: it names the tool `{t}`, which the app does not declare"));
            }
        }
    }
    e
}

#[derive(Default)]
pub struct Registry {
    apps: BTreeMap<String, (AppDecl, Source)>,
}

impl Registry {
    pub fn new() -> Registry {
        Registry::default()
    }

    fn always_of(d: &AppDecl) -> usize {
        d.tools.iter().filter(|t| t.always_load).count()
    }

    /// Check and keep a declaration; an app already registered under the id is replaced. Nothing is kept when any reason is returned.
    pub fn register(&mut self, decl: AppDecl, source: Source) -> Result<(), Vec<String>> {
        let mut e = check(&decl, source);
        if let Some((_, Source::Builtin)) = self.apps.get(&decl.app) {
            if source == Source::Package {
                e.push(format!("app id `{}` belongs to a built-in app", decl.app));
            }
        }
        let others = self.apps.iter().filter(|(k, _)| **k != decl.app);
        let (total, pkg): (usize, usize) = others.fold((0, 0), |(t, p), (_, (d, s))| (t + Self::always_of(d), p + if *s == Source::Package { Self::always_of(d) } else { 0 }));
        let mine = Self::always_of(&decl);
        if total + mine > MAX_ALWAYS_TOTAL {
            e.push(format!("{}: the always-loaded list is full ({MAX_ALWAYS_TOTAL} tools in all)", decl.app));
        }
        if source == Source::Package && pkg + mine > MAX_ALWAYS_FROM_PACKAGES {
            e.push(format!("{}: installed packages may have at most {MAX_ALWAYS_FROM_PACKAGES} always-loaded tools in all", decl.app));
        }
        if !e.is_empty() {
            return Err(e);
        }
        self.apps.insert(decl.app.clone(), (decl, source));
        Ok(())
    }

    pub fn remove(&mut self, app: &str) {
        self.apps.remove(app);
    }

    /// The ids of the registered apps.
    pub fn apps(&self) -> Vec<&str> {
        self.apps.keys().map(String::as_str).collect()
    }

    pub fn always_total(&self) -> usize {
        self.apps.values().map(|(d, _)| Self::always_of(d)).sum()
    }

    /// The declaration of the tool the assistant sees under `exposed`.
    pub fn tool(&self, exposed: &str) -> Option<Found<'_>> {
        self.apps.iter().find_map(|(app, (d, _))| d.tools.iter().find(|t| t.exposed(app) == exposed).map(|tool| Found { app: app.as_str(), tool }))
    }

    /// Every declared tool of the apps `visible` lets through, with the name the assistant sees.
    pub fn tools(&self, visible: &dyn Fn(&str) -> bool) -> Vec<(String, &ToolDecl)> {
        self.apps.iter().filter(|(app, _)| visible(app)).flat_map(|(app, (d, _))| d.tools.iter().map(move |t| (t.exposed(app), t))).collect()
    }

    /// The skills (named `<app>-<id>`) to offer for a request: those of an open app (when_open) and those whose trigger words are in the request, for visible
    /// apps only, the best first, at most `k`.
    pub fn skills_matching(&self, visible: &dyn Fn(&str) -> bool, open: &[String], query: &str, k: usize) -> Vec<(String, &SkillDecl)> {
        let words: Vec<String> = query.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect();
        let padded = format!(" {} ", words.join(" "));
        let mut hits: Vec<(usize, String, &SkillDecl)> = Vec::new();
        for (app, (d, _)) in self.apps.iter().filter(|(a, _)| visible(a)) {
            for s in &d.skills {
                let by_words = s
                    .triggers
                    .iter()
                    .filter(|t| {
                        let t = t.trim().to_lowercase();
                        if t.contains(' ') {
                            padded.contains(&format!(" {t} "))
                        } else {
                            words.iter().any(|w| *w == t)
                        }
                    })
                    .count();
                let open_now = s.when_open && open.iter().any(|o| o == app);
                let score = by_words * 2 + usize::from(open_now);
                if score > 0 {
                    hits.push((score, format!("{app}-{}", s.id), s));
                }
            }
        }
        hits.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        hits.into_iter().take(k).map(|(_, n, s)| (n, s)).collect()
    }
}

/// What the consumers need of the declaration of one tool, copied out so the registry's lock is not held while they work: `(app, tool)`.
pub fn declared(exposed: &str) -> Option<(String, ToolDecl)> {
    let g = global().read().unwrap_or_else(std::sync::PoisonError::into_inner);
    g.tool(exposed).map(|f| (f.app.to_string(), f.tool.clone()))
}

/// The one registry of the process.
pub fn global() -> &'static RwLock<Registry> {
    static G: OnceLock<RwLock<Registry>> = OnceLock::new();
    G.get_or_init(|| RwLock::new(Registry::new()))
}

/// The declaration of the `assistant` section of an app's `app.json`. `read_file` gives the text of a skill file named in the section (a path relative to the
/// package). The section cannot say a tool is a core tool. Limits are checked when the declaration is registered.
pub fn from_manifest(app: &str, section: &Value, read_file: &dyn Fn(&str) -> Option<String>) -> Result<AppDecl, Vec<String>> {
    let mut e: Vec<String> = Vec::new();
    let mut d = AppDecl::new(app);
    let strings = |v: Option<&Value>| -> Vec<String> { v.and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default() };
    match section.get("tools") {
        None | Some(Value::Null) => {}
        Some(Value::Array(list)) => {
            for (i, t) in list.iter().enumerate() {
                let Some(name) = t.get("name").and_then(Value::as_str) else {
                    e.push(format!("tools[{i}]: a tool needs a name"));
                    continue;
                };
                let approval = match t.get("approval").and_then(Value::as_str) {
                    None => Approval::Free,
                    Some(a) => match Approval::parse(a) {
                        Some(a) => a,
                        None => {
                            e.push(format!("tool `{name}`: approval `{a}` is not free, asks or never-auto"));
                            continue;
                        }
                    },
                };
                let schema = match t.get("schema") {
                    None | Some(Value::Null) => String::new(),
                    Some(Value::String(s)) => s.clone(),
                    Some(v) => v.to_string(),
                };
                d.tools.push(ToolDecl {
                    name: name.into(),
                    purpose: t.get("purpose").and_then(Value::as_str).unwrap_or("").into(),
                    words: strings(t.get("words")),
                    group: t.get("group").and_then(Value::as_str).unwrap_or("").into(),
                    approval,
                    schema,
                    always_load: t.get("always_load").and_then(Value::as_bool).unwrap_or(false),
                    requires: strings(t.get("requires")),
                    core: false,
                });
            }
        }
        Some(_) => e.push("tools must be a list".into()),
    }
    match section.get("skills") {
        None | Some(Value::Null) => {}
        Some(Value::Array(list)) => {
            for (i, s) in list.iter().enumerate() {
                let id = s.get("id").and_then(Value::as_str).unwrap_or("");
                let file = s.get("file").and_then(Value::as_str).unwrap_or("");
                if id.is_empty() {
                    e.push(format!("skills[{i}]: a skill needs an id"));
                    continue;
                }
                if file.is_empty() || file.starts_with('/') || file.split('/').any(|p| p == ".." || p.is_empty()) || file.contains('\\') {
                    e.push(format!("skill `{id}`: file `{file}` is not a plain relative path"));
                    continue;
                }
                let Some(text) = read_file(file) else {
                    e.push(format!("skill `{id}`: the file {file} is not in the package"));
                    continue;
                };
                d.skills.push(SkillDecl {
                    id: id.into(),
                    title: s.get("title").and_then(Value::as_str).unwrap_or("").into(),
                    markdown: text,
                    triggers: strings(s.get("triggers")),
                    tools: strings(s.get("tools")),
                    when_open: s.get("when_open").and_then(Value::as_bool).unwrap_or(true),
                });
            }
        }
        Some(_) => e.push("skills must be a list".into()),
    }
    if e.is_empty() {
        Ok(d)
    } else {
        Err(e)
    }
}
